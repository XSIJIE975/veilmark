//! The generators under test: dimensions, determinism and PSNR sanity
//! bounds. The PSNR reference is the 640×480 texture
//! `(x*7 + y*13 + (x*x + y*y) % 97) & 0xff`; run with `--nocapture` to see
//! the measured values printed by [`jpeg_quality_ladder_is_monotonic`].

use std::f64::consts::TAU;

use veilmark_core::image::{Rgb8, Rgba8};

use crate::*;

const W: u32 = 640;
const H: u32 = 480;
const WHITE: [u8; 3] = [255; 3];

/// The reference texture, grey (same value on every channel).
fn texture(w: u32, h: u32) -> Rgb8 {
    let mut img = Rgb8::filled(w, h, [0; 3]);
    for y in 0..h {
        for x in 0..w {
            let v = (7 * u64::from(x)
                + 13 * u64::from(y)
                + (u64::from(x) * u64::from(x) + u64::from(y) * u64::from(y)) % 97)
                & 0xff;
            img.set(i64::from(x), i64::from(y), [v as u8; 3]);
        }
    }
    img
}

/// A smooth, low-frequency colour image with no clipping, for resampling.
fn smooth(w: u32, h: u32) -> Rgb8 {
    let mut img = Rgb8::filled(w, h, [0; 3]);
    for y in 0..h {
        for x in 0..w {
            let (fx, fy) = (f64::from(x) / f64::from(w), f64::from(y) / f64::from(h));
            let px = [
                128.0 + 70.0 * (TAU * 1.5 * fx).sin() * (TAU * 0.5 * fy).cos(),
                128.0 + 60.0 * (TAU * 2.0 * fy).cos() + 20.0 * (TAU * 3.0 * (fx + fy)).sin(),
                128.0 + 50.0 * (TAU * (fx - fy)).cos() + 40.0 * (TAU * fx).sin(),
            ];
            let px: [u8; 3] = std::array::from_fn(|k| (px[k].round_ties_even()) as u8);
            img.set(i64::from(x), i64::from(y), px);
        }
    }
    img
}

/// Peak signal-to-noise ratio in dB over all channels (`∞` for identical
/// images).
fn psnr(a: &Rgb8, b: &Rgb8) -> f64 {
    assert_eq!((a.w, a.h), (b.w, b.h));
    let mse = a
        .data
        .iter()
        .zip(&b.data)
        .map(|(p, q)| (f64::from(*p) - f64::from(*q)).powi(2))
        .sum::<f64>()
        / a.data.len() as f64;
    if mse == 0.0 {
        f64::INFINITY
    } else {
        10.0 * (255.0f64 * 255.0 / mse).log10()
    }
}

/// Number of pixels that differ between two equally sized images.
fn changed(a: &Rgb8, b: &Rgb8) -> usize {
    assert_eq!((a.w, a.h), (b.w, b.h));
    a.data
        .chunks_exact(3)
        .zip(b.data.chunks_exact(3))
        .filter(|(p, q)| p != q)
        .count()
}

/// Mean over all channels.
fn mean(img: &Rgb8) -> f64 {
    img.data.iter().map(|&v| f64::from(v)).sum::<f64>() / img.data.len() as f64
}

// ---------------------------------------------------------------- JPEG

#[test]
fn jpeg_q90_is_near_lossless() {
    let img = texture(W, H);
    let p = psnr(&img, &jpeg(&img, 90));
    println!("jpeg q=90  psnr {p:.2} dB");
    assert!(p > 30.0, "psnr {p:.2} dB");
}

#[test]
fn jpeg_q10_is_lossy() {
    let img = texture(W, H);
    let p = psnr(&img, &jpeg(&img, 10));
    println!("jpeg q=10  psnr {p:.2} dB");
    assert!(p < 25.0, "psnr {p:.2} dB");
    let out = jpeg(&img, 10);
    assert_eq!((out.w, out.h), (W, H));
    assert_ne!(out, img);
}

