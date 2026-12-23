use fast_image_resize as fir;
use image::RgbaImage;
use img_parts::Bytes;
use moxcms::{ColorProfile, Layout, TransformOptions};
use rayon::prelude::*;

use crate::metadata::{Cicp, Meta};
use crate::types::ResizeOptions;

/// Decoded image pixels preserving either 8-bit or full 16-bit precision.
#[derive(Clone)]
pub enum PixelBuffer {
    Rgba8(RgbaImage),
    Rgba16 {
        width: u32,
        height: u32,
        data: Vec<u16>,
        source_bit_depth: u8,
    },
}

impl PixelBuffer {
    pub fn dimensions(&self) -> (u32, u32) {
        match self {
            Self::Rgba8(img) => img.dimensions(),
            Self::Rgba16 { width, height, .. } => (*width, *height),
        }
    }

    pub fn bit_depth(&self) -> u8 {
        match self {
            Self::Rgba8(_) => 8,
            Self::Rgba16 {
                source_bit_depth, ..
            } => *source_bit_depth,
        }
    }

    pub fn is_high_bit_depth(&self) -> bool {
        matches!(self, Self::Rgba16 { .. })
    }
}

/// Normalize an N-bit integer sample (e.g. 10-bit 0..=1023 or 12-bit 0..=4095)
/// to full 16-bit range (0..=65535) via bit replication.
pub fn sample_to_u16(val: u16, bit_depth: u8) -> u16 {
    match bit_depth {
        16 => val,
        10 => {
            let v = val & 0x03FF;
            (v << 6) | (v >> 4)
        }
        12 => {
            let v = val & 0x0FFF;
            (v << 4) | (v >> 8)
        }
        8 => (val & 0x00FF) * 257,
        d if d > 8 && d < 16 => {
            let max = ((1u32 << d) - 1) as u32;
            (((u32::from(val) & max) * 65535 + max / 2) / max) as u16
        }
        _ => val,
    }
}

/// Downscale a 16-bit sample (0..=65535) to 10-bit (0..=1023) with rounding.
pub fn u16_to_u10(val: u16) -> u16 {
    ((u32::from(val) * 1023 + 32767) / 65535) as u16
}

/// Resize either an 8-bit or 16-bit pixel buffer with Lanczos3, preserving bit depth.
pub fn resize_buffer(buf: PixelBuffer, resize: &ResizeOptions) -> Result<PixelBuffer, String> {
    Ok(resize_borrowed(&buf, resize)?.unwrap_or(buf))
}

/// None means no resize. Never copy a cached source just to feed the resizer.
pub(crate) fn resize_borrowed(
    buf: &PixelBuffer,
    resize: &ResizeOptions,
) -> Result<Option<PixelBuffer>, String> {
    let (width, height) = buf.dimensions();
    let value = resize.value.max(1);

    let (new_width, new_height) = match resize.mode.as_str() {
        "LONG_EDGE" => {
            let long = width.max(height);
            if long <= value {
                return Ok(None);
            }
            let scale = f64::from(value) / f64::from(long);
            scaled_dims(width, height, scale)
        }
        "SHORT_EDGE" => {
            let short = width.min(height);
            if short <= value {
                return Ok(None);
            }
            let scale = f64::from(value) / f64::from(short);
            scaled_dims(width, height, scale)
        }
        // SCALE: percentage
        _ => {
            let factor = f64::from(value) / 100.0;
            if (factor - 1.0).abs() < f64::EPSILON {
                return Ok(None);
            }
            scaled_dims(width, height, factor)
        }
    };

    if new_width == width && new_height == height {
        return Ok(None);
    }

    match buf {
        PixelBuffer::Rgba8(rgba) => crate::codecs::resize_ref(rgba, new_width, new_height)
            .map(|img| Some(PixelBuffer::Rgba8(img))),
        PixelBuffer::Rgba16 {
            width,
            height,
            data,
            source_bit_depth,
        } => {
            let src = fir::images::ImageRef::new(
                *width,
                *height,
                bytemuck::cast_slice(data),
                fir::PixelType::U16x4,
            )
            .map_err(|e| e.to_string())?;
            let out_len = (new_width as usize)
                .checked_mul(new_height as usize)
                .and_then(|n| n.checked_mul(4))
                .ok_or("resize dimensions overflow")?;
            let mut out_u16 = vec![0u16; out_len];
            let mut dst = fir::images::Image::from_slice_u8(
                new_width,
                new_height,
                bytemuck::cast_slice_mut(&mut out_u16),
                fir::PixelType::U16x4,
            )
            .map_err(|e| e.to_string())?;
            fir::Resizer::new()
                .resize(
                    &src,
                    &mut dst,
                    &fir::ResizeOptions::new()
                        .resize_alg(fir::ResizeAlg::Convolution(fir::FilterType::Lanczos3)),
                )
                .map_err(|e| e.to_string())?;
            Ok(Some(PixelBuffer::Rgba16 {
                width: new_width,
                height: new_height,
                data: out_u16,
                source_bit_depth: *source_bit_depth,
            }))
        }
    }
}

fn scaled_dims(width: u32, height: u32, scale: f64) -> (u32, u32) {
    (
        ((f64::from(width) * scale).round() as u32).max(1),
        ((f64::from(height) * scale).round() as u32).max(1),
    )
}

/// In-place ICC -> sRGB conversion for 8-bit RGBA via `moxcms`.
/// No-ops if the profile cannot be parsed or transformation fails.
pub fn convert_rgba8_to_srgb(rgba: &mut RgbaImage, icc: &[u8]) {
    let Ok(input) = ColorProfile::new_from_slice(icc) else {
        return;
    };
    let output = ColorProfile::new_srgb();
    let Ok(transform) = input.create_in_place_transform_8bit(
        Layout::Rgba,
        &output,
        TransformOptions::default(),
    ) else {
        return;
    };
    let _ = transform.transform(rgba.as_mut());
}

/// Convert a 16-bit RGBA buffer (potentially HDR PQ/HLG or wide-gamut SDR)
/// to high-quality 8-bit sRGB RGBA with deterministic dithering to avoid
/// gradient banding. Returns `(rgba8, preserved_icc)`.
pub fn convert_16bit_to_srgb8(
    width: u32,
    height: u32,
    data: &[u16],
    meta: &Meta,
    target_supports_icc: bool,
) -> (RgbaImage, Option<Bytes>) {
    render_sdr(
        width,
        height,
        data,
        meta,
        target_supports_icc,
        SdrRender::default(),
    )
}

