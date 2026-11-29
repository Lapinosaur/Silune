use crate::*;
use std::fs;

/// This guard owns exactly one freshly created directory under the system temp directory.
pub struct Directory {
    path: PathBuf,
    parent: PathBuf,
}
impl Directory {
    pub fn create() -> Result<Self> {
        let io = |e: std::io::Error| Error::new(E_FAIL, e.to_string());
        let parent = std::env::temp_dir().canonicalize().map_err(io)?;
        let path = parent.join(format!(
            "Aeris-Private-{:032x}",
            unsafe { CoCreateGuid()? }.to_u128()
        ));
        fs::create_dir(&path).map_err(io)?;
        Ok(Self { path, parent })
    }
    pub fn path(&self) -> &std::path::Path {
        &self.path
    }
}
impl Drop for Directory {
    fn drop(&mut self) {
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
