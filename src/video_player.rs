//! Owns the site-to-native playback handover. The original video stays in its document.
use crate::*;
use base64::{engine::general_purpose::STANDARD, Engine};
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use std::{
    io::{BufRead, BufReader, Write},
    process::{Child, Command, Stdio},
    sync::{
        atomic::{AtomicU64, Ordering},
        mpsc,
    },
    time::{Duration, Instant},
};

pub const TIMER: usize = 0x6450;
pub const NOTICE_TIMER: usize = 0x6451;
const SITE: usize = 1;
const PLAY: usize = 2;
const MUTE: usize = 3;
const BACK: usize = 4;
const NEXT: usize = 5;
const SURFACE: usize = 6;
const FALLBACK: &str = "Using the site player. This video could not be opened in Silune.";

#[derive(Clone, Deserialize, Serialize)]
pub struct Playback {
    pub time: f64,
    pub duration: f64,
    pub playing: bool,
    pub muted: bool,
    pub volume: f64,
    pub rate: f64,
    #[serde(default)]
    pub seek: bool,
}
impl Playback {
    pub fn valid(&self) -> bool {
        self.duration.is_finite()
            && self.duration > 0.
            && self.time.is_finite()
            && self.time >= 0.
            && (0.0..=1.0).contains(&self.volume)
            && (0.0625..=16.0).contains(&self.rate)
    }
}
pub unsafe fn attach(
    web: &ICoreWebView2,
    env: &ICoreWebView2Environment,
    owner: HWND,
    id: u64,
) -> Result<()> {
    let (Ok(env), Ok(menu_web)) = (
        env.cast::<ICoreWebView2Environment9>(),
        web.cast::<ICoreWebView2_11>(),
    ) else {
        return Ok(());
    };
    let item = env.CreateContextMenuItem(
        w!("Play in Silune"),
        None,
        COREWEBVIEW2_CONTEXT_MENU_ITEM_KIND_COMMAND,
    )?;
    let source = Rc::new(RefCell::new(String::new()));
    let selected = source.clone();
    let mut cookie = 0;
    item.add_CustomItemSelected(
        &webview2_com::CustomItemSelectedEventHandler::create(Box::new(move |_, _| {
            emit(owner, Event::PlayVideo(id, selected.borrow().clone()));
            Ok(())
        })),
        &mut cookie,
    )?;
    menu_web.add_ContextMenuRequested(
        &webview2_com::ContextMenuRequestedEventHandler::create(Box::new(move |_, args| {
            let Some(args) = args else {
                return Ok(());
            };
            let target = args.ContextMenuTarget()?;
            let mut kind = COREWEBVIEW2_CONTEXT_MENU_TARGET_KIND_PAGE;
            target.Kind(&mut kind)?;
            // WebView2 can report a top-level video's built-in controls as a subframe.
            // Preparation only accepts this exact source on a video in the top document.
            if kind == COREWEBVIEW2_CONTEXT_MENU_TARGET_KIND_VIDEO {
                if let Ok(url) = browser::take_string(|p| target.SourceUri(p)) {
                    if url.starts_with("http://") || url.starts_with("https://") {
                        *source.borrow_mut() = url;
                        args.MenuItems()?.InsertValueAtIndex(0, &item)?;
                    }
                }
            }
            Ok(())
        })),
        &mut cookie,
    )
}
pub unsafe fn handle_key(msg: &MSG) -> bool {
    if !matches!(msg.message, WM_KEYDOWN | WM_SYSKEYDOWN | WM_CHAR) {
        return false;
    }
    let player = APP.with(|cell| {
        cell.try_borrow().ok().and_then(|a| {
            a.as_ref()?
                .video
                .as_ref()?
                .renderer
                .as_ref()
                .map(|r| r.hwnd)
        })
    });
    let Some(hwnd) = player else {
        return false;
    };
    if msg.hwnd != hwnd && !IsChild(hwnd, msg.hwnd).as_bool() {
        return false;
    }
    if msg.message == WM_KEYDOWN && msg.wParam.0 == VK_ESCAPE.0 as usize {
        let _ = PostMessageW(Some(hwnd), WM_CLOSE, WPARAM(0), LPARAM(0));
        return true;
    }
    IsDialogMessageW(hwnd, msg).as_bool()
}
pub enum Signal {
    World(i64),
    Bytes(Vec<u8>),
    Take(Playback),
    Checked(bool),
    Failed,
    Button(usize),
}

