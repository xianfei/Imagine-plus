use crate::cache::Cache;
use std::fs;
use std::io::Write;
use std::path::{Path, PathBuf};

use image::RgbaImage;
use md5::{Digest, Md5};

use crate::animation::{decode_avif_still, encode_avif_still_10bit};
use crate::codecs;
use crate::color::{self, PixelBuffer};
use crate::files::{get_file_path, tmpdir};
use crate::metadata::{self, Cicp, Meta};
#[cfg(target_os = "macos")]
use crate::native_decode;
use crate::types::{ImageFile, OptimizeOptions, ResizeOptions};

struct Frame {
    pixels: PixelBuffer,
    meta: Meta,
    // Keep this when the prepared RGBA8 frame is reused at another quality.
    reduced_depth: bool,
}

impl Frame {
    fn cost(&self) -> usize {
        let pixels = match &self.pixels {
            PixelBuffer::Rgba8(img) => img.as_raw().len(),
            PixelBuffer::Rgba16 { data, .. } => data.len() * 2,
        };
        pixels
            + self.meta.icc.as_ref().map_or(0, |b| b.len())
            + self.meta.exif.as_ref().map_or(0, |b| b.len())
    }
}

// Raw decoded and transformed frames compete for one byte budget. A quality,
// palette or progressive change can go directly to the encoder.
static FRAMES: Cache<Frame> = Cache::new(12);

pub(crate) fn clear_frames() {
    FRAMES.clear();
}

fn preparation_id(
    image: &ImageFile,
    output: &str,
    options: &OptimizeOptions,
) -> Result<String, String> {
    let key = serde_json::to_vec(&(
        &image.id,
        &image.ext,
        image.page_index,
        output,
        options.keep_metadata.unwrap_or(true),
        options.keep_10bit.unwrap_or(true),
        options.vivid_hdr.unwrap_or(false),
        options.resize.as_ref().filter(|r| r.enabled),
        options.pdf_dpi.unwrap_or(150),
        options.pdf_white_bg.unwrap_or(true),
    ))
    .map_err(|e| e.to_string())?;
    Ok(hex::encode(Md5::digest(key)))
}

fn source_key(image: &ImageFile, options: &OptimizeOptions) -> Result<String, String> {
    if image.ext != "pdf" {
        return Ok(format!("source:{}:{}", image.ext, image.id));
    }
    let raster = serde_json::to_vec(&(
        &image.id,
        image.page_index,
        options.pdf_dpi.unwrap_or(150),
        options.pdf_white_bg.unwrap_or(true),
        options.resize.as_ref().filter(|r| r.enabled),
    ))
    .map_err(|e| e.to_string())?;
    Ok(format!("page:{}", hex::encode(Md5::digest(raster))))
}

fn decode_frame(
    image: &ImageFile,
    options: &OptimizeOptions,
    path: &Path,
    bytes: Option<&[u8]>,
) -> Result<(Frame, usize), String> {
    let inter = get_file_path(&image.id, "1.png");
    let data = || bytes.ok_or_else(|| "missing source bytes".to_string());
    let (pixels, meta) = match image.ext.as_str() {
        "pdf" => {
            let rgba = crate::pdf::render_page_cached(
                image.source_id.as_deref().unwrap_or(&image.id),
                path,
                image.page_index.unwrap_or(0),
                options.pdf_dpi.unwrap_or(150),
                options.pdf_white_bg.unwrap_or(true),
                options.resize.as_ref(),
                None,
            )?;
            (PixelBuffer::Rgba8(rgba), Meta::default())
        }
        "raw" => decode_raw(image, &inter)?,
        "heic" => decode_heic(data()?, path, &inter)?,
        "avif" => decode_avif_still(data()?)?,
        ext => decode_image_bytes(data()?, ext)?,
    };
    let frame = Frame {
        pixels,
        meta,
        reduced_depth: false,
    };
    let cost = frame.cost();
    Ok((frame, cost))
}

/// The core API still supplies full previews for callers that require them.
pub fn optimize(image: &ImageFile, options: &OptimizeOptions) -> Result<ImageFile, String> {
    optimize_impl(image, options, true)
}

/// The desktop clients request previews only for visible cards and comparisons.
pub fn optimize_grid(image: &ImageFile, options: &OptimizeOptions) -> Result<ImageFile, String> {
    optimize_impl(image, options, false)
}

fn optimize_impl(
    image_file: &ImageFile,
    options: &OptimizeOptions,
    previews: bool,
) -> Result<ImageFile, String> {
    let source_id = image_file.source_id.as_deref().unwrap_or(&image_file.id);
    let source_path = get_file_path(source_id, &image_file.ext);
    let source_key = source_key(image_file, options)?;

    let options_json = serde_json::to_string(options).map_err(|e| e.to_string())?;
    let optimized_id = hex::encode(Md5::digest(format!(
        "sdr2:{}:{}",
        image_file.id, options_json
    )));

    let mut export_ext = options
        .export_ext
        .clone()
        .unwrap_or_else(|| image_file.ext.clone());
    if export_ext == "bmp" || export_ext == "raw" {
        export_ext = "jpg".to_string();
    } else if export_ext == "pdf" {
        export_ext = "png".to_string();
    }

    let dest_path = tmpdir().join(format!("{optimized_id}.{export_ext}"));

    log::info!(
        "optimize [{}]{} to [{}]{}",
        image_file.ext,
        source_path.display(),
        export_ext,
        dest_path.display()
    );

    let output_preview =
        (previews && export_ext == "heic").then(|| get_file_path(&optimized_id, "preview.png"));
    let stage_id = preparation_id(image_file, &export_ext, options)?;
    let pdf_source_preview = (previews && image_file.ext == "pdf").then(|| {
        tmpdir().join(format!(
            "{}.source.png",
            hex::encode(Md5::digest(&source_key))
        ))
    });
    let mut dest = ImageFile {
        id: optimized_id,
        url: dest_path.to_string_lossy().into_owned(),
        size: 0,
        ext: export_ext.clone(),
        original_name: image_file.original_name.clone(),
        source_preview_url: None,
        preview_url: output_preview
            .as_ref()
            .map(|p| p.to_string_lossy().into_owned()),
        poster_url: None,
        page_index: image_file.page_index,
        page_count: image_file.page_count,
        pdf_page_points: None,
        source_id: image_file.source_id.clone(),
        source_path: None,
        is_hdr: None,
    };

    // webviews cannot render HEIC or RAW: the decoded PNG intermediate doubles
    // as the source preview (same contract as the Electron backend)
    let heic_preview: Option<PathBuf> = (previews
        && matches!(image_file.ext.as_str(), "heic" | "raw"))
    .then(|| tmpdir().join(format!("{}.1.png", image_file.id)));

    let source_preview = pdf_source_preview.as_ref().or(heic_preview.as_ref());
    dest.source_preview_url = source_preview.map(|p| p.to_string_lossy().into_owned());
    if let Some(meta) = fs::metadata(&dest_path)
        .ok()
        .filter(|_| source_preview.is_none_or(|p| p.is_file()))
    {
        if let Some(path) = output_preview.as_ref().filter(|p| !p.is_file()) {
            let _permit =
                crate::resources::optimize(image_file, &export_ext, options, &source_path);
            let encoded = fs::read(&dest_path).map_err(|e| e.to_string())?;
            crate::heic::write_preview(&encoded, path).map_err(|e| e.to_string())?;
        }
        dest.size = meta.len();
        let poster = crate::animation::poster_path(&dest.id);
        if poster.is_file() {
            dest.poster_url = Some(poster.to_string_lossy().into_owned());
        }
        if matches!(export_ext.as_str(), "avif" | "heic")
            && (image_file.is_hdr == Some(true) || image_file.ext == "raw")
        {
            if let Ok(bytes) = fs::read(&dest_path) {
                dest.is_hdr = color::probe_hdr_or_high_bit_depth(&bytes, &export_ext).then_some(true);
            }
        }
        return Ok(dest);
    }
    let _permit = crate::resources::optimize(image_file, &export_ext, options, &source_path);
    let prepared_key = format!("prepared:{stage_id}");
    let budget = crate::resources::cache_budget();
    let encoded = if let Some(frame) = FRAMES
        .get(&prepared_key)
        .filter(|_| source_preview.is_none_or(|p| p.is_file()))
    {
        encode_prepared(&frame, &export_ext, options, &frame.meta)?
    } else {
        let cached = FRAMES.get(&source_key);
        // Never open a PDF per page. Its document cache owns the original bytes.
        let bytes = if cached.is_none() && !matches!(image_file.ext.as_str(), "pdf" | "raw") {
            Some(fs::read(&source_path).map_err(|e| e.to_string())?)
        } else {
            None
        };
        let animation = match bytes.as_deref() {
            Some(data) => crate::animation::Animation::open(data, &image_file.ext)
                .map_err(|e| e.to_string())?,
            None => None,
        };
        if let Some(mut animation) = animation {
            let bytes = bytes.as_deref().expect("animation borrows source bytes");
            let meta = if !options.keep_metadata.unwrap_or(true) {
                Meta::default()
            } else if image_file.ext == "avif" {
                std::mem::take(&mut animation.metadata)
            } else {
                metadata::extract(bytes)
            };
            crate::animation::encode(
                animation,
                bytes,
                &image_file.ext,
                &export_ext,
                options,
                &meta,
            )
            .map_err(|e| e.to_string())?
        } else {
            let frame = match cached {
                Some(frame) => frame,
                None => FRAMES.load(&source_key, budget, || {
                    decode_frame(image_file, options, &source_path, bytes.as_deref())
                })?,
            };
            if let Some(path) = source_preview.filter(|p| !p.is_file()) {
                write_source_preview(&frame, path, image_file.ext == "raw")?;
            }
            encode_frame(&frame, &prepared_key, &image_file.ext, &export_ext, options)?
        }
    };

    dest.poster_url =
        crate::animation::poster(&encoded, &export_ext, &dest.id).map_err(|e| e.to_string())?;
    if let Some(path) = &output_preview {
        crate::heic::write_preview(&encoded, path).map_err(|e| e.to_string())?;
    }
    dest.is_hdr = color::probe_hdr_or_high_bit_depth(&encoded, &export_ext).then_some(true);
    let mut temp = tempfile::NamedTempFile::new_in(tmpdir()).map_err(|e| e.to_string())?;
    temp.write_all(&encoded).map_err(|e| e.to_string())?;
    temp.persist(&dest_path).map_err(|e| e.to_string())?;
    dest.size = encoded.len() as u64;

    Ok(dest)
}

