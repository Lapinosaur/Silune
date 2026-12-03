//! Local media conversion using installed Windows codecs. The caller owns both files.
use std::{
    fs::File,
    io::{BufReader, Read, Seek, SeekFrom},
    path::Path,
    sync::{
        atomic::{AtomicBool, AtomicU8, Ordering},
        Arc,
    },
    thread,
    time::Duration,
};
use windows::{
    core::HSTRING,
    Foundation::{PropertyType, PropertyValue},
    Graphics::Imaging::*,
    Media::{
        MediaProperties::{MediaEncodingProfile, MediaRatio, VideoEncodingQuality},
        Transcoding::{MediaTranscoder, TranscodeFailureReason},
    },
    Storage::{FileAccessMode, FileProperties::VideoOrientation, StorageFile},
    Win32::System::WinRT::{RoInitialize, RoUninitialize, RO_INIT_MULTITHREADED},
};
use windows_future::{AsyncActionProgressHandler, AsyncStatus};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Format {
    H264,
    H265,
    Jpeg,
    Png,
}

type CodecResult<T> = Result<T, Box<dyn std::error::Error>>;
const CANCELED: &str = "Compression canceled.";
const ANIMATED: &str = "This image contains multiple frames. Keep the original to preserve them.";

fn check_cancel(canceled: &AtomicBool) -> CodecResult<()> {
    if canceled.load(Ordering::Relaxed) {
        return Err(CANCELED.into());
    }
    Ok(())
}

fn storage_file(path: &Path) -> windows::core::Result<StorageFile> {
    StorageFile::GetFileFromPathAsync(&HSTRING::from(path))?.join()
}

pub(super) fn encode(
    input: &Path,
    output: &Path,
    format: Format,
    quality: u8,
    cancelled: &AtomicBool,
    progress: &AtomicU8,
) -> Result<(), String> {
    let convert = || -> CodecResult<()> {
        check_cancel(cancelled)?;
        if !input.is_absolute() || !output.is_absolute() || std::fs::metadata(output)?.len() != 0 {
            return Err("Compression needs a separate empty output file.".into());
        }
        let source = storage_file(input)?;
        let destination = storage_file(output)?;
        if source.IsEqual(&destination)? {
            return Err("Choose a different output file.".into());
        }
        progress.store(1, Ordering::Relaxed);
        match format {
            Format::Jpeg | Format::Png => {
                if animation_marker(input)? {
                    return Err(ANIMATED.into());
                }
                image(&source, &destination, format, quality, cancelled, progress)?;
            }
            Format::H264 | Format::H265 => {
                video(&source, &destination, format, quality, cancelled, progress)?
            }
        }
        check_cancel(cancelled)?;
        progress.store(100, Ordering::Relaxed);
        Ok(())
    };
    unsafe { RoInitialize(RO_INIT_MULTITHREADED) }.map_err(|e| e.to_string())?;
    let result = convert().map_err(|e| e.to_string());
    unsafe { RoUninitialize() };
    result
}

// Some installed decoders expose only the first frame of animated PNG/WebP files.
fn animation_marker(path: &Path) -> std::io::Result<bool> {
    let mut file = BufReader::new(File::open(path)?);
    let mut signature = [0; 8];
    file.read_exact(&mut signature)?;
    if &signature == b"\x89PNG\r\n\x1a\n" {
        loop {
            let mut chunk = [0; 8];
            file.read_exact(&mut chunk)?;
            match &chunk[4..] {
                b"acTL" => return Ok(true),
                b"IDAT" | b"IEND" => return Ok(false),
                _ => {}
            }
            let length = u32::from_be_bytes(chunk[..4].try_into().unwrap());
            file.seek(SeekFrom::Current(i64::from(length) + 4))?;
        }
    }
    if &signature[..4] == b"RIFF" {
        let mut header = [0; 13];
        file.read_exact(&mut header)?;
        return Ok(&header[..8] == b"WEBPVP8X" && header[12] & 2 != 0);
    }
    Ok(false)
}

