//! Executed by `cargo test -p veilmark-wasm --target wasm32-unknown-unknown`
//! (runner configured in `.cargo/config.toml`).

#![forbid(unsafe_code)]

use veilmark_wasm::{
    capacity, max_payload_len, min_image_size, preset_steps, screen_tile_rgba, version, VeilMark,
};
use wasm_bindgen_test::wasm_bindgen_test;

fn synth(w: u32, h: u32) -> Vec<u8> {
    (0..(w * h * 4) as usize)
        .map(|i| ((i * 7919) % 251) as u8)
        .collect()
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
