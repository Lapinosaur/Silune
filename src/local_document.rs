use crate::*;
use std::path::{Component, Path, PathBuf, Prefix};
use windows::Win32::UI::Shell::{
    FileOpenDialog, IFileOpenDialog, FOS_FILEMUSTEXIST, FOS_FORCEFILESYSTEM, SIGDN_FILESYSPATH,
};

fn url_from_path(path: &Path) -> Option<String> {
    let mut parts = path.components();
    let Some(Component::Prefix(prefix)) = parts.next() else {
        return None;
    };
    let Prefix::Disk(drive) = prefix.kind() else {
        return None;
    };
    if parts.next() != Some(Component::RootDir) {
        return None;
    }
    let mut url = format!("file:///{}:", drive as char);
    for part in parts {
        let Component::Normal(name) = part else {
            return None;
        };
        url.push('/');
        url.push_str(&navigation::encode_query(name.to_str()?));
    }
    Some(url)
}

/// Only ordinary absolute drive paths can be restored as local documents.
pub(crate) fn path(url: &str) -> Option<PathBuf> {
    let raw = url.split(['#', '?']).next()?.strip_prefix("file:///")?;
    if !raw.as_bytes().first()?.is_ascii_alphabetic() || raw.get(1..3)? != ":/" {
        return None;
    }
    let mut path = PathBuf::from(raw.get(..3)?);
    for segment in raw.get(3..)?.split('/') {
        let mut bytes = segment.bytes();
        let mut decoded = Vec::with_capacity(segment.len());
        while let Some(byte) = bytes.next() {
            decoded.push(if byte == b'%' {
                let high = char::from(bytes.next()?).to_digit(16)?;
                let low = char::from(bytes.next()?).to_digit(16)?;
                (high * 16 + low) as u8
            } else {
                byte
            });
        }
        let name = std::str::from_utf8(&decoded).ok()?;
        if name.is_empty()
            || name.ends_with(['.', ' '])
            || name
                .chars()
                .any(|c| c.is_control() || r#"\/:*?"<>|"#.contains(c))
        {
            return None;
        }
        path.push(name);
    }
    Some(path)
}

impl Tab {
    pub(crate) fn selected_file(&self) -> bool {
        self.local_file
            .as_deref()
            .is_some_and(|file| matches_file(file, &self.url))
    }
}

pub(crate) fn matches_file(file: &str, url: &str) -> bool {
    file.split(['?', '#']).next() == url.split(['?', '#']).next()
}

impl App {
    pub(crate) unsafe fn choose_local_file(&mut self) -> Result<()> {
        if test_session::running() {
            return Ok(());
        }
        let picker: IFileOpenDialog =
            CoCreateInstance(&FileOpenDialog, None, CLSCTX_INPROC_SERVER)?;
        picker.SetOptions(picker.GetOptions()? | FOS_FORCEFILESYSTEM | FOS_FILEMUSTEXIST)?;
        picker.SetTitle(w!("Open file"))?;
        match picker.Show(Some(self.hwnd)) {
            Err(e) if e.code() == HRESULT::from_win32(ERROR_CANCELLED.0) => return Ok(()),
            result => result?,
        }
        let selected =
            webview2_com::take_pwstr(picker.GetResult()?.GetDisplayName(SIGDN_FILESYSPATH)?);
        let url = url_from_path(Path::new(&selected))
            .filter(|url| path(url).is_some())
            .ok_or_else(|| Error::new(E_INVALIDARG, "Choose a file on a local drive."))?;
        self.add_selected_file(url)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn local_paths_round_trip_and_remain_scoped() {
        let original = Path::new(r"C:\My files\été #100%.html");
        let url = url_from_path(original).unwrap();
        assert_eq!(path(&url).as_deref(), Some(original));
        assert!(matches_file(&url, &format!("{url}#page")));
        assert!(!matches_file(&url, "file:///C:/other.html"));
        for invalid in [
            "file://server/share/a",
            "file:///C:/../a",
            "file:///C:/a%2Fb",
            "file:///C:/%5cserver",
            "file:///C:/a%3Astream",
            "file:///C:/%00",
            "file:///C:/",
        ] {
            assert!(path(invalid).is_none(), "{invalid}");
        }
    }
}
