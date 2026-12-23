use std::collections::HashMap;
use std::fs;
use std::io::{self, Read, Seek, SeekFrom};
use std::path::{Path, PathBuf};
use std::sync::{Mutex, OnceLock};
use std::time::SystemTime;

use md5::{Digest, Md5};
use rayon::prelude::*;

use crate::types::{ImageFile, SaveType, RAW_EXTS, SUPPORTED_EXTS};

pub fn tmpdir() -> PathBuf {
    std::env::temp_dir().join("imagine")
}

pub fn clean_tmpdir() {
    crate::clear_memory_cache();
    raw_stats().lock().unwrap_or_else(|e| e.into_inner()).clear();
    let dir = tmpdir();
    let _ = fs::remove_dir_all(&dir);
    let _ = fs::create_dir_all(&dir);
}

static RAW_STATS: OnceLock<Mutex<HashMap<String, (u64, SystemTime)>>> = OnceLock::new();

fn raw_stats() -> &'static Mutex<HashMap<String, (u64, SystemTime)>> {
    RAW_STATS.get_or_init(|| Mutex::new(HashMap::new()))
}

fn record_raw_stat(id: &str, len: u64, mtime: SystemTime) {
    let mut map = raw_stats().lock().unwrap_or_else(|e| e.into_inner());
    if map.len() >= 2048 && !map.contains_key(id) {
        map.clear();
    }
    map.insert(id.to_owned(), (len, mtime));
}

/// Skip re-hashing multi-100 MB RAW files when size and mtime still match import time.
/// Falls back to a full MD5 check whenever metadata changed or was evicted.
#[cfg_attr(not(target_os = "macos"), allow(dead_code))]
pub(crate) fn verify_raw_unchanged(path: &Path, expected_id: &str) -> Result<(), String> {
    let meta = fs::metadata(path).map_err(|e| e.to_string())?;
    let mtime = meta.modified().ok();
    if let Some(mtime) = mtime {
        let hit = raw_stats()
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .get(expected_id)
            .copied();
        if hit == Some((meta.len(), mtime)) {
            return Ok(());
        }
    }
    let digest = md5_file(path).map_err(|e| e.to_string())?;
    if !expected_id.ends_with(&digest) {
        return Err("RAW file changed since import. Re-import the current file.".into());
    }
    if let Some(mtime) = mtime {
        record_raw_stat(expected_id, meta.len(), mtime);
    }
    Ok(())
}

pub fn get_file_path(id: &str, ext: &str) -> PathBuf {
    tmpdir().join(format!("{id}.{ext}"))
}

fn md5_hex(data: &[u8]) -> String {
    hex::encode(Md5::digest(data))
}