#[test]
fn jpeg_quality_ladder_is_monotonic() {
    let img = texture(W, H);
    let mut ladder = Vec::new();
    for q in [90u8, 50, 20, 10] {
        let p = psnr(&img, &jpeg(&img, q));
        println!("jpeg q={q:<3} psnr {p:.2} dB");
        ladder.push(p);
    }
    assert!(
        ladder.windows(2).all(|w| w[0] > w[1]),
        "psnr must fall with quality: {ladder:?}"
    );
}

#[test]
fn jpeg_clamps_quality_to_1_100() {
    let img = texture(64, 48);
    assert_eq!(jpeg(&img, 0), jpeg(&img, 1));
    assert_eq!(jpeg(&img, 200), jpeg(&img, 100));
}

#[test]
fn jpeg_keeps_dimensions() {
    let img = texture(37, 23);
    for q in [1u8, 50, 100] {
        let out = jpeg(&img, q);
        assert_eq!((out.w, out.h), (37, 23));
        assert_ne!(out, img);
    }
}

// --------------------------------------------------------------- resize

#[test]
fn resize_halves_then_restores() {
    let img = smooth(W, H);
    let small = resize(&img, 0.5);
    assert_eq!((small.w, small.h), (320, 240));
    let big = resize(&small, 2.0);
    assert_eq!((big.w, big.h), (W, H));
    let p = psnr(&big, &img);
    println!("resize 0.5 -> 2.0 psnr {p:.2} dB");
    assert!(p > 25.0, "psnr {p:.2} dB");
}

#[test]
fn resize_by_one_is_identity_and_bad_scale_is_a_copy() {
    let img = texture(64, 48);
    assert_eq!(resize(&img, 1.0), img);
    assert_eq!(resize(&img, 0.0), img);
    assert_eq!(resize(&img, f64::NAN), img);
    assert_eq!(resize(&img, f64::INFINITY), img);
    assert_eq!((resize(&img, 1e-9).w, resize(&img, 1e-9).h), (1, 1));
}

// ----------------------------------------------------------------- crop

#[test]
fn crop_pad_back_restores_canvas() {
    let img = texture(20, 16);
    let fill = [7u8, 8, 9];
    let out = crop_pad_back(&img, 4, 3, 10, 8, 20, 16, fill);
    assert_eq!((out.w, out.h), (20, 16));
    let piece = crop(&img, 4, 3, 10, 8, fill);
    assert_eq!((piece.w, piece.h), (10, 8));
    for y in 0..16 {
        for x in 0..20 {
            let got = out.get(i64::from(x), i64::from(y), [0; 3]);
            let inside = (4..14).contains(&x) && (3..11).contains(&y);
            let want = if inside {
                piece.get(i64::from(x - 4), i64::from(y - 3), [0; 3])
            } else {
                fill
            };
            assert_eq!(got, want, "pixel ({x}, {y})");
            if inside {
                assert_eq!(got, img.get(i64::from(x), i64::from(y), [0; 3]));
            }
        }
    }
}

#[test]
fn crop_pad_back_clips_at_canvas_edges() {
    let img = texture(12, 10);
    let fill = [1u8, 2, 3];
    // The rectangle (8, 6, 10, 10) runs past the right and bottom edges of
    // the 12×10 source: the part that overlaps the source shows the source,
    // everything else on the 12×10 canvas is fill.
    let out = crop_pad_back(&img, 8, 6, 10, 10, 12, 10, fill);
    assert_eq!((out.w, out.h), (12, 10));
    for y in 0..10 {
        for x in 0..12 {
            let got = out.get(i64::from(x), i64::from(y), [0; 3]);
            let want = if x >= 8 && y >= 6 {
                img.get(i64::from(x), i64::from(y), [0; 3])
            } else {
                fill
            };
            assert_eq!(got, want, "({x}, {y})");
        }
    }
    // A canvas smaller than the piece keeps its own size and clips the piece.
    let small = crop_pad_back(&img, 2, 2, 10, 8, 6, 5, fill);
    assert_eq!((small.w, small.h), (6, 5));
    assert_eq!(small.get(5, 4, fill), img.get(5, 4, fill));
    assert_eq!(small.get(2, 2, fill), img.get(2, 2, fill));
    assert_eq!(small.get(0, 0, fill), fill);
    assert_eq!(small.get(5, 0, fill), fill);
}

