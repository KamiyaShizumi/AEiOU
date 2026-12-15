// SPDX-License-Identifier: GPL-3.0-or-later

use std::{collections::VecDeque, sync::{Arc, Mutex}, time::Duration};
use ios_core::services::afc::AfcClient;
use serde::Serialize;
use tauri::{State, ipc::Response};
use tokio::{io::{AsyncRead, AsyncWrite}, time::timeout};
use uuid::Uuid;

use crate::{
    Desktop, backup::BackupError,
    live_photo_format::heic::preview::{self, PreviewError},
    media_export::{Cancellation, CHUNK_BYTES},
    photo_index::{DCIM, MediaEntry, is_type, media_error, open_for_desktop, safe_segment, stat},
};

const MAX_INPUT_BYTES: u64 = 6 * 1024 * 1024;
const MAX_SOURCE_PIXELS: u64 = 16 * 1024 * 1024;
const MAX_SOURCE_AXIS: u32 = 8192;
const OUTPUT_EDGE: u32 = 192;
const MAX_OUTPUT_BYTES: usize = 160 * 1024;
const READ_WAIT: Duration = Duration::from_secs(6);

#[derive(Debug, PartialEq, Serialize)]
#[serde(rename_all = "snake_case")]
pub(crate) enum ThumbnailError {
    Busy, Unsupported, TooLarge, InvalidImage, Stale, DeviceUnavailable, DecoderUnavailable, Cancelled,
}

#[derive(Clone, Copy, PartialEq)]
enum ImageFormat { Jpeg, Png, Heic }

#[derive(Default)]
struct Requests {
    current: Option<(Uuid, Arc<Cancellation>)>,
    cancelled: VecDeque<Uuid>,
}

#[derive(Default)]
pub(crate) struct ThumbnailJobs(Arc<Mutex<Requests>>);

struct Job {
    requests: Arc<Mutex<Requests>>,
    cancellation: Arc<Cancellation>,
}

impl Drop for Job {
    fn drop(&mut self) { self.requests.lock().unwrap().current = None; }
}

impl ThumbnailJobs {
    fn start(&self, request: Uuid) -> Result<Job, ThumbnailError> {
        let mut jobs = self.0.lock().unwrap();
        if let Some(index) = jobs.cancelled.iter().position(|&id| id == request) {
            jobs.cancelled.remove(index);
            return Err(ThumbnailError::Cancelled);
        }
        if jobs.current.is_some() { return Err(ThumbnailError::Busy); }
        let cancellation = Arc::new(Cancellation::default());
        jobs.current = Some((request, cancellation.clone()));
        Ok(Job { requests: self.0.clone(), cancellation })
    }

    fn cancel(&self, request: Uuid) {
        let mut jobs = self.0.lock().unwrap();
        if let Some((_, cancellation)) = jobs.current.as_ref().filter(|(id, _)| *id == request) {
            cancellation.cancel();
        } else if !jobs.cancelled.contains(&request) {
            // The cancel IPC can arrive while the original invocation is still being scheduled.
            if jobs.cancelled.len() == 16 { jobs.cancelled.pop_front(); }
            jobs.cancelled.push_back(request);
        }
    }
}

#[tauri::command]
pub(crate) fn cancel_photo_thumbnail(desktop: State<'_, Desktop>, request_id: Uuid) {
    desktop.thumbnail_jobs.cancel(request_id);
}

