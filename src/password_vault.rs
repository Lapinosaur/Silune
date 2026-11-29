#[path = "vault_delivery.rs"]
mod delivery;
use crate::*;
use rusqlite::{params, OptionalExtension};
use std::sync::mpsc::{Receiver, TryRecvError};
use windows::{
    Foundation::Uri,
    Security::Credentials::UI::{UserConsentVerificationResult, UserConsentVerifier},
    Win32::{
        Security::{Credentials::*, Cryptography::*},
        System::WinRT::IUserConsentVerifierInterop,
    },
};
use zeroize::Zeroizing;

pub const SCHEMA:&str="CREATE TABLE IF NOT EXISTS vault_accounts(profile INTEGER NOT NULL,origin TEXT NOT NULL,username TEXT NOT NULL,secret BLOB NOT NULL,PRIMARY KEY(profile,origin,username));CREATE TABLE IF NOT EXISTS vault_policy(profile INTEGER PRIMARY KEY,require_hello INTEGER NOT NULL)";
pub const TIMER: usize = 0x5a15;

fn https_origin(url: &str) -> Option<String> {
    let uri = Uri::CreateUri(&HSTRING::from(url)).ok()?;
    if uri.SchemeName().ok()? != "https" || !uri.UserName().ok()?.is_empty() {
        return None;
    }
    let host = uri.Host().ok()?.to_string().to_ascii_lowercase();
    if host.is_empty() {
        return None;
    }
    let port = uri.Port().ok()?;
    Some(if port <= 0 || port == 443 {
        format!("https://{host}")
    } else {
        format!("https://{host}:{port}")
    })
}
#[derive(Clone)]
pub(crate) struct Account {
    profile: i64,
    origin: String,
    user: String,
}
impl Account {
    fn entropy(&self) -> Vec<u8> {
        serde_json::to_vec(&(self.profile, &self.origin, &self.user)).unwrap()
    }
}
unsafe fn protect(account: &Account, data: &[u8], encrypt: bool) -> Result<Zeroizing<Vec<u8>>> {
    fn blob(data: &[u8]) -> CRYPT_INTEGER_BLOB {
        CRYPT_INTEGER_BLOB {
            cbData: data.len() as u32,
            pbData: data.as_ptr() as *mut _,
        }
    }
    let entropy = account.entropy();
    let input = blob(data);
    let extra = blob(&entropy);
    let mut output = CRYPT_INTEGER_BLOB::default();
    if encrypt {
        CryptProtectData(
            &input,
            w!("Silune saved sign-in"),
            Some(&extra),
            None,
            None,
            CRYPTPROTECT_UI_FORBIDDEN,
            &mut output,
        )?
    } else {
        CryptUnprotectData(
            &input,
            None,
            Some(&extra),
            None,
            None,
            CRYPTPROTECT_UI_FORBIDDEN,
            &mut output,
        )?
    }
    let buffer = std::slice::from_raw_parts_mut(output.pbData, output.cbData as usize);
    let result = Zeroizing::new(buffer.to_vec());
    zeroize::Zeroize::zeroize(buffer);
    let _ = LocalFree(Some(HLOCAL(output.pbData.cast())));
    Ok(result)
}
fn verified(outcome: UserConsentVerificationResult) -> bool {
    outcome == UserConsentVerificationResult::Verified
}
enum Request {
    Policy(i64, bool),
    Fill(u64, Account),
    Remove(Account),
}
pub struct Pending {
    request: Request,
    reply: Receiver<bool>,
}
impl App {
    pub(crate) fn vault_hello(&self) -> bool {
        self.library
            .query_row(
                "SELECT require_hello FROM vault_policy WHERE profile=?",
                [self.spaces.profile],
                |r| r.get(0),
            )
            .optional()
            .map(|v| v.unwrap_or(false))
            .unwrap_or(true)
    }
    fn vault_origin(&self) -> Option<String> {
        self.current().and_then(|t| https_origin(&t.url))
    }
    pub(crate) unsafe fn vault_policy(&mut self) -> Result<()> {
        self.authorize_vault(Request::Policy(self.spaces.profile, !self.vault_hello()))
    }
    unsafe fn authorize_vault(&mut self, request: Request) -> Result<()> {
        if self.vault_pending.is_some() || self.private_folder.is_some() {
            return Ok(());
        }
        let hwnd = self.hwnd.0 as usize;
        let (send, reply) = std::sync::mpsc::channel();
        std::thread::spawn(move || {
            let result = (|| -> Result<bool> {
                let initialized = CoInitializeEx(None, COINIT_MULTITHREADED);
                initialized.ok()?;
                struct Apartment;
                impl Drop for Apartment {
                    fn drop(&mut self) {
                        unsafe { CoUninitialize() }
                    }
                }
                let _apartment = Apartment;
                let interop =
                    windows::core::factory::<UserConsentVerifier, IUserConsentVerifierInterop>()?;
                let task: windows_future::IAsyncOperation<UserConsentVerificationResult> = interop
                    .RequestVerificationForWindowAsync(
                        HWND(hwnd as *mut _),
                        &HSTRING::from("Verify your identity for Silune saved sign-ins."),
                    )?;
                Ok(verified(task.join()?))
            })();
            let _ = send.send(result.unwrap_or(false));
        });
        self.vault_pending = Some(Pending { request, reply });
        SetTimer(Some(self.hwnd), TIMER, 150, None);
        Ok(())
    }
    pub(crate) unsafe fn finish_vault_auth(&mut self) -> Result<()> {
        let Some(pending) = self.vault_pending.as_ref() else {
            return Ok(());
        };
        let granted = match pending.reply.try_recv() {
            Ok(ok) => ok,
            Err(TryRecvError::Empty) => return Ok(()),
            Err(TryRecvError::Disconnected) => false,
        };
        let pending = self.vault_pending.take().unwrap();
        let _ = KillTimer(Some(self.hwnd), TIMER);
        if !granted {
            self.status = "Windows Hello did not verify this request.".into();
            self.invalidate();
            return Ok(());
        }
        match pending.request {
            Request::Policy(profile, on) if self.spaces.profile == profile => {
                self.library
                    .execute(
                        "INSERT OR REPLACE INTO vault_policy VALUES(?,?)",
                        params![profile, on],
                    )
                    .map_err(spaces::database_error)?;
            }
            Request::Fill(id, account) => self.fill_account(id, &account)?,
            Request::Remove(account) if self.spaces.profile == account.profile => {
                self.remove_account(&account)?
            }
            _ => {}
        }
        self.invalidate();
        Ok(())
    }
    pub(crate) unsafe fn fill_saved_sign_in(&mut self) -> Result<()> {
        if self.private_folder.is_some() {
            return Ok(());
        }
        let Some(site) = self.vault_origin() else {
            return Ok(());
        };
        let Some(tab) = self.current() else {
            return Ok(());
        };
        let profile = tab.profile;
        let id = tab.id;
        let users = {
            let mut stmt=self.library.prepare("SELECT username FROM vault_accounts WHERE profile=? AND origin=? ORDER BY username").map_err(spaces::database_error)?;
            let rows = stmt
                .query_map(params![profile, site], |r| r.get(0))
                .map_err(spaces::database_error)?;
            rows.collect::<rusqlite::Result<Vec<String>>>()
                .map_err(spaces::database_error)?
        };
        if users.is_empty() {
            self.status = "No saved sign-in for this site.".into();
            self.invalidate();
            return Ok(());
        }
        let index = if users.len() == 1 {
            0
        } else {
            let Some(i) =
                self.choose(self.left() + 20., 60., users.iter().map(String::as_str), "")?
            else {
                return Ok(());
            };
            i
        };
        let a = Account {
            profile,
            origin: site,
            user: users[index].clone(),
        };
        if self.vault_hello() {
            self.authorize_vault(Request::Fill(id, a))
        } else {
            self.fill_account(id, &a)
        }
    }
    pub(crate) unsafe fn open_vault(&mut self, x: f32, y: f32) -> Result<()> {
        if self.private_folder.is_some() {
            return Ok(());
        }
        let profile = self.spaces.profile;
        let current = self.vault_origin();
        let accounts = {
            let mut s=self.library.prepare("SELECT origin,username FROM vault_accounts WHERE profile=? ORDER BY origin,username").map_err(spaces::database_error)?;
            let rows = s
                .query_map([profile], |r| {
                    Ok(Account {
                        profile,
                        origin: r.get(0)?,
                        user: r.get(1)?,
                    })
                })
                .map_err(spaces::database_error)?;
            rows.collect::<rusqlite::Result<Vec<_>>>()
                .map_err(spaces::database_error)?
        };
        let mut names = Vec::new();
        if let Some(site) = &current {
            names.push(format!("Save a sign-in for {site}…"));
        }
        names.push("Add a sign-in for another site…".into());
        let offset = names.len();
        names.extend(
            accounts
                .iter()
                .map(|a| format!("{} · {}", a.origin, a.user)),
        );
        let Some(index) = self.choose(x, y, names.iter().map(String::as_str), "")? else {
            return Ok(());
        };
        if index < offset {
            if index == 0 {
                if let Some(site) = current {
                    return self.add_account(profile, site);
                }
            }
            return self.ask_name(NameTarget::VaultSite(profile), "https://");
        }
        let account = accounts[index - offset].clone();
        let same = current.as_ref() == Some(&account.origin);
        let actions = if same {
            &["Fill on this page", "Remove saved sign-in…"][..]
        } else {
            &["Remove saved sign-in…"][..]
        };
        let Some(action) = self.choose(x, y, actions.iter().copied(), "")? else {
            return Ok(());
        };
        if same && action == 0 {
            let id = self.current().unwrap().id;
            if self.vault_hello() {
                self.authorize_vault(Request::Fill(id, account))?
            } else {
                self.fill_account(id, &account)?
            }
        } else if MessageBoxW(
            Some(self.hwnd),
            w!("Remove this saved sign-in from this browser profile?"),
            w!("Saved sign-ins"),
            MB_YESNO | MB_DEFBUTTON2,
        ) == IDYES
        {
            if self.vault_hello() {
                self.authorize_vault(Request::Remove(account))?
            } else {
                self.remove_account(&account)?
            }
        }
        Ok(())
    }
    fn remove_account(&self, a: &Account) -> Result<()> {
        self.library
            .execute(
                "DELETE FROM vault_accounts WHERE profile=? AND origin=? AND username=?",
                params![a.profile, a.origin, a.user],
            )
            .map_err(spaces::database_error)?;
        Ok(())
    }
    pub(crate) fn vault_summary(&self) -> components::Value {
        let count: i64 = self
            .library
            .query_row(
                "SELECT count(*) FROM vault_accounts WHERE profile=?",
                [self.spaces.profile],
                |r| r.get(0),
            )
            .unwrap_or(0);
        components::Value::Text(match count {
            0 => "No sign-ins · Add…".into(),
            1 => "1 sign-in · Manage…".into(),
            n => format!("{n} sign-ins · Manage…"),
        })
    }
    pub(crate) unsafe fn add_vault_site(&mut self, profile: i64, input: &str) -> Result<()> {
        if profile != self.spaces.profile || self.private_folder.is_some() {
            return Ok(());
        }
        let value = input.trim();
        let url = if value.contains("://") {
            value.to_owned()
        } else {
            format!("https://{value}")
        };
        let Some(site) = https_origin(&url) else {
            self.status = "Enter an HTTPS website address.".into();
            return self.ask_name(NameTarget::VaultSite(profile), value);
        };
        self.add_account(profile, site)
    }
    unsafe fn add_account(&self, profile: i64, origin: String) -> Result<()> {
        let target = wide(&origin);
        let message = wide(&format!(
            "Save an account for {origin} in this Silune profile."
        ));
        let info = CREDUI_INFOW {
            cbSize: size_of::<CREDUI_INFOW>() as u32,
            hwndParent: self.hwnd,
            pszMessageText: PCWSTR(message.as_ptr()),
            pszCaptionText: w!("Saved sign-ins"),
            ..Default::default()
        };
        let mut name = vec![0u16; 514];
        let mut secret = Zeroizing::new(vec![0u16; 256]);
        let code = CredUIPromptForCredentialsW(
            Some(&info),
            PCWSTR(target.as_ptr()),
            None,
            0,
            &mut name,
            &mut secret,
            None,
            CREDUI_FLAGS_ALWAYS_SHOW_UI
                | CREDUI_FLAGS_GENERIC_CREDENTIALS
                | CREDUI_FLAGS_DO_NOT_PERSIST,
        );
        if code == ERROR_CANCELLED {
            return Ok(());
        }
        code.ok()?;
        let end = |v: &[u16]| v.iter().position(|&c| c == 0).unwrap_or(v.len());
        let user = String::from_utf16_lossy(&name[..end(&name)]);
        if user.is_empty() || end(&secret) == 0 {
            return Ok(());
        }
        let account = Account {
            profile,
            origin,
            user,
        };
        let plain = Zeroizing::new(
            String::from_utf16(&secret[..end(&secret)]).map_err(|_| Error::from(E_INVALIDARG))?,
        );
        let sealed = protect(&account, plain.as_bytes(), true)?;
        let exists:bool=self.library.query_row("SELECT EXISTS(SELECT 1 FROM vault_accounts WHERE profile=? AND origin=? AND username=?)",params![profile,account.origin,account.user],|r|r.get(0)).map_err(spaces::database_error)?;
        if exists {
            MessageBoxW(Some(self.hwnd),w!("This account is already saved. Remove the existing sign-in before replacing it."),w!("Saved sign-ins"),MB_OK);
            return Ok(());
        }
        self.library
            .execute(
                "INSERT INTO vault_accounts VALUES(?,?,?,?)",
                params![profile, account.origin, account.user, sealed.as_slice()],
            )
            .map_err(spaces::database_error)?;
        Ok(())
    }
    unsafe fn fill_account(&mut self, id: u64, a: &Account) -> Result<()> {
        let Some(tab) = self.current().filter(|t| {
            t.id == id && t.profile == a.profile && https_origin(&t.url).as_ref() == Some(&a.origin)
        }) else {
            return Ok(());
        };
        let Some(web) = tab.web.clone() else {
            return Ok(());
        };
        delivery::start(&web, self.hwnd, id, a.clone())
    }
    pub(crate) unsafe fn finish_vault_fill(
        &mut self,
        id: u64,
        a: Account,
        object: String,
    ) -> Result<()> {
        let Some(tab) = self.current().filter(|t| {
            t.id == id && t.profile == a.profile && https_origin(&t.url).as_ref() == Some(&a.origin)
        }) else {
            return Ok(());
        };
        let Some(web) = tab.web.clone() else {
            return Ok(());
        };
        let data: Option<Vec<u8>> = self
            .library
            .query_row(
                "SELECT secret FROM vault_accounts WHERE profile=? AND origin=? AND username=?",
                params![a.profile, a.origin, a.user],
                |r| r.get(0),
            )
            .optional()
            .map_err(spaces::database_error)?;
        let Some(data) = data else { return Ok(()) };
        let bytes = protect(&a, &data, false)?;
        let pass = std::str::from_utf8(&bytes).map_err(|_| Error::from(E_INVALIDARG))?;
        delivery::deliver(&web, self.hwnd, id, object, &a, pass)
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn cancelled_or_unavailable_hello_never_authorizes_a_fill() {
        for result in [
            UserConsentVerificationResult::Canceled,
            UserConsentVerificationResult::DeviceNotPresent,
            UserConsentVerificationResult::NotConfiguredForUser,
            UserConsentVerificationResult::RetriesExhausted,
        ] {
            assert!(!verified(result));
        }
        assert!(verified(UserConsentVerificationResult::Verified));
    }
    #[test]
    fn origin_scopes_include_port() {
        assert_eq!(
            https_origin("https://example.test:8443/a").as_deref(),
            Some("https://example.test:8443")
        );
        assert!(https_origin("http://example.test/").is_none());
    }
    #[test]
    fn protected_fixture_is_bound_to_the_account() {
        unsafe {
            let mut a = Account {
                profile: 7,
                origin: "https://fiction.test".into(),
                user: "fixture".into(),
            };
            let original = b"synthetic test string";
            let encrypted = protect(&a, original, true).unwrap();
            assert_ne!(encrypted.as_slice(), original);
            assert_eq!(protect(&a, &encrypted, false).unwrap().as_slice(), original);
            a.profile += 1;
            assert!(protect(&a, &encrypted, false).is_err());
        }
    }
}
