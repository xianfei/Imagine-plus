use std::ffi::{CStr, CString};
use std::os::raw::c_char;
use std::panic::{catch_unwind, AssertUnwindSafe};
use std::path::PathBuf;

use imagine_core::files;
use imagine_core::pipeline;
use imagine_core::types::{ImageFile, OptimizeOptions, SaveType};
use serde::{Deserialize, Serialize};

#[derive(Serialize)]
struct FfiResult<T> {
    ok: Option<T>,
    err: Option<String>,
}

impl<T: Serialize> FfiResult<T> {
    fn ok(value: T) -> *mut c_char {
        to_c_json(&Self {
            ok: Some(value),
            err: None,
        })
    }

    fn err(message: impl Into<String>) -> *mut c_char {
        to_c_json(&Self {
            ok: None,
            err: Some(message.into()),
        })
    }
}

fn to_c_json<T: Serialize>(value: &T) -> *mut c_char {
    let json = serde_json::to_string(value)
        .unwrap_or_else(|e| format!(r#"{{"ok":null,"err":"serialization error: {e}"}}"#));
    CString::new(json)
        .unwrap_or_else(|_| CString::new(r#"{"ok":null,"err":"interior nul byte"}"#).unwrap())
        .into_raw()
}

unsafe fn read_c_str<'a>(ptr: *const c_char) -> Result<&'a str, String> {
    if ptr.is_null() {
        return Err("null pointer".into());
    }
    CStr::from_ptr(ptr)
        .to_str()
        .map_err(|e| format!("invalid utf-8: {e}"))
}

fn guarded<T: Serialize, F: FnOnce() -> Result<T, String>>(f: F) -> *mut c_char {
    match catch_unwind(AssertUnwindSafe(f)) {
        Ok(Ok(val)) => FfiResult::ok(val),
        Ok(Err(err)) => FfiResult::<T>::err(err),
        Err(_) => FfiResult::<T>::err("rust panic across FFI boundary"),
    }
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct OptimizeRequest {
    image: ImageFile,
    options: OptimizeOptions,
    #[serde(default)]
    grid: bool,
    #[serde(default)]
    thumbnail: bool,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct SaveFilesRequest {
    images: Vec<ImageFile>,
    save_type: SaveType,
    dirname: Option<String>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct SaveFileRequest {
    image: ImageFile,
    file_path: String,
}

/// Drop unused decoded buffers without removing any disk files.
#[no_mangle]
pub extern "C" fn imagine_clear_memory_cache() {
    let _ = catch_unwind(imagine_core::clear_memory_cache);
}

/// Wipe and recreate the temporary working directory (`$TMPDIR/imagine`).
#[no_mangle]
pub extern "C" fn imagine_clean_tmpdir() {
    let _ = catch_unwind(files::clean_tmpdir);
}

/// Accept a JSON array of file/folder paths, flatten directories, sniff image
/// formats, copy into temp cache, and return JSON `FfiResult<Vec<ImageFile>>`.
#[no_mangle]
pub unsafe extern "C" fn imagine_import_paths(paths_json: *const c_char) -> *mut c_char {
    guarded(|| {
        let raw = read_c_str(paths_json)?;
        let paths: Vec<String> = serde_json::from_str(raw).map_err(|e| e.to_string())?;
        let flattened = files::flatten_files(&paths);
        Ok(files::save_files_tmp(&flattened))
    })
}

/// Optimize a single image. Input JSON: `{ "image": ImageFile, "options": OptimizeOptions }`.
/// Returns JSON `FfiResult<ImageFile>`.
#[no_mangle]
pub unsafe extern "C" fn imagine_optimize(request_json: *const c_char) -> *mut c_char {
    guarded(|| {
        let raw = read_c_str(request_json)?;
        let req: OptimizeRequest = serde_json::from_str(raw).map_err(|e| e.to_string())?;
        if req.grid {
            pipeline::optimize_grid(&req.image, &req.options)
        } else {
            pipeline::optimize(&req.image, &req.options)
        }
    })
}

/// Decode a card thumbnail or the full source on demand.
#[no_mangle]
pub unsafe extern "C" fn imagine_source_preview(request_json: *const c_char) -> *mut c_char {
    guarded(|| {
        let req: OptimizeRequest = serde_json::from_str(read_c_str(request_json)?).map_err(|e| e.to_string())?;
        pipeline::preview(&req.image, &req.options, req.thumbnail)
    })
}

/// Batch-save optimized files (`OVER`, `NEW_NAME`, `NEW_DIR`).
/// Returns JSON `FfiResult<Vec<String>>` of saved image IDs.
#[no_mangle]
pub unsafe extern "C" fn imagine_save_files(request_json: *const c_char) -> *mut c_char {
    guarded(|| {
        let raw = read_c_str(request_json)?;
        let req: SaveFilesRequest = serde_json::from_str(raw).map_err(|e| e.to_string())?;
        let dir_buf = req.dirname.map(PathBuf::from);
        Ok(files::save_files(
            &req.images,
            req.save_type,
            dir_buf.as_deref(),
        ))
    })
}

/// Save a single optimized file to an explicit path (`SAVE_AS`).
/// Returns JSON `FfiResult<bool>`.
#[no_mangle]
pub unsafe extern "C" fn imagine_save_file(request_json: *const c_char) -> *mut c_char {
    guarded(|| {
        let raw = read_c_str(request_json)?;
        let req: SaveFileRequest = serde_json::from_str(raw).map_err(|e| e.to_string())?;
        files::save_file(&req.image, &PathBuf::from(req.file_path))?;
        Ok(true)
    })
}

/// Swap the extension on `filename` to `ext` matching Imagine+'s rules.
/// Returns JSON `FfiResult<String>`.
#[no_mangle]
pub unsafe extern "C" fn imagine_reext(
    filename: *const c_char,
    ext: *const c_char,
) -> *mut c_char {
    guarded(|| {
        let name = read_c_str(filename)?;
        let target_ext = read_c_str(ext)?;
        Ok(files::reext(name, target_ext))
    })
}

/// Free a string previously returned by any `imagine_*` FFI function.
#[no_mangle]
pub unsafe extern "C" fn imagine_free_string(ptr: *mut c_char) {
    if !ptr.is_null() {
        let _ = CString::from_raw(ptr);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    unsafe fn take_json(ptr: *mut c_char) -> serde_json::Value {
        assert!(!ptr.is_null());
        let s = CStr::from_ptr(ptr).to_str().unwrap().to_string();
        imagine_free_string(ptr);
        serde_json::from_str(&s).unwrap()
    }

    #[test]
    fn ffi_reext_and_optimize_roundtrip() {
        unsafe {
            let name = CString::new("/tmp/photo.jpg").unwrap();
            let ext = CString::new("webp").unwrap();
            let resp = take_json(imagine_reext(name.as_ptr(), ext.as_ptr()));
            assert_eq!(resp["err"], serde_json::Value::Null);
            assert_eq!(resp["ok"], "/tmp/photo.webp");

            std::fs::create_dir_all(files::tmpdir()).unwrap();
            // Import a real fixture and optimize via FFI
            let fixture = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
                .join("../imagine-core/tests/fixtures/animation.png");
            let paths_json = CString::new(serde_json::to_string(&vec![fixture.to_string_lossy()]).unwrap()).unwrap();
            let import_resp = take_json(imagine_import_paths(paths_json.as_ptr()));
            assert_eq!(import_resp["err"], serde_json::Value::Null);
            let images = import_resp["ok"].as_array().unwrap();
            assert_eq!(images.len(), 1);

            let opt_req = serde_json::json!({
                "image": images[0],
                "options": { "exportExt": "webp", "quality": 75 }
            });
            let opt_cstr = CString::new(opt_req.to_string()).unwrap();
            let opt_resp = take_json(imagine_optimize(opt_cstr.as_ptr()));
            assert_eq!(opt_resp["err"], serde_json::Value::Null);
            assert_eq!(opt_resp["ok"]["ext"], "webp");
            assert!(opt_resp["ok"]["size"].as_u64().unwrap() > 0);
        }
    }
}