#[tauri::command]
pub(crate) async fn read_photo_thumbnail(
    desktop: State<'_, Desktop>, device_id: String, scan_id: Uuid, entry_id: usize, request_id: Uuid,
) -> Result<Response, ThumbnailError> {
    if desktop.photo_preview && !desktop.media_audit { return Err(ThumbnailError::DeviceUnavailable); }
    let entry = desktop.media_exports.preview_entry(&device_id, scan_id, entry_id).ok_or(ThumbnailError::Stale)?;
    let format = admitted_format(&entry)?;
    let job = desktop.thumbnail_jobs.start(request_id)?;
    let cancellation = job.cancellation.clone();
    let bytes = {
        let _access = desktop.devices.try_lock_scan().ok_or(ThumbnailError::Busy)?;
        desktop.media_exports.preview_entry(&device_id, scan_id, entry_id).ok_or(ThumbnailError::Stale)?;
        tokio::select! {
            biased;
            _ = cancellation.wait() => return Err(ThumbnailError::Cancelled),
            bytes = timeout(READ_WAIT, async {
                let mut afc = open_for_desktop(&desktop, &device_id).await.map_err(connection_error)?;
                read_original(&mut afc, &entry).await
            }) => bytes.map_err(|_| ThumbnailError::DeviceUnavailable)??,
        }
    };
    // A running decoder retains its permit even if the caller goes away.
    let decoder = tauri::async_runtime::spawn_blocking(move || {
        let png = if job.cancellation.check().is_ok() { decode(format, &bytes) } else { Err(ThumbnailError::Cancelled) };
        (job, png)
    });
    let (_job, png) = tokio::select! {
        biased;
        _ = cancellation.wait() => return Err(ThumbnailError::Cancelled),
        result = decoder => result.map_err(|_| ThumbnailError::InvalidImage)?,
    };
    desktop.media_exports.preview_entry(&device_id, scan_id, entry_id).ok_or(ThumbnailError::Stale)?;
    if !desktop.media_audit {
        desktop.devices.details_target(&device_id).map_err(connection_error)?;
    }
    cancellation.check().map_err(|_| ThumbnailError::Cancelled)?;
    Ok(Response::new(png?))
}

fn connection_error(error: BackupError) -> ThumbnailError {
    if error == BackupError::TaskInProgress { ThumbnailError::Busy } else { ThumbnailError::DeviceUnavailable }
}

fn admitted_format(entry: &MediaEntry) -> Result<ImageFormat, ThumbnailError> {
    if !safe_segment(&entry.folder) || entry.folder.starts_with('.')
        || !safe_segment(&entry.name) || entry.name.starts_with('.')
    {
        return Err(ThumbnailError::Stale);
    }
    let (_, extension) = entry.name.rsplit_once('.').ok_or(ThumbnailError::Unsupported)?;
    let format = match extension.to_ascii_lowercase().as_str() {
        "jpeg" | "jpg" => ImageFormat::Jpeg,
        "png" => ImageFormat::Png,
        "heic" | "heif" => ImageFormat::Heic,
        _ => return Err(ThumbnailError::Unsupported),
    };
    if entry.bytes == 0 { return Err(ThumbnailError::InvalidImage); }
    if entry.bytes > MAX_INPUT_BYTES { return Err(ThumbnailError::TooLarge); }
    Ok(format)
}

async fn read_original<S: AsyncRead + AsyncWrite + Unpin>(
    client: &mut AfcClient<S>, entry: &MediaEntry,
) -> Result<Vec<u8>, ThumbnailError> {
    admitted_format(entry)?;
    let folder = format!("{DCIM}/{}", entry.folder);
    let path = format!("{folder}/{}", entry.name);
    let afc_error = |error| connection_error(media_error(error));
    for directory in [DCIM, &folder] {
        if !stat(client, directory).await.map_err(afc_error)?.is_some_and(|info| is_type(&info, "S_IFDIR")) {
            return Err(ThumbnailError::Stale);
        }
    }
    let original = stat(client, &path).await.map_err(afc_error)?
        .filter(|info| is_type(info, "S_IFREG") && info.size == Some(entry.bytes))
        .ok_or(ThumbnailError::Stale)?;
    let size = entry.bytes as usize;
    let descriptor = client.open_file(&path, AfcClient::<S>::FILE_MODE_READ_ONLY).await.map_err(afc_error)?;
    let mut input = Vec::with_capacity(size);
    while input.len() < size {
        let count = (size - input.len()).min(CHUNK_BYTES);
        let chunk = client.pread(descriptor, count as u64, input.len() as u64).await.map_err(afc_error)?;
        if chunk.is_empty() || chunk.len() > count { return Err(ThumbnailError::InvalidImage); }
        input.extend_from_slice(&chunk);
    }
    client.close_file(descriptor).await.map_err(afc_error)?;
    let current = stat(client, &path).await.map_err(afc_error)?
        .filter(|info| is_type(info, "S_IFREG") && info.size == Some(entry.bytes))
        .ok_or(ThumbnailError::Stale)?;
    if ["st_mtime", "st_ino"].iter().any(|key| original.raw.get(*key) != current.raw.get(*key)) {
        return Err(ThumbnailError::Stale);
    }
    Ok(input)
}

