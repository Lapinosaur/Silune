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
pub fn document(arc: &str, horizontal: bool, assistant: usize, style: &str) -> String {
    include_str!("welcome.html")
        .replace("INTERNAL_CSS", crate::components::INTERNAL_PAGE_CSS)
        .replace("CONTROL_STYLE", style)
        .replace(
            "WELCOME_CSS",
            concat!(
                include_str!("design_system/welcome-components.css"),
                "\n",
                include_str!("welcome.css")
            ),
        )
        .replace(
            "ASSISTANT_ICON_LICENSE",
            include_str!("../licenses/LobeHub-Icons-LICENSE.txt"),
        )
        .replace("BUTTON_CSS", crate::components::ACTION_CSS)
        .replace(
            "INITIAL_LAYOUT",
            if horizontal { "horizontal" } else { "vertical" },
        )
        .replace(
            "PAGE_SCRIPT",
            &crate::tooltip::install(include_str!("../target/web/welcome-page.js")),
        )
        .replace("WELCOME_TOKEN", prefix())
        .replace(
            "ASSISTANT_OPTIONS",
            &side_panel::assistant_options(assistant),
        )
        .replace("ARC_BUTTON_STATE", arc)
}
pub fn command(name: &str) -> Option<&str> {
    name.strip_prefix(prefix()).filter(|key| {
        matches!(
            *key,
            "import"
                | "arc-apply"
                | "arc-undo"
                | "horizontal"
                | "layout-state"
                | "assistant-0"
                | "assistant-1"
                | "assistant-2"
                | "assistant-3"
                | "assistant-4"
                | "vertical"
                | "default"
                | "news"
                | "beta"
                | "finish"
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
            value if value.starts_with("assistant-") => {
                if let Ok(index) = value["assistant-".len()..].parse::<usize>() {
                    self.save_assistant(index)?;
                }
            }
            "import" => {
                let previous = std::mem::take(&mut self.status);
                let result = workspace_settings::Item::ImportHtml.activate(self);
                let message = result
                    .as_ref()
                    .err()
                    .map(|e| e.message().to_string())
                    .unwrap_or_else(|| self.status.clone());
                if self.status.is_empty() {
                    self.status = previous;
                }
                if let Some(web) = self.current().and_then(|t| t.web.as_ref()) {
                    let script = wide(&format!(
                        "window.dispatchEvent(new CustomEvent('silune-import',{{detail:{}}}));",
                        serde_json::json!(message)
                    ));
                    web.ExecuteScript(PCWSTR(script.as_ptr()), None)?;
                }
                result?;
            }
            "arc-apply" | "arc-undo" => {
                let action = self.arc_button();
                if (action == "Apply" && key == "arc-apply")
                    || (action == "Undo" && key == "arc-undo")
                {
                    self.arc_preset()?;
                }
                if let Some(web) = self
                    .current()
                    .filter(|t| t.id == id && t.url == PAGE)
                    .and_then(|t| t.web.as_ref())
                {
                    let state =
                        serde_json::json!({"action": self.arc_button(), "message": self.status});
                    let script = wide(&format!(
                        "window.dispatchEvent(new CustomEvent('silune-arc',{{detail:{state}}}));"
                    ));
                    web.ExecuteScript(PCWSTR(script.as_ptr()), None)?;
                }
            }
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
        if matches!(
            key,
            "layout-state" | "horizontal" | "vertical" | "arc-apply" | "arc-undo"
        ) {
            if let Some(web) = self
                .current()
                .filter(|t| t.id == id && t.url == PAGE)
                .and_then(|t| t.web.as_ref())
            {
                let layout = if self.preferences.horizontal {
                    "horizontal"
                } else {
                    "vertical"
                };
                let script = wide(&format!(
                    "window.dispatchEvent(new CustomEvent('silune-layout',{{detail:'{layout}'}}));"
                ));
                web.ExecuteScript(PCWSTR(script.as_ptr()), None)?;
            }
        }
        Ok(())
    }
}
