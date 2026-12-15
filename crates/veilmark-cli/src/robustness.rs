//! The standard attack matrix: what a watermarked image survives, measured
//! on this very image so the numbers are never stale.
//!
//! `robustness -i original.png --payload …` embeds the payload into the
//! original, attacks the watermarked copy in a dozen ways and tries to read
//! each result. `--compare-plain` embeds a second, undithered twin with the
//! same payload and runs it through the same attacks, so the table shows
//! what the dither buys on this image.

#![forbid(unsafe_code)]

use veilmark_core::image::Rgb8;
use veilmark_core::Watermarker;

/// One row of the robustness table.
pub struct Row {
    /// Human-readable attack name.
    pub attack: String,
    /// Outcome on the dithered embed.
    pub dithered: Outcome,
    /// Outcome on the undithered twin (A/B), if requested.
    pub plain: Option<Outcome>,
}

/// Whether a payload was recovered, and with what confidence.
#[derive(Clone, Copy, PartialEq)]
pub enum Outcome {
    /// Payload recovered; value is the mean |soft metric|.
    Detected(f32),
    /// No class validated.
    Missed,
}

impl Outcome {
    fn cell(self) -> String {
        match self {
            Outcome::Detected(c) => format!("ok  ({c:.2})"),
            Outcome::Missed => "MISS".to_string(),
        }
    }

    fn json(self) -> String {
        match self {
            Outcome::Detected(c) => format!("{{\"ok\": true, \"confidence\": {:.4}}}", c),
            Outcome::Missed => "{\"ok\": false}".to_string(),
        }
    }
}

fn attempt(img: &Rgb8, wm: &Watermarker) -> Outcome {
    match wm.extract_rgb(&img.data, img.w, img.h) {
        Ok(r) => Outcome::Detected(r.confidence),
        Err(_) => Outcome::Missed,
    }
}

fn embed(img: &Rgb8, wm: &Watermarker, payload: &[u8]) -> Result<Rgb8, String> {
    let mut out = img.clone();
    wm.embed_rgb_in_place(&mut out.data, out.w, out.h, payload)
        .map_err(|e| e.to_string())?;
    Ok(out)
}

/// Embeds `payload` into `orig` with `wm` (and with `plain`, when given),
/// then runs the full matrix including geometric recovery against `orig`.
///
/// # Errors
/// Embedding failed (payload too large for the image, …), or the image is
/// wider/taller than JPEG's 65 535-pixel limit — in that case the JPEG rows
/// would silently test the *unattacked* image, so the run is refused.
pub fn run(
    orig: &Rgb8,
    wm: &Watermarker,
    plain: Option<&Watermarker>,
    payload: &[u8],
) -> Result<Vec<Row>, String> {
    check_jpeg_size(orig)?;
    let img = embed(orig, wm, payload)?;
    let plain_img = match plain {
        Some(p) => Some(embed(orig, p, payload)?),
        None => None,
    };
    Ok(run_marked(&img, plain_img.as_ref(), wm, plain, Some(orig)))
}

/// JPEG cannot encode a side longer than 65 535 px; `veilmark_attacks::jpeg`
/// returns its input unchanged there, which would fabricate "ok" rows.
pub(crate) fn check_jpeg_size(img: &Rgb8) -> Result<(), String> {
    if img.w > 65_535 || img.h > 65_535 {
        return Err(format!(
            "image is {}x{}; JPEG attacks are limited to 65535 px per side, \
             so the matrix would report unattacked results",
            img.w, img.h
        ));
    }
    Ok(())
}