fn checked_dimensions(format: ImageFormat, bytes: &[u8]) -> Result<(u32, u32), ThumbnailError> {
    if bytes.len() as u64 > MAX_INPUT_BYTES { return Err(ThumbnailError::TooLarge); }
    let (width, height) = match format {
        ImageFormat::Jpeg => jpeg_dimensions(bytes).ok_or(ThumbnailError::InvalidImage)?,
        ImageFormat::Png => png_dimensions(bytes)?,
        ImageFormat::Heic => {
            let sizes = preview::dimensions(bytes).map_err(|error| match error {
                PreviewError::Malformed => ThumbnailError::InvalidImage,
                PreviewError::Unsupported => ThumbnailError::Unsupported,
            })?;
            check_size(sizes.coded)?;
            sizes.display
        }
    };
    check_size((width, height))
}

fn check_size((width, height): (u32, u32)) -> Result<(u32, u32), ThumbnailError> {
    if width == 0 || height == 0 { return Err(ThumbnailError::InvalidImage); }
    if width > MAX_SOURCE_AXIS || height > MAX_SOURCE_AXIS || u64::from(width) * u64::from(height) > MAX_SOURCE_PIXELS {
        return Err(ThumbnailError::TooLarge);
    }
    Ok((width, height))
}

fn jpeg_dimensions(bytes: &[u8]) -> Option<(u32, u32)> {
    let mut input = bytes.strip_prefix(b"\xff\xd8")?;
    while input.first() == Some(&0xff) {
        let marker_at = input.iter().position(|&value| value != 0xff)?;
        let marker = input[marker_at];
        input = input.get(marker_at + 1..)?;
        if matches!(marker, 0 | 0xd0..=0xda) { return None; }
        let size = usize::from(u16::from_be_bytes(input.get(..2)?.try_into().ok()?));
        let segment = input.get(2..size)?;
        // Baseline, extended sequential, and progressive eight-bit JPEG.
        if matches!(marker, 0xc0..=0xc2) {
            if segment.first() != Some(&8) { return None; }
            let height = u16::from_be_bytes(segment.get(1..3)?.try_into().ok()?);
            let width = u16::from_be_bytes(segment.get(3..5)?.try_into().ok()?);
            return Some((width.into(), height.into()));
        }
        input = input.get(size..)?;
    }
    None
}

fn png_dimensions(bytes: &[u8]) -> Result<(u32, u32), ThumbnailError> {
    let invalid = || ThumbnailError::InvalidImage;
    let mut chunks = bytes.strip_prefix(b"\x89PNG\r\n\x1a\n").ok_or_else(invalid)?;
    if !chunks.starts_with(b"\0\0\0\x0dIHDR") { return Err(invalid()); }
    let number = |slice: &[u8]| slice.try_into().map(u32::from_be_bytes).map_err(|_| invalid());
    let width = number(chunks.get(8..12).ok_or_else(invalid)?)?;
    let height = number(chunks.get(12..16).ok_or_else(invalid)?)?;
    while let Some(header) = chunks.get(..8) {
        let length = number(&header[..4])? as usize;
        let end = length.checked_add(12).filter(|end| *end <= chunks.len()).ok_or_else(invalid)?;
        match &header[4..8] {
            b"acTL" => return Err(ThumbnailError::Unsupported),
            b"IEND" if length == 0 => return Ok((width, height)),
            _ => chunks = &chunks[end..],
        }
    }
    Err(invalid())
}

pub(crate) fn decode_local_thumbnail(name: &str, input: &[u8]) -> Result<Vec<u8>, ThumbnailError> {
    let extension = name.rsplit_once('.').ok_or(ThumbnailError::Unsupported)?.1.to_ascii_lowercase();
    let format = match extension.as_str() {
        "jpg" | "jpeg" => ImageFormat::Jpeg,
        "png" => ImageFormat::Png,
        "heic" | "heif" => ImageFormat::Heic,
        _ => return Err(ThumbnailError::Unsupported),
    };
    if input.len() as u64 > MAX_INPUT_BYTES { return Err(ThumbnailError::TooLarge); }
    decode(format, input)
}

