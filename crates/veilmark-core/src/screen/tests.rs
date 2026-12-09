//! Tests of the screen watermark: the tile's structure, the envelope, and
//! reading the tile back from screenshots of a page — offset, cropped,
//! rescaled, or not watermarked at all.

use super::*;
use crate::image::Rgb8;

const KEYS: Keys = Keys::new(20261204, 7);
/// The ids `123456` and `880012` the way a page carries them: two decimal
/// digits per byte, zero-padded on the left to four bytes.
const ID_A: [u8; 4] = [0x00, 0x12, 0x34, 0x56];
const ID_B: [u8; 4] = [0x00, 0x88, 0x00, 0x12];

fn lcg(seed: &mut u64) -> u32 {
    *seed = seed
        .wrapping_mul(6364136223846793005)
        .wrapping_add(1442695040888963407);
    ((*seed >> 33) & 0xFFFF_FFFF) as u32
}

/// A page as a screenshot shows it: a pale sidebar with menu entries, a blue
/// header, white cards with a few lines of text-like strokes. About two
/// thirds of it is flat and light.
fn page(w: usize, h: usize) -> Vec<u8> {
    /// Paints `rgb` over the rectangle `(x0, y0, width, height)`.
    fn fill(img: &mut [u8], w: usize, h: usize, rect: (usize, usize, usize, usize), rgb: [u8; 3]) {
        let (x0, y0, cw, ch) = rect;
        for y in y0..(y0 + ch).min(h) {
            for x in x0..(x0 + cw).min(w) {
                img[(y * w + x) * 3..(y * w + x) * 3 + 3].copy_from_slice(&rgb);
            }
        }
    }
    let mut img = vec![255u8; w * h * 3];
    let mut seed = 11u64;
    let mut words = |img: &mut [u8], mut x: usize, y: usize, stop: usize| {
        while x < stop {
            let word = 20 + lcg(&mut seed) % 50;
            fill(img, w, h, (x, y, word as usize, 10), [30, 30, 34]);
            x += word as usize + 14;
        }
    };
    fill(&mut img, w, h, (0, 0, 200, h), [247, 248, 250]);
    fill(&mut img, w, h, (200, 0, w - 200, 56), [36, 104, 221]);
    for y in (88..h.saturating_sub(20)).step_by(40) {
        words(&mut img, 24, y, 150);
    }
    let mut y = 96;
    while y + 112 <= h {
        fill(&mut img, w, h, (240, y, w - 280, 112), [228, 231, 236]);
        fill(&mut img, w, h, (241, y + 1, w - 282, 110), [255, 255, 255]);
        for line in 0..3 {
            words(&mut img, 264, y + 14 + line * 30, w - 56);
        }
        y += 184;
    }
    img
}

/// What the browser's overlay produces: the tile (nearest-neighbour scaled
/// to `t` px) multiplied over the page, `page × tile / 255`, rounded.
fn composite(page: &[u8], w: usize, tile: &[u8], t: usize) -> Vec<u8> {
    let mut out = Vec::with_capacity(page.len());
    for (i, p) in page.chunks_exact(3).enumerate() {
        let (x, y) = (i % w, i / w);
        let tx = ((x as f64 + 0.5) * TILE_PX as f64 / t as f64) as usize % TILE_PX;
        let ty = ((y as f64 + 0.5) * TILE_PX as f64 / t as f64) as usize % TILE_PX;
        let overlay = f64::from(tile[(ty * TILE_PX + tx) * 4]);
        for c in p {
            out.push((f64::from(*c) * overlay / 255.0 + 0.5) as u8);
        }
    }
    out
}

fn crop(img: &[u8], w: usize, x0: usize, y0: usize, cw: usize, ch: usize) -> Vec<u8> {
    let mut out = Vec::with_capacity(cw * ch * 3);
    for y in y0..y0 + ch {
        let row = (y * w + x0) * 3;
        out.extend_from_slice(&img[row..row + cw * 3]);
    }
    out
}

fn resized(img: &[u8], w: usize, h: usize, nw: usize, nh: usize) -> Vec<u8> {
    Rgb8::from_vec(w as u32, h as u32, img.to_vec())
        .unwrap()
        .resize(nw as u32, nh as u32)
        .data
}

/// The screenshot of [`page`] carrying `payload`, at tile period `t`.
fn screenshot(payload: &[u8], keys: Keys, w: usize, h: usize, t: usize) -> (Vec<u8>, usize, usize) {
    let (num, den) = match t {
        256 => (1, 1),
        320 => (5, 4),
        384 => (3, 2),
        512 => (2, 1),
        _ => unreachable!("tests use the native periods"),
    };
    let (sw, sh) = (w * num / den, h * num / den);
    let base = resized(&page(w, h), w, h, sw, sh);
    let tile = screen_tile_rgba(payload, keys).unwrap();
    (composite(&base, sw, &tile, t), sw, sh)
}

