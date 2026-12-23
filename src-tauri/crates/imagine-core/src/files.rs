use std::collections::HashSet;
use std::fs;
use std::io::{Read, Seek, SeekFrom};
use std::path::{Path, PathBuf};

use md5::{Digest, Md5};
use rayon::prelude::*;

use crate::types::{ImageFile, SaveType, RAW_EXTS, SUPPORTED_EXTS};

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

/// Fast content fingerprint for multi-100 MB RAW files: hashes file length plus
/// the full file when small (<= 256 KiB), or the first and last 64 KiB otherwise.
fn raw_fingerprint_hex(path: &Path, len: u64) -> std::io::Result<String> {
    const FULL_HASH_LIMIT: u64 = 256 * 1024;
    const CHUNK_LEN: usize = 65536;

    let mut file = fs::File::open(path)?;
    let mut hasher = Md5::new();
    hasher.update(len.to_le_bytes());

    if len <= FULL_HASH_LIMIT {
        let mut buf = [0u8; CHUNK_LEN];
        loop {
            let n = file.read(&mut buf)?;
            if n == 0 {
                break;
            }
            hasher.update(&buf[..n]);
        }
    } else {
        let mut buf = vec![0u8; CHUNK_LEN];
        file.read_exact(&mut buf)?;
        hasher.update(&buf);
        file.seek(SeekFrom::End(-(CHUNK_LEN as i64)))?;
        file.read_exact(&mut buf)?;
        hasher.update(&buf);
    }

    Ok(hex::encode(hasher.finalize()))
}

/// Check if an extension + header matches a camera RAW container.
/// Compiled on all platforms so detection logic is type-checked and unit-tested everywhere.
pub(crate) fn sniff_raw_bytes(ext_lower: &str, header: &[u8]) -> bool {
    if !RAW_EXTS.contains(&ext_lower) || header.len() < 4 {
        return false;
    }

    // Standard TIFF & BigTIFF-based RAWs (DNG, CR2, NEF, NRW, ARW, SRF, SR2, PEF, PTX, SRW, 3FR,
    // FFF, IIQ, MOS, ERF, DCR, KDC, MEF, GPR, RWL, RAW, etc.)
    if header.starts_with(b"II*\0")
        || header.starts_with(b"MM\0*")
        || header.starts_with(b"II+\0")
        || header.starts_with(b"MM\0+")
    {
        return true;
    }

    // Olympus / OM System ORF variants
    if header.starts_with(b"IIRO")
        || header.starts_with(b"IIRS")
        || header.starts_with(b"MMOR")
    {
        return true;
    }

    // Panasonic / Leica RW2, RWL, RAW
    if header.starts_with(b"IIU\0") {
        return true;
    }

    // Phase One IIQ raw-only variant
    if ext_lower == "iiq" && (header.starts_with(b"IIII") || header.starts_with(b"MMMM")) {
        return true;
    }

    // Canon CR3 (ISO BMFF `ftypcrx `)
    if has_ftyp_brand(header, b"crx ") {
        return true;
    }

    // Canon CRW (CIFF container)
    if header.len() >= 14
        && (header.starts_with(b"II") || header.starts_with(b"MM"))
        && &header[6..14] == b"HEAPCCDR"
    {
        return true;
    }

    // Fujifilm RAF
    if header.starts_with(b"FUJIFILMCCD-RAW") {
        return true;
    }

    // Konica Minolta MRW
    if header.starts_with(b"\0MRM") {
        return true;
    }

    false
}

/// Inspect the ISO BMFF `ftyp` box for a major or compatible 4-byte brand.
/// Used for Apple 10-bit HEIC (`heix`, unrecognized by `infer` 0.16) and Canon CR3 (`crx `).
fn has_ftyp_brand(bytes: &[u8], brand: &[u8; 4]) -> bool {
    if bytes.len() < 16 || &bytes[4..8] != b"ftyp" {
        return false;
    }

    let declared_size = u32::from_be_bytes([bytes[0], bytes[1], bytes[2], bytes[3]]) as usize;
    let box_end = match declared_size {
        0 => bytes.len(),
        16.. => declared_size.min(bytes.len()),
        _ => return false,
    };

    &bytes[8..12] == brand
        || bytes[16..box_end]
            .chunks_exact(4)
            .any(|b| b == brand)
}