/// Only applied at the high-depth → 8-bit boundary. RAW decoding and HDR
/// previews/exports keep their original headroom, independently of this choice.
#[derive(Clone, Copy, Default)]
pub(crate) struct SdrRender {
    pub raw: bool,
    pub vivid: bool,
    pub jpeg: bool,
}

pub(crate) fn render_sdr(
    width: u32,
    height: u32,
    data: &[u16],
    meta: &Meta,
    target_supports_icc: bool,
    render: SdrRender,
) -> (RgbaImage, Option<Bytes>) {
    if let Some(cicp) = meta.cicp.filter(|c| c.is_hdr()) {
        return (hdr_16bit_to_srgb8(width, height, data, cicp, render), None);
    }

    // High-bit-depth SDR: preserve ICC when the target container supports it.
    if target_supports_icc && meta.icc.is_some() {
        return (
            dither_u16_to_u8(width, height, data, render.jpeg),
            meta.icc.clone(),
        );
    }

    // Otherwise convert ICC or non-sRGB CICP primaries in 16-bit before dithering.
    let src_profile = meta
        .icc
        .as_deref()
        .and_then(|icc| ColorProfile::new_from_slice(icc).ok())
        .or_else(|| {
            let cp = meta.cicp?.color_primaries;
            match cp {
                12 => Some(ColorProfile::new_display_p3()),
                9 => Some(ColorProfile::new_bt2020()),
                _ => None,
            }
        });

    if let Some(input) = src_profile {
        let output = ColorProfile::new_srgb();
        if let Ok(transform) = input.create_transform_16bit(
            Layout::Rgba,
            &output,
            Layout::Rgba,
            TransformOptions::default(),
        ) {
            let mut converted = vec![0u16; data.len()];
            if transform.transform(data, &mut converted).is_ok() {
                return (
                    dither_u16_to_u8(width, height, &converted, render.jpeg),
                    None,
                );
            }
        }
    }

    (dither_u16_to_u8(width, height, data, render.jpeg), None)
}

#[inline]
fn noise(x: u32, y: u32) -> f32 {
    let mut h = x
        .wrapping_mul(374_761_393)
        .wrapping_add(y.wrapping_mul(668_265_263));
    h = (h ^ (h >> 13)).wrapping_mul(1_274_126_177);
    ((h ^ (h >> 16)) >> 8) as f32 * (1.0 / 16_777_216.0) - 0.5
}

/// Stratified stochastic rounding. Every 2x2 cell covers all four quarters
/// of an LSB. Share the threshold across RGB to keep neutral ramps neutral.
#[inline]
fn dither(x: u32, y: u32, jpeg: bool) -> f32 {
    let phase = ((noise(x / 2, y / 2) + 0.5) * 4.0) as u32;
    let quadrant = (x & 1) | ((y & 1) << 1);
    let fine = ((quadrant ^ phase) as f32 - 1.5 + noise(x, y)) * 0.25;
    if !jpeg {
        return fine;
    }
    // JPEG often quantizes away pixel-scale noise. A second, smoothly
    // interpolated component carries fractional levels across DCT blocks.
    let (i, j) = (x / 8, y / 8);
    let (u, v) = ((x % 8) as f32 * 0.125, (y % 8) as f32 * 0.125);
    let row = |k| noise(i, k) * (1.0 - u) + noise(i + 1, k) * u;
    fine + 1.5 * (row(j) * (1.0 - v) + row(j + 1) * v)
}

#[inline]
fn quantize(value: f32, d: f32) -> u8 {
    // Protect exact black/white, including nominal white after sRGB OETF.
    let weight = (value.min(1.0 - value) * 255.0).clamp(0.0, 1.0);
    (value * 255.0 + d * weight).round() as u8
}

fn dither_u16_to_u8(width: u32, height: u32, data: &[u16], jpeg: bool) -> RgbaImage {
    let row_len = (width as usize) * 4;
    let mut out = vec![0u8; row_len * (height as usize)];
    out.par_chunks_exact_mut(row_len)
        .zip(data.par_chunks_exact(row_len))
        .with_min_len((4096 / width.max(1) as usize).max(1))
        .enumerate()
        .for_each(|(y, (out_row, src_row))| {
            let y_u32 = y as u32;
            for x in 0..width {
                let idx = (x as usize) * 4;
                let d = dither(x, y_u32, jpeg);
                for c in 0..3 {
                    out_row[idx + c] = quantize(f32::from(src_row[idx + c]) / 65535.0, d);
                }
                out_row[idx + 3] = ((u32::from(src_row[idx + 3]) * 255 + 32767) / 65535) as u8;
            }
        });
    RgbaImage::from_raw(width, height, out).expect("valid RGBA8 buffer")
}

/// SMPTE ST.2084 (PQ) EOTF returning normalized luminance relative to 10,000 nits.
#[inline]
fn pq_eotf(n: f32) -> f32 {
    const M1: f32 = 2610.0 / 16384.0;
    const M2: f32 = (2523.0 / 4096.0) * 128.0;
    const C1: f32 = 3424.0 / 4096.0;
    const C2: f32 = (2413.0 / 4096.0) * 32.0;
    const C3: f32 = (2392.0 / 4096.0) * 32.0;

    let v = n.max(0.0).powf(1.0 / M2);
    let num = (v - C1).max(0.0);
    let den = (C2 - C3 * v).max(1e-6);
    (num / den).powf(1.0 / M1)
}

/// ARIB STD-B67 (HLG) inverse OETF.
#[inline]
fn hlg_inverse_oetf(e: f32) -> f32 {
    const A: f32 = 0.178_832_77;
    const B: f32 = 1.0 - 4.0 * A;
    const C: f32 = 0.559_910_73; // 0.5 - A * ln(4 * A)

    let e = e.max(0.0);
    if e <= 0.5 {
        (e * e) / 3.0
    } else {
        (((e - C) / A).exp() + B) / 12.0
    }
}

/// sRGB OETF mapping linear [0, 1] -> display-encoded sRGB [0, 1].
#[inline]
fn srgb_oetf(x: f32) -> f32 {
    let x = x.clamp(0.0, 1.0);
    if x <= 0.003_130_8 {
        x * 12.92
    } else {
        1.055 * x.powf(1.0 / 2.4) - 0.055
    }
}

