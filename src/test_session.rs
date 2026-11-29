use crate::*;
use rusqlite::OptionalExtension;
use serde_json::{json, Value as Json};
use std::{
    collections::BTreeSet,
    io::{BufRead, Write},
    sync::mpsc::{self, Receiver, SyncSender},
};
use windows::Foundation::Uri;

pub const TIMER: usize = 0x5a16;
#[derive(Clone, Copy, Eq, PartialEq)]
pub enum Mode {
    Script,
    Agent,
}
impl Mode {
    fn key(self) -> &'static str {
        match self {
            Self::Script => "developer_script_session",
            Self::Agent => "developer_agent_session",
        }
    }
    pub fn label(self) -> &'static str {
        match self {
            Self::Script => "Let scripts test local pages",
            Self::Agent => "Let coding agents test local pages",
        }
    }
    pub fn enabled(self, db: &rusqlite::Connection) -> bool {
        db.query_row(
            "SELECT value FROM desktop_settings WHERE key=?",
            [self.key()],
            |r| r.get(0),
        )
        .optional()
        .unwrap_or(None)
        .unwrap_or(false)
    }
    pub unsafe fn toggle(self, app: &App) -> Result<()> {
        if self.enabled(&app.library) || MessageBoxW(Some(app.hwnd),w!("Allow local tools to request a separate browser test window? Each connection asks for permission. Only built-in pages and an explicitly approved loopback origin are available."),w!("Local test sessions"),MB_YESNO|MB_DEFBUTTON2)==IDYES{
      app.library.execute("INSERT OR REPLACE INTO desktop_settings VALUES(?,?)",rusqlite::params![self.key(),!self.enabled(&app.library)]).map_err(spaces::database_error)?;app.invalidate();
   }
        Ok(())
    }
}
fn origin(url: &str) -> Option<String> {
    let uri = Uri::CreateUri(&HSTRING::from(url)).ok()?;
    let scheme = uri.SchemeName().ok()?.to_string();
    if !matches!(scheme.as_str(), "http" | "https")
        || !uri.UserName().ok()?.is_empty()
        || !uri.Password().ok()?.is_empty()
    {
        return None;
    }
    let host = uri.Host().ok()?.to_string().to_ascii_lowercase();
    if host != "localhost"
        && !host
            .trim_matches(['[', ']'])
            .parse::<std::net::IpAddr>()
            .is_ok_and(|ip| ip.is_loopback())
    {
        return None;
    }
    let port = uri.Port().ok()?;
    let default = if scheme == "https" { 443 } else { 80 };
    Some(if port == default || port < 0 {
        format!("{scheme}://{host}")
    } else {
        format!("{scheme}://{host}:{port}")
    })
}
pub struct Config {
    mode: Mode,
    origin: Option<String>,
}
impl Config {
    pub fn parse(args: &[String]) -> Result<Option<Self>> {
        let mode = match args.get(1).map(String::as_str) {
            Some("--bench") => Mode::Script,
            Some("--mcp") => Mode::Agent,
            _ => return Ok(None),
        };
        if args.len() > 3 {
            return Err(Error::new(
                E_INVALIDARG,
                "Expected one optional loopback origin.",
            ));
        }
        let site = if let Some(arg) = args.get(2) {
            let parsed = origin(arg)
                .filter(|o| o == arg.trim_end_matches('/'))
                .ok_or_else(|| Error::new(E_INVALIDARG, "Expected a canonical loopback origin."))?;
            Some(parsed)
        } else {
            None
        };
        Ok(Some(Self { mode, origin: site }))
    }
    pub fn permitted(&self) -> Result<bool> {
        let db = library::open(false).map_err(spaces::database_error)?;
        Ok(self.mode.enabled(&db))
    }
    fn allowed(&self, url: &str) -> bool {
        matches!(url, navigation::HOME | navigation::DEMO_URL)
            || self
                .origin
                .as_ref()
                .is_some_and(|s| origin(url).as_ref() == Some(s))
    }
}
struct Packet {
    value: Json,
    answer: SyncSender<Option<Json>>,
}
pub struct Session {
    config: Config,
    rx: Receiver<Packet>,
    owned: BTreeSet<u64>,
}
thread_local! {static LIMIT:RefCell<Option<Option<String>>>=const{RefCell::new(None)};}
pub fn running() -> bool {
    LIMIT.with(|v| v.borrow().is_some())
}
pub fn permit_navigation(url: &str) -> bool {
    LIMIT.with(|v| match v.borrow().as_ref() {
        None => true,
        Some(site) => {
            url == "about:blank"
                || matches!(url, navigation::HOME | navigation::DEMO_URL)
                || site
                    .as_ref()
                    .is_some_and(|s| origin(url).as_ref() == Some(s))
        }
    })
}
impl Session {
    pub unsafe fn start(config: Config, hwnd: HWND) -> Result<Option<Self>> {
        let label = if config.mode == Mode::Script {
            "Script test session"
        } else {
            "Coding agent test session"
        };
        let scope = config.origin.as_deref().unwrap_or("Built-in pages only");
        let message=wide(&format!("Allow this local tool to open and select its own test tabs?\n\nAllowed pages: {scope}\nYour normal tabs and sign-ins are separate. Close the test window to stop the connection."));
        if MessageBoxW(
            Some(hwnd),
            PCWSTR(message.as_ptr()),
            PCWSTR(wide(label).as_ptr()),
            MB_YESNO | MB_DEFBUTTON2,
        ) != IDYES
        {
            return Ok(None);
        }
        let (tx, rx) = mpsc::sync_channel(1);
        let window = hwnd.0 as usize;
        std::thread::spawn(move || {
            let input = std::io::stdin();
            let mut reader = input.lock();
            let output = std::io::stdout();
            let mut writer = output.lock();
            loop {
                let mut line = Vec::new();
                let mut limit = std::io::Read::take(&mut reader, 65537);
                if !matches!(limit.read_until(b'\n',&mut line),Ok(n) if n>0 && n<=65536) {
                    break;
                }
                let (answer, recv) = mpsc::sync_channel(1);
                let value = serde_json::from_slice(&line).unwrap_or(Json::Null);
                if tx.send(Packet { value, answer }).is_err() {
                    break;
                }
                let Ok(reply) = recv.recv() else { break };
                if let Some(msg) = reply {
                    if serde_json::to_writer(&mut writer, &msg).is_err()
                        || writeln!(writer).is_err()
                        || writer.flush().is_err()
                    {
                        break;
                    }
                }
            }
            let _ = PostMessageW(Some(HWND(window as *mut _)), WM_CLOSE, WPARAM(0), LPARAM(0));
        });
        LIMIT.with(|v| v.replace(Some(config.origin.clone())));
        SetWindowTextW(hwnd, PCWSTR(wide(&format!("Silune — {label}")).as_ptr()))?;
        SetTimer(Some(hwnd), TIMER, 65, None);
        Ok(Some(Self {
            config,
            rx,
            owned: BTreeSet::new(),
        }))
    }
    fn call(
        &mut self,
        app: &mut App,
        name: &str,
        args: &Json,
    ) -> std::result::Result<Json, &'static str> {
        let permitted = |t: &Tab| self.owned.contains(&t.id) && self.config.allowed(&t.url);
        match name {
            "list_tabs" => {
                let active = app.current().map(|t| t.id);
                let rows = app
                    .tabs
                    .iter()
                    .filter(|t| permitted(t))
                    .map(|t| json!({"id":t.id,"url":t.url,"active":active==Some(t.id)}))
                    .collect();
                Ok(Json::Array(rows))
            }
            "open_tab" => {
                let url = args["url"].as_str().ok_or("Expected url")?;
                if !self.config.allowed(url) {
                    return Err("Outside the approved test origin");
                }
                if app.tabs.len() >= 32 {
                    return Err("Tab limit reached");
                }
                unsafe { app.add_tab(url.into()).map_err(|_| "Could not open tab")? }
                let id = app.current().ok_or("No tab")?.id;
                self.owned.insert(id);
                Ok(json!({"id":id}))
            }
            "select_tab" | "close_tab" => {
                let id = args["id"].as_u64().ok_or("Expected a tab id")?;
                let index = app
                    .tabs
                    .iter()
                    .position(|t| t.id == id && permitted(t))
                    .ok_or("Unknown test tab")?;
                if name == "select_tab" {
                    unsafe {
                        app.action(Action::Select(index))
                            .map_err(|_| "Could not select tab")?
                    }
                } else {
                    unsafe { app.close_tab(id).map_err(|_| "Could not close tab")? }
                    self.owned.remove(&id);
                }
                Ok(json!({}))
            }
            _ => Err("Unknown tool"),
        }
    }

    fn reply(&mut self, app: &mut App, msg: Json) -> Option<Json> {
        let id = msg.get("id").cloned();
        let method = msg["method"].as_str().unwrap_or("");
        if self.config.mode == Mode::Script {
            return Some(match self.call(app, method, &msg["params"]) {
                Ok(val) => json!({"id":id,"result":val}),
                Err(msg) => json!({"id":id,"error":msg}),
            });
        }
        if msg["jsonrpc"] != "2.0" {
            return Some(
                json!({"jsonrpc":"2.0","id":id,"error":{"code":-32600,"message":"Invalid request"}}),
            );
        }
        let id = id?;
        let result = match method {
            "initialize" => Ok(
                json!({"protocolVersion":"2025-06-18","capabilities":{"tools":{}},"serverInfo":{"name":"aeris-local-tests","version":"1"}}),
            ),
            "ping" => Ok(json!({})),
            "tools/list" => Ok(
                json!({"tools":(["list_tabs","open_tab","select_tab","close_tab"].iter().map(|&name|{
          let (props,need)=match name{"open_tab"=>(json!({"url":{"type":"string"}}),json!(["url"])),"select_tab"|"close_tab"=>(json!({"id":{"type":"integer"}}),json!(["id"])),_=>(json!({}),json!([]))};
          json!({"name":name,"description":match name{"open_tab"=>"Open a built-in page or a URL on the approved loopback origin.","list_tabs"=>"List tabs opened by this connection.","close_tab"=>"Close one of this connection's tabs.",_=>"Select one of this connection's tabs."},"inputSchema":{"type":"object","properties":props,"required":need,"additionalProperties":false}})
      }).collect::<Vec<_>>())}),
            ),
            "tools/call" => {
                let p = &msg["params"];
                Ok(
                    match self.call(app, p["name"].as_str().unwrap_or(""), &p["arguments"]) {
                        Ok(v) => json!({"content":[{"type":"text","text":v.to_string()}]}),
                        Err(e) => json!({"isError":true,"content":[{"type":"text","text":e}]}),
                    },
                )
            }
            _ => Err("Method not found"),
        };
        Some(match result {
            Ok(v) => json!({"jsonrpc":"2.0","id":id,"result":v}),
            Err(e) => json!({"jsonrpc":"2.0","id":id,"error":{"code":-32601,"message":e}}),
        })
    }
}
impl App {
    pub(crate) fn poll_session(&mut self) {
        if self.env.is_none() {
            return;
        }
        if let Some(mut session) = self.test_session.take() {
            if let Ok(packet) = session.rx.try_recv() {
                let reply = session.reply(self, packet.value);
                let _ = packet.answer.send(reply);
            }
            self.test_session = Some(session);
        }
    }
}
