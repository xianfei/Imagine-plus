use std::io::Cursor;

use gif::{DisposalMethod, Encoder, Repeat};
use image::{codecs::gif::GifDecoder, AnimationDecoder, ImageDecoder, RgbaImage};

use super::{Animation, Result};
use crate::{codecs, types::OptimizeOptions};

pub(super) fn open(bytes: &[u8]) -> Result<Option<Animation<'_>>> {
    // Check actual frame headers. Many GIFs are single-frame still images.
    let mut probe = gif::DecodeOptions::new();
    probe.skip_frame_decoding(true);
    let mut headers = probe.read_info(bytes)?;
    if headers.next_frame_info()?.is_none() || headers.next_frame_info()?.is_none() {
        return Ok(None);
    }
    // GIF stores additional repetitions; APNG and WebP store total plays.
    let plays = match headers.repeat() {
        Repeat::Infinite => 0,
        Repeat::Finite(n) => u32::from(n) + 1,
    };
    let mut decoder = GifDecoder::new(Cursor::new(bytes))?;
    decoder.set_limits(image::Limits::default())?;
    Ok(Some(Animation {
        metadata: Default::default(),
        frames: Box::new(decoder.into_frames().map(|f| Ok(f?))),
        plays,
        multiple_frames: true,
    }))
}

fn indexed_frame(mut rgba: RgbaImage, colors: u32, animated: bool) -> Result<gif::Frame<'static>> {
    let (w, h) = (u16::try_from(rgba.width())?, u16::try_from(rgba.height())?);
    let mut has_transparent = false;
    for p in rgba.pixels_mut() {
        if p[3] < 128 {
            has_transparent = true;
            p.0 = [0; 4];
        } else {
            p[3] = 255;
        }
    }
    // Reserve index zero for transparency across local palettes. In particular an
    // opaque frame must still dispose to transparency before the next frame.
    let limit = if animated && !has_transparent {
        colors.min(255)
    } else {
        colors
    };
    let (mut palette, mut indices) = codecs::quantize(&rgba, limit, has_transparent)?;
    let transparent = if let Some(index) = palette.iter().position(|p| p.a < 128) {
        palette.swap(0, index);
        for (i, p) in indices.iter_mut().zip(rgba.pixels()) {
            if p[3] == 0 || *i == index as u8 {
                *i = 0;
            } else if *i == 0 {
                *i = index as u8;
            }
        }
        Some(0)
    } else if animated {
        palette.insert(0, imagequant::RGBA::new(0, 0, 0, 0));
        for i in &mut indices {
            *i += 1;
        }
        Some(0)
    } else {
        None
    };
    let mut rgb: Vec<u8> = palette.iter().flat_map(|p| [p.r, p.g, p.b]).collect();
    // The GIF table must contain at least two colors.
    if rgb.len() == 3 {
        rgb.extend_from_slice(&[0; 3]);
    }
    let mut frame = gif::Frame::from_palette_pixels(w, h, indices, rgb, transparent);
    frame.dispose = DisposalMethod::Background;
    Ok(frame)
}

pub(crate) fn encode_still(rgba: RgbaImage, colors: u32) -> Result<Vec<u8>> {
    let frame = indexed_frame(rgba, colors, false)?;
    let mut encoder = Encoder::new(Vec::new(), frame.width, frame.height, &[])?;
    encoder.write_frame(&frame)?;
    Ok(encoder.into_inner()?)
}

pub(super) fn encode(animation: Animation, options: &OptimizeOptions) -> Result<Vec<u8>> {
    let plays = animation.plays;
    let mut frames = animation.resized(options);
    let first = frames.next().ok_or("empty animation")??;
    let mut encoder = Encoder::new(
        Vec::new(),
        first.0.width().try_into()?,
        first.0.height().try_into()?,
        &[],
    )?;
    if plays == 0 {
        encoder.set_repeat(Repeat::Infinite)?;
    } else if plays > 1 {
        encoder.set_repeat(Repeat::Finite((plays - 1).try_into()?))?;
    }
    let mut elapsed_cs = 0.0_f64;
    let mut written_cs = 0_u64;
    for frame in std::iter::once(Ok(first)).chain(frames) {
        let (rgba, delay) = frame?;
        let mut frame = indexed_frame(rgba, options.color.unwrap_or(256), true)?;
        let (n, d) = delay.numer_denom_ms();
        elapsed_cs += f64::from(n) / f64::from(d) / 10.0;
        let end = elapsed_cs.round() as u64;
        let mut remaining = end - written_cs;
        // Long holds exceed GIF's 16-bit centisecond delay; repeat the same pixels.
        loop {
            frame.delay = remaining.min(u64::from(u16::MAX)) as u16;
            encoder.write_frame(&frame)?;
            remaining -= u64::from(frame.delay);
            if remaining == 0 {
                break;
            }
        }
        written_cs = end;
    }
    Ok(encoder.into_inner()?)
}
