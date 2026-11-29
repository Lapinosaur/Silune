use crate::*;
use base64::{engine::general_purpose::STANDARD, Engine};
use rusqlite::OptionalExtension;
use windows::Win32::{
    Graphics::{Direct2D::ID2D1Bitmap1, Imaging::*},
    System::Com::StructuredStorage::CreateStreamOnHGlobal,
    UI::Shell::{Common::COMDLG_FILTERSPEC, *},
};

pub struct Wallpaper {
    pub bitmap: ID2D1Bitmap1,
    pub encoded: String,
}

unsafe fn factory() -> Result<IWICImagingFactory> {
    CoCreateInstance(&CLSID_WICImagingFactory, None, CLSCTX_INPROC_SERVER)
}

unsafe fn jpeg(path: PCWSTR) -> Result<Vec<u8>> {
    let factory = factory()?;
    let source = factory
        .CreateDecoderFromFilename(path, None, GENERIC_READ, WICDecodeMetadataCacheOnDemand)?
        .GetFrame(0)?;
    let (mut w, mut h) = (0, 0);
    source.GetSize(&mut w, &mut h)?;
    if w == 0 || h == 0 {
        return Err(Error::from(E_INVALIDARG));
    }
    // NavigateToString has a 2 MB limit; allow space for UTF-16 and base64.
    for max in [1600., 960., 640.] {
        let scale = (max / f64::from(w.max(h))).min(1.);
        let width = (f64::from(w) * scale).round().max(1.) as u32;
        let height = (f64::from(h) * scale).round().max(1.) as u32;
        let scaled = factory.CreateBitmapScaler()?;
        scaled.Initialize(&source, width, height, WICBitmapInterpolationModeFant)?;
        let stream = CreateStreamOnHGlobal(HGLOBAL::default(), true)?;
        let encoder = factory.CreateEncoder(&GUID_ContainerFormatJpeg, std::ptr::null())?;
        encoder.Initialize(&stream, WICBitmapEncoderNoCache)?;
        let mut frame = None;
        encoder.CreateNewFrame(&mut frame, std::ptr::null_mut())?;
        let frame = frame.ok_or_else(|| Error::from(E_FAIL))?;
        frame.Initialize(None)?;
        frame.SetSize(width, height)?;
        let mut format = GUID_WICPixelFormat24bppBGR;
        frame.SetPixelFormat(&mut format)?;
        let converter = factory.CreateFormatConverter()?;
        converter.Initialize(
            &scaled,
            &format,
            WICBitmapDitherTypeNone,
            None,
            0.,
            WICBitmapPaletteTypeCustom,
        )?;
        frame.WriteSource(&converter, std::ptr::null())?;
        frame.Commit()?;
        encoder.Commit()?;
        let mut length = 0;
        stream.Seek(0, STREAM_SEEK_END, Some(&mut length))?;
        if length > 700_000 {
            continue;
        }
        stream.Seek(0, STREAM_SEEK_SET, None)?;
        let mut bytes = vec![0; length as usize];
        let mut read = 0;
        stream
            .Read(
                bytes.as_mut_ptr().cast(),
                bytes.len() as u32,
                Some(&mut read),
            )
            .ok()?;
        if read == 0 || read as u64 != length {
            return Err(Error::from(E_FAIL));
        }
        return Ok(bytes);
    }
    Err(Error::new(
        E_FAIL,
        "Could not prepare the image for a new tab.",
    ))
}

impl App {
    unsafe fn decode_wallpaper(&self, bytes: &[u8]) -> Result<Wallpaper> {
        let factory = factory()?;
        let stream = factory.CreateStream()?;
        stream.InitializeFromMemory(bytes)?;
        let source = factory
            .CreateDecoderFromStream(&stream, std::ptr::null(), WICDecodeMetadataCacheOnLoad)?
            .GetFrame(0)?;
        let converter = factory.CreateFormatConverter()?;
        converter.Initialize(
            &source,
            &GUID_WICPixelFormat32bppPBGRA,
            WICBitmapDitherTypeNone,
            None,
            0.,
            WICBitmapPaletteTypeCustom,
        )?;
        let bitmap = self
            .graphics
            .context
            .CreateBitmapFromWicBitmap(&converter, None)?;
        Ok(Wallpaper {
            bitmap,
            encoded: STANDARD.encode(bytes),
        })
    }

    pub(crate) unsafe fn import_wallpaper(&mut self, path: PCWSTR) -> Result<()> {
        let bytes = jpeg(path)?;
        let picture = self.decode_wallpaper(&bytes)?;
        self.library
            .execute(
                "INSERT OR REPLACE INTO wallpaper(id,jpeg) VALUES(1,?)",
                [bytes],
            )
            .map_err(|e| Error::new(E_FAIL, e.to_string()))?;
        self.wallpaper = Some(picture);
        Ok(())
    }
    pub(crate) unsafe fn restore_wallpaper(&mut self) -> Result<()> {
        let bytes: Option<Vec<u8>> = self
            .library
            .query_row("SELECT jpeg FROM wallpaper WHERE id=1", [], |r| r.get(0))
            .optional()
            .map_err(|e| Error::new(E_FAIL, e.to_string()))?;
        self.wallpaper = bytes.and_then(|v| self.decode_wallpaper(&v).ok());
        if self.wallpaper.is_none() {
            self.preferences.background = 0;
        }
        Ok(())
    }
    pub(crate) unsafe fn choose_wallpaper(&mut self) -> Result<bool> {
        let picker: IFileOpenDialog =
            CoCreateInstance(&FileOpenDialog, None, CLSCTX_INPROC_SERVER)?;
        picker.SetOptions(picker.GetOptions()? | FOS_FORCEFILESYSTEM | FOS_FILEMUSTEXIST)?;
        picker.SetTitle(w!("Choose a home background"))?;
        picker.SetFileTypes(&[COMDLG_FILTERSPEC {
            pszName: w!("Images"),
            pszSpec: w!("*.jpg;*.jpeg;*.png;*.bmp;*.tif;*.tiff"),
        }])?;
        match picker.Show(Some(self.hwnd)) {
            Err(e) if e.code() == HRESULT::from_win32(ERROR_CANCELLED.0) => return Ok(false),
            result => result?,
        }
        let path = picker.GetResult()?.GetDisplayName(SIGDN_FILESYSPATH)?;
        let result = self.import_wallpaper(PCWSTR(path.0));
        CoTaskMemFree(Some(path.0.cast()));
        result?;
        Ok(true)
    }
}
