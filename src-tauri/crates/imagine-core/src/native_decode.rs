use std::path::Path;

use crate::color::{self, PixelBuffer};
use crate::metadata::Meta;

#[cfg_attr(not(target_os = "macos"), allow(dead_code))]
#[repr(C)]
struct ImagineMacRawDecodeResult {
    width: u32,
    height: u32,
    rgba_f16: *mut u16,
    rgba_f16_len: usize,
    exif_jpeg: *mut u8,
    exif_jpeg_len: usize,
    error_msg: *mut std::ffi::c_char,
}

impl Default for ImagineMacRawDecodeResult {
    fn default() -> Self {
        Self {
            width: 0,
            height: 0,
            rgba_f16: std::ptr::null_mut(),
            rgba_f16_len: 0,
            exif_jpeg: std::ptr::null_mut(),
            exif_jpeg_len: 0,
            error_msg: std::ptr::null_mut(),
        }
    }
}

/// Unpack a raw FFI decode result while guaranteeing cleanup via `free_fn`.
/// Compiled on all platforms so the `scopeguard` and pointer conversions are
/// type-checked and unit-tested outside macOS as well.
#[cfg_attr(not(target_os = "macos"), allow(dead_code))]
fn unpack_raw_decode_result(
    status: std::ffi::c_int,
    raw_res: ImagineMacRawDecodeResult,
    free_fn: unsafe extern "C" fn(*mut ImagineMacRawDecodeResult),
) -> Result<(PixelBuffer, Meta), String> {
    let guard = scopeguard::guard(raw_res, |mut res| unsafe {
        free_fn(&mut res);
    });

    if status != 0 {
        let msg = if !guard.error_msg.is_null() {
            unsafe { std::ffi::CStr::from_ptr(guard.error_msg.cast_const()) }
                .to_string_lossy()
                .into_owned()
        } else {
            "Core Image RAW decode failed".to_string()
        };
        return Err(msg);
    }

    if guard.rgba_f16.is_null() || guard.rgba_f16_len == 0 {
        return Err("Core Image RAW decode returned an empty pixel buffer".into());
    }

    let rgba_f16 =
        unsafe { std::slice::from_raw_parts(guard.rgba_f16.cast_const(), guard.rgba_f16_len) };
    let (buf, cicp, icc) =
        color::linear_bt2020_f16_to_rgba16(guard.width, guard.height, rgba_f16)?;

    let exif = if !guard.exif_jpeg.is_null() && guard.exif_jpeg_len > 0 {
        let jpeg_bytes =
            unsafe { std::slice::from_raw_parts(guard.exif_jpeg.cast_const(), guard.exif_jpeg_len) };
        crate::metadata::extract(jpeg_bytes).exif
    } else {
        None
    };

    Ok((buf, Meta { icc, exif, cicp }))
}

#[cfg(target_os = "macos")]
extern "C" {
    fn imagine_decode_raw_macos(
        path: *const std::ffi::c_char,
        out: *mut ImagineMacRawDecodeResult,
    ) -> std::ffi::c_int;
    fn imagine_free_raw_decode_macos(res: *mut ImagineMacRawDecodeResult);
}

/// Decode a camera RAW file on macOS via Core Image `CIRAWFilter` into a 16-bit
/// `PixelBuffer` (BT.2100 PQ HDR when highlights > 1.03, otherwise Display P3 SDR)
/// plus upright EXIF metadata.
#[cfg(target_os = "macos")]
pub fn decode_raw(source: &Path) -> Result<(PixelBuffer, Meta), String> {
    let path_str = source
        .to_str()
        .ok_or_else(|| "RAW path contains non-UTF-8 characters".to_string())?;
    let c_path = std::ffi::CString::new(path_str)
        .map_err(|_| "RAW path contains interior null byte".to_string())?;

    let mut raw_res = ImagineMacRawDecodeResult::default();
    let status = unsafe { imagine_decode_raw_macos(c_path.as_ptr(), &mut raw_res) };
    unpack_raw_decode_result(status, raw_res, imagine_free_raw_decode_macos)
}

#[cfg(test)]
mod tests {
    use super::{unpack_raw_decode_result, ImagineMacRawDecodeResult};
    use std::sync::atomic::{AtomicUsize, Ordering};

    static FREE_COUNT: AtomicUsize = AtomicUsize::new(0);

    unsafe extern "C" fn mock_free(_res: *mut ImagineMacRawDecodeResult) {
        FREE_COUNT.fetch_add(1, Ordering::SeqCst);
    }

    #[test]
    fn unpack_raw_decode_result_handles_error_success_and_cleanup() {
        FREE_COUNT.store(0, Ordering::SeqCst);

        // Error path with message
        let err_msg = std::ffi::CString::new("boom").unwrap();
        let err = unpack_raw_decode_result(
            1,
            ImagineMacRawDecodeResult {
                error_msg: err_msg.as_ptr().cast_mut(),
                ..Default::default()
            },
            mock_free,
        )
        .err()
        .expect("expected error");
        assert_eq!(err, "boom");
        assert_eq!(FREE_COUNT.load(Ordering::SeqCst), 1);

        // Empty buffer error path
        let empty_err =
            unpack_raw_decode_result(0, ImagineMacRawDecodeResult::default(), mock_free)
                .err()
                .expect("expected empty buffer error");
        assert!(empty_err.contains("empty"));
        assert_eq!(FREE_COUNT.load(Ordering::SeqCst), 2);

        // Success path (1x1 pixel = 1.0 white in IEEE 754 binary16)
        let mut pixels = [0x3C00u16; 4];
        let (buf, meta) = unpack_raw_decode_result(
            0,
            ImagineMacRawDecodeResult {
                width: 1,
                height: 1,
                rgba_f16: pixels.as_mut_ptr(),
                rgba_f16_len: pixels.len(),
                ..Default::default()
            },
            mock_free,
        )
        .expect("expected success");
        assert_eq!(buf.dimensions(), (1, 1));
        assert_eq!(buf.bit_depth(), 16);
        assert!(meta.cicp.is_some());
        assert_eq!(FREE_COUNT.load(Ordering::SeqCst), 3);
    }
}

/// Decode HEIC/AVIF into a lossless PNG using macOS ImageIO via `sips`
/// (hardware HEVC decode on Apple Silicon, patent royalties covered by
/// the OS, EXIF/ICC carried into the PNG).
#[cfg(target_os = "macos")]
pub fn decode_to_png(source: &Path, dest: &Path) -> Result<(), String> {
    let output = std::process::Command::new("sips")
        .args(["-s", "format", "png"])
        .arg(source)
        .arg("--out")
        .arg(dest)
        .output()
        .map_err(|e| format!("failed to run sips: {e}"))?;

    if !output.status.success() {
        return Err(format!(
            "sips failed: {}",
            String::from_utf8_lossy(&output.stdout)
        ));
    }

    let size = std::fs::metadata(dest).map(|m| m.len()).unwrap_or(0);
    if size == 0 {
        return Err("sips produced an empty file".into());
    }

    Ok(())
}

/// Non-macOS platforms decode in the webview instead (libheif-js WASM for
/// HEIC, canvas for AVIF) and deliver raw RGBA through the
/// `write_intermediate` command before optimize runs; reaching this stub
/// means that fallback did not produce the intermediate.
#[cfg(not(target_os = "macos"))]
pub fn decode_to_png(_source: &Path, _dest: &Path) -> Result<(), String> {
    Err("HEIC/AVIF decode fallback did not run (missing intermediate)".into())
}
