use crate::*;
use serde_json::{json, Value};
use webview2_com::DevToolsProtocolEventReceivedEventHandler;

pub(crate) unsafe fn attach(web: &ICoreWebView2, hwnd: HWND, tab: u64) -> Result<()> {
    const WORLD: &str = "SiluneReading";
    const BINDING: &str = "siluneReadingPosition";
    web.GetDevToolsProtocolEventReceiver(w!("Runtime.bindingCalled"))?
        .add_DevToolsProtocolEventReceived(
            &DevToolsProtocolEventReceivedEventHandler::create(Box::new(move |_, args| {
                let Some(args) = args else { return Ok(()) };
                let text = browser::take_string(|p| args.ParameterObjectAsJson(p))?;
                let data: Value = serde_json::from_str(&text).unwrap_or_default();
                if data["name"] != BINDING {
                    return Ok(());
                }
                if let Some(value) = data["payload"]
                    .as_str()
                    .and_then(|s| s.parse::<u8>().ok())
                    .filter(|n| *n <= 100)
                {
                    emit(hwnd, Event::ReadingPosition(tab, value));
                }
                Ok(())
            })),
            &mut 0,
        )?;
    page_capture::command(web, w!("Runtime.enable"), json!({}), |_| Ok(()))?;
    page_capture::command(
        web,
        w!("Runtime.addBinding"),
        json!({"name": BINDING, "executionContextName": WORLD}),
        |_| Ok(()),
    )?;
    Ok(())
}

pub(crate) unsafe fn watch_document(web: &ICoreWebView2) -> Result<()> {
    let target = web.clone();
    page_capture::in_page_world(web, "SiluneReading", move |context| {
        page_capture::command(
            &target,
            w!("Runtime.evaluate"),
            json!({"contextId":context,"expression":include_str!("../target/web/reading-progress.js")}),
            |_| Ok(()),
        )
    })
}

impl App {
    pub(crate) unsafe fn paint_reading_position(
        &self,
        tab: &Tab,
        area: windows::Win32::Graphics::Direct2D::Common::D2D_RECT_F,
        radius: f32,
        ink: u32,
    ) {
        if tab.reading_percent == 0 || !self.visual.on(visual_settings::Item::ReadingProgress) {
            return;
        }
        self.graphics
            .reading_fill(area, radius, ink, tab.reading_percent);
    }
}