/// Convert linear RGB from source primaries (BT.2020 `cp=9`, Display P3 `cp=12`) to linear sRGB.
#[inline]
fn gamut_to_srgb(r: f32, g: f32, b: f32, color_primaries: u8) -> [f32; 3] {
    match color_primaries {
        // BT.2020 -> linear sRGB (Rec. 709)
        9 => [
            1.660_491 * r - 0.587_641 * g - 0.072_850 * b,
            -0.124_550 * r + 1.132_900 * g - 0.008_349 * b,
            -0.018_151 * r - 0.100_579 * g + 1.118_730 * b,
        ],
        // Display P3 -> linear sRGB
        12 => [
            1.224_940 * r - 0.224_940 * g,
            -0.042_057 * r + 1.042_057 * g,
            -0.019_638 * r - 0.078_636 * g + 1.098_274 * b,
        ],
        _ => [r, g, b],
    }
}

impl SdrRender {
    const KNEE: f32 = 0.65;

    // Core Image EDR is already display-rendered. Give it a faster approach
    // to paper white than PQ/HLG masters, which can have much higher peaks.
    #[inline]
    fn shoulder(self, x: f32) -> f32 {
        let knee = Self::KNEE;
        if x <= knee {
            return x;
        }
        let inv = (1.0 - knee) / (x - knee);
        // Reciprocal form stays monotonic even near the asymptote.
        let denom = if self.raw {
            (1.0 + inv * inv).sqrt()
        } else {
            1.0 + inv
        };
        knee + (1.0 - knee) / denom
    }

    #[inline]
    fn tone_map(self, mut rgb: [f32; 3]) -> [f32; 3] {
        let [r, g, b] = rgb;
        let y = 0.2126 * r + 0.7152 * g + 0.0722 * b;
        if y <= 0.0 {
            return [0.0; 3];
        }
        // Move negative wide-gamut components toward neutral at constant Y.
        let min = r.min(g).min(b);
        if min < 0.0 {
            let scale = y / (y - min);
            rgb = rgb.map(|c| (y + (c - y) * scale).max(0.0));
        }
        let peak = rgb[0].max(rgb[1]).max(rgb[2]);
        if peak <= Self::KNEE {
            return rgb;
        }
        // A pure primary should stay saturated. As neutral light is added,
        // blend from a hue-preserving peak scale into a film-like shoulder.
        let white = (min / 0.35).clamp(0.0, 1.0);
        let blend = white * white * (3.0 - 2.0 * white);
        let scale = self.shoulder(peak) / peak;
        let t = (y - 0.75).max(0.0);
        let strength = if self.vivid { 0.06 } else { 0.28 };
        let fade = strength * t * t / (1.0 + t * t);
        rgb.map(|c| {
            let film = self.shoulder(c + (y - c) * fade);
            let scaled = c * scale;
            scaled + (film - scaled) * blend
        })
    }
}

fn hdr_16bit_to_srgb8(
    width: u32,
    height: u32,
    data: &[u16],
    cicp: Cicp,
    render: SdrRender,
) -> RgbaImage {
    // BT.2408 SDR reference diffuse white = 203 nits.
    const PQ_SCALE: f32 = 10_000.0 / 203.0;
    // HLG nominal 1000-nit peak display: diffuse white (75% HLG) scales to ~1.0.
    const HLG_PEAK_SCALE: f32 = 1000.0 / 203.0;

    let row_len = (width as usize) * 4;
    let is_pq = cicp.is_pq();
    // Decode each possible sample once per transfer function instead of
    // evaluating multiple powers for each channel of a full-size RAW frame.
    use std::sync::OnceLock;
    static PQ: OnceLock<Box<[f32]>> = OnceLock::new();
    static HLG: OnceLock<Box<[f32]>> = OnceLock::new();
    let lut = if is_pq { &PQ } else { &HLG }.get_or_init(|| {
        (0..=u16::MAX)
            .map(|value| {
                let n = f32::from(value) / 65535.0;
                if is_pq {
                    pq_eotf(n) * PQ_SCALE
                } else {
                    hlg_inverse_oetf(n)
                }
            })
            .collect()
    });
    let cp = cicp.color_primaries;
    let mut out = vec![0u8; row_len * (height as usize)];

    out.par_chunks_exact_mut(row_len)
        .zip(data.par_chunks_exact(row_len))
        .enumerate()
        .for_each(|(y, (out_row, src_row))| {
            let y_u32 = y as u32;
            for x in 0..width {
                let idx = (x as usize) * 4;
                let sample = |c: usize| lut[src_row[idx + c] as usize];
                let (sr, sg, sb) = (sample(0), sample(1), sample(2));
                let (lr, lg, lb) = if is_pq {
                    (sr, sg, sb)
                } else {
                    // BT.2100 OOTF (gamma = 1.2 for 1000-nit display)
                    let ys = (0.2627 * sr + 0.6780 * sg + 0.0593 * sb).max(0.0);
                    let ootf = if ys > 0.0 {
                        ys.powf(0.2) * HLG_PEAK_SCALE
                    } else {
                        0.0
                    };
                    (sr * ootf, sg * ootf, sb * ootf)
                };

                let srgb_lin = gamut_to_srgb(lr, lg, lb, cp);
                let mapped = render.tone_map(srgb_lin);
                let d = dither(x, y_u32, render.jpeg);
                for c in 0..3 {
                    out_row[idx + c] = quantize(srgb_oetf(mapped[c]), d);
                }
                out_row[idx + 3] = ((u32::from(src_row[idx + 3]) * 255 + 32767) / 65535) as u8;
            }
        });
    RgbaImage::from_raw(width, height, out).expect("valid RGBA8 buffer")
}

/// Safely extract `colr` (`nclx`) CICP signaling from an ISO BMFF (HEIC/HEIF/AVIF) container.
pub fn parse_isobmff_nclx(bytes: &[u8]) -> Option<Cicp> {
    scan_boxes_for_nclx(bytes, 0)
}

fn contains_ascii_ignore_case(haystack: &[u8], needle: &[u8]) -> bool {
    if needle.is_empty() || haystack.len() < needle.len() {
        return false;
    }
    haystack
        .windows(needle.len())
        .any(|window| window.eq_ignore_ascii_case(needle))
}

