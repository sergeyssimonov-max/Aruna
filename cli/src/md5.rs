//! MD5 (RFC 1321), streaming, no dependencies.
//!
//! Zenodo publishes an MD5 for every file in a record, so that is the digest a
//! downloaded archive can be checked against — the choice is the registry's,
//! not ours. Nothing here is security-sensitive: MD5 answers "did the bytes
//! arrive intact", not "did an adversary swap them".
//!
//! Hashing is incremental so the 71 MiB archive is digested as it streams to
//! disk, without a second pass over the file.

/// Bytes per compression block, as MD5 defines it.
const BLOCK: usize = 64;

/// Where the message length goes in the final block: the last eight bytes.
const LENGTH_AT: usize = BLOCK - 8;

/// Per-round left-rotation amounts.
const SHIFTS: [u32; 64] = [
    7, 12, 17, 22, 7, 12, 17, 22, 7, 12, 17, 22, 7, 12, 17, 22, //
    5, 9, 14, 20, 5, 9, 14, 20, 5, 9, 14, 20, 5, 9, 14, 20, //
    4, 11, 16, 23, 4, 11, 16, 23, 4, 11, 16, 23, 4, 11, 16, 23, //
    6, 10, 15, 21, 6, 10, 15, 21, 6, 10, 15, 21, 6, 10, 15, 21,
];

/// Round constants: `floor(abs(sin(i + 1)) * 2^32)`.
const SINE: [u32; 64] = [
    0xd76aa478, 0xe8c7b756, 0x242070db, 0xc1bdceee, 0xf57c0faf, 0x4787c62a, 0xa8304613, 0xfd469501,
    0x698098d8, 0x8b44f7af, 0xffff5bb1, 0x895cd7be, 0x6b901122, 0xfd987193, 0xa679438e, 0x49b40821,
    0xf61e2562, 0xc040b340, 0x265e5a51, 0xe9b6c7aa, 0xd62f105d, 0x02441453, 0xd8a1e681, 0xe7d3fbc8,
    0x21e1cde6, 0xc33707d6, 0xf4d50d87, 0x455a14ed, 0xa9e3e905, 0xfcefa3f8, 0x676f02d9, 0x8d2a4c8a,
    0xfffa3942, 0x8771f681, 0x6d9d6122, 0xfde5380c, 0xa4beea44, 0x4bdecfa9, 0xf6bb4b60, 0xbebfbc70,
    0x289b7ec6, 0xeaa127fa, 0xd4ef3085, 0x04881d05, 0xd9d4d039, 0xe6db99e5, 0x1fa27cf8, 0xc4ac5665,
    0xf4292244, 0x432aff97, 0xab9423a7, 0xfc93a039, 0x655b59c3, 0x8f0ccc92, 0xffeff47d, 0x85845dd1,
    0x6fa87e4f, 0xfe2ce6e0, 0xa3014314, 0x4e0811a1, 0xf7537e82, 0xbd3af235, 0x2ad7d2bb, 0xeb86d391,
];

/// Incremental MD5 state.
pub struct Md5 {
    state: [u32; 4],
    /// Total message length in bytes; the padding encodes it in bits.
    len: u64,
    /// Bytes of the block currently being filled.
    block: [u8; BLOCK],
    filled: usize,
}

impl Default for Md5 {
    fn default() -> Self {
        Self::new()
    }
}

impl Md5 {
    pub fn new() -> Self {
        Md5 {
            state: [0x6745_2301, 0xefcd_ab89, 0x98ba_dcfe, 0x1032_5476],
            len: 0,
            block: [0; BLOCK],
            filled: 0,
        }
    }

    /// Feed the next slice of the message. Any chunking gives the same digest.
    pub fn update(&mut self, mut data: &[u8]) {
        self.len = self.len.wrapping_add(data.len() as u64);

        if self.filled > 0 {
            let need = BLOCK - self.filled;
            let take = need.min(data.len());
            self.block[self.filled..self.filled + take].copy_from_slice(&data[..take]);
            self.filled += take;
            data = &data[take..];
            if self.filled < BLOCK {
                // Still short of a block, and `data` is now empty — keep the
                // partial block for the next call rather than falling through
                // to the tail below, which would overwrite it.
                return;
            }
            let block = self.block;
            self.compress(&block);
            self.filled = 0;
        }

        let (chunks, rest) = data.as_chunks::<BLOCK>();
        for chunk in chunks {
            self.compress(chunk);
        }

        self.block[..rest.len()].copy_from_slice(rest);
        self.filled = rest.len();
    }

