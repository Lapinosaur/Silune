use crate::*;
use base64::{engine::general_purpose::STANDARD, Engine};
use serde_json::{json, Value};
use std::{
    fs::OpenOptions,
    io::Write,
    path::Path,
    time::{SystemTime, UNIX_EPOCH},
};
use webview2_com::CallDevToolsProtocolMethodCompletedHandler;
use windows::Win32::{
    Graphics::Imaging::*,
    System::{DataExchange::*, Memory::*},
};

fn invalid(message: &str) -> Error {
    Error::new(E_FAIL, message)
}
pub(crate) unsafe fn command(
    web: &ICoreWebView2,
    method: PCWSTR,
    args: Value,
    done: impl Fn(Result<Value>) -> Result<()> + 'static,
) -> Result<()> {
    target_command(web, None, method, args, done)
}
pub(crate) unsafe fn in_page_world(
    web: &ICoreWebView2,
    name: &'static str,
    evaluate: impl Fn(i64) -> Result<()> + Clone + 'static,
) -> Result<()> {
    let target = web.clone();
    page_capture::command(web, w!("Page.getFrameTree"), json!({}), move |reply| {
        let Ok(tree) = reply else { return Ok(()) };
        let frame = &tree["frameTree"]["frame"];
        if !frame["url"]
            .as_str()
            .is_some_and(|url| url.starts_with("https://") || url.starts_with("http://"))
        {
            return Ok(());
        }
        let evaluate = evaluate.clone();
        page_capture::command(
            &target,
            w!("Page.createIsolatedWorld"),
            json!({"frameId": frame["id"], "worldName": name}),
            move |reply| {
                let Some(context) = reply.ok().and_then(|r| r["executionContextId"].as_i64())
                else {
                    return Ok(());
                };
                evaluate(context)
            },
        )
    })
}
pub(crate) unsafe fn target_command(
    web: &ICoreWebView2,
    session: Option<&str>,
    method: PCWSTR,
    args: Value,
    done: impl Fn(Result<Value>) -> Result<()> + 'static,
) -> Result<()> {
    let parameters = wide(&args.to_string());
    let handler =
        CallDevToolsProtocolMethodCompletedHandler::create(Box::new(move |status, text| {
            done(status.and_then(|_| {
                serde_json::from_str(&text).map_err(|_| invalid("Invalid response from WebView2"))
            }))
        }));
    if let Some(id) = session {
        web.cast::<ICoreWebView2_11>()?
            .CallDevToolsProtocolMethodForSession(
                PCWSTR(wide(id).as_ptr()),
                method,
                PCWSTR(parameters.as_ptr()),
                &handler,
            )
    } else {
        web.CallDevToolsProtocolMethod(method, PCWSTR(parameters.as_ptr()), &handler)
    }
}
struct Capture {
    hwnd: HWND,
    folder: Option<PathBuf>,
}
impl Capture {
    unsafe fn snap(&self, web: &ICoreWebView2, bounds: Option<&Value>) -> Result<()> {
        let mut args =
            json!({"format":"png","fromSurface":true,"captureBeyondViewport":bounds.is_some()});
        if let Some(r) = bounds {
            let x = r["x"].as_f64().unwrap_or(0.);
            let y = r["y"].as_f64().unwrap_or(0.);
            let w = r["width"].as_f64().unwrap_or(0.);
            let h = r["height"].as_f64().unwrap_or(0.);
            if w < 1. || h < 1. || w > 32767. || h > 32767. || w * h > 32_000_000. {
                return Err(invalid("Select a smaller area (up to 32 megapixels)."));
            }
            args["clip"] = json!({"x":x,"y":y,"width":w,"height":h,"scale":1});
        }
        let hwnd = self.hwnd;
        let folder = self.folder.clone();
        command(web, w!("Page.captureScreenshot"), args, move |result| {
            let saved = (|| -> Result<String> {
                let image = result?;
                let encoded = image["data"]
                    .as_str()
                    .ok_or_else(|| invalid("The page could not be captured."))?;
                let png = STANDARD
                    .decode(encoded)
                    .map_err(|_| invalid("Invalid PNG from WebView2"))?;
                copy_png(hwnd, &png)?;
                if let Some(dir) = folder.as_ref() {
                    let path = save_png(dir, &png)
                        .map_err(|e| invalid(&format!("Capture copied, but saving failed: {e}")))?;
                    return Ok(format!("Capture copied and saved to {}.", path.display()));
                }
                Ok("Capture copied.".into())
            })();
            emit(hwnd, Event::Notice(saved.unwrap_or_else(|e| e.message())));
            Ok(())
        })
    }
}

fn save_png(dir: &Path, bytes: &[u8]) -> std::io::Result<PathBuf> {
    let stamp = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap_or_default()
        .as_millis();
    for seq in 0..100 {
        let file = if seq == 0 {
            format!("Search capture {stamp}.png")
        } else {
            format!("Search capture {stamp}-{seq}.png")
        };
        let path = dir.join(file);
        let mut output = match OpenOptions::new().write(true).create_new(true).open(&path) {
            Err(e) if e.kind() == std::io::ErrorKind::AlreadyExists => continue,
            other => other?,
        };
        if let Err(e) = output.write_all(bytes) {
            drop(output);
            let _ = std::fs::remove_file(&path);
            return Err(e);
        }
        return Ok(path);
    }
    Err(std::io::ErrorKind::AlreadyExists.into())
}

