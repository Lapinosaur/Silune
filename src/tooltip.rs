pub(crate) const CSS: &str = include_str!("design_system/tooltip.css");

pub(crate) fn widget() -> &'static str {
    include_str!("../target/web/tooltip.js")
        .trim()
        .trim_end_matches(';')
}
pub(crate) fn install(script: &str) -> String {
    script.replace("BROWSER_TOOLTIP_WIDGET", widget())
}
