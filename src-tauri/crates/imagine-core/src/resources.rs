//! Shared admission control for both the Tauri and SwiftUI entry points.
//! Estimates cover temporary decode, resize and codec buffers, not a hard RSS limit.
use std::sync::{Condvar, Mutex, OnceLock};
use std::time::{Duration, Instant};
use sysinfo::System;

use crate::types::{ImageFile, OptimizeOptions};

pub const MIB: usize = 1024 * 1024;

fn memory_budget() -> usize {
    static MEMORY: OnceLock<Mutex<(System, Option<Instant>)>> = OnceLock::new();
    let mut snapshot = MEMORY
        .get_or_init(|| Mutex::new((System::new(), None)))
        .lock()
        .unwrap_or_else(|e| e.into_inner());
    if snapshot
        .1
        .is_none_or(|t| t.elapsed() >= Duration::from_secs(1))
    {
        snapshot.0.refresh_memory();
        snapshot.1 = Some(Instant::now());
    }
    let total = snapshot.0.total_memory();
    if total == 0 {
        return 512 * MIB;
    }
    (snapshot.0.available_memory() / 2)
        .min(total / 3)
        .clamp(256 * MIB as u64, 6144 * MIB as u64) as usize
}

pub fn cache_budget() -> usize {
    (memory_budget() / 4).min(512 * MIB)
}

pub fn codec_threads() -> usize {
    cores().min(4)
}

fn cores() -> usize {
    static CORES: OnceLock<usize> = OnceLock::new();
    *CORES.get_or_init(|| {
        std::thread::available_parallelism().map_or(1, |n| n.get().saturating_sub(1).max(1))
    })
}

#[derive(Clone, Copy, Default)]
struct Cost {
    bytes: usize,
    cpu: usize,
}

impl Cost {
    fn fits(self, next: Cost, limit: Cost) -> bool {
        // Always permit a single oversized operation to make progress.
        self.cpu == 0
            || (self.cpu + next.cpu <= limit.cpu
                && self.bytes.saturating_add(next.bytes) <= limit.bytes)
    }
}

struct State {
    used: Cost,
    waiting_viewers: usize,
}

static ACTIVE: Mutex<State> = Mutex::new(State {
    used: Cost { bytes: 0, cpu: 0 },
    waiting_viewers: 0,
});
static READY: Condvar = Condvar::new();

pub struct Permit(Cost);
impl Drop for Permit {
    fn drop(&mut self) {
        let mut active = ACTIVE.lock().unwrap_or_else(|e| e.into_inner());
        active.used.bytes -= self.0.bytes;
        active.used.cpu -= self.0.cpu;
        READY.notify_all();
    }
}

fn acquire(cost: Cost, viewer: bool) -> Permit {
    let mut active = ACTIVE.lock().unwrap_or_else(|e| e.into_inner());
    if viewer {
        active.waiting_viewers += 1;
    }
    while (!viewer && active.waiting_viewers > 0)
        || !active.used.fits(
            cost,
            Cost {
                bytes: memory_budget(),
                cpu: cores(),
            },
        )
    {
        active = READY.wait(active).unwrap_or_else(|e| e.into_inner());
    }
    if viewer {
        active.waiting_viewers -= 1;
        READY.notify_all();
    }
    active.used.bytes += cost.bytes;
    active.used.cpu += cost.cpu;
    Permit(cost)
}

pub fn import(len: u64) -> Permit {
    acquire(
        Cost {
            bytes: (len as usize).saturating_mul(2).max(8 * MIB),
            cpu: 1,
        },
        false,
    )
}

