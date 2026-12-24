//! Compression for byte blobs a will stores that tend to be repetitive
//! (issue #924), e.g. padded memos, zeroed scratch buffers, or
//! highly-repeated placeholder data in test fixtures and fuzz corpora.
//!
//! # Algorithm
//!
//! Byte-oriented run-length encoding (RLE): the encoded stream is a sequence
//! of `(run_length: u8, byte: u8)` pairs, each run at most 255 bytes long. It
//! is `no_std`-friendly, needs no lookup tables or dictionaries (unlike
//! LZ77/Huffman), and its cost is linear and bounded — important inside a
//! Soroban contract's fixed compute budget. It only shrinks data with long
//! repeated runs; see [`compress`]'s doc for when it instead grows the data
//! and is skipped.
//!
//! # Size reduction
//!
//! Worst case (no repeated bytes) the encoding is exactly 2x the input size,
//! since every byte becomes a `(1, byte)` pair. [`compress`] therefore always
//! compares the encoded size against the original and returns the original,
//! tagged as stored rather than compressed, whenever encoding would not
//! shrink it — callers never pay the 2x penalty for incompressible data.
//! Highly repetitive data (e.g. 1000 zero bytes) compresses to a small
//! constant number of run pairs.

use soroban_sdk::{Bytes, Env};

use crate::errors::WillError;

/// Tag byte written first so [`decompress`] knows whether the remaining bytes
/// are a literal copy or an RLE-encoded stream.
const TAG_STORED: u8 = 0;
const TAG_RLE: u8 = 1;

/// Compresses `data` with run-length encoding, falling back to storing it
/// uncompressed (with a 1-byte tag overhead) whenever RLE would not shrink
/// it. The result is always decodable by [`decompress`] regardless of which
/// path was taken.
pub fn compress(env: &Env, data: &Bytes) -> Bytes {
    let encoded = rle_encode(env, data);

    // +1 for the stored-path's tag byte, so the comparison is apples-to-apples.
    if encoded.len() + 1 < data.len() + 1 {
        let mut out = Bytes::new(env);
        out.push_back(TAG_RLE);
        out.append(&encoded);
        out
    } else {
        let mut out = Bytes::new(env);
        out.push_back(TAG_STORED);
        out.append(data);
        out
    }
}

/// Reverses [`compress`]. Returns [`WillError::DecompressionFailed`] if
/// `blob` is empty, carries an unrecognized tag, or its RLE stream is
/// malformed (an odd number of trailing bytes — every run is a
/// `(length, byte)` pair).
pub fn decompress(env: &Env, blob: &Bytes) -> Result<Bytes, WillError> {
    if blob.is_empty() {
        return Err(WillError::DecompressionFailed);
    }

    let tag = blob.get(0).ok_or(WillError::DecompressionFailed)?;
    let body = blob.slice(1..blob.len());

    match tag {
        TAG_STORED => Ok(body),
        TAG_RLE => rle_decode(env, &body),
        _ => Err(WillError::DecompressionFailed),
    }
}

/// Encodes `data` as a sequence of `(run_length, byte)` pairs, each run
/// capped at 255 repeats (splitting longer runs across multiple pairs).
fn rle_encode(env: &Env, data: &Bytes) -> Bytes {
    let mut out = Bytes::new(env);
    let len = data.len();
    if len == 0 {
        return out;
    }

    let mut i: u32 = 0;
    while i < len {
        let current = data.get(i).unwrap_or(0);
        let mut run_len: u32 = 1;
        while i + run_len < len && run_len < 255 && data.get(i + run_len) == Some(current) {
            run_len += 1;
        }
        out.push_back(run_len as u8);
        out.push_back(current);
        i += run_len;
    }
    out
}

/// Decodes an RLE stream produced by [`rle_encode`].
fn rle_decode(env: &Env, encoded: &Bytes) -> Result<Bytes, WillError> {
    if !encoded.len().is_multiple_of(2) {
        return Err(WillError::DecompressionFailed);
    }

    let mut out = Bytes::new(env);
    let mut i: u32 = 0;
    while i < encoded.len() {
        let run_len = encoded.get(i).ok_or(WillError::DecompressionFailed)?;
        let byte = encoded.get(i + 1).ok_or(WillError::DecompressionFailed)?;
        if run_len == 0 {
            return Err(WillError::DecompressionFailed);
        }
        for _ in 0..run_len {
            out.push_back(byte);
        }
        i += 2;
    }
    Ok(out)
}

#[cfg(test)]
mod tests {
    use super::*;
    use soroban_sdk::Env;

    #[test]
    fn roundtrips_repetitive_data() {
        let env = Env::default();
        let data = Bytes::from_slice(&env, &[0u8; 500]);
        let compressed = compress(&env, &data);
        assert!(compressed.len() < data.len());
        let decompressed = decompress(&env, &compressed).unwrap();
        assert_eq!(decompressed, data);
    }

    #[test]
    fn roundtrips_incompressible_data_without_growing_much() {
        let env = Env::default();
        let bytes: Vec<u8> = (0u8..=255u8).collect();
        let data = Bytes::from_slice(&env, &bytes);
        let compressed = compress(&env, &data);
        // Stored path: original + 1 tag byte, never the 2x RLE blowup.
        assert_eq!(compressed.len(), data.len() + 1);
        let decompressed = decompress(&env, &compressed).unwrap();
        assert_eq!(decompressed, data);
    }

    #[test]
    fn roundtrips_empty_data() {
        let env = Env::default();
        let data = Bytes::new(&env);
        let compressed = compress(&env, &data);
        let decompressed = decompress(&env, &compressed).unwrap();
        assert_eq!(decompressed, data);
    }

    #[test]
    fn roundtrips_run_longer_than_255() {
        let env = Env::default();
        let data = Bytes::from_slice(&env, &[7u8; 600]);
        let compressed = compress(&env, &data);
        let decompressed = decompress(&env, &compressed).unwrap();
        assert_eq!(decompressed, data);
        assert!(compressed.len() < data.len());
    }

    #[test]
    fn rejects_empty_blob() {
        let env = Env::default();
        let blob = Bytes::new(&env);
        assert_eq!(decompress(&env, &blob), Err(WillError::DecompressionFailed));
    }

    #[test]
    fn rejects_unknown_tag() {
        let env = Env::default();
        let mut blob = Bytes::new(&env);
        blob.push_back(99);
        blob.push_back(1);
        assert_eq!(decompress(&env, &blob), Err(WillError::DecompressionFailed));
    }

    #[test]
    fn rejects_malformed_rle_stream() {
        let env = Env::default();
        let mut blob = Bytes::new(&env);
        blob.push_back(TAG_RLE);
        blob.push_back(3); // run length with no following byte
        assert_eq!(decompress(&env, &blob), Err(WillError::DecompressionFailed));
    }
}
