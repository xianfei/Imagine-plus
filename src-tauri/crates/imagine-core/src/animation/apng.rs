use std::io::Cursor;

use image::{Delay, Frame, Pixel, Rgba, RgbaImage};
use rgb::FromSlice;

use super::{Animation, Result};
use crate::{metadata::Meta, types::OptimizeOptions};

pub(super) fn open(bytes: &[u8]) -> Result<Option<Animation<'_>>> {
    let mut decoder = png::Decoder::new(Cursor::new(bytes));
    decoder.set_transformations(
        png::Transformations::normalize_to_color8() | png::Transformations::ALPHA,
    );
    let mut reader = decoder.read_info()?;
    let info = reader.info();
    let Some(animation) = info.animation_control else {
        return Ok(None);
    };
    let (width, height) = info.size();
    let interlaced = info.interlaced;
    let mut limits = image::Limits::default();
    limits.reserve_buffer(width, height, image::ColorType::Rgba8)?;
    limits.reserve_buffer(width, height, image::ColorType::Rgba8)?;
    let buffer_size = reader
        .output_buffer_size()
        .ok_or("invalid APNG canvas size")?;
    limits.reserve_usize(buffer_size)?;
    let mut raw = vec![0; buffer_size];
    if info.frame_control.is_none() {
        // The default PNG image can be a poster outside the animation.
        reader.next_frame(&mut raw)?;
    }
    let mut canvas = RgbaImage::new(width, height);
    let frames = (0..animation.num_frames).map(move |_| -> Result<Frame> {
        let output = reader.next_frame(&mut raw)?;
        let fc = reader
            .info()
            .frame_control
            .ok_or("missing APNG frame control")?;
        let channels = output.color_type.samples();
        // Adam7 expands each pass with the canvas stride, even for subframes.
        let stride = if interlaced {
            width as usize * channels
        } else {
            output.line_size
        };
        let mut display = canvas.clone();
        for y in 0..fc.height {
            let start = y as usize * stride;
            let row = &raw[start..start + output.line_size];
            for (x, sample) in row.chunks_exact(channels).enumerate() {
                let pixel = match sample {
                    &[r, g, b, a] => Rgba([r, g, b, a]),
                    &[l, a] => Rgba([l, l, l, a]),
                    _ => return Err("invalid expanded APNG color type".into()),
                };
                let dest = display.get_pixel_mut(fc.x_offset + x as u32, fc.y_offset + y);
                match fc.blend_op {
                    png::BlendOp::Source => *dest = pixel,
                    png::BlendOp::Over => dest.blend(&pixel),
                }
            }
        }
        // Keep the displayed frame separate from the starting canvas for the next frame.
        match fc.dispose_op {
            png::DisposeOp::Previous => {}
            png::DisposeOp::None => canvas.clone_from(&display),
            png::DisposeOp::Background => {
                canvas.clone_from(&display);
                for y in fc.y_offset..fc.y_offset + fc.height {
                    for x in fc.x_offset..fc.x_offset + fc.width {
                        canvas.put_pixel(x, y, Rgba([0; 4]));
                    }
                }
            }
        }
        let den = if fc.delay_den == 0 { 100 } else { fc.delay_den };
        let delay = Delay::from_numer_denom_ms(u32::from(fc.delay_num) * 1000, den.into());
        Ok(Frame::from_parts(display, 0, 0, delay))
    });
    Ok(Some(Animation {
        metadata: Default::default(),
        frames: Box::new(frames),
        plays: animation.num_plays,
        multiple_frames: animation.num_frames > 1,
    }))
}