// Walk JPEG metadata up to the first scan. A large EXIF/ICC block can put
// the actual gain-map signal well beyond the first 64 KiB.
fn jpeg_has_gain_map(bytes: &[u8]) -> bool {
    let Some(mut rest) = bytes.strip_prefix(b"\xff\xd8") else {
        return false;
    };
    while let [0xff, marker, tail @ ..] = rest {
        match *marker {
            0xff => {
                rest = &rest[1..];
                continue;
            }
            0xda | 0xd9 => break,
            0x01 | 0xd0..=0xd7 => {
                rest = tail;
                continue;
            }
            _ => {}
        }
        let [hi, lo, ..] = tail else { break };
        let len = usize::from(u16::from_be_bytes([*hi, *lo]));
        let Some(payload) = tail.get(2..len) else {
            break;
        };
        if (*marker == 0xe1
            && (contains_ascii_ignore_case(payload, b"hdrgainmap")
                || contains_ascii_ignore_case(payload, b"hdrgm:version")))
            || (*marker == 0xe2 && payload.starts_with(b"urn:iso:std:iso:ts:21496:-1\0"))
        {
            return true;
        }
        rest = &tail[len..];
    }
    false
}

fn scan_isobmff_hdr(slice: &[u8], depth: u8) -> bool {
    if depth > 6 {
        return false;
    }
    let mut pos = 0usize;
    while pos + 8 <= slice.len() {
        let size32 =
            u32::from_be_bytes([slice[pos], slice[pos + 1], slice[pos + 2], slice[pos + 3]]);
        let kind = &slice[pos + 4..pos + 8];
        let (header, box_len) = if size32 == 1 {
            if pos + 16 > slice.len() {
                break;
            }
            let Ok(size64_bytes) = slice[pos + 8..pos + 16].try_into() else {
                break;
            };
            (16usize, u64::from_be_bytes(size64_bytes) as usize)
        } else if size32 == 0 {
            (8usize, slice.len() - pos)
        } else {
            (8usize, size32 as usize)
        };
        if box_len < header || pos.saturating_add(box_len) > slice.len() {
            break;
        }
        let body = &slice[pos + header..pos + box_len];
        match kind {
            b"colr" if body.len() >= 11 && &body[0..4] == b"nclx" => {
                let tc = u16::from_be_bytes([body[6], body[7]]);
                if tc == 16 || tc == 18 {
                    return true;
                }
            }
            b"pixi" if body.len() >= 5 => {
                let n = body[4] as usize;
                if n > 0 && body.len() >= 5 + n && body[5..5 + n].iter().any(|&b| b > 8) {
                    return true;
                }
            }
            b"av1C" if body.len() >= 3 && (body[0] & 0x80) != 0 && (body[2] & 0x40) != 0 => {
                return true;
            }
            b"hvcC"
                if body.len() >= 19
                    && body[0] == 1
                    && ((body[17] & 0x07) > 0 || (body[18] & 0x07) > 0) =>
            {
                return true;
            }
            // ISO 21496-1 uses an item type inside meta/iinf/infe. The
            // FullBox version determines the width of the count and item ID.
            b"iinf" if body.len() >= 6 => {
                let start = if body[0] == 0 { 6 } else { 8 };
                if let Some(entries) = body.get(start..) {
                    if scan_isobmff_hdr(entries, depth + 1) {
                        return true;
                    }
                }
            }
            b"infe" => {
                let item_type = match body.first() {
                    Some(2) => body.get(8..12),
                    Some(3) => body.get(10..14),
                    _ => None,
                };
                if item_type == Some(b"tmap") {
                    return true;
                }
            }
            b"tmap" => return true,
            b"auxC" if body.len() > 4 && contains_ascii_ignore_case(&body[4..], b"hdrgainmap") => {
                return true;
            }
            b"meta" if body.len() > 4 => {
                if scan_isobmff_hdr(&body[4..], depth + 1) {
                    return true;
                }
            }
            b"iprp" | b"ipco" => {
                if scan_isobmff_hdr(body, depth + 1) {
                    return true;
                }
            }
            _ => {}
        }
        pos += box_len;
    }
    false
}

/// Fast header-only check for HDR, gain-map, RAW, or >8-bit image content.
pub fn probe_hdr_or_high_bit_depth(bytes: &[u8], ext: &str) -> bool {
    match ext {
        "raw" => true,
        "png" => {
            let decoder = png::Decoder::new(std::io::Cursor::new(bytes));
            let Ok(reader) = decoder.read_info() else {
                return false;
            };
            let info = reader.info();
            info.bit_depth == png::BitDepth::Sixteen
                || info
                    .coding_independent_code_points
                    .is_some_and(|c| c.transfer_function == 16 || c.transfer_function == 18)
        }
        "heic" | "avif" => scan_isobmff_hdr(bytes, 0),
        "jpg" => jpeg_has_gain_map(bytes),
        _ => false,
    }
}

fn scan_boxes_for_nclx(slice: &[u8], depth: u8) -> Option<Cicp> {
    if depth > 6 {
        return None;
    }
    let mut pos = 0usize;
    while pos + 8 <= slice.len() {
        let size32 = u32::from_be_bytes([slice[pos], slice[pos + 1], slice[pos + 2], slice[pos + 3]]);
        let kind = &slice[pos + 4..pos + 8];
        let (header, box_len) = if size32 == 1 {
            if pos + 16 > slice.len() {
                break;
            }
            let size64 = u64::from_be_bytes(slice[pos + 8..pos + 16].try_into().ok()?) as usize;
            (16usize, size64)
        } else if size32 == 0 {
            (8usize, slice.len() - pos)
        } else {
            (8usize, size32 as usize)
        };
        if box_len < header || pos.saturating_add(box_len) > slice.len() {
            break;
        }
        let body = &slice[pos + header..pos + box_len];
        match kind {
            b"colr" if body.len() >= 11 && &body[0..4] == b"nclx" => {
                let cp = u16::from_be_bytes([body[4], body[5]]);
                let tc = u16::from_be_bytes([body[6], body[7]]);
                let mc = u16::from_be_bytes([body[8], body[9]]);
                let full_range = (body[10] & 0x80) != 0;
                if cp <= 255 && tc <= 255 && mc <= 255 {
                    let cicp = Cicp {
                        color_primaries: cp as u8,
                        transfer_characteristics: tc as u8,
                        matrix_coefficients: mc as u8,
                        full_range,
                    };
                    if cicp.is_specified() {
                        return Some(cicp);
                    }
                }
            }
            b"meta" if body.len() > 4 => {
                // FullBox header: 4 bytes version+flags
                if let Some(cicp) = scan_boxes_for_nclx(&body[4..], depth + 1) {
                    return Some(cicp);
                }
            }
            b"iprp" | b"ipco" => {
                if let Some(cicp) = scan_boxes_for_nclx(body, depth + 1) {
                    return Some(cicp);
                }
            }
            _ => {}
        }
        pos += box_len;
    }
    None
}

