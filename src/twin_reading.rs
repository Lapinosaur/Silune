use serde::{Deserialize, Serialize};
#[derive(Serialize, Deserialize, Default)]
pub(crate) struct Detail {
    anchor: Option<(String, i64)>,
    nodes: Vec<Scroller>,
}
#[derive(Serialize, Deserialize)]
struct Scroller {
    path: (String, Vec<u16>),
    x: i64,
    y: i64,
    anchor: Option<(String, i64)>,
}
fn valid_id(s: &str) -> bool {
    s.len() <= 96
        && s.bytes()
            .all(|c| c.is_ascii_alphanumeric() || matches!(c, b'_' | b'-'))
}
fn coordinate(n: i64) -> bool {
    (-20_000_000..=20_000_000).contains(&n)
}
fn anchor(a: &Option<(String, i64)>) -> bool {
    a.as_ref()
        .is_none_or(|(s, n)| !s.is_empty() && valid_id(s) && coordinate(*n))
}
impl Detail {
    pub(crate) fn valid(&self) -> bool {
        self.nodes.len() <= 6
            && anchor(&self.anchor)
            && self.nodes.iter().all(|p| {
                valid_id(&p.path.0)
                    && p.path.1.len() <= 16
                    && p.path.1.iter().all(|i| *i <= 1024)
                    && coordinate(p.x)
                    && coordinate(p.y)
                    && anchor(&p.anchor)
            })
    }
}
pub(crate) fn unpack(data: &str) -> Option<(String, i64, i64, String)> {
    if data.len() > 32_768 {
        return None;
    }
    let (url, x, y, detail): (String, i64, i64, Detail) = serde_json::from_str(data).ok()?;
    (coordinate(x) && coordinate(y) && detail.valid())
        .then(|| (url, x, y, serde_json::to_string(&detail).unwrap()))
}
pub(crate) fn install(url: &str, position: Option<(i64, i64)>, detail: Option<&str>) -> String {
    let saved = position.map(|(x, y)| {
        let detail = detail
            .and_then(|d| serde_json::from_str::<Detail>(d).ok())
            .filter(Detail::valid);
        serde_json::json!({"x":x,"y":y,"detail":detail})
    });
    include_str!("../target/web/twin-reading.js").replace(
        "TWIN_ARGUMENTS",
        &serde_json::json!([url, saved]).to_string(),
    )
}
