use crate::*;
use rusqlite::{params, Connection, OptionalExtension};
use std::time::{Duration, Instant};

pub(super) const QUERY: u32 = WM_APP + 116;
const BLOCKED: isize = 0;
const READY: isize = 1;
const CHECKING: isize = 2;

pub(super) const SCHEMA: &str = "
CREATE TABLE IF NOT EXISTS twin_last_use(twin INTEGER PRIMARY KEY, touched INTEGER NOT NULL);
CREATE TRIGGER IF NOT EXISTS forget_twin_last_use AFTER DELETE ON shared_tabs BEGIN
 DELETE FROM twin_last_use WHERE twin=OLD.id;
END;
CREATE TABLE IF NOT EXISTS automatically_closed_twins(twin INTEGER PRIMARY KEY, touched INTEGER NOT NULL, closed INTEGER NOT NULL);
CREATE INDEX IF NOT EXISTS closed_twins_time ON automatically_closed_twins(closed);";

pub(super) fn save_touch(db: &Connection, tab: &Tab, touched: u64) -> rusqlite::Result<()> {
    if let Some(twin) = &tab.twin {
        db.execute("INSERT INTO twin_last_use(twin,touched) SELECT id,?2 FROM shared_tabs WHERE id=?1
            ON CONFLICT(twin) DO UPDATE SET touched=excluded.touched WHERE excluded.touched>twin_last_use.touched",
            params![twin.id, touched])?;
    }
    Ok(())
}

pub(super) fn archived_at(db: &Connection, twin: i64) -> rusqlite::Result<Option<u64>> {
    db.query_row(
        "SELECT touched FROM automatically_closed_twins WHERE twin=?",
        [twin],
        |r| r.get(0),
    )
    .optional()
}

// The archive entry, the retirement marker and removal from sharing commit together.
// A late peer must never replace an entry the user already restored or removed.
pub(super) fn archive_once(db: &Connection, twin: i64) -> rusqlite::Result<bool> {
    let inserted = db.execute("INSERT OR IGNORE INTO automatically_closed_twins(twin,touched,closed) VALUES(?,?,unixepoch())",
        params![twin, tab_sleep::unix_seconds()])?;
    if inserted != 0 {
        db.execute("DELETE FROM shared_tabs WHERE id=?", [twin])?;
    }
    Ok(inserted != 0)
}

#[derive(Clone, Copy)]
pub(super) struct Check {
    stamp: Instant,
    generation: u64,
    result: Option<bool>,
}

impl App {
    // Only called once local protections, including unsaved input, have passed.
    pub(super) unsafe fn twins_allow_retirement(&self, tab: &Tab) -> Result<bool> {
        let Some(twin) = tab.twin.as_ref().filter(|_| self.share_tabs) else {
            return Ok(true);
        };
        if archived_at(&self.library, twin.id)
            .map_err(spaces::database_error)?
            .is_some()
        {
            return Ok(true);
        }
        let touched: Option<u64> = self
            .library
            .query_row(
                "SELECT touched FROM twin_last_use WHERE twin=?",
                [twin.id],
                |r| r.get(0),
            )
            .optional()
            .map_err(spaces::database_error)?;
        if touched.is_some_and(|at| !self.touch_expired(at)) {
            return Ok(false);
        }
        let peers = quit::peer_windows(self.hwnd);
        if closed_window::open_slots(&self.library).len() > 1 + peers.len() {
            // A window still starting, closing, or running a different build cannot vote.
            return Ok(false);
        }
        let mut retry = 0;
        let deadline = Instant::now() + Duration::from_millis(50);
        for hwnd in peers {
            let timeout = deadline
                .saturating_duration_since(Instant::now())
                .as_millis() as u32;
            if timeout == 0 {
                retry = retry.max(1);
                break;
            }
            let mut reply = 0;
            let sent = SendMessageTimeoutW(
                hwnd,
                QUERY,
                WPARAM(twin.id as usize),
                LPARAM(0),
                SMTO_ABORTIFHUNG | SMTO_BLOCK,
                timeout,
                Some(&mut reply),
            );
            if sent.0 == 0 || reply == CHECKING as usize {
                retry = retry.max(1);
            } else if reply != READY as usize {
                retry = 8;
            }
        }
        if retry != 0 {
            tab.rest.retry_peer_check(retry);
            if let Some((pair, deck)) = self.split_decks().find(|(pair, _)| pair.contains(&tab.id))
            {
                for partner in deck.iter().filter(|t| pair.contains(&t.id)) {
                    partner.rest.retry_peer_check(retry);
                }
            }
        }
        Ok(retry == 0)
    }