    /// Finish the message and return the digest as lowercase hex.
    pub fn finish_hex(mut self) -> String {
        let bit_len = self.len.wrapping_mul(8);

        // Padding: a single 1 bit, zeroes, then the length in bits (LE).
        self.pad_byte(0x80);
        while self.filled != LENGTH_AT {
            self.pad_byte(0x00);
        }
        let len_bytes = bit_len.to_le_bytes();
        for b in len_bytes {
            self.pad_byte(b);
        }
        debug_assert_eq!(self.filled, 0, "padding must end on a block boundary");

        let mut hex = String::with_capacity(32);
        for word in self.state {
            for byte in word.to_le_bytes() {
                hex.push(nibble(byte >> 4));
                hex.push(nibble(byte & 0x0f));
            }
        }
        hex
    }

    /// Append one padding byte, compressing whenever a block completes.
    ///
    /// Padding is not part of the message, so `len` must not move here.
    fn pad_byte(&mut self, byte: u8) {
        self.block[self.filled] = byte;
        self.filled += 1;
        if self.filled == BLOCK {
            let block = self.block;
            self.compress(&block);
            self.filled = 0;
        }
    }

    /// One block through the four rounds of RFC 1321, section 3.4.
    ///
    /// The rounds differ in two ways only: how three of the four working words
    /// are mixed, and which message word each step reads. Both are chosen by
    /// the step number below, which is why this is one loop rather than four.
    fn compress(&mut self, block: &[u8; BLOCK]) {
        let mut m = [0u32; 16];
        for (word, bytes) in m.iter_mut().zip(block.as_chunks::<4>().0) {
            *word = u32::from_le_bytes(*bytes);
        }

        let [mut a, mut b, mut c, mut d] = self.state;
        // Walked rather than indexed: `SINE[i]` and `SHIFTS[i]` are a bounds
        // check apiece on the hottest line in the program, and the pair moves
        // in step with `i` anyway.
        for (i, (&sine, &shift)) in SINE.iter().zip(SHIFTS.iter()).enumerate() {
            // (F, G, H, I) of the RFC, and its message-word schedule.
            let (mix, index) = match i / 16 {
                0 => ((b & c) | (!b & d), i),
                1 => ((d & b) | (!d & c), (5 * i + 1) % 16),
                2 => (b ^ c ^ d, (3 * i + 5) % 16),
                _ => (c ^ (b | !d), (7 * i) % 16),
            };
            let mix = mix
                .wrapping_add(a)
                .wrapping_add(sine)
                .wrapping_add(m[index]);
            a = d;
            d = c;
            c = b;
            b = b.wrapping_add(mix.rotate_left(shift));
        }

        self.state[0] = self.state[0].wrapping_add(a);
        self.state[1] = self.state[1].wrapping_add(b);
        self.state[2] = self.state[2].wrapping_add(c);
        self.state[3] = self.state[3].wrapping_add(d);
    }
}

fn nibble(v: u8) -> char {
    char::from(if v < 10 { b'0' + v } else { b'a' + (v - 10) })
}

/// Stream a file through MD5, without holding it in memory.
///
/// The archive is 71 MiB and [`md5_hex`] takes a slice, so every caller that
/// wanted the digest of a file wrote this loop instead. There were three: the
/// cache checking what it holds, the export naming the archive in its manifest,
/// and the example that proves nothing was distorted. Three loops is three
/// chances to pick a different buffer size and wonder why the numbers differ.
///
/// The export no longer opens a path to be digested — it hashes the handle it
/// already reads the entries from, through `md5_stream` — so what is left
/// here are the callers that have a path and nothing else.
pub fn md5_file(path: &std::path::Path) -> std::io::Result<String> {
    use std::io::Read as _;
    let mut file = std::fs::File::open(path)?;
    digest_from(|buf| file.read(buf))
}