/// Stream a file through MD5 (64 KiB buffer) without loading multi-100 MB RAW files into RAM.
pub(crate) fn md5_file(path: &Path) -> std::io::Result<String> {
    let mut file = fs::File::open(path)?;
    let mut hasher = Md5::new();
    let mut buf = [0u8; 65536];
    loop {
        let n = file.read(&mut buf)?;
        if n == 0 {
            break;
        }
        hasher.update(&buf[..n]);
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
    if header.starts_with(b"IIRO") || header.starts_with(b"IIRS") || header.starts_with(b"MMOR") {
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

    &bytes[8..12] == brand || bytes[16..box_end].chunks_exact(4).any(|b| b == brand)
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

    SUPPORTED_EXTS.contains(&ext).then(|| ext.to_string())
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

// A second import must not truncate an input being decoded by an existing job.
fn store_source(dest: &Path, content: &[u8]) -> io::Result<()> {
    use io::Write;
    if dest.is_file() {
        return Ok(());
    }
    let mut temp = tempfile::NamedTempFile::new_in(tmpdir())?;
    temp.write_all(content)?;
    match temp.persist_noclobber(dest) {
        Ok(_) => Ok(()),
        Err(e) if e.error.kind() == io::ErrorKind::AlreadyExists && dest.is_file() => Ok(()),
        Err(e) => Err(e.error),
    }
}

fn import_single_file(file: &Path) -> Vec<ImageFile> {
    let Some(ext) = sniff_ext(file) else {
        return Vec::new();
    };
    let path_str = file.to_string_lossy();

    // Keep RAW files in place: avoid copying 60–100+ MB into tmpdir and
    // preserve the real camera extension required by macOS ImageIO / CIRAWFilter.
    if ext == "raw" {
        let Ok(before) = fs::metadata(file) else {
            return Vec::new();
        };
        let Ok(content_hash) = md5_file(file) else {
            return Vec::new();
        };
        let id = format!("{}{}", md5_hex(path_str.as_bytes()), content_hash);
        let size = match fs::metadata(file) {
            Ok(after) => {
                if let (Ok(m1), Ok(m2)) = (before.modified(), after.modified()) {
                    if before.len() == after.len() && m1 == m2 {
                        record_raw_stat(&id, after.len(), m2);
                    }
                }
                after.len()
            }
            Err(_) => before.len(),
        };
        let original = path_str.into_owned();
        return vec![ImageFile {
            id,
            url: original.clone(),
            size,
            ext,
            original_name: original.clone(),
            source_preview_url: None,
            preview_url: None,
            poster_url: None,
            page_index: None,
            page_count: None,
            source_id: None,
            source_path: Some(original),
            is_hdr: Some(true),
        }];
    }

    let _permit = crate::resources::import(file.metadata().map_or(0, |m| m.len()));
    let Ok(content) = fs::read(file) else {
        return Vec::new();
    };

    let id = format!("{}{}", md5_hex(path_str.as_bytes()), md5_hex(&content));
    let size = content.len() as u64;

    let dest = get_file_path(&id, &ext);
    if let Err(err) = store_source(&dest, &content) {
        log::warn!("Failed to cache {}: {err}", file.display());
        return Vec::new();
    }

    if ext == "pdf" {
        let count = match crate::pdf::import(&id, content) {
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
                is_hdr: None,
            });
        }
        return pages;
    }

    let poster_url = crate::animation::poster(&content, &ext, &id).unwrap_or_else(|err| {
        log::warn!(
            "Could not read animation preview for {}: {err}",
            file.display()
        );
        None
    });
    let is_hdr = crate::color::probe_hdr_or_high_bit_depth(&content, &ext).then_some(true);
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
        is_hdr,
    }]
}

/// Port of `saveFilesTmp`: sniff, content-address, and copy into the tmp cache in parallel.
pub fn save_files_tmp(files: &[PathBuf]) -> Vec<ImageFile> {
    // Directories and explicit paths can overlap. Never write the same cache file twice.
    let mut seen = std::collections::HashSet::new();
    let unique: Vec<_> = files.iter().filter(|path| seen.insert(*path)).collect();
    io_pool().install(|| {
        unique
            .par_iter()
            .flat_map_iter(|file| import_single_file(file))
            .collect()
    })
}

fn io_pool() -> &'static rayon::ThreadPool {
    static POOL: OnceLock<rayon::ThreadPool> = OnceLock::new();
    POOL.get_or_init(|| {
        rayon::ThreadPoolBuilder::new()
            .num_threads(std::thread::available_parallelism().map_or(1, |n| n.get().min(3)))
            .thread_name(|n| format!("imagine-io-{n}"))
            .build()
            .expect("create file I/O pool")
    })
}

