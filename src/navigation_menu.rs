//! History menus use Chromium entry IDs so revisiting a document preserves its native navigation state.
use crate::*;
use webview2_com::CallDevToolsProtocolMethodCompletedHandler;

pub(crate) const HOLD_TIMER: usize = 74;
const LIMIT: usize = 8;
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) enum Direction {
    Back,
    Forward,
}
impl Direction {
    pub(crate) fn from_button(hit: i32) -> Option<Self> {
        match hit {
            20 => Some(Self::Back),
            21 => Some(Self::Forward),
            _ => None,
        }
    }
}
#[derive(Debug)]
pub(crate) struct Entry {
    id: i64,
    label: String,
}
pub(crate) struct Menu {
    request: u64,
    tab: u64,
    url: String,
    position: (f32, f32),
    direction: Direction,
    entries: Vec<Entry>,
}
fn choices(json: &str, direction: Direction) -> Option<Vec<Entry>> {
    let data: serde_json::Value = serde_json::from_str(json).ok()?;
    let entries = data["entries"].as_array()?;
    let here = usize::try_from(data["currentIndex"].as_u64()?).ok()?;
    if here >= entries.len() {
        return None;
    }
    let from = match direction {
        Direction::Back => &entries[here.saturating_sub(LIMIT)..here],
        Direction::Forward => &entries[here + 1..(here + LIMIT + 1).min(entries.len())],
    };
    let mut out = from
        .iter()
        .filter_map(|entry| {
            let url = entry["url"].as_str()?;
            let title = entry["title"].as_str().unwrap_or("").trim();
            let label = if title.is_empty() { url } else { title }
                .split_whitespace()
                .collect::<Vec<_>>()
                .join(" ");
            Some(Entry {
                id: entry["id"].as_i64()?,
                label: label.chars().take(160).collect(),
            })
        })
        .collect::<Vec<_>>();
    if direction == Direction::Back {
        out.reverse();
    }
    Some(out)
}
impl App {
    pub(crate) unsafe fn request_navigation_menu(
        &mut self,
        direction: Direction,
        x: f32,
        y: f32,
    ) -> Result<()> {
        self.history_request = self.history_request.wrapping_add(1);
        let request = self.history_request;
        let Some(tab) = self.current() else {
            return Ok(());
        };
        let Some(web) = tab.web.as_ref() else {
            return Ok(());
        };
        let (id, url, hwnd) = (tab.id, tab.url.clone(), self.hwnd);
        web.CallDevToolsProtocolMethod(
            w!("Page.getNavigationHistory"),
            w!("{}"),
            &CallDevToolsProtocolMethodCompletedHandler::create(Box::new(move |r, data| {
                if r.is_ok() {
                    if let Some(entries) = choices(&data, direction) {
                        emit(
                            hwnd,
                            Event::NavigationMenu(Menu {
                                request,
                                tab: id,
                                url: url.clone(),
                                direction,
                                position: (x, y),
                                entries,
                            }),
                        );
                    }
                }
                Ok(())
            })),
        )
    }
    pub(crate) unsafe fn navigation_menu(&mut self, menu: Menu) -> Result<()> {
        if self.history_request != menu.request
            || self
                .current()
                .is_none_or(|t| t.id != menu.tab || t.url != menu.url)
            || self.settings_open
            || self.field_open
        {
            return Ok(());
        }
        let smoke_selection = self.smoke.is_some()
            && matches!(
                (self.smoke_step, menu.direction),
                (254, Direction::Back) | (255, Direction::Forward)
            );
        let chosen = if smoke_selection {
            Some(1)
        } else if menu.entries.is_empty() {
            let message = if menu.direction == Direction::Back {
                "No previous pages"
            } else {
                "No forward pages"
            };
            let mut item = components::MenuItem::new(message);
            item.enabled = false;
            self.choose_items(menu.position.0, menu.position.1, std::iter::once(item))?;
            None
        } else {
            self.choose(
                menu.position.0,
                menu.position.1,
                menu.entries.iter().map(|e| e.label.as_str()),
                "",
            )?
        };
        let Some(entry) = chosen.and_then(|i| menu.entries.get(i)) else {
            return Ok(());
        };
        let Some(web) = self.current().and_then(|t| t.web.as_ref()) else {
            return Ok(());
        };
        let arg = wide(&serde_json::json!({"entryId":entry.id}).to_string());
        let hwnd = self.hwnd;
        web.CallDevToolsProtocolMethod(
            w!("Page.navigateToHistoryEntry"),
            PCWSTR(arg.as_ptr()),
            &CallDevToolsProtocolMethodCompletedHandler::create(Box::new(move |result, _| {
                if let Err(error) = result {
                    emit(
                        hwnd,
                        Event::Notice(format!("Could not open history entry: {error}")),
                    );
                }
                Ok(())
            })),
        )
    }
    pub(crate) unsafe fn fire_history_hold(&mut self) -> Result<()> {
        let _ = KillTimer(Some(self.hwnd), HOLD_TIMER);
        let Some(direction) = Direction::from_button(self.pressed) else {
            return Ok(());
        };
        if GetCapture() != self.hwnd || !self.visual.on(visual_settings::Item::HoldHistory) {
            return Ok(());
        }
        let mut point = POINT::default();
        GetCursorPos(&mut point)?;
        ScreenToClient(self.hwnd, &mut point).ok()?;
        let x = point.x as f32 / self.scale;
        let y = point.y as f32 / self.scale;
        if self.hit(x, y) != self.pressed {
            return Ok(());
        }
        self.pressed = -1;
        let _ = ReleaseCapture();
        self.invalidate();
        self.request_navigation_menu(direction, x, y)
    }
    pub(crate) unsafe fn verify_navigation_menu(&mut self) -> Result<()> {
        const A: &str = "https://allowed.aeris.test/index.html?history=a";
        const B: &str = "https://allowed.aeris.test/index.html?history=b";
        const C: &str = "https://allowed.aeris.test/index.html?history=c";
        let ready_at = |app: &App, url: &str| {
            app.current()
                .is_some_and(|t| t.url == url && t.progress.ready)
        };
        match self.smoke_step {
            250 => {
                self.add_tab(A.into())?;
                self.smoke_step = 251;
            }
            251 if ready_at(self, A) => {
                self.action(Action::Navigate(B.into()))?;
                self.smoke_step = 252;
            }
            252 if ready_at(self, B) => {
                self.action(Action::Navigate(C.into()))?;
                self.smoke_step = 253;
            }
            253 if ready_at(self, C) => {
                self.smoke_step = 254;
                self.request_navigation_menu(Direction::Back, 0., 0.)?;
            }
            254 if ready_at(self, A) => {
                self.smoke_step = 255;
                self.request_navigation_menu(Direction::Forward, 0., 0.)?;
            }
            255 if ready_at(self, C) => {
                let id = self.current().unwrap().id;
                self.remove_tab(id, false)?;
                self.action(Action::Select(0))?;
                self.smoke_results["native_history_entry_picker_pass"] = true.into();
                self.smoke_step = 2;
            }
            _ => {}
        }
        Ok(())
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn history_choices_keep_native_ids_and_direction_with_duplicate_urls() {
        let nodes=(0..15).map(|i|serde_json::json!({"id":31+i,"url":"https://example.test","title":format!("Page {i}")})).collect::<Vec<_>>();
        let data = serde_json::json!({"currentIndex":10,"entries":nodes}).to_string();
        let back = choices(&data, Direction::Back).unwrap();
        let forward = choices(&data, Direction::Forward).unwrap();
        assert_eq!(
            back.iter().map(|e| e.id).collect::<Vec<_>>(),
            (33..=40).rev().collect::<Vec<_>>()
        );
        assert_eq!(
            forward.iter().map(|e| e.id).collect::<Vec<_>>(),
            [42, 43, 44, 45]
        );
        assert!(choices(r#"{"currentIndex":19,"entries":[]}"#, Direction::Back).is_none());
    }
}