/// The same digest over a reader, for a caller that has one open already.
///
/// Reads to the end from wherever the reader stands: a file handle is rewound
/// by its owner, who is the one who knows what else it is for.
pub(crate) fn md5_stream(
    mut reader: impl std::io::Read,
    path: &std::path::Path,
    job: &crate::job::Job<'_>,
    phase: crate::job::Phase,
) -> crate::error::Result<String> {
    digest_from(|buf| {
        job.check(phase)?;
        reader
            .read(buf)
            .map_err(|source| crate::error::ArunaError::Io {
                path: path.to_owned(),
                source,
            })
    })
}

fn digest_from<E>(mut read_chunk: impl FnMut(&mut [u8]) -> Result<usize, E>) -> Result<String, E> {
    let mut digest = Md5::new();
    let mut buf = [0u8; 64 * 1024];
    loop {
        let read = read_chunk(&mut buf)?;
        if read == 0 {
            break;
        }
        digest.update(&buf[..read]);
    }
    Ok(digest.finish_hex())
}

/// Digest a whole slice at once.
pub fn md5_hex(data: &[u8]) -> String {
    let mut h = Md5::new();
    h.update(data);
    h.finish_hex()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn cancellation_between_archive_chunks_stops_before_the_next_read() {
        use crate::job::{Cancel, Job, Phase};
        struct OneChunk<'a>(&'a Cancel);
        impl std::io::Read for OneChunk<'_> {
            fn read(&mut self, buf: &mut [u8]) -> std::io::Result<usize> {
                assert!(!self.0.is_cancelled(), "прочитан второй блок после отмены");
                self.0.cancel();
                buf.fill(1);
                Ok(buf.len())
            }
        }
        for phase in [Phase::Obtaining, Phase::Parsing, Phase::Exporting] {
            let cancel = Cancel::new();
            let job = Job::new(&crate::progress::Silent, &cancel);
            let result = md5_stream(
                OneChunk(&cancel),
                std::path::Path::new("archive.zip"),
                &job,
                phase,
            );
            assert!(
                matches!(result, Err(crate::error::ArunaError::Cancelled { phase: at }) if at == phase)
            );
        }
    }

    /// The test suite from RFC 1321, appendix A.5.
    #[test]
    fn rfc1321_vectors() {
        assert_eq!(md5_hex(b""), "d41d8cd98f00b204e9800998ecf8427e");
        assert_eq!(md5_hex(b"a"), "0cc175b9c0f1b6a831c399e269772661");
        assert_eq!(md5_hex(b"abc"), "900150983cd24fb0d6963f7d28e17f72");
        assert_eq!(
            md5_hex(b"message digest"),
            "f96b697d7cb7938d525a2f31aaf161d0"
        );
        assert_eq!(
            md5_hex(b"abcdefghijklmnopqrstuvwxyz"),
            "c3fcd3d76192e4007dfb496cca67e13b"
        );
        assert_eq!(
            md5_hex(b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789"),
            "d174ab98d277d9f5a5611c2c9f419d9f"
        );
        assert_eq!(
            md5_hex(
                b"12345678901234567890123456789012345678901234567890123456789012345678901234567890"
            ),
            "57edf4a22be3c955ac49da2e2107b67a"
        );
    }

    /// Chunking must not change the digest — the download feeds 64 KiB reads,
    /// which never line up with the 64-byte block boundary.
    #[test]
    fn chunking_does_not_change_digest() {
        let data: Vec<u8> = (0..10_000u32).map(|i| (i % 251) as u8).collect();
        let one_shot = md5_hex(&data);

        for chunk in [1usize, 7, 63, 64, 65, 1000] {
            let mut h = Md5::new();
            for part in data.chunks(chunk) {
                h.update(part);
            }
            assert_eq!(h.finish_hex(), one_shot, "chunk size {chunk}");
        }
    }

    /// Lengths around the padding boundary (55/56/57 mod 64) are where naive
    /// implementations break.
    #[test]
    fn padding_boundaries() {
        for len in [54usize, 55, 56, 57, 63, 64, 65, 119, 120, 128] {
            let data = vec![b'x'; len];
            let mut h = Md5::new();
            for part in data.chunks(9) {
                h.update(part);
            }
            assert_eq!(h.finish_hex(), md5_hex(&data), "length {len}");
        }
    }
}
