use std::{ffi::CStr, ptr::NonNull, slice, time::Duration};

use image::{Delay, Frame, RgbaImage};
use img_parts::Bytes;
use libavif_sys as ffi;
use scopeguard::guard;

use super::{Animation, Result};
use crate::color::{sample_to_u16, PixelBuffer};
use crate::{
    metadata::{Cicp, Meta},
    types::OptimizeOptions,
};

fn check(code: ffi::avifResult) -> Result<()> {
    if code == ffi::AVIF_RESULT_OK {
        return Ok(());
    }
    // libavif returns a static, NUL-terminated description for every result code.
    let message = unsafe { CStr::from_ptr(ffi::avifResultToString(code)) };
    Err(format!("AVIF: {}", message.to_string_lossy()).into())
}

fn threads() -> i32 {
    std::thread::available_parallelism().map_or(1, |n| n.get().min(4) as i32)
}

// The caller keeps the libavif image owning this data alive during the copy.
unsafe fn copy_payload(data: &ffi::avifRWData) -> Option<Bytes> {
    if data.size == 0 || data.data.is_null() {
        return None;
    }
    Some(Bytes::copy_from_slice(slice::from_raw_parts(
        data.data, data.size,
    )))
}

pub(super) fn open(bytes: &[u8]) -> Result<Option<Animation<'_>>> {
    // The decoder borrows bytes for the entire iteration. The returned Animation
    // carries that lifetime, and the guard releases the decoder even on an error.
    unsafe {
        let ptr =
            NonNull::new(ffi::avifDecoderCreate()).ok_or("could not allocate AVIF decoder")?;
        let decoder = guard(ptr, |ptr| ffi::avifDecoderDestroy(ptr.as_ptr()));
        (*ptr.as_ptr()).maxThreads = threads();
        check(ffi::avifDecoderSetIOMemory(
            ptr.as_ptr(),
            bytes.as_ptr(),
            bytes.len(),
        ))?;
        check(ffi::avifDecoderParse(ptr.as_ptr()))?;
        if (*ptr.as_ptr()).imageSequenceTrackPresent == 0 {
            return Ok(None);
        }
        // Some files have both a primary still item and a timed track.
        check(ffi::avifDecoderSetSource(
            ptr.as_ptr(),
            ffi::AVIF_DECODER_SOURCE_TRACKS,
        ))?;
        let info = ptr.as_ref();
        if info.imageCount <= 1 {
            return Ok(None);
        }
        let metadata = Meta {
            icc: copy_payload(&(*info.image).icc),
            exif: copy_payload(&(*info.image).exif),
            cicp: None,
        };
        // AVIF stores extra repetitions. An unspecified loop count follows the
        // same infinite-playback convention as upstream.
        let plays = u32::try_from(i64::from(info.repetitionCount) + 1).unwrap_or(0);
        let frames = (0..info.imageCount).map(move |_| {
            check(ffi::avifDecoderNextImage(decoder.as_ptr()))?;
            let info = decoder.as_ref();
            let image = &*info.image;
            let mut limits = image::Limits::default();
            limits.reserve_buffer(image.width, image.height, image::ColorType::Rgba8)?;
            let mut rgba = RgbaImage::new(image.width, image.height);
            let mut rgb = rgb_view(info.image, &mut rgba)?;
            check(ffi::avifImageYUVToRGB(info.image, &mut rgb))?;
            let delay = Delay::from_saturating_duration(Duration::try_from_secs_f64(
                info.imageTiming.duration,
            )?);
            Ok(Frame::from_parts(rgba, 0, 0, delay))
        });
        Ok(Some(Animation {
            metadata,
            frames: Box::new(frames),
            plays,
            multiple_frames: true,
        }))
    }
}

// Both callers own a tightly packed RGBA buffer matching the libavif image
// dimensions. libavif only borrows it for the synchronous color conversion.
unsafe fn rgb_view(
    image: *const ffi::avifImage,
    pixels: &mut RgbaImage,
) -> Result<ffi::avifRGBImage> {
    let mut rgb = ffi::avifRGBImage::default();
    ffi::avifRGBImageSetDefaults(&mut rgb, image);
    rgb.format = ffi::AVIF_RGB_FORMAT_RGBA;
    rgb.depth = 8;
    rgb.rowBytes = pixels.width().checked_mul(4).ok_or("AVIF row too wide")?;
    rgb.pixels = pixels.as_mut_ptr();
    Ok(rgb)
}