// ---------------------------------------------------------------- envelope

#[test]
fn envelope_is_the_id_under_a_sync_byte_and_a_crc() {
    // magic | payload | padding | CRC-16/CCITT-FALSE, MSB-first within every
    // field and byte; the CRC covers the sync byte and the padded id.
    assert_eq!(
        build_info_bits(&[0x12, 0x34, 0x56]),
        bytes_to_bits(&[MAGIC, 0x12, 0x34, 0x56, 0x00, 0x82, 0x08])
    );
    assert_eq!(INFO_BITS, 56);
    assert_eq!(CODED_BITS, 124);
    for len in 1..=MAX_PAYLOAD_BYTES {
        let payload: Vec<u8> = (0..len as u8).map(|k| 0x07 + 0x33 * k).collect();
        let mut padded = payload.clone();
        padded.resize(MAX_PAYLOAD_BYTES, 0);
        assert_eq!(
            parse_info_bits(&build_info_bits(&payload)),
            Some(padded),
            "len {len}"
        );
    }
}

#[test]
fn envelope_rejects_damage_and_foreign_bits() {
    let bits = build_info_bits(&[0x12, 0x34, 0x56]);
    // One wrong bit anywhere — sync byte, id, padding or CRC — is caught.
    for k in 0..INFO_BITS {
        let mut damaged = bits.clone();
        damaged[k] ^= 1;
        assert_eq!(parse_info_bits(&damaged), None, "bit {k}");
    }
    // Wrong length, and a foreign sync byte in front of an otherwise valid
    // envelope.
    assert_eq!(parse_info_bits(&[]), None);
    assert_eq!(parse_info_bits(&bits[..INFO_BITS - 1]), None);
    assert_eq!(
        parse_info_bits(&bytes_to_bits(&[0x57, 0x12, 0x34, 0x56, 0x00, 0x82, 0x08])),
        None
    );
}

// ---------------------------------------------------------------- tile

#[test]
fn tile_is_one_level_chips_on_two_backgrounds() {
    let layout = ScreenLayout::new(KEYS);
    let tile = layout.tile_rgba(&ID_A).unwrap();
    assert_eq!(tile.len(), TILE_PX * TILE_PX * 4);

    // Grey, opaque, uniform per chip.
    for y in 0..TILE_PX {
        for x in 0..TILE_PX {
            let px = &tile[(y * TILE_PX + x) * 4..][..4];
            assert_eq!(px, &[px[0], px[0], px[0], 255]);
            assert_eq!(
                tile[(y * TILE_PX + x) * 4],
                tile[(y / CHIP_PX * CHIP_PX * TILE_PX + x / CHIP_PX * CHIP_PX) * 4]
            );
        }
    }

    // Every chip sits on its cell's background, or one level below it.
    let tinted = layout.tinted_cells();
    assert!(tinted == [true, false, false, true] || tinted == [false, true, true, false]);
    let depth = |chip: usize| {
        let (cy, cx) = (chip / CHIPS_PER_SIDE, chip % CHIPS_PER_SIDE);
        255 - tile[(cy * CHIP_PX * TILE_PX + cx * CHIP_PX) * 4]
            - u8::from(tinted[cy / 16 * 2 + cx / 16])
    };
    let dark: Vec<bool> = (0..CHIP_COUNT).map(|chip| depth(chip) == 1).collect();
    assert!(dark.iter().filter(|&&d| d).count() * 100 / CHIP_COUNT > 40);

    // 256 pilots, about half of them dark; the rest carry data.
    let pilots: Vec<bool> = (0..CHIP_COUNT).map(|chip| layout.is_pilot(chip)).collect();
    assert_eq!(pilots.iter().filter(|&&p| p).count(), PILOT_CHIPS);
    let dark_pilots = pilots.iter().zip(&dark).filter(|(&p, &d)| p && d).count();
    assert!((100..156).contains(&dark_pilots), "{dark_pilots}");

    // The tile darkens a white page by one level on average.
    let mean_dark: f64 = (0..TILE_PX * TILE_PX)
        .map(|i| f64::from(255 - tile[i * 4]))
        .sum::<f64>()
        / (TILE_PX * TILE_PX) as f64;
    assert!((0.8..1.2).contains(&mean_dark), "{mean_dark}");
}

