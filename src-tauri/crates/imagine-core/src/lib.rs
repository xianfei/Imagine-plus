mod cache;
pub mod animation;
pub mod codecs;
pub mod color;
pub mod config_store;
pub mod files;
pub mod heic;
pub mod metadata;
pub mod native_decode;
pub mod pdf;
pub mod pipeline;
mod resources;
pub mod types;

/// In-flight jobs keep their own Arc, so dropping cached frames is safe even
/// when the operating system reports memory pressure during a conversion.
pub fn clear_memory_cache() {
    pdf::DOCUMENTS.clear();
    pipeline::clear_frames();
}
