use crate::*;
use std::sync::OnceLock;
pub const PAGE: &str = "aeris://welcome";
fn prefix() -> &'static str {
    static TOKEN: OnceLock<String> = OnceLock::new();
    TOKEN.get_or_init(|| {
        format!(
            "aeris-welcome-{:032x}-",
            unsafe { CoCreateGuid() }
                .expect("Windows GUID generation")
                .to_u128()
        )
    })
}
pub fn document() -> String {
    include_str!("welcome.html")
        .replace("PAGE_SCRIPT", include_str!("../target/web/welcome-page.js"))
        .replace("WELCOME_TOKEN", prefix())
}
pub fn command(name: &str) -> Option<&str> {
    name.strip_prefix(prefix()).filter(|key| {
        matches!(
            *key,
            "import" | "horizontal" | "vertical" | "default" | "news" | "beta" | "finish"
        )
    })
}
impl App {
    pub(crate) fn show_first_welcome(&self) -> Result<bool> {
        if self.private_folder.is_some() || std::env::args().len() != 1 {
            return Ok(false);
        }
        self.library
            .query_row(
                "SELECT NOT EXISTS(SELECT 1 FROM desktop_settings WHERE key='welcome_complete')",
                [],
                |r| r.get(0),
            )
            .map_err(spaces::database_error)
    }
    pub(crate) unsafe fn welcome_action(&mut self, id: u64, key: &str) -> Result<()> {
        if !self.current().is_some_and(|t| t.id == id && t.url == PAGE) {
            return Ok(());
        }
        match key {
            "import" => workspace_settings::Item::ImportHtml.activate(self)?,
            "default" => desktop_settings::Item::DefaultBrowser.activate(self, 0., 0.)?,
            "horizontal" | "vertical" if (key == "horizontal") != self.preferences.horizontal => {
                self.action(Action::Orientation)?
            }
            "news" | "beta" => self.ask_name(
                NameTarget::Subscription(if key == "news" {
                    opt_in::List::News
                } else {
                    opt_in::List::Beta
                }),
                "",
            )?,
            "finish" => {
                self.library
                    .execute(
                        "INSERT OR REPLACE INTO desktop_settings VALUES('welcome_complete',1)",
                        [],
                    )
                    .map_err(spaces::database_error)?;
                if let Some(t) = self.tabs.iter_mut().find(|t| t.id == id) {
                    t.url = navigation::HOME.into();
                }
                self.navigate_tab(id)?;
            }
            _ => {}
        }
        Ok(())
    }
}