#[cfg(windows)]
fn decode(format: ImageFormat, input: &[u8]) -> Result<Vec<u8>, ThumbnailError> {
    let dimensions = checked_dimensions(format, input)?;
    let (width, height, pixels) = wic_pixels(format, input, dimensions, None)?;
    let output = encode_png(width, height, &pixels)?;
    if output.len() > MAX_OUTPUT_BYTES { return Err(ThumbnailError::TooLarge); }
    Ok(output)
}

#[cfg(windows)]
pub(crate) fn convert_heic(input: &[u8]) -> Result<(u32, u32, Vec<u8>), ThumbnailError> {
    let dimensions = preview::dimensions(input).map_err(|error| match error {
        PreviewError::Malformed => ThumbnailError::InvalidImage,
        PreviewError::Unsupported => ThumbnailError::Unsupported,
    })?;
    check_size(dimensions.coded)?;
    let display = check_size(dimensions.display)?;
    let rotation = dimensions.conversion_rotation.ok_or(ThumbnailError::Unsupported)?;
    if rotation != 0 && display.0 == display.1 { return Err(ThumbnailError::Unsupported); }
    let (width, height, pixels) = wic_pixels(ImageFormat::Heic, input, display, Some(rotation))?;
    let output = encode_png(width, height, &pixels)?;
    Ok((width, height, output))
}

#[cfg(not(windows))]
pub(crate) fn convert_heic(_: &[u8]) -> Result<(u32, u32, Vec<u8>), ThumbnailError> {
    Err(ThumbnailError::DecoderUnavailable)
}

#[cfg(windows)]
fn wic_pixels(
    format: ImageFormat, input: &[u8], dimensions: (u32, u32), full_rotation: Option<u8>,
) -> Result<(u32, u32, Vec<u8>), ThumbnailError> {
    use windows::{
        Win32::{
            Graphics::Imaging::{
                CLSID_WICHeifDecoder, CLSID_WICImagingFactory, CLSID_WICJpegDecoder, CLSID_WICPngDecoder,
                GUID_WICPixelFormat32bppRGBA,
                IWICBitmapDecoder, IWICBitmapSource, IWICImagingFactory, IWICPalette, WICBitmapDitherTypeNone,
                WICBitmapInterpolationModeFant, WICBitmapPaletteTypeCustom, WICDecodeMetadataCacheOnDemand,
                WICBitmapTransformRotate90, WICBitmapTransformRotate270,
            },
            System::Com::{CLSCTX_INPROC_SERVER, COINIT_MULTITHREADED, CoCreateInstance, CoInitializeEx, CoUninitialize},
        },
        core::Interface,
    };

    let (source_width, source_height) = dimensions;
    let invalid = |_| ThumbnailError::InvalidImage;
    let codec = |error: windows::core::Error| codec_error(format, error.code().0 as u32);
    struct Apartment;
    impl Drop for Apartment {
        fn drop(&mut self) { unsafe { CoUninitialize() } }
    }

    // WIC uses the input buffer only while all its COM objects are alive here.
    unsafe {
        CoInitializeEx(None, COINIT_MULTITHREADED).ok().map_err(invalid)?;
        let _apartment = Apartment;
        let factory: IWICImagingFactory = CoCreateInstance(&CLSID_WICImagingFactory, None, CLSCTX_INPROC_SERVER)
            .map_err(invalid)?;
        let stream = factory.CreateStream().map_err(invalid)?;
        stream.InitializeFromMemory(input).map_err(invalid)?;
        let clsid = match format {
            ImageFormat::Jpeg => CLSID_WICJpegDecoder,
            ImageFormat::Png => CLSID_WICPngDecoder,
            ImageFormat::Heic => CLSID_WICHeifDecoder,
        };
        let decoder: IWICBitmapDecoder = CoCreateInstance(&clsid, None, CLSCTX_INPROC_SERVER).map_err(codec)?;
        decoder.Initialize(&stream, WICDecodeMetadataCacheOnDemand).map_err(codec)?;
        if decoder.GetFrameCount().map_err(codec)? != 1 { return Err(ThumbnailError::Unsupported); }
        let frame = decoder.GetFrame(0).map_err(codec)?;
        let (mut actual_width, mut actual_height) = (0, 0);
        frame.GetSize(&mut actual_width, &mut actual_height).map_err(codec)?;
        check_size((actual_width, actual_height))?;
        if (actual_width, actual_height) != (source_width, source_height)
            && (format != ImageFormat::Heic || (actual_width, actual_height) != (source_height, source_width))
        {
            return Err(ThumbnailError::InvalidImage);
        }
        let mut source: IWICBitmapSource = frame.cast().map_err(invalid)?;
        if full_rotation.is_none() {
            let scale = actual_width.max(actual_height).max(OUTPUT_EDGE);
            let width = (actual_width * OUTPUT_EDGE / scale).max(1);
            let height = (actual_height * OUTPUT_EDGE / scale).max(1);
            let scaler = factory.CreateBitmapScaler().map_err(invalid)?;
            scaler.Initialize(&source, width, height, WICBitmapInterpolationModeFant).map_err(codec)?;
            source = scaler.cast().map_err(invalid)?;
        }
        let transform = if format == ImageFormat::Jpeg { jpeg_orientation(&frame) }
            else if (actual_width, actual_height) == dimensions {
                match full_rotation {
                    Some(1) => Some(WICBitmapTransformRotate270),
                    Some(3) => Some(WICBitmapTransformRotate90),
                    _ => None,
                }
            } else { None };
        if let Some(transform) = transform {
            let rotate = factory.CreateBitmapFlipRotator().map_err(invalid)?;
            rotate.Initialize(&source, transform).map_err(invalid)?;
            source = rotate.cast().map_err(invalid)?;
        }
        let converter = factory.CreateFormatConverter().map_err(invalid)?;
        converter.Initialize(&source, &GUID_WICPixelFormat32bppRGBA, WICBitmapDitherTypeNone,
            None::<&IWICPalette>, 0.0, WICBitmapPaletteTypeCustom).map_err(codec)?;
        let (mut width, mut height) = (0, 0);
        converter.GetSize(&mut width, &mut height).map_err(invalid)?;
        let expected = if matches!(full_rotation, Some(1 | 3)) { (source_height, source_width) } else { dimensions };
        if width == 0 || height == 0 || match full_rotation {
            Some(_) => (width, height) != expected,
            None => width > OUTPUT_EDGE || height > OUTPUT_EDGE,
        } {
            return Err(ThumbnailError::InvalidImage);
        }
        let stride = width * 4;
        let mut pixels = vec![0; (stride * height) as usize];
        converter.CopyPixels(std::ptr::null(), stride, &mut pixels).map_err(codec)?;
        Ok((width, height, pixels))
    }
}

