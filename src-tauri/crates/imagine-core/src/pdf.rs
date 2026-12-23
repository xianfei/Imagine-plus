use std::collections::VecDeque;
use std::sync::{Arc, Mutex, OnceLock};

use hayro::hayro_interpret::InterpreterSettings;
use hayro::hayro_syntax::Pdf;
use hayro::vello_cpu::color::palette::css::{TRANSPARENT, WHITE};
use hayro::vello_cpu::peniko::ImageAlphaType;
use hayro::{PixmapSettings, RenderCache, RenderSettings};
use image::RgbaImage;

use crate::types::ResizeOptions;

const MIN_DPI: u32 = 36;
const MAX_DPI: u32 = 600;
const MAX_SIDE: f32 = 12_000.0;
const MAX_PIXELS: f64 = 64_000_000.0;
const PDF_CACHE_CAPACITY: usize = 4;

fn pdf_cache() -> &'static Mutex<VecDeque<(String, Arc<Pdf>)>> {
    static CACHE: OnceLock<Mutex<VecDeque<(String, Arc<Pdf>)>>> = OnceLock::new();
    CACHE.get_or_init(|| Mutex::new(VecDeque::with_capacity(PDF_CACHE_CAPACITY)))
}

fn get_or_parse_pdf(source_id: &str, pdf_bytes: &[u8]) -> Result<Arc<Pdf>, String> {
    {
        let mut cache = pdf_cache().lock().unwrap_or_else(|e| e.into_inner());
        if let Some(pos) = cache.iter().position(|(k, _)| k == source_id) {
            let entry = cache.remove(pos).expect("position valid");
            let pdf = Arc::clone(&entry.1);
            cache.push_back(entry);
            return Ok(pdf);
        }
    }

    let parsed = Arc::new(Pdf::new(pdf_bytes.to_vec()).map_err(|e| format!("failed to parse PDF: {e}"))?);
    let mut cache = pdf_cache().lock().unwrap_or_else(|e| e.into_inner());
    if cache.iter().all(|(k, _)| k != source_id) {
        if cache.len() >= PDF_CACHE_CAPACITY {
            cache.pop_front();
        }
        cache.push_back((source_id.to_string(), Arc::clone(&parsed)));
    }
    Ok(parsed)
}

/// Detect a PDF file by scanning for the `%PDF-` signature in the first 1 KiB
/// (per PDF 1.7 Annex H, some generators prepend a small preamble or BOM).
pub fn is_pdf(bytes: &[u8]) -> bool {
    let limit = bytes.len().min(1024);
    bytes[..limit].windows(5).any(|w| w == b"%PDF-")
}

/// Return the number of pages in a PDF document.
pub fn page_count(bytes: &[u8]) -> Result<u32, String> {
    let pdf = Pdf::new(bytes.to_vec()).map_err(|e| format!("failed to parse PDF: {e}"))?;
    let count = pdf.pages().len();
    u32::try_from(count).map_err(|_| "PDF has too many pages".into())
}

/// Compute target scale factor for `hayro::render`, applying `dpi` and optional
/// `resize` in a single pass so vector PDFs rasterize sharply at final size.
fn compute_scale(
    page_width_pt: f32,
    page_height_pt: f32,
    dpi: u32,
    resize: Option<&ResizeOptions>,
) -> Result<(f32, f32), String> {
    if !page_width_pt.is_finite()
        || !page_height_pt.is_finite()
        || page_width_pt <= 0.0
        || page_height_pt <= 0.0
    {
        return Err("invalid PDF page dimensions".into());
    }

    let base_scale = dpi.clamp(MIN_DPI, MAX_DPI) as f32 / 72.0;
    let base_w = page_width_pt * base_scale;
    let base_h = page_height_pt * base_scale;

    let mut scale = base_scale;
    if let Some(resize) = resize.filter(|r| r.enabled) {
        let value = resize.value.max(1) as f32;
        match resize.mode.as_str() {
            "LONG_EDGE" => {
                let long = base_w.max(base_h);
                if long > value {
                    scale *= value / long;
                }
            }
            "SHORT_EDGE" => {
                let short = base_w.min(base_h);
                if short > value {
                    scale *= value / short;
                }
            }
            // SCALE: percentage of the DPI-rendered dimensions
            _ => {
                scale *= value / 100.0;
            }
        }
    }

    // Clamp to avoid OOM and stay well within vello_cpu's u16 surface limits.
    let mut out_w = (page_width_pt * scale).round().max(1.0);
    let mut out_h = (page_height_pt * scale).round().max(1.0);

    let max_dim = out_w.max(out_h);
    if max_dim > MAX_SIDE {
        let clamp = MAX_SIDE / max_dim;
        scale *= clamp;
        out_w = (page_width_pt * scale).round().max(1.0);
        out_h = (page_height_pt * scale).round().max(1.0);
    }

    let pixels = f64::from(out_w) * f64::from(out_h);
    if pixels > MAX_PIXELS {
        let clamp = (MAX_PIXELS / pixels).sqrt() as f32;
        scale *= clamp;
    }

    Ok((scale, scale))
}

