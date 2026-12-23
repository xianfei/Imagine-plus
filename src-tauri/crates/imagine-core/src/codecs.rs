use fast_image_resize as fir;
use image::RgbaImage;
use rgb::FromSlice;

/// SIMD Lanczos3 resize (fast_image_resize), alpha-aware.
pub fn resize(rgba: RgbaImage, new_width: u32, new_height: u32) -> Result<RgbaImage, String> {
    let (width, height) = rgba.dimensions();
    if width == new_width && height == new_height {
        return Ok(rgba);
    }

    resize_ref(&rgba, new_width, new_height)
}

pub(crate) fn resize_ref(rgba: &RgbaImage, new_width: u32, new_height: u32) -> Result<RgbaImage, String> {
    let (width, height) = rgba.dimensions();
    let src = fir::images::ImageRef::new(
        width,
        height,
        rgba.as_raw(),
        fir::PixelType::U8x4,
    )
    .map_err(|e| e.to_string())?;

    let mut dst = fir::images::Image::new(new_width, new_height, fir::PixelType::U8x4);

    fir::Resizer::new()
        .resize(
            &src,
            &mut dst,
            &fir::ResizeOptions::new()
                .resize_alg(fir::ResizeAlg::Convolution(fir::FilterType::Lanczos3)),
        )
        .map_err(|e| e.to_string())?;

    RgbaImage::from_raw(new_width, new_height, dst.into_vec())
        .ok_or_else(|| "resize produced an invalid buffer".into())
}

/// Flatten alpha over black, matching sharp's default flatten behavior.
fn to_rgb_flat(rgba: &RgbaImage) -> Vec<u8> {
    let raw = rgba.as_raw();
    let mut rgb = Vec::with_capacity((rgba.width() as usize) * (rgba.height() as usize) * 3);
    for px in raw.chunks_exact(4) {
        let [r, g, b, a] = [px[0], px[1], px[2], px[3]];
        if a == 255 {
            rgb.extend_from_slice(&[r, g, b]);
        } else {
            let a = u16::from(a);
            rgb.extend_from_slice(&[
                ((u16::from(r) * a) / 255) as u8,
                ((u16::from(g) * a) / 255) as u8,
                ((u16::from(b) * a) / 255) as u8,
            ]);
        }
    }
    rgb
}

/// MozJPEG encode — the same encoder sharp uses with `mozjpeg: true`
/// (trellis quantisation etc. are mozjpeg defaults), progressive optional.
pub fn encode_jpeg(rgba: &RgbaImage, quality: u8, progressive: bool) -> Result<Vec<u8>, String> {
    encode_jpeg_photo(rgba, quality, progressive, false)
}

pub(crate) fn encode_jpeg_photo(
    rgba: &RgbaImage,
    quality: u8,
    progressive: bool,
    reduced_depth: bool,
) -> Result<Vec<u8>, String> {
    let (width, height) = rgba.dimensions();
    let rgb = to_rgb_flat(rgba);

    std::panic::catch_unwind(move || -> Result<Vec<u8>, String> {
        let mut comp = mozjpeg::Compress::new(mozjpeg::ColorSpace::JCS_RGB);
        comp.set_size(width as usize, height as usize);
        comp.set_quality(quality as f32);
        // Reserve more precision for block averages and slow gradients,
        // while keeping the selected quality for high-frequency detail.
        if reduced_depth && quality > 60 && quality < 100 {
            let q = f32::from(quality);
            let boost = ((q - 60.0) * 0.24).min((100.0 - q) * 0.4);
            let table = mozjpeg::qtable::NRobidoux.scaled(q + boost, q);
            comp.set_luma_qtable(&table);
            comp.set_chroma_qtable(&table);
        }
        // High-depth → JPEG: retain vertical chroma at photo quality and
        // full chroma at high quality. Ordinary 8-bit recompression is unchanged.
        if reduced_depth && quality >= 85 {
            let sampling = if quality >= 93 { (1, 1) } else { (2, 1) };
            comp.set_chroma_sampling_pixel_sizes(sampling, sampling);
        }
        comp.set_optimize_coding(true);
        if progressive {
            comp.set_progressive_mode();
            comp.set_optimize_scans(true);
        }

        let mut started = comp.start_compress(Vec::new()).map_err(|e| e.to_string())?;
        started.write_scanlines(&rgb).map_err(|e| e.to_string())?;
        started.finish().map_err(|e| e.to_string())
    })
    .map_err(|_| "mozjpeg panicked".to_string())?
}

