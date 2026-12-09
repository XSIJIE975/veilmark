//! Executed by `cargo test -p veilmark-wasm --target wasm32-unknown-unknown`
//! (runner configured in `.cargo/config.toml`).

#![forbid(unsafe_code)]

use veilmark_wasm::{
    capacity, max_payload_len, min_image_size, preset_steps, screen_extract_rgba,
    screen_probe_rgba, screen_tile_rgba, version, VeilMark,
};
use wasm_bindgen::JsCast;
use wasm_bindgen_test::wasm_bindgen_test;

/// Keys and id used by the screen-watermark tests, the same shape the web
/// package passes: two decimal digits per byte (`123456` → `00 12 34 56`).
const SCREEN_BLOCK_SEED: u32 = 3_146_021_229;
const SCREEN_PAYLOAD_SEED: u32 = 735_237_507;
const SCREEN_ID: [u8; 4] = [0x00, 0x12, 0x34, 0x56];

fn synth(w: u32, h: u32) -> Vec<u8> {
    (0..(w * h * 4) as usize)
        .map(|i| ((i * 7919) % 251) as u8)
        .collect()
}

/// What the browser's overlay produces on a white page: the tile
/// nearest-neighbour scaled to `period` image pixels and repeated. White
/// multiplied by the tile is the tile itself.
fn screen_shot(tile: &[u8], w: usize, h: usize, period: f32) -> Vec<u8> {
    let scale = 256.0 / period;
    let mut out = vec![255u8; w * h * 4];
    for y in 0..h {
        let ty = (((y as f32 + 0.5) * scale) as usize) % 256;
        for x in 0..w {
            let tx = (((x as f32 + 0.5) * scale) as usize) % 256;
            let src = (ty * 256 + tx) * 4;
            let dst = (y * w + x) * 4;
            out[dst..dst + 4].copy_from_slice(&tile[src..src + 4]);
        }
    }
    out
}

/// The message a `JsError` surfaces, which starts with the stable `E_*` code.
fn js_message(err: wasm_bindgen::JsError) -> String {
    let value: wasm_bindgen::JsValue = err.into();
    let error: js_sys::Error = value.unchecked_into();
    error.message().into()
}

#[wasm_bindgen_test]
fn renders_the_screen_tile_in_wasm() {
    let tile = screen_tile_rgba(b"1234", 1234, 5678).unwrap();
    assert_eq!(tile.len(), 256 * 256 * 4);
    // Opaque, grey, and only ever 255, 254 or 253 (one level per dark chip,
    // one more inside a tinted cell).
    assert!(tile
        .chunks_exact(4)
        .all(|px| px[0] == px[1] && px[1] == px[2] && px[3] == 255));
    assert!(tile.iter().all(|&v| v >= 253));
    assert!(tile.chunks_exact(4).any(|px| px[0] == 255));
    assert!(tile.chunks_exact(4).any(|px| px[0] == 254));
    // The keys and the payload both change it.
    assert_eq!(tile, screen_tile_rgba(b"1234", 1234, 5678).unwrap());
    assert_ne!(tile, screen_tile_rgba(b"1235", 1234, 5678).unwrap());
    assert_ne!(tile, screen_tile_rgba(b"1234", 1234, 5679).unwrap());
    assert_ne!(tile, screen_tile_rgba(b"1234", 1235, 5678).unwrap());
    // An id is at most four bytes.
    assert!(screen_tile_rgba(b"", 1, 1).is_err());
    assert!(screen_tile_rgba(&[0u8; 5], 1, 1).is_err());
    assert!(screen_tile_rgba(b"123456", 1, 1).is_err());
}

#[wasm_bindgen_test]
fn embeds_and_extracts_in_wasm() {
    let wm = VeilMark::new(1234, 5678).unwrap();
    let img = synth(160, 120);
    let marked = wm.embed_rgba(&img, 160, 120, b"wasm").unwrap();
    let got = wm.extract_rgba(&marked, 160, 120).unwrap();
    assert_eq!(got.payload(), b"wasm");
    assert_eq!(got.class_bytes(), 8);
    assert_eq!(got.text().as_deref(), Some("wasm"));
}