/// Rasterize a single PDF page to straight (unpremultiplied) RGBA8 pixels,
/// reusing parsed `Pdf` documents across pages sharing `source_id`.
pub fn render_page_cached(
    source_id: &str,
    pdf_bytes: &[u8],
    page_index: u32,
    dpi: u32,
    white_bg: bool,
    resize: Option<&ResizeOptions>,
) -> Result<RgbaImage, String> {
    let pdf = get_or_parse_pdf(source_id, pdf_bytes)?;
    render_parsed_page(&pdf, page_index, dpi, white_bg, resize)
}

/// Rasterize a single PDF page to straight (unpremultiplied) RGBA8 pixels.
pub fn render_page(
    pdf_bytes: &[u8],
    page_index: u32,
    dpi: u32,
    white_bg: bool,
    resize: Option<&ResizeOptions>,
) -> Result<RgbaImage, String> {
    let pdf = Pdf::new(pdf_bytes.to_vec()).map_err(|e| format!("failed to parse PDF: {e}"))?;
    render_parsed_page(&pdf, page_index, dpi, white_bg, resize)
}

fn render_parsed_page(
    pdf: &Pdf,
    page_index: u32,
    dpi: u32,
    white_bg: bool,
    resize: Option<&ResizeOptions>,
) -> Result<RgbaImage, String> {
    let pages = pdf.pages();
    let page = pages
        .get(page_index as usize)
        .ok_or_else(|| format!("PDF page {} out of range ({})", page_index + 1, pages.len()))?;

    let (page_w, page_h) = page.render_dimensions();
    let (x_scale, y_scale) = compute_scale(page_w, page_h, dpi, resize)?;

    let cache = RenderCache::new();
    let interpreter_settings = InterpreterSettings::default();
    let render_settings = RenderSettings::default();
    let pixmap_settings = PixmapSettings {
        x_scale,
        y_scale,
        bg_color: if white_bg { WHITE } else { TRANSPARENT },
    };

    let pixmap = hayro::render(
        page,
        &cache,
        &interpreter_settings,
        &render_settings,
        &pixmap_settings,
    );

    let width = u32::from(pixmap.width());
    let height = u32::from(pixmap.height());
    if width == 0 || height == 0 {
        return Err("PDF render produced an empty image".into());
    }

    let mut rgba = pixmap.take_rgba8(ImageAlphaType::Alpha);
    // Ensure white background pixels are fully opaque even if alpha was unset.
    if white_bg {
        for px in rgba.chunks_exact_mut(4) {
            if px[3] < 255 {
                let a = u16::from(px[3]);
                let inv = 255 - a;
                px[0] = ((u16::from(px[0]) * a + 255 * inv) / 255) as u8;
                px[1] = ((u16::from(px[1]) * a + 255 * inv) / 255) as u8;
                px[2] = ((u16::from(px[2]) * a + 255 * inv) / 255) as u8;
                px[3] = 255;
            }
        }
    }

    RgbaImage::from_raw(width, height, rgba)
        .ok_or_else(|| "PDF render produced an invalid pixel buffer".into())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::files::{self, tmpdir};
    use crate::pipeline;
    use crate::types::{OptimizeOptions, SaveType};
    use std::fs;

    /// Build a minimal valid 2-page PDF in memory with transparent background:
    /// page 1 draws a red square in the lower-left; page 2 draws a blue square.
    fn make_two_page_pdf() -> Vec<u8> {
        let s1 = b"1 0 0 rg 0 0 50 50 re f\n";
        let s2 = b"0 0 1 rg 0 0 50 50 re f\n";

        let objects: Vec<Vec<u8>> = vec![
            b"<< /Type /Catalog /Pages 2 0 R >>".to_vec(),
            b"<< /Type /Pages /Kids [3 0 R 5 0 R] /Count 2 >>".to_vec(),
            b"<< /Type /Page /Parent 2 0 R /MediaBox [0 0 100 100] /Contents 4 0 R >>".to_vec(),
            [
                format!("<< /Length {} >>\nstream\n", s1.len()).into_bytes(),
                s1.to_vec(),
                b"endstream".to_vec(),
            ]
            .concat(),
            b"<< /Type /Page /Parent 2 0 R /MediaBox [0 0 100 100] /Contents 6 0 R >>".to_vec(),
            [
                format!("<< /Length {} >>\nstream\n", s2.len()).into_bytes(),
                s2.to_vec(),
                b"endstream".to_vec(),
            ]
            .concat(),
        ];

        let mut buf = Vec::new();
        buf.extend_from_slice(b"%PDF-1.4\n");
        let mut offsets = vec![0usize];
        for (i, body) in objects.iter().enumerate() {
            offsets.push(buf.len());
            buf.extend_from_slice(format!("{} 0 obj\n", i + 1).as_bytes());
            buf.extend_from_slice(body);
            buf.extend_from_slice(b"\nendobj\n");
        }
        let xref_pos = buf.len();
        buf.extend_from_slice(format!("xref\n0 {}\n", objects.len() + 1).as_bytes());
        buf.extend_from_slice(b"0000000000 65535 f \n");
        for offset in offsets.iter().skip(1) {
            buf.extend_from_slice(format!("{offset:010} 00000 n \n").as_bytes());
        }
        buf.extend_from_slice(
            format!(
                "trailer\n<< /Size {} /Root 1 0 R >>\nstartxref\n{xref_pos}\n%%EOF\n",
                objects.len() + 1
            )
            .as_bytes(),
        );
        buf
    }

    #[test]
    fn pdf_detection_and_page_count() {
        let pdf = make_two_page_pdf();
        assert!(is_pdf(&pdf));
        assert!(!is_pdf(b"\x89PNG\r\n\x1a\n"));
        assert_eq!(page_count(&pdf).unwrap(), 2);
    }

    #[test]
    fn pdf_render_dpi_background_and_resize() {
        let pdf = make_two_page_pdf();

        let p1_72 = render_page(&pdf, 0, 72, true, None).unwrap();
        let p1_144 = render_page(&pdf, 0, 144, true, None).unwrap();
        assert_eq!(p1_72.dimensions(), (100, 100));
        assert_eq!(p1_144.dimensions(), (200, 200));

        // Lower-left corner (y near bottom in screen space) is red on page 1.
        let red_px = p1_72.get_pixel(10, 90).0;
        assert!(red_px[0] > 230 && red_px[1] < 20 && red_px[2] < 20 && red_px[3] == 255, "got {red_px:?}");
        // Unpainted top-right corner is opaque white when white_bg = true.
        assert_eq!(p1_72.get_pixel(90, 10).0, [255, 255, 255, 255]);

        // Page 2 draws blue, and white_bg = false keeps unpainted corner transparent.
        let p2_trans = render_page(&pdf, 1, 72, false, None).unwrap();
        let blue_px = p2_trans.get_pixel(10, 90).0;
        assert!(blue_px[2] > 230 && blue_px[0] < 20 && blue_px[3] == 255, "got {blue_px:?}");
        assert_eq!(p2_trans.get_pixel(90, 10).0[3], 0);

        // Resize LONG_EDGE rasterizes directly to target size.
        let resized = render_page(
            &pdf,
            0,
            300,
            true,
            Some(&ResizeOptions {
                enabled: true,
                mode: "LONG_EDGE".into(),
                value: 150,
            }),
        )
        .unwrap();
        assert_eq!(resized.dimensions(), (150, 150));
        // Cached multi-page rendering reuses the parsed PDF document.
        let cached_p1 = render_page_cached("test-cache-doc", &pdf, 0, 72, true, None).unwrap();
        let cached_p2 = render_page_cached("test-cache-doc", &pdf, 1, 72, false, None).unwrap();
        assert_eq!(cached_p1.dimensions(), (100, 100));
        assert_eq!(cached_p2.dimensions(), (100, 100));
        assert!(cached_p1.get_pixel(10, 90)[0] > 230);
        assert!(cached_p2.get_pixel(10, 90)[2] > 230);
        assert_eq!(cached_p2.get_pixel(90, 10)[3], 0);
    }

    #[test]
    fn pdf_import_optimize_and_safe_overwrite_save() {
        let _ = fs::create_dir_all(tmpdir());
        let dir = tempfile::tempdir().unwrap();
        let pdf_path = dir.path().join("report.pdf");
        let pdf_bytes = make_two_page_pdf();
        fs::write(&pdf_path, &pdf_bytes).unwrap();

        let imported = files::save_files_tmp(std::slice::from_ref(&pdf_path));
        assert_eq!(imported.len(), 2);
        assert_eq!(imported[0].ext, "pdf");
        assert_eq!(imported[0].page_index, Some(0));
        assert_eq!(imported[1].page_index, Some(1));
        assert_eq!(imported[0].page_count, Some(2));
        assert_eq!(imported[0].source_id, imported[1].source_id);
        assert!(imported[0].size > 0);
        assert!(imported[0].original_name.ends_with("report_p01.pdf"));
        assert!(imported[1].original_name.ends_with("report_p02.pdf"));

        let mut outputs = Vec::new();
        for img in &imported {
            let out = pipeline::optimize(
                img,
                &OptimizeOptions {
                    export_ext: Some("png".into()),
                    color: Some(128),
                    pdf_dpi: Some(72),
                    pdf_white_bg: Some(true),
                    ..Default::default()
                },
            )
            .unwrap();
            assert_eq!(out.ext, "png");
            assert!(out.size > 0);
            assert!(out.source_preview_url.is_some());
            outputs.push(out);
        }

        // SaveType::Over must write report_p01.png & report_p02.png without touching report.pdf.
        let saved = files::save_files(&outputs, SaveType::Over, None);
        assert_eq!(saved.len(), 2);
        assert_eq!(fs::read(&pdf_path).unwrap(), pdf_bytes);
        assert!(dir.path().join("report_p01.png").is_file());
        assert!(dir.path().join("report_p02.png").is_file());
    }
}
