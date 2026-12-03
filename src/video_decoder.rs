//! Optional VLC 3 decoding process. Its only media input is a bounded pipe from Silune.
use std::{
    ffi::{c_char, c_int, c_void, CStr},
    io::{BufRead, Cursor, Read, Write},
    path::PathBuf,
    ptr,
    sync::{mpsc, Arc},
    time::{Duration, Instant},
};
use windows::{
    core::{PCSTR, PCWSTR},
    Win32::{Foundation::HMODULE, System::LibraryLoader::*},
};

pub const LIMIT: usize = 16 * 1024 * 1024;
pub fn directory() -> Option<PathBuf> {
    let path = std::env::var_os("SILUNE_VLC_DIRECTORY")
        .map(PathBuf::from)
        .or_else(|| {
            std::env::var_os("ProgramFiles").map(|p| PathBuf::from(p).join("VideoLAN").join("VLC"))
        })?;
    (path.is_absolute() && path.join("libvlc.dll").is_file() && path.join("plugins").is_dir())
        .then_some(path)
}

type Raw = *mut c_void;
type Open = unsafe extern "C" fn(Raw, *mut Raw, *mut u64) -> c_int;
type ReadBytes = unsafe extern "C" fn(Raw, *mut u8, usize) -> isize;
type Seek = unsafe extern "C" fn(Raw, u64) -> c_int;
type Close = unsafe extern "C" fn(Raw);
unsafe extern "C" fn open(opaque: Raw, stream: *mut Raw, size: *mut u64) -> c_int {
    let data = &*(opaque as *const Arc<[u8]>);
    *size = data.len() as u64;
    *stream = Box::into_raw(Box::new(Cursor::new(data.clone()))).cast();
    0
}
unsafe extern "C" fn read(stream: Raw, buffer: *mut u8, n: usize) -> isize {
    let cursor = &mut *stream.cast::<Cursor<Arc<[u8]>>>();
    cursor
        .read(std::slice::from_raw_parts_mut(buffer, n))
        .map_or(-1, |v| v as isize)
}
unsafe extern "C" fn seek(stream: Raw, position: u64) -> c_int {
    let cursor = &mut *stream.cast::<Cursor<Arc<[u8]>>>();
    if position > cursor.get_ref().len() as u64 {
        return -1;
    }
    cursor.set_position(position);
    0
}
unsafe extern "C" fn close(stream: Raw) {
    drop(Box::from_raw(stream.cast::<Cursor<Arc<[u8]>>>()));
}