#[cfg(windows)]
fn encode_png(width: u32, height: u32, pixels: &[u8]) -> Result<Vec<u8>, ThumbnailError> {
    let mut output = Vec::new();
    {
        let mut encoder = png::Encoder::new(&mut output, width, height);
        encoder.set_color(png::ColorType::Rgba);
        encoder.set_depth(png::BitDepth::Eight);
        let mut writer = encoder.write_header().map_err(|_| ThumbnailError::InvalidImage)?;
        writer.write_image_data(pixels).map_err(|_| ThumbnailError::InvalidImage)?;
        writer.finish().map_err(|_| ThumbnailError::InvalidImage)?;
    }
    Ok(output)
}

#[cfg(windows)]
fn codec_error(format: ImageFormat, code: u32) -> ThumbnailError {
    // REGDB_E_CLASSNOTREG, WINCODEC_ERR_COMPONENTNOTFOUND, MF_E_TOPO_CODEC_NOT_FOUND.
    if format == ImageFormat::Heic && matches!(code, 0x80040154 | 0x88982f50 | 0xc00d5212) {
        ThumbnailError::DecoderUnavailable
    } else {
        ThumbnailError::InvalidImage
    }
}

#[cfg(windows)]
fn jpeg_orientation(frame: &windows::Win32::Graphics::Imaging::IWICBitmapFrameDecode)
    -> Option<windows::Win32::Graphics::Imaging::WICBitmapTransformOptions>
{
    use windows::{
        Win32::{
            Graphics::Imaging::{
                WICBitmapTransformFlipHorizontal, WICBitmapTransformFlipVertical, WICBitmapTransformRotate90,
                WICBitmapTransformOptions, WICBitmapTransformRotate180, WICBitmapTransformRotate270,
            },
            System::Com::StructuredStorage::{PROPVARIANT, PropVariantClear, PropVariantToUInt32},
        },
        core::w,
    };
    let orientation = unsafe {
        let reader = frame.GetMetadataQueryReader().ok()?;
        let mut value = PROPVARIANT::default();
        let orientation = reader.GetMetadataByName(w!("/app1/ifd/{ushort=274}"), &mut value)
            .and_then(|()| PropVariantToUInt32(&value));
        let _ = PropVariantClear(&mut value);
        orientation.ok()?
    };
    Some(match orientation {
        2 => WICBitmapTransformFlipHorizontal,
        3 => WICBitmapTransformRotate180,
        4 => WICBitmapTransformFlipVertical,
        5 => WICBitmapTransformOptions(WICBitmapTransformRotate90.0 | WICBitmapTransformFlipHorizontal.0),
        6 => WICBitmapTransformRotate90,
        7 => WICBitmapTransformOptions(WICBitmapTransformRotate270.0 | WICBitmapTransformFlipHorizontal.0),
        8 => WICBitmapTransformRotate270,
        _ => return None,
    })
}