pub fn quantize(
    rgba: &RgbaImage,
    colors: u32,
    reserve_transparent: bool,
) -> Result<(Vec<imagequant::RGBA>, Vec<u8>), String> {
    let (width, height) = rgba.dimensions();
    let colors = colors.clamp(2, 256);

    let mut attr = imagequant::new();
    attr.set_max_colors(colors).map_err(|e| e.to_string())?;

    let pixels: &[imagequant::RGBA] = rgba.as_raw().as_rgba();
    let mut img = attr
        .new_image_borrowed(pixels, width as usize, height as usize, 0.0)
        .map_err(|e| e.to_string())?;

    if reserve_transparent {
        img.add_fixed_color(imagequant::RGBA::new(0, 0, 0, 0))
            .map_err(|e| e.to_string())?;
    }
    let mut result = attr.quantize(&mut img).map_err(|e| e.to_string())?;
    result.set_dithering_level(1.0).map_err(|e| e.to_string())?;

    result.remapped(&mut img).map_err(|e| e.to_string())
}

/// Palette-quantized PNG matching sharp's `colors` option, via
/// libimagequant — the same engine sharp/pngquant use, with full RGBA
/// palette + Floyd-Steinberg dithering support (GPL-3.0-or-later).
/// Note: interlaced/progressive PNG output is not supported by the
/// png crate encoder; the option is ignored (divergence from sharp).
pub fn encode_png(rgba: &RgbaImage, colors: u32) -> Result<Vec<u8>, String> {
    let (width, height) = rgba.dimensions();
    let (palette, indices) = quantize(rgba, colors, false)?;
    let palette_flat: Vec<u8> = palette.iter().flat_map(|c| [c.r, c.g, c.b]).collect();
    let has_alpha = palette.iter().any(|c| c.a != 255);
    let trns: Vec<u8> = palette.iter().map(|c| c.a).collect();

    let mut out = Vec::new();
    {
        let mut encoder = png::Encoder::new(&mut out, width, height);
        encoder.set_color(png::ColorType::Indexed);
        encoder.set_depth(png::BitDepth::Eight);
        encoder.set_palette(palette_flat);
        if has_alpha {
            encoder.set_trns(trns);
        }
        encoder.set_compression(png::Compression::High);

        let mut writer = encoder.write_header().map_err(|e| e.to_string())?;
        writer
            .write_image_data(&indices)
            .map_err(|e| e.to_string())?;
    }

    Ok(out)
}

/// Lossy WebP via libwebp (statically linked).
pub fn encode_webp(rgba: &RgbaImage, quality: u8) -> Result<Vec<u8>, String> {
    webpx::EncoderConfig::new()
        .quality(f32::from(quality))
        .encode_rgba(rgba, rgba.width(), rgba.height(), webpx::Unstoppable)
        .map_err(|e| e.to_string())
}

/// AVIF via ravif/rav1e (pure Rust, internally rayon-threaded).
/// EXIF can be embedded directly; ICC is not supported by ravif.
pub fn encode_avif(
    rgba: &RgbaImage,
    quality: u8,
    exif: Option<&[u8]>,
) -> Result<Vec<u8>, String> {
    let (width, height) = rgba.dimensions();

    let mut encoder = ravif::Encoder::new()
        .with_num_threads(Some(crate::resources::codec_threads()))
        .with_quality(quality as f32)
        .with_speed(4)
        .with_bit_depth(ravif::BitDepth::Eight);

    if let Some(exif) = exif {
        encoder = encoder.with_exif(exif.to_vec());
    }

    let img = ravif::Img::new(
        rgba.as_raw().as_rgba(),
        width as usize,
        height as usize,
    );

    encoder
        .encode_rgba(img)
        .map(|encoded| encoded.avif_file)
        .map_err(|e| e.to_string())
}
