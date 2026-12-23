use std::path::Path;

#[cfg(target_os = "macos")]
use crate::color::{self, PixelBuffer};
#[cfg(target_os = "macos")]
use crate::metadata::Meta;

#[cfg(target_os = "macos")]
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

    let mut raw_res = ImagineMacRawDecodeResult {
        width: 0,
        height: 0,
        rgba_f16: std::ptr::null_mut(),
        rgba_f16_len: 0,
        exif_jpeg: std::ptr::null_mut(),
        exif_jpeg_len: 0,
        error_msg: std::ptr::null_mut(),
    };

    let status = unsafe { imagine_decode_raw_macos(c_path.as_ptr(), &mut raw_res) };
    let _guard = scopeguard::guard(&mut raw_res, |res| unsafe {
        imagine_free_raw_decode_macos(*res);
    });

    if status != 0 {
        let msg = if !_guard.error_msg.is_null() {
            unsafe { std::ffi::CStr::from_ptr(_guard.error_msg) }
                .to_string_lossy()
                .into_owned()
        } else {
            "Core Image RAW decode failed".to_string()
        };
        return Err(msg);
    }

    if _guard.rgba_f16.is_null() || _guard.rgba_f16_len == 0 {
        return Err("Core Image RAW decode returned an empty pixel buffer".into());
    }

    let rgba_f16 = unsafe { std::slice::from_raw_parts(_guard.rgba_f16, _guard.rgba_f16_len) };
    let (buf, cicp, icc) =
        color::linear_bt2020_f16_to_rgba16(_guard.width, _guard.height, rgba_f16)?;

    let exif = if !_guard.exif_jpeg.is_null() && _guard.exif_jpeg_len > 0 {
        let jpeg_bytes =
            unsafe { std::slice::from_raw_parts(_guard.exif_jpeg, _guard.exif_jpeg_len) };
        crate::metadata::extract(jpeg_bytes).exif
    } else {
        None
    };

    Ok((buf, Meta { icc, exif, cicp }))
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