#[test]
fn tile_follows_the_payload_and_the_keys() {
    let layout = ScreenLayout::new(KEYS);
    let a = layout.tile_rgba(&ID_A).unwrap();
    let b = layout.tile_rgba(&[0x00, 0x12, 0x34, 0x57]).unwrap();
    let c = ScreenLayout::new(KEYS).tile_rgba(&ID_A).unwrap();
    assert_eq!(a, c, "deterministic");
    assert_ne!(a, b);

    // Another payload moves data chips only: the pilots and the tint stay.
    let chip_of = |i: usize| i / 4 / TILE_PX / CHIP_PX * CHIPS_PER_SIDE + i / 4 % TILE_PX / CHIP_PX;
    for i in (0..a.len()).step_by(4) {
        if a[i] != b[i] {
            assert!(!layout.is_pilot(chip_of(i)), "pixel {} is a pilot", i / 4);
        }
    }
    let same_pilots = (0..CHIP_COUNT)
        .filter(|&chip| layout.is_pilot[chip])
        .all(|chip| {
            let o =
                (chip / CHIPS_PER_SIDE * CHIP_PX * TILE_PX + chip % CHIPS_PER_SIDE * CHIP_PX) * 4;
            a[o] == b[o]
        });
    assert!(same_pilots);

    // Every key changes the tile.
    let other_block = screen_tile_rgba(&ID_A, Keys::new(20261205, 7)).unwrap();
    let other_payload = screen_tile_rgba(&ID_A, Keys::new(20261204, 8)).unwrap();
    assert_ne!(a, other_block);
    assert_ne!(a, other_payload);
}

#[test]
fn payload_limits_are_enforced() {
    assert_eq!(
        screen_tile_rgba(b"", KEYS),
        Err(Error::PayloadInvalid {
            len: 0,
            max: MAX_PAYLOAD_BYTES
        })
    );
    assert_eq!(
        screen_tile_rgba(&[0u8; MAX_PAYLOAD_BYTES + 1], KEYS),
        Err(Error::PayloadInvalid {
            len: MAX_PAYLOAD_BYTES + 1,
            max: MAX_PAYLOAD_BYTES
        })
    );
    assert_eq!(
        screen_tile_rgba(&ID_A, KEYS).unwrap().len(),
        TILE_PX * TILE_PX * 4
    );
    assert_eq!(MAX_PAYLOAD_BYTES, 4);
    assert_eq!(ScreenReader::new(KEYS).keys(), KEYS);
    assert_eq!(ScreenReader::new(KEYS).layout(), &ScreenLayout::new(KEYS));
}

/// FNV-1a over the tile's bytes: a compact fingerprint for the golden test.
fn fnv1a(bytes: &[u8]) -> u64 {
    bytes.iter().fold(0xcbf2_9ce4_8422_2325u64, |h, &b| {
        (h ^ u64::from(b)).wrapping_mul(0x0000_0100_0000_01b3)
    })
}

/// Fingerprints of tiles rendered by an independent reference — numpy's
/// legacy `RandomState` for MT19937, the envelope and the K=7 code written
/// from `docs/format.md`. They pin the draw order of the layout, the
/// envelope and the chip → pixel mapping, which the structural tests above
/// cannot see.
#[test]
fn tile_matches_the_independent_reference() {
    for (payload, keys, fingerprint) in [
        (
            &[0x00, 0x12, 0x34, 0x56][..],
            Keys::new(20261204, 7),
            0xc26b_5756_44ea_ef25u64,
        ),
        (
            &[0x00, 0x88, 0x00, 0x12][..],
            Keys::new(1_000_000_007, 998_244_353),
            0xb3f1_3718_1bf4_3925,
        ),
        (
            &[0xFF, 0xFE, 0x80, 0x81][..],
            Keys::new(0, 0),
            0x1bfa_2d4c_124d_6125,
        ),
        (
            &[0x9A, 0xBC, 0xDE, 0xF0][..],
            Keys::new(u32::MAX, 1),
            0x0d56_f529_44ec_a125,
        ),
    ] {
        let tile = screen_tile_rgba(payload, keys).unwrap();
        assert_eq!(
            fnv1a(&tile),
            fingerprint,
            "payload {payload:?}, keys {keys:?}"
        );
    }
}

// ---------------------------------------------------------------- reading

