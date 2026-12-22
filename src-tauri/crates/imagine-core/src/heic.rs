use std::io::{BufWriter, Write};
use std::path::Path;

use heifer::{EncodeOptions, Image, Metadata};
use image::{codecs::png::PngEncoder, ImageEncoder, RgbaImage};

use img_parts::Bytes;

use crate::metadata::Meta;

/// Decode a still HEIC/HEIF image natively to upright RGBA8 via `heifer`,
/// returning its embedded EXIF and ICC metadata.
pub fn decode_still(bytes: &[u8]) -> Result<(RgbaImage, Meta), String> {
    let image = heifer::decode_rgba8(bytes, &Default::default()).map_err(|e| e.to_string())?;
    let rgba = RgbaImage::from_raw(image.width, image.height, image.data)
        .ok_or_else(|| "heifer returned an invalid pixel buffer".to_string())?;
    let meta = match heifer::read_metadata(bytes) {
        Ok(m) => Meta {
            icc: m.icc_profile.map(Bytes::from),
            exif: m.exif.map(Bytes::from),
        },
        Err(_) => Meta::default(),
    };
    Ok((rgba, meta))
}

/// Write an RGBA8 preview PNG atomically (preserving an optional ICC profile).
pub fn write_rgba_preview(
    rgba: &RgbaImage,
    icc: Option<&[u8]>,
    path: &Path,
) -> Result<(), Box<dyn std::error::Error>> {
    let temp = tempfile::NamedTempFile::new_in(crate::files::tmpdir())?;
    let mut writer = BufWriter::new(temp.as_file());
    let mut encoder = PngEncoder::new(&mut writer);
    if let Some(profile) = icc {
        encoder.set_icc_profile(profile.to_vec())?;
    }
    encoder.write_image(
        rgba.as_raw(),
        rgba.width(),
        rgba.height(),
        image::ExtendedColorType::Rgba8,
    )?;
    writer.flush()?;
    drop(writer);
    temp.persist(path)?;
    Ok(())
}

pub fn encode(rgba: RgbaImage, quality: u8, meta: &Meta) -> Result<Vec<u8>, String> {
    let options = EncodeOptions::new().with_quality(quality);
    let (width, height) = rgba.dimensions();
    if meta.is_empty() {
        return heifer::encode_rgba8(width, height, &rgba, &options).map_err(|e| e.to_string());
    }

    let mut metadata = Metadata::new();
    metadata.exif = meta.exif.as_ref().map(|exif| exif.to_vec());
    metadata.icc_profile = meta.icc.as_ref().map(|icc| icc.to_vec());
    let has_alpha = rgba.pixels().any(|pixel| pixel[3] != 255);
    // Heifer's metadata-aware encoder takes u16 samples even for 8-bit images.
    let samples = rgba.into_raw().into_iter().map(u16::from).collect();
    let image = Image::new(width, height, 8, has_alpha, samples);
    heifer::encode_with_metadata(&image, &metadata, &options).map_err(|e| e.to_string())
}

/// Decode the actual export so quality, resize and transparency are visible in the webview.
pub fn write_preview(encoded: &[u8], path: &Path) -> Result<(), Box<dyn std::error::Error>> {
    let image = heifer::decode_rgba8(encoded, &Default::default())?;
    let rgba = RgbaImage::from_raw(image.width, image.height, image.data)
        .ok_or("heifer returned an invalid preview buffer")?;
    let icc = heifer::read_metadata(encoded)?.icc_profile;
    write_rgba_preview(&rgba, icc.as_deref(), path)
}
