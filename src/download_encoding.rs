use crate::{media_encoder::Format, *};
use rusqlite::{params, Connection, OptionalExtension};
use serde_json::{json, Value};
use std::collections::VecDeque;
use std::fs;
use std::path::{Path, PathBuf};
use std::sync::{
    atomic::{AtomicBool, AtomicU8, Ordering},
    mpsc::{self, Receiver, TryRecvError},
    Arc,
};

// Keep the download ledger compatible with existing installations and private databases.
pub(crate) const SCHEMA: &str = "CREATE TABLE IF NOT EXISTS download_sources(
    download INTEGER PRIMARY KEY, original TEXT NOT NULL, url TEXT NOT NULL, detail TEXT NOT NULL DEFAULT '');
    CREATE TRIGGER IF NOT EXISTS forget_download_source AFTER DELETE ON completed_downloads
    BEGIN DELETE FROM download_sources WHERE download=OLD.id; END;";

#[derive(Clone, Copy, Eq, PartialEq)]
pub(crate) enum OptionKey {
    Video,
    Image,
    Quality,
}

impl OptionKey {
    pub(crate) fn label(self) -> &'static str {
        match self {
            Self::Video => "Video downloads",
            Self::Image => "Image compression",
            Self::Quality => "Encoding quality",
        }
    }
    fn key(self) -> &'static str {
        match self {
            Self::Video => "downloads.video",
            Self::Image => "downloads.image_compression",
            Self::Quality => "downloads.quality",
        }
    }
    fn choices(self) -> [&'static str; 3] {
        match self {
            Self::Video => ["Original", "H.264 (MP4)", "H.265 (MP4)"],
            Self::Image => ["Original", "Balanced", "Smaller files"],
            Self::Quality => ["Balanced", "Smaller files", "Higher quality"],
        }
    }
    fn read(self, db: &Connection) -> rusqlite::Result<u8> {
        let value = db
            .query_row(
                "SELECT value FROM desktop_settings WHERE key=?",
                [self.key()],
                |r| r.get::<_, i64>(0),
            )
            .optional()?;
        Ok(value.filter(|v| (0..3).contains(v)).unwrap_or(0) as u8)
    }
    pub(crate) fn display(self, db: &Connection) -> String {
        self.choices()[self.read(db).unwrap_or(0) as usize].into()
    }
    pub(crate) fn save(self, db: &Connection, value: u64) -> Result<()> {
        if value < 3 {
            db.execute(
                "INSERT OR REPLACE INTO desktop_settings(key,value) VALUES(?,?)",
                params![self.key(), value],
            )
            .map_err(spaces::database_error)?;
        }
        Ok(())
    }
    pub(crate) unsafe fn choose(self, app: &mut App, x: f32, y: f32) -> Result<()> {
        let options = self.choices();
        let current = self.read(&app.library).map_err(spaces::database_error)?;
        if let Some(index) = app.choose(x, y, options.into_iter(), options[current as usize])? {
            self.save(&app.library, index as u64)?;
            app.invalidate();
            app.update_downloads()?;
        }
        Ok(())
    }
}

pub(crate) fn settings(db: &Connection) -> Result<Value> {
    let read = |key: OptionKey| key.read(db).map_err(spaces::database_error);
    Ok(
        json!({"video":read(OptionKey::Video)?,"image":read(OptionKey::Image)?,"quality":read(OptionKey::Quality)?}),
    )
}

fn format_for(path: &Path, mime: &str, db: &Connection) -> rusqlite::Result<Option<Format>> {
    let ext = path
        .extension()
        .and_then(|s| s.to_str())
        .unwrap_or("")
        .to_ascii_lowercase();
    let mime = mime
        .split(';')
        .next()
        .unwrap_or("")
        .trim()
        .to_ascii_lowercase();
    let generic = matches!(
        mime.as_str(),
        "" | "application/octet-stream" | "binary/octet-stream"
    );
    let video = matches!(
        ext.as_str(),
        "mp4" | "m4v" | "mov" | "mkv" | "webm" | "avi" | "wmv" | "mpeg" | "mpg" | "3gp"
    );
    let image = matches!(
        ext.as_str(),
        "jpg"
            | "jpeg"
            | "jfif"
            | "png"
            | "webp"
            | "bmp"
            | "gif"
            | "tif"
            | "tiff"
            | "heif"
            | "heic"
            | "avif"
    );
    Ok(if video && (generic || mime.starts_with("video/")) {
        match OptionKey::Video.read(db)? {
            1 => Some(Format::H264),
            2 => Some(Format::H265),
            _ => None,
        }
    } else if image && (generic || mime.starts_with("image/")) {
        match OptionKey::Image.read(db)? {
            1 | 2 if matches!(ext.as_str(), "jpg" | "jpeg" | "jfif") => Some(Format::Jpeg),
            1 | 2 if ext == "png" => Some(Format::Png),
            _ => None,
        }
    } else {
        None
    })
}

