use std::fs;
use std::io::Read;
use std::path::{Path, PathBuf};

use md5::{Digest, Md5};

use crate::types::{ImageFile, SaveType, SUPPORTED_EXTS};

pub fn tmpdir() -> PathBuf {
    std::env::temp_dir().join("imagine")
}

pub fn clean_tmpdir() {
    let dir = tmpdir();
    let _ = fs::remove_dir_all(&dir);
    let _ = fs::create_dir_all(&dir);
}

pub fn get_file_path(id: &str, ext: &str) -> PathBuf {
    tmpdir().join(format!("{id}.{ext}"))
}

fn md5_hex(data: &[u8]) -> String {
    hex::encode(Md5::digest(data))
}

/// `infer` 0.16 only recognizes the 8-bit `heic` HEIF brand. Apple also
/// writes 10-bit HEVC images with the `heix` brand, so inspect the ISO BMFF
/// `ftyp` box ourselves before falling back to the library matchers.
fn has_heix_brand(bytes: &[u8]) -> bool {
    if bytes.len() < 16 || &bytes[4..8] != b"ftyp" {
        return false;
    }

    let declared_size = u32::from_be_bytes([bytes[0], bytes[1], bytes[2], bytes[3]]) as usize;
    let box_end = match declared_size {
        0 => bytes.len(),
        16.. => declared_size.min(bytes.len()),
        _ => return false,
    };

    &bytes[8..12] == b"heix"
        || bytes[16..box_end]
            .chunks_exact(4)
            .any(|brand| brand == b"heix")
}

fn sniff_bytes(bytes: &[u8]) -> Option<String> {
    if crate::pdf::is_pdf(bytes) {
        return Some("pdf".to_string());
    }

    let ext = if has_heix_brand(bytes) {
        "heic"
    } else {
        match infer::get(bytes)?.extension() {
            "jpg" | "jpeg" => "jpg",
            "heif" => "heic",
            other => other,
        }
    };

    SUPPORTED_EXTS
        .contains(&ext)
        .then(|| ext.to_string())
}

/// Sniff the real image type from content, normalized the way the
/// Electron backend (file-type) did: jpeg -> jpg, heif/heix -> heic.
/// heic/avif are accepted everywhere: platforms without ImageIO decode
/// them in the webview (libheif-js / canvas) via write_intermediate.
fn sniff_ext(path: &Path) -> Option<String> {
    let mut header = Vec::with_capacity(8192);
    fs::File::open(path)
        .ok()?
        .take(8192)
        .read_to_end(&mut header)
        .ok()?;
    sniff_bytes(&header)
}

/// Port of `flattenFiles`: walk a dir/file list into a flat file list.
pub fn flatten_files(paths: &[String]) -> Vec<PathBuf> {
    let mut list = Vec::new();

    for p in paths {
        let path = PathBuf::from(p);
        let Ok(meta) = fs::metadata(&path) else {
            log::error!("Failed to access file {p}");
            continue;
        };

        if meta.is_file() {
            list.push(path);
        } else if meta.is_dir() {
            if let Ok(entries) = fs::read_dir(&path) {
                let children: Vec<String> = entries
                    .flatten()
                    .map(|e| e.path().to_string_lossy().into_owned())
                    .collect();
                list.extend(flatten_files(&children));
            }
        }
    }

    list
}

/// Port of `saveFilesTmp`: sniff, content-address, copy into the tmp cache.
pub fn save_files_tmp(files: &[PathBuf]) -> Vec<ImageFile> {
    let mut result = Vec::new();

    for file in files {
        let Some(ext) = sniff_ext(file) else { continue };
        let Ok(content) = fs::read(file) else { continue };

        let path_str = file.to_string_lossy();
        let id = format!("{}{}", md5_hex(path_str.as_bytes()), md5_hex(&content));
        let size = content.len() as u64;

        let dest = get_file_path(&id, &ext);
        if fs::write(&dest, &content).is_err() {
            continue;
        }

        if ext == "pdf" {
            let count = match crate::pdf::page_count(&content) {
                Ok(n) => n,
                Err(err) => {
                    log::warn!("Could not read PDF {}: {err}", file.display());
                    continue;
                }
            };
            if count == 0 {
                continue;
            }
            let per_page_size = (size / u64::from(count)).max(1);
            let pad_width = count.to_string().len().max(2);
            for page_idx in 0..count {
                let page_id = format!("{id}p{page_idx}");
                let page_original_name = if count == 1 {
                    path_str.clone().into_owned()
                } else {
                    let path = Path::new(file);
                    let stem = path
                        .file_stem()
                        .map(|s| s.to_string_lossy().into_owned())
                        .unwrap_or_default();
                    let parent = path.parent().unwrap_or_else(|| Path::new(""));
                    parent
                        .join(format!("{stem}_p{:0pad_width$}.pdf", page_idx + 1))
                        .to_string_lossy()
                        .into_owned()
                };
                result.push(ImageFile {
                    id: page_id,
                    url: dest.to_string_lossy().into_owned(),
                    size: per_page_size,
                    ext: "pdf".to_string(),
                    original_name: page_original_name,
                    source_preview_url: None,
                    preview_url: None,
                    poster_url: None,
                    page_index: Some(page_idx),
                    page_count: Some(count),
                    source_id: Some(id.clone()),
                });
            }
            continue;
        }

        let poster_url = crate::animation::poster(&content, &ext, &id).unwrap_or_else(|err| {
            log::warn!("Could not read animation preview for {}: {err}", file.display());
            None
        });
        result.push(ImageFile {
            poster_url,
            id,
            url: dest.to_string_lossy().into_owned(),
            size,
            ext,
            original_name: path_str.into_owned(),
            source_preview_url: None,
            preview_url: None,
            page_index: None,
            page_count: None,
            source_id: None,
        });
    }

    result
}

