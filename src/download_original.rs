use crate::package_install::internet;
use crate::*;
use std::{
    fs,
    io::{self, Read, Write},
    path::Path,
    sync::atomic::{AtomicBool, AtomicU8, Ordering},
};
use windows::Win32::{Networking::WinInet::*, UI::Shell::*};

pub(super) unsafe fn destination(hwnd: HWND, input: &Path) -> Result<Option<PathBuf>> {
    let dialog: IFileSaveDialog = CoCreateInstance(&FileSaveDialog, None, CLSCTX_INPROC_SERVER)?;
    dialog.SetOptions(dialog.GetOptions()? | FOS_FORCEFILESYSTEM | FOS_OVERWRITEPROMPT)?;
    dialog.SetTitle(w!("Save original as"))?;
    if let Some(name) = input.file_name() {
        dialog.SetFileName(PCWSTR(wide(&name.to_string_lossy()).as_ptr()))?;
    }
    match dialog.Show(Some(hwnd)) {
        Err(e) if e.code() == HRESULT::from_win32(ERROR_CANCELLED.0) => Ok(None),
        result => {
            result?;
            let path =
                webview2_com::take_pwstr(dialog.GetResult()?.GetDisplayName(SIGDN_FILESYSPATH)?);
            Ok(Some(path.into()))
        }
    }
}

pub(super) fn mark_download(path: &Path) -> io::Result<()> {
    let mut stream = path.as_os_str().to_owned();
    stream.push(":Zone.Identifier");
    match fs::write(stream, b"[ZoneTransfer]\r\nZoneId=3\r\n") {
        // FAT and exFAT volumes have no named streams.
        Err(e) if matches!(e.raw_os_error(), Some(1 | 50 | 123)) => Ok(()),
        result => result,
    }
}
fn stream(
    mut read: impl FnMut(&mut [u8]) -> io::Result<usize>,
    out: &mut fs::File,
    total: u64,
    cancel: &AtomicBool,
    pct: &AtomicU8,
) -> io::Result<()> {
    let mut block = [0; 65536];
    let mut written = 0u64;
    loop {
        if cancel.load(Ordering::Acquire) {
            return Err(io::Error::new(io::ErrorKind::Interrupted, "Canceled"));
        }
        let n = read(&mut block)?;
        if n == 0 {
            break;
        }
        out.write_all(&block[..n])?;
        written += n as u64;
        if total > 0 {
            pct.store(
                (written.saturating_mul(100) / total).min(99) as u8,
                Ordering::Relaxed,
            );
        }
    }
    if total > 0 && written != total {
        return Err(io::Error::new(
            io::ErrorKind::UnexpectedEof,
            "The original transfer was incomplete.",
        ));
    }
    out.sync_all()
}
pub(super) fn copy(
    input: &Path,
    out: &mut fs::File,
    cancel: &AtomicBool,
    pct: &AtomicU8,
) -> io::Result<()> {
    let mut source = fs::File::open(input)?;
    let size = source.metadata()?.len();
    stream(|b| source.read(b), out, size, cancel, pct)
}
pub(super) fn fetch(
    url: &str,
    original: &Path,
    out: &mut fs::File,
    cancel: &AtomicBool,
    pct: &AtomicU8,
) -> io::Result<()> {
    if download_encoding::source_url(url).is_empty() {
        return Err(io::Error::other("This source cannot be downloaded again."));
    }
    unsafe {
        let session = internet(InternetOpenW(
            w!("Silune"),
            INTERNET_OPEN_TYPE_PRECONFIG.0,
            PCWSTR::null(),
            PCWSTR::null(),
            0,
        ))?;
        let timeout = 10000u32;
        for option in [
            INTERNET_OPTION_CONNECT_TIMEOUT,
            INTERNET_OPTION_RECEIVE_TIMEOUT,
        ] {
            let _ = InternetSetOptionW(
                Some(session.0),
                option,
                Some((&raw const timeout).cast()),
                4,
            );
        }
        let response = internet(InternetOpenUrlW(
            session.0,
            PCWSTR(wide(url).as_ptr()),
            None,
            INTERNET_FLAG_NO_COOKIES
                | INTERNET_FLAG_NO_AUTH
                | INTERNET_FLAG_NO_UI
                | INTERNET_FLAG_NO_CACHE_WRITE
                | INTERNET_FLAG_RELOAD,
            None,
        ))?;
        let number = |query| -> io::Result<u32> {
            let (mut value, mut len) = (0u32, 4u32);
            HttpQueryInfoW(
                response.0,
                query | HTTP_QUERY_FLAG_NUMBER,
                Some((&raw mut value).cast()),
                &mut len,
                None,
            )
            .map_err(io::Error::other)?;
            Ok(value)
        };
        let status = number(HTTP_QUERY_STATUS_CODE)?;
        if status != 200 {
            return Err(io::Error::other(format!(
                "HTTP {status}. Use the saved original or download again from the site."
            )));
        }
        let header = |key| {
            let mut value = [0u16; 256];
            let mut length = std::mem::size_of_val(&value) as u32;
            HttpQueryInfoW(
                response.0,
                key,
                Some(value.as_mut_ptr().cast()),
                &mut length,
                None,
            )
            .ok()?;
            Some(String::from_utf16_lossy(&value[..length as usize / 2]))
        };
        let mime = header(HTTP_QUERY_CONTENT_TYPE)
            .unwrap_or_default()
            .to_ascii_lowercase();
        let saved_html = original
            .extension()
            .and_then(|s| s.to_str())
            .is_some_and(|s| {
                ["html", "htm", "xhtml"]
                    .iter()
                    .any(|ext| s.eq_ignore_ascii_case(ext))
            });
        if !saved_html && (mime.starts_with("text/html") || mime.starts_with("application/xhtml")) {
            return Err(io::Error::other("The site returned a web page. Use the saved original or download again from the site."));
        }
        let total = header(HTTP_QUERY_CONTENT_LENGTH)
            .and_then(|s| s.trim().parse::<u64>().ok())
            .unwrap_or(0);
        stream(
            |block| {
                let mut n = 0;
                InternetReadFile(
                    response.0,
                    block.as_mut_ptr().cast(),
                    block.len() as u32,
                    &mut n,
                )
                .map_err(io::Error::other)?;
                Ok(n as usize)
            },
            out,
            total,
            cancel,
            pct,
        )
    }
}
