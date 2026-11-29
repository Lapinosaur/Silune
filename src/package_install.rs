use crate::*;

use std::{
    fs,
    io::{self, Read},
    path::Path,
    sync::mpsc::{Receiver, TryRecvError},
};
use webview2_com::ProfileAddBrowserExtensionCompletedHandler;
use windows::Win32::{
    Networking::WinInet::*,
    UI::Shell::{Common::COMDLG_FILTERSPEC, *},
};

pub struct Job {
    profile: i64,
    receiver: Receiver<io::Result<crx::Package>>,
}
pub enum Source {
    Local(PathBuf),
    Store(String, String),
}

pub(crate) struct Internet(pub(crate) *mut std::ffi::c_void);
impl Drop for Internet {
    fn drop(&mut self) {
        unsafe {
            let _ = InternetCloseHandle(self.0);
        }
    }
}
pub(crate) fn internet(handle: *mut std::ffi::c_void) -> io::Result<Internet> {
    if handle.is_null() {
        Err(io::Error::last_os_error())
    } else {
        Ok(Internet(handle))
    }
}
pub fn download(id: &str, version: &str) -> io::Result<Vec<u8>> {
    if !crx::valid_id(id)
        || !version
            .split('.')
            .all(|n| !n.is_empty() && n.bytes().all(|c| c.is_ascii_digit()))
    {
        return Err(io::Error::other("Invalid Web Store request."));
    }
    let url=wide(&format!("https://clients2.google.com/service/update2/crx?response=redirect&acceptformat=crx3&prodversion={version}&x=id%3D{id}%26installsource%3Dondemand%26uc"));
    unsafe {
        let session = internet(InternetOpenW(
            w!("Silune"),
            INTERNET_OPEN_TYPE_PRECONFIG.0,
            PCWSTR::null(),
            PCWSTR::null(),
            0,
        ))?;
        let flags = INTERNET_FLAG_NO_COOKIES
            | INTERNET_FLAG_NO_AUTH
            | INTERNET_FLAG_NO_UI
            | INTERNET_FLAG_NO_CACHE_WRITE
            | INTERNET_FLAG_RELOAD;
        let response = internet(InternetOpenUrlW(
            session.0,
            PCWSTR(url.as_ptr()),
            None,
            flags,
            None,
        ))?;
        let mut status = 0u32;
        let mut size = 4u32;
        HttpQueryInfoW(
            response.0,
            HTTP_QUERY_STATUS_CODE | HTTP_QUERY_FLAG_NUMBER,
            Some((&mut status as *mut u32).cast()),
            &mut size,
            None,
        )
        .map_err(io::Error::other)?;
        if status != 200 {
            return Err(io::Error::other(format!(
                "The Chrome Web Store returned HTTP {status}."
            )));
        }
        let mut bytes = Vec::new();
        let mut block = [0u8; 32768];
        loop {
            let mut read = 0;
            InternetReadFile(
                response.0,
                block.as_mut_ptr().cast(),
                block.len() as u32,
                &mut read,
            )
            .map_err(io::Error::other)?;
            if read == 0 {
                return Ok(bytes);
            }
            if bytes.len() + read as usize > crx::MAX_FILE {
                return Err(io::Error::other("The extension package exceeds 64 MiB."));
            }
            bytes.extend_from_slice(&block[..read as usize]);
        }
    }
}
fn prepare(source: Source, root: &Path) -> io::Result<crx::Package> {
    let bytes;
    let expected = match &source {
        Source::Local(file) => {
            let mut data = Vec::new();
            fs::File::open(file)?
                .take(crx::MAX_FILE as u64 + 1)
                .read_to_end(&mut data)?;
            bytes = data;
            None
        }
        Source::Store(id, version) => {
            bytes = download(id, version)?;
            Some(id.as_str())
        }
    };
    crx::verify(&bytes, expected)?.extract(root)
}

