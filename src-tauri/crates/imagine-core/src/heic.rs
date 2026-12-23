use std::io::{BufWriter, Write};
use std::path::Path;

use heifer::{EncodeOptions, Image, Metadata};
use image::{
    codecs::png::{CompressionType, FilterType, PngEncoder},
    ImageEncoder, RgbaImage,
};
use rayon::prelude::*;

use img_parts::Bytes;

use crate::color::{self, PixelBuffer};
use crate::metadata::Meta;

/// Decode a still HEIC/HEIF image natively via `heifer`, preserving >8-bit samples
/// (normalized to 16-bit) and extracting EXIF, ICC, and `nclx` CICP metadata.
pub fn decode_still(bytes: &[u8]) -> Result<(PixelBuffer, Meta), String> {
    let image = heifer::decode(bytes).map_err(|e| e.to_string())?;
    let cicp = color::parse_isobmff_nclx(bytes);
    let meta = match heifer::read_metadata(bytes) {
        Ok(m) => Meta {
            icc: m.icc_profile.map(Bytes::from),
            exif: m.exif.map(Bytes::from),
            cicp,
        },
        Err(_) => Meta {
            cicp,
            ..Default::default()
        },
    };

    if image.bit_depth > 8 {
        let data = image
            .data
            .into_iter()
            .map(|v| color::sample_to_u16(v, image.bit_depth))
            .collect();
        return Ok((
            PixelBuffer::Rgba16 {
                width: image.width,
                height: image.height,
                data,
                source_bit_depth: image.bit_depth,
            },
            meta,
        ));
    }

    let rgba = RgbaImage::from_raw(image.width, image.height, image.to_rgba8())
        .ok_or_else(|| "heifer returned an invalid pixel buffer".to_string())?;
    Ok((PixelBuffer::Rgba8(rgba), meta))
}

/// Write an 8-bit preview PNG atomically with fast compression and RGB8 when opaque,
/// preserving an optional ICC profile.
pub fn write_rgba_preview(
    rgba: &RgbaImage,
    icc: Option<&[u8]>,
    path: &Path,
) -> Result<(), Box<dyn std::error::Error>> {
    let (width, height) = rgba.dimensions();
    let raw = rgba.as_raw();
    let opaque = raw.par_chunks_exact(4).with_min_len(4096).all(|px| px[3] == 255);
    let temp = tempfile::NamedTempFile::new_in(crate::files::tmpdir())?;
    {
        let mut writer = BufWriter::new(temp.as_file());
        if let Some(profile) = icc {
            let mut encoder = PngEncoder::new_with_quality(
                &mut writer,
                CompressionType::Fast,
                FilterType::Sub,
            );
            encoder.set_icc_profile(profile.to_vec())?;
            if opaque {
                let mut rgb = Vec::with_capacity((width as usize) * (height as usize) * 3);
                for px in raw.chunks_exact(4) {
                    rgb.extend_from_slice(&px[..3]);
                }
                encoder.write_image(&rgb, width, height, image::ExtendedColorType::Rgb8)?;
            } else {
                encoder.write_image(raw, width, height, image::ExtendedColorType::Rgba8)?;
            }
        } else {
            let mut encoder = png::Encoder::new(&mut writer, width, height);
            encoder.set_color(if opaque {
                png::ColorType::Rgb
            } else {
                png::ColorType::Rgba
            });
            encoder.set_depth(png::BitDepth::Eight);
            encoder.set_compression(png::Compression::Fast);
            encoder.set_filter(png::Filter::Sub);
            let mut png_writer = encoder.write_header()?;
            if opaque {
                let row_len = (width as usize) * 4;
                let mut row_buf = vec![0u8; (width as usize) * 3];
                {
                    let mut stream = png_writer.stream_writer()?;
                    for src_row in raw.chunks_exact(row_len) {
                        for (dst, src) in row_buf.chunks_exact_mut(3).zip(src_row.chunks_exact(4)) {
                            dst.copy_from_slice(&src[..3]);
                        }
                        stream.write_all(&row_buf)?;
                    }
                    stream.finish()?;
                }
                png_writer.finish()?;
            } else {
                png_writer.write_image_data(raw)?;
                png_writer.finish()?;
            }
        }
        writer.flush()?;
    }
    temp.persist(path)?;
    Ok(())
}

pub fn encode(rgba: &RgbaImage, quality: u8, meta: &Meta) -> Result<Vec<u8>, String> {
    let options = EncodeOptions::new().with_quality(quality);
    let (width, height) = rgba.dimensions();
    if meta.icc.is_none() && meta.exif.is_none() && meta.cicp.is_none() {
        return heifer::encode_rgba8(width, height, rgba, &options).map_err(|e| e.to_string());
    }

    let mut metadata = Metadata::new();
    metadata.exif = meta.exif.as_ref().map(|exif| exif.to_vec());
    metadata.icc_profile = meta.icc.as_ref().map(|icc| icc.to_vec());
    let has_alpha = rgba.pixels().any(|pixel| pixel[3] != 255);
    // Heifer's metadata-aware encoder takes u16 samples even for 8-bit images.
    let samples = rgba.as_raw().iter().copied().map(u16::from).collect();
    let image = Image::new(width, height, 8, has_alpha, samples);
    heifer::encode_with_metadata(&image, &metadata, &options).map_err(|e| e.to_string())
}

