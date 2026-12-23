use img_parts::{Bytes, DynImage, ImageEXIF, ImageICC};

/// Coding-independent code points (ITU-T H.273 / `cICP` / `nclx`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Cicp {
    pub color_primaries: u8,
    pub transfer_characteristics: u8,
    pub matrix_coefficients: u8,
    pub full_range: bool,
}

impl Cicp {
    pub fn is_pq(self) -> bool {
        self.transfer_characteristics == 16
    }

    pub fn is_hlg(self) -> bool {
        self.transfer_characteristics == 18
    }

    pub fn is_hdr(self) -> bool {
        self.is_pq() || self.is_hlg()
    }

    pub fn is_specified(self) -> bool {
        self.color_primaries != 2 || self.transfer_characteristics != 2
    }
}

/// EXIF + ICC + CICP payloads carried from the decoded source to the encoded output.
#[derive(Default, Clone)]
pub struct Meta {
    pub icc: Option<Bytes>,
    pub exif: Option<Bytes>,
    pub cicp: Option<Cicp>,
}

impl Meta {
    pub fn is_empty(&self) -> bool {
        self.icc.is_none() && self.exif.is_none() && self.cicp.is_none()
    }
}

/// Extract metadata from jpg/png/webp containers (img-parts auto-detects).
/// Other formats (bmp) simply have none to preserve.
pub fn extract(bytes: &[u8]) -> Meta {
    match DynImage::from_bytes(Bytes::copy_from_slice(bytes)) {
        Ok(Some(img)) => Meta {
            icc: img.icc_profile(),
            exif: img.exif(),
            cicp: None,
        },
        _ => Meta::default(),
    }
}

/// Re-embed metadata into a freshly encoded jpg/png/webp payload.
pub fn embed(encoded: Vec<u8>, meta: &Meta) -> Vec<u8> {
    if meta.icc.is_none() && meta.exif.is_none() {
        return encoded;
    }

    let bytes = Bytes::from(encoded);
    match DynImage::from_bytes(bytes.clone()) {
        Ok(Some(mut img)) => {
            if meta.icc.is_some() {
                img.set_icc_profile(meta.icc.clone());
            }
            if meta.exif.is_some() {
                img.set_exif(meta.exif.clone());
            }

            let mut out = Vec::new();
            if img.encoder().write_to(&mut out).is_ok() {
                out
            } else {
                bytes.to_vec()
            }
        }
        _ => bytes.to_vec(),
    }
}