unsafe fn symbol<T: Copy>(module: HMODULE, name: &'static [u8]) -> Option<T> {
    let address = GetProcAddress(module, PCSTR(name.as_ptr()))?;
    Some(std::mem::transmute_copy(&address))
}
macro_rules! functions {
    ($($name:ident($($arg:ty),*) -> $out:ty),+ $(,)?) => {
        struct Api { $( $name: unsafe extern "C" fn($($arg),*) -> $out ),+ }
        impl Api { unsafe fn load(module:HMODULE)->Option<Self> {Some(Self{
            $($name: symbol(module,concat!("libvlc_",stringify!($name),"\0").as_bytes())?),+
        })} }
    };
}
functions! {
    get_version()->*const c_char, new(c_int,*const *const c_char)->Raw, release(Raw)->(),
    media_player_new(Raw)->Raw, media_player_release(Raw)->(),media_release(Raw)->(),
    media_new_callbacks(Raw,Open,ReadBytes,Seek,Close,Raw)->Raw,
    media_add_option(Raw,*const c_char)->(), media_player_set_media(Raw,Raw)->(),
    media_player_set_hwnd(Raw,Raw)->(),media_player_play(Raw)->c_int,media_player_stop(Raw)->(),
    media_player_set_pause(Raw,c_int)->(),media_player_has_vout(Raw)->u32,
    media_player_get_state(Raw)->c_int,media_player_get_time(Raw)->i64,
    media_player_get_length(Raw)->i64, media_player_is_seekable(Raw)->c_int,
    media_player_set_time(Raw,i64)->(),media_player_set_rate(Raw,f32)->c_int,
    audio_set_mute(Raw,c_int)->(),audio_set_volume(Raw,c_int)->c_int,
}
unsafe fn run(hwnd: usize) -> Option<()> {
    use std::os::windows::ffi::OsStrExt;
    let dir = directory()?;
    std::env::set_var("VLC_PLUGIN_PATH", dir.join("plugins"));
    let path: Vec<_> = dir
        .join("libvlc.dll")
        .as_os_str()
        .encode_wide()
        .chain([0])
        .collect();
    let module = LoadLibraryExW(
        PCWSTR(path.as_ptr()),
        None,
        LOAD_LIBRARY_SEARCH_DLL_LOAD_DIR | LOAD_LIBRARY_SEARCH_SYSTEM32,
    )
    .ok()?;
    let api = Api::load(module)?;
    if !CStr::from_ptr((api.get_version)())
        .to_bytes()
        .starts_with(b"3.")
    {
        return None;
    }
    let mut input = std::io::BufReader::new(std::io::stdin());
    let mut len = [0; 4];
    input.read_exact(&mut len).ok()?;
    let len = u32::from_le_bytes(len) as usize;
    if !(12..=LIMIT).contains(&len) {
        return None;
    }
    let mut bytes = vec![0; len];
    input.read_exact(&mut bytes).ok()?;
    // Select only container demuxers. Never hand libVLC a URL or playlist from a website.
    let demux = if bytes.starts_with(&[0x1a, 0x45, 0xdf, 0xa3]) {
        c":demux=mkv"
    } else if &bytes[4..8] == b"ftyp" {
        c":demux=mp4"
    } else {
        return None;
    };
    let data: Arc<[u8]> = bytes.into();
    let args = [
        c"--ignore-config",
        c"--no-video-title-show",
        c"--no-sub-autodetect-file",
        c"--no-media-library",
        c"--no-stats",
    ];
    let ptrs = args.map(|s| s.as_ptr());
    let instance = (api.new)(ptrs.len() as c_int, ptrs.as_ptr());
    if instance.is_null() {
        return None;
    }
    let player = (api.media_player_new)(instance);
    if player.is_null() {
        (api.release)(instance);
        return None;
    }
    let result = (|| {
        let media = (api.media_new_callbacks)(
            instance,
            open,
            read,
            seek,
            close,
            ptr::from_ref(&data).cast_mut().cast(),
        );
        if media.is_null() {
            return None;
        }
        (api.media_add_option)(media, demux.as_ptr());
        (api.media_player_set_media)(player, media);
        (api.media_release)(media);
        (api.media_player_set_hwnd)(player, hwnd as Raw);
        (api.audio_set_mute)(player, 1);
        (api.audio_set_volume)(player, 0);
        if (api.media_player_play)(player) != 0 {
            return None;
        }
        let (tx, rx) = mpsc::channel();
        std::thread::spawn(move || {
            for line in input.lines().map_while(Result::ok) {
                if tx.send(line).is_err() {
                    break;
                }
            }
        });
        let started = Instant::now();
        let mut ready = false;
        let mut running = false;
        let mut seek_pending: Option<(i64, Instant)> = None;
        let mut stdout = std::io::BufWriter::new(std::io::stdout());
        loop {
            let state = (api.media_player_get_state)(player);
            if state == 7 || state == 6 {
                writeln!(
                    stdout,
                    "{}",
                    if state == 6 && running {
                        "ended"
                    } else {
                        "failed"
                    }
                )
                .ok()?;
                stdout.flush().ok()?;
                break;
            }
            if !ready
                && state == 3
                && (api.media_player_has_vout)(player) > 0
                && (api.media_player_get_time)(player) > 0
                && (api.media_player_is_seekable)(player) != 0
            {
                (api.media_player_set_pause)(player, 1);
                ready = true;
                writeln!(stdout, "ready").ok()?;
                stdout.flush().ok()?;
            }
            if !running && started.elapsed() > Duration::from_secs(12) {
                break;
            }
            if running {
                let time = (api.media_player_get_time)(player);
                if let Some((target, since)) = seek_pending {
                    if time.abs_diff(target) < 1200 {
                        seek_pending = None;
                    } else if since.elapsed() > Duration::from_secs(3) {
                        return None;
                    }
                }
                if seek_pending.is_none() {
                    writeln!(stdout, "{time}").ok()?;
                    stdout.flush().ok()?;
                }
            }
            match rx.recv_timeout(Duration::from_millis(120)) {
                Ok(line) => {
                    let s: super::video_player::Playback = serde_json::from_str(&line).ok()?;
                    if !s.valid() {
                        return None;
                    }
                    if !running || s.seek {
                        let target = ((s.time * 1000.) as i64)
                            .clamp(0, ((api.media_player_get_length)(player) - 1).max(0));
                        (api.media_player_set_time)(player, target);
                        seek_pending = Some((target, Instant::now()));
                    }
                    if (api.media_player_set_rate)(player, s.rate as f32) != 0 && s.rate != 1. {
                        return None;
                    }
                    (api.audio_set_volume)(player, (100. * s.volume).round() as i32);
                    (api.audio_set_mute)(player, i32::from(s.muted));
                    (api.media_player_set_pause)(player, i32::from(!s.playing));
                    running = true;
                }
                Err(mpsc::RecvTimeoutError::Disconnected) => break,
                Err(mpsc::RecvTimeoutError::Timeout) => {}
            }
        }
        Some(())
    })();
    (api.media_player_stop)(player);
    (api.media_player_release)(player);
    (api.release)(instance);
    result
}
pub fn helper(args: &[String]) -> Option<i32> {
    if args.get(1).map(String::as_str) != Some("--video-renderer") {
        return None;
    }
    Some(
        if args.len() == 3
            && args[2]
                .parse()
                .ok()
                .and_then(|h| unsafe { run(h) })
                .is_some()
        {
            0
        } else {
            1
        },
    )
}