// ----------------------------------------------------------- brightness

#[test]
fn brightness_scales_mean() {
    let img = texture(W, H);
    let out = brightness(&img, 0.8);
    let expected = 0.8 * mean(&img);
    let got = mean(&out);
    println!("brightness 0.8: mean {got:.3} (expected {expected:.3})");
    assert!((got - expected).abs() < 0.6, "mean {got} vs {expected}");
    assert_eq!(brightness(&img, 1.0), img);
    assert_eq!(brightness(&img, f64::NAN), img);
    let bright = brightness(&img, 1.5);
    for (p, q) in img.data.iter().zip(&bright.data) {
        assert_eq!(
            f64::from(*q),
            (f64::from(*p) * 1.5).round_ties_even().clamp(0.0, 255.0)
        );
    }
    assert!(bright.data.contains(&255));
    assert!(brightness(&img, 0.0).data.iter().all(|&v| v == 0));
}

// ----------------------------------------------------------------- salt

#[test]
fn salt_pepper_hits_ratio_deterministically() {
    let img = texture(W, H);
    let value = [255u8, 0, 0];
    let a = salt_pepper(&img, 0.05, 7, value);
    let b = salt_pepper(&img, 0.05, 7, value);
    assert_eq!(a, b, "same seed must reproduce the result");
    assert_ne!(a, salt_pepper(&img, 0.05, 8, value), "seed must matter");
    let n = changed(&img, &a);
    let fraction = n as f64 / f64::from(W * H);
    println!("salt 0.05: {n} pixels changed ({fraction:.4})");
    assert!((0.04..0.06).contains(&fraction), "fraction {fraction}");
    for (p, q) in img.data.chunks_exact(3).zip(a.data.chunks_exact(3)) {
        if p != q {
            assert_eq!(q, value);
        }
    }
    assert_eq!(salt_pepper(&img, 0.0, 1, value), img);
    assert!(salt_pepper(&img, 1.0, 1, value)
        .data
        .iter()
        .enumerate()
        .all(|(i, &v)| v == value[i % 3]));
    assert_eq!(salt_pepper(&img, f64::NAN, 1, value), img);
}

// ------------------------------------------------------------- occlude

#[test]
fn occlude_blanks_rectangles_deterministically() {
    let img = texture(W, H);
    let fill = [0u8, 0, 0];
    let a = occlude(&img, 3, 0.15, 42, fill);
    let b = occlude(&img, 3, 0.15, 42, fill);
    assert_eq!(a, b, "same seed must reproduce the result");
    assert_ne!(a, occlude(&img, 3, 0.15, 43, fill), "seed must matter");
    // Each rectangle is round(640*0.15) x round(480*0.15) = 96 x 72 pixels.
    let n = changed(&img, &a);
    println!(
        "occlude 3x0.15: {n} pixels changed ({:.4})",
        n as f64 / f64::from(W * H)
    );
    assert!((96 * 72 - 100..=3 * 96 * 72).contains(&n), "changed {n}");
    for (p, q) in img.data.chunks_exact(3).zip(a.data.chunks_exact(3)) {
        if p != q {
            assert_eq!(q, fill);
        }
    }
    assert_eq!(occlude(&img, 0, 0.15, 1, fill), img);
    assert_eq!(occlude(&img, 3, 0.0, 1, fill), img);
    assert_eq!(occlude(&img, 3, f64::NAN, 1, fill), img);
    assert!(occlude(&img, 1, 1.0, 1, fill).data.iter().all(|&v| v == 0));
}

