use crate::*;
use std::fs;
use std::io::{Read, Write};
use std::os::windows::fs::OpenOptionsExt;

const LEASE_MARK: &[u8] = b"Silune private browsing session\n";

/// Related private windows share a read lease. The last one cleans up their temporary profile.
pub struct Directory {
    path: PathBuf,
    parent: PathBuf,
    lease: Option<fs::File>,
}
impl Directory {
    pub fn create() -> Result<Self> {
        let io = |e: std::io::Error| Error::new(E_FAIL, e.to_string());
        let parent = std::env::temp_dir().canonicalize().map_err(io)?;
        let path = parent.join(format!(
            "Aeris-Private-{:032x}",
            unsafe { CoCreateGuid()? }.to_u128()
        ));
        use ring::rand::SecureRandom;
        let mut key = [0; 32];
        ring::rand::SystemRandom::new()
            .fill(&mut key)
            .map_err(|_| Error::from(E_FAIL))?;
        fs::create_dir(&path).map_err(io)?;
        let mut lease = fs::OpenOptions::new()
            .create_new(true)
            .write(true)
            .open(path.join("session.lock"))
            .map_err(io)?;
        lease
            .write_all(LEASE_MARK)
            .and_then(|_| lease.write_all(&key))
            .map_err(io)?;
        drop(lease);
        Self::join(&path, &parent).map_err(io)
    }
    fn join(path: &std::path::Path, parent: &std::path::Path) -> std::io::Result<Self> {
        let mut lease = fs::OpenOptions::new()
            .read(true)
            .share_mode(1)
            .open(path.join("session.lock"))?;
        let mut mark = [0; LEASE_MARK.len()];
        lease.read_exact(&mut mark)?;
        if mark != LEASE_MARK {
            return Err(std::io::Error::new(
                std::io::ErrorKind::InvalidData,
                "Unknown private session.",
            ));
        }
        Ok(Self {
            path: path.to_owned(),
            parent: parent.to_owned(),
            lease: Some(lease),
        })
    }
    pub(crate) fn shared(name: &str) -> Result<Self> {
        if !name
            .strip_prefix("Aeris-Private-")
            .is_some_and(|id| id.len() == 32 && id.bytes().all(|b| b.is_ascii_hexdigit()))
        {
            return Err(Error::from(E_INVALIDARG));
        }
        let parent = std::env::temp_dir()
            .canonicalize()
            .map_err(|e| Error::new(E_FAIL, e.to_string()))?;
        let path = parent.join(name);
        if path.canonicalize().ok().as_ref() != Some(&path) {
            return Err(Error::from(E_INVALIDARG));
        }
        Self::join(&path, &parent).map_err(|e| Error::new(E_FAIL, e.to_string()))
    }
    pub(super) fn tab_cipher(path: &std::path::Path) -> Option<ring::aead::LessSafeKey> {
        let bytes = fs::read(path.join("session.lock")).ok()?;
        let key = bytes.strip_prefix(LEASE_MARK)?;
        Some(ring::aead::LessSafeKey::new(
            ring::aead::UnboundKey::new(&ring::aead::AES_256_GCM, key).ok()?,
        ))
    }

    pub fn path(&self) -> &std::path::Path {
        &self.path
    }
}
impl Drop for Directory {
    fn drop(&mut self) {
        self.lease.take();
        if fs::OpenOptions::new()
            .read(true)
            .share_mode(0)
            .open(self.path.join("session.lock"))
            .is_err()
        {
            return;
        }
        if self.path.canonicalize().ok().as_deref() != Some(&self.path)
            || self.path.parent() != Some(&self.parent)
        {
            return;
        }
        // The renderer releases its cache handles shortly after the last controller closes.
        for _ in 0..40 {
            if fs::remove_dir_all(&self.path).is_ok() || !self.path.exists() {
                break;
            }
            std::thread::sleep(std::time::Duration::from_millis(75));
        }
    }
}
