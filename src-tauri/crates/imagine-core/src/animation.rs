use std::error::Error;

use image::{Delay, Frame, RgbaImage};
mod apng;
mod avif;
mod gif_codec;

use crate::{metadata::Meta, pipeline::apply_resize, types::OptimizeOptions};

type Result<T> = std::result::Result<T, Box<dyn Error>>;

pub(crate) struct Animation<'a> {
    pub(crate) metadata: Meta,
    frames: Box<dyn Iterator<Item = Result<Frame>> + 'a>,
    plays: u32,
    multiple_frames: bool,
}

impl<'a> Animation<'a> {
    pub(crate) fn open(bytes: &'a [u8], ext: &str) -> Result<Option<Self>> {
        if ext == "avif" {
            return avif::open(bytes);
        }
        if ext == "gif" {
            return gif_codec::open(bytes);
        }
        if ext == "png" {
            return apng::open(bytes);
        }
        if ext != "webp" || !webpx::ImageInfo::from_webp(bytes)?.has_animation {
            return Ok(None);
        }
        let mut decoder = webpx::AnimationDecoder::new(bytes)?;
        let plays = decoder.info().loop_count;
        let multiple_frames = decoder.info().frame_count > 1;
        let frames = (0..decoder.info().frame_count).map(move |_| -> Result<Frame> {
            let frame = decoder
                .next_frame()?
                .ok_or("missing WebP animation frame")?;
            let rgba = RgbaImage::from_raw(frame.width, frame.height, frame.data)
                .ok_or("invalid WebP frame dimensions")?;
            Ok(Frame::from_parts(
                rgba,
                0,
                0,
                Delay::from_numer_denom_ms(frame.duration_ms, 1),
            ))
        });
        Ok(Some(Self {
            metadata: Meta::default(),
            frames: Box::new(frames),
            plays,
            multiple_frames,
        }))
    }

    #[cfg(test)]
    pub(crate) fn into_test_frames(self) -> (u32, Vec<Frame>) {
        (self.plays, self.frames.collect::<Result<Vec<_>>>().unwrap())
    }

    fn resized<'b>(
        self,
        options: &'b OptimizeOptions,
    ) -> impl Iterator<Item = Result<(RgbaImage, Delay)>> + 'b
    where
        'a: 'b,
    {
        self.frames.map(move |frame| {
            let frame = frame?;
            let delay = frame.delay();
            let mut rgba = frame.into_buffer();
            if let Some(resize) = options.resize.as_ref().filter(|r| r.enabled) {
                rgba = apply_resize(rgba, resize)?;
            }
            Ok((rgba, delay))
        })
    }
}

/// A separate first-frame PNG lets every webview stop playback, including in comparison mode.
pub fn poster(bytes: &[u8], ext: &str, id: &str) -> Result<Option<String>> {
    let path = poster_path(id);
    if path.is_file() {
        return Ok(Some(path.to_string_lossy().into_owned()));
    }
    let Some(mut animation) = Animation::open(bytes, ext)? else {
        return Ok(None);
    };
    if !animation.multiple_frames {
        return Ok(None);
    }
    let first = animation.frames.next().ok_or("empty animation")??;
    let mut temp = tempfile::NamedTempFile::new_in(crate::files::tmpdir())?;
    image::DynamicImage::ImageRgba8(first.into_buffer())
        .write_to(temp.as_file_mut(), image::ImageFormat::Png)?;
    temp.persist(&path)?;
    Ok(Some(path.to_string_lossy().into_owned()))
}

pub fn poster_path(id: &str) -> std::path::PathBuf {
    crate::files::tmpdir().join(format!("{id}.poster.png"))
}

pub(super) use gif_codec::encode_still as encode_still_gif;
pub(crate) use avif::{decode_still as decode_avif_still, encode_still_10bit as encode_avif_still_10bit};

pub(crate) fn encode(
    mut animation: Animation<'_>,
    bytes: &[u8],
    input: &str,
    output: &str,
    options: &OptimizeOptions,
    meta: &Meta,
) -> Result<Vec<u8>> {
    let encoded = match output {
        "png" | "webp" | "gif" | "avif" if !options.first_frame_only.unwrap_or(false) => match output {
            "avif" => avif::encode(animation, options, meta)?,
            "gif" => gif_codec::encode(animation, options)?,
            "webp" => encode_webp(animation, options, meta)?,
            _ => apng::encode(animation, options, bytes, input, meta)?,
        },
        _ => {
            let rgba = animation
                .frames
                .next()
                .ok_or("empty animation")??
                .into_buffer();
            crate::pipeline::encode_still(rgba, output, options, meta)?
        }
    };
    Ok(encoded)
}

fn encode_webp(animation: Animation, options: &OptimizeOptions, meta: &Meta) -> Result<Vec<u8>> {
    let plays = animation.plays;
    let mut frames = animation.resized(options);
    let first = frames.next().ok_or("empty animation")??;
    let (width, height) = first.0.dimensions();
    let mut encoder = webpx::AnimationEncoder::with_options(width, height, false, plays)?;
    encoder.set_quality(f32::from(options.quality.unwrap_or(80)));
    if let Some(icc) = &meta.icc {
        encoder.set_icc_profile(icc.to_vec());
    }

    // Round cumulative time so fractional APNG delays do not accumulate drift.
    let mut elapsed_ms = 0.0_f64;
    for frame in std::iter::once(Ok(first)).chain(frames) {
        let (rgba, delay) = frame?;
        encoder.add_frame_rgba(&rgba, elapsed_ms.round() as i32)?;
        let (num, den) = delay.numer_denom_ms();
        elapsed_ms += f64::from(num) / f64::from(den);
        if elapsed_ms.round() > f64::from(i32::MAX) {
            return Err("WebP animation duration exceeds encoder limit".into());
        }
    }
    let bytes = encoder.finish(elapsed_ms.round() as i32)?;
    Ok(match &meta.exif {
        Some(exif) => webpx::embed_exif(&bytes, exif)?,
        None => bytes,
    })
}