// --------------------------------------------------------------- rotate

#[test]
fn rotate_full_turns_are_identity() {
    let img = texture(64, 48);
    let p = psnr(&img, &rotate(&img, 360.0, WHITE));
    println!("rotate 360 psnr {p:.2} dB");
    assert!(p > 40.0, "psnr {p:.2} dB");
    assert_eq!(rotate(&img, 0.0, WHITE), img);
    assert_eq!(rotate(&img, -720.0, WHITE), img);
    assert_eq!(rotate(&img, f64::NAN, WHITE), img);
}

#[test]
fn rotate_45_keeps_canvas_and_fills_corners() {
    let img = texture(W, H);
    let out = rotate(&img, 45.0, WHITE);
    assert_eq!((out.w, out.h), (W, H));
    assert_eq!(out.get(0, 0, [0; 3]), WHITE, "corner must be fill");
    assert_eq!(out.get(i64::from(W - 1), i64::from(H - 1), [0; 3]), WHITE);
    assert_ne!(changed(&img, &out), 0);
    assert!(changed(&img, &out) < W as usize * H as usize);
}

#[test]
fn rotate_180_is_an_exact_point_mirror() {
    let img = texture(64, 48);
    let out = rotate(&img, 180.0, WHITE);
    for y in 0..48 {
        for x in 0..64 {
            assert_eq!(
                out.get(i64::from(x), i64::from(y), [0; 3]),
                img.get(i64::from(63 - x), i64::from(47 - y), [0; 3]),
                "({x}, {y})"
            );
        }
    }
}

#[test]
fn rotate_90_matches_direct_clockwise_mapping() {
    // Odd dimensions put the centre on a pixel centre (32, 24), so the
    // 90° turn maps dest(x, y) exactly onto src(y + 8, 56 - x). A 65×49
    // image turned on its own canvas occupies destination columns 8..=56;
    // the rest is fill.
    let img = texture(65, 49);
    let fill = [9u8, 9, 9];
    let out = rotate(&img, 90.0, fill);
    assert_eq!((out.w, out.h), (65, 49));
    for y in 0..49 {
        for x in 0..65 {
            let got = out.get(i64::from(x), i64::from(y), [0; 3]);
            if (8..=56).contains(&x) {
                assert_eq!(
                    got,
                    img.get(i64::from(y + 8), i64::from(56 - x), [0; 3]),
                    "({x}, {y})"
                );
            } else {
                assert_eq!(got, fill, "({x}, {y})");
            }
        }
    }
}

// ------------------------------------------------------------ Attack spec

#[test]
fn parse_accepts_valid_specs() {
    let cases = [
        ("jpeg:30", Attack::Jpeg(30)),
        ("jpeg:1", Attack::Jpeg(1)),
        ("jpeg:100", Attack::Jpeg(100)),
        ("jpeg:30.0", Attack::Jpeg(30)),
        (" JPEG: 30 ", Attack::Jpeg(30)),
        ("resize:0.6", Attack::Resize(0.6)),
        ("resize:2", Attack::Resize(2.0)),
        ("crop:0.1", Attack::Crop(0.1)),
        ("crop:0", Attack::Crop(0.0)),
        ("crop:0.499", Attack::Crop(0.499)),
        ("cropshift:1", Attack::CropShift(1)),
        ("cropshift:0", Attack::CropShift(0)),
        ("brightness:0.8", Attack::Brightness(0.8)),
        ("brightness:1.5", Attack::Brightness(1.5)),
        ("gray", Attack::Grayscale),
        ("GRAY", Attack::Grayscale),
        ("grayscale", Attack::Grayscale),
        ("salt:0.01", Attack::Salt(0.01)),
        ("salt:1", Attack::Salt(1.0)),
        ("occlude:0.15", Attack::Occlude(0.15)),
        ("rotate:45", Attack::Rotate(45.0)),
        ("rotate:-30.5", Attack::Rotate(-30.5)),
        ("rotate:0", Attack::Rotate(0.0)),
    ];
    for (spec, want) in cases {
        assert_eq!(Attack::parse(spec), Ok(want.clone()), "{spec}");
    }
}

