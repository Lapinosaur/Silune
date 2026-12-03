use crate::*;

impl App {
    pub(crate) unsafe fn float_playing_video(&self) {
        if self.floating_video.is_none()
            && self.system_float.is_none()
            && self.browser_options.get().auto_float
            && self.presentation.is_none()
            && self
                .detached
                .as_ref()
                .is_none_or(|d| self.current().is_none_or(|t| t.id != d.id))
        {
            let _ = self.request_video_float(true);
        }
    }
    pub(crate) unsafe fn picture_in_picture(&mut self) -> Result<()> {
        if self.floating_video.is_some() {
            return self.float_command(floating_video::Command::Close);
        }
        self.request_video_float(false)
    }
    unsafe fn request_video_float(&self, automatic: bool) -> Result<()> {
        if !self.visual.on(visual_settings::Item::SystemPlayer) {
            return floating_video::request(self, automatic);
        }
        let Some(web) = self.current().and_then(|t| t.web.as_ref()) else {
            return Ok(());
        };
        let id = self.current().unwrap().id;
        let profile = self.spaces.profile;
        let hwnd = self.hwnd;
        let args = serde_json::json!({"expression":include_str!("../target/web/picture-in-picture.js").replace("AUTO_TRIGGER", if automatic { "true" } else { "false" }),"userGesture":true,"awaitPromise":true,"returnByValue":true});
        web.CallDevToolsProtocolMethod(
            w!("Runtime.evaluate"),
            PCWSTR(wide(&args.to_string()).as_ptr()),
            &webview2_com::CallDevToolsProtocolMethodCompletedHandler::create(Box::new(
                move |status, data| {
                    let response: serde_json::Value =
                        serde_json::from_str(&data).unwrap_or_default();
                    if automatic {
                        if status.is_ok() && response["result"]["value"] == "open" {
                            emit(hwnd, Event::SystemFloatStarted(id, profile));
                        }
                        return Ok(());
                    }
                    emit(
                        hwnd,
                        Event::PictureState(if status.is_ok() {
                            response["result"]["value"]
                                .as_str()
                                .unwrap_or("unavailable")
                                .to_owned()
                        } else {
                            "unavailable".into()
                        }),
                    );
                    Ok(())
                },
            )),
        )
    }
    pub(crate) unsafe fn prepare_video_fixture(&self) -> Result<()> {
        let web = self.current().unwrap().web.as_ref().unwrap();
        let hwnd = self.hwnd;
        let expression = r#"(async()=>{
            const canvas=document.createElement('canvas');
            canvas.width=80;canvas.height=60;
            const video=document.createElement('video');video.muted=true;
            document.body.append(video);video.srcObject=canvas.captureStream(20);
            const g=canvas.getContext('2d');
            const tick=setInterval(()=>{g.fillStyle=(Date.now()%2?'red':'blue');g.fillRect(0,0,80,60)},50);
            await video.play();clearInterval(tick);return video.videoWidth>0;
        })()"#;
        let args = serde_json::json!({"expression":expression,"awaitPromise":true,"returnByValue":true,"userGesture":true});
        web.CallDevToolsProtocolMethod(
            w!("Runtime.evaluate"),
            PCWSTR(wide(&args.to_string()).as_ptr()),
            &webview2_com::CallDevToolsProtocolMethodCompletedHandler::create(Box::new(
                move |_, data| {
                    let response: serde_json::Value =
                        serde_json::from_str(&data).unwrap_or_default();
                    emit(
                        hwnd,
                        Event::PictureState(
                            if response["result"]["value"] == true {
                                "ready"
                            } else {
                                "unavailable"
                            }
                            .to_owned(),
                        ),
                    );
                    Ok(())
                },
            )),
        )
    }
    pub(crate) unsafe fn reading_mode(&mut self) -> Result<()> {
        let Some(web) = self.current().and_then(|t| t.web.as_ref()) else {
            return Ok(());
        };
        let sheet = serde_json::json!(concat!(
            include_str!("design_system/page-controls.css"),
            "\n",
            include_str!("design_system/reader.css"),
            "\n",
            include_str!("design_system/button.css"),
            "\n",
            include_str!("design_system/tooltip.css")
        ));
        let script = include_str!("../target/web/reader.js")
            .replace(
                "READER_THEME",
                &self.browser_options.get().reader_theme.to_string(),
            )
            .replace("READER_SHEET", &sheet.to_string())
            .replace("BROWSER_TOOLTIP_WIDGET", crate::tooltip::widget());
        let hwnd = self.hwnd;
        let args =
            serde_json::json!({"expression":script,"awaitPromise":true,"returnByValue":true});
        web.CallDevToolsProtocolMethod(
            w!("Runtime.evaluate"),
            PCWSTR(wide(&args.to_string()).as_ptr()),
            &webview2_com::CallDevToolsProtocolMethodCompletedHandler::create(Box::new(
                move |status, result| {
                    let response: serde_json::Value =
                        serde_json::from_str(&result).unwrap_or_default();
                    let state = if status.is_ok() {
                        response["result"]["value"].as_str().unwrap_or("none")
                    } else {
                        "none"
                    }
                    .to_owned();
                    emit(hwnd, Event::ReaderState(state));
                    Ok(())
                },
            )),
        )
    }
}
