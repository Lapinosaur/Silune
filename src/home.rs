#[derive(Clone, Copy)]
pub struct Background {
    pub name: &'static str,
    pub start: u32,
    pub end: u32,
    pub angle: f32,
}

pub const BACKGROUNDS: &[Background] = &[
    Background {
        name: "Off",
        start: 0,
        end: 0,
        angle: 0.,
    },
    Background {
        name: "Solid colour",
        start: 0xe8dfd0,
        end: 0xe8dfd0,
        angle: 0.,
    },
    Background {
        name: "Dusk",
        start: 0xe9b8a0,
        end: 0x8e86b8,
        angle: 150.,
    },
    Background {
        name: "Sea",
        start: 0xbfe0dc,
        end: 0x5e8fa8,
        angle: 160.,
    },
    Background {
        name: "Peach",
        start: 0xfbe0c8,
        end: 0xf0a58f,
        angle: 135.,
    },
    Background {
        name: "Mint",
        start: 0xddf0dc,
        end: 0x8fc7aa,
        angle: 140.,
    },
    Background {
        name: "Mono",
        start: 0xf1efeb,
        end: 0xb9b5ae,
        angle: 90.,
    },
    Background {
        name: "Custom gradient",
        start: 0xe9b8a0,
        end: 0x8e86b8,
        angle: 150.,
    },
    Background {
        name: "Image",
        start: 0,
        end: 0,
        angle: 0.,
    },
];
pub(crate) fn plain_colour(dark: bool) -> u32 {
    if dark {
        0x1c1c1c
    } else {
        0xffffff
    }
}

pub const CUSTOM: usize = BACKGROUNDS.len() - 2;
pub const IMAGE: usize = BACKGROUNDS.len() - 1;

/// Keep WebView-rendered pages aligned with the native settings controls.
pub fn control_style(prefs: &crate::Preferences) -> String {
    let (inline, block) = prefs.density.padding();
    let scheme = if prefs.dark { "dark" } else { "light" };
    use std::fmt::Write;
    let palette = crate::native_bubbles::palette();
    let (accent, on_accent) = palette.accent();
    let mut css = format!(":root{{--control-inline:{inline}px;--control-block:{block}px;--card-inline:calc(2 * var(--control-inline));color-scheme:{scheme};");
    for (token, value) in [
        ("page-ground", palette.background),
        ("page-surface", palette.edit),
        ("page-ink", palette.text),
        ("page-muted", palette.secondary),
        ("page-edge", palette.border),
        ("page-hover", palette.hover),
        ("page-selected", palette.selection_surface()),
        ("page-accent", accent),
        ("page-on-accent", on_accent),
    ] {
        let bgr = value.0.to_le_bytes();
        let _ = write!(
            css,
            "--{token}:#{:02x}{:02x}{:02x};",
            bgr[0], bgr[1], bgr[2]
        );
    }
    css.push('}');
    css
}

impl crate::App {
    pub(crate) unsafe fn refresh_page_controls(&self) -> windows::core::Result<()> {
        let css = control_style(&self.preferences);
        let script=format!("if(location.href==='about:blank')document.getElementById('aeris-control-style')?.replaceChildren(document.createTextNode({}))",serde_json::json!(css));
        let wide = crate::wide(&script);
        for t in self
            .pages()
            .filter(|t| t.url == crate::navigation::HOME || crate::library::panel(&t.url))
        {
            if let Some(web) = &t.web {
                web.ExecuteScript(windows::core::PCWSTR(wide.as_ptr()), None)?;
            }
        }
        Ok(())
    }
}

impl crate::App {
    pub(crate) unsafe fn verify_internal_controls(&mut self) -> windows::core::Result<()> {
        use crate::{components::Density, emit, library, Action, Event};
        if self.smoke_step == 213 {
            self.action(Action::Address)?;
            self.action(Action::Navigate("Appearance".into()))?;
            if !self.settings_open || self.settings_page != crate::Page::Appearance {
                return Err(windows::core::Error::new(
                    crate::E_FAIL,
                    "Address command did not open Appearance.",
                ));
            }
            self.smoke_results["address_command_pass"] = true.into();
            self.preferences.density = Density::Compact;
            self.add_tab(library::BOOK.into())?;
            self.smoke_step = 214;
        } else if self.smoke_step == 215 {
            self.preferences.density = Density::Spacious;
            self.refresh_page_controls()?;
            self.smoke_step = 216;
        } else if let Some(web) = self.current().and_then(|t| t.web.as_ref()) {
            let (inline, block) = self.preferences.density.padding();
            let script=format!("(()=>{{const n=document.querySelector('.library input');if(!n)return false;const s=getComputedStyle(n);return s.paddingInlineStart==='{inline}px' && s.paddingBlockStart==='{block}px'}})()");
            let hwnd = self.hwnd;
            let step = self.smoke_step;
            web.ExecuteScript(
                windows::core::PCWSTR(crate::wide(&script).as_ptr()),
                &webview2_com::ExecuteScriptCompletedHandler::create(Box::new(
                    move |status, json| {
                        emit(
                            hwnd,
                            Event::ClickProbe(step, status.is_ok() && json == "true"),
                        );
                        Ok(())
                    },
                )),
            )?;
        }
        Ok(())
    }
}
pub fn document(
    background: usize,
    visual: &crate::visual_settings::Visual,
    dark: bool,
    image: Option<&str>,
    tiles: &str,
    control_style: &str,
) -> String {
    let paint = background_paint(background, visual, dark, image);
    let stylesheet = crate::components::INTERNAL_PAGE_CSS;
    format!(
        r#"<!doctype html><html lang=en><meta charset=utf-8><title>New tab</title><style>{stylesheet}html{{min-height:100%;background:{paint}}}</style><style id=aeris-control-style>{control_style}</style><nav class=home-tiles aria-label="Home sites">{tiles}</nav>"#
    )
}

pub(super) fn background_paint(
    background: usize,
    visual: &crate::visual_settings::Visual,
    dark: bool,
    image: Option<&str>,
) -> String {
    let b = visual.background(background);
    let paint = if background == IMAGE {
        image.map_or_else(
            || "transparent".into(),
            |data| format!("center / cover no-repeat url('data:image/jpeg;base64,{data}')"),
        )
    } else if background == 0 {
        "var(--page-ground, Canvas)".to_owned()
    } else {
        format!(
            "linear-gradient({}deg,#{:06x},#{:06x})",
            b.angle, b.start, b.end
        )
    };
    let alpha = 1.
        - visual
            .number(crate::visual_settings::Item::Intensity)
            .clamp(0, 100) as f32
            / 100.;
    let ground = if dark { "28,28,28" } else { "255,255,255" };
    if background != 0 && alpha > 0. {
        let tint = format!("rgba({ground},{alpha})");
        format!("linear-gradient({tint},{tint}),{paint}")
    } else {
        paint
    }
}
