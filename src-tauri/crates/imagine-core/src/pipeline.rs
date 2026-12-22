use std::fs;
use std::io::Write;
use std::path::PathBuf;

use image::RgbaImage;
use md5::{Digest, Md5};

use crate::animation::decode_avif_still;
use crate::codecs;
use crate::files::{get_file_path, tmpdir};
use crate::metadata::{self, Meta};
#[cfg(target_os = "macos")]
use crate::native_decode;
use crate::types::{ImageFile, OptimizeOptions, ResizeOptions};

/// Full port of modules/backend/optimize.ts + modules/optimizers/index.ts:
/// mozjpeg (quality/progressive), quantized PNG (colors), libwebp, ravif
/// AVIF, HEIC/AVIF input via macOS ImageIO, EXIF/ICC preservation, SIMD
/// Lanczos3 resize with the three resize modes.
pub fn optimize(image_file: &ImageFile, options: &OptimizeOptions) -> Result<ImageFile, String> {
    let source_id = image_file.source_id.as_deref().unwrap_or(&image_file.id);
    let source_path = get_file_path(source_id, &image_file.ext);

    let options_json = serde_json::to_string(options).map_err(|e| e.to_string())?;
    let optimized_id = hex::encode(Md5::digest(format!("{}{}", image_file.id, options_json)));

    let mut export_ext = options
        .export_ext
        .clone()
        .unwrap_or_else(|| image_file.ext.clone());
    if export_ext == "bmp" {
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

    let output_preview = (export_ext == "heic").then(|| get_file_path(&optimized_id, "preview.png"));
    let pdf_source_preview = (image_file.ext == "pdf")
        .then(|| tmpdir().join(format!("{optimized_id}.source.png")));
    let mut dest = ImageFile {
        id: optimized_id,
        url: dest_path.to_string_lossy().into_owned(),
        size: 0,
        ext: export_ext.clone(),
        original_name: image_file.original_name.clone(),
        source_preview_url: None,
        preview_url: output_preview.as_ref().map(|p| p.to_string_lossy().into_owned()),
        poster_url: None,
        page_index: image_file.page_index,
        page_count: image_file.page_count,
        source_id: image_file.source_id.clone(),
    };

    // webviews cannot render HEIC: the decoded PNG intermediate doubles
    // as the source preview (same contract as the Electron backend)
    let heic_preview: Option<PathBuf> = (image_file.ext == "heic")
        .then(|| tmpdir().join(format!("{}.1.png", image_file.id)));

    // content-addressed cache hit: same input + options already encoded
    if let Ok(meta) = fs::metadata(&dest_path) {
        if let Some(path) = output_preview.as_ref().filter(|p| !p.is_file()) {
            let encoded = fs::read(&dest_path).map_err(|e| e.to_string())?;
            crate::heic::write_preview(&encoded, path).map_err(|e| e.to_string())?;
        }
        dest.size = meta.len();
        let poster = crate::animation::poster_path(&dest.id);
        if poster.is_file() {
            dest.poster_url = Some(poster.to_string_lossy().into_owned());
        }
        if let Some(inter) = &heic_preview {
            if inter.exists() {
                dest.source_preview_url = Some(inter.to_string_lossy().into_owned());
            }
        }
        if let Some(preview) = pdf_source_preview.as_ref().filter(|p| p.is_file()) {
            dest.source_preview_url = Some(preview.to_string_lossy().into_owned());
        }
        return Ok(dest);
    }

    // Probe the original container before any platform still-image decoder
    // can flatten an AVIF sequence to a single PNG.
    let source_bytes = fs::read(&source_path).map_err(|e| e.to_string())?;
    let animation = crate::animation::Animation::open(&source_bytes, &image_file.ext)
        .map_err(|e| e.to_string())?;
    let keep_metadata = options.keep_metadata.unwrap_or(true);
    let encoded = if image_file.ext == "pdf" {
        let rgba = crate::pdf::render_page(
            &source_bytes,
            image_file.page_index.unwrap_or(0),
            options.pdf_dpi.unwrap_or(150),
            options.pdf_white_bg.unwrap_or(true),
            options.resize.as_ref(),
        )?;
        if let Some(preview_path) = &pdf_source_preview {
            let mut temp = tempfile::NamedTempFile::new_in(tmpdir()).map_err(|e| e.to_string())?;
            image::DynamicImage::ImageRgba8(rgba.clone())
                .write_to(temp.as_file_mut(), image::ImageFormat::Png)
                .map_err(|e| e.to_string())?;
            temp.persist(preview_path).map_err(|e| e.to_string())?;
            dest.source_preview_url = Some(preview_path.to_string_lossy().into_owned());
        }
        let mut opts_no_resize = options.clone();
        opts_no_resize.resize = None;
        encode_still(rgba, &export_ext, &opts_no_resize, &Meta::default())?
    } else if let Some(mut animation) = animation {
        let meta = if !keep_metadata {
            Meta::default()
        } else if image_file.ext == "avif" {
            std::mem::take(&mut animation.metadata)
        } else {
            metadata::extract(&source_bytes)
        };
        crate::animation::encode(animation, &source_bytes, &image_file.ext, &export_ext, options, &meta)
            .map_err(|e| e.to_string())?
    } else if image_file.ext == "avif" {
        let (rgba, raw_meta) = decode_avif_still(&source_bytes)?;
        let meta = if keep_metadata { raw_meta } else { Meta::default() };
        encode_still(rgba, &export_ext, options, &meta)?
    } else if image_file.ext == "heic" {
        let (rgba, raw_meta) = match crate::heic::decode_still(&source_bytes) {
            Ok(decoded) => decoded,
            Err(heifer_err) => {
                #[cfg(target_os = "macos")]
                {
                    let inter = heic_preview.as_ref().unwrap();
                    if !inter.exists() {
                        native_decode::decode_to_png(&source_path, inter)
                            .map_err(|sips_err| format!("{heifer_err}; sips fallback: {sips_err}"))?;
                    }
                    let png_bytes = fs::read(inter).map_err(|e| e.to_string())?;
                    let meta = metadata::extract(&png_bytes);
                    let rgba = image::load_from_memory(&png_bytes)
                        .map_err(|e| e.to_string())?
                        .into_rgba8();
                    (rgba, meta)
                }
                #[cfg(not(target_os = "macos"))]
                {
                    return Err(heifer_err);
                }
            }
        };
        if let Some(inter) = &heic_preview {
            if !inter.exists() {
                crate::heic::write_rgba_preview(&rgba, raw_meta.icc.as_deref(), inter)
                    .map_err(|e| e.to_string())?;
            }
            dest.source_preview_url = Some(inter.to_string_lossy().into_owned());
        }
        let meta = if keep_metadata { raw_meta } else { Meta::default() };
        encode_still(rgba, &export_ext, options, &meta)?
    } else {
        let meta = if keep_metadata || export_ext == "heic" {
            metadata::extract(&source_bytes)
        } else {
            Meta::default()
        };
        let mut decoded = image::load_from_memory(&source_bytes).map_err(|e| e.to_string())?;
        if export_ext == "heic" {
            // HEIF stores upright pixels. Apply the source orientation even when stripping EXIF.
            if let Some(orientation) = meta.exif.as_deref()
                .and_then(image::metadata::Orientation::from_exif_chunk)
            {
                decoded.apply_orientation(orientation);
            }
        }
        let meta = if keep_metadata { meta } else { Meta::default() };
        encode_still(decoded.into_rgba8(), &export_ext, options, &meta)?
    };

    dest.poster_url =
        crate::animation::poster(&encoded, &export_ext, &dest.id).map_err(|e| e.to_string())?;
    if let Some(path) = &output_preview {
        crate::heic::write_preview(&encoded, path).map_err(|e| e.to_string())?;
    }
    let mut temp = tempfile::NamedTempFile::new_in(tmpdir()).map_err(|e| e.to_string())?;
    temp.write_all(&encoded).map_err(|e| e.to_string())?;
    temp.persist(&dest_path).map_err(|e| e.to_string())?;
    dest.size = encoded.len() as u64;

    Ok(dest)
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

    let progressive = options.progressive.unwrap_or(true);

    let encoded = match export_ext {
        "heic" => crate::heic::encode(rgba, options.quality.unwrap_or(80), meta)?,
        "gif" => crate::animation::encode_still_gif(rgba, options.color.unwrap_or(256))
            .map_err(|e| e.to_string())?,
        "jpg" => {
            let quality = options.quality.unwrap_or(70);
            let bytes = codecs::encode_jpeg(&rgba, quality, progressive)?;
            metadata::embed(bytes, meta)
        }
        "png" => {
            let colors = options.color.unwrap_or(256);
            let bytes = codecs::encode_png(&rgba, colors)?;
            metadata::embed(bytes, meta)
        }
        "webp" => {
            let quality = options.quality.unwrap_or(80);
            let bytes = codecs::encode_webp(&rgba, quality)?;
            metadata::embed(bytes, meta)
        }
        "avif" => {
            let quality = options.quality.unwrap_or(50);
            // AVIF cannot carry the ICC profile (ravif limitation): convert
            // the pixels to sRGB instead so colors still match the source
            if let Some(icc) = &meta.icc {
                convert_to_srgb(&mut rgba, icc);
            }
            codecs::encode_avif(&rgba, quality, meta.exif.as_deref())?
        }
        other => {
            return Err(format!("Unsupported file format: {other}"));
        }
    };

    Ok(encoded)
}

/// In-place ICC -> sRGB pixel conversion via qcms (Firefox's CMS).
/// No-ops when the profile fails to parse or already is sRGB-like.
fn convert_to_srgb(rgba: &mut RgbaImage, icc: &[u8]) {
    let Some(input) = qcms::Profile::new_from_slice(icc, false) else {
        return;
    };
    let output = qcms::Profile::new_sRGB();

    let Some(transform) = qcms::Transform::new(
        &input,
        &output,
        qcms::DataType::RGBA8,
        qcms::Intent::Perceptual,
    ) else {
        return;
    };

    transform.apply(rgba.as_mut());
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
            source_id: None,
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
            source_id: None,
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
            source_id: None,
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