pub(crate) fn source_url(uri: &str) -> &str {
    if (uri.starts_with("https://") || uri.starts_with("http://"))
        && uri.len() <= 8192
        && !uri.chars().any(char::is_control)
        && uri.split_once("://").is_some_and(|(_, rest)| {
            rest.split(['/', '?', '#'])
                .next()
                .is_some_and(|host| !host.is_empty() && !host.contains('@'))
        })
    {
        uri.split('#').next().unwrap_or("")
    } else {
        ""
    }
}

fn kind(format: Format) -> (&'static str, &'static str) {
    match format {
        Format::H264 => ("H.264", "mp4"),
        Format::H265 => ("H.265", "mp4"),
        Format::Jpeg => ("JPEG", "jpg"),
        Format::Png => ("PNG", "png"),
    }
}

#[derive(Clone)]
enum Work {
    Encode(Format, u8),
    Save(PathBuf),
    Fetch(String),
}
impl Work {
    fn detail(&self) -> String {
        match self {
            Self::Encode(format, quality) => format!(
                "{} \u{00b7} {}",
                kind(*format).0,
                OptionKey::Quality.choices()[*quality as usize]
            ),
            _ => String::new(),
        }
    }
}
struct Task {
    id: i64,
    profile: i64,
    source: PathBuf,
    work: Work,
}
struct Finished {
    path: PathBuf,
    bytes: u64,
    original_bytes: Option<u64>,
}
struct Running {
    task: Task,
    cancel: Arc<AtomicBool>,
    progress: Arc<AtomicU8>,
    result: Receiver<std::result::Result<Finished, String>>,
    finished: Option<std::result::Result<Finished, String>>,
}

#[derive(Default)]
pub(crate) struct Queue {
    pending: VecDeque<Task>,
    running: Option<Running>,
}
impl Drop for Queue {
    fn drop(&mut self) {
        if let Some(run) = &self.running {
            run.cancel.store(true, Ordering::Release);
        }
    }
}

fn encoded_label(format: Format) -> String {
    format!("Encoded as {}", kind(format).0)
}

