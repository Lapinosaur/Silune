use crate::*;
use std::rc::Rc;

/// Asked only by the local launcher supervising this process.
pub(super) const QUERY: u32 = WM_APP + 0x496;

#[derive(Default)]
pub(super) struct Reload {
    sampled: Option<Instant>,
    tabs: Vec<(u64, u64)>,
    waiting: Rc<Cell<usize>>,
    clear: Rc<Cell<bool>>,
}
impl App {
    pub(super) unsafe fn dev_reload_ready(&mut self) -> bool {
        if std::env::var_os("SILUNE_DEV_WATCH").is_none()
            || self.private_folder.is_some()
            || self.download_shelf.has_active_downloads()
            || self.transfers.busy()
            || self.floating_video.is_some()
            || self.video.is_some()
            || !IsWindowEnabled(self.hwnd).as_bool()
        {
            return false;
        }
        let tabs: Vec<_> = self
            .pages()
            .filter(|t| {
                t.assistant.is_some() && !t.rest.asleep() && (t.web.is_some() || t.requested.get())
            })
            .map(|t| (t.id, t.generation))
            .collect();
        if tabs.is_empty() {
            return true;
        }
        if self.dev_reload.tabs == tabs
            && self
                .dev_reload
                .sampled
                .is_some_and(|t| t.elapsed().as_secs() < 5)
        {
            return self.dev_reload.waiting.get() == 0
                && self.dev_reload.clear.get()
                && self
                    .pages()
                    .filter(|t| tabs.iter().any(|(id, _)| *id == t.id))
                    .all(|t| t.player_documents.idle_confirmed());
        }
        let waiting = Rc::new(Cell::new(tabs.len()));
        let clear = Rc::new(Cell::new(true));
        self.dev_reload = dev_reload::Reload {
            sampled: Some(Instant::now()),
            tabs: tabs.clone(),
            waiting: waiting.clone(),
            clear: clear.clone(),
        };
        for (id, _) in tabs {
            let Some((tab, web)) = self
                .pages()
                .find(|t| t.id == id)
                .and_then(|tab| tab.web.as_ref().map(|web| (tab, web)))
            else {
                clear.set(false);
                waiting.set(waiting.get().saturating_sub(1));
                continue;
            };
            let (jobs, ready) = (waiting.clone(), clear.clone());
            tab.probe_idle_documents(web, move |safe| {
                if !safe {
                    ready.set(false);
                }
                jobs.set(jobs.get().saturating_sub(1));
            });
        }
        false
    }
}
