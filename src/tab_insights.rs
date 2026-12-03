use crate::*;
use base64::{engine::general_purpose::STANDARD, Engine};
use std::os::windows::io::{AsRawHandle, FromRawHandle, OwnedHandle};
use windows::Win32::{
    Graphics::Imaging::IWICBitmap,
    System::{
        ProcessStatus::{K32GetProcessMemoryInfo, PROCESS_MEMORY_COUNTERS},
        Threading::{GetExitCodeProcess, OpenProcess, PROCESS_QUERY_INFORMATION, PROCESS_VM_READ},
    },
    UI::Shell::SHCreateMemStream,
};

#[derive(Default)]
pub(super) struct Insights {
    pub title: String,
    pub description: String,
    pub artwork: Option<IWICBitmap>,
    pub memory: Option<Memory>,
    pub renderer: Option<Renderer>,
    last_memory: Option<Instant>,
    last_metadata: Option<Instant>,
}

#[derive(Default, serde::Deserialize)]
pub(super) struct Metadata {
    title: String,
    description: String,
    image: String,
}

impl Insights {
    pub(super) unsafe fn set_metadata(&mut self, metadata: Metadata) {
        self.title = metadata.title.chars().take(240).collect();
        self.description = metadata.description.chars().take(400).collect();
        if let Some(encoded) = metadata
            .image
            .strip_prefix("data:image/jpeg;base64,")
            .filter(|s| s.len() <= 192_000)
        {
            if let Some(image) = STANDARD
                .decode(encoded)
                .ok()
                .and_then(|bytes| SHCreateMemStream(Some(&bytes)))
                .and_then(|stream| glance::thumbnail(&stream).ok())
            {
                self.artwork = Some(image);
            }
        }
    }
}

pub(super) enum Memory {
    Renderer(u64),
    ScriptHeap(u64),
}

impl Memory {
    pub(super) fn label(&self) -> String {
        let (bytes, label) = match self {
            Self::Renderer(n) => (*n, "RAM (renderer total)"),
            Self::ScriptHeap(n) => (*n, "renderer JS heap"),
        };
        format!("{:.1} MB {label}", bytes as f64 / 1_000_000.)
    }
}

pub(super) struct Renderer(OwnedHandle);
impl Renderer {
    pub(super) unsafe fn memory(&self) -> Option<Memory> {
        let handle = HANDLE(self.0.as_raw_handle());
        let mut exit = 0;
        GetExitCodeProcess(handle, &mut exit).ok()?;
        if exit != STILL_ACTIVE.0 as u32 {
            return None;
        }
        let cb = size_of::<PROCESS_MEMORY_COUNTERS>() as u32;
        let mut counters = PROCESS_MEMORY_COUNTERS {
            cb,
            ..Default::default()
        };
        K32GetProcessMemoryInfo(handle, &mut counters, cb)
            .as_bool()
            .then_some(Memory::Renderer(counters.WorkingSetSize as u64))
    }
}

// Only attribute a working set when the environment has one renderer with live
// frames. A renderer can serve several tabs; never divide its footprint by tab count.
unsafe fn single_renderer(
    processes: &ICoreWebView2ProcessExtendedInfoCollection,
) -> Option<Renderer> {
    let mut count = 0;
    processes.Count(&mut count).ok()?;
    let mut pid = None;
    for n in 0..count {
        let process = processes.GetValueAtIndex(n).ok()?;
        let info = process.ProcessInfo().ok()?;
        let mut kind = COREWEBVIEW2_PROCESS_KIND::default();
        info.Kind(&mut kind).ok()?;
        if kind != COREWEBVIEW2_PROCESS_KIND_RENDERER {
            continue;
        }
        let frames = process.AssociatedFrameInfos().ok()?;
        let mut live = BOOL(0);
        frames.GetIterator().ok()?.HasCurrent(&mut live).ok()?;
        if !live.as_bool() {
            continue;
        }
        if pid.is_some() {
            return None;
        }
        let mut candidate = 0;
        info.ProcessId(&mut candidate).ok()?;
        pid = Some(u32::try_from(candidate).ok()?);
    }
    let handle = OpenProcess(PROCESS_QUERY_INFORMATION | PROCESS_VM_READ, false, pid?).ok()?;
    Some(Renderer(OwnedHandle::from_raw_handle(handle.0)))
}

pub(super) unsafe fn request_heap(web: &ICoreWebView2, hwnd: HWND, id: u64, generation: u64) {
    let _ = page_capture::command(
        web,
        w!("Runtime.getHeapUsage"),
        serde_json::json!({}),
        move |result| {
            let memory = result
                .ok()
                .and_then(|v| v["usedSize"].as_f64())
                .filter(|v| v.is_finite() && *v >= 0.)
                .map(|n| Memory::ScriptHeap(n as u64));
            emit(hwnd, Event::TabMemory(id, generation, memory));
            Ok(())
        },
    );
}