impl Queue {
    pub(crate) fn busy(&self) -> bool {
        self.running.is_some() || !self.pending.is_empty()
    }
    pub(crate) fn schedule(
        &mut self,
        id: i64,
        profile: i64,
        path: &str,
        mime: &str,
        db: &Connection,
    ) -> rusqlite::Result<()> {
        if let Some(format) = format_for(Path::new(path), mime, db)? {
            let quality = if matches!(format, Format::Png | Format::Jpeg) {
                OptionKey::Image.read(db)? - 1
            } else {
                OptionKey::Quality.read(db)?
            };
            self.pending.push_back(Task {
                id,
                profile,
                source: path.into(),
                work: Work::Encode(format, quality),
            });
        }
        Ok(())
    }
    pub(crate) fn original(
        &mut self,
        id: i64,
        profile: i64,
        path: String,
        save: Option<PathBuf>,
        url: String,
    ) {
        if self.active(id, profile).is_some() {
            return;
        }
        let work = if let Some(path) = save {
            Work::Save(path)
        } else if !source_url(&url).is_empty() {
            Work::Fetch(url)
        } else {
            return;
        };
        self.pending.push_back(Task {
            id,
            profile,
            source: path.into(),
            work,
        });
    }
    pub(crate) fn cancel(
        &mut self,
        id: i64,
        profile: i64,
        db: &Connection,
    ) -> rusqlite::Result<()> {
        if let Some(run) = self
            .running
            .as_ref()
            .filter(|r| r.task.id == id && r.task.profile == profile)
        {
            run.cancel.store(true, Ordering::Release);
        } else if let Some(index) = self
            .pending
            .iter()
            .position(|t| t.id == id && t.profile == profile)
        {
            self.pending.remove(index);
            note(db, id, "Canceled. Original download kept.")?;
        }
        Ok(())
    }
    pub(crate) fn active(
        &self,
        id: i64,
        profile: i64,
    ) -> Option<(&'static str, Option<u8>, String)> {
        if let Some(run) = self
            .running
            .as_ref()
            .filter(|r| r.task.id == id && r.task.profile == profile)
        {
            let p = run.progress.load(Ordering::Relaxed);
            let status = if run.cancel.load(Ordering::Acquire) {
                "Canceling"
            } else {
                match run.task.work {
                    Work::Encode(..) => "Encoding",
                    Work::Save(_) => "Saving original",
                    Work::Fetch(_) => "Downloading original",
                }
            };
            Some((status, (p <= 100).then_some(p), run.task.work.detail()))
        } else {
            self.pending
                .iter()
                .find(|t| t.id == id && t.profile == profile)
                .map(|t| ("Queued", None, t.work.detail()))
        }
    }
    pub(crate) fn tick(&mut self, db: &Connection) -> rusqlite::Result<()> {
        if let Some(run) = &mut self.running {
            if run.finished.is_none() {
                run.finished = match run.result.try_recv() {
                    Ok(value) => Some(value),
                    Err(TryRecvError::Empty) => return Ok(()),
                    Err(TryRecvError::Disconnected) => {
                        Some(Err("The conversion worker stopped.".into()))
                    }
                };
            }
            // Retain the finished result until a concurrent SQLite writer releases its lock.
            if let Some(result) = &run.finished {
                record(db, &run.task, result)?;
            }
            self.running = None;
        }
        if let Some(task) = self.pending.pop_front() {
            let cancel = Arc::new(AtomicBool::new(false));
            let progress = Arc::new(AtomicU8::new(255));
            let (send, result) = mpsc::channel();
            let input = task.source.clone();
            let (flag, pct) = (cancel.clone(), progress.clone());
            let work = task.work.clone();
            std::thread::spawn(move || {
                let _ = send.send(perform(&input, work, &flag, &pct));
            });
            self.running = Some(Running {
                task,
                cancel,
                progress,
                result,
                finished: None,
            });
        }
        Ok(())
    }
}

fn record(
    db: &Connection,
    task: &Task,
    result: &std::result::Result<Finished, String>,
) -> rusqlite::Result<()> {
    let tx = db.unchecked_transaction()?;
    let id = task.id;
    let exists:bool=tx.query_row(
        "SELECT EXISTS(SELECT 1 FROM completed_downloads c JOIN download_sources s ON s.download=c.id
         WHERE c.id=? AND c.profile=? AND s.original=?)",
        params![id,task.profile,task.source.to_string_lossy()], |row|row.get(0)
    )?;
    if exists {
        match result {
            Ok(file) => {
                let path = file.path.to_string_lossy();
                if let Work::Encode(format, _) = task.work {
                    tx.execute(
                        "UPDATE completed_downloads SET path=?,bytes=? WHERE id=?",
                        params![path, file.bytes, id],
                    )?;
                    let label = match file.original_bytes {
                        Some(size) if file.bytes < size => format!(
                            "{}% smaller · {} → {} bytes",
                            (size - file.bytes).saturating_mul(100) / size,
                            size,
                            file.bytes
                        ),
                        Some(_) => "Original kept · already smaller or equal".to_string(),
                        None => encoded_label(format),
                    };
                    note(&tx, id, &label)?;
                } else {
                    tx.execute(
                        "INSERT INTO completed_downloads(profile,path,bytes) VALUES(?,?,?)",
                        params![task.profile, path, file.bytes],
                    )?;
                    tx.execute(
                        "INSERT INTO download_sources(download,original,url,detail)
                        SELECT ?,?,url,'Original file' FROM download_sources WHERE download=?",
                        params![tx.last_insert_rowid(), path, id],
                    )?;
                }
            }
            Err(message) => {
                let label = if message.starts_with("Canceled.") {
                    "Canceled"
                } else if matches!(task.work, Work::Encode(..)) {
                    "Encoding failed"
                } else {
                    "Original transfer failed"
                };
                note(&tx, id, &format!("{label}\n{message}"))?;
            }
        }
    }
    tx.commit()
}