unsafe fn evaluate(
    web: &ICoreWebView2,
    world: i64,
    token: u64,
    action: &str,
    source: Option<&str>,
    position: Option<&Playback>,
    done: impl Fn(Result<Value>) -> Result<()> + 'static,
) -> Result<()> {
    let code=format!("(()=>{{const SILUNE_VIDEO_SOURCE={};const SILUNE_VIDEO_ACTION={}; const SILUNE_VIDEO_TOKEN={token};const SILUNE_VIDEO_POSITION={};return {}\n}})()",
        json!(source),json!(action),json!(position),include_str!("../target/web/video-session.js").trim_start());
    page_capture::command(
        web,
        w!("Runtime.evaluate"),
        json!({"contextId":world,"expression":code,"returnByValue":true,"awaitPromise":true,"userGesture":action=="restore"}),
        move |reply| {
            done(reply.and_then(|v| {
                if v.get("exceptionDetails").is_some() {
                    Err(Error::from(E_FAIL))
                } else {
                    Ok(v["result"]["value"].clone())
                }
            }))
        },
    )
}

unsafe extern "system" fn window(hwnd: HWND, msg: u32, w: WPARAM, l: LPARAM) -> LRESULT {
    let owner = HWND(GetWindowLongPtrW(hwnd, GWLP_USERDATA) as _);
    if !owner.is_invalid() {
        if msg == WM_CLOSE || (msg == WM_COMMAND && w.0 >> 16 == 0) {
            // HWND identifies the session, including late clicks after reopening.
            emit(
                owner,
                Event::Video(
                    hwnd.0 as usize as u64,
                    Signal::Button(if msg == WM_CLOSE { SITE } else { w.0 & 65535 }),
                ),
            );
            return LRESULT(0);
        }
        if msg == WM_SIZE {
            let mut r = RECT::default();
            let _ = GetClientRect(hwnd, &mut r);
            let bar = (40 * GetDpiForWindow(hwnd) as i32 / 96).min(r.bottom);
            if let Ok(surface) = GetDlgItem(Some(hwnd), SURFACE as i32) {
                let _ = MoveWindow(surface, 0, 0, r.right, (r.bottom - bar).max(1), true);
            }
            let mut left = 0;
            for (i, id) in [BACK, PLAY, MUTE, NEXT, SITE].iter().enumerate() {
                let end = if i == 4 {
                    r.right
                } else {
                    r.right * (i as i32 + 1) / 6
                };
                if let Ok(button) = GetDlgItem(Some(hwnd), *id as i32) {
                    let _ = MoveWindow(button, left, r.bottom - bar, end - left, bar, true);
                }
                left = end;
            }
            return LRESULT(0);
        }
    }
    DefWindowProcW(hwnd, msg, w, l)
}
struct Renderer {
    process: Child,
    commands: mpsc::Sender<Playback>,
    events: mpsc::Receiver<String>,
    hwnd: HWND,
}
impl Renderer {
    unsafe fn open(owner: HWND, bytes: Vec<u8>) -> Result<Self> {
        let h = HINSTANCE(GetModuleHandleW(None)?.0);
        let cls = w!("SiluneVideoPlayer");
        RegisterClassW(&WNDCLASSW {
            lpfnWndProc: Some(window),
            hInstance: h,
            lpszClassName: cls,
            hCursor: LoadCursorW(None, IDC_ARROW)?,
            ..Default::default()
        });
        let hwnd = CreateWindowExW(
            WS_EX_TOOLWINDOW,
            cls,
            w!("Preparing video"),
            WS_OVERLAPPEDWINDOW | WS_CLIPCHILDREN,
            CW_USEDEFAULT,
            CW_USEDEFAULT,
            640,
            400,
            Some(owner),
            None,
            Some(h),
            None,
        )?;
        native_bubbles::attach(hwnd, native_bubbles::Role::Frame);
        let result = (|| {
            SetWindowLongPtrW(hwnd, GWLP_USERDATA, owner.0 as isize);
            let surface = CreateWindowExW(
                WINDOW_EX_STYLE(0),
                w!("STATIC"),
                None,
                WS_CHILD | WS_VISIBLE,
                0,
                0,
                1,
                1,
                Some(hwnd),
                Some(HMENU(SURFACE as _)),
                Some(h),
                None,
            )?;
            for (id, label) in [
                (BACK, w!("-15 s")),
                (PLAY, w!("Play / pause")),
                (MUTE, w!("Mute / unmute")),
                (NEXT, w!("+15 s")),
                (SITE, w!("Use site player")),
            ] {
                let button = CreateWindowExW(
                    WINDOW_EX_STYLE(0),
                    w!("BUTTON"),
                    label,
                    WS_CHILD | WS_VISIBLE | WS_TABSTOP,
                    0,
                    0,
                    1,
                    1,
                    Some(hwnd),
                    Some(HMENU(id as _)),
                    Some(h),
                    None,
                )?;
                native_buttons::attach(button, false);
                SendMessageW(
                    button,
                    WM_SETFONT,
                    Some(WPARAM(GetStockObject(DEFAULT_GUI_FONT).0 as usize)),
                    None,
                );
            }
            SendMessageW(hwnd, WM_SIZE, None, None);
            let mut process = Command::new(std::env::current_exe()?)
                .arg("--video-renderer")
                .arg((surface.0 as usize).to_string())
                .stdin(Stdio::piped())
                .stdout(Stdio::piped())
                .stderr(Stdio::null())
                .spawn()?;
            let mut input = process.stdin.take().unwrap();
            let output = process.stdout.take().unwrap();
            let (commands, rx) = mpsc::channel::<Playback>();
            let (tx, events) = mpsc::channel();
            std::thread::spawn(move || -> std::io::Result<()> {
                input.write_all(&(bytes.len() as u32).to_le_bytes())?;
                input.write_all(&bytes)?;
                drop(bytes);
                for state in rx {
                    serde_json::to_writer(&mut input, &state)?;
                    input.write_all(b"\n")?;
                    input.flush()?;
                }
                Ok(())
            });
            std::thread::spawn(move || {
                for s in BufReader::new(output)
                    .lines()
                    .map_while(std::result::Result::ok)
                {
                    if tx.send(s).is_err() {
                        break;
                    }
                }
            });
            let _ = ShowWindow(hwnd, SW_SHOWNOACTIVATE);
            Ok(Self {
                process,
                commands,
                events,
                hwnd,
            })
        })();
        if result.is_err() {
            let _ = DestroyWindow(hwnd);
        }
        result
    }
}
impl Drop for Renderer {
    fn drop(&mut self) {
        let _ = self.process.kill();
        let _ = self.process.wait();
        unsafe {
            let _ = DestroyWindow(self.hwnd);
        }
    }
}

