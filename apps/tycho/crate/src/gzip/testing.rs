//! Gzip files made for the tests, by hand around `miniz_oxide`'s deflate,
//! so each can be odd in one way.

use miniz_oxide::deflate::compress_to_vec;

/// A member of `bytes`, with the header `gzip` writes from a pipe.
pub fn member(bytes: &[u8]) -> Vec<u8> {
    with_header(&[0x1F, 0x8B, 8, 0, 0, 0, 0, 0, 0, 3], bytes)
}

/// A member of `bytes` after `header`.
pub fn with_header(header: &[u8], bytes: &[u8]) -> Vec<u8> {
    [header, &compress_to_vec(bytes, 6), &trailer(bytes)].concat()
}

/// The 8 bytes after a member's deflate stream.
pub fn trailer(bytes: &[u8]) -> [u8; 8] {
    let mut trailer = [0; 8];
    trailer[..4].copy_from_slice(&crc32fast::hash(bytes).to_le_bytes());
    trailer[4..].copy_from_slice(&(bytes.len() as u32).to_le_bytes());
    trailer
}

/// `count` JSON lines, no two alike.
pub fn lines(count: usize) -> Vec<u8> {
    (0..count)
        .map(|n| format!("{{\"id\":{n},\"name\":\"row {}\"}}\n", n * 7919 % 10_007))
        .collect::<String>()
        .into_bytes()
}
