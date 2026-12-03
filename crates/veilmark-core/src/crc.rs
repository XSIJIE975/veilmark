//! CRC-16/CCITT-FALSE (`poly 0x1021, init 0xFFFF, no reflection, xorout 0`).
//!
//! The CRC is the integrity gate of the payload: the decoder reports a
//! payload only when the CRC matches, so an unwatermarked image yields
//! "not detected" rather than random bytes.

/// Computes the CRC-16/CCITT-FALSE of `data`.
#[must_use]
pub fn crc16(data: &[u8]) -> u16 {
    let mut crc: u16 = 0xFFFF;
    for &b in data {
        crc ^= u16::from(b) << 8;
        for _ in 0..8 {
            crc = if crc & 0x8000 != 0 {
                (crc << 1) ^ 0x1021
            } else {
                crc << 1
            };
        }
    }
    crc
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn known_vectors() {
        assert_eq!(crc16(b""), 0xFFFF);
        assert_eq!(crc16(b"123456789"), 0x29B1);
        assert_eq!(crc16(b"A"), 0xB915);
    }

    #[test]
    fn detects_single_bit_flips() {
        let data = b"veilmark payload bytes";
        let base = crc16(data);
        for i in 0..data.len() * 8 {
            let mut copy = data.to_vec();
            copy[i / 8] ^= 1 << (i % 8);
            assert_ne!(crc16(&copy), base, "flip at bit {i} undetected");
        }
    }
}
