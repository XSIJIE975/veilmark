//! The payload envelope.
//!
//! ```text
//! ┌───────┬─────────┬────────┬──────────────────────┬────────┐
//! │ magic │ version │  len   │ payload (class size) │ CRC-16 │
//! │ 16 b  │  8 b    │ 16 b   │ 64 … 2048 b          │ 16 b   │
//! └───────┴─────────┴────────┴──────────────────────┴────────┘
//! ```
//!
//! The envelope is encoded with the rate-½ convolutional code, so the
//! *coded* length of a class is fixed and the decoder can discover the class
//! by trying each one that fits the image and keeping the first whose CRC
//! validates. `len` tells how many payload bytes are real; the rest of the
//! field is zero padding.

use crate::conv;
use crate::crc::crc16;
use std::fmt;

/// Sync word: ASCII "VM". Doubles the CRC's rejection power on clean images.
pub const MAGIC: u16 = 0x564D;
/// Envelope format version this library writes.
pub const VERSION: u8 = 2;
/// Oldest envelope version the decoder still accepts: version 1 images
/// (written before the neutral-content format) remain readable.
const MIN_VERSION: u8 = 1;
/// `magic + version + len`, in bits.
pub const HEADER_BITS: usize = 16 + 8 + 16;
/// CRC field, in bits.
pub const CRC_BITS: usize = 16;
/// Largest payload that fits any class.
pub const MAX_PAYLOAD_BYTES: usize = 256;

/// Payload capacity classes. The embedder picks the smallest class that
/// holds the payload (more repeats per coded bit); the extractor tries
/// them in ascending order.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum PayloadClass {
    /// Up to 8 payload bytes.
    S8 = 8,
    /// Up to 16 payload bytes.
    S16 = 16,
    /// Up to 32 payload bytes.
    S32 = 32,
    /// Up to 64 payload bytes.
    S64 = 64,
    /// Up to 128 payload bytes.
    S128 = 128,
    /// Up to 256 payload bytes.
    S256 = 256,
}

impl PayloadClass {
    /// All classes, ascending.
    pub const ALL: [PayloadClass; 6] = [
        PayloadClass::S8,
        PayloadClass::S16,
        PayloadClass::S32,
        PayloadClass::S64,
        PayloadClass::S128,
        PayloadClass::S256,
    ];

    /// Payload bytes the class can carry.
    #[must_use]
    pub const fn payload_bytes(self) -> usize {
        self as usize
    }

    /// Envelope size before coding, in bits.
    #[must_use]
    pub const fn info_bits(self) -> usize {
        HEADER_BITS + 8 * self.payload_bytes() + CRC_BITS
    }

    /// Coded bits after the rate-½ convolutional code (incl. tail).
    #[must_use]
    pub const fn coded_bits(self) -> usize {
        2 * (self.info_bits() + conv::TAIL)
    }

    /// Smallest class that holds `len` bytes, if any.
    #[must_use]
    pub fn for_len(len: usize) -> Option<PayloadClass> {
        if len == 0 {
            return None;
        }
        Self::ALL.iter().copied().find(|c| c.payload_bytes() >= len)
    }

    /// Class whose envelope has exactly `info_bits` bits.
    #[must_use]
    pub fn from_info_bits(info_bits: usize) -> Option<PayloadClass> {
        Self::ALL
            .iter()
            .copied()
            .find(|c| c.info_bits() == info_bits)
    }

    /// Human-readable label, e.g. `"S32"`.
    #[must_use]
    pub const fn label(self) -> &'static str {
        match self {
            PayloadClass::S8 => "S8",
            PayloadClass::S16 => "S16",
            PayloadClass::S32 => "S32",
            PayloadClass::S64 => "S64",
            PayloadClass::S128 => "S128",
            PayloadClass::S256 => "S256",
        }
    }
}

impl fmt::Display for PayloadClass {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.label())
    }
}

/// Why an envelope was rejected.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[non_exhaustive]
pub enum EnvelopeError {
    /// Bit count does not match any class.
    BadLength,
    /// Sync word mismatch.
    BadMagic,
    /// Unsupported version.
    BadVersion,
    /// `len` is zero or exceeds the class size.
    BadLengthField,
    /// CRC mismatch.
    Crc,
}

/// Serialises `payload` into envelope bits for `class` (MSB-first within
/// every field and byte).
///
/// # Panics
/// Panics if `payload.len() > class.payload_bytes()` — callers select the
/// class with [`PayloadClass::for_len`].
#[must_use]
pub fn build_info_bits(payload: &[u8], class: PayloadClass) -> Vec<u8> {
    assert!(
        payload.len() <= class.payload_bytes(),
        "payload larger than class"
    );
    let mut bytes = Vec::with_capacity(class.info_bits() / 8);
    bytes.extend_from_slice(&MAGIC.to_be_bytes());
    bytes.push(VERSION);
    bytes.extend_from_slice(&(payload.len() as u16).to_be_bytes());
    bytes.extend_from_slice(payload);
    bytes.resize(bytes.len() + (class.payload_bytes() - payload.len()), 0);
    let crc = crc16(&bytes);
    bytes.extend_from_slice(&crc.to_be_bytes());
    bytes_to_bits(&bytes)
}