unsafe fn set_clip(format: u32, data: &[u8]) -> Result<()> {
    let mem = GlobalAlloc(GMEM_MOVEABLE, data.len())?;
    let result = (|| -> Result<()> {
        let ptr = GlobalLock(mem);
        if ptr.is_null() {
            return Err(Error::from_thread());
        }
        std::ptr::copy_nonoverlapping(data.as_ptr(), ptr.cast(), data.len());
        let _ = GlobalUnlock(mem);
        SetClipboardData(format, Some(HANDLE(mem.0)))?;
        Ok(())
    })();
    if result.is_err() {
        let _ = GlobalFree(Some(mem));
    }
    result
}
unsafe fn copy_png(hwnd: HWND, png: &[u8]) -> Result<()> {
    let factory: IWICImagingFactory =
        CoCreateInstance(&CLSID_WICImagingFactory, None, CLSCTX_INPROC_SERVER)?;
    let stream = factory.CreateStream()?;
    stream.InitializeFromMemory(png)?;
    let frame = factory
        .CreateDecoderFromStream(&stream, std::ptr::null(), WICDecodeMetadataCacheOnLoad)?
        .GetFrame(0)?;
    let (mut w, mut h) = (0, 0);
    frame.GetSize(&mut w, &mut h)?;
    if u64::from(w) * u64::from(h) > 32_000_000 {
        return Err(invalid("The capture is too large."));
    }
    let conv = factory.CreateFormatConverter()?;
    conv.Initialize(
        &frame,
        &GUID_WICPixelFormat32bppBGR,
        WICBitmapDitherTypeNone,
        None,
        0.,
        WICBitmapPaletteTypeCustom,
    )?;
    let header = BITMAPINFOHEADER {
        biSize: size_of::<BITMAPINFOHEADER>() as u32,
        biWidth: w as i32,
        biHeight: -(h as i32),
        biPlanes: 1,
        biBitCount: 32,
        biSizeImage: w * h * 4,
        ..Default::default()
    };
    let mut dib = vec![0u8; size_of::<BITMAPINFOHEADER>() + (w * h * 4) as usize];
    dib.as_mut_ptr()
        .cast::<BITMAPINFOHEADER>()
        .write_unaligned(header);
    conv.CopyPixels(
        std::ptr::null(),
        w * 4,
        &mut dib[size_of::<BITMAPINFOHEADER>()..],
    )?;
    OpenClipboard(Some(hwnd))?;
    let result = (|| -> Result<()> {
        EmptyClipboard()?;
        set_clip(8, &dib)?;
        let format = RegisterClipboardFormatW(w!("PNG"));
        if format != 0 {
            set_clip(format, png)?;
        }
        Ok(())
    })();
    let _ = CloseClipboard();
    result
}

impl App {
    pub(crate) unsafe fn capture_page(&mut self, x: f32, y: f32) -> Result<()> {
        let Some(mode) = self.choose(
            x,
            y,
            ["Select an area or element…", "Visible page", "Whole page"].into_iter(),
            "",
        )?
        else {
            return Ok(());
        };
        self.start_page_capture(mode)
    }
    pub(crate) unsafe fn start_page_capture(&mut self, mode: usize) -> Result<()> {
        let Some(web) = self.current().and_then(|t| t.web.clone()) else {
            return Ok(());
        };
        let job = Capture {
            hwnd: self.hwnd,
            folder: if self.browser_options.get().copy_only {
                None
            } else {
                Some(PathBuf::from(self.download_folder()?))
            },
        };
        if self.settings_open {
            self.action(Action::Settings)?;
        }
        self.layout();
        let hwnd = self.hwnd;
        let target = web.clone();
        match mode {
            0 => command(
                &web,
                w!("Runtime.evaluate"),
                json!({"expression":crate::browser::with_hint_style(include_str!("../target/web/capture-area.js")),"awaitPromise":true,"returnByValue":true}),
                move |response| {
                    let result = response.and_then(|v| {
                        if !v["exceptionDetails"].is_null() {
                            return Err(invalid("The selection was interrupted."));
                        }
                        let rect = &v["result"]["value"];
                        if rect.is_null() {
                            return Ok(());
                        }
                        job.snap(&target, Some(rect))
                    });
                    if let Err(e) = result {
                        emit(hwnd, Event::Notice(e.message()));
                    }
                    Ok(())
                },
            ),
            1 => job.snap(&web, None),
            _ => command(
                &web,
                w!("Page.getLayoutMetrics"),
                json!({}),
                move |response| {
                    let result =
                        response.and_then(|v| job.snap(&target, Some(&v["cssContentSize"])));
                    if let Err(e) = result {
                        emit(hwnd, Event::Notice(e.message()));
                    }
                    Ok(())
                },
            ),
        }
    }
}