fn sniff_bytes(bytes: &[u8]) -> Option<String> {
    if crate::pdf::is_pdf(bytes) {
        return Some("pdf".to_string());
    }

    let ext = if has_ftyp_brand(bytes, b"heix") {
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

    if cfg!(target_os = "macos") {
        if let Some(ext) = path.extension().and_then(|e| e.to_str()) {
            let ext_lower = ext.to_lowercase();
            if sniff_raw_bytes(&ext_lower, &header) {
                return Some("raw".to_string());
            }
        }
    }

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

fn import_single_file(file: &PathBuf) -> Vec<ImageFile> {
    let Some(ext) = sniff_ext(file) else {
        return Vec::new();
    };
    let path_str = file.to_string_lossy();

    // Keep RAW files in place: avoid copying 60–100+ MB into tmpdir and
    // preserve the real camera extension required by macOS ImageIO / CIRAWFilter.
    if ext == "raw" {
        let Ok(meta) = fs::metadata(file) else {
            return Vec::new();
        };
        let Ok(content_hash) = raw_fingerprint_hex(file, meta.len()) else {
            return Vec::new();
        };
        let id = format!("{}{}", md5_hex(path_str.as_bytes()), content_hash);
        let original = path_str.into_owned();
        return vec![ImageFile {
            id,
            url: original.clone(),
            size: meta.len(),
            ext,
            original_name: original.clone(),
            source_preview_url: None,
            preview_url: None,
            poster_url: None,
            page_index: None,
            page_count: None,
            source_id: None,
            source_path: Some(original),
        }];
    }

    let Ok(content) = fs::read(file) else {
        return Vec::new();
    };

    let id = format!("{}{}", md5_hex(path_str.as_bytes()), md5_hex(&content));
    let size = content.len() as u64;

    let dest = get_file_path(&id, &ext);
    if fs::write(&dest, &content).is_err() {
        return Vec::new();
    }

    if ext == "pdf" {
        let count = match crate::pdf::page_count(&content) {
            Ok(n) => n,
            Err(err) => {
                log::warn!("Could not read PDF {}: {err}", file.display());
                return Vec::new();
            }
        };
        if count == 0 {
            return Vec::new();
        }
        let per_page_size = (size / u64::from(count)).max(1);
        let pad_width = count.to_string().len().max(2);
        let mut pages = Vec::with_capacity(count as usize);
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
            pages.push(ImageFile {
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
                source_path: None,
            });
        }
        return pages;
    }

    let poster_url = crate::animation::poster(&content, &ext, &id).unwrap_or_else(|err| {
        log::warn!("Could not read animation preview for {}: {err}", file.display());
        None
    });
    vec![ImageFile {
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
        source_path: None,
    }]
}

/// Port of `saveFilesTmp`: sniff, content-address, and copy into the tmp cache in parallel.
pub fn save_files_tmp(files: &[PathBuf]) -> Vec<ImageFile> {
    files.par_iter().flat_map(import_single_file).collect()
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
        Some(cur)
            if matches!(cur, "apng" | "avifs" | "heif")
                || RAW_EXTS.contains(&cur)
                || SUPPORTED_EXTS.contains(&cur) =>
        {
            path.with_extension(ext).to_string_lossy().into_owned()
        }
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
    fn recognizes_camera_raw_headers_and_rejects_fake_jpeg() {
        use super::sniff_raw_bytes;

        // Standard TIFF & BigTIFF
        assert!(sniff_raw_bytes("dng", b"II*\0\x08\0\0\0"));
        assert!(sniff_raw_bytes("dng", b"II+\0\x08\0\0\0\0\0\0\0\0\0\0\0"));
        assert!(sniff_raw_bytes("cr2", b"II*\0\x10\0\0\0CR\x02\0"));
        assert!(sniff_raw_bytes("nef", b"MM\0*\0\0\0\x08"));
        assert!(sniff_raw_bytes("nrw", b"II*\0\x08\0\0\0"));
        assert!(sniff_raw_bytes("arw", b"II*\0\x08\0\0\0"));
        assert!(sniff_raw_bytes("srf", b"MM\0*\0\0\0\x08"));
        assert!(sniff_raw_bytes("sr2", b"II*\0\x08\0\0\0"));
        assert!(sniff_raw_bytes("ptx", b"MM\0*\0\0\0\x08"));
        assert!(sniff_raw_bytes("3fr", b"II*\0\x08\0\0\0"));
        assert!(sniff_raw_bytes("fff", b"MM\0*\0\0\0\x08"));
        assert!(sniff_raw_bytes("mos", b"MM\0*\0\0\0\x08"));
        assert!(sniff_raw_bytes("erf", b"MM\0*\0\0\0\x08"));
        assert!(sniff_raw_bytes("dcr", b"MM\0*\0\0\0\x08"));
        assert!(sniff_raw_bytes("kdc", b"MM\0*\0\0\0\x08"));
        assert!(sniff_raw_bytes("mef", b"MM\0*\0\0\0\x08"));
        assert!(sniff_raw_bytes("gpr", b"II*\0\x08\0\0\0"));

        // Olympus / OM System ORF variants
        assert!(sniff_raw_bytes("orf", b"IIRO\x08\0\0\0"));
        assert!(sniff_raw_bytes("orf", b"IIRS\x08\0\0\0"));
        assert!(sniff_raw_bytes("orf", b"MMOR\0\0\0\x08"));

        // Panasonic / Leica RW2, RWL, RAW
        assert!(sniff_raw_bytes("rw2", b"IIU\0\x18\0\0\0"));
        assert!(sniff_raw_bytes("rwl", b"IIU\0\x18\0\0\0"));
        assert!(sniff_raw_bytes("rwl", b"II*\0\x08\0\0\0"));
        assert!(sniff_raw_bytes("raw", b"IIU\0\x18\0\0\0"));
        assert!(sniff_raw_bytes("raw", b"II*\0\x08\0\0\0"));

        // Phase One IIQ (both TIFF-wrapped and raw-only header)
        assert!(sniff_raw_bytes("iiq", b"II*\0\x08\0\0\0"));
        assert!(sniff_raw_bytes("iiq", b"IIIICwaR\x01\0\0\0"));

        // Canon CR3 (major brand and compatible brand)
        assert!(sniff_raw_bytes("cr3", b"\0\0\0\x18ftypcrx \0\0\0\x01isomcrx "));
        assert!(sniff_raw_bytes("cr3", b"\0\0\0\x18ftypisom\0\0\0\x01isomcrx "));

        // Canon CRW (CIFF)
        assert!(sniff_raw_bytes("crw", b"II\x1a\0\0\0HEAPCCDR"));

        // Fujifilm RAF
        assert!(sniff_raw_bytes("raf", b"FUJIFILMCCD-RAW 0201"));

        // Konica Minolta MRW
        assert!(sniff_raw_bytes("mrw", b"\0MRM\0\0\0\0"));

        // Plain JPEG disguised with a RAW extension must be rejected
        assert!(!sniff_raw_bytes("arw", b"\xff\xd8\xff\xe0\0\x10JFIF"));
        // Unsupported extension even with TIFF header must be rejected
        assert!(!sniff_raw_bytes("tiff", b"II*\0\x08\0\0\0"));
        // Phase One raw-only magic must be rejected for non-IIQ extensions
        assert!(!sniff_raw_bytes("arw", b"IIIICwaR\x01\0\0\0"));
    }

    #[test]
    fn reext_matches_ts_behavior() {
        assert_eq!(reext("a/photo.ARW", "jpg"), "a/photo.jpg");
        assert_eq!(reext("a/photo.CR3", "avif"), "a/photo.avif");
        assert_eq!(reext("a/photo.CRW", "jpg"), "a/photo.jpg");
        assert_eq!(reext("a/photo.DNG", "jpg"), "a/photo.jpg");
        assert_eq!(reext("a/photo.NEF", "webp"), "a/photo.webp");
        assert_eq!(reext("a/photo.NRW", "jpg"), "a/photo.jpg");
        assert_eq!(reext("a/photo.SRF", "jpg"), "a/photo.jpg");
        assert_eq!(reext("a/photo.RWL", "jpg"), "a/photo.jpg");
        assert_eq!(reext("a/photo.RAW", "jpg"), "a/photo.jpg");
        assert_eq!(reext("a/photo.3FR", "png"), "a/photo.png");
        assert_eq!(reext("a/photo.IIQ", "jpg"), "a/photo.jpg");
        assert_eq!(reext("a/photo.MRW", "jpg"), "a/photo.jpg");
        assert_eq!(reext("a/photo.GPR", "jpg"), "a/photo.jpg");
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

    #[test]
    fn save_files_new_dir_avoids_collisions_for_duplicate_basenames() {
        use super::{get_file_path, save_files, tmpdir};
        use crate::types::{ImageFile, SaveType};
        use std::fs;

        let _ = fs::create_dir_all(tmpdir());
        let src_a = get_file_path("t-dup-save-a", "png");
        let src_b = get_file_path("t-dup-save-b", "png");
        fs::write(&src_a, b"first").unwrap();
        fs::write(&src_b, b"second").unwrap();

        let dir = tempfile::tempdir().unwrap();
        let imgs = vec![
            ImageFile {
                id: "t-dup-save-a".into(),
                url: src_a.to_string_lossy().into_owned(),
                size: 5,
                ext: "png".into(),
                original_name: "folder1/photo.png".into(),
                source_preview_url: None,
                preview_url: None,
                poster_url: None,
                page_index: None,
                page_count: None,
                source_id: None,
                source_path: None,
            },
            ImageFile {
                id: "t-dup-save-b".into(),
                url: src_b.to_string_lossy().into_owned(),
                size: 6,
                ext: "png".into(),
                original_name: "folder2/photo.png".into(),
                source_preview_url: None,
                preview_url: None,
                poster_url: None,
                page_index: None,
                page_count: None,
                source_id: None,
                source_path: None,
            },
        ];

        let saved = save_files(&imgs, SaveType::NewDir, Some(dir.path()));
        assert_eq!(saved.len(), 2);
        assert_eq!(fs::read(dir.path().join("photo.png")).unwrap(), b"first");
        assert_eq!(fs::read(dir.path().join("photo(1).png")).unwrap(), b"second");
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

fn unoccupied_file_claimed(file_path: &Path, claimed: &HashSet<PathBuf>) -> PathBuf {
    if !file_path.exists() && !claimed.contains(file_path) {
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
        if !candidate.exists() && !claimed.contains(&candidate) {
            return candidate;
        }
    }

    unreachable!()
}

/// Port of `saveFiles`: resolve collision-free destinations sequentially, then
/// copy optimized files out of the tmp cache in parallel.
/// Per-file copy errors are logged but do not abort the batch. The returned
/// IDs let the renderer mark only successfully written results as saved.
pub fn save_files(
    images: &[ImageFile],
    save_type: SaveType,
    dirname: Option<&Path>,
) -> Vec<String> {
    let mut claimed = HashSet::with_capacity(images.len());
    let mut plan = Vec::with_capacity(images.len());

    for image in images {
        let mut save_path = PathBuf::from(reext(&image.original_name, &image.ext));

        match save_type {
            SaveType::Over | SaveType::SaveAs => {}
            SaveType::NewName => {
                save_path = unoccupied_file_claimed(&save_path, &claimed);
                claimed.insert(save_path.clone());
            }
            SaveType::NewDir => {
                let Some(dir) = dirname else {
                    return Vec::new();
                };
                let name = save_path.file_name().map(PathBuf::from).unwrap_or_default();
                save_path = unoccupied_file_claimed(&dir.join(name), &claimed);
                claimed.insert(save_path.clone());
            }
        }

        let src = get_file_path(&image.id, &image.ext);
        plan.push((image.id.clone(), src, save_path));
    }

    plan.into_par_iter()
        .filter_map(|(id, src, save_path)| match fs::copy(&src, &save_path) {
            Ok(_) => Some(id),
            Err(err) => {
                log::error!("failed to save {}: {err}", save_path.display());
                None
            }
        })
        .collect()
}

pub fn save_file(image: &ImageFile, file_path: &Path) -> Result<(), String> {
    let src = get_file_path(&image.id, &image.ext);
    fs::copy(&src, file_path)
        .map(|_| ())
        .map_err(|e| e.to_string())
}