/// Parses and validates envelope bits. Returns the payload and its class.
///
/// # Errors
/// Any structural problem or a CRC mismatch yields [`EnvelopeError`]; the
/// caller treats every variant as "this class did not decode".
pub fn parse_info_bits(bits: &[u8]) -> std::result::Result<(Vec<u8>, PayloadClass), EnvelopeError> {
    let (len, class) = match read_header(bits) {
        Header::Valid { len, class } => (len, class),
        Header::Invalid(e) => return Err(e),
    };
    let bytes = bits_to_bytes(bits);
    let body_len = bytes.len() - 2;
    let crc = u16::from_be_bytes([bytes[body_len], bytes[body_len + 1]]);
    if crc16(&bytes[..body_len]) != crc {
        return Err(EnvelopeError::Crc);
    }
    Ok((bytes[5..5 + len].to_vec(), class))
}

/// The envelope header without the CRC gate: `Some((declared_len, class))`
/// when the magic, version and length field are all plausible.
///
/// Used by best-effort reads to rank candidate classes: a wrong class hits a
/// valid header with probability ≈ 2⁻¹⁶, so this is a much stronger signal
/// than the mean soft metric, which is not comparable across classes.
#[must_use]
pub fn peek_header(bits: &[u8]) -> Option<(usize, PayloadClass)> {
    match read_header(bits) {
        Header::Valid { len, class } => Some((len, class)),
        Header::Invalid(_) => None,
    }
}

enum Header {
    Valid { len: usize, class: PayloadClass },
    Invalid(EnvelopeError),
}

fn read_header(bits: &[u8]) -> Header {
    let Some(class) = PayloadClass::from_info_bits(bits.len()) else {
        return Header::Invalid(EnvelopeError::BadLength);
    };
    let bytes = bits_to_bytes(bits);
    if u16::from_be_bytes([bytes[0], bytes[1]]) != MAGIC {
        return Header::Invalid(EnvelopeError::BadMagic);
    }
    if bytes[2] < MIN_VERSION || bytes[2] > VERSION {
        return Header::Invalid(EnvelopeError::BadVersion);
    }
    let len = u16::from_be_bytes([bytes[3], bytes[4]]) as usize;
    if len == 0 || len > class.payload_bytes() {
        return Header::Invalid(EnvelopeError::BadLengthField);
    }
    Header::Valid { len, class }
}

/// Bytes → bits, most significant bit first.
#[must_use]
pub fn bytes_to_bits(bytes: &[u8]) -> Vec<u8> {
    let mut bits = Vec::with_capacity(bytes.len() * 8);
    for &b in bytes {
        for k in (0..8).rev() {
            bits.push((b >> k) & 1);
        }
    }
    bits
}

