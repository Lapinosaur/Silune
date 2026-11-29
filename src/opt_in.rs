use crate::package_install::internet;
use crate::*;
use std::{
    io,
    sync::mpsc::{Receiver, TryRecvError},
};
use windows::Win32::Networking::WinInet::*;

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum List {
    News,
    Beta,
}
impl List {
    pub fn label(self) -> &'static str {
        match self {
            Self::News => "News by email",
            Self::Beta => "Search for iPhone beta",
        }
    }
    fn path(self) -> &'static str {
        match self {
            Self::News => "/api/mac-list",
            Self::Beta => "/api/ios-beta",
        }
    }
    fn key(self) -> &'static str {
        match self {
            Self::News => "subscribed_news",
            Self::Beta => "requested_iphone_beta",
        }
    }
    fn payload(self, email: &str) -> serde_json::Value {
        match self {
            Self::News => {
                serde_json::json!({"source":"app-settings","email":email,"arch":"windows-x64"})
            }
            Self::Beta => serde_json::json!({"source":"app-settings","email":email}),
        }
    }
    pub fn value(self, app: &App) -> components::Value {
        let joined = app
            .library
            .query_row(
                "SELECT value FROM desktop_settings WHERE key=?",
                [self.key()],
                |r| r.get::<_, bool>(0),
            )
            .unwrap_or(false);
        components::Value::Text(
            if joined {
                "Requested"
            } else if app.opt_in.as_ref().is_some_and(|j| j.0 == self) {
                "Sending…"
            } else {
                "Enter email…"
            }
            .into(),
        )
    }
}
pub type Job = (List, Receiver<io::Result<()>>);
fn email(text: &str) -> Option<String> {
    let s = text.trim().to_lowercase();
    let (local, domain) = s.split_once('@')?;
    if s.len() > 254
        || local.is_empty()
        || local.len() > 64
        || s.chars()
            .any(|c| c.is_whitespace() || c.is_control() || "<>[](),;:\\\"".contains(c))
        || !domain.contains('.')
        || !domain.split('.').all(|p| {
            !p.is_empty()
                && p.bytes().all(|c| c.is_ascii_alphanumeric() || c == b'-')
                && !p.starts_with('-')
                && !p.ends_with('-')
        })
    {
        None
    } else {
        Some(s)
    }
}
fn send(list: List, email: String) -> io::Result<()> {
    let body = serde_json::to_vec(&list.payload(&email))?;
    unsafe {
        let session = internet(InternetOpenW(
            w!("Silune"),
            INTERNET_OPEN_TYPE_PRECONFIG.0,
            None,
            None,
            0,
        ))?;
        let limit = 15000u32;
        for option in [
            INTERNET_OPTION_CONNECT_TIMEOUT,
            INTERNET_OPTION_SEND_TIMEOUT,
            INTERNET_OPTION_RECEIVE_TIMEOUT,
        ] {
            InternetSetOptionW(
                Some(session.0),
                option,
                Some((&limit as *const u32).cast()),
                4,
            )?;
        }
        let host = internet(InternetConnectW(
            session.0,
            w!("searchbrowser.app"),
            443,
            None,
            None,
            INTERNET_SERVICE_HTTP,
            0,
            None,
        ))?;
        let flags = INTERNET_FLAG_SECURE
            | INTERNET_FLAG_NO_AUTO_REDIRECT
            | INTERNET_FLAG_NO_COOKIES
            | INTERNET_FLAG_NO_AUTH
            | INTERNET_FLAG_NO_CACHE_WRITE
            | INTERNET_FLAG_RELOAD;
        let req = internet(HttpOpenRequestW(
            host.0,
            w!("POST"),
            PCWSTR(wide(list.path()).as_ptr()),
            None,
            None,
            None,
            flags,
            None,
        ))?;
        let headers: Vec<_> = "Content-Type: application/json\r\nAccept-Language: en\r\n"
            .encode_utf16()
            .collect();
        HttpSendRequestW(
            req.0,
            Some(&headers),
            Some(body.as_ptr().cast()),
            body.len() as u32,
        )?;
        let mut status = 0u32;
        HttpQueryInfoW(
            req.0,
            HTTP_QUERY_STATUS_CODE | HTTP_QUERY_FLAG_NUMBER,
            Some((&mut status as *mut u32).cast()),
            &mut 4,
            None,
        )?;
        if !(200..300).contains(&status) {
            return Err(io::Error::other(format!(
                "Search returned HTTP {status}. Your request has not been confirmed."
            )));
        }
    }
    Ok(())
}
impl App {
    pub(crate) unsafe fn confirm_subscription(&mut self, list: List, text: &str) -> Result<()> {
        let Some(email) = email(text) else {
            return Err(Error::new(E_INVALIDARG, "Enter a valid email address."));
        };
        let detail = match list {
            List::News => {
                "Search product news. The request includes the Windows build architecture."
            }
            List::Beta => "access to the Search for iPhone beta.",
        };
        let question=format!("Send {email} to searchbrowser.app for {detail}\n\nOffice Commun handles this request. Only your signup status is stored locally.");
        if MessageBoxW(
            Some(self.hwnd),
            PCWSTR(wide(&question).as_ptr()),
            PCWSTR(wide(list.label()).as_ptr()),
            MB_YESNO | MB_DEFBUTTON2 | MB_ICONQUESTION,
        ) != IDYES
        {
            return Ok(());
        }
        let (tx, rx) = std::sync::mpsc::channel();
        self.opt_in = Some((list, rx));
        std::thread::spawn(move || {
            let _ = tx.send(send(list, email));
        });
        self.open_settings_page(Page::About)
    }
    pub(crate) unsafe fn poll_subscription(&mut self) -> Result<()> {
        let Some((list, rx)) = &self.opt_in else {
            return Ok(());
        };
        let result = match rx.try_recv() {
            Ok(result) => result,
            Err(TryRecvError::Empty) => return Ok(()),
            Err(_) => Err(io::Error::other("Signup did not finish.")),
        };
        let list = *list;
        self.opt_in = None;
        match result {
            Ok(()) => {
                self.library
                    .execute(
                        "INSERT OR REPLACE INTO desktop_settings VALUES(?,1)",
                        [list.key()],
                    )
                    .map_err(spaces::database_error)?;
                self.status = "Request confirmed by Search.".into();
            }
            Err(err) => {
                self.status = err.to_string();
                let _ = MessageBoxW(
                    Some(self.hwnd),
                    PCWSTR(wide(&self.status).as_ptr()),
                    PCWSTR(wide(list.label()).as_ptr()),
                    MB_OK | MB_ICONINFORMATION,
                );
            }
        }
        self.invalidate();
        Ok(())
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn submission_is_specific_to_the_requested_list() {
        assert_eq!(
            email("  Reader@Example.test ").as_deref(),
            Some("reader@example.test")
        );
        assert!(email("invalid@x").is_none());
        assert_eq!(
            List::Beta.payload("a@b.test"),
            serde_json::json!({"source":"app-settings","email":"a@b.test"})
        );
        assert_eq!(List::News.payload("a@b.test")["arch"], "windows-x64");
    }
}