/// Build a display copy from the actual source or encoded result. Never trust
/// renderer-provided URLs as file paths (they may already be asset URLs).
pub fn preview(
    image: &ImageFile,
    options: &OptimizeOptions,
    thumbnail: bool,
) -> Result<String, String> {
    let valid_id =
        |id: &str| !id.is_empty() && id.bytes().all(|c| c.is_ascii_hexdigit() || c == b'p');
    if !valid_id(&image.id)
        || !crate::types::SUPPORTED_EXTS.contains(&image.ext.as_str())
        || !image.source_id.as_deref().is_none_or(valid_id)
    {
        return Err("invalid preview identifier".into());
    }
    let key = source_key(image, options)?;
    let tag = hex::encode(Md5::digest(&key));
    let dest = get_file_path(&tag, if thumbnail { "640.png" } else { "full.png" });
    let url = dest.to_string_lossy().into_owned();
    if dest.is_file() {
        return Ok(url);
    }
    let id = if image.ext == "pdf" {
        image.source_id.as_ref().unwrap_or(&image.id)
    } else {
        &image.id
    };
    let path = get_file_path(id, &image.ext);
    let _permit = crate::resources::optimize(
        image,
        if thumbnail { "thumbnail" } else { "viewer" },
        options,
        &path,
    );
    if dest.is_file() {
        return Ok(url);
    }
    if thumbnail && image.ext == "pdf" {
        // Rasterize directly at card size without allocating a full page or
        // placing the reduced result in the source pixel cache.
        let img = crate::pdf::render_page_cached(
            id,
            &path,
            image.page_index.unwrap_or(0),
            options.pdf_dpi.unwrap_or(150),
            options.pdf_white_bg.unwrap_or(true),
            options.resize.as_ref(),
            Some(640),
        )?;
        crate::heic::write_rgba_preview(&img, None, &dest).map_err(|e| e.to_string())?;
        return Ok(url);
    }
    // Result IDs are 32 hex digits. Retaining every quality variant would
    // quickly evict the expensive source. Its thumbnail is already on disk.
    let decode = || {
        let bytes = if matches!(image.ext.as_str(), "pdf" | "raw") {
            None
        } else {
            let bytes = fs::read(&path).map_err(|e| e.to_string())?;
            // Never put a flattened animation into the still-image cache.
            if crate::animation::Animation::open(&bytes, &image.ext)
                .map_err(|e| e.to_string())?
                .is_some()
            {
                return Err("use native animation playback".into());
            }
            Some(bytes)
        };
        decode_frame(image, options, &path, bytes.as_deref())
    };
    let frame = if image.id.len() == 32 && thumbnail {
        std::sync::Arc::new(decode()?.0)
    } else {
        FRAMES.load(&key, crate::resources::cache_budget(), decode)?
    };
    let small = if thumbnail {
        color::resize_borrowed(
            &frame.pixels,
            &ResizeOptions {
                enabled: true,
                mode: "LONG_EDGE".into(),
                value: 640,
            },
        )?
    } else {
        None
    };
    let mut oriented = small;
    let mut rotated = false;
    if thumbnail && !matches!(image.ext.as_str(), "raw" | "heic" | "avif") {
        if let Some(o) = frame
            .meta
            .exif
            .as_deref()
            .and_then(image::metadata::Orientation::from_exif_chunk)
            .filter(|o| *o != image::metadata::Orientation::NoTransforms)
        {
            oriented = Some(apply_exif_orientation(
                oriented.unwrap_or_else(|| frame.pixels.clone()),
                o,
            ));
            rotated = true;
        }
    }
    if let Some(pixels) = oriented {
        let mut meta = frame.meta.clone();
        if rotated {
            // Pixels are already rotated; strip stale EXIF orientation so 16-bit HDR PNGs
            // are not rotated a second time by viewers.
            meta.exif = None;
        }
        write_source_preview(
            &Frame {
                pixels,
                meta,
                reduced_depth: false,
            },
            &dest,
            image.ext == "raw",
        )?;
    } else {
        write_source_preview(&frame, &dest, image.ext == "raw")?;
    }
    Ok(url)
}

fn decode_raw(image: &ImageFile, inter: &Path) -> Result<(PixelBuffer, Meta), String> {
    #[cfg(target_os = "macos")]
    {
        if !inter.is_file() {
            let path = Path::new(image.source_path.as_deref().unwrap_or(&image.original_name));
            // RAW files stay at their original path. A deferred preview or a
            // cache miss must not label different content with the old ID.
            crate::files::verify_raw_unchanged(path, &image.id)?;
            match native_decode::decode_raw(path) {
                Ok(decoded) => return Ok(decoded),
                Err(err) => {
                    log::warn!("Core Image RAW decode failed for {}: {err}", path.display());
                    native_decode::decode_to_png(path, inter)?;
                }
            }
        }
        decode_image_bytes(&fs::read(inter).map_err(|e| e.to_string())?, "png")
    }
    #[cfg(not(target_os = "macos"))]
    {
        let _ = (image, inter);
        Err("RAW decoding is only supported on macOS".into())
    }
}

fn decode_heic(bytes: &[u8], path: &Path, inter: &Path) -> Result<(PixelBuffer, Meta), String> {
    crate::heic::decode_still(bytes).or_else(|err| {
        #[cfg(target_os = "macos")]
        {
            if !inter.is_file() {
                native_decode::decode_to_png(path, inter)
                    .map_err(|e| format!("{err}; sips fallback: {e}"))?;
            }
            decode_image_bytes(&fs::read(inter).map_err(|e| e.to_string())?, "png")
        }
        #[cfg(not(target_os = "macos"))]
        {
            let _ = (path, inter);
            Err(err)
        }
    })
}

fn write_source_preview(frame: &Frame, path: &Path, raw: bool) -> Result<(), String> {
    let meta = &frame.meta;
    match &frame.pixels {
        PixelBuffer::Rgba8(img) => crate::heic::write_rgba_preview(img, meta.icc.as_deref(), path)
            .map_err(|e| e.to_string()),
        PixelBuffer::Rgba16 {
            width,
            height,
            data,
            ..
        } => {
            if raw
                || (cfg!(any(target_os = "macos", target_os = "windows"))
                    && meta.cicp.is_some_and(|c| c.is_hdr()))
            {
                color::write_rgba16_png(*width, *height, data, meta, path)
            } else {
                let (img, icc) = color::convert_16bit_to_srgb8(*width, *height, data, meta, true);
                crate::heic::write_rgba_preview(&img, icc.as_deref(), path)
                    .map_err(|e| e.to_string())
            }
        }
    }
}