#[wasm_bindgen_test]
fn rejects_overflowing_dimensions_on_wasm32() {
    let wm = VeilMark::new(1, 1).unwrap();
    // w * h * 4 == 16 (mod 2^32) used to pass the length check on wasm32.
    assert!(wm.embed_rgba(&[0u8; 16], 0x4000_0001, 4, b"x").is_err());
    assert_eq!(capacity(u32::MAX, u32::MAX), 0);
}

#[wasm_bindgen_test]
fn helpers_and_clean_image_rejection() {
    let _ = version();
    assert_eq!(max_payload_len(320, 240), 64);
    assert_eq!(min_image_size(8), vec![128, 128]);
    assert_eq!(preset_steps("strong"), vec![48.0, 28.0]);
    let wm = VeilMark::new(1, 1).unwrap();
    assert!(wm.extract_rgba(&synth(320, 240), 320, 240).is_err());
}

#[wasm_bindgen_test]
fn best_effort_exposes_crc_ok() {
    let wm = VeilMark::new(1234, 5678).unwrap();
    let img = synth(160, 120);
    let marked = wm.embed_rgba(&img, 160, 120, b"wasm").unwrap();

    let ok = wm.extract_rgba_best_effort(&marked, 160, 120).unwrap();
    assert!(ok.crc_ok());
    assert_eq!(ok.payload(), b"wasm");

    // A clean image still returns bytes, but flagged as unverified.
    let clean = wm.extract_rgba_best_effort(&img, 160, 120).unwrap();
    assert!(!clean.crc_ok());
    assert!(!clean.payload().is_empty());
}

// ---------------------------------------------------------------- screen reader

#[wasm_bindgen_test]
fn reads_the_screen_tile_back_from_an_unscaled_screenshot() {
    let tile = screen_tile_rgba(&SCREEN_ID, SCREEN_BLOCK_SEED, SCREEN_PAYLOAD_SEED).unwrap();
    let shot = screen_shot(&tile, 1024, 768, 256.0);

    let read = screen_probe_rgba(
        &shot,
        1024,
        768,
        SCREEN_BLOCK_SEED,
        SCREEN_PAYLOAD_SEED,
        None,
    )
    .unwrap();
    assert!(read.detected());
    assert_eq!(read.payload(), SCREEN_ID.to_vec());
    assert_eq!(read.payload_hex(), "00123456");
    assert_eq!(read.text().as_deref(), Some("\u{0}\u{12}4V"));
    let tile_px = read.tile_px().unwrap();
    assert!((tile_px - 256.0).abs() < 0.5, "tile_px {tile_px}");
    assert_eq!(read.origin(), vec![0, 0]);
    assert!(read.pilot_z() > 8.0, "pilot_z {}", read.pilot_z());
    assert!(read.flat_coverage() > 0.9);
    assert_eq!(read.ber_estimate(), Some(0.0));
    assert!(read.confidence() > 0.4, "confidence {}", read.confidence());
    assert!(!read.tried().is_empty());
}

#[wasm_bindgen_test]
fn reads_the_screen_tile_back_when_the_page_was_scaled() {
    let tile = screen_tile_rgba(&SCREEN_ID, SCREEN_BLOCK_SEED, SCREEN_PAYLOAD_SEED).unwrap();
    for (w, h, period) in [(1536, 1152, 384.0f32), (2048, 1536, 512.0)] {
        let shot = screen_shot(&tile, w, h, period);
        let read = screen_probe_rgba(
            &shot,
            w as u32,
            h as u32,
            SCREEN_BLOCK_SEED,
            SCREEN_PAYLOAD_SEED,
            None,
        )
        .unwrap();
        assert!(read.detected(), "period {period}");
        assert_eq!(read.payload(), SCREEN_ID.to_vec(), "period {period}");
        let found = read.tile_px().unwrap();
        assert!(
            (found - period).abs() < 0.5,
            "period {period}, found {found}"
        );
        assert_eq!(read.origin(), vec![0, 0], "period {period}");
    }
}

