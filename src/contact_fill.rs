//! Store only the user's opt-in here. The named WebView2 profile owns all saved form data.
use crate::*;
use rusqlite::{params, Connection, TransactionBehavior};
use std::collections::BTreeSet;

pub(crate) fn initialize(db: &mut Connection) -> rusqlite::Result<BTreeSet<i64>> {
    let tx = db.transaction_with_behavior(TransactionBehavior::Immediate)?;
    let exists: bool = tx.query_row(
        "SELECT EXISTS(SELECT 1 FROM sqlite_master WHERE type='table' AND name='contact_fill')",
        [],
        |r| r.get(0),
    )?;
    if !exists {
        tx.execute_batch("CREATE TABLE contact_fill(profile INTEGER PRIMARY KEY,enabled INTEGER NOT NULL CHECK(enabled IN(0,1)));")?;
        // Migrate an explicit older opt-in only to the profile of its saved window.
        tx.execute_batch("INSERT OR IGNORE INTO contact_fill SELECT DISTINCT spaces.profile,1 FROM session JOIN spaces ON spaces.id=COALESCE(json_extract(CASE WHEN json_valid(session.state) THEN session.state ELSE '{}' END,'$.space'),1) WHERE CASE WHEN json_valid(session.state) THEN json_extract(session.state,'$.autofill')=1 ELSE 0 END;")?;
    }
    tx.execute_batch("CREATE TRIGGER IF NOT EXISTS remove_contact_fill_profile AFTER DELETE ON profiles BEGIN DELETE FROM contact_fill WHERE profile=old.id; END;")?;
    tx.commit()?;
    load(db)
}
fn load(db: &Connection) -> rusqlite::Result<BTreeSet<i64>> {
    let mut q = db.prepare("SELECT profile FROM contact_fill WHERE enabled=1")?;
    let rows = q.query_map([], |r| r.get(0))?;
    rows.collect()
}
pub(crate) unsafe fn apply(web: &ICoreWebView2, enabled: bool) -> Result<()> {
    match web.Settings()?.cast::<ICoreWebView2Settings4>() {
        Ok(settings) => settings.SetIsGeneralAutofillEnabled(enabled),
        Err(e) if !enabled && e.code() == windows::Win32::Foundation::E_NOINTERFACE => Ok(()),
        Err(e) => Err(e),
    }
}
impl App {
    pub(crate) fn contact_fill_allowed(&self, profile: i64) -> bool {
        self.private_folder.is_none() && self.contact_profiles.contains(&profile)
    }
    pub(crate) unsafe fn sync_contact_fill(&mut self) -> Result<()> {
        let next = load(&self.library).map_err(spaces::database_error)?;
        if next == self.contact_profiles {
            return Ok(());
        }
        for tab in self.pages() {
            if next.contains(&tab.profile) != self.contact_profiles.contains(&tab.profile) {
                if let Some(web) = &tab.web {
                    apply(
                        web,
                        self.private_folder.is_none() && next.contains(&tab.profile),
                    )?;
                }
            }
        }
        self.contact_profiles = next;
        self.invalidate();
        Ok(())
    }
    pub(crate) unsafe fn set_contact_fill(&mut self, profile: i64, enabled: bool) -> Result<()> {
        if self.private_folder.is_some() {
            return Ok(());
        }
        self.library.execute("INSERT INTO contact_fill(profile,enabled) VALUES(?,?) ON CONFLICT(profile) DO UPDATE SET enabled=excluded.enabled",params![profile,enabled]).map_err(spaces::database_error)?;
        self.sync_contact_fill()
    }
    pub(crate) unsafe fn choose_contact_fill(&mut self) -> Result<()> {
        let profile = self.spaces.profile;
        if self.private_folder.is_some() {
            return Ok(());
        }
        let enable = !self.contact_fill_allowed(profile);
        if enable {
            let text=wide(&format!("Allow WebView2 to save names, email and street addresses, phone numbers and other form entries in the {} profile? Select a suggestion to fill a form. Your Windows address book stays separate.",self.spaces.profile_name));
            if MessageBoxW(
                Some(self.hwnd),
                PCWSTR(text.as_ptr()),
                w!("Allow contact and form suggestions?"),
                MB_YESNO | MB_DEFBUTTON2 | MB_ICONQUESTION,
            ) != IDYES
            {
                return Ok(());
            }
        }
        self.set_contact_fill(profile, enable)
    }
    pub(crate) unsafe fn check_contact_profile_isolation(&mut self) -> Result<bool> {
        let mut allowed = false;
        let mut other = false;
        for tab in self.pages() {
            if let Some(web) = &tab.web {
                let mut enabled = BOOL(0);
                web.Settings()?
                    .cast::<ICoreWebView2Settings4>()?
                    .IsGeneralAutofillEnabled(&mut enabled)?;
                if tab.profile == 1 {
                    allowed |= enabled.as_bool();
                } else if tab.profile == self.spaces.profile {
                    other |= !enabled.as_bool();
                }
            }
        }
        self.set_contact_fill(1, false)?;
        Ok(allowed && other)
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn legacy_form_consent_is_bound_to_saved_profile_and_never_resurrected() -> rusqlite::Result<()>
    {
        let mut db = library::open(true)?;
        db.execute("INSERT INTO profiles VALUES(2,'Fixture')", [])?;
        db.execute("INSERT INTO spaces VALUES(2,2,'Testing',NULL)", [])?;
        db.execute(
            "INSERT INTO session VALUES(1,?)",
            [r#"{"space":2,"autofill":true}"#],
        )?;
        assert_eq!(initialize(&mut db)?, [2].into_iter().collect());
        db.execute("UPDATE contact_fill SET enabled=0 WHERE profile=2", [])?;
        assert!(initialize(&mut db)?.is_empty());
        Ok(())
    }
}