#[test]
fn full_screenshots_round_trip_at_native_scales() {
    let reader = ScreenReader::new(KEYS);
    for t in [256usize, 320, 384, 512] {
        let (shot, w, h) = screenshot(&ID_A, KEYS, 700, 520, t);
        let r = reader
            .extract_rgb_at(&shot, w as u32, h as u32, t as f32)
            .unwrap();
        assert_eq!(r.payload, ID_A, "period {t}");
        assert_eq!(r.origin, (0, 0), "period {t}");
        assert!(r.pilot_z > 8.0, "period {t}: z {}", r.pilot_z);
        assert!(r.ber_estimate < 0.02, "period {t}: {}", r.ber_estimate);
        // The 33×33 neighbourhood spans fewer chips on a denser display, so the
        // signal shrinks with the device pixel ratio (0.47 at 1×, 0.36 at 2×).
        assert!(r.confidence > 0.3, "period {t}: {}", r.confidence);
        assert!(r.flat_coverage > 0.4, "period {t}: {}", r.flat_coverage);

        // Blind: the period is found among the native ones.
        let r = reader.extract_rgb(&shot, w as u32, h as u32).unwrap();
        assert_eq!(r.payload, ID_A, "period {t}");
        assert_eq!(r.tile_px, t as f32, "period {t}");
        assert_eq!(r.payload_hex(), "00123456");
    }
}

#[test]
fn rgb_and_rgba_reads_agree() {
    let (shot, w, h) = screenshot(&[0xFF, 0xFE, 0x80, 0x81], KEYS, 640, 480, 256);
    let rgba: Vec<u8> = shot
        .chunks_exact(3)
        .flat_map(|p| [p[0], p[1], p[2], 9])
        .collect();
    let reader = ScreenReader::new(KEYS);
    let a = reader
        .extract_rgb_at(&shot, w as u32, h as u32, 256.0)
        .unwrap();
    let b = reader
        .extract_rgba_at(&rgba, w as u32, h as u32, 256.0)
        .unwrap();
    assert_eq!(a, b);
    assert_eq!(a.payload, [0xFF, 0xFE, 0x80, 0x81]);
    assert_eq!(a.payload_hex(), "fffe8081");
    assert_eq!(a.text(), None);
}

#[test]
fn crops_round_trip_from_any_offset_and_report_their_origin() {
    let reader = ScreenReader::new(KEYS);
    let (w, h) = (1024usize, 800);
    let (shot, _, _) = screenshot(&ID_B, KEYS, w, h, 256);
    for (x0, y0, cw, ch) in [
        (137usize, 219usize, 500usize, 400usize),
        (0, 0, 512, 512),
        (255, 1, 300, 700),
        (600, 500, 424, 300),
        (37, 511, 987, 289),
        (200, 200, 400, 400),
        (200, 200, 300, 300),
        (1000, 790, 24, 10),
    ] {
        let c = crop(&shot, w, x0, y0, cw, ch);
        let r = reader.extract_rgb_at(&c, cw as u32, ch as u32, 256.0);
        if cw * ch >= 300 * 300 {
            let r = r.unwrap_or_else(|e| panic!("crop {x0},{y0} {cw}x{ch}: {e:?}"));
            assert_eq!(r.payload, ID_B, "crop {x0},{y0} {cw}x{ch}");
            assert_eq!(
                r.origin,
                ((x0 % TILE_PX) as u32, (y0 % TILE_PX) as u32),
                "crop {x0},{y0} {cw}x{ch}"
            );
        } else {
            // Too little to read: not an error, simply nothing found.
            assert_eq!(
                r,
                Err(Error::NotDetected {
                    best_margin: Some(0.0)
                })
            );
        }
    }
}

#[test]
fn strips_thinner_than_a_tile_keep_their_scale() {
    // A region screenshot smaller than one tile is resampled to tile scale
    // at 1.5× and 2×. Its proportions must be kept and the plane padded:
    // stretched to a full tile instead, the pilot lock collapses.
    let reader = ScreenReader::new(KEYS);
    let (w, h) = (1100usize, 700usize);
    let white = vec![255u8; w * h * 3];
    let tile = screen_tile_rgba(&ID_B, KEYS).unwrap();
    for (t, cw, ch) in [(384usize, 612usize, 174usize), (512, 816, 232)] {
        let (num, den) = if t == 384 { (3, 2) } else { (2, 1) };
        let (sw, sh) = (w * num / den, h * num / den);
        let base = resized(&white, w, h, sw, sh);
        let shot = composite(&base, sw, &tile, t);
        let (x0, y0) = (sw / 3, sh / 4);
        let c = crop(&shot, sw, x0, y0, cw, ch);
        let r = reader
            .extract_rgb_at(&c, cw as u32, ch as u32, t as f32)
            .unwrap_or_else(|e| panic!("{cw}x{ch} at period {t}: {e:?}"));
        assert_eq!(r.payload, ID_B, "{cw}x{ch} at period {t}");
        let k = TILE_PX as f32 / t as f32;
        let expected = ((x0 % t) as f32 * k, (y0 % t) as f32 * k);
        assert!(
            (r.origin.0 as f32 - expected.0).abs() <= 1.5
                && (r.origin.1 as f32 - expected.1).abs() <= 1.5,
            "{cw}x{ch} at period {t}: origin {:?}, expected {expected:?}",
            r.origin
        );
    }
}