impl App {
    pub(super) unsafe fn read_preview_memory(&mut self, id: u64) {
        let Some(tab) = self.tabs.iter_mut().find(|t| t.id == id) else {
            return;
        };
        let Some(web) = tab.web.clone() else { return };
        if tab
            .insights
            .last_memory
            .is_some_and(|t| t.elapsed().as_secs() < 5)
        {
            return;
        }
        tab.insights.last_memory = Some(Instant::now());
        let hwnd = self.hwnd;
        let generation = tab.generation;
        if let Some(sample) = tab
            .insights
            .renderer
            .as_ref()
            .and_then(|renderer| renderer.memory())
        {
            tab.insights.memory = Some(sample);
            return;
        }
        tab.insights.renderer = None;
        if tab.rest.asleep() {
            return;
        }
        if let Ok(env) = web
            .cast::<ICoreWebView2_2>()
            .and_then(|w| w.Environment())
            .and_then(|e| e.cast::<ICoreWebView2Environment13>())
        {
            let request = env.GetProcessExtendedInfos(
                &webview2_com::GetProcessExtendedInfosCompletedHandler::create(Box::new(
                    move |r, infos| {
                        let renderer = r.ok().and(infos).and_then(|v| single_renderer(&v));
                        if let Some(renderer) = renderer {
                            emit(hwnd, Event::TabRenderer(id, generation, renderer));
                        } else {
                            emit(hwnd, Event::TabHeapSample(id, generation));
                        }
                        Ok(())
                    },
                )),
            );
            if request.is_ok() {
                return;
            }
        }
        emit(hwnd, Event::TabHeapSample(id, generation));
    }
    pub(super) unsafe fn read_preview_heap(&self, id: u64, generation: u64) {
        let Some(t) = self
            .tabs
            .iter()
            .find(|t| t.id == id && t.generation == generation)
        else {
            return;
        };
        let hwnd = self.hwnd;
        let Some(web) = t.web.as_ref().filter(|_| !t.rest.asleep()) else {
            return;
        };
        request_heap(web, hwnd, id, generation);
    }

    pub(super) unsafe fn read_preview_metadata(&mut self, id: u64, hover: bool) {
        if self.private_folder.is_some() || self.preferences.hide_pin_previews {
            return;
        }
        let Some(t) = self.tabs.iter_mut().find(|t| {
            t.id == id && t.progress.ready && !t.preview_asleep() && shield::host(&t.url).is_some()
        }) else {
            return;
        };
        let Some(web) = &t.web else { return };
        if hover
            && t.insights
                .last_metadata
                .is_some_and(|time| time.elapsed().as_secs() < 60)
        {
            return;
        }
        if hover {
            t.insights.last_metadata = Some(Instant::now());
        }
        let hwnd = self.hwnd;
        let generation = t.generation;
        let script = include_str!("../target/web/tab-preview.js").replace(
            "SILUNE_FETCH_PREVIEW",
            if hover && t.insights.artwork.is_none() {
                "true"
            } else {
                "false"
            },
        );
        let target = web.clone();
        let _ = page_capture::in_page_world(web, "SiluneTabPreview", move |context| {
            page_capture::command(
                &target,
                w!("Runtime.evaluate"),
                serde_json::json!({"contextId":context,"expression":script,"returnByValue":true,"awaitPromise":true}),
                move |value| {
                    if let Ok(meta) = value.and_then(|mut v| {
                        serde_json::from_value(v["result"]["value"].take())
                            .map_err(|_| Error::from(E_FAIL))
                    }) {
                        emit(hwnd, Event::TabMetadata(id, generation, meta));
                    }
                    Ok(())
                },
            )
        });
    }
}

pub(super) fn recency(seconds: Option<u64>, visible: bool) -> String {
    if visible {
        return "Viewing now".into();
    }
    let Some(seconds) = seconds else {
        return "Not viewed yet".into();
    };
    if seconds < 60 {
        return "Last viewed just now".into();
    }
    let (amount, unit) = match seconds {
        60..3600 => (seconds / 60, "m"),
        3600..86400 => (seconds / 3600, "h"),
        _ => (seconds / 86400, "d"),
    };
    format!("Last viewed {amount}{unit} ago")
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn recency_distinguishes_unseen_active_and_background_tabs() {
        assert_eq!(recency(None, false), "Not viewed yet");
        assert_eq!(recency(None, true), "Viewing now");
        assert_eq!(recency(Some(59), false), "Last viewed just now");
        assert_eq!(recency(Some(60), false), "Last viewed 1m ago");
        assert_eq!(recency(Some(25_200), false), "Last viewed 7h ago");
        assert_eq!(recency(Some(86_400), false), "Last viewed 1d ago");
    }
}
