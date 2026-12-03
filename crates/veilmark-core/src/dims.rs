//! Image geometry: every size computation happens here, with checked
//! arithmetic, so that a hostile `w`/`h` pair can never wrap around on
//! wasm32 (where `usize` is 32 bits).

use crate::error::{Error, Result};

/// Largest accepted image, in pixels (67 108 864 ≈ 8192×8192).
/// Keeps RGBA buffers under 256 MiB, well inside the wasm32 address space.
pub const MAX_PIXELS: u64 = 1 << 26;

/// Derived geometry of an image: padded size, LL sub-band size and the
/// number of 4×4 LL blocks (one coded bit per block per channel).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Dims {
    /// Image width.
    pub w: u32,
    /// Image height.
    pub h: u32,
    /// Width after padding to an even number (`w + (w & 1)`).
    pub pad_w: u32,
    /// Height after padding to an even number (`h | 1`).
    pub pad_h: u32,
    /// LL sub-band width (`pad_w / 2`).
    pub ca_w: u32,
    /// LL sub-band height (`pad_h / 2`).
    pub ca_h: u32,
    /// Blocks per block row (`ca_w / 4`).
    pub bw: u32,
    /// Block rows (`ca_h / 4`).
    pub bh: u32,
    /// Total 4×4 LL blocks: the per-channel capacity in coded bits.
    pub block_num: usize,
}

impl Dims {
    /// Validates `w`×`h` and derives the geometry.
    pub fn new(w: u32, h: u32) -> Result<Self> {
        if w == 0 || h == 0 {
            return Err(Error::EmptyImage);
        }
        // u32 × u32 never overflows u64.
        let pixels = u64::from(w) * u64::from(h);
        if pixels > MAX_PIXELS {
            return Err(Error::ImageTooLarge {
                pixels,
                max: MAX_PIXELS,
            });
        }
        // Pad odd sizes up to the next even number. `w <= MAX_PIXELS` here,
        // so the +1 cannot overflow.
        let pad_w = w + (w & 1);
        let pad_h = h + (h & 1);
        let ca_w = pad_w / 2;
        let ca_h = pad_h / 2;
        let bw = ca_w / 4;
        let bh = ca_h / 4;
        // bw, bh ≤ 2^29 so the product fits in u64.
        let block_num = (u64::from(bw) * u64::from(bh)) as usize;
        if bw == 0 || bh == 0 {
            return Err(Error::ImageTooSmall {
                w,
                h,
                min_blocks: 1,
                blocks: 0,
            });
        }
        Ok(Self {
            w,
            h,
            pad_w,
            pad_h,
            ca_w,
            ca_h,
            bw,
            bh,
            block_num,
        })
    }

    /// Bytes of an RGBA8 buffer for this image (`w * h * 4`, never wraps:
    /// `MAX_PIXELS * 4 < 2^30`).
    #[must_use]
    pub const fn rgba_len(&self) -> usize {
        (self.w as usize * self.h as usize) * 4
    }

    /// Bytes of an RGB8 buffer for this image.
    #[must_use]
    pub const fn rgb_len(&self) -> usize {
        (self.w as usize * self.h as usize) * 3
    }

    /// Smallest square-ish image (width, height) that provides at least
    /// `blocks` LL blocks. Used for error messages and client-side checks.
    #[must_use]
    pub fn min_image_for_blocks(blocks: usize) -> (u32, u32) {
        let bw = (blocks as f64).sqrt().ceil() as usize;
        let bw = bw.max(1);
        let bh = blocks.div_ceil(bw);
        ((8 * bw) as u32, (8 * bh) as u32)
    }
}

/// Per-channel capacity in coded bits for a `w`×`h` image.
pub fn capacity(w: u32, h: u32) -> Result<usize> {
    Ok(Dims::new(w, h)?.block_num)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn even_and_odd_dimensions() {
        let d = Dims::new(640, 480).unwrap();
        assert_eq!(
            (d.pad_w, d.pad_h, d.ca_w, d.ca_h, d.bw, d.bh),
            (640, 480, 320, 240, 80, 60)
        );
        assert_eq!(d.block_num, 4800);
        let d = Dims::new(641, 481).unwrap();
        assert_eq!(
            (d.pad_w, d.pad_h, d.ca_w, d.ca_h, d.bw, d.bh),
            (642, 482, 321, 241, 80, 60)
        );
        let d = Dims::new(1920, 1080).unwrap();
        assert_eq!(d.block_num, 32_400);
    }

    #[test]
    fn rejects_empty_and_huge() {
        assert_eq!(Dims::new(0, 10), Err(Error::EmptyImage));
        assert_eq!(Dims::new(10, 0), Err(Error::EmptyImage));
        assert!(matches!(
            Dims::new(u32::MAX, u32::MAX),
            Err(Error::ImageTooLarge { .. })
        ));
        // 0x4000_0001 × 4 used to wrap `w * h * 4` to 16 on wasm32.
        assert!(matches!(
            Dims::new(0x4000_0001, 4),
            Err(Error::ImageTooLarge { .. })
        ));
    }

    #[test]
    fn too_small_images_are_reported() {
        assert!(matches!(
            Dims::new(6, 6),
            Err(Error::ImageTooSmall { blocks: 0, .. })
        ));
        // 7×7 pads to 8×8 and yields exactly one block.
        assert_eq!(Dims::new(7, 7).unwrap().block_num, 1);
    }

    #[test]
    fn min_image_is_consistent() {
        for blocks in [1usize, 10, 252, 524, 4220] {
            let (w, h) = Dims::min_image_for_blocks(blocks);
            assert!(
                Dims::new(w, h).unwrap().block_num >= blocks,
                "{blocks}: {w}x{h}"
            );
        }
    }

    #[test]
    fn lengths_never_wrap() {
        let d = Dims::new(8192, 8192).unwrap();
        assert_eq!(d.rgba_len(), 8192 * 8192 * 4);
        assert_eq!(d.rgb_len(), 8192 * 8192 * 3);
    }
}