/// Encode a 10-bit HEIC (HEVC Main 10) image via `heifer`, preserving CICP/ICC/EXIF.
pub fn encode_10bit(
    width: u32,
    height: u32,
    rgba16: &[u16],
    quality: u8,
    meta: &Meta,
) -> Result<Vec<u8>, String> {
    let mut options = EncodeOptions::new().with_quality(quality).with_bit_depth(10);
    if let Some(cicp) = meta.cicp {
        // PNG cICP uses matrix = 0 (RGB); HEVC YCbCr 4:2:0 needs a YCbCr matrix.
        let matrix = if cicp.matrix_coefficients == 0 {
            if cicp.color_primaries == 9 { 9 } else { 6 }
        } else {
            u16::from(cicp.matrix_coefficients)
        };
        options = options.with_nclx(
            u16::from(cicp.color_primaries),
            u16::from(cicp.transfer_characteristics),
            matrix,
        );
    }

    let has_alpha = rgba16.chunks_exact(4).any(|p| p[3] != 65535);
    let samples_10bit: Vec<u16> = rgba16.iter().copied().map(color::u16_to_u10).collect();
    let image = Image::new(width, height, 10, has_alpha, samples_10bit);

    let mut metadata = Metadata::new();
    metadata.exif = meta.exif.as_ref().map(|exif| exif.to_vec());
    metadata.icc_profile = meta.icc.as_ref().map(|icc| icc.to_vec());
    heifer::encode_with_metadata(&image, &metadata, &options).map_err(|e| e.to_string())
}

/// Decode the actual export into an SDR 8-bit PNG so quality, resize, color, and
/// transparency are visible in the webview (including for 10-bit/HDR HEIC outputs).
pub fn write_preview(encoded: &[u8], path: &Path) -> Result<(), Box<dyn std::error::Error>> {
    let (buf, meta) = decode_still(encoded)?;
    match buf {
        PixelBuffer::Rgba8(rgba) => write_rgba_preview(&rgba, meta.icc.as_deref(), path),
        PixelBuffer::Rgba16 {
            width,
            height,
            data,
            ..
        } => {
            if cfg!(any(target_os = "macos", target_os = "windows"))
                && meta.cicp.is_some_and(|c| c.is_hdr())
            {
                color::write_rgba16_png(width, height, &data, &meta, path)?;
                return Ok(());
            }
            let (rgba, icc) = color::convert_16bit_to_srgb8(width, height, &data, &meta, true);
            write_rgba_preview(&rgba, icc.as_deref(), path)
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use image::Rgba;

    #[test]
    fn write_rgba_preview_uses_rgb_for_opaque_and_preserves_alpha_and_icc() {
        let _ = std::fs::create_dir_all(crate::files::tmpdir());
        let dir = tempfile::tempdir().unwrap();

        let opaque = RgbaImage::from_fn(16, 12, |x, y| Rgba([x as u8 * 10, y as u8 * 15, 200, 255]));
        let opaque_path = dir.path().join("opaque.png");
        write_rgba_preview(&opaque, None, &opaque_path).unwrap();
        let opaque_bytes = std::fs::read(&opaque_path).unwrap();
        let decoder = png::Decoder::new(std::io::Cursor::new(&opaque_bytes));
        let reader = decoder.read_info().unwrap();
        assert_eq!(reader.info().color_type, png::ColorType::Rgb);
        assert_eq!(image::load_from_memory(&opaque_bytes).unwrap().to_rgba8(), opaque);

        let transparent = RgbaImage::from_fn(8, 8, |x, y| {
            Rgba([x as u8 * 20, y as u8 * 20, 120, if x < 4 { 0 } else { 255 }])
        });
        let fake_icc = b"fake-preview-icc-profile".to_vec();
        let alpha_path = dir.path().join("alpha.png");
        write_rgba_preview(&transparent, Some(&fake_icc), &alpha_path).unwrap();
        let alpha_bytes = std::fs::read(&alpha_path).unwrap();
        let decoder = png::Decoder::new(std::io::Cursor::new(&alpha_bytes));
        let reader = decoder.read_info().unwrap();
        assert_eq!(reader.info().color_type, png::ColorType::Rgba);
        assert_eq!(
            image::load_from_memory(&alpha_bytes).unwrap().to_rgba8(),
            transparent
        );
        let meta = crate::metadata::extract(&alpha_bytes);
        assert_eq!(meta.icc.as_deref(), Some(fake_icc.as_slice()));
    }
}
