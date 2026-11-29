use crate::*;
use windows::Win32::UI::Shell::*;

/// The Apps folder supplies installed application IDs, including Store updates.
/// Activate only the Passwords entry within Apple's registered iCloud package.
fn password_app_id(parsing_name: &str) -> Option<&str> {
    let id = parsing_name.rsplit(['\\', '/']).next()?;
    let (package, app) = id.split_once('!')?;
    (package.eq_ignore_ascii_case("AppleInc.iCloud_nzyj5cx40ttqa")
        && app.eq_ignore_ascii_case("iCloudPasswords"))
    .then_some(id)
}
unsafe fn installed_passwords() -> Result<Option<String>> {
    let folder: IShellItem = SHGetKnownFolderItem(&FOLDERID_AppsFolder, KF_FLAG_DEFAULT, None)?;
    let items: IEnumShellItems = folder.BindToHandler(None, &BHID_EnumItems)?;
    loop {
        let mut row = [None];
        let mut count = 0;
        items.Next(&mut row, Some(&mut count))?;
        let Some(item) = row[0].take().filter(|_| count == 1) else {
            return Ok(None);
        };
        let Ok(name) = item.GetDisplayName(SIGDN_PARENTRELATIVEPARSING) else {
            continue;
        };
        let value = name.to_string();
        CoTaskMemFree(Some(name.as_ptr().cast()));
        if let Some(id) = value.ok().as_deref().and_then(password_app_id) {
            return Ok(Some(id.to_owned()));
        }
    }
}
impl App {
    pub(crate) unsafe fn open_apple_passwords(&mut self) -> Result<()> {
        if let Some(id) = installed_passwords()? {
            let activation: IApplicationActivationManager =
                CoCreateInstance(&ApplicationActivationManager, None, CLSCTX_LOCAL_SERVER)?;
            activation.ActivateApplication(PCWSTR(wide(&id).as_ptr()), PCWSTR::null(), AO_NONE)?;
            return Ok(());
        }
        if MessageBoxW(
            Some(self.hwnd),
            w!("iCloud Passwords was not found. Open Apple's setup guide?"),
            w!("iCloud Passwords"),
            MB_YESNO | MB_DEFBUTTON2,
        ) == IDYES
        {
            self.action(Action::New(
                "https://support.apple.com/guide/icloud-windows/icw2babf5e03/icloud".into(),
            ))?;
        }
        Ok(())
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn only_apple_identity_is_accepted() {
        assert!(password_app_id("AppleInc.iCloud_nzyj5cx40ttqa!iCloudPasswords").is_some());
        assert!(password_app_id("ThirdParty.Store!iCloudPasswords").is_none());
        assert!(password_app_id("AppleInc.iCloud_nzyj5cx40ttqa!iCloudDrive").is_none());
    }
}
