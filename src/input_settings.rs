use crate::*;
use webview2_com::DOMContentLoadedEventHandler;

#[derive(Default)]
pub struct Input {
    pub peek: Cell<bool>,
    pub peek_stays: Cell<bool>,
    pub alt_split: Cell<bool>,
    pub split_controls: Cell<bool>,
    pub ask_download: Cell<bool>,
    pub back: Cell<bool>,
    pub disable_middle: Cell<bool>,
    pub hide_status: Cell<bool>,
    pub disable_commands: Cell<bool>,
}
impl Input {
    unsafe fn apply(&self, web: &ICoreWebView2) -> Result<()> {
        let script = include_str!("../target/web/page-input.js")
            .replace(
                "ENABLE_PEEK",
                if self.peek.get() { "true" } else { "false" },
            )
            .replace(
                "ALT_SPLIT",
                if self.alt_split.get() {
                    "true"
                } else {
                    "false"
                },
            )
            .replace("BACKSPACE", if self.back.get() { "true" } else { "false" })
            .replace(
                "MIDDLE",
                if self.disable_middle.get() {
                    "false"
                } else {
                    "true"
                },
            );
        web.Settings()?
            .SetIsStatusBarEnabled(!self.hide_status.get())?;
        web.ExecuteScript(PCWSTR(wide(&script).as_ptr()), None)
    }
    pub unsafe fn attach(self: &Rc<Self>, web: &ICoreWebView2) -> Result<()> {
        let prefs = self.clone();
        web.Settings()?
            .SetIsStatusBarEnabled(!self.hide_status.get())?;
        let mut token = 0;
        web.cast::<ICoreWebView2_2>()?.add_DOMContentLoaded(
            &DOMContentLoadedEventHandler::create(Box::new(move |web, _| {
                if let Some(web) = web {
                    prefs.apply(&web)?;
                }
                Ok(())
            })),
            &mut token,
        )
    }
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Item {
    PeekLink,
    PeekStays,
    AltSplit,
    SplitControls,
    SiteStyle,
    ShiftEngine,
    AskDownload,
    Backspace,
    MiddleScroll,
    LinkStatus,
    Commands,
    Groups,
    Inspector,
    Notes,
}
impl Item {
    pub fn label(self) -> &'static str {
        match self {
            Self::ShiftEngine => "Shift-Return searches with",
            Self::AskDownload => "Ask where to save each file",
            Self::PeekLink => "Shift-click to peek at a link",
            Self::PeekStays => "Peek stays with its tab",
            Self::SplitControls => "Controls over a page in Split View",
            Self::AltSplit => "Alt-click a link opens it in Split View",
            Self::Backspace => "Backspace goes back",
            Self::MiddleScroll => "Scroll with the middle button",
            Self::LinkStatus => "Show where links go",
            Self::Commands => "Address bar commands",
            Self::SiteStyle => "Your own style for a site",
            Self::Groups => "Tab groups",
            Self::Inspector => "Web Inspector",
            Self::Notes => "What's new",
        }
    }
    pub fn value(self, app: &App) -> components::Value {
        use components::Value;
        match self {
            Self::ShiftEngine => Value::Text(
                app.preferences
                    .shift_engine
                    .map_or("Off", |e| e.name)
                    .into(),
            ),
            Self::AskDownload => Value::Toggle(app.preferences.input.ask_download.get()),
            Self::PeekLink => Value::Toggle(app.preferences.input.peek.get()),
            Self::PeekStays => Value::Toggle(app.preferences.input.peek_stays.get()),
            Self::SplitControls => Value::Toggle(app.preferences.input.split_controls.get()),
            Self::AltSplit => Value::Toggle(app.preferences.input.alt_split.get()),
            Self::Backspace => Value::Toggle(app.preferences.input.back.get()),
            Self::MiddleScroll => Value::Toggle(!app.preferences.input.disable_middle.get()),
            Self::LinkStatus => Value::Toggle(!app.preferences.input.hide_status.get()),
            Self::Commands => Value::Toggle(!app.preferences.input.disable_commands.get()),
            Self::SiteStyle => Value::Text("Manage CSS…".into()),
            Self::Groups => Value::Text("Manage…".into()),
            Self::Inspector | Self::Notes => Value::Text("Open →".into()),
        }
    }
    pub fn enabled(self, app: &App) -> bool {
        match self {
            Self::PeekStays => app.preferences.input.peek.get(),
            Self::Inspector => app.current().is_some_and(|t| t.web.is_some()),
            Self::SiteStyle => app.private_folder.is_none(),
            Self::Groups => app.current().is_some(),
            _ => true,
        }
    }
    pub unsafe fn activate(self, app: &mut App, x: f32, y: f32) -> Result<()> {
        let prefs = &app.preferences.input;
        let flag = match self {
            Self::ShiftEngine => {
                let names =
                    std::iter::once("Off").chain(preferences::ENGINES.iter().map(|e| e.name));
                if let Some(index) = app.choose(
                    x,
                    y,
                    names,
                    app.preferences.shift_engine.map_or("Off", |e| e.name),
                )? {
                    let engine = index.checked_sub(1).map(|i| preferences::ENGINES[i]);
                    if engine == Some(preferences::Engine::CUSTOM) {
                        app.choose_custom_engine(true)?;
                    } else {
                        app.preferences.shift_engine = engine;
                    }
                    app.invalidate();
                }
                return Ok(());
            }
            Self::AskDownload => {
                prefs.ask_download.set(!prefs.ask_download.get());
                app.invalidate();
                return Ok(());
            }
            Self::PeekLink => &prefs.peek,
            Self::PeekStays => &prefs.peek_stays,
            Self::SplitControls => {
                prefs.split_controls.set(!prefs.split_controls.get());
                app.layout();
                app.invalidate();
                return Ok(());
            }
            Self::AltSplit => &prefs.alt_split,
            Self::Backspace => &prefs.back,
            Self::MiddleScroll => &prefs.disable_middle,
            Self::LinkStatus => &prefs.hide_status,
            Self::Inspector => {
                app.action(Action::Settings)?;
                if let Some(tab) = app.current() {
                    if let Some(web) = &tab.web {
                        crate::page_activity::open_inspector(tab.id, web)?;
                    }
                }
                return Ok(());
            }
            Self::Notes => return app.action(Action::New(release_notes::PAGE.into())),
            Self::SiteStyle => return app.manage_site_style(x, y),
            Self::Groups => return app.group_menu(app.active, x, y),
            Self::Commands => {
                prefs.disable_commands.set(!prefs.disable_commands.get());
                app.invalidate();
                return Ok(());
            }
        };
        flag.set(!flag.get());
        for web in app.pages().filter_map(|t| t.web.as_ref()) {
            prefs.apply(web)?;
        }
        app.invalidate();
        Ok(())
    }
}
