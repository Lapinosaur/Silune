use crate::*;
use webview2_com::{FaviconChangedEventHandler, GetFaviconCompletedHandler};
use windows::Win32::Graphics::{Direct2D::ID2D1Bitmap1, Imaging::*};

pub(crate) unsafe fn listen(web: &ICoreWebView2, owner: HWND, id: u64) -> Result<()> {
    if let Ok(view) = web.cast::<ICoreWebView2_15>() {
        let mut token = 0;
        view.add_FaviconChanged(
            &FaviconChangedEventHandler::create(Box::new(move |_, _| {
                emit(owner, Event::IconChanged(id));
                Ok(())
            })),
            &mut token,
        )?;
    }
    Ok(())
}

impl App {
    pub(crate) unsafe fn request_icon(&self, id: u64) -> Result<()> {
        let Some(tab) = self.pages().find(|t| t.id == id) else {
            return Ok(());
        };
        let Some(view) = tab
            .web
            .as_ref()
            .and_then(|w| w.cast::<ICoreWebView2_15>().ok())
        else {
            return Ok(());
        };
        let uri = browser::take_string(|p| view.FaviconUri(p))?;
        let generation = tab.generation;
        let owner = self.hwnd;
        if uri.is_empty() {
            emit(owner, Event::Icon(id, generation, uri, None));
            return Ok(());
        }
        view.GetFavicon(
            COREWEBVIEW2_FAVICON_IMAGE_FORMAT_PNG,
            &GetFaviconCompletedHandler::create(Box::new(move |r, image| {
                emit(
                    owner,
                    Event::Icon(id, generation, uri.clone(), r.ok().and(image)),
                );
                Ok(())
            })),
        )
    }
    pub(crate) unsafe fn receive_icon(
        &mut self,
        id: u64,
        generation: u64,
        uri: &str,
        image: Option<IStream>,
    ) -> Result<()> {
        let Some(view) = self
            .pages()
            .find(|t| t.id == id && t.generation == generation)
            .and_then(|t| t.web.as_ref())
            .and_then(|w| w.cast::<ICoreWebView2_15>().ok())
        else {
            return Ok(());
        };
        if browser::take_string(|p| view.FaviconUri(p))? != uri {
            return Ok(());
        }
        if let (Some(image), Some(t)) = (&image, self.pages().find(|t| t.id == id)) {
            if self.private_folder.is_none()
                && self.home_tiles.iter().any(|s| s.url == t.url)
                && t.profile == self.spaces.profile
            {
                if let Some(bytes) = home_folder::icon_bytes(image) {
                    self.library.execute("INSERT INTO home_favicons VALUES(?,?,?) ON CONFLICT(profile,url) DO UPDATE SET icon=excluded.icon WHERE icon!=excluded.icon",rusqlite::params![t.profile,t.url,bytes]).map_err(spaces::database_error)?;
                }
            }
        }
        let bitmap = image.and_then(|s| decode(&self.graphics, &s).ok());
        if let Some(tab) = self
            .tabs
            .iter_mut()
            .chain(self.side_panel.iter_mut())
            .chain(self.spaces.parked.values_mut().flat_map(|d| d.pages_mut()))
            .find(|t| t.id == id)
        {
            tab.icon = bitmap;
        }
        self.invalidate();
        Ok(())
    }
}

pub(crate) unsafe fn decode(graphics: &Graphics, source: &IStream) -> Result<ID2D1Bitmap1> {
    source.Seek(0, STREAM_SEEK_SET, None)?;
    let factory: IWICImagingFactory =
        CoCreateInstance(&CLSID_WICImagingFactory, None, CLSCTX_INPROC_SERVER)?;
    let decoder =
        factory.CreateDecoderFromStream(source, std::ptr::null(), WICDecodeMetadataCacheOnLoad)?;
    let frame = decoder.GetFrame(0)?;
    let (mut w, mut h) = (0, 0);
    frame.GetSize(&mut w, &mut h)?;
    if w == 0 || h == 0 {
        return Err(Error::from(E_INVALIDARG));
    }
    let scale = (32. / f64::from(w.max(h))).min(1.);
    let scaled = factory.CreateBitmapScaler()?;
    scaled.Initialize(
        &frame,
        (f64::from(w) * scale).round().max(1.) as u32,
        (f64::from(h) * scale).round().max(1.) as u32,
        WICBitmapInterpolationModeFant,
    )?;
    let converter = factory.CreateFormatConverter()?;
    converter.Initialize(
        &scaled,
        &GUID_WICPixelFormat32bppPBGRA,
        WICBitmapDitherTypeNone,
        None,
        0.,
        WICBitmapPaletteTypeCustom,
    )?;
    graphics.context.CreateBitmapFromWicBitmap(&converter, None)
}