fn image(
    input: &StorageFile,
    output: &StorageFile,
    format: Format,
    quality: u8,
    canceled: &AtomicBool,
    progress: &AtomicU8,
) -> CodecResult<()> {
    let stream = input.OpenAsync(FileAccessMode::Read)?.join()?;
    let decoder = BitmapDecoder::CreateAsync(&stream)?.join()?;
    if decoder.FrameCount()? != 1 {
        return Err(ANIMATED.into());
    }
    let (width, height) = (
        decoder.OrientedPixelWidth()?,
        decoder.OrientedPixelHeight()?,
    );
    let sixteen =
        format == Format::Png && decoder.BitmapPixelFormat()? == BitmapPixelFormat::Rgba16;
    let pixels = if sixteen {
        BitmapPixelFormat::Rgba16
    } else {
        BitmapPixelFormat::Bgra8
    };
    // The Windows bitmap API decodes a whole frame. Bound that allocation per worker.
    if width == 0
        || height == 0
        || u64::from(width) * u64::from(height) > 192 * 1024 * 1024 / (if sixteen { 8 } else { 4 })
    {
        return Err("This image is too large to convert in memory.".into());
    }
    progress.store(15, Ordering::Relaxed);
    check_cancel(canceled)?;
    let mut source = decoder
        .GetPixelDataTransformedAsync(
            pixels,
            BitmapAlphaMode::Straight,
            &BitmapTransform::new()?,
            ExifOrientationMode::RespectExifOrientation,
            ColorManagementMode::ColorManageToSRgb,
        )?
        .join()?
        .DetachPixelData()?;
    check_cancel(canceled)?;
    if format == Format::Png && !sixteen && quality <= 54 {
        for row in source.chunks_mut(width as usize * 4) {
            check_cancel(canceled)?;
            for pixel in row.chunks_exact_mut(4) {
                for channel in &mut pixel[..3] {
                    *channel = ((*channel as u16 * 31 + 127) / 255 * 255 / 31) as u8;
                }
            }
        }
    }
    let stream = output.OpenAsync(FileAccessMode::ReadWrite)?.join()?;
    let (encoder, alpha) = if format == Format::Jpeg {
        // JPEG is opaque. Composite transparency onto white instead of discarding it.
        for row in source.chunks_mut(width.max(1) as usize * 4) {
            check_cancel(canceled)?;
            for pixel in row.chunks_exact_mut(4) {
                let alpha = u32::from(pixel[3]);
                if alpha != 255 {
                    for channel in &mut pixel[..3] {
                        *channel =
                            ((u32::from(*channel) * alpha + 255 * (255 - alpha) + 127) / 255) as u8;
                    }
                    pixel[3] = 255;
                }
            }
        }
        let options = BitmapPropertySet::new()?;
        let value = PropertyValue::CreateSingle(f32::from(quality.clamp(1, 100)) / 100.)?;
        options.Insert(
            &"ImageQuality".into(),
            &BitmapTypedValue::Create(&value, PropertyType::Single)?,
        )?;
        (
            BitmapEncoder::CreateWithEncodingOptionsAsync(
                BitmapEncoder::JpegEncoderId()?,
                &stream,
                &options,
            )?
            .join()?,
            BitmapAlphaMode::Ignore,
        )
    } else {
        (
            BitmapEncoder::CreateAsync(BitmapEncoder::PngEncoderId()?, &stream)?.join()?,
            BitmapAlphaMode::Straight,
        )
    };
    progress.store(65, Ordering::Relaxed);
    encoder.SetPixelData(
        pixels,
        alpha,
        width,
        height,
        decoder.DpiX()?,
        decoder.DpiY()?,
        &source,
    )?;
    check_cancel(canceled)?;
    encoder.FlushAsync()?.join()?;
    Ok(())
}

fn copy_ratio(from: MediaRatio, to: MediaRatio) -> windows::core::Result<()> {
    let (n, d) = (from.Numerator()?, from.Denominator()?);
    if n > 0 && d > 0 {
        to.SetNumerator(n)?;
        to.SetDenominator(d)?;
    }
    Ok(())
}