/// Convert an IEEE 754 binary16 (half-precision float) bit pattern to `f32`.
#[inline]
pub fn f16_to_f32(bits: u16) -> f32 {
    let sign = u32::from(bits & 0x8000) << 16;
    let exp = u32::from((bits >> 10) & 0x1F);
    let mant = u32::from(bits & 0x03FF);

    let f32_bits = if exp == 0 {
        if mant == 0 {
            sign
        } else {
            // Subnormal binary16 -> normalize into binary32
            let mut e = 113u32; // 127 - 14
            let mut m = mant;
            while (m & 0x0400) == 0 {
                m <<= 1;
                e -= 1;
            }
            m &= 0x03FF;
            sign | (e << 23) | (m << 13)
        }
    } else if exp == 0x1F {
        // Infinity or NaN
        sign | 0x7F80_0000 | (mant << 13)
    } else {
        // Normal binary16
        sign | ((exp + 112) << 23) | (mant << 13)
    };

    f32::from_bits(f32_bits)
}

/// SMPTE ST.2084 (PQ) OETF mapping normalized linear luminance relative to 10,000 nits
/// into display-encoded PQ [0, 1]. Exact inverse of `pq_eotf`.
#[inline]
pub fn pq_oetf(y: f32) -> f32 {
    const M1: f32 = 2610.0 / 16384.0;
    const M2: f32 = (2523.0 / 4096.0) * 128.0;
    const C1: f32 = 3424.0 / 4096.0;
    const C2: f32 = (2413.0 / 4096.0) * 32.0;
    const C3: f32 = (2392.0 / 4096.0) * 32.0;

    let l = y.clamp(0.0, 1.0).powf(M1);
    let num = C1 + C2 * l;
    let den = 1.0 + C3 * l;
    (num / den).powf(M2).clamp(0.0, 1.0)
}

/// Convert a top-down premultiplied Extended Linear BT.2020 RGBA16F buffer (from
/// Core Image `CIRAWFilter`) into a 16-bit integer `PixelBuffer`:
/// - If HDR highlights (`peak > 1.03`) are present, encode as BT.2100 PQ
///   (anchored at BT.2408 203-nit SDR diffuse white, CICP `9/16/0/1`).
/// - Otherwise (pure SDR scene), convert linear BT.2020 -> linear Display P3 (D65),
///   apply the sRGB transfer function, and attach Display P3 CICP + ICC (`12/13/0/1`).
pub fn linear_bt2020_f16_to_rgba16(
    width: u32,
    height: u32,
    rgba_f16: &[u16],
) -> Result<(PixelBuffer, Option<Cicp>, Option<Bytes>), String> {
    let expected = (width as usize)
        .checked_mul(height as usize)
        .and_then(|n| n.checked_mul(4))
        .ok_or("RAW dimensions overflow")?;
    if rgba_f16.len() != expected {
        return Err("RAW RGBA16F buffer length mismatch".into());
    }

    let peak = rgba_f16
        .par_chunks(4 * 4096)
        .map(|chunk| {
            let mut local_peak = 0.0f32;
            for px in chunk.chunks_exact(4) {
                let a = f16_to_f32(px[3]);
                let inv_a = if a.is_finite() && a > 1e-5 && a < 1.0 {
                    1.0 / a
                } else {
                    1.0
                };
                for &c in &px[..3] {
                    let v = f16_to_f32(c) * inv_a;
                    if v.is_finite() && v > local_peak {
                        local_peak = v;
                    }
                }
            }
            local_peak
        })
        .reduce(|| 0.0f32, f32::max);

    let row_u16 = (width as usize) * 4;
    let mut data = vec![0u16; expected];
    if peak > 1.03 {
        // BT.2408 SDR reference diffuse white = 203 nits; PQ full scale = 10,000 nits.
        const SCALE: f32 = 203.0 / 10_000.0;
        data.par_chunks_exact_mut(row_u16)
            .zip(rgba_f16.par_chunks_exact(row_u16))
            .for_each(|(dst_row, src_row)| {
                for (dst, src) in dst_row.chunks_exact_mut(4).zip(src_row.chunks_exact(4)) {
                    let a_raw = f16_to_f32(src[3]);
                    let a = if a_raw.is_finite() {
                        a_raw.clamp(0.0, 1.0)
                    } else {
                        1.0
                    };
                    let inv_a = if a > 1e-5 && a < 1.0 { 1.0 / a } else { 1.0 };
                    for i in 0..3 {
                        let v = f16_to_f32(src[i]);
                        let lin = if v.is_finite() {
                            (v * inv_a).max(0.0)
                        } else {
                            0.0
                        };
                        let pq = pq_oetf(lin * SCALE);
                        dst[i] = (pq * 65535.0).round().clamp(0.0, 65535.0) as u16;
                    }
                    dst[3] = (a * 65535.0).round().clamp(0.0, 65535.0) as u16;
                }
            });
        let cicp = Cicp {
            color_primaries: 9,
            transfer_characteristics: 16,
            matrix_coefficients: 0,
            full_range: true,
        };
        Ok((
            PixelBuffer::Rgba16 {
                width,
                height,
                data,
                source_bit_depth: 16,
            },
            Some(cicp),
            None,
        ))
    } else {
        data.par_chunks_exact_mut(row_u16)
            .zip(rgba_f16.par_chunks_exact(row_u16))
            .for_each(|(dst_row, src_row)| {
                for (dst, src) in dst_row.chunks_exact_mut(4).zip(src_row.chunks_exact(4)) {
                    let a_raw = f16_to_f32(src[3]);
                    let a = if a_raw.is_finite() {
                        a_raw.clamp(0.0, 1.0)
                    } else {
                        1.0
                    };
                    let inv_a = if a > 1e-5 && a < 1.0 { 1.0 / a } else { 1.0 };
                    let r_raw = f16_to_f32(src[0]);
                    let g_raw = f16_to_f32(src[1]);
                    let b_raw = f16_to_f32(src[2]);
                    let r = if r_raw.is_finite() { (r_raw * inv_a).max(0.0) } else { 0.0 };
                    let g = if g_raw.is_finite() { (g_raw * inv_a).max(0.0) } else { 0.0 };
                    let b = if b_raw.is_finite() { (b_raw * inv_a).max(0.0) } else { 0.0 };

                    // Linear BT.2020 (D65) -> linear Display P3 (D65)
                    let pr = 1.343_578_3 * r - 0.282_179_7 * g - 0.061_398_6 * b;
                    let pg = -0.065_297_5 * r + 1.075_787_9 * g - 0.010_490_5 * b;
                    let pb = 0.002_821_8 * r - 0.019_598_5 * g + 1.016_776_7 * b;

                    dst[0] = (srgb_oetf(pr) * 65535.0).round().clamp(0.0, 65535.0) as u16;
                    dst[1] = (srgb_oetf(pg) * 65535.0).round().clamp(0.0, 65535.0) as u16;
                    dst[2] = (srgb_oetf(pb) * 65535.0).round().clamp(0.0, 65535.0) as u16;
                    dst[3] = (a * 65535.0).round().clamp(0.0, 65535.0) as u16;
                }
            });
        let cicp = Cicp {
            color_primaries: 12,
            transfer_characteristics: 13,
            matrix_coefficients: 0,
            full_range: true,
        };
        let icc = ColorProfile::new_display_p3()
            .encode()
            .ok()
            .map(Bytes::from);
        Ok((
            PixelBuffer::Rgba16 {
                width,
                height,
                data,
                source_bit_depth: 16,
            },
            Some(cicp),
            icc,
        ))
    }
}