/// Runs the matrix on an already watermarked image (`img` = dithered,
/// `plain_img` = undithered twin). `orig` enables the recovery rows.
#[must_use]
pub fn run_marked(
    img: &Rgb8,
    plain_img: Option<&Rgb8>,
    wm: &Watermarker,
    plain: Option<&Watermarker>,
    orig: Option<&Rgb8>,
) -> Vec<Row> {
    let mut rows: Vec<Row> = Vec::new();
    let read_plain = |attack: &dyn Fn(&Rgb8) -> Rgb8| -> Option<Outcome> {
        match (plain_img, plain) {
            (Some(pi), Some(p)) => Some(attempt(&attack(pi), p)),
            _ => None,
        }
    };

    rows.push(Row {
        attack: "clean".into(),
        dithered: attempt(img, wm),
        plain: plain_img.zip(plain).map(|(pi, p)| attempt(pi, p)),
    });

    // Each attack is applied to both twins independently; the twins are
    // different formats and must never be read with each other's engine.
    macro_rules! both {
        ($name:expr, $attack:expr) => {{
            let attack = $attack;
            let a = attack(img);
            rows.push(Row {
                attack: $name.to_string(),
                dithered: attempt(&a, wm),
                plain: read_plain(&attack),
            });
        }};
    }

    for q in [90u8, 75, 60, 50, 40, 30, 20] {
        both!(format!("jpeg q={q}"), |i: &Rgb8| veilmark_attacks::jpeg(
            i, q
        ));
    }
    for s in [0.8f64, 0.6, 0.5] {
        both!(format!("resize x{s:.1} (no restore)"), |i: &Rgb8| {
            veilmark_attacks::resize(i, s)
        });
    }
    for r in [0.9f64, 0.7, 1.1] {
        both!(format!("brightness x{r}"), |i: &Rgb8| {
            veilmark_attacks::brightness(i, r)
        });
    }
    both!(
        "greyscale (BT.601)",
        |i: &Rgb8| veilmark_attacks::grayscale(i)
    );
    both!(
        "salt & pepper 1%",
        |i: &Rgb8| veilmark_attacks::salt_pepper(i, 0.01, 7, [255; 3])
    );
    both!("occlusion 3 × 15%", |i: &Rgb8| veilmark_attacks::occlude(
        i, 3, 0.15, 11, [255; 3]
    ));
    both!("rotate 45° and back", |i: &Rgb8| {
        let a = veilmark_attacks::rotate(i, 45.0, [255; 3]);
        veilmark_attacks::rotate(&a, -45.0, [255; 3])
    });
    both!("crop 10% border, padded back", |i: &Rgb8| {
        veilmark_attacks::crop_pad_back(
            i,
            i.w / 10,
            i.h / 10,
            i.w * 8 / 10,
            i.h * 8 / 10,
            i.w,
            i.h,
            [255; 3],
        )
    });
    // One-axis crops from the original project's README (vertical /
    // horizontal crop with padding):
    // the grid stays aligned vertically but loses the horizontal blocks.
    both!("crop 10% height only, padded back", |i: &Rgb8| {
        veilmark_attacks::crop_v(i, 0.1, [255; 3])
    });
    both!("crop 10% width only, padded back", |i: &Rgb8| {
        veilmark_attacks::crop_h(i, 0.1, [255; 3])
    });

    if let Some(orig) = orig {
        // Screenshot-style attack: keep the centre 80 %, rescale it, then
        // recover the placement with the original as template. A larger crop
        // leaves too few repeats per bit — a capacity limit, not a recovery
        // failure (docs/robustness.md).
        let (x, y, cw, ch) = (img.w / 10, img.h / 10, img.w * 8 / 10, img.h * 8 / 10);
        let cropped = veilmark_attacks::crop(img, x, y, cw, ch, [255; 3]);
        for s in [0.8f64, 1.25] {
            let scaled = veilmark_attacks::resize(&cropped, s);
            let (est, restored) = veilmark_recover::estimate_and_restore(orig, &scaled, 0.5, 2.0);
            rows.push(Row {
                attack: format!(
                    "crop 10% + scale x{s:.2}, recovered (x={} y={} s={:.3} ncc={:.2})",
                    est.x, est.y, est.scale, est.score
                ),
                dithered: attempt(&restored, wm),
                plain: None,
            });
        }
    }
    rows
}

/// Prints the table to stdout.
pub fn print_table(rows: &[Row]) {
    println!("{:<60} {:>11}  undithered", "attack", "dithered");
    for r in rows {
        let p = r.plain.map(Outcome::cell).unwrap_or_else(|| "-".into());
        println!("{:<60} {:>11}  {}", r.attack, r.dithered.cell(), p);
    }
}

/// Serialises the table as JSON.
#[must_use]
pub fn to_json(rows: &[Row]) -> String {
    let mut s = String::from("[\n");
    for (i, r) in rows.iter().enumerate() {
        let p = r.plain.map(Outcome::json).unwrap_or_else(|| "null".into());
        s += &format!(
            "  {{\"attack\": \"{}\", \"dithered\": {}, \"undithered\": {p}}}",
            r.attack,
            r.dithered.json()
        );
        if i + 1 < rows.len() {
            s.push(',');
        }
        s.push('\n');
    }
    s += "]\n";
    s
}