fn video(
    input: &StorageFile,
    output: &StorageFile,
    format: Format,
    quality: u8,
    canceled: &AtomicBool,
    progress: &AtomicU8,
) -> CodecResult<()> {
    let original = MediaEncodingProfile::CreateFromFileAsync(input)?.join()?;
    let source = original
        .Video()
        .map_err(|_| "Windows could not read a video track from this file.")?;
    let profile = if format == Format::H265 {
        MediaEncodingProfile::CreateHevc(VideoEncodingQuality::HD1080p)?
    } else {
        MediaEncodingProfile::CreateMp4(VideoEncodingQuality::HD1080p)?
    };
    let target = profile.Video()?;
    let (w, h) = (source.Width()?, source.Height()?);
    target.SetWidth(w)?;
    target.SetHeight(h)?;
    let rate = source.FrameRate()?;
    let fps = f64::from(rate.Numerator()?) / f64::from(rate.Denominator()?.max(1));
    copy_ratio(rate, target.FrameRate()?)?;
    copy_ratio(source.PixelAspectRatio()?, target.PixelAspectRatio()?)?;
    let quality = f64::from(quality.clamp(1, 100)) / 100.;
    let bits_per_pixel =
        (0.018 + 0.16 * quality.powi(2)) * if format == Format::H265 { 0.65 } else { 1. };
    let estimated = (f64::from(w) * f64::from(h) * fps.clamp(1., 240.) * bits_per_pixel)
        .clamp(48_000., 160_000_000.) as u32;
    let existing = source.Bitrate()?;
    target.SetBitrate(if existing > 0 {
        estimated.min(existing)
    } else {
        estimated
    })?;
    if let Ok(audio) = original.Audio() {
        if audio.ChannelCount()? > 2 {
            return Err("Keep the original to preserve its multichannel audio.".into());
        }
        let encoded = profile.Audio()?;
        encoded.SetChannelCount(audio.ChannelCount()?)?;
        encoded.SetBitrate(if quality < 0.5 { 96_000 } else { 128_000 })?;
    } else {
        profile.SetAudio(None)?;
    }
    check_cancel(canceled)?;
    let transcoder = MediaTranscoder::new()?;
    transcoder.SetAlwaysReencode(true)?;
    // Windows' software video processor applies the source's display rotation to
    // the pixels. Some hardware processors reject rotated camera recordings.
    let mut hardware = input
        .Properties()
        .and_then(|properties| properties.GetVideoPropertiesAsync()?.join()?.Orientation())
        .is_ok_and(|orientation| orientation == VideoOrientation::Normal);
    let prepared = loop {
        check_cancel(canceled)?;
        transcoder.SetHardwareAccelerationEnabled(hardware)?;
        let preparation = transcoder.PrepareFileTranscodeAsync(input, output, &profile)?;
        while preparation.Status()? == AsyncStatus::Started {
            if canceled.load(Ordering::Relaxed) {
                preparation.Cancel()?;
                let _ = preparation.join();
                return Err(CANCELED.into());
            }
            thread::sleep(Duration::from_millis(50));
        }
        check_cancel(canceled)?;
        let result = preparation.GetResults();
        if !hardware
            || result
                .as_ref()
                .is_ok_and(|result| result.CanTranscode().unwrap_or(false))
        {
            break result?;
        }
        hardware = false;
    };
    if !prepared.CanTranscode()? {
        let reason = prepared.FailureReason()?;
        if format == Format::H265 && reason == TranscodeFailureReason::CodecNotFound {
            return Err("The HEVC encoder is unavailable on this PC. Choose H.264 or install HEVC Video Extensions.".into());
        }
        return Err(match reason {
            TranscodeFailureReason::CodecNotFound => {
                "Windows is missing a codec required for this video."
            }
            TranscodeFailureReason::InvalidProfile => {
                "The installed codecs do not support these video properties."
            }
            _ => "Windows could not prepare this video for compression.",
        }
        .into());
    }
    let operation = prepared.TranscodeAsync()?;
    let reported = Arc::new(AtomicU8::new(2));
    let output_progress = reported.clone();
    operation.SetProgress(&AsyncActionProgressHandler::<f64>::new(move |_, value| {
        output_progress.store((*value).clamp(2., 99.) as u8, Ordering::Relaxed);
        Ok(())
    }))?;
    while operation.Status()? == AsyncStatus::Started {
        progress.store(reported.load(Ordering::Relaxed), Ordering::Relaxed);
        if canceled.load(Ordering::Relaxed) {
            operation.Cancel()?;
            let _ = operation.join();
            return Err(CANCELED.into());
        }
        thread::sleep(Duration::from_millis(50));
    }
    check_cancel(canceled)?;
    operation.GetResults()?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn real_windows_codecs_preserve_dimensions_quality_and_the_source() {
        use std::time::{SystemTime, UNIX_EPOCH};
        let dir = std::env::temp_dir().join(format!(
            "silune-codec-{}-{}",
            std::process::id(),
            SystemTime::now()
                .duration_since(UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        ));
        std::fs::create_dir(&dir).unwrap();
        let input = dir.join("input.bmp");
        // A small deterministic 24-bit BMP. Its rows are already DWORD-aligned.
        let (width, height) = (64u32, 32u32);
        let size = 54 + width * height * 3;
        let mut bmp = vec![0; size as usize];
        bmp[0..2].copy_from_slice(b"BM");
        for (start, value) in [(2, size), (10, 54), (14, 40), (18, width), (22, height)] {
            bmp[start..start + 4].copy_from_slice(&value.to_le_bytes());
        }
        bmp[26] = 1;
        bmp[28] = 24;
        for (i, byte) in bmp[54..].iter_mut().enumerate() {
            *byte = ((i.wrapping_mul(73) ^ (i / 17)) & 255) as u8;
        }
        std::fs::write(&input, &bmp).unwrap();
        let mut sizes = vec![];
        for (name, format, quality) in [
            ("low.jpg", Format::Jpeg, 20),
            ("high.jpg", Format::Jpeg, 95),
            ("lossless.png", Format::Png, 80),
        ] {
            let out = dir.join(name);
            File::create(&out).unwrap();
            let progress = AtomicU8::new(0);
            encode(
                &input,
                &out,
                format,
                quality,
                &AtomicBool::new(false),
                &progress,
            )
            .unwrap();
            assert_eq!(progress.load(Ordering::Relaxed), 100);
            unsafe {
                RoInitialize(RO_INIT_MULTITHREADED).unwrap();
            }
            {
                let file = storage_file(&out).unwrap();
                let reader = file
                    .OpenAsync(FileAccessMode::Read)
                    .unwrap()
                    .join()
                    .unwrap();
                let image = BitmapDecoder::CreateAsync(&reader).unwrap().join().unwrap();
                assert_eq!(
                    (image.PixelWidth().unwrap(), image.PixelHeight().unwrap()),
                    (width, height)
                );
                assert_eq!(image.FrameCount().unwrap(), 1);
            }
            unsafe {
                RoUninitialize();
            }
            sizes.push(std::fs::metadata(out).unwrap().len());
        }
        assert!(sizes[0] < sizes[1]);
        assert_eq!(std::fs::read(input).unwrap(), bmp);
        std::fs::remove_dir_all(dir).unwrap();
    }
}