/// Decode a still AVIF image natively via libavif, preserving >8-bit depth and ICC/EXIF/CICP.
pub(crate) fn decode_still(bytes: &[u8]) -> std::result::Result<(PixelBuffer, Meta), String> {
    unsafe {
        let ptr =
            NonNull::new(ffi::avifDecoderCreate()).ok_or("could not allocate AVIF decoder")?;
        let decoder = guard(ptr, |ptr| ffi::avifDecoderDestroy(ptr.as_ptr()));
        let ptr = decoder.as_ptr();
        (*ptr).maxThreads = threads();
        check(ffi::avifDecoderSetIOMemory(ptr, bytes.as_ptr(), bytes.len()))
            .map_err(|e| e.to_string())?;
        check(ffi::avifDecoderParse(ptr)).map_err(|e| e.to_string())?;
        check(ffi::avifDecoderNextImage(ptr)).map_err(|e| e.to_string())?;

        let info = decoder.as_ref();
        let image = &*info.image;
        let cicp = Cicp {
            color_primaries: image.colorPrimaries.min(255) as u8,
            transfer_characteristics: image.transferCharacteristics.min(255) as u8,
            matrix_coefficients: image.matrixCoefficients.min(255) as u8,
            full_range: image.yuvRange == ffi::AVIF_RANGE_FULL,
        };
        let metadata = Meta {
            icc: copy_payload(&image.icc),
            exif: copy_payload(&image.exif),
            cicp: cicp.is_specified().then_some(cicp),
        };

        if image.depth > 8 {
            let depth = image.depth.min(16) as u8;
            let count = (image.width as usize)
                .checked_mul(image.height as usize)
                .and_then(|n| n.checked_mul(4))
                .ok_or("AVIF dimensions overflow")?;
            let mut data = vec![0u16; count];
            let mut rgb = ffi::avifRGBImage::default();
            ffi::avifRGBImageSetDefaults(&mut rgb, info.image);
            rgb.format = ffi::AVIF_RGB_FORMAT_RGBA;
            rgb.depth = 16;
            rgb.rowBytes = image.width.checked_mul(8).ok_or("AVIF row too wide")?;
            rgb.pixels = data.as_mut_ptr() as *mut u8;
            check(ffi::avifImageYUVToRGB(info.image, &mut rgb)).map_err(|e| e.to_string())?;
            if depth < 16 {
                for s in &mut data {
                    *s = sample_to_u16(*s, depth);
                }
            }
            return Ok((
                PixelBuffer::Rgba16 {
                    width: image.width,
                    height: image.height,
                    data,
                    source_bit_depth: depth,
                },
                metadata,
            ));
        }

        let mut limits = image::Limits::default();
        limits
            .reserve_buffer(image.width, image.height, image::ColorType::Rgba8)
            .map_err(|e| e.to_string())?;
        let mut rgba = RgbaImage::new(image.width, image.height);
        let mut rgb = rgb_view(info.image, &mut rgba).map_err(|e| e.to_string())?;
        check(ffi::avifImageYUVToRGB(info.image, &mut rgb)).map_err(|e| e.to_string())?;
        Ok((PixelBuffer::Rgba8(rgba), metadata))
    }
}

/// Encode a still 10-bit AVIF image via libavif (YUV420 10-bit) preserving CICP/ICC/EXIF.
pub(crate) fn encode_still_10bit(
    width: u32,
    height: u32,
    rgba16: &[u16],
    quality: u8,
    meta: &Meta,
) -> std::result::Result<Vec<u8>, String> {
    let expected = (width as usize)
        .checked_mul(height as usize)
        .and_then(|n| n.checked_mul(4))
        .ok_or("AVIF dimensions overflow")?;
    if rgba16.len() != expected {
        return Err("AVIF 10-bit input buffer length mismatch".into());
    }

    unsafe {
        let img_ptr =
            NonNull::new(ffi::avifImageCreate(width, height, 10, ffi::AVIF_PIXEL_FORMAT_YUV420))
                .ok_or("could not allocate 10-bit AVIF image")?;
        let image = guard(img_ptr, |ptr| ffi::avifImageDestroy(ptr.as_ptr()));
        let img = &mut *image.as_ptr();

        if let Some(cicp) = meta.cicp {
            img.colorPrimaries = u16::from(cicp.color_primaries);
            img.transferCharacteristics = u16::from(cicp.transfer_characteristics);
            // PNG cICP uses matrix_coefficients = 0 (RGB identity); AVIF YUV420 requires a YCbCr matrix.
            img.matrixCoefficients = if cicp.matrix_coefficients == 0 {
                if cicp.color_primaries == 9 {
                    9 // BT.2020 NCL
                } else {
                    ffi::AVIF_MATRIX_COEFFICIENTS_BT601 as _
                }
            } else {
                u16::from(cicp.matrix_coefficients)
            };
            img.yuvRange = if cicp.full_range {
                ffi::AVIF_RANGE_FULL
            } else {
                ffi::AVIF_RANGE_LIMITED
            };
        } else {
            img.colorPrimaries = ffi::AVIF_COLOR_PRIMARIES_BT709 as _;
            img.transferCharacteristics = ffi::AVIF_TRANSFER_CHARACTERISTICS_SRGB as _;
            img.matrixCoefficients = ffi::AVIF_MATRIX_COEFFICIENTS_BT601 as _;
            img.yuvRange = ffi::AVIF_RANGE_FULL;
        }

        if let Some(icc) = &meta.icc {
            check(ffi::avifImageSetProfileICC(
                image.as_ptr(),
                icc.as_ptr(),
                icc.len(),
            ))
            .map_err(|e| e.to_string())?;
        }
        if let Some(exif) = &meta.exif {
            check(ffi::avifImageSetMetadataExif(
                image.as_ptr(),
                exif.as_ptr(),
                exif.len(),
            ))
            .map_err(|e| e.to_string())?;
        }

        let mut rgb = ffi::avifRGBImage::default();
        ffi::avifRGBImageSetDefaults(&mut rgb, image.as_ptr());
        rgb.format = ffi::AVIF_RGB_FORMAT_RGBA;
        rgb.depth = 16;
        rgb.rowBytes = width.checked_mul(8).ok_or("AVIF row too wide")?;
        rgb.pixels = rgba16.as_ptr() as *mut u8;
        check(ffi::avifImageRGBToYUV(image.as_ptr(), &rgb)).map_err(|e| e.to_string())?;

        let enc_ptr =
            NonNull::new(ffi::avifEncoderCreate()).ok_or("could not allocate AVIF encoder")?;
        let encoder = guard(enc_ptr, |ptr| ffi::avifEncoderDestroy(ptr.as_ptr()));
        let enc = &mut *encoder.as_ptr();
        enc.maxThreads = threads();
        enc.speed = 6;
        enc.quality = i32::from(quality.min(100));
        enc.qualityAlpha = 100;

        check(ffi::avifEncoderAddImage(
            encoder.as_ptr(),
            image.as_ptr(),
            1,
            ffi::AVIF_ADD_IMAGE_FLAG_SINGLE,
        ))
        .map_err(|e| e.to_string())?;

        let mut data = guard(ffi::avifRWData::default(), |mut data| {
            ffi::avifRWDataFree(&mut data)
        });
        check(ffi::avifEncoderFinish(encoder.as_ptr(), &mut *data))
            .map_err(|e| e.to_string())?;
        Ok(slice::from_raw_parts(data.data, data.size).to_vec())
    }
}