#[wasm_bindgen_test]
fn a_known_tile_period_reads_the_same_payload() {
    let tile = screen_tile_rgba(&SCREEN_ID, SCREEN_BLOCK_SEED, SCREEN_PAYLOAD_SEED).unwrap();
    let shot = screen_shot(&tile, 1024, 768, 256.0);
    let read = screen_probe_rgba(
        &shot,
        1024,
        768,
        SCREEN_BLOCK_SEED,
        SCREEN_PAYLOAD_SEED,
        Some(256.0),
    )
    .unwrap();
    assert!(read.detected());
    assert_eq!(read.payload_hex(), "00123456");
    assert_eq!(read.tile_px(), Some(256.0));
}

#[wasm_bindgen_test]
fn a_miss_returns_diagnostics_instead_of_an_error() {
    let tile = screen_tile_rgba(&SCREEN_ID, SCREEN_BLOCK_SEED, SCREEN_PAYLOAD_SEED).unwrap();
    let shot = screen_shot(&tile, 1024, 768, 256.0);

    // Wrong keys never decode the envelope (CRC-gated) and never throw.
    let wrong = screen_probe_rgba(
        &shot,
        1024,
        768,
        SCREEN_BLOCK_SEED + 1,
        SCREEN_PAYLOAD_SEED,
        Some(256.0),
    )
    .unwrap();
    assert!(!wrong.detected());
    assert!(wrong.payload().is_empty());
    assert_eq!(wrong.payload_hex(), "");
    assert_eq!(wrong.text(), None);
    assert!(wrong.origin().is_empty());
    assert_eq!(wrong.ber_estimate(), None);

    // A plain white page: flat and light (coverage ≈ 1), no pilot lock. The
    // period is given so the test does not run the (slow) full search; the
    // native reader tests cover the search itself.
    let white = vec![255u8; 512 * 384 * 4];
    let blank = screen_probe_rgba(
        &white,
        512,
        384,
        SCREEN_BLOCK_SEED,
        SCREEN_PAYLOAD_SEED,
        Some(256.0),
    )
    .unwrap();
    assert!(!blank.detected());
    assert!(
        blank.flat_coverage() > 0.9,
        "flat {}",
        blank.flat_coverage()
    );
    assert!(blank.pilot_z() < 8.0, "pilot_z {}", blank.pilot_z());
    assert_eq!(blank.tried(), vec![256.0]);

    // The throwing form reports the miss with the stable code.
    let err = screen_extract_rgba(
        &white,
        512,
        384,
        SCREEN_BLOCK_SEED,
        SCREEN_PAYLOAD_SEED,
        Some(256.0),
    )
    .unwrap_err();
    assert!(js_message(err).starts_with("E_NOT_DETECTED:"));
}

#[wasm_bindgen_test]
fn the_throwing_form_returns_a_hit() {
    let tile = screen_tile_rgba(&SCREEN_ID, SCREEN_BLOCK_SEED, SCREEN_PAYLOAD_SEED).unwrap();
    let shot = screen_shot(&tile, 1024, 768, 256.0);
    let read = screen_extract_rgba(
        &shot,
        1024,
        768,
        SCREEN_BLOCK_SEED,
        SCREEN_PAYLOAD_SEED,
        Some(256.0),
    )
    .unwrap();
    assert!(read.detected());
    assert_eq!(read.payload(), SCREEN_ID.to_vec());
}

#[wasm_bindgen_test]
fn screen_reads_reject_bad_calls_with_stable_codes() {
    let (bs, ps) = (SCREEN_BLOCK_SEED, SCREEN_PAYLOAD_SEED);

    let err = screen_probe_rgba(&[], 0, 0, bs, ps, None).unwrap_err();
    assert!(js_message(err).starts_with("E_EMPTY_IMAGE:"));

    // Over 2^24 pixels (4096 × 4097) is rejected before the buffer is checked.
    let err = screen_probe_rgba(&[], 4096, 4097, bs, ps, None).unwrap_err();
    assert!(js_message(err).starts_with("E_IMAGE_TOO_LARGE:"));

    let err = screen_probe_rgba(&[0u8; 100], 10, 10, bs, ps, None).unwrap_err();
    assert!(js_message(err).starts_with("E_BUFFER_LENGTH:"));

    let buffer = vec![0u8; 100 * 100 * 4];
    let err = screen_probe_rgba(&buffer, 100, 100, bs, ps, Some(50.0)).unwrap_err();
    assert!(js_message(err).starts_with("E_TILE_PERIOD:"));
}