pub struct Session {
    token: u64,
    tab: u64,
    address: String,
    source: Option<String>,
    web: ICoreWebView2,
    world: Option<i64>,
    renderer: Option<Renderer>,
    state: Option<Playback>,
    started: Instant,
    next_check: Instant,
    checking: bool,
    pending_seek: Option<f64>,
}
impl Session {
    pub fn owns_tab(&self, id: u64) -> bool {
        self.tab == id
    }
}
impl Drop for Session {
    fn drop(&mut self) {
        self.renderer.take();
        if let Some(world) = self.world {
            unsafe {
                let _ = evaluate(
                    &self.web,
                    world,
                    self.token,
                    "restore",
                    None,
                    self.state.as_ref(),
                    |_| Ok(()),
                );
            }
        }
    }
}

impl App {
    pub unsafe fn play_in_silune(&mut self, source: Option<String>) -> Result<()> {
        self.end_video(None);
        if self.private_folder.is_some() || video_decoder::directory().is_none() {
            self.status = if self.private_folder.is_some() {
                "Using the site player in this private window."
            } else {
                "Using the site player. VLC 3 x64 is not installed."
            }
            .into();
            self.invalidate();
            SetTimer(Some(self.hwnd), NOTICE_TIMER, 5000, None);
            return Ok(());
        }
        let Some(tab) = self.current() else {
            return Ok(());
        };
        let Some(web) = tab.web.clone() else {
            return Ok(());
        };
        if !tab.url.starts_with("https://") && !tab.url.starts_with("http://") {
            return Ok(());
        }
        let owner = self.hwnd;
        static NEXT_TOKEN: AtomicU64 = AtomicU64::new(1);
        let token = NEXT_TOKEN.fetch_add(1, Ordering::Relaxed);
        self.video = Some(Session {
            token,
            tab: tab.id,
            source,
            address: tab.url.clone(),
            web: web.clone(),
            world: None,
            renderer: None,
            state: None,
            started: Instant::now(),
            next_check: Instant::now(),
            checking: false,
            pending_seek: None,
        });
        SetTimer(Some(owner), TIMER, 150, None);
        let page = web.clone();
        page_capture::command(&web, w!("Page.getFrameTree"), json!({}), move |reply| {
            let result = reply.and_then(|tree| {
                let id = tree["frameTree"]["frame"]["id"]
                    .as_str()
                    .ok_or_else(|| Error::from(E_FAIL))?;
                page_capture::command(
                    &page,
                    w!("Page.createIsolatedWorld"),
                    json!({"frameId":id,"worldName":"SiluneVideoPlayer"}),
                    move |reply| {
                        let world = reply.ok().and_then(|x| x["executionContextId"].as_i64());
                        emit(
                            owner,
                            Event::Video(token, world.map_or(Signal::Failed, Signal::World)),
                        );
                        Ok(())
                    },
                )
            });
            if result.is_err() {
                emit(owner, Event::Video(token, Signal::Failed));
            }
            Ok(())
        })
    }
    pub unsafe fn end_video(&mut self, message: Option<&str>) {
        if self.video.take().is_some() {
            let _ = KillTimer(Some(self.hwnd), TIMER);
        }
        if let Some(msg) = message {
            self.status = msg.to_owned();
            SetTimer(Some(self.hwnd), NOTICE_TIMER, 5000, None);
            self.invalidate();
        }
    }
    pub unsafe fn video_event(&mut self, token: u64, event: Signal) -> Result<()> {
        let owner = self.hwnd;
        let Some(s) = self.video.as_mut() else {
            return Ok(());
        };
        if let Signal::Button(id) = event {
            let Some(r) = s
                .renderer
                .as_ref()
                .filter(|r| r.hwnd.0 as usize as u64 == token)
            else {
                return Ok(());
            };
            if id == SITE {
                self.end_video(None);
                self.focus_page();
                return Ok(());
            }
            if let Some(state) = s.state.as_mut() {
                state.seek = false;
                match id {
                    PLAY => state.playing = !state.playing,
                    MUTE => state.muted = !state.muted,
                    BACK | NEXT => {
                        state.time = (state.time + if id == BACK { -15. } else { 15. })
                            .clamp(0., state.duration);
                        s.pending_seek = Some(state.time);
                        state.seek = true;
                    }
                    _ => return Ok(()),
                }
                let _ = r.commands.send(state.clone());
                let _ = SetWindowTextW(
                    GetDlgItem(Some(r.hwnd), PLAY as i32)?,
                    if state.playing {
                        w!("Pause")
                    } else {
                        w!("Play")
                    },
                );
                let _ = SetWindowTextW(
                    GetDlgItem(Some(r.hwnd), MUTE as i32)?,
                    if state.muted {
                        w!("Unmute")
                    } else {
                        w!("Mute")
                    },
                );
            }
            return Ok(());
        }
        if token != s.token {
            return Ok(());
        }
        match event {
            Signal::World(id) => {
                s.world = Some(id);
                evaluate(
                    &s.web,
                    id,
                    token,
                    "prepare",
                    s.source.as_deref(),
                    None,
                    move |reply| {
                        let bytes = reply.ok().and_then(|v| {
                            v.as_str()
                                .filter(|s| s.len() <= video_decoder::LIMIT.div_ceil(3) * 4)
                                .and_then(|s| STANDARD.decode(s).ok())
                        });
                        emit(
                            owner,
                            Event::Video(token, bytes.map_or(Signal::Failed, Signal::Bytes)),
                        );
                        Ok(())
                    },
                )?;
            }
            Signal::Bytes(bytes) => match Renderer::open(owner, bytes) {
                Ok(r) => s.renderer = Some(r),
                Err(_) => self.end_video(Some(FALLBACK)),
            },
            Signal::Take(state) => {
                if !state.valid() {
                    self.end_video(Some(FALLBACK));
                    return Ok(());
                }
                if let Some(r) = &s.renderer {
                    let _ = r.commands.send(state.clone());
                    SetWindowTextW(r.hwnd, w!("Silune video player"))?;
                    SetWindowTextW(
                        GetDlgItem(Some(r.hwnd), PLAY as i32)?,
                        if state.playing {
                            w!("Pause")
                        } else {
                            w!("Play")
                        },
                    )?;
                    SetWindowTextW(
                        GetDlgItem(Some(r.hwnd), MUTE as i32)?,
                        if state.muted {
                            w!("Unmute")
                        } else {
                            w!("Mute")
                        },
                    )?;
                    let _ = SetForegroundWindow(r.hwnd);
                    let _ = SetFocus(Some(GetDlgItem(Some(r.hwnd), SITE as i32)?));
                }
                s.pending_seek = Some(state.time);
                s.state = Some(state);
            }
            Signal::Checked(ok) => {
                s.checking = false;
                if !ok {
                    self.end_video(Some(FALLBACK));
                }
            }
            Signal::Failed => self.end_video(Some(FALLBACK)),
            Signal::Button(_) => unreachable!(),
        }
        Ok(())
    }
    pub unsafe fn video_tick(&mut self) -> Result<()> {
        let current = self.current().map(|t| (t.id, t.url.clone()));
        let Some(s) = self.video.as_mut() else {
            return Ok(());
        };
        if current
            .as_ref()
            .is_none_or(|(id, url)| *id != s.tab || url != &s.address)
            || (s.state.is_none() && s.started.elapsed() > Duration::from_secs(22))
        {
            self.end_video(Some(FALLBACK));
            return Ok(());
        }
        let Some(r) = s.renderer.as_mut() else {
            return Ok(());
        };
        let token = s.token;
        let owner = self.hwnd;
        let world = s.world.unwrap();
        while let Ok(msg) = r.events.try_recv() {
            match msg.as_str() {
                "ready" => evaluate(&s.web, world, token, "take", None, None, move |v| {
                    let state = v.ok().and_then(|v| serde_json::from_value(v).ok());
                    emit(
                        owner,
                        Event::Video(token, state.map_or(Signal::Failed, Signal::Take)),
                    );
                    Ok(())
                })?,
                "ended" => {
                    if let Some(p) = s.state.as_mut() {
                        p.playing = false;
                        p.time = p.duration;
                    }
                    self.end_video(None);
                    return Ok(());
                }
                "failed" => {
                    self.end_video(Some(FALLBACK));
                    return Ok(());
                }
                s_time => {
                    if let (Ok(time), Some(p)) = (s_time.parse::<i64>(), s.state.as_mut()) {
                        let seconds = time as f64 / 1000.;
                        if time >= 0
                            && s.pending_seek
                                .is_none_or(|target| (target - seconds).abs() < 1.2)
                        {
                            s.pending_seek = None;
                            p.time = seconds;
                        }
                    }
                }
            }
        }
        if r.process.try_wait().ok().flatten().is_some() {
            self.end_video(Some(FALLBACK));
            return Ok(());
        }
        if s.state.is_some() && s.next_check <= Instant::now() && !s.checking {
            s.checking = true;
            s.next_check = Instant::now() + Duration::from_millis(500);
            evaluate(&s.web, world, token, "check", None, None, move |v| {
                emit(
                    owner,
                    Event::Video(token, Signal::Checked(v.ok() == Some(Value::Bool(true)))),
                );
                Ok(())
            })?;
        }
        Ok(())
    }
}