    pub(super) unsafe fn twin_idle_reply(&self, twin: i64) -> LRESULT {
        if self.private_folder.is_some() {
            return LRESULT(READY);
        }
        let Some(tab) = self
            .pages()
            .find(|t| t.twin.as_ref().is_some_and(|copy| copy.id == twin))
        else {
            return LRESULT(READY);
        };
        let mut reply = self.document_idle_reply(tab);
        if let Some((pair, deck)) = self.split_decks().find(|(pair, _)| pair.contains(&tab.id)) {
            if let Some(other) = deck.iter().find(|t| pair.contains(&t.id) && t.id != tab.id) {
                let partner = self.document_idle_reply(other);
                if partner == BLOCKED || reply == READY {
                    reply = partner;
                }
            } else {
                reply = BLOCKED;
            }
        }
        LRESULT(reply)
    }

    unsafe fn document_idle_reply(&self, tab: &Tab) -> isize {
        if self.idle_blocked(tab)
            || !self.retirement_due(tab)
            || tab.rest.pending.get()
            || !self.idle_address_allowed(tab, true).unwrap_or(false)
        {
            return BLOCKED;
        }
        if tab.web.is_none() {
            return if tab.requested.get() { BLOCKED } else { READY };
        }
        if !tab.progress.ready {
            return BLOCKED;
        }
        if tab.rest.asleep() {
            return READY;
        }
        if let Some(check) = tab.rest.peer_check.get().filter(|c| {
            c.generation == tab.generation && c.stamp.elapsed() < Duration::from_secs(4)
        }) {
            return match check.result {
                Some(true) if tab.player_documents.idle_confirmed() => READY,
                Some(true) => BLOCKED,
                Some(false) => BLOCKED,
                None => CHECKING,
            };
        }
        let stamp = Instant::now();
        tab.rest.peer_check.set(Some(Check {
            stamp,
            generation: tab.generation,
            result: None,
        }));
        // WebView2 must run outside the synchronous cross-process window message.
        emit(
            self.hwnd,
            Event::CheckTwinIdle(tab.id, tab.generation, stamp),
        );
        CHECKING
    }

    pub(super) unsafe fn check_twin_document(
        &self,
        id: u64,
        generation: u64,
        stamp: Instant,
    ) -> Result<()> {
        let Some(tab) = self
            .pages()
            .find(|t| t.id == id && t.generation == generation)
        else {
            return Ok(());
        };
        let Some(web) = &tab.web else { return Ok(()) };
        let check = tab.rest.peer_check.clone();
        let finish = move |safe| {
            if let Some(current) = check
                .get()
                .filter(|c| c.stamp == stamp && c.generation == generation)
            {
                check.set(Some(Check {
                    result: Some(safe),
                    ..current
                }));
            }
        };
        let mut audio = BOOL(0);
        web.cast::<ICoreWebView2_8>()?
            .IsDocumentPlayingAudio(&mut audio)?;
        if audio.as_bool() {
            finish(false);
            return Ok(());
        }
        tab.probe_idle_documents(web, finish);
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_failed_archive_keeps_the_shared_identity_and_a_late_copy_cannot_archive_twice(
    ) -> rusqlite::Result<()> {
        let mut db = library::open(true)?;
        db.execute(
            "INSERT INTO shared_tabs(id,space,epoch,url) VALUES(1,1,1,'https://fixture.test/')",
            [],
        )?;
        let tx = db.transaction()?;
        assert!(archive_once(&tx, 1)?);
        tx.rollback()?;
        assert_eq!(archived_at(&db, 1)?, None);
        assert!(db.query_row(
            "SELECT EXISTS(SELECT 1 FROM shared_tabs WHERE id=1)",
            [],
            |r| r.get::<_, bool>(0)
        )?);
        let tx = db.transaction()?;
        assert!(archive_once(&tx, 1)?);
        tx.commit()?;
        let tx = db.transaction()?;
        assert!(!archive_once(&tx, 1)?);
        tx.commit()
    }
}