#[test]
fn rescaled_screenshots_are_found_by_the_period_search() {
    let reader = ScreenReader::new(KEYS);
    let (w, h) = (900usize, 700);
    let (shot, _, _) = screenshot(&ID_A, KEYS, w, h, 256);
    // ×0.75 → period 192 (shrunk: area-averaged); ×1.2 → 307.2 (enlarged: bilinear).
    for (nw, nh, period) in [(675usize, 525usize, 192.0f32), (1080, 840, 307.2)] {
        let scaled = resized(&shot, w, h, nw, nh);
        let probe = reader
            .probe_rgb(&scaled, nw as u32, nh as u32, None)
            .unwrap();
        let r = probe
            .report
            .clone()
            .unwrap_or_else(|| panic!("period {period}: probe {probe:?}"));
        assert_eq!(r.payload, ID_A, "period {period}");
        assert!(
            (r.tile_px - period).abs() < 0.3,
            "period {period}: read {}",
            r.tile_px
        );
        assert!(r.pilot_z > 6.0, "period {period}: z {}", r.pilot_z);
    }
}

#[test]
fn pages_without_the_right_watermark_are_not_detected() {
    let reader = ScreenReader::new(KEYS);
    let clean = page(640, 480);
    let miss = reader.probe_rgb(&clean, 640, 480, None).unwrap();
    assert!(miss.report.is_none(), "{miss:?}");
    assert!(miss.tried.len() > 300, "{}", miss.tried.len());
    assert!(miss.confidence < 0.3, "{}", miss.confidence);
    assert_eq!(
        reader.extract_rgb(&clean, 640, 480),
        Err(Error::NotDetected {
            best_margin: Some(miss.confidence)
        })
    );

    // A screenshot read with other keys is a miss too, whichever seed differs.
    let (shot, w, h) = screenshot(&ID_A, KEYS, 640, 480, 256);
    for keys in [Keys::new(20261205, 7), Keys::new(20261204, 8)] {
        let other = ScreenReader::new(keys);
        assert!(matches!(
            other.extract_rgb_at(&shot, w as u32, h as u32, 256.0),
            Err(Error::NotDetected { .. })
        ));
        let probe = other.probe_rgb(&shot, w as u32, h as u32, None).unwrap();
        assert!(probe.report.is_none(), "{keys:?}: {probe:?}");
    }
}

#[test]
fn rejects_bad_input() {
    let reader = ScreenReader::new(KEYS);
    let img = vec![255u8; 300 * 200 * 3];
    assert_eq!(reader.extract_rgb(&img, 0, 200), Err(Error::EmptyImage));
    assert_eq!(
        reader.extract_rgb(&img, 300, 201),
        Err(Error::BufferLengthMismatch {
            expected: 300 * 201 * 3,
            actual: 300 * 200 * 3
        })
    );
    assert!(matches!(
        reader.extract_rgb(&img, u32::MAX, u32::MAX),
        Err(Error::ImageTooLarge { .. })
    ));
    assert_eq!(
        reader.extract_rgb(&img, u32::MAX, u32::MAX),
        Err(Error::ImageTooLarge {
            pixels: u64::from(u32::MAX) * u64::from(u32::MAX),
            max: MAX_SCREEN_PIXELS
        })
    );
    for t in [0.0f32, 95.9, 768.1, f32::INFINITY, -1.0] {
        assert_eq!(
            reader.extract_rgb_at(&img, 300, 200, t),
            Err(Error::InvalidTilePeriod {
                tile_px: t,
                min: MIN_TILE_PX,
                max: MAX_TILE_PX
            }),
            "period {t}"
        );
    }
    assert!(matches!(
        reader.extract_rgb_at(&img, 300, 200, f32::NAN),
        Err(Error::InvalidTilePeriod { tile_px, .. }) if tile_px.is_nan()
    ));

    // Tiny images are simply unreadable, not a panic.
    for (w, h) in [(1u32, 1u32), (3, 5), (16, 16), (1, 300)] {
        let img = vec![255u8; (w * h * 3) as usize];
        assert!(matches!(
            reader.extract_rgb(&img, w, h),
            Err(Error::NotDetected { .. })
        ));
    }
}
