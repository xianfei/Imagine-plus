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

pub fn optimize(
    image: &ImageFile,
    output: &str,
    options: &OptimizeOptions,
    path: &std::path::Path,
) -> Permit {
    let input = image.ext.as_str();
    let high_depth = matches!(input, "heic" | "raw" | "avif" | "png");
    let heavy = matches!(output, "heic" | "avif") || input == "raw";
    // Conservative fallback for formats without a cheap header probe. A PDF's
    // ImageFile.size is per-page, not the full document length.
    let pixels = match input {
        "raw" => 48_000_000,
        "heic" | "avif" => 24_000_000,
        "pdf" if output == "thumbnail" => 640 * 640,
        "pdf" => 64_000_000,
        _ => image::image_dimensions(path)
            .map_or(16_000_000, |(w, h)| (w as usize).saturating_mul(h as usize)),
    };
    let mut bytes = pixels.saturating_mul(if high_depth { 24 } else { 12 });
    if heavy || image.poster_url.is_some() {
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
    let cpu = if heavy || input == "avif" {
        codec_threads()
    } else if input == "pdf" || pixels >= 16_000_000 {
        2
    } else {
        1
    };
    acquire(
        Cost {
            bytes: bytes.saturating_add(image.size as usize).max(16 * MIB),
            cpu,
        },
        output == "viewer",
    )
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn enforces_both_budgets_without_stalling_large_jobs() {
        let limit = Cost { bytes: 100, cpu: 4 };
        let used = Cost { bytes: 60, cpu: 1 };
        assert!(used.fits(Cost { bytes: 40, cpu: 3 }, limit));
        assert!(!used.fits(Cost { bytes: 41, cpu: 1 }, limit));
        assert!(!used.fits(Cost { bytes: 1, cpu: 4 }, limit));
        assert!(Cost::default().fits(Cost { bytes: 101, cpu: 5 }, limit));
    }
}