#[test]
fn parse_rejects_invalid_specs() {
    let bad = [
        "",
        "jpeg",
        "jpeg:",
        "jpeg:abc",
        "jpeg:0",
        "jpeg:101",
        "jpeg:30.5",
        "jpeg:-1",
        "jpeg;30",
        "jpeg:30:40",
        "resize",
        "resize:0",
        "resize:-1",
        "resize:nan",
        "resize:inf",
        "crop:0.5",
        "crop:-0.1",
        "crop:1",
        "cropshift:-1",
        "cropshift:1.5",
        "cropshift:x",
        "brightness:0",
        "brightness:nan",
        "gray:1",
        "salt:1.5",
        "salt:-0.1",
        "occlude:2",
        "rotate:abc",
        "rotate:nan",
        "rotate:inf",
        "foo:1",
        "jpeg 30",
    ];
    for spec in bad {
        let err = Attack::parse(spec).expect_err(spec);
        assert!(
            err.contains(spec),
            "{spec}: message should quote the spec: {err}"
        );
        for form in [
            "jpeg:",
            "resize:",
            "crop:",
            "cropshift:",
            "brightness:",
            "gray",
            "salt:",
            "occlude:",
            "rotate:",
        ] {
            assert!(
                err.contains(form),
                "{spec}: message should list {form}: {err}"
            );
        }
    }
    let err = Attack::parse("jpeg:101").unwrap_err();
    assert!(err.contains("1..=100"), "{err}");
}

#[test]
fn apply_returns_round_trip_names() {
    let img = texture(160, 120);
    let cases = [
        (Attack::Jpeg(30), "jpeg:30"),
        (Attack::Resize(0.6), "resize:0.6"),
        (Attack::Crop(0.1), "crop:0.1"),
        (Attack::CropV(0.1), "cropv:0.1"),
        (Attack::CropH(0.1), "croph:0.1"),
        (Attack::CropShift(1), "cropshift:1"),
        (Attack::Brightness(0.8), "brightness:0.8"),
        (Attack::Salt(0.01), "salt:0.01"),
        (Attack::Occlude(0.15), "occlude:0.15"),
        (Attack::Rotate(45.0), "rotate:45"),
    ];
    for (attack, name) in &cases {
        let (got, out) = attack.apply(&img);
        assert_eq!(&got, name);
        assert_eq!(
            Attack::parse(&got),
            Ok(attack.clone()),
            "name must round-trip: {got}"
        );
        let same_size = matches!(attack, Attack::Resize(_));
        if same_size {
            assert_eq!((out.w, out.h), (96, 72), "{got}");
        } else {
            assert_eq!((out.w, out.h), (160, 120), "{got}");
        }
        assert_ne!(out, img, "{got} must change the image");
    }
}

#[test]
fn grayscale_uses_bt601_luma_and_keeps_dimensions() {
    let img = smooth(160, 120);
    let out = grayscale(&img);
    assert_eq!((out.w, out.h), (img.w, img.h));
    for (p, q) in img.data.chunks_exact(3).zip(out.data.chunks_exact(3)) {
        assert!(q[0] == q[1] && q[1] == q[2], "not neutral");
        let want = (0.299 * f64::from(p[0]) + 0.587 * f64::from(p[1]) + 0.114 * f64::from(p[2]))
            .round_ties_even()
            .clamp(0.0, 255.0) as u8;
        assert_eq!(q[0], want);
    }
    // A grey image is unchanged.
    let grey = texture(64, 48);
    assert_eq!(grayscale(&grey), grey);
    // The spec form round-trips.
    let (name, applied) = Attack::Grayscale.apply(&img);
    assert_eq!(name, "gray");
    assert_eq!(Attack::parse(&name), Ok(Attack::Grayscale));
    assert_eq!(applied, out);
}