pub(super) fn encode(
    animation: Animation,
    options: &OptimizeOptions,
    bytes: &[u8],
    input: &str,
    meta: &Meta,
) -> Result<Vec<u8>> {
    let plays = animation.plays;
    let mut attr = imagequant::new();
    attr.set_max_colors(options.color.unwrap_or(256).clamp(2, 256))?;
    let mut histogram = imagequant::Histogram::new(&attr);
    let mut has_transparent = false;
    let mut count = 0u32;
    let mut dimensions = (0, 0);

    // APNG has one palette for the whole file. Build it across all frames,
    // then decode again for remapping so memory is independent of frame count.
    for frame in animation.resized(options) {
        let (rgba, _) = frame?;
        has_transparent = has_transparent || rgba.pixels().any(|p| p[3] == 0);
        dimensions = rgba.dimensions();
        let mut image = attr.new_image_borrowed(
            rgba.as_raw().as_rgba(),
            dimensions.0 as usize,
            dimensions.1 as usize,
            0.0,
        )?;
        histogram.add_image(&attr, &mut image)?;
        count = count.checked_add(1).ok_or("too many APNG frames")?;
    }

    if has_transparent {
        histogram.add_fixed_color(imagequant::RGBA::new(0, 0, 0, 0), 0.0)?;
    }
    let mut result = histogram.quantize(&attr)?;
    result.set_dithering_level(1.0)?;
    let palette = result.palette();
    let mut out = Vec::new();
    let mut encoder = png::Encoder::new(&mut out, dimensions.0, dimensions.1);
    encoder.set_color(png::ColorType::Indexed);
    encoder.set_depth(png::BitDepth::Eight);
    encoder.set_palette(
        palette
            .iter()
            .flat_map(|p| [p.r, p.g, p.b])
            .collect::<Vec<_>>(),
    );
    if palette.iter().any(|p| p.a != 255) {
        encoder.set_trns(palette.iter().map(|p| p.a).collect::<Vec<_>>());
    }
    encoder.set_compression(png::Compression::High);
    encoder.set_animated(count, plays)?;
    let mut writer = encoder.write_header()?;
    let mut previous = Vec::new();
    for frame in Animation::open(bytes, input)?
        .ok_or("missing animation")?
        .resized(options)
    {
        let (rgba, delay) = frame?;
        let mut image = attr.new_image_borrowed(
            rgba.as_raw().as_rgba(),
            dimensions.0 as usize,
            dimensions.1 as usize,
            0.0,
        )?;
        let (_, indices) = result.remapped(&mut image)?;
        let (num, den) = png_delay(delay);
        writer.set_frame_delay(num, den)?;
        if previous.is_empty() {
            writer.write_image_data(&indices)?;
        } else {
            write_changed_region(&mut writer, dimensions.0 as usize, &indices, &previous)?;
        }
        previous = indices;
    }
    writer.finish()?;
    Ok(crate::metadata::embed(out, meta))
}

// Full-canvas replacement frames are expensive for animations where only a
// small area moves. Compare indices after dithering, in the shared palette.
fn write_changed_region(
    writer: &mut png::Writer<&mut Vec<u8>>,
    width: usize,
    indices: &[u8],
    previous: &[u8],
) -> Result<()> {
    let (mut left, mut top) = (width, indices.len() / width);
    let (mut right, mut bottom) = (0, 0);
    for (y, (row, old)) in indices
        .chunks_exact(width)
        .zip(previous.chunks_exact(width))
        .enumerate()
    {
        if let Some(start) = row.iter().zip(old).position(|(a, b)| a != b) {
            left = left.min(start);
            right = right.max(row.iter().zip(old).rposition(|(a, b)| a != b).unwrap() + 1);
            top = top.min(y);
            bottom = y + 1;
        }
    }
    // Identical frames still have an independent delay.
    if bottom == 0 {
        (left, top, right, bottom) = (0, 0, 1, 1);
    }
    writer.reset_frame_position()?;
    writer.set_frame_dimension((right - left) as u32, (bottom - top) as u32)?;
    writer.set_frame_position(left as u32, top as u32)?;
    let region: Vec<u8> = indices[top * width..bottom * width]
        .chunks_exact(width)
        .flat_map(|row| row[left..right].iter().copied())
        .collect();
    writer.write_image_data(&region)?;
    Ok(())
}

// APNG stores a rational number of seconds in two 16-bit fields.
fn png_delay(delay: Delay) -> (u16, u16) {
    let (num, den) = delay.numer_denom_ms();
    let (num, den) = (u64::from(num), u64::from(den) * 1000);
    let (mut a, mut b) = (num, den);
    while b != 0 {
        (a, b) = (b, a % b);
    }
    if let (Ok(n), Ok(d)) = (u16::try_from(num / a), u16::try_from(den / a)) {
        return (n, d);
    }
    // Long WebP durations may need a coarser tick than one millisecond.
    let seconds = num as f64 / den as f64;
    let d = (f64::from(u16::MAX) / seconds)
        .floor()
        .clamp(1.0, f64::from(u16::MAX));
    ((seconds * d).round() as u16, d as u16)
}