fn estimate(
    image: &ImageFile,
    output: &str,
    options: &OptimizeOptions,
    path: &std::path::Path,
) -> Cost {
    let input = image.ext.as_str();
    let high_depth = matches!(input, "heic" | "raw" | "avif" | "png");
    // Only AVIF encoding spawns multiple threads internally (rav1e / libaom).
    // heifer (HEIC), mozjpeg, libwebp, and pngquant are single-threaded.
    let heavy_encode = matches!(output, "heic" | "avif");
    // Conservative fallback for formats without a cheap header probe. A PDF's
    // ImageFile.size is per-page, not the full document length.
    let pixels = match input {
        "raw" => 40_000_000,
        "heic" | "avif" => 16_000_000,
        "pdf" if output == "thumbnail" => 640 * 640,
        "pdf" => {
            let dpi = options.pdf_dpi.unwrap_or(150).clamp(36, 600) as usize;
            let mut pdf_pixels = dpi
                .saturating_mul(dpi)
                .saturating_mul(150)
                .clamp(1_000_000, 64_000_000);
            if let Some(resize) = options
                .resize
                .as_ref()
                .filter(|r| r.enabled && r.mode == "LONG_EDGE")
            {
                let side = resize.value.max(1) as usize;
                pdf_pixels = pdf_pixels.min(side.saturating_mul(side));
            }
            pdf_pixels
        }
        _ => image::image_dimensions(path)
            .map_or(16_000_000, |(w, h)| (w as usize).saturating_mul(h as usize)),
    };
    let mut bytes = pixels.saturating_mul(if high_depth { 24 } else { 12 });
    if heavy_encode || image.poster_url.is_some() {
        bytes = bytes.saturating_add(pixels.saturating_mul(16));
    }
    if let Some(resize) = options
        .resize
        .as_ref()
        .filter(|r| r.enabled && r.mode == "SCALE" && r.value > 100)
    {
        bytes = (bytes / 10_000 + 1)
            .saturating_mul(resize.value as usize)
            .saturating_mul(resize.value as usize);
    }
    let cpu = if output == "avif" {
        codec_threads()
    } else if input == "raw" || input == "avif" || pixels >= 24_000_000 {
        2.min(cores())
    } else {
        1
    };
    Cost {
        bytes: bytes.saturating_add(image.size as usize).max(16 * MIB),
        cpu,
    }
}

pub fn optimize(
    image: &ImageFile,
    output: &str,
    options: &OptimizeOptions,
    path: &std::path::Path,
) -> Permit {
    acquire(estimate(image, output, options, path), output == "viewer")
}

#[cfg(test)]
mod tests {
    use super::*;

    fn sample_image(ext: &str) -> ImageFile {
        ImageFile {
            id: "sample".into(),
            url: String::new(),
            size: 1024,
            ext: ext.into(),
            original_name: format!("sample.{ext}"),
            source_preview_url: None,
            preview_url: None,
            poster_url: None,
            page_index: None,
            page_count: None,
            source_id: None,
            source_path: None,
            is_hdr: None,
        }
    }

    #[test]
    fn enforces_both_budgets_without_stalling_large_jobs() {
        let limit = Cost { bytes: 100, cpu: 4 };
        let used = Cost { bytes: 60, cpu: 1 };
        assert!(used.fits(Cost { bytes: 40, cpu: 3 }, limit));
        assert!(!used.fits(Cost { bytes: 41, cpu: 1 }, limit));
        assert!(!used.fits(Cost { bytes: 1, cpu: 4 }, limit));
        assert!(Cost::default().fits(Cost { bytes: 101, cpu: 5 }, limit));
    }

    #[test]
    fn estimates_match_encoder_threading_and_pdf_dpi() {
        let missing = std::path::Path::new("nonexistent-resource-test-file");
        let jpg_img = sample_image("jpg");
        let opts = OptimizeOptions::default();

        let heic_cost = estimate(&jpg_img, "heic", &opts, missing);
        assert_eq!(heic_cost.cpu, 1);

        let avif_cost = estimate(&jpg_img, "avif", &opts, missing);
        assert_eq!(avif_cost.cpu, codec_threads());

        let pdf_img = sample_image("pdf");
        let pdf_150 = estimate(
            &pdf_img,
            "png",
            &OptimizeOptions {
                pdf_dpi: Some(150),
                ..Default::default()
            },
            missing,
        );
        let pdf_600 = estimate(
            &pdf_img,
            "png",
            &OptimizeOptions {
                pdf_dpi: Some(600),
                ..Default::default()
            },
            missing,
        );
        assert_eq!(pdf_150.cpu, 1);
        assert!(pdf_150.bytes < 100 * MIB, "got {} bytes", pdf_150.bytes);
        assert!(pdf_600.bytes > pdf_150.bytes * 8);

        let raw_img = sample_image("raw");
        let raw_to_jpg = estimate(&raw_img, "jpg", &opts, missing);
        let raw_to_heic = estimate(&raw_img, "heic", &opts, missing);
        assert!(raw_to_jpg.cpu <= 2);
        assert!(raw_to_jpg.bytes < raw_to_heic.bytes);
    }
}