#[test]
fn apply_crop_pads_white_at_original_position() {
    let img = texture(W, H);
    let (name, out) = Attack::Crop(0.1).apply(&img);
    assert_eq!(name, "crop:0.1");
    assert_eq!(out, crop_pad_back(&img, 64, 48, 512, 384, W, H, WHITE));
    assert_eq!(out.get(0, 0, [0; 3]), WHITE);
    assert_eq!(out.get(i64::from(W - 1), i64::from(H - 1), [0; 3]), WHITE);
    assert_eq!(out.get(63, 100, [0; 3]), WHITE);
    assert_eq!(out.get(64, 48, [0; 3]), img.get(64, 48, [0; 3]));
    assert_eq!(out.get(575, 431, [0; 3]), img.get(575, 431, [0; 3]));
}

#[test]
fn apply_cropshift_misaligns_by_k_pixels() {
    let img = texture(W, H);
    let (name, out) = Attack::CropShift(3).apply(&img);
    assert_eq!(name, "cropshift:3");
    // Border is white outside the *unshifted* rectangle (64..576, 48..432).
    assert_eq!(out.get(63, 100, [0; 3]), WHITE);
    assert_eq!(out.get(100, 47, [0; 3]), WHITE);
    // Inside, content comes from (x + 3, y + 3) but sits at (x, y).
    for (x, y) in [(64, 48), (300, 200), (575, 431)] {
        assert_eq!(
            out.get(x, y, [0; 3]),
            img.get(x + 3, y + 3, [0; 3]),
            "({x}, {y})"
        );
    }
    let (_, plain) = Attack::Crop(0.1).apply(&img);
    assert_ne!(out, plain, "the shift must move the content");
}

#[test]
fn rgba_to_rgb_forwards_to_core() {
    let rgb = Rgb8::filled(5, 4, [1, 2, 3]);
    let rgba = Rgba8::from_rgb(&rgb);
    assert_eq!(rgba_to_rgb(&rgba), rgb);
    assert_eq!(rgba_to_rgb(&rgba), rgba.to_rgb());
}

#[test]
fn axis_crops_cut_one_dimension_only() {
    // 30 * 0.2 = 6 px off the top and bottom; 40 * 0.2 = 8 off the sides.
    let img = Rgb8::filled(40, 30, [10, 20, 30]);
    let v = crop_v(&img, 0.2, WHITE);
    assert_eq!((v.w, v.h), (40, 30), "canvas size is preserved");
    assert_eq!(v.get(20, 15, [0; 3]), [10, 20, 30], "centre survives");
    assert_eq!(v.get(20, 2, [0; 3]), WHITE, "top band is padded");
    assert_eq!(v.get(20, 27, [0; 3]), WHITE, "bottom band is padded");
    assert_eq!(v.get(2, 15, [0; 3]), [10, 20, 30], "left edge untouched");

    let h = crop_h(&img, 0.2, WHITE);
    assert_eq!((h.w, h.h), (40, 30));
    assert_eq!(h.get(20, 15, [0; 3]), [10, 20, 30]);
    assert_eq!(h.get(2, 15, [0; 3]), WHITE, "left band is padded");
    assert_eq!(h.get(37, 15, [0; 3]), WHITE, "right band is padded");
    assert_eq!(h.get(20, 2, [0; 3]), [10, 20, 30], "top edge untouched");

    // Degenerate fractions are the identity, not a panic.
    assert_eq!(crop_v(&img, 0.0, WHITE), img);
    assert_eq!(crop_h(&img, f64::NAN, WHITE), img);
}