/// Port of `reext`: swap the extension of the original name,
/// preserving an already-matching extension's case.
pub fn reext(filename: &str, ext: &str) -> String {
    let path = Path::new(filename);
    let current = path.extension().map(|e| e.to_string_lossy().to_lowercase());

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
        assert!(sniff_raw_bytes(
            "cr3",
            b"\0\0\0\x18ftypcrx \0\0\0\x01isomcrx "
        ));
        assert!(sniff_raw_bytes(
            "cr3",
            b"\0\0\0\x18ftypisom\0\0\0\x01isomcrx "
        ));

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
                is_hdr: None,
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
                is_hdr: None,
            },
        ];

        let saved = save_files(&imgs, SaveType::NewDir, Some(dir.path()));
        assert_eq!(saved.len(), 2);
        assert_eq!(fs::read(dir.path().join("photo.png")).unwrap(), b"first");
        assert_eq!(
            fs::read(dir.path().join("photo(1).png")).unwrap(),
            b"second"
        );
        let mut aliases = imgs.clone();
        aliases[0].original_name = "A/Photo.jpg".into();
        let out = tempfile::tempdir().unwrap();
        let saved = save_files(&aliases, SaveType::NewDir, Some(out.path()));
        assert_eq!(saved.len(), 2);
        let mut contents: Vec<_> = fs::read_dir(out.path())
            .unwrap()
            .map(|e| fs::read(e.unwrap().path()).unwrap())
            .collect();
        contents.sort();
        assert_eq!(contents, [b"first".to_vec(), b"second".to_vec()]);

        for (i, ext) in ["jpg", "webp"].iter().enumerate() {
            aliases[i].original_name = out
                .path()
                .join(format!("same.{ext}"))
                .to_string_lossy()
                .into_owned();
        }
        assert_eq!(save_files(&aliases, SaveType::Over, None).len(), 2);
        assert_eq!(fs::read(out.path().join("same.png")).unwrap(), b"second");
        assert_eq!(save_files(&aliases, SaveType::NewName, None).len(), 2);
        assert_eq!(fs::read(out.path().join("same(1).png")).unwrap(), b"first");
        assert_eq!(fs::read(out.path().join("same(2).png")).unwrap(), b"second");
        fs::remove_file(src_a).unwrap();
        assert_eq!(save_files(&aliases[..1], SaveType::NewName, None).len(), 0);
        assert!(!out.path().join("same(3).png").exists());
    }

    #[test]
    fn raw_identity_covers_middle_of_large_files() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("test.dng");
        let mut data = vec![0; 512 * 1024];
        data[..4].copy_from_slice(b"II*\0");
        std::fs::write(&path, &data).unwrap();
        let before = super::md5_file(&path).unwrap();
        data[256 * 1024] = 1;
        std::fs::write(&path, &data).unwrap();
        assert_ne!(before, super::md5_file(&path).unwrap());
    }

    #[test]
    fn verify_raw_unchanged_uses_stat_cache_and_catches_changes() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("shot.dng");
        let mut data = vec![0; 128];
        data[..4].copy_from_slice(b"II*\0");
        std::fs::write(&path, &data).unwrap();

        let digest = super::md5_file(&path).unwrap();
        let id = format!("prefix{digest}");
        let meta = std::fs::metadata(&path).unwrap();
        super::record_raw_stat(&id, meta.len(), meta.modified().unwrap());
        assert!(super::verify_raw_unchanged(&path, &id).is_ok());

        // Different length invalidates stat cache and triggers MD5 check.
        data.push(7);
        std::fs::write(&path, &data).unwrap();
        assert!(super::verify_raw_unchanged(&path, &id).is_err());

        // Restoring original content after clearing cache succeeds via MD5 fallback.
        data.pop();
        std::fs::write(&path, &data).unwrap();
        super::raw_stats().lock().unwrap().remove(&id);
        assert!(super::verify_raw_unchanged(&path, &id).is_ok());
    }

    #[test]
    fn publish_copy_noclobber_avoids_collisions() {
        use std::io::Write;

        let dir = tempfile::tempdir().unwrap();
        let target = dir.path().join("photo.png");
        std::fs::write(&target, b"existing").unwrap();

        let mut temp = tempfile::NamedTempFile::new_in(dir.path()).unwrap();
        temp.write_all(b"new-content").unwrap();
        super::publish_copy_noclobber(&mut temp, &target).unwrap();

        assert_eq!(std::fs::read(&target).unwrap(), b"existing");
        assert_eq!(
            std::fs::read(dir.path().join("photo(1).png")).unwrap(),
            b"new-content"
        );
    }
}

fn is_noclobber_unsupported(err: &io::Error) -> bool {
    err.kind() == io::ErrorKind::Unsupported
        || (cfg!(unix) && matches!(err.raw_os_error(), Some(1 | 18 | 45 | 95)))
}

fn candidate_path(path: &Path, stem: &std::ffi::OsStr, index: u64) -> PathBuf {
    let mut candidate = path.to_owned();
    let mut name = stem.to_os_string();
    name.push(format!("({index})"));
    if let Some(ext) = path.extension() {
        name.push(".");
        name.push(ext);
    }
    candidate.set_file_name(name);
    candidate
}