impl App {
    pub(crate) fn package_busy(&self) -> bool {
        self.package_job.is_some() || self.package_committing
    }
    fn package_root(&self, profile: i64) -> Result<PathBuf> {
        let base = if let Some(dir) = &self.private_folder {
            dir.join("Packages")
        } else if self.smoke.is_some() {
            smoke_file().with_file_name("Packages")
        } else {
            PathBuf::from(std::env::var_os("LOCALAPPDATA").ok_or_else(|| Error::from(E_FAIL))?)
                .join("AerisPrototype")
                .join("Packages")
        };
        Ok(base.join(profile.to_string()))
    }
    pub(crate) fn forget_package(&self, profile: i64, id: &str) -> Result<()> {
        if !crx::valid_id(id) {
            return Ok(());
        }
        let root = self.package_root(profile)?;
        let path = root.join(id);
        if path.exists() {
            let _lock = match crx::lock(&root, id) {
                Ok(lock) => lock,
                Err(e) if e.raw_os_error() == Some(32) => return Ok(()),
                Err(e) => return Err(Error::new(E_FAIL, e.to_string())),
            };
            fs::remove_dir_all(path).map_err(|e| Error::new(E_FAIL, e.to_string()))?;
        }
        Ok(())
    }
    pub(crate) unsafe fn package_menu(&mut self, x: f32, y: f32) -> Result<()> {
        match self.choose(
            x,
            y,
            ["From a CRX file…", "From the Chrome Web Store…"].into_iter(),
            "",
        )? {
            Some(0) => {
                let picker: IFileOpenDialog =
                    CoCreateInstance(&FileOpenDialog, None, CLSCTX_INPROC_SERVER)?;
                picker
                    .SetOptions(picker.GetOptions()? | FOS_FORCEFILESYSTEM | FOS_FILEMUSTEXIST)?;
                picker.SetTitle(w!("Install signed extension"))?;
                picker.SetFileTypes(&[COMDLG_FILTERSPEC {
                    pszName: w!("Chrome extension package"),
                    pszSpec: w!("*.crx"),
                }])?;
                match picker.Show(Some(self.hwnd)) {
                    Err(e) if e.code() == HRESULT::from_win32(ERROR_CANCELLED.0) => return Ok(()),
                    other => other?,
                }
                let path = picker.GetResult()?.GetDisplayName(SIGDN_FILESYSPATH)?;
                let path = webview2_com::take_pwstr(path);
                self.start_package(Source::Local(path.into()))
            }
            Some(1) => self.ask_name(
                NameTarget::StoreExtension,
                "Paste a Chrome Web Store link or extension ID",
            ),
            _ => Ok(()),
        }
    }
    pub(crate) unsafe fn store_package(&mut self, text: &str) -> Result<()> {
        let id = crx::store_id(text).ok_or_else(|| {
            Error::new(
                E_INVALIDARG,
                "Enter a Chrome Web Store detail URL or a 32-letter extension ID.",
            )
        })?;
        let env = self.env.as_ref().ok_or_else(|| Error::from(E_POINTER))?;
        let version = browser::take_string(|p| env.BrowserVersionString(p))?;
        self.start_package(Source::Store(
            id.into(),
            version.split_whitespace().next().unwrap_or("").to_owned(),
        ))
    }
    pub(crate) unsafe fn start_package(&mut self, source: Source) -> Result<()> {
        if self.package_busy() {
            return Err(Error::new(
                E_FAIL,
                "An extension installation is in progress.",
            ));
        }
        let profile = self.spaces.store;
        let root = self.package_root(profile)?;
        let (sender, receiver) = std::sync::mpsc::channel();
        std::thread::Builder::new()
            .name("extension-package".into())
            .spawn(move || {
                let _ = sender.send(prepare(source, &root));
            })
            .map_err(|e| Error::new(E_FAIL, e.to_string()))?;
        self.package_job = Some(Job { profile, receiver });
        SetTimer(Some(self.hwnd), 6, 100, None);
        self.status = "Checking the extension package…".into();
        self.invalidate();
        Ok(())
    }
    pub(crate) unsafe fn poll_package(&mut self) -> Result<()> {
        let Some(job) = self.package_job.as_ref() else {
            return Ok(());
        };
        let result = match job.receiver.try_recv() {
            Ok(r) => r,
            Err(TryRecvError::Empty) => return Ok(()),
            Err(_) => Err(io::Error::other("The package check stopped.")),
        };
        let profile = job.profile;
        self.package_job = None;
        self.store_offer.layout(self);
        let _ = KillTimer(Some(self.hwnd), 6);
        let package = result.map_err(|e| Error::new(E_FAIL, e.to_string()))?;
        if profile != self.spaces.store {
            return Err(Error::new(
                E_FAIL,
                "The active profile changed. Choose the package again in its destination profile.",
            ));
        }
        let manifest = &package.manifest;
        let name = manifest["name"].as_str().unwrap_or("Extension");
        let mut requested = Vec::new();
        for key in [
            "permissions",
            "host_permissions",
            "optional_permissions",
            "optional_host_permissions",
        ] {
            requested.extend(
                manifest[key]
                    .as_array()
                    .into_iter()
                    .flatten()
                    .filter_map(serde_json::Value::as_str),
            );
        }
        for entry in manifest["content_scripts"].as_array().into_iter().flatten() {
            requested.extend(
                entry["matches"]
                    .as_array()
                    .into_iter()
                    .flatten()
                    .filter_map(serde_json::Value::as_str),
            );
        }
        requested.sort_unstable();
        requested.dedup();
        let access = if requested.is_empty() {
            "No additional permissions".into()
        } else {
            requested.join(", ")
        };
        if self.smoke.is_none() && MessageBoxW(Some(self.hwnd),PCWSTR(wide(&format!("Install {name} in this profile?\n\nVerified extension ID  {}\n\nRequested capabilities and sites\n{access}",package.id)).as_ptr()),w!("Install signed extension"),MB_YESNO|MB_DEFBUTTON2)!=IDYES {return Ok(());}
        let hwnd = self.hwnd;
        let native = self.profile()?.cast::<ICoreWebView2Profile7>()?;
        let installer = native.clone();
        let mut pending = Some(package);
        self.package_committing = true;
        let result = native.GetBrowserExtensions(
            &webview2_com::ProfileGetBrowserExtensionsCompletedHandler::create(Box::new(
                move |status, list| {
                    let Some(package) = pending.take() else {
                        return Ok(());
                    };
                    let result = (|| {
                        status?;
                        let list = list.ok_or_else(|| Error::from(E_POINTER))?;
                        let mut count = 0;
                        list.Count(&mut count)?;
                        for i in 0..count {
                            let ext = list.GetValueAtIndex(i)?;
                            if browser::take_string(|p| ext.Id(p))? == package.id {
                                return Err(Error::new(
                                    E_FAIL,
                                    "This extension is already installed in this profile.",
                                ));
                            }
                        }
                        install_verified(hwnd, profile, &installer, package)
                    })();
                    if let Err(e) = result {
                        emit(hwnd, Event::PackageFinished(profile, Err(e)));
                    }
                    Ok(())
                },
            )),
        );
        if result.is_err() {
            self.package_committing = false;
        }
        self.store_offer.layout(self);
        result
    }
}

unsafe fn install_verified(
    hwnd: HWND,
    profile: i64,
    native: &ICoreWebView2Profile7,
    mut package: crx::Package,
) -> Result<()> {
    package
        .publish()
        .map_err(|e| Error::new(E_FAIL, e.to_string()))?;
    let folder = wide(&package.folder.to_string_lossy());
    native.AddBrowserExtension(
        PCWSTR(folder.as_ptr()),
        &ProfileAddBrowserExtensionCompletedHandler::create(Box::new(move |status, handle| {
            let result = status
                .and_then(|_| handle.ok_or_else(|| Error::from(E_POINTER)))
                .and_then(|ext| {
                    if browser::take_string(|p| ext.Id(p))? == package.id {
                        package.installed();
                        Ok(())
                    } else {
                        ext.Remove(
                            &webview2_com::BrowserExtensionRemoveCompletedHandler::create(
                                Box::new(|_| Ok(())),
                            ),
                        )?;
                        Err(Error::new(
                            E_FAIL,
                            "The runtime extension ID does not match the signing key.",
                        ))
                    }
                });
            emit(hwnd, Event::PackageFinished(profile, result));
            Ok(())
        })),
    )
}