pub(super) fn encode(
    animation: Animation,
    options: &OptimizeOptions,
    meta: &Meta,
) -> Result<Vec<u8>> {
    // 90 kHz represents common integer and NTSC frame rates, plus millisecond
    // delays. Round cumulative timestamps to avoid drift for other time bases.
    const TIMESCALE: u64 = 90_000;
    unsafe {
        let ptr =
            NonNull::new(ffi::avifEncoderCreate()).ok_or("could not allocate AVIF encoder")?;
        let encoder = guard(ptr, |ptr| ffi::avifEncoderDestroy(ptr.as_ptr()));
        let enc = &mut *encoder.as_ptr();
        enc.maxThreads = threads();
        enc.speed = 6;
        enc.quality = i32::from(options.quality.unwrap_or(50).min(100));
        enc.qualityAlpha = 100;
        enc.timescale = TIMESCALE;
        enc.repetitionCount = (i64::from(animation.plays) - 1).try_into()?;

        let mut elapsed = 0.0;
        let mut written = 0_u64;
        for (index, frame) in animation.resized(options).enumerate() {
            let (mut rgba, delay) = frame?;
            let ptr = NonNull::new(ffi::avifImageCreate(
                rgba.width(),
                rgba.height(),
                8,
                ffi::AVIF_PIXEL_FORMAT_YUV444,
            ))
            .ok_or("could not allocate AVIF frame")?;
            let image = guard(ptr, |ptr| ffi::avifImageDestroy(ptr.as_ptr()));
            (*image.as_ptr()).matrixCoefficients = ffi::AVIF_MATRIX_COEFFICIENTS_BT601 as _;
            if meta.icc.is_none() {
                (*image.as_ptr()).colorPrimaries = ffi::AVIF_COLOR_PRIMARIES_BT709 as _;
                (*image.as_ptr()).transferCharacteristics =
                    ffi::AVIF_TRANSFER_CHARACTERISTICS_SRGB as _;
            }
            let rgb = rgb_view(image.as_ptr(), &mut rgba)?;
            check(ffi::avifImageRGBToYUV(image.as_ptr(), &rgb))?;
            if index == 0 {
                if let Some(icc) = &meta.icc {
                    check(ffi::avifImageSetProfileICC(
                        image.as_ptr(),
                        icc.as_ptr(),
                        icc.len(),
                    ))?;
                }
                if let Some(exif) = &meta.exif {
                    check(ffi::avifImageSetMetadataExif(
                        image.as_ptr(),
                        exif.as_ptr(),
                        exif.len(),
                    ))?;
                }
            }

            let (n, d) = delay.numer_denom_ms();
            elapsed += f64::from(n) / f64::from(d) * (TIMESCALE / 1000) as f64;
            let end = (elapsed.round() as u64)
                .max(written.checked_add(1).ok_or("AVIF duration overflow")?);
            check(ffi::avifEncoderAddImage(
                encoder.as_ptr(),
                image.as_ptr(),
                end - written,
                ffi::AVIF_ADD_IMAGE_FLAG_NONE,
            ))?;
            written = end;
        }

        let mut data = guard(ffi::avifRWData::default(), |mut data| {
            ffi::avifRWDataFree(&mut data)
        });
        check(ffi::avifEncoderFinish(encoder.as_ptr(), &mut *data))?;
        Ok(slice::from_raw_parts(data.data, data.size).to_vec())
    }
}