/// Write a 16-bit PNG atomically, streaming row-by-row and choosing RGB16 when
/// fully opaque (one fewer channel per pixel). Embeds `cICP` (with
/// PNG-required RGB matrix `0`) and optional `eXIf` chunks.
pub fn write_rgba16_png(
    width: u32,
    height: u32,
    data: &[u16],
    meta: &Meta,
    path: &std::path::Path,
) -> Result<(), String> {
    use std::io::{BufWriter, Write};

    let expected = (width as usize)
        .checked_mul(height as usize)
        .and_then(|n| n.checked_mul(4))
        .ok_or("PNG dimensions overflow")?;
    if data.len() != expected {
        return Err("PNG RGBA16 buffer length mismatch".into());
    }

    let opaque = data.par_chunks_exact(4).with_min_len(4096).all(|px| px[3] == 65535);
    let temp = tempfile::NamedTempFile::new_in(crate::files::tmpdir())
        .map_err(|e| e.to_string())?;
    {
        let mut writer = BufWriter::new(temp.as_file());
        let mut encoder = png::Encoder::new(&mut writer, width, height);
        encoder.set_color(if opaque {
            png::ColorType::Rgb
        } else {
            png::ColorType::Rgba
        });
        encoder.set_depth(png::BitDepth::Sixteen);
        encoder.set_compression(png::Compression::Fast);
        encoder.set_filter(png::Filter::Sub);
        let mut png_writer = encoder.write_header().map_err(|e| e.to_string())?;
        if let Some(c) = meta.cicp {
            // PNG 3rd edition requires matrix_coefficients = 0 (RGB identity) for cICP.
            png_writer
                .write_chunk(
                    png::chunk::cICP,
                    &[
                        c.color_primaries,
                        c.transfer_characteristics,
                        0,
                        u8::from(c.full_range),
                    ],
                )
                .map_err(|e| e.to_string())?;
        }
        if let Some(exif) = &meta.exif {
            png_writer
                .write_chunk(png::chunk::eXIf, exif)
                .map_err(|e| e.to_string())?;
        }

        let src_row_u16 = (width as usize) * 4;
        let channels = if opaque { 3 } else { 4 };
        let mut row_buf = vec![0u8; (width as usize) * channels * 2];
        {
            let mut stream = png_writer.stream_writer().map_err(|e| e.to_string())?;
            for src_row in data.chunks_exact(src_row_u16) {
                let mut di = 0usize;
                if opaque {
                    for px in src_row.chunks_exact(4) {
                        row_buf[di..di + 2].copy_from_slice(&px[0].to_be_bytes());
                        row_buf[di + 2..di + 4].copy_from_slice(&px[1].to_be_bytes());
                        row_buf[di + 4..di + 6].copy_from_slice(&px[2].to_be_bytes());
                        di += 6;
                    }
                } else {
                    for &sample in src_row {
                        row_buf[di..di + 2].copy_from_slice(&sample.to_be_bytes());
                        di += 2;
                    }
                }
                stream.write_all(&row_buf).map_err(|e| e.to_string())?;
            }
            stream.finish().map_err(|e| e.to_string())?;
        }
        png_writer.finish().map_err(|e| e.to_string())?;
        writer.flush().map_err(|e| e.to_string())?;
    }
    temp.persist(path).map_err(|e| e.to_string())?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::{f16_to_f32, pq_eotf, pq_oetf};

    #[test]
    fn warm_raw_highlights_fade_to_white_without_a_yellow_ring() {
        let natural = super::SdrRender {
            raw: true,
            ..Default::default()
        };
        let vivid = super::SdrRender {
            vivid: true,
            ..natural
        };
        // Scene-linear samples progressing toward the centre of a sunset.
        // Blue initially falls even as luminance rises.
        let mut last = 0.0;
        for rgb in [
            [1.55, 0.92, 0.47],
            [2.29, 1.19, 0.55],
            [2.90, 1.86, 0.50],
            [3.10, 2.31, 0.66],
            [3.08, 2.41, 0.83],
            [2.96; 3],
        ] {
            let [r, g, b] = natural.tone_map(rgb);
            assert!(r >= g && g >= b && b > last, "{rgb:?} → {r} {g} {b}");
            last = b;
        }
        let ring = [2.90, 1.86, 0.50];
        assert!(natural.tone_map(ring)[2] > 0.65);
        assert!(vivid.tone_map(ring)[2] < natural.tone_map(ring)[2]);
        assert!(last > 0.99);
    }

    #[test]
    fn shoulder_preserves_neutrals_midtones_and_saturated_lights() {
        for raw in [true, false] {
            let render = super::SdrRender {
                raw,
                ..Default::default()
            };
            let skin = [0.45, 0.27, 0.18];
            assert_eq!(render.tone_map(skin), skin);
            let mut last = 0.0;
            for i in 0..=5000 {
                let [r, g, b] = render.tone_map([i as f32 * 0.01; 3]);
                assert!(
                    (last..=1.0).contains(&r) && r == g && g == b,
                    "{raw} {i} {r} {last}"
                );
                last = r;
            }
            let red = render.tone_map([4.0, 0.0, 0.0]);
            assert!(red[0] > 0.95 && red[1] == 0.0 && red[2] == 0.0);
            let outside = render.tone_map([-0.1, 0.45, 0.16]);
            assert!(outside.iter().all(|v| (0.0..=1.0).contains(v)));
            assert!(outside[1] > outside[2] && outside[2] > outside[0]);
        }
    }

    #[test]
    fn pq_and_hlg_preserve_alpha_and_neutrality() {
        for transfer in [16, 18] {
            let cicp = super::Cicp {
                color_primaries: 9,
                transfer_characteristics: transfer,
                matrix_coefficients: 0,
                full_range: true,
            };
            let pixel = [
                0, 0, 0, 0, 40000, 40000, 40000, 32768, 65535, 65535, 65535, 65535,
            ];
            let img = super::hdr_16bit_to_srgb8(3, 1, &pixel, cicp, Default::default());
            assert_eq!(img.get_pixel(0, 0).0, [0; 4]);
            let [r, g, b, a] = img.get_pixel(1, 0).0;
            assert_eq!([r, r, 128], [g, b, a]);
            assert!(r > 100 && img.get_pixel(2, 0)[0] > r);
            assert_eq!(img.get_pixel(2, 0)[3], 255);
        }
    }

    #[test]
    fn jpeg_ramp_preserves_fractional_levels_after_compression() {
        const W: u32 = 1024;
        const H: u32 = 128;
        let target = |x: u32| 155.0 + x as f32 / 64.0;
        let mut data = Vec::new();
        for _ in 0..H {
            for x in 0..W {
                let v = (target(x) * 257.0).round() as u16;
                data.extend_from_slice(&[v, v, v, 65535]);
            }
        }
        let img = super::dither_u16_to_u8(W, H, &data, true);
        assert_eq!(img, super::dither_u16_to_u8(W, H, &data, true));
        let jpg = crate::codecs::encode_jpeg_photo(&img, 85, true, true).unwrap();
        let decoded = image::load_from_memory(&jpg).unwrap().to_rgb8();
        let mut err = 0.0;
        for x in 0..W {
            let sum: u32 = (0..H).map(|y| u32::from(decoded.get_pixel(x, y)[0])).sum();
            err += (sum as f32 / H as f32 - target(x)).abs();
        }
        // Plain rounding has mean absolute error of 0.25 on this ramp.
        let mae = err / W as f32;
        assert!(mae < 0.20, "mean column error {mae}");
    }

    #[test]
    fn borrowed_resize_keeps_16_bit_samples_and_does_not_modify_source() {
        let pixel = [1025u16, 32769, 60234, u16::MAX];
        let source = super::PixelBuffer::Rgba16 {
            width: 64,
            height: 32,
            data: pixel.repeat(64 * 32),
            source_bit_depth: 16,
        };
        let resize = crate::types::ResizeOptions {
            enabled: true,
            mode: "SCALE".into(),
            value: 50,
        };
        let resized = super::resize_borrowed(&source, &resize).unwrap().unwrap();
        assert_eq!(source.dimensions(), (64, 32));
        assert_eq!(resized.dimensions(), (32, 16));
        let super::PixelBuffer::Rgba16 { data, .. } = resized else {
            panic!("lost precision")
        };
        for px in data.chunks_exact(4) {
            for (actual, expected) in px.iter().zip(pixel) {
                assert!(actual.abs_diff(expected) <= 2);
            }
        }
    }

    #[test]
    fn f16_to_f32_edge_cases() {
        assert_eq!(f16_to_f32(0x0000), 0.0);
        assert_eq!(f16_to_f32(0x3C00), 1.0);
        assert_eq!(f16_to_f32(0x4000), 2.0);
        assert_eq!(f16_to_f32(0x4400), 4.0);
        assert_eq!(f16_to_f32(0xBC00), -1.0);
        // Smallest positive subnormal: 2^-24
        assert!((f16_to_f32(0x0001) - 2.0f32.powi(-24)).abs() < 1e-12);
        assert!(f16_to_f32(0x7C00).is_infinite() && f16_to_f32(0x7C00).is_sign_positive());
        assert!(f16_to_f32(0xFC00).is_infinite() && f16_to_f32(0xFC00).is_sign_negative());
        assert!(f16_to_f32(0x7E00).is_nan());
    }

    #[test]
    fn pq_oetf_eotf_roundtrip() {
        const SCALE: f32 = 203.0 / 10_000.0;
        let pq_white = pq_oetf(1.0 * SCALE);
        assert!((pq_white - 0.580_689).abs() < 1e-3, "pq_white={pq_white}");
        assert!((pq_eotf(pq_white) / SCALE - 1.0).abs() < 1e-3);

        let pq_4x = pq_oetf(4.0 * SCALE);
        assert!(pq_4x > pq_white);
        assert!((pq_eotf(pq_4x) / SCALE - 4.0).abs() < 1e-2);
    }

    fn make_box(kind: &[u8; 4], body: &[u8]) -> Vec<u8> {
        let mut out = Vec::with_capacity(8 + body.len());
        out.extend_from_slice(&((8 + body.len()) as u32).to_be_bytes());
        out.extend_from_slice(kind);
        out.extend_from_slice(body);
        out
    }

    fn make_isobmff(prop: Vec<u8>) -> Vec<u8> {
        let ipco = make_box(b"ipco", &prop);
        let iprp = make_box(b"iprp", &ipco);
        let mut meta_body = vec![0u8; 4]; // FullBox header
        meta_body.extend_from_slice(&iprp);
        make_box(b"meta", &meta_body)
    }

    #[test]
    fn detects_iso_gain_map_on_an_eight_bit_heic_base() {
        let base = heifer::Image::new(128, 128, 8, false, [124, 97, 73, 255].repeat(128 * 128));
        let hdr = heifer::HdrImage::new(128, 128, 4., vec![2.; 128 * 128 * 3]);
        let opts = heifer::EncodeOptions::new();
        let encoded = heifer::encode_hdr(&base, &hdr, &opts).unwrap();
        assert!(heifer::read_gain_map(&encoded).unwrap().is_some());
        assert!(super::probe_hdr_or_high_bit_depth(&encoded, "heic"));
        let plain = heifer::encode(&base, &opts).unwrap();
        assert!(!super::probe_hdr_or_high_bit_depth(&plain, "heic"));
    }

    #[test]
    fn detects_wide_item_ids_without_matching_names_or_truncated_boxes() {
        let mut entry = vec![3, 0, 0, 0, 0, 1, 0, 1, 0, 0];
        let wrap = |entry: &[u8]| {
            let mut infos = vec![1, 0, 0, 0, 0, 0, 0, 1];
            infos.extend(make_box(b"infe", entry));
            let mut meta = vec![0; 4];
            meta.extend(make_box(b"iinf", &infos));
            make_box(b"meta", &meta)
        };
        entry.extend(b"av01tmap\0");
        assert!(!super::probe_hdr_or_high_bit_depth(&wrap(&entry), "avif"));
        entry[10..14].copy_from_slice(b"tmap");
        assert!(super::probe_hdr_or_high_bit_depth(&wrap(&entry), "avif"));
        assert!(!super::probe_hdr_or_high_bit_depth(
            &wrap(&entry[..13]),
            "avif"
        ));
    }

    #[test]
    fn jpeg_gain_maps_are_found_in_metadata_only() {
        let mut jpeg = b"\xff\xd8\xff\xe2\xff\xff".to_vec();
        jpeg.resize(4 + 65535, 0);
        let meta = b"urn:iso:std:iso:ts:21496:-1\0";
        jpeg.extend([0xff, 0xe2, 0, (meta.len() + 2) as u8]);
        jpeg.extend(meta);
        assert!(super::probe_hdr_or_high_bit_depth(&jpeg, "jpg"));
        assert!(!super::probe_hdr_or_high_bit_depth(
            b"\xff\xd8\xff\xdaHDRGainMap",
            "jpg"
        ));
        assert!(!super::probe_hdr_or_high_bit_depth(
            b"\xff\xd8\xff\xe1\0\x01",
            "jpg"
        ));
    }

    #[test]
    fn probe_hdr_or_high_bit_depth_detects_formats_and_boxes() {
        assert!(super::probe_hdr_or_high_bit_depth(&[], "raw"));
        assert!(!super::probe_hdr_or_high_bit_depth(&[], "pdf"));
        assert!(!super::probe_hdr_or_high_bit_depth(&[], "webp"));
        assert!(!super::probe_hdr_or_high_bit_depth(&[], "gif"));
        assert!(!super::probe_hdr_or_high_bit_depth(&[], "bmp"));

        // 8-bit PNG -> false
        let mut png8 = Vec::new();
        {
            let mut enc = png::Encoder::new(&mut png8, 2, 2);
            enc.set_color(png::ColorType::Rgba);
            enc.set_depth(png::BitDepth::Eight);
            let mut w = enc.write_header().unwrap();
            w.write_image_data(&[255u8; 16]).unwrap();
        }
        assert!(!super::probe_hdr_or_high_bit_depth(&png8, "png"));

        // 16-bit PNG -> true
        let mut png16 = Vec::new();
        {
            let mut enc = png::Encoder::new(&mut png16, 2, 2);
            enc.set_color(png::ColorType::Rgba);
            enc.set_depth(png::BitDepth::Sixteen);
            let mut w = enc.write_header().unwrap();
            w.write_image_data(&[0u8; 32]).unwrap();
        }
        assert!(super::probe_hdr_or_high_bit_depth(&png16, "png"));

        // 8-bit PNG with PQ cICP -> true
        let mut png_pq = Vec::new();
        {
            let mut enc = png::Encoder::new(&mut png_pq, 2, 2);
            enc.set_color(png::ColorType::Rgba);
            enc.set_depth(png::BitDepth::Eight);
            let mut w = enc.write_header().unwrap();
            w.write_chunk(png::chunk::cICP, &[9, 16, 0, 1]).unwrap();
            w.write_image_data(&[255u8; 16]).unwrap();
        }
        assert!(super::probe_hdr_or_high_bit_depth(&png_pq, "png"));

        // JPEG plain vs gain-map XMP
        assert!(!super::probe_hdr_or_high_bit_depth(
            b"\xff\xd8\xff\xe0plain",
            "jpg"
        ));
        assert!(super::probe_hdr_or_high_bit_depth(
            b"\xff\xd8\xff\xe1\x00\x1e<x:xmp hdrgm:Version=\"1.0\"/>",
            "jpg"
        ));

        // ISOBMFF av1C 8-bit vs 10-bit
        let av1c_8 = make_isobmff(make_box(b"av1C", &[0x81, 0x00, 0x00, 0x00]));
        let av1c_10 = make_isobmff(make_box(b"av1C", &[0x81, 0x00, 0x40, 0x00]));
        assert!(!super::probe_hdr_or_high_bit_depth(&av1c_8, "avif"));
        assert!(super::probe_hdr_or_high_bit_depth(&av1c_10, "avif"));

        // ISOBMFF hvcC 8-bit vs 10-bit
        let mut hvcc_body_8 = vec![0u8; 23];
        hvcc_body_8[0] = 1;
        let mut hvcc_body_10 = hvcc_body_8.clone();
        hvcc_body_10[17] = 2; // bitDepthLumaMinus8 = 2 (10-bit)
        assert!(!super::probe_hdr_or_high_bit_depth(
            &make_isobmff(make_box(b"hvcC", &hvcc_body_8)),
            "heic"
        ));
        assert!(super::probe_hdr_or_high_bit_depth(
            &make_isobmff(make_box(b"hvcC", &hvcc_body_10)),
            "heic"
        ));

        // ISOBMFF pixi 10-bit
        let pixi_10 = make_isobmff(make_box(b"pixi", &[0, 0, 0, 0, 3, 10, 10, 10]));
        assert!(super::probe_hdr_or_high_bit_depth(&pixi_10, "heic"));

        // ISOBMFF PQ colr(nclx)
        let pq_nclx = make_isobmff(make_box(
            b"colr",
            &[b'n', b'c', b'l', b'x', 0, 9, 0, 16, 0, 9, 0x80],
        ));
        assert!(super::probe_hdr_or_high_bit_depth(&pq_nclx, "avif"));

        // ISOBMFF Apple auxC hdrgainmap
        let mut auxc_body = vec![0u8; 4];
        auxc_body.extend_from_slice(b"urn:com:apple:photo:2020:aux:hdrgainmap\0");
        assert!(super::probe_hdr_or_high_bit_depth(
            &make_isobmff(make_box(b"auxC", &auxc_body)),
            "heic"
        ));
    }
}