/// Read PNG `cICP` chunk via the `png` crate header (not exposed by `img-parts`).
fn read_png_cicp(bytes: &[u8]) -> Option<Cicp> {
    let decoder = png::Decoder::new(std::io::Cursor::new(bytes));
    let reader = decoder.read_info().ok()?;
    let c = reader.info().coding_independent_code_points?;
    let cicp = Cicp {
        color_primaries: c.color_primaries,
        transfer_characteristics: c.transfer_function,
        matrix_coefficients: c.matrix_coefficients,
        full_range: c.is_video_full_range_image,
    };
    cicp.is_specified().then_some(cicp)
}

fn decode_image_bytes(bytes: &[u8], ext: &str) -> Result<(PixelBuffer, Meta), String> {
    let mut meta = metadata::extract(bytes);
    // img-parts may return slices backed by the entire compressed file.
    // Detach just the metadata before retaining a decoded frame.
    meta.exif = meta.exif.as_deref().map(img_parts::Bytes::copy_from_slice);
    meta.icc = meta.icc.as_deref().map(img_parts::Bytes::copy_from_slice);
    if ext == "png" {
        meta.cicp = read_png_cicp(bytes);
    }

    let decoded = image::load_from_memory(bytes).map_err(|e| e.to_string())?;
    let buf = match decoded {
        image::DynamicImage::ImageLuma16(_)
        | image::DynamicImage::ImageLumaA16(_)
        | image::DynamicImage::ImageRgb16(_)
        | image::DynamicImage::ImageRgba16(_) => {
            let rgba16 = decoded.into_rgba16();
            let (width, height) = rgba16.dimensions();
            PixelBuffer::Rgba16 {
                width,
                height,
                data: rgba16.into_raw(),
                source_bit_depth: 16,
            }
        }
        other => PixelBuffer::Rgba8(other.into_rgba8()),
    };

    Ok((buf, meta))
}

fn apply_exif_orientation(
    buf: PixelBuffer,
    orientation: image::metadata::Orientation,
) -> PixelBuffer {
    match buf {
        PixelBuffer::Rgba8(img) => {
            let mut dyn_img = image::DynamicImage::ImageRgba8(img);
            dyn_img.apply_orientation(orientation);
            PixelBuffer::Rgba8(dyn_img.into_rgba8())
        }
        PixelBuffer::Rgba16 {
            width,
            height,
            data,
            source_bit_depth,
        } => {
            let Some(img) =
                image::ImageBuffer::<image::Rgba<u16>, Vec<u16>>::from_raw(width, height, data)
            else {
                return PixelBuffer::Rgba16 {
                    width,
                    height,
                    data: Vec::new(),
                    source_bit_depth,
                };
            };
            let mut dyn_img = image::DynamicImage::ImageRgba16(img);
            dyn_img.apply_orientation(orientation);
            let rotated = dyn_img.into_rgba16();
            let (nw, nh) = rotated.dimensions();
            PixelBuffer::Rgba16 {
                width: nw,
                height: nh,
                data: rotated.into_raw(),
                source_bit_depth,
            }
        }
    }
}

fn encode_frame(
    frame: &Frame,
    key: &str,
    input: &str,
    output: &str,
    options: &OptimizeOptions,
) -> Result<Vec<u8>, String> {
    let mut meta = frame.meta.clone();
    // Read orientation before stripping EXIF. HEIC and AVIF decoders already
    // return upright pixels. PDF rasterization incorporates resize directly.
    let mut transformed = None;
    if output == "heic" && !matches!(input, "heic" | "avif") {
        if let Some(orientation) = meta
            .exif
            .as_deref()
            .and_then(image::metadata::Orientation::from_exif_chunk)
            .filter(|o| *o != image::metadata::Orientation::NoTransforms)
        {
            transformed = Some(apply_exif_orientation(frame.pixels.clone(), orientation));
        }
    }
    if !options.keep_metadata.unwrap_or(true) {
        meta.icc = None;
        meta.exif = None;
    }
    if let Some(resize) = options
        .resize
        .as_ref()
        .filter(|r| r.enabled && input != "pdf")
    {
        if let Some(resized) =
            color::resize_borrowed(transformed.as_ref().unwrap_or(&frame.pixels), resize)?
        {
            transformed = Some(resized);
        }
    }
    if let PixelBuffer::Rgba16 {
        width,
        height,
        data,
        ..
    } = transformed.as_ref().unwrap_or(&frame.pixels)
    {
        if !options.keep_10bit.unwrap_or(true) || !matches!(output, "avif" | "heic") {
            let (rgba, icc) = color::render_sdr(
                *width,
                *height,
                data,
                &meta,
                matches!(output, "jpg" | "webp" | "png" | "heic"),
                color::SdrRender {
                    raw: input == "raw",
                    vivid: options.vivid_hdr.unwrap_or(false),
                    jpeg: output == "jpg",
                },
            );
            meta.icc = icc;
            meta.cicp = None;
            transformed = Some(PixelBuffer::Rgba8(rgba));
        }
    }
    if output == "avif"
        && meta.icc.is_some()
        && !transformed
            .as_ref()
            .unwrap_or(&frame.pixels)
            .is_high_bit_depth()
    {
        let buf = transformed.get_or_insert_with(|| frame.pixels.clone());
        if let (PixelBuffer::Rgba8(img), Some(icc)) = (buf, meta.icc.take()) {
            color::convert_rgba8_to_srgb(img, &icc);
        }
    }
    if let Some(pixels) = transformed {
        let prepared = FRAMES.load(key, crate::resources::cache_budget(), || {
            let reduced_depth = frame.pixels.is_high_bit_depth() && !pixels.is_high_bit_depth();
            let frame = Frame {
                pixels,
                meta,
                reduced_depth,
            };
            let cost = frame.cost();
            Ok((frame, cost))
        })?;
        encode_prepared(&prepared, output, options, &prepared.meta)
    } else {
        encode_prepared(frame, output, options, &meta)
    }
}

fn encode_prepared(
    frame: &Frame,
    output: &str,
    options: &OptimizeOptions,
    meta: &Meta,
) -> Result<Vec<u8>, String> {
    match &frame.pixels {
        PixelBuffer::Rgba8(img) => encode_rgba(img, output, options, meta, frame.reduced_depth),
        PixelBuffer::Rgba16 {
            width,
            height,
            data,
            ..
        } => match output {
            "avif" => encode_avif_still_10bit(*width, *height, data, options.avif_quality(), meta),
            "heic" => crate::heic::encode_10bit(
                *width,
                *height,
                data,
                options.quality.unwrap_or(80),
                meta,
            ),
            _ => Err("unexpected high-bit-depth output".into()),
        },
    }
}

pub(crate) fn encode_still(
    mut rgba: RgbaImage,
    export_ext: &str,
    options: &OptimizeOptions,
    meta: &Meta,
) -> Result<Vec<u8>, String> {
    if let Some(resize) = &options.resize {
        if resize.enabled {
            rgba = apply_resize(rgba, resize)?;
        }
    }

    if export_ext == "avif" {
        if let Some(icc) = &meta.icc {
            color::convert_rgba8_to_srgb(&mut rgba, icc);
        }
    }
    encode_rgba(&rgba, export_ext, options, meta, false)
}

fn encode_rgba(
    rgba: &RgbaImage,
    export_ext: &str,
    options: &OptimizeOptions,
    meta: &Meta,
    reduced_depth: bool,
) -> Result<Vec<u8>, String> {
    let progressive = options.progressive.unwrap_or(true);

    let encoded = match export_ext {
        "heic" => crate::heic::encode(rgba, options.quality.unwrap_or(80), meta)?,
        "gif" => crate::animation::encode_still_gif(rgba.clone(), options.color.unwrap_or(256))
            .map_err(|e| e.to_string())?,
        "jpg" => {
            let quality = options.quality.unwrap_or(70);
            let bytes = codecs::encode_jpeg_photo(rgba, quality, progressive, reduced_depth)?;
            metadata::embed(bytes, meta)
        }
        "png" => {
            let colors = options.color.unwrap_or(256);
            let bytes = codecs::encode_png(rgba, colors)?;
            metadata::embed(bytes, meta)
        }
        "webp" => {
            let quality = options.quality.unwrap_or(80);
            let bytes = codecs::encode_webp(rgba, quality)?;
            metadata::embed(bytes, meta)
        }
        "avif" => {
            let quality = options.avif_quality();
            codecs::encode_avif(rgba, quality, meta.exif.as_deref())?
        }
        other => {
            return Err(format!("Unsupported file format: {other}"));
        }
    };

    Ok(encoded)
}

