//! Deterministic garbage-input tests for the public API.
//!
//! The core has no fuzz target in CI; these checks stand in for one: every
//! entry point that takes caller-supplied bytes or dimensions must return a
//! `Result`, never panic, on arbitrary input. The pseudo-random stream is a
//! fixed LCG, so failures reproduce exactly.

use veilmark_core::{
    capacity, max_payload_len, min_image_for_payload, screen_tile_rgba, Keys, PayloadClass,
    ScreenReader, Strength, Watermarker,
};

fn lcg(state: &mut u64) -> u32 {
    *state = state
        .wrapping_mul(6_364_136_223_846_793_005)
        .wrapping_add(1_442_695_040_888_963_407);
    (*state >> 33) as u32
}

fn garbage(state: &mut u64, len: usize) -> Vec<u8> {
    (0..len).map(|_| (lcg(state) >> 24) as u8).collect()
}

fn engine() -> Watermarker {
    Watermarker::new(Keys::new(0xDEAD_BEEF, 0xCAFE_BABE), Strength::STANDARD).unwrap()
}

#[test]
fn extraction_and_diagnostics_never_panic_on_garbage() {
    let wm = engine();
    let mut state = 0x0123_4567_89AB_CDEF_u64;
    let sizes = [
        (1u32, 1u32),
        (2, 2),
        (7, 5),
        (8, 8),
        (16, 16),
        (33, 17),
        (64, 64),
        (127, 131),
        (320, 240),
    ];
    for (w, h) in sizes {
        let rgb = garbage(&mut state, (w * h * 3) as usize);
        let rgba = garbage(&mut state, (w * h * 4) as usize);
        // Every read path: verified, best effort, per-block soft values and
        // coded-bit metrics, for both buffer layouts.
        let _ = wm.extract_rgba(&rgba, w, h);
        let _ = wm.extract_rgb(&rgb, w, h);
        let _ = wm.extract_best_effort_rgba(&rgba, w, h);
        let _ = wm.extract_best_effort_rgb(&rgb, w, h);
        let _ = wm.block_soft_rgba(&rgba, w, h);
        for class in PayloadClass::ALL {
            let _ = wm.coded_metrics_rgba(&rgba, w, h, class);
            let _ = wm.coded_metrics_rgb(&rgb, w, h, class);
        }
        // Wrong-length buffers are errors, not slices past the end.
        let _ = wm.extract_rgba(&rgba[..rgba.len().saturating_sub(1)], w, h);
        let _ = wm.extract_rgb(&rgb[..rgb.len().saturating_sub(1)], w, h);
        let _ = wm.extract_best_effort_rgba(&[], w, h);
        let _ = wm.block_soft_rgba(&[], w, h);
    }
}

#[test]
fn embedding_garbage_round_trips_or_errors_without_panicking() {
    let wm = engine();
    let mut state = 0xA5A5_5A5A_1234_5678_u64;
    let (w, h) = (320u32, 240u32);
    let rgba = garbage(&mut state, (w * h * 4) as usize);
    for len in [0usize, 1, 7, 8, 9, 16, 64, 65, 256, 257] {
        let payload = garbage(&mut state, len);
        match wm.embed_rgba(&rgba, w, h, &payload) {
            Ok(marked) => {
                let report = wm
                    .extract_rgba(&marked, w, h)
                    .expect("embedded image must decode");
                assert_eq!(report.payload, payload, "payload len {len}");
            }
            // Empty, over the 256-byte class cap, or over this image's
            // 64-byte capacity: an error, not a panic.
            Err(_) => assert!(len == 0 || len > 64, "len {len} should embed on 320x240"),
        }
    }
    // Random buffer, random payload size: either an error or a round trip.
    for _ in 0..4 {
        let (w, h) = (lcg(&mut state) % 200 + 1, lcg(&mut state) % 200 + 1);
        let mut rgb = garbage(&mut state, (w * h * 3) as usize);
        let plen = (lcg(&mut state) % 40) as usize;
        let payload = garbage(&mut state, plen);
        if wm.embed_rgb_in_place(&mut rgb, w, h, &payload).is_ok() {
            let report = wm
                .extract_rgb(&rgb, w, h)
                .expect("embedded image must decode");
            assert_eq!(report.payload, payload);
        }
    }
}

#[test]
fn dimension_arithmetic_never_panics() {
    for (w, h) in [
        (0, 0),
        (0, 10),
        (10, 0),
        (1, 1),
        (u32::MAX, 1),
        (1, u32::MAX),
        (u32::MAX, u32::MAX),
        (1 << 16, 1 << 16),
        (0x4000_0001, 4),
    ] {
        let _ = capacity(w, h);
        let _ = max_payload_len(w, h);
    }
    for len in [0usize, 1, 8, 64, 256, 257, usize::MAX] {
        let _ = min_image_for_payload(len);
    }
    let wm = engine();
    let _ = wm.extract_rgba(&[], u32::MAX, u32::MAX);
    let _ = wm.embed_rgba(&[], u32::MAX, u32::MAX, b"x");
    let _ = wm.extract_rgb(&[], 0, 0);
    let _ = wm.block_soft_rgba(&[], 0, 0);
}

#[test]
fn screen_reader_never_panics_on_garbage() {
    let reader = ScreenReader::new(Keys::new(0x1234_5678, 0x9ABC_DEF0));
    let mut state = 0xFEED_FACE_DEAD_BEEF_u64;
    for (w, h) in [(1u32, 1u32), (16, 16), (64, 64), (256, 256), (300, 200)] {
        let rgba = garbage(&mut state, (w * h * 4) as usize);
        let rgb = garbage(&mut state, (w * h * 3) as usize);
        let _ = reader.extract_rgba(&rgba, w, h);
        let _ = reader.extract_rgb(&rgb, w, h);
        let _ = reader.extract_rgba_at(&rgba, w, h, 256.0);
        let _ = reader.extract_rgb_at(&rgb, w, h, 256.0);
        let _ = reader.probe_rgba(&rgba, w, h, None);
        let _ = reader.probe_rgb(&rgb, w, h, None);
        let _ = reader.probe_rgba_at(&rgba, w, h, 256.0);
    }
    // A constant page has plenty of flat pixels, so the reader folds and
    // decodes garbage rather than exiting on the flat-coverage check.
    for fill in [0u8, 255] {
        let shot = vec![fill; 256 * 256 * 4];
        let _ = reader.extract_rgba_at(&shot, 256, 256, 256.0);
        let _ = reader.probe_rgba_at(&shot, 256, 256, 256.0);
    }
    // Out-of-range periods and buffers are errors, never panics.
    let rgba = garbage(&mut state, 64 * 64 * 4);
    for t in [f32::NAN, f32::INFINITY, 0.0, -1.0, 95.0, 769.0] {
        let _ = reader.extract_rgba_at(&rgba, 64, 64, t);
        let _ = reader.probe_rgba_at(&rgba, 64, 64, t);
    }
    let _ = reader.extract_rgba(&[], 0, 0);
    let _ = reader.extract_rgba(&rgba[..10], 64, 64);
    let _ = screen_tile_rgba(&[], Keys::new(1, 2));
    let _ = screen_tile_rgba(&[0; 5], Keys::new(1, 2));
}
