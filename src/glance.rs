use crate::{emit, Event};
use webview2_com::{CapturePreviewCompletedHandler, Microsoft::Web::WebView2::Win32::*};
use windows::{
    core::*,
    Win32::{
        Foundation::*,
        Graphics::Imaging::*,
        System::Com::{StructuredStorage::CreateStreamOnHGlobal, *},
    },
};

// Capture only the existing controller. Never navigate or focus a page for Glance.
pub unsafe fn capture(web: &ICoreWebView2, hwnd: HWND, tab: u64, generation: u64) -> Result<()> {
    let stream = CreateStreamOnHGlobal(HGLOBAL::default(), true)?;
    let result = stream.clone();
    web.CapturePreview(
        COREWEBVIEW2_CAPTURE_PREVIEW_IMAGE_FORMAT_JPEG,
        &stream,
        &CapturePreviewCompletedHandler::create(Box::new(move |status| {
            emit(
                hwnd,
                Event::Picture(tab, generation, status.ok().map(|_| result.clone())),
            );
            Ok(())
        })),
    )
}

pub unsafe fn thumbnail(stream: &IStream) -> Result<IWICBitmap> {
    stream.Seek(0, STREAM_SEEK_SET, None)?;
    let factory: IWICImagingFactory =
        CoCreateInstance(&CLSID_WICImagingFactory, None, CLSCTX_INPROC_SERVER)?;
    let decoder =
        factory.CreateDecoderFromStream(stream, std::ptr::null(), WICDecodeMetadataCacheOnLoad)?;
    let frame = decoder.GetFrame(0)?;
    let (mut width, mut height) = (0, 0);
    frame.GetSize(&mut width, &mut height)?;
    if width == 0 || height == 0 {
        return Err(Error::from(E_INVALIDARG));
    }
    // Crop at the top like PinPreviewCard and retain at most a 2x thumbnail.
    let w = width.min((height as f64 / 0.62).round().max(1.) as u32);
    let h = height.min((w as f64 * 0.62).round().max(1.) as u32);
    let clip = factory.CreateBitmapClipper()?;
    clip.Initialize(
        &frame,
        &WICRect {
            X: ((width - w) / 2) as i32,
            Y: 0,
            Width: w as i32,
            Height: h as i32,
        },
    )?;
    let scaler = factory.CreateBitmapScaler()?;
    scaler.Initialize(
        &clip,
        520.min(w),
        322.min(h),
        WICBitmapInterpolationModeFant,
    )?;
    let converter = factory.CreateFormatConverter()?;
    converter.Initialize(
        &scaler,
        &GUID_WICPixelFormat32bppPBGRA,
        WICBitmapDitherTypeNone,
        None,
        0.,
        WICBitmapPaletteTypeCustom,
    )?;
    factory.CreateBitmapFromSource(&converter, WICBitmapCacheOnLoad)
}

pub fn site(url: &str) -> String {
    if let Some(host) = crate::shield::host(url) {
        return host.strip_prefix("www.").unwrap_or(&host).to_owned();
    }
    if url.starts_with("file:") {
        return "File".into();
    }
    url.split(':').next().unwrap_or(url).to_owned()
}
pub fn unread(title: &str, url: &str) -> Option<String> {
    if let Some(count) = leading_count(title) {
        return Some(count);
    }
    let host = crate::shield::host(url)?;
    let mail = [
        "mail.google.com",
        "outlook.live.com",
        "outlook.office.com",
        "outlook.office365.com",
        "mail.proton.me",
        "app.fastmail.com",
        "mail.yahoo.com",
        "mail.zoho.com",
        "app.hey.com",
    ];
    if !mail.contains(&host.as_str()) {
        return None;
    }
    let part = title.split(" - ").next()?.split(" – ").next()?;
    let inside = part.split_once('(')?.1.split_once(')')?.0;
    let normalized: String = inside
        .chars()
        .filter(|c| !matches!(c, ',' | '.' | ' ' | ' '))
        .collect();
    badge(&normalized)
}

pub fn leading_count(title: &str) -> Option<String> {
    let rest = title.trim_start().strip_prefix('(')?;
    badge(rest.split_once(')')?.0.trim())
}

fn badge(normalized: &str) -> Option<String> {
    let (digits, more) = normalized
        .strip_suffix('+')
        .map_or((normalized, false), |n| (n, true));
    if !(1..=5).contains(&digits.len()) || !digits.bytes().all(|c| c.is_ascii_digit()) {
        return None;
    }
    match digits.parse::<u32>().ok()? {
        0 => None,
        n @ 1..=99 if more => Some(format!("{n}+")),
        n @ 1..=99 => Some(n.to_string()),
        _ => Some("99+".into()),
    }
}

impl crate::Tab {
    pub(super) fn preview_title(&self) -> &str {
        if self.document_title.is_empty() {
            &self.title
        } else {
            &self.document_title
        }
    }
    pub(super) fn preview_asleep(&self) -> bool {
        self.rest.asleep() || (self.web.is_none() && !self.requested.get())
    }
    pub(super) fn preview_unread(&self) -> Option<String> {
        if self.preview_asleep() || self.document_title.is_empty() && self.named {
            return None;
        }
        unread(self.preview_title(), &self.url)
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn preview_shows_the_site_without_path_or_credentials() {
        assert_eq!(
            site("https://person@www.example.com:8443/inbox?private=true"),
            "example.com"
        );
        assert_eq!(site("https://[::1]:8080/path"), "[::1]");
        assert_eq!(site("about:blank"), "about");
    }
    #[test]
    fn a_renamed_pin_uses_its_live_document_title_and_suppresses_stale_counts() {
        let mut tab = crate::Tab::new(21, "https://mail.google.com/mail".into(), 1);
        tab.named = true;
        tab.title = "(8) Custom label".into();
        tab.requested.set(true);
        assert!(tab.preview_unread().is_none());
        tab.document_title = "Inbox (18) – Gmail".into();
        assert_eq!(tab.preview_title(), "Inbox (18) – Gmail");
        assert_eq!(tab.preview_unread().as_deref(), Some("18"));
        assert!(leading_count(tab.preview_title()).is_none());
        tab.requested.set(false);
        assert!(tab.preview_unread().is_none());
    }
    #[test]
    fn mailbox_and_leading_badges() {
        assert_eq!(
            unread("Inbox (1,384) – Gmail", "https://mail.google.com/mail").as_deref(),
            Some("99+")
        );
        assert_eq!(
            unread("(3) Chat", "https://example.com").as_deref(),
            Some("3")
        );
        assert!(unread("Inbox (5)", "https://mail.google.com.example.com").is_none());
        assert_eq!(
            unread("(12+) Mail", "https://example.com").as_deref(),
            Some("12+")
        );
        assert!(unread("(0) Chat", "https://example.com").is_none());
    }
}
