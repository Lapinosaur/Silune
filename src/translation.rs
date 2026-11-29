use crate::page_capture::command;
use crate::*;
use serde_json::{json, Value};

pub const LANGUAGES: &[(&str, &str)] = &[
    ("System language", ""),
    ("English", "en"),
    ("Arabic", "ar"),
    ("Chinese (Simplified)", "zh-Hans"),
    ("Chinese (Traditional)", "zh-Hant"),
    ("Czech", "cs"),
    ("Danish", "da"),
    ("Dutch", "nl"),
    ("Finnish", "fi"),
    ("French", "fr"),
    ("German", "de"),
    ("Greek", "el"),
    ("Hindi", "hi"),
    ("Hungarian", "hu"),
    ("Indonesian", "id"),
    ("Italian", "it"),
    ("Japanese", "ja"),
    ("Korean", "ko"),
    ("Norwegian", "no"),
    ("Polish", "pl"),
    ("Portuguese", "pt"),
    ("Romanian", "ro"),
    ("Russian", "ru"),
    ("Spanish", "es"),
    ("Swedish", "sv"),
    ("Thai", "th"),
    ("Turkish", "tr"),
    ("Ukrainian", "uk"),
    ("Vietnamese", "vi"),
];

fn missing(message: &str) -> Error {
    Error::new(E_FAIL, message)
}
unsafe fn evaluate(
    web: &ICoreWebView2,
    hwnd: HWND,
    id: u64,
    context: i64,
    script: &str,
    automatic: bool,
) -> Result<()> {
    let request = json!({"contextId":context,"expression":script,"userGesture":!automatic,"awaitPromise":true,"returnByValue":true});
    command(web, w!("Runtime.evaluate"), request, move |response| {
        let result = response.and_then(|value| {
            let output = &value["result"]["value"];
            let message = output["message"]
                .as_str()
                .ok_or_else(|| missing("Translation ended when the page changed."))?;
            Ok((
                message.to_owned(),
                output.get("count").is_some() || output.get("restored").is_some(),
            ))
        });
        let evt = match result {
            Ok((message, true)) => Event::Notice(message),
            Ok((message, false)) => Event::TranslationIssue(id, message),
            Err(error) => Event::TranslationIssue(id, error.message()),
        };
        if !automatic {
            emit(hwnd, evt);
        }
        Ok(())
    })
}
unsafe fn prepare_world(
    web: &ICoreWebView2,
    hwnd: HWND,
    id: u64,
    frame: &str,
    script: String,
    automatic: bool,
) -> Result<()> {
    let request = json!({"frameId":frame,"worldName":"SearchPageTranslation"});
    let page = web.clone();
    command(
        web,
        w!("Page.createIsolatedWorld"),
        request,
        move |response| {
            let result = response.and_then(|world| {
                let context = world["executionContextId"]
                    .as_i64()
                    .ok_or_else(|| missing("The page changed before translation began."))?;
                evaluate(&page, hwnd, id, context, &script, automatic)
            });
            if let Err(error) = result {
                if !automatic {
                    emit(hwnd, Event::TranslationIssue(id, error.message()));
                }
            }
            Ok(())
        },
    )
}

unsafe fn translate(
    web: &ICoreWebView2,
    hwnd: HWND,
    id: u64,
    policy: browser_settings::Policy,
    automatic: bool,
) -> Result<()> {
    let language = LANGUAGES[policy.language].1;
    let rules: Vec<_> = LANGUAGES
        .iter()
        .enumerate()
        .filter(|(index, _)| policy.translate_mask & (1 << index) != 0)
        .map(|(_, lang)| lang.1)
        .collect();
    let script = include_str!("../target/web/translate-page.js")
        .replace("TARGET_LANGUAGE", &json!(language).to_string())
        .replace(
            "SOURCE_RULES",
            &if automatic {
                json!(rules).to_string()
            } else {
                "null".into()
            },
        );
    let page = web.clone();
    command(web, w!("Page.getFrameTree"), json!({}), move |response| {
        let result = response.and_then(|tree: Value| {
            let frame = tree["frameTree"]["frame"]["id"]
                .as_str()
                .ok_or_else(|| missing("The page is unavailable for translation."))?;
            prepare_world(&page, hwnd, id, frame, script.clone(), automatic)
        });
        if let Err(error) = result {
            if !automatic {
                emit(hwnd, Event::TranslationIssue(id, error.message()));
            }
        }
        Ok(())
    })
}

pub unsafe fn attach(
    web: &ICoreWebView2,
    hwnd: HWND,
    id: u64,
    policy: Rc<Cell<browser_settings::Policy>>,
) -> Result<()> {
    let mut token = 0;
    web.cast::<ICoreWebView2_2>()?.add_DOMContentLoaded(
        &webview2_com::DOMContentLoadedEventHandler::create(Box::new(move |web, _| {
            let p = policy.get();
            if p.translate_mask != 0 {
                if let Some(web) = web {
                    translate(&web, hwnd, id, p, true)?;
                }
            }
            Ok(())
        })),
        &mut token,
    )
}

impl App {
    pub(crate) unsafe fn translate_page(&mut self) -> Result<()> {
        let Some(tab) = self.current() else {
            return Ok(());
        };
        let Some(web) = tab.web.clone() else {
            return Ok(());
        };
        let id = tab.id;
        if self.settings_open {
            self.action(Action::Settings)?;
        }
        translate(&web, self.hwnd, id, self.browser_options.get(), false)
    }
    pub(crate) unsafe fn translation_rules(&self, x: f32, y: f32) -> Result<()> {
        let mask = self.browser_options.get().translate_mask;
        let items = LANGUAGES.iter().enumerate().skip(1).map(|(i, lang)| {
            let mut item = components::MenuItem::new(lang.0);
            item.checked = mask & (1 << i) != 0;
            item
        });
        if let Some(index) = self.choose_items(x, y, items)? {
            let bit = 1i32 << (index + 1);
            self.library.execute("INSERT INTO browser_options(name,value) VALUES('translate_mask',?) ON CONFLICT(name) DO UPDATE SET value=CASE WHEN value & excluded.value != 0 THEN value & ~excluded.value ELSE value | excluded.value END",[bit]).map_err(spaces::database_error)?;
            self.sync_browser_options()?;
        }
        Ok(())
    }
}
