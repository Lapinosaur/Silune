use crate::{
    browser::{take_string, wide},
    *,
};
use windows::Win32::UI::Shell::*;

impl App {
    pub(crate) unsafe fn pick_download(
        &self,
        args: ICoreWebView2DownloadStartingEventArgs,
        deferral: ICoreWebView2Deferral,
    ) -> Result<()> {
        let pick = || -> Result<()> {
            let suggested = take_string(|p| args.ResultFilePath(p))?;
            let picker: IFileSaveDialog =
                CoCreateInstance(&FileSaveDialog, None, CLSCTX_INPROC_SERVER)?;
            picker.SetOptions(picker.GetOptions()? | FOS_FORCEFILESYSTEM | FOS_OVERWRITEPROMPT)?;
            let suggested = std::path::Path::new(&suggested);
            if let Some(parent) = suggested.parent() {
                if let Ok(folder) = SHCreateItemFromParsingName::<_, _, IShellItem>(
                    PCWSTR(wide(&parent.to_string_lossy()).as_ptr()),
                    None,
                ) {
                    picker.SetFolder(&folder)?;
                }
            }
            if let Some(name) = suggested.file_name() {
                picker.SetFileName(PCWSTR(wide(&name.to_string_lossy()).as_ptr()))?;
            }
            picker.Show(Some(self.hwnd))?;
            let file =
                webview2_com::take_pwstr(picker.GetResult()?.GetDisplayName(SIGDN_FILESYSPATH)?);
            args.SetResultFilePath(PCWSTR(wide(&file).as_ptr()))
        };
        let result = pick();
        let cancel = if result.is_err() {
            args.SetCancel(true)
        } else {
            Ok(())
        };
        deferral.Complete()?;
        cancel?;
        match result {
            Err(e) if e.code() == HRESULT::from_win32(ERROR_CANCELLED.0) => Ok(()),
            result => result,
        }
    }
    pub(crate) unsafe fn profile(&self) -> Result<ICoreWebView2Profile> {
        self.current()
            .and_then(|t| t.web.as_ref())
            .ok_or_else(|| Error::new(E_FAIL, "The browser profile is still starting."))?
            .cast::<ICoreWebView2_13>()?
            .Profile()
    }
    pub(crate) unsafe fn download_folder(&self) -> Result<String> {
        let profile = self.profile()?;
        take_string(|p| profile.DefaultDownloadFolderPath(p))
    }
    pub(crate) unsafe fn choose_download_folder(&mut self) -> Result<()> {
        let profile = self.profile()?;
        if let Some(path) = self.folder_picker(
            w!("Choose a download folder"),
            self.download_folder().ok().as_deref(),
        )? {
            profile.SetDefaultDownloadFolderPath(PCWSTR(wide(&path).as_ptr()))?;
            self.invalidate();
        }
        Ok(())
    }
    pub(crate) unsafe fn folder_picker(
        &self,
        title: PCWSTR,
        current: Option<&str>,
    ) -> Result<Option<String>> {
        let picker: IFileOpenDialog =
            CoCreateInstance(&FileOpenDialog, None, CLSCTX_INPROC_SERVER)?;
        picker.SetOptions(
            picker.GetOptions()? | FOS_PICKFOLDERS | FOS_FORCEFILESYSTEM | FOS_PATHMUSTEXIST,
        )?;
        picker.SetTitle(title)?;
        if let Some(current) = current {
            if let Ok(folder) = SHCreateItemFromParsingName::<_, _, IShellItem>(
                PCWSTR(wide(current).as_ptr()),
                None,
            ) {
                picker.SetFolder(&folder)?;
            }
        }
        match picker.Show(Some(self.hwnd)) {
            Err(e) if e.code() == HRESULT::from_win32(ERROR_CANCELLED.0) => return Ok(None),
            result => result?,
        }
        let path = picker.GetResult()?.GetDisplayName(SIGDN_FILESYSPATH)?;
        Ok(Some(webview2_com::take_pwstr(path)))
    }
}