fn note(db: &Connection, id: i64, text: &str) -> rusqlite::Result<()> {
    db.execute(
        "UPDATE download_sources SET detail=? WHERE download=?",
        params![text, id],
    )?;
    Ok(())
}
struct Staged(PathBuf);
impl Drop for Staged {
    fn drop(&mut self) {
        let _ = fs::remove_file(&self.0);
    }
}
fn perform(
    input: &Path,
    work: Work,
    cancel: &AtomicBool,
    progress: &AtomicU8,
) -> std::result::Result<Finished, String> {
    let parent = match &work {
        Work::Save(target) => target.parent(),
        _ => input.parent(),
    }
    .filter(|p| p.is_absolute())
    .ok_or("The download folder is unavailable.")?;
    let ext = match work {
        Work::Encode(format, _) => kind(format).1,
        _ => "tmp",
    };
    let nonce = unsafe { CoCreateGuid() }
        .map_err(|e| e.to_string())?
        .to_u128();
    let temporary = parent.join(format!(".silune-{nonce:032x}.{ext}"));
    let file = fs::File::create_new(&temporary).map_err(|e| e.to_string())?;
    let stage = Staged(temporary);
    let result = {
        let mut file = file;
        match &work {
            Work::Encode(format, q) => {
                drop(file);
                media_encoder::encode(
                    input,
                    &stage.0,
                    *format,
                    [78, 54, 92][*q as usize],
                    cancel,
                    progress,
                )
            }
            Work::Save(_) => download_original::copy(input, &mut file, cancel, progress)
                .map_err(|e| e.to_string()),
            Work::Fetch(url) => download_original::fetch(url, input, &mut file, cancel, progress)
                .map_err(|e| e.to_string()),
        }
    };
    if cancel.load(Ordering::Acquire) {
        return Err("Canceled. Original download kept.".into());
    }
    result?;
    let bytes = fs::metadata(&stage.0).map_err(|e| e.to_string())?.len();
    let original_bytes = if matches!(work, Work::Encode(Format::Jpeg | Format::Png, _)) {
        let size = fs::metadata(input).map_err(|e| e.to_string())?.len();
        if bytes >= size {
            return Ok(Finished {
                path: input.into(),
                bytes: size,
                original_bytes: Some(size),
            });
        }
        Some(size)
    } else {
        None
    };
    // Retain Internet-zone origin on generated and restored downloads, including on a new volume.
    download_original::mark_download(&stage.0).map_err(|e| e.to_string())?;
    let path = match work {
        Work::Save(target) => {
            fs::rename(&stage.0, &target).map_err(|e| e.to_string())?;
            target
        }
        _ => {
            let stem = input.file_stem().unwrap_or_default().to_string_lossy();
            let (tag, ext) = if let Work::Encode(format, _) = work {
                kind(format)
            } else {
                (
                    "original",
                    input.extension().and_then(|s| s.to_str()).unwrap_or(""),
                )
            };
            let mut n = 0u32;
            loop {
                let suffix = if n == 0 {
                    String::new()
                } else {
                    format!(" ({n})")
                };
                let mut name = format!("{stem} - {tag}{suffix}");
                if !ext.is_empty() {
                    name.push('.');
                    name.push_str(ext);
                }
                let candidate = parent.join(name);
                // Windows MoveFileW without replacement makes filename selection race-safe.
                let moved = unsafe {
                    windows::Win32::Storage::FileSystem::MoveFileW(
                        PCWSTR(wide(&stage.0.to_string_lossy()).as_ptr()),
                        PCWSTR(wide(&candidate.to_string_lossy()).as_ptr()),
                    )
                };
                match moved {
                    Ok(()) => break candidate,
                    Err(e)
                        if [ERROR_ALREADY_EXISTS, ERROR_FILE_EXISTS]
                            .iter()
                            .any(|code| HRESULT::from_win32(code.0) == e.code()) =>
                    {
                        n += 1
                    }
                    Err(e) => return Err(e.to_string()),
                }
            }
        }
    };
    Ok(Finished {
        path,
        bytes,
        original_bytes,
    })
}