/// Bits → bytes, most significant bit first. Trailing bits that do not fill
/// a byte are dropped.
#[must_use]
pub fn bits_to_bytes(bits: &[u8]) -> Vec<u8> {
    let mut out = Vec::with_capacity(bits.len() / 8);
    for chunk in bits.chunks_exact(8) {
        let mut v = 0u8;
        for &b in chunk {
            v = (v << 1) | (b & 1);
        }
        out.push(v);
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn class_table() {
        let expect = [
            (
                PayloadClass::S8,
                8usize,
                8 * 8 + 40 + 16,
                2 * (8 * 8 + 40 + 16 + 6),
            ),
            (PayloadClass::S16, 16, 16 * 8 + 56, 2 * (16 * 8 + 56 + 6)),
            (PayloadClass::S32, 32, 32 * 8 + 56, 2 * (32 * 8 + 56 + 6)),
            (PayloadClass::S64, 64, 64 * 8 + 56, 2 * (64 * 8 + 56 + 6)),
            (
                PayloadClass::S128,
                128,
                128 * 8 + 56,
                2 * (128 * 8 + 56 + 6),
            ),
            (
                PayloadClass::S256,
                256,
                256 * 8 + 56,
                2 * (256 * 8 + 56 + 6),
            ),
        ];
        for (c, bytes, info, coded) in expect {
            assert_eq!(c.payload_bytes(), bytes);
            assert_eq!(c.info_bits(), info, "{c}");
            assert_eq!(c.coded_bits(), coded, "{c}");
            assert_eq!(PayloadClass::from_info_bits(info), Some(c));
        }
    }

    #[test]
    fn for_len_picks_smallest() {
        assert_eq!(PayloadClass::for_len(0), None);
        assert_eq!(PayloadClass::for_len(1), Some(PayloadClass::S8));
        assert_eq!(PayloadClass::for_len(8), Some(PayloadClass::S8));
        assert_eq!(PayloadClass::for_len(9), Some(PayloadClass::S16));
        assert_eq!(PayloadClass::for_len(200), Some(PayloadClass::S256));
        assert_eq!(PayloadClass::for_len(257), None);
    }

    #[test]
    fn envelope_roundtrip_every_class() {
        for class in PayloadClass::ALL {
            let n = class.payload_bytes();
            let payload: Vec<u8> = (0..n).map(|i| (i * 37 + 11) as u8).collect();
            let bits = build_info_bits(&payload, class);
            assert_eq!(bits.len(), class.info_bits());
            let (back, c) = parse_info_bits(&bits).unwrap();
            assert_eq!(c, class);
            assert_eq!(back, payload);
            // Partial fill keeps the declared length.
            let short = &payload[..n / 2 + 1];
            let bits = build_info_bits(short, class);
            let (back, _) = parse_info_bits(&bits).unwrap();
            assert_eq!(back, short);
        }
    }

    #[test]
    fn every_single_bit_flip_is_rejected() {
        let bits = build_info_bits(b"id-0000001", PayloadClass::S16);
        for i in 0..bits.len() {
            let mut copy = bits.clone();
            copy[i] ^= 1;
            assert!(parse_info_bits(&copy).is_err(), "flip at {i} accepted");
        }
    }

    #[test]
    fn peek_header_ignores_crc_but_needs_a_plausible_header() {
        let bits = build_info_bits(b"id-0000001", PayloadClass::S16);
        assert_eq!(peek_header(&bits), Some((10, PayloadClass::S16)));

        // A damaged payload or CRC still leaves a usable header: that is the
        // signal best-effort reads rank candidate classes by.
        for i in [5 * 8, bits.len() - 1] {
            let mut copy = bits.clone();
            copy[i] ^= 1;
            assert_eq!(peek_header(&copy), Some((10, PayloadClass::S16)), "bit {i}");
        }

        // Magic, version and the length field must be plausible. (Flipping
        // the low length bit would only change 10 to 11, still plausible.)
        for i in [0, 15, 16, 24] {
            let mut copy = bits.clone();
            copy[i] ^= 1;
            assert!(peek_header(&copy).is_none(), "bit {i}");
        }
        assert!(peek_header(&[0; 7]).is_none(), "not a class length");
    }

    #[test]
    fn rejects_bad_magic_version_length_and_size() {
        let bits = build_info_bits(b"abc", PayloadClass::S8);
        let bytes = bits_to_bytes(&bits);
        let mut b = bytes.clone();
        b[0] ^= 0x55;
        assert_eq!(
            parse_info_bits(&bytes_to_bits(&b)),
            Err(EnvelopeError::BadMagic)
        );
        let mut b = bytes.clone();
        b[2] = 3;
        assert_eq!(
            parse_info_bits(&bytes_to_bits(&b)),
            Err(EnvelopeError::BadVersion)
        );
        let mut b = bytes.clone();
        b[3] = 0;
        b[4] = 0;
        assert_eq!(
            parse_info_bits(&bytes_to_bits(&b)),
            Err(EnvelopeError::BadLengthField)
        );
        let mut b = bytes.clone();
        b[3] = 0;
        b[4] = 9;
        assert_eq!(
            parse_info_bits(&bytes_to_bits(&b)),
            Err(EnvelopeError::BadLengthField)
        );
        assert_eq!(parse_info_bits(&[0u8; 100]), Err(EnvelopeError::BadLength));
    }

    #[test]
    fn accepts_the_older_envelope_version() {
        // Version 1 images (before the neutral-content format) stay readable.
        let mut bytes = Vec::new();
        bytes.extend_from_slice(&MAGIC.to_be_bytes());
        bytes.push(1);
        bytes.extend_from_slice(&3u16.to_be_bytes());
        bytes.extend_from_slice(b"abc");
        bytes.extend_from_slice(&[0u8; 5]);
        let crc = crc16(&bytes);
        bytes.extend_from_slice(&crc.to_be_bytes());
        assert_eq!(
            parse_info_bits(&bytes_to_bits(&bytes)),
            Ok((b"abc".to_vec(), PayloadClass::S8))
        );
    }

    #[test]
    fn random_bits_pass_crc_only_rarely() {
        // 65536 random 120-bit envelopes: expect ~1 CRC pass, and the magic
        // gate removes essentially all of those.
        let mut seed = 5u64;
        let mut crc_ok = 0usize;
        let mut accepted = 0usize;
        for _ in 0..65_536 {
            let bits: Vec<u8> = (0..120)
                .map(|_| {
                    seed = seed
                        .wrapping_mul(6364136223846793005)
                        .wrapping_add(1442695040888963407);
                    ((seed >> 60) & 1) as u8
                })
                .collect();
            let bytes = bits_to_bytes(&bits);
            if crc16(&bytes[..13]) == u16::from_be_bytes([bytes[13], bytes[14]]) {
                crc_ok += 1;
            }
            if parse_info_bits(&bits).is_ok() {
                accepted += 1;
            }
        }
        assert!(crc_ok <= 4, "crc passes: {crc_ok}");
        assert_eq!(accepted, 0);
    }

    #[test]
    #[should_panic(expected = "payload larger than class")]
    fn build_rejects_oversized_payload() {
        let _ = build_info_bits(&[0u8; 9], PayloadClass::S8);
    }
}
