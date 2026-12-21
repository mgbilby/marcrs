//! Compressed input: gzip and zstd.
//!
//! Off by default, and off is the honest default: a decompressor is a
//! dependency, and this crate's promise is that a checkout builds with
//! nothing fetched.  Enable a feature and you get that one decoder; enable
//! neither and the crate is still dependency-free.
//!
//! ```toml
//! marcrs = { version = "0.1", features = ["gzip", "zstd"] }
//! ```
//!
//! Both decoders are pure Rust and build for wasm32 — no C, no `unsafe` in
//! this crate's own code.  Magic-byte sniffing means a caller with both
//! features on does not have to know which file it was handed:
//!
//! ```no_run
//! # #[cfg(any(feature = "gzip", feature = "zstd"))]
//! # fn main() -> marcrs::record::Result<()> {
//! let bytes = std::fs::read("bibs.mrc.gz").expect("read");
//! let text = marcrs::compress::decompress(&bytes)?;
//! # let _ = text;
//! # Ok(())
//! # }
//! # #[cfg(not(any(feature = "gzip", feature = "zstd")))]
//! # fn main() {}
//! ```

use crate::record::{MarcError, Result};

/// The two bytes every gzip member starts with.
pub const GZIP_MAGIC: [u8; 2] = [0x1f, 0x8b];

/// The four bytes every zstd frame starts with.
pub const ZSTD_MAGIC: [u8; 4] = [0x28, 0xb5, 0x2f, 0xfd];

/// Whether `bytes` begins with the gzip magic number.
pub fn is_gzip(bytes: &[u8]) -> bool {
    bytes.len() >= 2 && bytes[..2] == GZIP_MAGIC
}

/// Whether `bytes` begins with the zstd frame magic number.
pub fn is_zstd(bytes: &[u8]) -> bool {
    bytes.len() >= 4 && bytes[..4] == ZSTD_MAGIC
}

/// Decompress `bytes`, sniffing gzip or zstd by its magic number.
///
/// With neither feature enabled this returns the input untouched, so code
/// that calls it compiles either way; `Compressed::Unknown` is reported only
/// when a feature that could have handled the input is missing.
pub fn decompress(bytes: &[u8]) -> Result<Vec<u8>> {
    if is_gzip(bytes) {
        return gunzip(bytes);
    }
    if is_zstd(bytes) {
        return unzstd(bytes);
    }
    Ok(bytes.to_vec())
}

/// Decompress a gzip member, or every member of a multi-member file.
#[cfg(feature = "gzip")]
pub fn gunzip(bytes: &[u8]) -> Result<Vec<u8>> {
    use std::io::Read as _;
    let mut out = Vec::new();
    flate2::read::MultiGzDecoder::new(bytes)
        .read_to_end(&mut out)
        .map_err(|e| MarcError::Malformed(format!("gzip: {e}")))?;
    Ok(out)
}

/// Decompress a gzip member; without the `gzip` feature, an error saying so.
#[cfg(not(feature = "gzip"))]
pub fn gunzip(_bytes: &[u8]) -> Result<Vec<u8>> {
    Err(MarcError::Malformed(
        "gzip input needs the `gzip` feature".to_string(),
    ))
}

/// Compress `bytes` as gzip, for tests and for rewriting a round trip.
#[cfg(feature = "gzip")]
pub fn gzip(bytes: &[u8]) -> Result<Vec<u8>> {
    use std::io::Write as _;
    let mut encoder = flate2::write::GzEncoder::new(Vec::new(), flate2::Compression::default());
    encoder
        .write_all(bytes)
        .map_err(|e| MarcError::Malformed(format!("gzip: {e}")))?;
    encoder
        .finish()
        .map_err(|e| MarcError::Malformed(format!("gzip: {e}")))
}

/// Decompress a zstd frame.
#[cfg(feature = "zstd")]
pub fn unzstd(bytes: &[u8]) -> Result<Vec<u8>> {
    use std::io::Read as _;
    let mut out = Vec::new();
    ruzstd::decoding::StreamingDecoder::new(bytes)
        .map_err(|e| MarcError::Malformed(format!("zstd: {e}")))?
        .read_to_end(&mut out)
        .map_err(|e| MarcError::Malformed(format!("zstd: {e}")))?;
    Ok(out)
}

/// Decompress a zstd frame; without the `zstd` feature, an error saying so.
#[cfg(not(feature = "zstd"))]
pub fn unzstd(_bytes: &[u8]) -> Result<Vec<u8>> {
    Err(MarcError::Malformed(
        "zstd input needs the `zstd` feature".to_string(),
    ))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn sniffs_magic_numbers() {
        assert!(is_gzip(&[0x1f, 0x8b, 0x08]));
        assert!(!is_gzip(&[0x1f]));
        assert!(is_zstd(&ZSTD_MAGIC));
        assert!(!is_zstd(&[0x28, 0xb5]));
        assert!(!is_gzip(b"00000nam"));
    }

    #[test]
    fn plain_input_passes_through() {
        assert_eq!(decompress(b"00000nam").unwrap(), b"00000nam");
    }

    #[cfg(feature = "gzip")]
    #[test]
    fn round_trips_gzip() {
        let data = b"00000nam a2200000 a 4500\x1e";
        let packed = gzip(data).unwrap();
        assert!(is_gzip(&packed));
        assert_eq!(gunzip(&packed).unwrap(), data);
        assert_eq!(decompress(&packed).unwrap(), data);
    }

    #[cfg(feature = "gzip")]
    #[test]
    fn reports_bad_gzip() {
        assert!(gunzip(&[0x1f, 0x8b, 0xff, 0xff]).is_err());
    }

    #[cfg(feature = "zstd")]
    #[test]
    fn decompresses_a_zstd_frame() {
        let packed = include_bytes!("../tests/data/sample_utf8.mrc.zst");
        let plain = include_bytes!("../tests/data/sample_utf8.mrc");
        assert!(is_zstd(packed));
        assert_eq!(unzstd(packed).unwrap(), plain);
        assert_eq!(decompress(packed).unwrap(), plain);
    }

    #[cfg(feature = "zstd")]
    #[test]
    fn reports_bad_zstd() {
        let mut broken = ZSTD_MAGIC.to_vec();
        broken.extend_from_slice(&[0, 0, 0, 0]);
        assert!(unzstd(&broken).is_err());
    }
}