#[cfg(not(windows))]
fn decode(_: ImageFormat, _: &[u8]) -> Result<Vec<u8>, ThumbnailError> {
    Err(ThumbnailError::Unsupported)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::media_fixture::{self, Fault};

    fn entry(folder: &str, name: &str, bytes: usize) -> MediaEntry {
        MediaEntry { folder: folder.into(), name: name.into(), bytes: bytes as u64 }
    }

    #[test]
    fn admits_only_listed_paths_with_supported_formats_and_bounded_size() {
        assert!(matches!(admitted_format(&entry("Camera", "photo.JPG", 100)), Ok(ImageFormat::Jpeg)));
        assert!(matches!(admitted_format(&entry("Camera", "phone.HEIC", 100)), Ok(ImageFormat::Heic)));
        for name in ["movie.MOV", "full.DNG", "archive.zip"] {
            assert!(matches!(admitted_format(&entry("Camera", name, 1)), Err(ThumbnailError::Unsupported)));
        }
        assert!(matches!(admitted_format(&entry("Camera", "phone.png", 0)), Err(ThumbnailError::InvalidImage)));
        assert!(matches!(admitted_format(&entry("Camera", "full.png", MAX_INPUT_BYTES as usize + 1)),
            Err(ThumbnailError::TooLarge)));
        for (folder, name) in [("../private", "photo.jpg"), ("Camera", "../photo.jpg"), (".hidden", "photo.jpg")] {
            assert!(matches!(admitted_format(&entry(folder, name, 20)), Err(ThumbnailError::Stale)));
        }
    }

    #[test]
    fn bounds_heic_container_and_coded_sizes_before_any_decoder_call() {
        let bytes = media_fixture::LIVE_HEIC;
        assert_eq!(checked_dimensions(ImageFormat::Heic, bytes), Ok((128, 96)));
        assert_eq!(checked_dimensions(ImageFormat::Heic, media_fixture::LIVE_HEIC_NO_ID), Ok((128, 96)));
        assert_eq!(checked_dimensions(ImageFormat::Heic, b"not a HEIC file"), Err(ThumbnailError::InvalidImage));
        let tag = |kind: &[u8]| bytes.windows(kind.len()).position(|candidate| candidate == kind).unwrap();
        let mut huge = bytes.to_vec();
        let ispe = tag(b"ispe");
        huge[ispe + 8..ispe + 12].copy_from_slice(&16_000_u32.to_be_bytes());
        assert_eq!(checked_dimensions(ImageFormat::Heic, &huge), Err(ThumbnailError::TooLarge));
        let mut derived = bytes.to_vec();
        let item = tag(b"hvc1");
        derived[item..item + 4].copy_from_slice(b"grid");
        assert_eq!(checked_dimensions(ImageFormat::Heic, &derived), Err(ThumbnailError::Unsupported));
        let mut sequence = bytes.to_vec();
        sequence.extend_from_slice(b"\0\0\0\x08moov");
        assert_eq!(checked_dimensions(ImageFormat::Heic, &sequence), Err(ThumbnailError::Unsupported));
    }

    #[test]
    fn cancels_only_the_matching_request_and_retains_its_slot_until_it_stops() {
        let jobs = ThumbnailJobs::default();
        let earlier = Uuid::new_v4();
        jobs.cancel(earlier);
        assert!(matches!(jobs.start(earlier), Err(ThumbnailError::Cancelled)));
        let active = Uuid::new_v4();
        let job = jobs.start(active).unwrap();
        let unrelated = Uuid::new_v4();
        jobs.cancel(unrelated);
        assert!(job.cancellation.check().is_ok());
        jobs.cancel(active);
        assert!(job.cancellation.check().is_err());
        let next = Uuid::new_v4();
        assert!(matches!(jobs.start(next), Err(ThumbnailError::Busy)));
        drop(job);
        assert!(jobs.start(next).is_ok());
    }

    #[cfg(windows)]
    #[test]
    fn maps_windows_codec_availability_separately_from_an_invalid_image() {
        assert_eq!(codec_error(ImageFormat::Heic, 0x80040154), ThumbnailError::DecoderUnavailable);
        assert_eq!(codec_error(ImageFormat::Heic, 0xc00d5212), ThumbnailError::DecoderUnavailable);
        assert_eq!(codec_error(ImageFormat::Heic, 0x88982f60), ThumbnailError::InvalidImage);
    }

    #[test]
    fn bounds_image_headers_and_rejects_mislabeled_and_animated_input() {
        assert_eq!(checked_dimensions(ImageFormat::Jpeg, media_fixture::JPEG), Ok((640, 480)));
        assert_eq!(checked_dimensions(ImageFormat::Png, media_fixture::PNG), Ok((768, 480)));
        assert_eq!(checked_dimensions(ImageFormat::Jpeg, media_fixture::PNG), Err(ThumbnailError::InvalidImage));
        assert_eq!(checked_dimensions(ImageFormat::Png, &media_fixture::PNG[..21]), Err(ThumbnailError::InvalidImage));
        let mut oversized = media_fixture::PNG.to_vec();
        oversized[16..20].copy_from_slice(&16_000_u32.to_be_bytes());
        assert_eq!(checked_dimensions(ImageFormat::Png, &oversized), Err(ThumbnailError::TooLarge));
        let mut animated = media_fixture::PNG[..33].to_vec();
        animated.extend_from_slice(b"\0\0\0\x08acTL\0\0\0\x02\0\0\0\0\0\0\0\0");
        animated.extend_from_slice(&media_fixture::PNG[33..]);
        assert_eq!(checked_dimensions(ImageFormat::Png, &animated), Err(ThumbnailError::Unsupported));
    }

    #[tokio::test]
    async fn reads_only_the_matching_read_only_afc_entry() {
        let portrait = entry("Synthetic-A", "PORTRAIT.JPG", media_fixture::JPEG.len());
        let bytes = read_original(&mut media_fixture::client(Fault::None), &portrait).await.unwrap();
        assert_eq!(bytes, media_fixture::JPEG);
        let changed = entry("Synthetic-A", "PORTRAIT.JPG", media_fixture::JPEG.len() + 1);
        assert_eq!(read_original(&mut media_fixture::client(Fault::None), &changed).await, Err(ThumbnailError::Stale));
        let missing = entry("Synthetic-B", "MISSING.PNG", 18);
        assert_eq!(read_original(&mut media_fixture::client(Fault::None), &missing).await, Err(ThumbnailError::Stale));
    }

    #[cfg(windows)]
    #[test]
    fn wic_scales_png_and_rotates_portrait_jpeg_without_copying_metadata() {
        for (format, original, dimensions) in [
            (ImageFormat::Jpeg, media_fixture::JPEG, (144, 192)),
            (ImageFormat::Png, media_fixture::PNG, (192, 120)),
        ] {
            let thumbnail = decode(format, original).expect("bounded Windows WIC output");
            assert!(thumbnail.len() <= MAX_OUTPUT_BYTES);
            let reader = png::Decoder::new(std::io::Cursor::new(&thumbnail)).read_info().unwrap();
            assert_eq!((reader.info().width, reader.info().height), dimensions);
            assert_eq!(reader.info().color_type, png::ColorType::Rgba);
            assert!(reader.info().exif_metadata.is_none());
        }
        assert_eq!(decode(ImageFormat::Jpeg, b"not an image"), Err(ThumbnailError::InvalidImage));
    }
}