/// Port of `applyResize` in modules/optimizers/index.ts, on top of
/// fast_image_resize.
pub(crate) fn apply_resize(rgba: RgbaImage, resize: &ResizeOptions) -> Result<RgbaImage, String> {
    let (width, height) = rgba.dimensions();
    let value = resize.value.max(1);

    let (new_width, new_height) = match resize.mode.as_str() {
        "LONG_EDGE" => {
            // fit inside value x value, never enlarging
            let long = width.max(height);
            if long <= value {
                return Ok(rgba);
            }
            let scale = value as f64 / long as f64;
            scaled(width, height, scale)
        }
        "SHORT_EDGE" => {
            let short = width.min(height);
            if short <= value {
                return Ok(rgba);
            }
            let scale = value as f64 / short as f64;
            scaled(width, height, scale)
        }
        // SCALE: value is a percentage (e.g. 50 = 50%)
        _ => {
            let factor = value as f64 / 100.0;
            if (factor - 1.0).abs() < f64::EPSILON {
                return Ok(rgba);
            }
            scaled(width, height, factor)
        }
    };

    codecs::resize(rgba, new_width, new_height)
}

fn scaled(width: u32, height: u32, scale: f64) -> (u32, u32) {
    (
        ((width as f64 * scale).round() as u32).max(1),
        ((height as f64 * scale).round() as u32).max(1),
    )
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::files;
    use image::Rgba;

    /// deterministic gradient + pseudo-noise so codecs do real work
    fn test_image(width: u32, height: u32) -> RgbaImage {
        let mut seed = 0x12345678u32;
        RgbaImage::from_fn(width, height, |x, y| {
            seed = seed.wrapping_mul(1664525).wrapping_add(1013904223);
            let noise = (seed >> 24) as u8;
            Rgba([
                ((x * 255) / width) as u8,
                ((y * 255) / height) as u8,
                noise,
                255,
            ])
        })
    }

    fn ingest(img: &RgbaImage, ext: &str, id: &str) -> ImageFile {
        let _ = std::fs::create_dir_all(tmpdir());
        let path = get_file_path(id, ext);
        img.save(&path).expect("save test input");
        ImageFile {
            id: id.to_string(),
            url: path.to_string_lossy().into_owned(),
            size: std::fs::metadata(&path).unwrap().len(),
            ext: ext.to_string(),
            original_name: format!("/tmp/test-source.{ext}"),
            source_preview_url: None,
            preview_url: None,
            poster_url: None,
            page_index: None,
            page_count: None,
            pdf_page_points: None,
            source_id: None,
            source_path: None,
            is_hdr: None,
        }
    }

    fn resize_opts(mode: &str, value: u32) -> ResizeOptions {
        ResizeOptions {
            enabled: true,
            mode: mode.to_string(),
            value,
        }
    }

    #[test]
    fn preview_sizes_and_preparation_keys_follow_pixel_settings() {
        let dir = tempfile::tempdir().unwrap();
        fs::create_dir_all(tmpdir()).unwrap();
        let path = dir.path().join("input.png");
        test_image(960, 480).save(&path).unwrap();
        let images = files::save_files_tmp(&[path.clone(), path]);
        assert_eq!(images.len(), 1);
        let src = &images[0];
        let mut options = OptimizeOptions {
            export_ext: Some("jpg".into()),
            quality: Some(72),
            resize: Some(resize_opts("LONG_EDGE", 800)),
            ..Default::default()
        };
        let first = optimize_grid(src, &options).unwrap();
        let small = preview(&first, &options, true).unwrap();
        let full = preview(&first, &options, false).unwrap();
        assert_eq!(image::image_dimensions(small).unwrap(), (640, 320));
        assert_eq!(image::image_dimensions(full).unwrap(), (800, 400));
        let key = preparation_id(src, "jpg", &options).unwrap();
        options.quality = Some(91);
        options.progressive = Some(false);
        assert_eq!(preparation_id(src, "jpg", &options).unwrap(), key);
        let second = optimize_grid(src, &options).unwrap();
        assert_ne!(first.id, second.id);
        assert_eq!(image::image_dimensions(&second.url).unwrap(), (800, 400));
        for other in [
            OptimizeOptions {
                keep_metadata: Some(false),
                ..options.clone()
            },
            OptimizeOptions {
                keep_10bit: Some(false),
                ..options.clone()
            },
            OptimizeOptions {
                vivid_hdr: Some(true),
                ..options.clone()
            },
            OptimizeOptions {
                resize: None,
                ..options.clone()
            },
        ] {
            assert_ne!(preparation_id(src, "jpg", &other).unwrap(), key);
        }
        options.resize = None;
        let original = optimize_grid(src, &options).unwrap();
        assert_eq!(image::image_dimensions(&original.url).unwrap(), (960, 480));
        let mut invalid = first.clone();
        invalid.id = "../file".into();
        assert!(preview(&invalid, &options, true).is_err());
    }

    #[test]
    fn grid_heic_preview_is_lazy_and_uses_encoded_pixels() {
        let _ = fs::create_dir_all(tmpdir());
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("test.png");
        test_image(96, 64).save(&path).unwrap();
        let src = files::save_files_tmp(&[path]).pop().unwrap();
        let opts = OptimizeOptions {
            export_ext: Some("heic".into()),
            ..Default::default()
        };
        let out = optimize_grid(&src, &opts).unwrap();
        assert!(out.preview_url.is_none());
        assert!(!get_file_path(&out.id, "preview.png").is_file());
        let decoded =
            heifer::decode_rgba8(&fs::read(&out.url).unwrap(), &Default::default()).unwrap();
        let full = preview(&out, &opts, false).unwrap();
        assert_eq!(
            image::open(full).unwrap().into_rgba8().into_raw(),
            decoded.data
        );
    }

    #[test]
    fn jpg_with_long_edge_resize() {
        let src = ingest(&test_image(800, 600), "png", "t-jpg-src");
        let options = OptimizeOptions {
            quality: Some(80),
            export_ext: Some("jpg".into()),
            resize: Some(resize_opts("LONG_EDGE", 400)),
            ..Default::default()
        };

        let out = optimize(&src, &options).expect("jpg optimize");
        let decoded = image::open(files::get_file_path(&out.id, &out.ext)).unwrap();
        assert_eq!((decoded.width(), decoded.height()), (400, 300));
        assert!(out.size > 0);
    }

    #[test]
    fn long_edge_never_enlarges() {
        let src = ingest(&test_image(300, 200), "png", "t-noenlarge");
        let options = OptimizeOptions {
            export_ext: Some("jpg".into()),
            resize: Some(resize_opts("LONG_EDGE", 4000)),
            ..Default::default()
        };

        let out = optimize(&src, &options).expect("optimize");
        let decoded = image::open(files::get_file_path(&out.id, &out.ext)).unwrap();
        assert_eq!((decoded.width(), decoded.height()), (300, 200));
    }

    #[test]
    fn png_palette_quantization() {
        let src = ingest(&test_image(320, 240), "png", "t-png-src");
        let options = OptimizeOptions {
            color: Some(64),
            export_ext: Some("png".into()),
            ..Default::default()
        };

        let out = optimize(&src, &options).expect("png optimize");
        let bytes = std::fs::read(files::get_file_path(&out.id, &out.ext)).unwrap();
        // palette PNG: color type 3 at byte 25 of the IHDR
        assert_eq!(bytes[25], 3, "expected indexed-color PNG");
        assert!(out.size < src.size, "quantized PNG should shrink");
    }

    #[test]
    fn avif_quality_keeps_explicit_overrides() {
        let mut options = OptimizeOptions::default();
        assert_eq!(options.avif_quality(), 70);
        options.quality = Some(50);
        assert_eq!(options.avif_quality(), 50);
    }

    #[test]
    fn webp_and_avif_encode() {
        let src = ingest(&test_image(320, 240), "png", "t-multi-src");

        for (ext, quality) in [("webp", 80u8), ("avif", 50u8)] {
            let options = OptimizeOptions {
                quality: Some(quality),
                export_ext: Some(ext.into()),
                ..Default::default()
            };
            let out = optimize(&src, &options)
                .unwrap_or_else(|e| panic!("{ext} optimize failed: {e}"));
            assert_eq!(out.ext, ext);
            assert!(out.size > 0);
        }
    }

    #[test]
    fn scale_mode_percentage() {
        let src = ingest(&test_image(400, 200), "png", "t-scale");
        let options = OptimizeOptions {
            export_ext: Some("png".into()),
            resize: Some(resize_opts("SCALE", 50)),
            ..Default::default()
        };

        let out = optimize(&src, &options).expect("optimize");
        let decoded = image::open(files::get_file_path(&out.id, &out.ext)).unwrap();
        assert_eq!((decoded.width(), decoded.height()), (200, 100));
    }

    #[test]
    fn metadata_roundtrip() {
        use img_parts::{Bytes, ImageEXIF, ImageICC};

        fn plain_jpeg(width: u32, height: u32) -> Vec<u8> {
            let mut buf = std::io::Cursor::new(Vec::new());
            image::DynamicImage::ImageRgba8(test_image(width, height))
                .to_rgb8()
                .write_to(&mut buf, image::ImageFormat::Jpeg)
                .unwrap();
            buf.into_inner()
        }

        // craft a jpeg carrying EXIF + ICC
        let mut jpeg = img_parts::jpeg::Jpeg::from_bytes(Bytes::from(plain_jpeg(64, 64))).unwrap();
        jpeg.set_exif(Some(Bytes::from_static(b"fake-exif-payload")));
        jpeg.set_icc_profile(Some(Bytes::from_static(b"fake-icc-payload")));
        let mut with_meta = Vec::new();
        jpeg.encoder().write_to(&mut with_meta).unwrap();

        // extract from the source, embed into a fresh encode
        let meta = metadata::extract(&with_meta);
        assert!(meta.exif.is_some(), "exif extracted");
        assert!(meta.icc.is_some(), "icc extracted");

        let embedded = metadata::embed(plain_jpeg(32, 32), &meta);
        let reread = metadata::extract(&embedded);
        assert_eq!(reread.exif.as_deref(), Some(b"fake-exif-payload".as_ref()));
        assert_eq!(reread.icc.as_deref(), Some(b"fake-icc-payload".as_ref()));
    }

    /// Run alone with --release bench_quality_changes -- --ignored --nocapture.
    /// Compare identical encodes, forcing a cold pixel cache only on one side.
    #[test]
    #[ignore]
    fn bench_quality_changes() {
        fs::create_dir_all(tmpdir()).unwrap();
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("4k.png");
        test_image(3840, 2160).save(&path).unwrap();
        let src = files::save_files_tmp(&[path]).pop().unwrap();
        let mut times = [Vec::new(), Vec::new()];
        for quality in [70, 73, 76, 79, 82, 85] {
            let options = OptimizeOptions {
                export_ext: Some("jpg".into()),
                quality: Some(quality),
                resize: Some(resize_opts("LONG_EDGE", 1600)),
                ..Default::default()
            };
            clear_frames();
            let mut reference = None;
            for bucket in &mut times {
                let start = std::time::Instant::now();
                let out = optimize_grid(&src, &options).unwrap();
                bucket.push(start.elapsed());
                let bytes = fs::read(&out.url).unwrap();
                fs::remove_file(out.url).unwrap(); // final result cache must miss
                if let Some(first) = &reference {
                    assert!(first == &bytes);
                }
                reference = Some(bytes);
            }
        }
        for (name, samples) in ["cold", "warm"].into_iter().zip(&mut times) {
            samples.remove(0);
            samples.sort();
            println!("{name}: median {:?} (5 JPEG encodes)", samples[2]);
        }
    }

    /// perf sanity vs sharp; run with:
    /// IMAGINE_BENCH_SRC=/path/to/big.jpg cargo test --release bench_real_image -- --ignored --nocapture
    #[test]
    #[ignore]
    fn bench_real_image() {
        let Ok(src_path) = std::env::var("IMAGINE_BENCH_SRC") else {
            return;
        };
        let _ = std::fs::create_dir_all(tmpdir());
        let bytes = std::fs::read(&src_path).expect("read bench source");
        let path = get_file_path("t-bench", "jpg");
        std::fs::write(&path, &bytes).unwrap();

        let src = ImageFile {
            id: "t-bench".into(),
            url: path.to_string_lossy().into_owned(),
            size: bytes.len() as u64,
            ext: "jpg".into(),
            original_name: src_path.clone(),
            source_preview_url: None,
            preview_url: None,
            poster_url: None,
            page_index: None,
            page_count: None,
            pdf_page_points: None,
            source_id: None,
            source_path: None,
            is_hdr: None,
        };

        for run in 0..3 {
            let options = OptimizeOptions {
                quality: Some(80),
                export_ext: Some("jpg".into()),
                resize: Some(resize_opts("LONG_EDGE", 1600 + run)), // bust cache
                ..Default::default()
            };
            let t = std::time::Instant::now();
            let out = optimize(&src, &options).expect("bench optimize");
            println!(
                "run {run}: {:?} -> {} bytes",
                t.elapsed(),
                out.size
            );
        }
    }

    #[test]
    fn heic_export_saves_pixels_and_caches_the_preview() {
        let dir = tempfile::tempdir().unwrap();
        let mut pixels = test_image(130, 86);
        for (x, _, pixel) in pixels.enumerate_pixels_mut() {
            if x < 60 {
                pixel[3] = 0;
            }
        }
        let png = dir.path().join("source.png");
        pixels.save(&png).unwrap();
        fs::create_dir_all(tmpdir()).unwrap();
        let src = files::save_files_tmp(&[png]).pop().unwrap();
        let options = OptimizeOptions {
            export_ext: Some("heic".into()),
            resize: Some(resize_opts("SCALE", 50)),
            quality: Some(85),
            ..Default::default()
        };
        let out = optimize(&src, &options).unwrap();
        let path = dir.path().join("saved.HEIF");
        files::save_file(&out, &path).unwrap();
        let bytes = fs::read(&path).unwrap();
        assert_eq!(bytes.len() as u64, out.size);
        assert_eq!(files::save_files_tmp(&[path]).pop().unwrap().ext, "heic");
        assert!(out.poster_url.is_none());
        let decoded = heifer::decode_rgba8(&bytes, &Default::default()).unwrap();
        assert_eq!((decoded.width, decoded.height), (65, 43));
        assert!(decoded.data[3] < 5);
        assert!(decoded.data[60 * 4 + 3] > 250);
        let preview = out.preview_url.as_ref().unwrap();
        assert_eq!(image::open(preview).unwrap().into_rgba8().into_raw(), decoded.data);
        fs::remove_file(preview).unwrap();
        assert_eq!(optimize(&src, &options).unwrap().preview_url, out.preview_url);
        assert!(PathBuf::from(preview).is_file());

        let low = optimize(&src, &OptimizeOptions { quality: Some(30), ..options }).unwrap();
        assert!(low.size < out.size);
    }

    #[test]
    fn heic_orients_pixels_even_when_metadata_is_stripped() {
        // Little-endian TIFF with one IFD0 entry: Orientation = 6 (90° clockwise).
        let exif = b"II\x2a\x00\x08\x00\x00\x00\x01\x00\x12\x01\x03\x00\x01\x00\x00\x00\x06\x00\x00\x00\x00\x00\x00\x00";
        let meta = Meta {
            exif: Some(img_parts::Bytes::from_static(exif)),
            ..Default::default()
        };
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("rotated.jpg");
        let jpeg = codecs::encode_jpeg(&test_image(48, 32), 90, false).unwrap();
        fs::write(&path, metadata::embed(jpeg, &meta)).unwrap();
        fs::create_dir_all(tmpdir()).unwrap();
        let src = files::save_files_tmp(&[path]).pop().unwrap();
        for keep in [true, false] {
            let options = OptimizeOptions {
                export_ext: Some("heic".into()),
                keep_metadata: Some(keep),
                ..Default::default()
            };
            let out = optimize(&src, &options).unwrap();
            let bytes = fs::read(out.url).unwrap();
            let info = heifer::read_info(&bytes).unwrap();
            assert_eq!((info.width, info.height), (32, 48));
            let metadata = heifer::read_metadata(&bytes).unwrap();
            assert_eq!(metadata.exif.is_some(), keep);
            if keep {
                let orientation = image::metadata::Orientation::from_exif_chunk(&metadata.exif.unwrap());
                assert_eq!(orientation, Some(image::metadata::Orientation::NoTransforms));
            }
        }
    }

    #[test]
    fn jpeg_sampling_tracks_source_depth_even_when_reusing_prepared_pixels() {
        fn y_sampling(jpeg: &[u8]) -> u8 {
            // SOF0 / SOF2, then length, precision, dimensions, count and Y id.
            let sof = jpeg
                .windows(2)
                .position(|m| m == [0xff, 0xc0] || m == [0xff, 0xc2])
                .unwrap();
            jpeg[sof + 11]
        }
        let sdr = test_image(64, 64);
        assert_eq!(
            y_sampling(&codecs::encode_jpeg(&sdr, 95, true).unwrap()),
            0x22
        );
        let dir = tempfile::tempdir().unwrap();
        fs::create_dir_all(tmpdir()).unwrap();
        let path = dir.path().join("ramp.png");
        image::DynamicImage::ImageRgba8(sdr)
            .into_rgba16()
            .save(&path)
            .unwrap();
        let src = files::save_files_tmp(&[path]);
        for (quality, progressive, expected) in
            [(80, true, 0x22), (85, false, 0x21), (93, true, 0x11)]
        {
            let result = optimize_grid(
                &src[0],
                &OptimizeOptions {
                    export_ext: Some("jpg".into()),
                    quality: Some(quality),
                    progressive: Some(progressive),
                    ..Default::default()
                },
            )
            .unwrap();
            assert_eq!(y_sampling(&fs::read(result.url).unwrap()), expected);
        }
    }

    #[test]
    fn hdr_pq_png_tone_maps_to_bright_sdr_jpg() {
        let _ = fs::create_dir_all(tmpdir());
        let (width, height) = (64u32, 64u32);
        // PQ code value for 203 nits (SDR diffuse white) ≈ 0.580688 -> 38055 in 16-bit
        let pq_203: u16 = 38_055;
        let mut raw = Vec::with_capacity((width * height * 8) as usize);
        for _ in 0..(width * height) {
            for ch in [pq_203, pq_203, pq_203, 65_535u16] {
                raw.extend_from_slice(&ch.to_be_bytes());
            }
        }

        let mut png_bytes = Vec::new();
        {
            let mut encoder = png::Encoder::new(&mut png_bytes, width, height);
            encoder.set_color(png::ColorType::Rgba);
            encoder.set_depth(png::BitDepth::Sixteen);
            let mut writer = encoder.write_header().unwrap();
            // BT.2020 (9), PQ (16), RGB identity (0, required by PNG 3rd ed.), full-range (1)
            writer.write_chunk(png::chunk::cICP, &[9, 16, 0, 1]).unwrap();
            writer.write_image_data(&raw).unwrap();
        }

        let path = get_file_path("t-hdr-pq-src", "png");
        fs::write(&path, &png_bytes).unwrap();
        let src = ImageFile {
            id: "t-hdr-pq-src".into(),
            url: path.to_string_lossy().into_owned(),
            size: png_bytes.len() as u64,
            ext: "png".into(),
            original_name: "/tmp/hdr.png".into(),
            source_preview_url: None,
            preview_url: None,
            poster_url: None,
            page_index: None,
            page_count: None,
            pdf_page_points: None,
            source_id: None,
            source_path: None,
            is_hdr: Some(true),
        };

        let jpg = optimize(
            &src,
            &OptimizeOptions {
                export_ext: Some("jpg".into()),
                quality: Some(95),
                ..Default::default()
            },
        )
        .unwrap();
        let decoded = image::open(files::get_file_path(&jpg.id, "jpg")).unwrap().into_rgb8();
        let px = decoded.get_pixel(32, 32).0;
        assert!(
            px[0] > 220 && px[1] > 220 && px[2] > 220,
            "203-nit PQ white must tone-map to bright SDR white, got {px:?}"
        );

        // High-bit-depth PNG -> AVIF respects keep_10bit toggle.
        let avif_10 = optimize(
            &src,
            &OptimizeOptions {
                export_ext: Some("avif".into()),
                quality: Some(70),
                keep_10bit: Some(true),
                ..Default::default()
            },
        )
        .unwrap();
        let (buf_10, meta_10) = decode_avif_still(&fs::read(&avif_10.url).unwrap()).unwrap();
        assert_eq!(buf_10.bit_depth(), 10);
        assert_eq!(meta_10.cicp.map(|c| c.transfer_characteristics), Some(16));

        let avif_8 = optimize(
            &src,
            &OptimizeOptions {
                export_ext: Some("avif".into()),
                quality: Some(70),
                keep_10bit: Some(false),
                ..Default::default()
            },
        )
        .unwrap();
        let (buf_8, _) = decode_avif_still(&fs::read(&avif_8.url).unwrap()).unwrap();
        assert_eq!(buf_8.bit_depth(), 8);
    }

    #[test]
    fn heic_10bit_encode_decode_and_sdr_conversion() {
        let _ = fs::create_dir_all(tmpdir());
        let (width, height) = (64u32, 64u32);
        let mut rgba16 = Vec::with_capacity((width * height * 4) as usize);
        for y in 0..height {
            for x in 0..width {
                let r = ((x * 65535) / (width - 1)) as u16;
                let g = ((y * 65535) / (height - 1)) as u16;
                let b = 32768u16;
                rgba16.extend_from_slice(&[r, g, b, 65535]);
            }
        }
        let cicp = Cicp {
            color_primaries: 9,
            transfer_characteristics: 18, // HLG
            matrix_coefficients: 9,
            full_range: true,
        };
        let heic_bytes = crate::heic::encode_10bit(
            width,
            height,
            &rgba16,
            85,
            &Meta {
                cicp: Some(cicp),
                ..Default::default()
            },
        )
        .unwrap();

        let (decoded_buf, decoded_meta) = crate::heic::decode_still(&heic_bytes).unwrap();
        assert_eq!(decoded_buf.dimensions(), (64, 64));
        assert_eq!(decoded_buf.bit_depth(), 10);
        assert_eq!(decoded_meta.cicp.map(|c| c.transfer_characteristics), Some(18));

        // Feed the 10-bit HLG HEIC through optimize -> JPG (8-bit SDR) and verify preview PNG.
        let path = get_file_path("t-heic-10bit-src", "heic");
        fs::write(&path, &heic_bytes).unwrap();
        let src = ImageFile {
            id: "t-heic-10bit-src".into(),
            url: path.to_string_lossy().into_owned(),
            size: heic_bytes.len() as u64,
            ext: "heic".into(),
            original_name: "/tmp/hlg10.heic".into(),
            source_preview_url: None,
            preview_url: None,
            poster_url: None,
            page_index: None,
            page_count: None,
            pdf_page_points: None,
            source_id: None,
            source_path: None,
            is_hdr: Some(true),
        };
        let jpg = optimize(
            &src,
            &OptimizeOptions {
                export_ext: Some("jpg".into()),
                quality: Some(90),
                keep_10bit: Some(true),
                ..Default::default()
            },
        )
        .unwrap();
        assert!(jpg.size > 0);
        assert!(jpg.source_preview_url.is_some_and(|p| PathBuf::from(p).is_file()));
        let out_jpg = image::open(files::get_file_path(&jpg.id, "jpg")).unwrap();
        assert_eq!((out_jpg.width(), out_jpg.height()), (64, 64));
    }

    #[test]
    fn native_avif_and_heic_still_decode_roundtrip() {
        let _ = fs::create_dir_all(tmpdir());
        let mut pixels = test_image(128, 96);
        for (x, _, pixel) in pixels.enumerate_pixels_mut() {
            if x < 40 {
                pixel[3] = 0;
            }
        }
        let png_src = ingest(&pixels, "png", "t-native-decode-src");

        // Still AVIF encode -> native libavif decode -> JPG / PNG / WebP
        let avif = optimize(
            &png_src,
            &OptimizeOptions {
                export_ext: Some("avif".into()),
                quality: Some(80),
                ..Default::default()
            },
        )
        .unwrap();
        assert_eq!(avif.ext, "avif");
        for target in ["jpg", "png", "webp"] {
            let out = optimize(
                &avif,
                &OptimizeOptions {
                    export_ext: Some(target.into()),
                    quality: Some(85),
                    color: Some(128),
                    ..Default::default()
                },
            )
            .unwrap();
            assert_eq!(out.ext, target);
            assert!(out.size > 0);
            let decoded = image::open(files::get_file_path(&out.id, &out.ext)).unwrap();
            assert_eq!((decoded.width(), decoded.height()), (128, 96));
        }

        // Still HEIC encode -> native heifer decode -> JPG / PNG / WebP / AVIF + source preview
        let heic = optimize(
            &png_src,
            &OptimizeOptions {
                export_ext: Some("heic".into()),
                quality: Some(85),
                ..Default::default()
            },
        )
        .unwrap();
        assert_eq!(heic.ext, "heic");
        for target in ["jpg", "png", "webp", "avif"] {
            let out = optimize(
                &heic,
                &OptimizeOptions {
                    export_ext: Some(target.into()),
                    quality: Some(80),
                    color: Some(128),
                    ..Default::default()
                },
            )
            .unwrap();
            assert_eq!(out.ext, target);
            assert!(out.size > 0);
            assert!(
                out.source_preview_url.as_ref().is_some_and(|p| PathBuf::from(p).is_file()),
                "heic decode must generate source preview PNG"
            );
            if target != "avif" {
                let decoded = image::open(files::get_file_path(&out.id, &out.ext)).unwrap();
                assert_eq!((decoded.width(), decoded.height()), (128, 96));
            }
        }
        // Alpha preserved when decoding HEIC to PNG
        let heic_to_png = optimize(
            &heic,
            &OptimizeOptions {
                export_ext: Some("png".into()),
                color: Some(256),
                ..Default::default()
            },
        )
        .unwrap();
        let rgba = image::open(files::get_file_path(&heic_to_png.id, "png"))
            .unwrap()
            .into_rgba8();
        assert!(rgba.get_pixel(5, 48)[3] < 10);
        assert!(rgba.get_pixel(80, 48)[3] > 245);
    }

    #[test]
    fn linear_bt2020_f16_hdr_and_sdr_pipeline_roundtrip() {
        let _ = fs::create_dir_all(tmpdir());
        let (width, height) = (64u32, 64u32);

        // HDR synthetic buffer: left half diffuse white (1.0), right half HDR highlight (4.0)
        // in IEEE 754 binary16: 1.0 = 0x3C00, 4.0 = 0x4400
        let mut hdr_f16 = Vec::with_capacity((width * height * 4) as usize);
        for _y in 0..height {
            for x in 0..width {
                let v: u16 = if x < width / 2 { 0x3C00 } else { 0x4400 };
                hdr_f16.extend_from_slice(&[v, v, v, 0x3C00]);
            }
        }
        let (hdr_buf, hdr_cicp, hdr_icc) =
            color::linear_bt2020_f16_to_rgba16(width, height, &hdr_f16).unwrap();
        assert_eq!(
            hdr_cicp,
            Some(Cicp {
                color_primaries: 9,
                transfer_characteristics: 16,
                matrix_coefficients: 0,
                full_range: true,
            })
        );
        assert!(hdr_icc.is_none());

        // Minimal synthetic Exif payload (Exif\0\0 + little-endian TIFF header)
        let synthetic_exif = img_parts::Bytes::from_static(b"Exif\0\0II*\0\x08\0\0\0\0\0\0\0\0\0");
        let hdr_meta = Meta {
            icc: hdr_icc,
            exif: Some(synthetic_exif),
            cicp: hdr_cicp,
        };
        let hdr_png_path = get_file_path("t-raw-hdr-inter", "png");
        let PixelBuffer::Rgba16 { data, .. } = &hdr_buf else {
            panic!("expected Rgba16 buffer for HDR input");
        };
        color::write_rgba16_png(width, height, data, &hdr_meta, &hdr_png_path).unwrap();

        let png_bytes = fs::read(&hdr_png_path).unwrap();
        let (reloaded_buf, reloaded_meta) = decode_image_bytes(&png_bytes, "png").unwrap();
        assert_eq!(reloaded_buf.bit_depth(), 16);
        assert_eq!(
            reloaded_meta.cicp,
            Some(Cicp {
                color_primaries: 9,
                transfer_characteristics: 16,
                matrix_coefficients: 0,
                full_range: true,
            })
        );
        assert!(reloaded_meta.exif.is_some());

        let hdr_src = ImageFile {
            id: "t-raw-hdr-inter".into(),
            url: hdr_png_path.to_string_lossy().into_owned(),
            size: png_bytes.len() as u64,
            ext: "png".into(),
            original_name: "/tmp/hdr_raw.png".into(),
            source_preview_url: None,
            preview_url: None,
            poster_url: None,
            page_index: None,
            page_count: None,
            pdf_page_points: None,
            source_id: None,
            source_path: None,
            is_hdr: Some(true),
        };

        let avif_out = optimize(
            &hdr_src,
            &OptimizeOptions {
                export_ext: Some("avif".into()),
                quality: Some(80),
                keep_10bit: Some(true),
                ..Default::default()
            },
        )
        .unwrap();
        assert_eq!(avif_out.is_hdr, Some(true));
        let (avif_buf, avif_meta) = decode_avif_still(&fs::read(&avif_out.url).unwrap()).unwrap();
        assert_eq!(avif_buf.bit_depth(), 10);
        assert_eq!(avif_meta.cicp.map(|c| c.color_primaries), Some(9));
        assert_eq!(avif_meta.cicp.map(|c| c.transfer_characteristics), Some(16));
        assert!(avif_meta.exif.is_some());
        if let PixelBuffer::Rgba16 {
            width: aw,
            data: adata,
            ..
        } = avif_buf
        {
            let left_idx = (32 * aw as usize + 16) * 4;
            let right_idx = (32 * aw as usize + 48) * 4;
            assert!(
                adata[right_idx] > adata[left_idx],
                "4x HDR highlight ({}) must stay brighter than 1x white ({})",
                adata[right_idx],
                adata[left_idx]
            );
        } else {
            panic!("expected 10-bit AVIF decoded as Rgba16");
        }

        let jpg_out = optimize(
            &hdr_src,
            &OptimizeOptions {
                export_ext: Some("jpg".into()),
                quality: Some(90),
                ..Default::default()
            },
        )
        .unwrap();
        let jpg_img = image::open(files::get_file_path(&jpg_out.id, "jpg"))
            .unwrap()
            .into_rgb8();
        let px_white = jpg_img.get_pixel(16, 32).0;
        assert!(
            px_white[0] > 220 && px_white[1] > 220 && px_white[2] > 220,
            "diffuse white must tone-map brightly, got {px_white:?}"
        );

        // SDR synthetic buffer (peak 1.0 <= 1.03) -> Display P3 (12/13/0/1)
        let mut sdr_f16 = Vec::with_capacity((width * height * 4) as usize);
        for _ in 0..(width * height) {
            // 0.5 = 0x3800, 1.0 = 0x3C00
            sdr_f16.extend_from_slice(&[0x3800, 0x3800, 0x3C00, 0x3C00]);
        }
        let (sdr_buf, sdr_cicp, sdr_icc) =
            color::linear_bt2020_f16_to_rgba16(width, height, &sdr_f16).unwrap();
        assert_eq!(
            sdr_cicp,
            Some(Cicp {
                color_primaries: 12,
                transfer_characteristics: 13,
                matrix_coefficients: 0,
                full_range: true,
            })
        );
        assert!(sdr_icc.is_some());
        let sdr_png_path = get_file_path("t-raw-sdr-inter", "png");
        let PixelBuffer::Rgba16 { data: sdata, .. } = &sdr_buf else {
            panic!("expected Rgba16 buffer for SDR input");
        };
        let sdr_meta = Meta {
            icc: sdr_icc,
            exif: None,
            cicp: sdr_cicp,
        };
        color::write_rgba16_png(width, height, sdata, &sdr_meta, &sdr_png_path).unwrap();
        let sdr_src = ImageFile {
            id: "t-raw-sdr-inter".into(),
            url: sdr_png_path.to_string_lossy().into_owned(),
            size: fs::metadata(&sdr_png_path).unwrap().len(),
            ext: "png".into(),
            original_name: "/tmp/sdr_raw.png".into(),
            source_preview_url: None,
            preview_url: None,
            poster_url: None,
            page_index: None,
            page_count: None,
            pdf_page_points: None,
            source_id: None,
            source_path: None,
            is_hdr: Some(true),
        };
        let sdr_avif = optimize(
            &sdr_src,
            &OptimizeOptions {
                export_ext: Some("avif".into()),
                quality: Some(80),
                keep_10bit: Some(true),
                ..Default::default()
            },
        )
        .unwrap();
        let (sdr_avif_buf, sdr_avif_meta) =
            decode_avif_still(&fs::read(&sdr_avif.url).unwrap()).unwrap();
        assert_eq!(sdr_avif_buf.bit_depth(), 10);
        assert_eq!(sdr_avif_meta.cicp.map(|c| c.color_primaries), Some(12));
        assert_eq!(
            sdr_avif_meta.cicp.map(|c| c.transfer_characteristics),
            Some(13)
        );
    }

    #[cfg(not(target_os = "macos"))]
    #[test]
    fn raw_is_rejected_on_non_macos() {
        let dir = tempfile::tempdir().unwrap();
        let arw_path = dir.path().join("DSC00001.ARW");
        fs::write(&arw_path, b"II*\0\x08\0\0\0").unwrap();
        assert!(files::save_files_tmp(std::slice::from_ref(&arw_path)).is_empty());

        let fake_raw = ImageFile {
            id: "t-raw-nonmac".into(),
            url: arw_path.to_string_lossy().into_owned(),
            size: 8,
            ext: "raw".into(),
            original_name: arw_path.to_string_lossy().into_owned(),
            source_preview_url: None,
            preview_url: None,
            poster_url: None,
            page_index: None,
            page_count: None,
            pdf_page_points: None,
            source_id: None,
            source_path: Some(arw_path.to_string_lossy().into_owned()),
            is_hdr: Some(true),
        };
        let err = optimize(&fake_raw, &OptimizeOptions::default()).unwrap_err();
        assert!(err.contains("macOS"), "unexpected error: {err}");
    }

    #[cfg(target_os = "macos")]
    #[test]
    fn heic_input_via_imageio() {
        // build a heic with sips, then run it through the pipeline
        let png = ingest(&test_image(320, 240), "png", "t-heic-png");
        let png_path = files::get_file_path(&png.id, &png.ext);
        let heic_path = files::get_file_path("t-heic-src", "heic");

        let status = std::process::Command::new("sips")
            .args(["-s", "format", "heic"])
            .arg(&png_path)
            .arg("--out")
            .arg(&heic_path)
            .output()
            .expect("run sips");
        assert!(status.status.success(), "sips heic encode failed");

        let src = ImageFile {
            id: "t-heic-src".into(),
            url: heic_path.to_string_lossy().into_owned(),
            size: std::fs::metadata(&heic_path).unwrap().len(),
            ext: "heic".into(),
            original_name: "/tmp/test.heic".into(),
            source_preview_url: None,
            preview_url: None,
            poster_url: None,
            page_index: None,
            page_count: None,
            pdf_page_points: None,
            source_id: None,
            source_path: None,
            is_hdr: None,
        };

        let options = OptimizeOptions {
            quality: Some(80),
            ..Default::default() // keep HEIC by default
        };

        let out = optimize(&src, &options).expect("heic optimize");
        assert_eq!(out.ext, "heic");
        assert!(out.size > 0);
        assert!(
            out.source_preview_url.is_some(),
            "heic must expose a preview intermediate"
        );
        assert!(PathBuf::from(out.source_preview_url.unwrap()).exists());
        // Read the re-encoded file with an independent HEVC decoder.
        let dir = tempfile::tempdir().unwrap();
        let decoded = dir.path().join("from-heic.png");
        native_decode::decode_to_png(std::path::Path::new(&out.url), &decoded).unwrap();
        assert_eq!(image::image_dimensions(decoded).unwrap(), (320, 240));
    }
}