/// Port of `reext`: swap the extension of the original name,
/// preserving an already-matching extension's case.
pub fn reext(filename: &str, ext: &str) -> String {
    let path = Path::new(filename);
    let current = path
        .extension()
        .map(|e| e.to_string_lossy().to_lowercase());

    match current.as_deref() {
        Some(cur) if cur == ext || (cur == "jpeg" && ext == "jpg") => filename.to_string(),
        // NB: 'jpeg' deliberately not included — the TS SupportedExt check
        // makes 'photo.jpeg' + png append ('photo.jpeg.png'), not replace
        Some("heif") if ext == "heic" => filename.to_string(),
        Some("apng") if ext == "png" => filename.to_string(),
        Some("avifs") if ext == "avif" => filename.to_string(),
        Some(cur) if matches!(cur, "apng" | "avifs" | "heif") || SUPPORTED_EXTS.contains(&cur) => path
            .with_extension(ext)
            .to_string_lossy()
            .into_owned(),
        _ => format!("{filename}.{ext}"),
    }
}

#[cfg(test)]
mod tests {
    use super::{reext, sniff_bytes};

    #[test]
    fn recognizes_main10_heix_as_heic() {
        // Header from an Apple HEIC whose major brand is `heix`. This is not
        // recognized by infer 0.16, but is a valid 10-bit HEVC still image.
        let header = b"\0\0\0 ftypheix\0\0\0\0mif1MiHEmiafheix";

        assert!(infer::get(header).is_none());
        assert_eq!(sniff_bytes(header).as_deref(), Some("heic"));
    }

    #[test]
    fn recognizes_compatible_heix_brand() {
        let header = b"\0\0\0\x18ftypmif1\0\0\0\0heix";

        assert_eq!(sniff_bytes(header).as_deref(), Some("heic"));
    }

    #[test]
    fn reext_matches_ts_behavior() {
        assert_eq!(reext("a/photo.HEIF", "heic"), "a/photo.HEIF");
        assert_eq!(reext("a/photo.heif", "png"), "a/photo.png");
        assert_eq!(reext("a/photo.jpg", "jpg"), "a/photo.jpg");
        assert_eq!(reext("a/photo.JPG", "jpg"), "a/photo.JPG");
        assert_eq!(reext("a/photo.jpeg", "jpg"), "a/photo.jpeg");
        assert_eq!(reext("a/photo.jpg", "png"), "a/photo.png");
        assert_eq!(reext("a/photo.jpeg", "png"), "a/photo.jpeg.png");
        assert_eq!(reext("a/photo.tiff", "png"), "a/photo.tiff.png");
        assert_eq!(reext("a/photo", "png"), "a/photo.png");
    }
}

/// Port of `unoccupiedFile`: `/path/to/a.png` -> `/path/to/a(1).png` ...
pub fn unoccupied_file(file_path: &Path) -> PathBuf {
    if !file_path.exists() {
        return file_path.to_path_buf();
    }

    let stem = file_path
        .file_stem()
        .map(|s| s.to_string_lossy().into_owned())
        .unwrap_or_default();
    let ext = file_path
        .extension()
        .map(|e| format!(".{}", e.to_string_lossy()))
        .unwrap_or_default();
    let dir = file_path.parent().unwrap_or_else(|| Path::new(""));

    for index in 1.. {
        let candidate = dir.join(format!("{stem}({index}){ext}"));
        if !candidate.exists() {
            return candidate;
        }
    }

    unreachable!()
}

/// Port of `saveFiles`: copy optimized files out of the tmp cache.
/// Per-file copy errors are logged but do not abort the batch. The returned
/// IDs let the renderer mark only successfully written results as saved.
pub fn save_files(
    images: &[ImageFile],
    save_type: SaveType,
    dirname: Option<&Path>,
) -> Vec<String> {
    let mut saved_ids = Vec::new();

    for image in images {
        let mut save_path = PathBuf::from(reext(&image.original_name, &image.ext));

        match save_type {
            SaveType::Over => {}
            SaveType::NewName => {
                save_path = unoccupied_file(&save_path);
            }
            SaveType::NewDir => {
                let Some(dir) = dirname else { return saved_ids };
                let name = save_path.file_name().map(PathBuf::from).unwrap_or_default();
                save_path = unoccupied_file(&dir.join(name));
            }
            SaveType::SaveAs => {}
        }

        let src = get_file_path(&image.id, &image.ext);
        match fs::copy(&src, &save_path) {
            Ok(_) => saved_ids.push(image.id.clone()),
            Err(err) => log::error!("failed to save {}: {err}", save_path.display()),
        }
    }

    saved_ids
}

pub fn save_file(image: &ImageFile, file_path: &Path) -> Result<(), String> {
    let src = get_file_path(&image.id, &image.ext);
    fs::copy(&src, file_path)
        .map(|_| ())
        .map_err(|e| e.to_string())
}