// Fallback for filesystems like exFAT/FAT32 where persist_noclobber's hard link
// is unsupported. Uses O_CREAT | O_EXCL (`create_new(true)`) so aliases never clobber.
fn publish_copy_noclobber(temp: &mut tempfile::NamedTempFile, path: &Path) -> io::Result<()> {
    let stem = path.file_stem().unwrap_or_default();
    let mut candidate = path.to_owned();
    for index in 1u64.. {
        match fs::OpenOptions::new()
            .write(true)
            .create_new(true)
            .open(&candidate)
        {
            Ok(mut dst) => {
                use io::Write;
                let res = temp
                    .as_file_mut()
                    .seek(SeekFrom::Start(0))
                    .and_then(|_| io::copy(temp.as_file_mut(), &mut dst))
                    .and_then(|_| dst.flush());
                if let Err(err) = res {
                    drop(dst);
                    let _ = fs::remove_file(&candidate);
                    return Err(err);
                }
                return Ok(());
            }
            Err(e) if e.kind() == io::ErrorKind::AlreadyExists => {
                candidate = candidate_path(path, stem, index);
            }
            Err(e) => return Err(e),
        }
    }
    unreachable!()
}

// Publish a complete file without replacing any existing directory entry.
// Let the destination filesystem decide whether names alias (case, Unicode, etc.).
fn publish_new(mut temp: tempfile::NamedTempFile, path: &Path) -> io::Result<()> {
    let stem = path.file_stem().unwrap_or_default();
    let mut candidate = path.to_owned();
    for index in 1u64.. {
        match temp.persist_noclobber(&candidate) {
            Ok(_) => return Ok(()),
            Err(e) if e.error.kind() == io::ErrorKind::AlreadyExists => temp = e.file,
            Err(mut e) if is_noclobber_unsupported(&e.error) => {
                return publish_copy_noclobber(&mut e.file, path);
            }
            Err(e) => return Err(e.error),
        }
        candidate = candidate_path(path, stem, index);
    }
    unreachable!()
}

fn stage_new(
    image: &ImageFile,
    directory: Option<&Path>,
) -> io::Result<(tempfile::NamedTempFile, PathBuf)> {
    let mut path = PathBuf::from(reext(&image.original_name, &image.ext));
    if let Some(dir) = directory {
        path = dir.join(path.file_name().ok_or(io::ErrorKind::InvalidInput)?);
    }
    let mut src = fs::File::open(get_file_path(&image.id, &image.ext))?;
    let mut temp = tempfile::NamedTempFile::new_in(path.parent().unwrap_or(Path::new(".")))?;
    io::copy(&mut src, &mut temp)?;
    Ok((temp, path))
}

/// Keep overwrite order deterministic, even for aliases. For new files, stage
/// bounded batches in parallel and assign final names in input order.
pub fn save_files(
    images: &[ImageFile],
    save_type: SaveType,
    dirname: Option<&Path>,
) -> Vec<String> {
    let directory = match save_type {
        SaveType::NewDir if dirname.is_none() => return Vec::new(),
        SaveType::NewDir => dirname,
        SaveType::NewName => None,
        SaveType::Over | SaveType::SaveAs => {
            return images
                .iter()
                .filter_map(|image| {
                    let path = PathBuf::from(reext(&image.original_name, &image.ext));
                    save_file(image, &path)
                        .map_err(|e| log::error!("failed to save {}: {e}", path.display()))
                        .ok()
                        .map(|_| image.id.clone())
                })
                .collect();
        }
    };
    let mut saved = Vec::new();
    for batch in images.chunks(6) {
        let staged: Vec<_> = io_pool().install(|| {
            batch
                .par_iter()
                .map(|image| stage_new(image, directory))
                .collect()
        });
        for (image, result) in batch.iter().zip(staged) {
            match result.and_then(|(temp, path)| publish_new(temp, &path)) {
                Ok(()) => saved.push(image.id.clone()),
                Err(e) => log::error!("failed to save {}: {e}", image.original_name),
            }
        }
    }
    saved
}

pub fn save_file(image: &ImageFile, file_path: &Path) -> Result<(), String> {
    static OVERWRITE: Mutex<()> = Mutex::new(());
    let _lock = OVERWRITE.lock().unwrap_or_else(|e| e.into_inner());
    let src = get_file_path(&image.id, &image.ext);
    fs::copy(&src, file_path)
        .map(|_| ())
        .map_err(|e| e.to_string())
}