#[cfg(test)]
mod animation_tests {
    use super::optimize;
    use crate::files::save_files_tmp;
    use crate::files::tmpdir;
    use crate::types::{OptimizeOptions, ResizeOptions};
    use image::RgbaImage;
    use image::{codecs::png::PngDecoder, metadata::LoopCount, AnimationDecoder, Delay, Frame};
    use std::io::Cursor;
    use std::{fs, path::PathBuf};

    #[test]
    fn animated_import_resize_and_export() {
        let _ = fs::create_dir_all(tmpdir());
        let fixtures = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures");
        // All fixtures display the same four frames. The 16-bit APNG also has
        // a separate poster, partial frames, and previous/background disposal.
        for ext in ["png", "webp", "gif", "avif"] {
            // Use a distinct import path per run to exercise the encoder, bypassing prior cache entries.
            let source = tmpdir().join(format!("animation-test-{}.{ext}", std::process::id()));
            fs::copy(fixtures.join(format!("animation.{ext}")), &source).unwrap();
            let input = save_files_tmp(std::slice::from_ref(&source)).pop().unwrap();
            fs::remove_file(source).unwrap();
            assert_eq!(input.ext, ext);
            assert!(PathBuf::from(input.poster_url.as_ref().unwrap()).is_file());
            for still_format in ["png", "gif", "webp", "jpg", "avif", "heic"] {
                let still = optimize(
                    &input,
                    &OptimizeOptions {
                        export_ext: Some(still_format.into()),
                        first_frame_only: Some(true),
                        ..Default::default()
                    },
                )
                .unwrap();
                assert!(still.poster_url.is_none());
                if still_format == "avif" {
                    let bytes = fs::read(&still.url).unwrap();
                    assert!(crate::animation::Animation::open(&bytes, "avif").unwrap().is_none());
                    continue;
                }
                // The APNG has a separate yellow poster; the first displayed animation frame is red.
                let first = image::open(still.preview_url.as_ref().unwrap_or(&still.url)).unwrap().into_rgba8();
                assert!(first.get_pixel(2, 2)[0] > 220 && first.get_pixel(2, 2)[1] < 30);
                if still_format == "gif" {
                    let bytes = fs::read(still.url).unwrap();
                    let decoder = image::codecs::gif::GifDecoder::new(Cursor::new(bytes)).unwrap();
                    assert_eq!(decoder.into_frames().count(), 1);
                }
            }
            for output in ["png", "webp", "gif", "avif"] {
                let options = OptimizeOptions {
                    color: Some(8),
                    quality: Some(90),
                    export_ext: Some(output.into()),
                    resize: Some(ResizeOptions {
                        enabled: true,
                        mode: "SCALE".into(),
                        value: 50,
                    }),
                    ..Default::default()
                };
                let result = optimize(&input, &options).unwrap();
                assert!(PathBuf::from(result.poster_url.as_ref().unwrap()).is_file());
                assert_eq!(
                    optimize(&input, &options).unwrap().poster_url,
                    result.poster_url
                );
                let bytes = fs::read(&result.url).unwrap();
                assert_eq!(result.size, bytes.len() as u64);
                let frames = if output == "png" {
                    let decoder = PngDecoder::new(Cursor::new(bytes)).unwrap().apng().unwrap();
                    assert!(matches!(decoder.loop_count(), LoopCount::Finite(n) if n.get() == 3));
                    decoder.into_frames().collect_frames().unwrap()
                } else if output == "avif" {
                    let animation = crate::animation::Animation::open(&bytes, "avif").unwrap().unwrap();
                    let (plays, frames) = animation.into_test_frames();
                    assert_eq!(plays, 3);
                    frames
                } else if output == "gif" {
                    assert_eq!(
                        gif::DecodeOptions::new()
                            .read_info(bytes.as_slice())
                            .unwrap()
                            .repeat(),
                        gif::Repeat::Finite(2)
                    );
                    image::codecs::gif::GifDecoder::new(Cursor::new(bytes))
                        .unwrap()
                        .into_frames()
                        .collect_frames()
                        .unwrap()
                } else {
                    let mut decoder = webpx::AnimationDecoder::new(&bytes).unwrap();
                    assert_eq!(decoder.info().loop_count, 3);
                    decoder
                        .decode_all()
                        .unwrap()
                        .into_iter()
                        .map(|f| {
                            let rgba = RgbaImage::from_raw(f.width, f.height, f.data).unwrap();
                            Frame::from_parts(
                                rgba,
                                0,
                                0,
                                Delay::from_numer_denom_ms(f.duration_ms, 1),
                            )
                        })
                        .collect()
                };

                let red = [255, 0, 0, 255];
                let green = [0, 255, 0, 255];
                let blue = [0, 0, 255, 255];
                let clear = [0; 4];
                let expected = [
                    (40, red, clear),
                    (130, red, green),
                    (70, blue, clear),
                    (270, clear, green),
                ];
                assert_eq!(frames.len(), expected.len());
                for (frame, (ms, left, right)) in frames.iter().zip(expected) {
                    let (n, d) = frame.delay().numer_denom_ms();
                    assert_eq!(n, ms * d);
                    let rgba = frame.buffer();
                    assert_eq!(rgba.dimensions(), (16, 8));
                    for (x, color) in [(2, left), (13, right)] {
                        let pixel = rgba.get_pixel(x, 4).0;
                        assert!(
                            pixel[3].abs_diff(color[3]) <= 2,
                            "{ext} to {output}: pixel {x}: {pixel:?}"
                        );
                        if color[3] != 0 {
                            assert!(
                                pixel.iter().zip(color).all(|(v, c)| v.abs_diff(c) <= 15),
                                "{ext} to {output}: {pixel:?} vs {color:?}"
                            );
                        }
                    }
                }
            }
        }
    }
}
