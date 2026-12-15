//! `veilmark` — command-line companion for the VeilMark blind watermark.
//!
//! Embedding is the frontend's job (wasm); this tool is the reading side:
//! it extracts payloads from images that left the browser, measures how much
//! abuse a watermark survives, and undoes crop/scale attacks when the
//! original image is available. For the *screen* watermark — the one a web
//! page repeats over its whole viewport — it also renders the tile
//! (`screen-tile`) and reads screenshots back (`screen-extract`).

#![forbid(unsafe_code)]

use std::path::PathBuf;
use std::process::ExitCode;
use std::time::Instant;

use clap::{Parser, Subcommand};
use veilmark_core::image::{Rgb8, Rgba8};
use veilmark_core::{Keys, ScreenReader, Strength, Watermarker};

mod imaging;
mod robustness;
mod screen;
use imaging::{load_rgb, load_rgba};

/// Blind image watermarking: embed, extract, benchmark, attack, recover —
/// and mark and read whole pages (screen watermark).
#[derive(Parser, Debug)]
#[command(name = "veilmark", version, about, propagate_version = true)]
struct Cli {
    #[command(subcommand)]
    command: Command,
}

#[derive(Subcommand, Debug)]
enum Command {
    /// Embed a payload into an image.
    Embed {
        /// Input image (PNG or JPEG).
        #[arg(short, long)]
        input: PathBuf,
        /// Output image (PNG or JPEG by extension).
        #[arg(short, long)]
        output: PathBuf,
        /// Payload text (UTF-8, 1..=256 bytes) or hex with `hex:` prefix.
        #[arg(short, long)]
        payload: String,
        /// Block seed (per-block shuffle + dither).
        #[arg(long, default_value_t = 1)]
        block_seed: u32,
        /// Payload seed (coded-bit permutation).
        #[arg(long, default_value_t = 1)]
        payload_seed: u32,
        /// Strength: light | standard | strong | "d1,d2".
        #[arg(long, default_value = "standard")]
        strength: String,
        /// JPEG quality 1..=100 when the output is a JPEG.
        #[arg(long, default_value_t = 95)]
        jpeg_quality: u8,
    },
    /// Extract a payload from an image (tries every payload class).
    Extract {
        /// Input image (PNG or JPEG).
        #[arg(short, long)]
        input: PathBuf,
        /// Block seed.
        #[arg(long, default_value_t = 1)]
        block_seed: u32,
        /// Payload seed.
        #[arg(long, default_value_t = 1)]
        payload_seed: u32,
        /// Strength: light | standard | strong | "d1,d2".
        #[arg(long, default_value = "standard")]
        strength: String,
        /// Print the payload as hex instead of text.
        #[arg(long)]
        hex: bool,
        /// Exit with status 0 even when no watermark is detected.
        #[arg(long)]
        allow_miss: bool,
        /// Damaged image: print the strongest class even when its CRC fails.
        /// The payload is then a hint (`crc=false`), never evidence; the exit
        /// status stays `3` so scripts do not mistake it for a detection.
        #[arg(long)]
        best_effort: bool,
    },
    /// Render the screen watermark tile (256×256 PNG, opaque, grey): the
    /// image a web page repeats over its viewport as an overlay that is hard
    /// to see on a flat, light page. Read it back with `screen-extract`.
    ScreenTile {
        /// Output PNG. It must stay lossless: JPEG would blur the tile's
        /// one-level steps.
        #[arg(short, long)]
        output: PathBuf,
        /// Payload: 1..=4 bytes — text (UTF-8), or hex with the `hex:`
        /// prefix (`hex:00123456` is `123456` packed as two decimal digits
        /// per byte).
        #[arg(short, long)]
        payload: String,
        /// Block seed (pilot chips, their pattern, the inversions).
        #[arg(long, default_value_t = 1)]
        block_seed: u32,
        /// Payload seed (tinted cells, coded-bit permutation).
        #[arg(long, default_value_t = 1)]
        payload_seed: u32,
    },
    /// Read the screen watermark from a page screenshot. Finds the tile
    /// grid on its own, so the screenshot may be cropped, rescaled and
    /// JPEG-compressed. Prints the four payload bytes as hex.
    ScreenExtract {
        /// Input image (PNG or JPEG).
        #[arg(short, long)]
        input: PathBuf,
        /// Block seed.
        #[arg(long, default_value_t = 1)]
        block_seed: u32,
        /// Payload seed.
        #[arg(long, default_value_t = 1)]
        payload_seed: u32,
        /// Tile period in image pixels when it is known (`256 × scale`; 384
        /// for a page captured at 1.5× and not resized afterwards): skips
        /// the period search.
        #[arg(long, value_name = "PX")]
        tile_px: Option<f32>,
        /// Exit with status 0 even when no watermark is detected.
        #[arg(long)]
        allow_miss: bool,
        /// Print the read (or the search diagnostics of a miss) as JSON.
        #[arg(long)]
        json: bool,
    },
    /// Apply one or more attacks, then try to extract. With `--original`,
    /// geometric attacks are undone by template matching first.
    Attack {
        /// Watermarked input image.
        #[arg(short, long)]
        input: PathBuf,
        /// Attack spec (repeatable): jpeg:30, resize:0.6, crop:0.1 (cut and
        /// pad back), cropv:0.1 / croph:0.1 (one axis only, pad back),
        /// croponly:0.1 (cut away — recoverable with --original),
        /// cropshift:1, brightness:0.8, gray, salt:0.01, occlude:0.15,
        /// rotate:45.
        #[arg(short, long = "attack", value_name = "SPEC")]
        attacks: Vec<String>,
        /// Original (unwatermarked) image for geometric recovery.
        #[arg(long)]
        original: Option<PathBuf>,
        /// Save the attacked (and possibly restored) image here.
        #[arg(long)]
        save: Option<PathBuf>,
        #[arg(long, default_value_t = 1)]
        block_seed: u32,
        #[arg(long, default_value_t = 1)]
        payload_seed: u32,
        #[arg(long, default_value = "standard")]
        strength: String,
        /// Scale search range for recovery, e.g. "0.5,2".
        #[arg(long, default_value = "0.5,2")]
        scale: String,
    },
    /// Run the standard attack matrix: embed `--payload` into the *original*
    /// image, attack the watermarked copy in a dozen ways, try to read each.
    /// `--compare-plain` does the same with the undithered lattice.
    Robustness {
        /// Original (unwatermarked) image.
        #[arg(short, long)]
        input: PathBuf,
        /// Payload text or `hex:` string.
        #[arg(short, long, default_value = "id-0000001|id-0001")]
        payload: String,
        #[arg(long, default_value_t = 1)]
        block_seed: u32,
        #[arg(long, default_value_t = 1)]
        payload_seed: u32,
        #[arg(long, default_value = "standard")]
        strength: String,
        /// Also test an undithered embed of the same payload (A/B).
        #[arg(long)]
        compare_plain: bool,
        /// Skip the geometric recovery rows.
        #[arg(long)]
        no_recovery: bool,
        /// Output the results as JSON.
        #[arg(long)]
        json: bool,
    },
    /// Coded-bit error-rate sweep over JPEG qualities, dithered vs undithered:
    /// shows where each lattice breaks and whether the break is monotonic.
    Sweep {
        /// Original (unwatermarked) image.
        #[arg(short, long)]
        input: PathBuf,
        /// Payload text or `hex:` string.
        #[arg(short, long, default_value = "id-0000001|id-0001")]
        payload: String,
        #[arg(long, default_value_t = 1)]
        block_seed: u32,
        #[arg(long, default_value_t = 1)]
        payload_seed: u32,
        #[arg(long, default_value = "standard")]
        strength: String,
        #[arg(long, default_value_t = 20)]
        jpeg_min: u8,
        #[arg(long, default_value_t = 60)]
        jpeg_max: u8,
        #[arg(long, default_value_t = 2)]
        jpeg_step: u8,
    },
    /// Undo a crop + scale attack against the original image.
    Recover {
        /// Original (unwatermarked) image.
        #[arg(long)]
        original: PathBuf,
        /// Attacked image.
        #[arg(short, long)]
        input: PathBuf,
        /// Restored image output (PNG).
        #[arg(short, long)]
        output: PathBuf,
        /// Scale search range, e.g. "0.5,2".
        #[arg(long, default_value = "0.5,2")]
        scale: String,
    },
    /// Time embed/extract on an image.
    Bench {
        #[arg(short, long)]
        input: PathBuf,
        #[arg(long, default_value_t = 5)]
        iterations: u32,
        #[arg(long, default_value_t = 1)]
        block_seed: u32,
        #[arg(long, default_value_t = 1)]
        payload_seed: u32,
        #[arg(long, default_value = "standard")]
        strength: String,
    },
    /// Generate the synthetic "document page" test image (PNG).
    Gen {
        /// Output PNG.
        #[arg(short, long)]
        output: PathBuf,
        /// WIDTHxHEIGHT, default 640x480.
        #[arg(long, value_name = "WxH", default_value = "640x480")]
        size: String,
    },
    /// Show capacity, payload limits and the smallest usable image size.
    Inspect {
        /// Image to inspect (omit to query a size with --size).
        #[arg(short, long)]
        input: Option<PathBuf>,
        /// WIDTHxHEIGHT, e.g. 1920x1080.
        #[arg(long, value_name = "WxH")]
        size: Option<String>,
    },
}

fn parse_payload(spec: &str) -> Result<Vec<u8>, String> {
    if let Some(hex) = spec.strip_prefix("hex:") {
        let hex = hex.trim().as_bytes();
        if hex.len() % 2 != 0 {
            return Err("hex payload must have an even number of digits".into());
        }
        // Byte-wise: slicing a `&str` by index would panic on a multibyte
        // character (e.g. `hex:a€`), and the error must be a `Result`.
        hex.chunks_exact(2)
            .map(|pair| {
                let digits = std::str::from_utf8(pair)
                    .map_err(|_| "bad hex payload: non-ASCII digit".to_string())?;
                u8::from_str_radix(digits, 16).map_err(|e| format!("bad hex payload: {e}"))
            })
            .collect()
    } else {
        Ok(spec.as_bytes().to_vec())
    }
}

fn parse_size(s: &str) -> Result<(u32, u32), String> {
    let (a, b) = s
        .split_once('x')
        .ok_or_else(|| format!("size must be WxH, got {s:?}"))?;
    Ok((
        a.parse().map_err(|_| format!("bad width {a:?}"))?,
        b.parse().map_err(|_| format!("bad height {b:?}"))?,
    ))
}

fn parse_strength(spec: &str) -> Result<Strength, String> {
    Strength::parse(spec).map_err(|e| e.to_string())
}

fn parse_scale(spec: &str) -> Result<(f64, f64), String> {
    let (a, b) = spec
        .split_once(',')
        .ok_or_else(|| format!("scale range must be \"min,max\", got {spec:?}"))?;
    let min: f64 = a
        .trim()
        .parse()
        .map_err(|_| format!("bad scale min {a:?}"))?;
    let max: f64 = b
        .trim()
        .parse()
        .map_err(|_| format!("bad scale max {b:?}"))?;
    // `0.5,inf` used to be accepted and silently clamped to 1.0 by the
    // recover crate; reject it here so the user sees the real range.
    if !min.is_finite() || !max.is_finite() || min <= 0.0 || max < min {
        return Err(format!(
            "scale range must satisfy 0 < min <= max with finite values, got {spec:?}"
        ));
    }
    Ok((min, max))
}

fn engine(block_seed: u32, payload_seed: u32, strength: &str) -> Result<Watermarker, String> {
    let st = parse_strength(strength)?;
    Watermarker::new(Keys::new(block_seed, payload_seed), st).map_err(|e| e.to_string())
}

fn engine_plain(block_seed: u32, payload_seed: u32, strength: &str) -> Result<Watermarker, String> {
    Ok(engine(block_seed, payload_seed, strength)?
        .with_dither(false)
        .with_brightness_retry(false))
}

fn print_report(report: &veilmark_core::ExtractReport, as_hex: bool) {
    if as_hex {
        println!("{}", report.payload_hex());
    } else if let Some(text) = report.text() {
        // The payload comes from an untrusted image; escape control
        // characters so it cannot drive the terminal (CSI, OSC, …).
        println!("{}", printable(&text));
    } else {
        println!("{}", report.payload_hex());
    }
    eprintln!(
        "class={} bytes={} ber={:.4} confidence={:.3} crc={}",
        report.class,
        report.payload.len(),
        report.ber_estimate,
        report.confidence,
        report.crc_ok
    );
    if !report.crc_ok {
        eprintln!("best effort: the CRC did not validate; treat the payload as a hint");
    }
}

fn main() -> ExitCode {
    let cli = Cli::parse();
    match run(cli) {
        Ok(code) => code,
        Err(msg) => {
            eprintln!("error: {msg}");
            ExitCode::from(2)
        }
    }
}

fn run(cli: Cli) -> Result<ExitCode, String> {
    match cli.command {
        Command::Embed {
            input,
            output,
            payload,
            block_seed,
            payload_seed,
            strength,
            jpeg_quality,
        } => {
            let rgba = load_rgba(&input)?;
            let payload = parse_payload(&payload)?;
            let wm = engine(block_seed, payload_seed, &strength)?;
            let out = wm
                .embed_rgba(&rgba.data, rgba.w, rgba.h, &payload)
                .map_err(|e| e.to_string())?;
            let img = Rgba8::from_vec(rgba.w, rgba.h, out).map_err(|e| e.to_string())?;
            imaging::save_image(&output, &img, jpeg_quality)?;
            println!(
                "embedded {} bytes into {}x{} (class {}) → {}",
                payload.len(),
                rgba.w,
                rgba.h,
                veilmark_core::PayloadClass::for_len(payload.len()).map_or("-", |c| c.label()),
                output.display()
            );
            Ok(ExitCode::SUCCESS)
        }
        Command::Extract {
            input,
            block_seed,
            payload_seed,
            strength,
            hex,
            allow_miss,
            best_effort,
        } => {
            let rgba = load_rgba(&input)?;
            let wm = engine(block_seed, payload_seed, &strength)?;
            let read = if best_effort {
                wm.extract_best_effort_rgba(&rgba.data, rgba.w, rgba.h)
                    .map(|r| (r, true))
            } else {
                wm.extract_rgba(&rgba.data, rgba.w, rgba.h)
                    .map(|r| (r, false))
            };
            match read {
                Ok((report, forced)) => {
                    print_report(&report, hex);
                    // A forced read is never a detection: the CRC did not
                    // validate, so the exit status stays 3 for scripts.
                    Ok(if forced && !report.crc_ok {
                        if allow_miss {
                            ExitCode::SUCCESS
                        } else {
                            ExitCode::from(3)
                        }
                    } else {
                        ExitCode::SUCCESS
                    })
                }
                Err(e) => {
                    eprintln!("{e}");
                    // 3 means "ran fine, no watermark" — anything else (bad
                    // buffer, image too small/large) is a usage/IO failure (2)
                    // and must not be silently reported as a clean miss.
                    let miss = matches!(e, veilmark_core::Error::NotDetected { .. });
                    Ok(if miss && allow_miss {
                        ExitCode::SUCCESS
                    } else if miss {
                        ExitCode::from(3)
                    } else {
                        ExitCode::from(2)
                    })
                }
            }
        }
        Command::ScreenTile {
            output,
            payload,
            block_seed,
            payload_seed,
        } => {
            let ext = output
                .extension()
                .and_then(|e| e.to_str())
                .unwrap_or_default()
                .to_ascii_lowercase();
            if ext != "png" {
                return Err(format!(
                    "{}: the screen tile must be a .png — a lossy format blurs its one-level steps",
                    output.display()
                ));
            }
            let payload = parse_payload(&payload)?;
            let tile =
                veilmark_core::screen_tile_rgba(&payload, Keys::new(block_seed, payload_seed))
                    .map_err(|e| e.to_string())?;
            let img = Rgba8::from_vec(
                veilmark_core::screen::TILE_PX as u32,
                veilmark_core::screen::TILE_PX as u32,
                tile,
            )
            .map_err(|e| e.to_string())?;
            imaging::save_image(&output, &img, 95)?;
            println!(
                "wrote the {}×{} screen tile for {} payload bytes → {}",
                img.w,
                img.h,
                payload.len(),
                output.display()
            );
            Ok(ExitCode::SUCCESS)
        }
        Command::ScreenExtract {
            input,
            block_seed,
            payload_seed,
            tile_px,
            allow_miss,
            json,
        } => {
            let rgba = load_rgba(&input)?;
            let reader = ScreenReader::new(Keys::new(block_seed, payload_seed));
            let t0 = Instant::now();
            let probe = match tile_px {
                Some(t) => reader.probe_rgba_at(&rgba.data, rgba.w, rgba.h, t),
                None => reader.probe_rgba(&rgba.data, rgba.w, rgba.h, None),
            }
            .map_err(|e| e.to_string())?;
            let line = screen::diagnostics(&probe, t0.elapsed().as_millis());
            if json {
                println!("{}", screen::to_json(&probe));
                eprintln!("{line}");
                Ok(ExitCode::SUCCESS)
            } else if let Some(report) = &probe.report {
                println!("{}", report.payload_hex());
                eprintln!("{line}");
                Ok(ExitCode::SUCCESS)
            } else {
                eprintln!(
                    "no valid screen watermark in {} ({}x{}) with these keys",
                    input.display(),
                    rgba.w,
                    rgba.h
                );
                eprintln!("{line}");
                Ok(if allow_miss {
                    ExitCode::SUCCESS
                } else {
                    ExitCode::from(3)
                })
            }
        }
        Command::Attack {
            input,
            attacks,
            original,
            save,
            block_seed,
            payload_seed,
            strength,
            scale,
        } => {
            let rgba = load_rgba(&input)?;
            let wm = engine(block_seed, payload_seed, &strength)?;
            let mut current = rgba.to_rgb();
            let mut names = Vec::new();
            for spec in &attacks {
                let atk = veilmark_attacks::Attack::parse(spec)?;
                if matches!(atk, veilmark_attacks::Attack::Jpeg(_)) {
                    robustness::check_jpeg_size(&current)?;
                }
                let (name, out) = atk.apply(&current);
                eprintln!("attack {spec}: {name}");
                current = out;
                names.push(spec.clone());
            }
            let (min_s, max_s) = parse_scale(&scale)?;
            let restored = match original {
                Some(o) => {
                    let orig = load_rgb(&o)?;
                    let (est, restored) =
                        veilmark_recover::estimate_and_restore(&orig, &current, min_s, max_s);
                    eprintln!(
                        "recovery: x={} y={} w={} h={} scale={:.4} score={:.3}",
                        est.x, est.y, est.w, est.h, est.scale, est.score
                    );
                    if est.score < 0.5 {
                        eprintln!(
                            "warning: recovery estimate is unreliable (ncc {:.2} < 0.50) — the \
                             attacked image probably contains margins the original does not, \
                             or was not a plain crop",
                            est.score
                        );
                    }
                    Some(restored)
                }
                None => None,
            };
            if let Some(path) = save {
                let to_save = restored.as_ref().unwrap_or(&current);
                imaging::save_image(&path, &Rgba8::from_rgb(to_save), 95)?;
            }
            let candidate = restored.as_ref().unwrap_or(&current);
            match wm.extract_rgb(&candidate.data, candidate.w, candidate.h) {
                Ok(report) => {
                    println!("DETECTED after [{}]", names.join(", "));
                    print_report(&report, false);
                    Ok(ExitCode::SUCCESS)
                }
                Err(e) => {
                    println!("NOT DETECTED after [{}]: {e}", names.join(", "));
                    Ok(ExitCode::from(3))
                }
            }
        }
        Command::Robustness {
            input,
            payload,
            block_seed,
            payload_seed,
            strength,
            compare_plain,
            no_recovery,
            json,
        } => {
            let orig = load_rgb(&input)?;
            let payload = parse_payload(&payload)?;
            let wm = engine(block_seed, payload_seed, &strength)?;
            let plain = if compare_plain {
                Some(engine_plain(block_seed, payload_seed, &strength)?)
            } else {
                None
            };
            let results = robustness::run(&orig, &wm, plain.as_ref(), &payload)?;
            let results = if no_recovery {
                results
                    .into_iter()
                    .filter(|r| !r.attack.contains("recovered"))
                    .collect()
            } else {
                results
            };
            if json {
                println!("{}", robustness::to_json(&results));
            } else {
                robustness::print_table(&results);
            }
            Ok(ExitCode::SUCCESS)
        }
        Command::Sweep {
            input,
            payload,
            block_seed,
            payload_seed,
            strength,
            jpeg_min,
            jpeg_max,
            jpeg_step,
        } => {
            let orig = load_rgb(&input)?;
            // The whole sweep is JPEG re-encodes; refuse images the codec
            // cannot write instead of printing rows for the unattacked image.
            robustness::check_jpeg_size(&orig)?;
            let payload = parse_payload(&payload)?;
            let class = veilmark_core::PayloadClass::for_len(payload.len()).ok_or_else(|| {
                format!("payload of {} bytes is empty or too large", payload.len())
            })?;
            let wm = engine(block_seed, payload_seed, &strength)?.with_brightness_retry(false);
            let plain = engine_plain(block_seed, payload_seed, &strength)?;
            let codeword = veilmark_core::conv::encode(&veilmark_core::payload::build_info_bits(
                &payload, class,
            ));
            let mut marked_d = orig.clone();
            wm.embed_rgb_in_place(&mut marked_d.data, marked_d.w, marked_d.h, &payload)
                .map_err(|e| e.to_string())?;
            let mut marked_p = orig.clone();
            plain
                .embed_rgb_in_place(&mut marked_p.data, marked_p.w, marked_p.h, &payload)
                .map_err(|e| e.to_string())?;
            let stats = |img: &Rgb8, eng: &Watermarker| -> (f32, f32, bool) {
                let m = eng
                    .coded_metrics_rgb(&img.data, img.w, img.h, class)
                    .unwrap_or_default();
                let n = m.len().max(1);
                let ber = m
                    .iter()
                    .zip(&codeword)
                    .filter(|(v, c)| ((**v > 0.0) as u8) != **c)
                    .count() as f32
                    / n as f32;
                let margin = m.iter().map(|v| v.abs()).sum::<f32>() / n as f32;
                let ok = eng.extract_rgb(&img.data, img.w, img.h).is_ok();
                (ber, margin, ok)
            };
            println!(
                "{:>7}  {:>22}  {:>22}",
                "jpeg q", "dithered: ber margin dec", "undithered: ber margin dec"
            );
            let (mut q, max, step) = (jpeg_min.max(1), jpeg_max.min(100), jpeg_step.max(1));
            loop {
                let (ad, ap) = (
                    veilmark_attacks::jpeg(&marked_d, q),
                    veilmark_attacks::jpeg(&marked_p, q),
                );
                let (bd, md, od) = stats(&ad, &wm);
                let (bp, mp, op) = stats(&ap, &plain);
                println!(
                    "{:>7}  {:>8.1}% {:>6.2} {:>4}  {:>8.1}% {:>6.2} {:>4}",
                    q,
                    bd * 100.0,
                    md,
                    if od { "ok" } else { "-" },
                    bp * 100.0,
                    mp,
                    if op { "ok" } else { "-" }
                );
                if q >= max {
                    break;
                }
                q = q.saturating_add(step).min(max);
            }
            Ok(ExitCode::SUCCESS)
        }
        Command::Recover {
            original,
            input,
            output,
            scale,
        } => {
            let orig = load_rgb(&original)?;
            let attacked = load_rgb(&input)?;
            let (min_s, max_s) = parse_scale(&scale)?;
            let t0 = Instant::now();
            let (est, restored) =
                veilmark_recover::estimate_and_restore(&orig, &attacked, min_s, max_s);
            eprintln!(
                "estimate: x={} y={} w={} h={} scale={:.4} score={:.3} ({} ms)",
                est.x,
                est.y,
                est.w,
                est.h,
                est.scale,
                est.score,
                t0.elapsed().as_millis()
            );
            imaging::save_image(&output, &Rgba8::from_rgb(&restored), 95)?;
            println!(
                "restored {}x{} → {}",
                restored.w,
                restored.h,
                output.display()
            );
            Ok(ExitCode::SUCCESS)
        }
        Command::Bench {
            input,
            iterations,
            block_seed,
            payload_seed,
            strength,
        } => {
            let rgba = load_rgba(&input)?;
            let wm = engine(block_seed, payload_seed, &strength)?;
            let payload = b"veilmark-bench-payload";
            let mut buf = rgba.data.clone();
            wm.embed_rgba_in_place(&mut buf, rgba.w, rgba.h, payload)
                .map_err(|e| e.to_string())?;
            let t0 = Instant::now();
            for _ in 0..iterations {
                buf.copy_from_slice(&rgba.data);
                wm.embed_rgba_in_place(&mut buf, rgba.w, rgba.h, payload)
                    .map_err(|e| e.to_string())?;
            }
            let embed = t0.elapsed().as_secs_f64() * 1000.0 / f64::from(iterations.max(1));
            let t1 = Instant::now();
            let mut ok = 0;
            for _ in 0..iterations {
                if wm.extract_rgba(&buf, rgba.w, rgba.h).is_ok() {
                    ok += 1;
                }
            }
            let extract = t1.elapsed().as_secs_f64() * 1000.0 / f64::from(iterations.max(1));
            let marked = wm
                .embed_rgba(&rgba.data, rgba.w, rgba.h, payload)
                .map_err(|e| e.to_string())?;
            println!(
                "{}x{}  embed {:.2} ms  extract {:.2} ms  (extract ok {}/{})  psnr {:.2} dB  threads {}",
                rgba.w,
                rgba.h,
                embed,
                extract,
                ok,
                iterations,
                psnr_rgba(&rgba.data, &marked),
                threads_label()
            );
            Ok(ExitCode::SUCCESS)
        }
        Command::Gen { output, size } => {
            let (w, h) = parse_size(&size)?;
            let img = veilmark_core::image::document_like(w, h);
            imaging::save_image(&output, &img, 95)?;
            println!("wrote {}x{} → {}", w, h, output.display());
            Ok(ExitCode::SUCCESS)
        }
        Command::Inspect { input, size } => {
            let (w, h) = match (input, size) {
                (Some(path), _) => {
                    let img = load_rgba(&path)?;
                    (img.w, img.h)
                }
                (None, Some(s)) => {
                    let (a, b) = s
                        .split_once('x')
                        .ok_or_else(|| format!("size must be WxH, got {s:?}"))?;
                    (
                        a.parse().map_err(|_| format!("bad width {a:?}"))?,
                        b.parse().map_err(|_| format!("bad height {b:?}"))?,
                    )
                }
                (None, None) => return Err("provide --input or --size".into()),
            };
            print!("{}", inspect(w, h)?);
            Ok(ExitCode::SUCCESS)
        }
    }
}

fn inspect(w: u32, h: u32) -> Result<String, String> {
    let dims = veilmark_core::Dims::new(w, h).map_err(|e| e.to_string())?;
    let cap = dims.block_num;
    let max = veilmark_core::max_payload_len(w, h).map_err(|e| e.to_string())?;
    let mut s = format!(
        "image {w}x{h}: LL {}x{}, {} blocks per channel\n",
        dims.ca_w, dims.ca_h, cap
    );
    s += "payload class  coded bits  image needs (approx)\n";
    for c in veilmark_core::PayloadClass::ALL {
        let (mw, mh) = veilmark_core::Dims::min_image_for_blocks(c.coded_bits());
        let fits = if c.coded_bits() <= cap { "fits" } else { "-" };
        s += &format!(
            "{:>12}  {:>10}  {}x{}  {fits}\n",
            c.label(),
            c.coded_bits(),
            mw,
            mh
        );
    }
    s += &format!("max payload here: {max} bytes\n");
    Ok(s)
}

fn threads_label() -> String {
    #[cfg(all(feature = "parallel", not(target_arch = "wasm32")))]
    {
        format!(
            "{}",
            std::thread::available_parallelism().map_or(1, |n| n.get())
        )
    }
    #[cfg(not(all(feature = "parallel", not(target_arch = "wasm32"))))]
    {
        "1".to_string()
    }
}

/// `s` with every control character (C0, DEL, C1) rendered as `\u{..}`, so a
/// payload from an untrusted image cannot emit terminal escape sequences.
fn printable(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    for c in s.chars() {
        if c.is_control() {
            out.push_str(&format!("\\u{{{:x}}}", u32::from(c)));
        } else {
            out.push(c);
        }
    }
    out
}

fn psnr_rgba(a: &[u8], b: &[u8]) -> f64 {
    let mut se = 0f64;
    let mut n = 0usize;
    for (pa, pb) in a.chunks_exact(4).zip(b.chunks_exact(4)) {
        for k in 0..3 {
            let d = f64::from(i16::from(pa[k]) - i16::from(pb[k]));
            se += d * d;
            n += 1;
        }
    }
    if se == 0.0 {
        return f64::INFINITY;
    }
    10.0 * (255.0f64 * 255.0 * n as f64 / se).log10()
}

#[cfg(test)]
mod tests {
    use super::*;
    use clap::CommandFactory;

    #[test]
    fn arg_definitions_are_valid() {
        // Catches duplicate short flags — `recover` used to give both
        // `--original` and `--output` the `-o` short, so the documented
        // command failed with "cannot be used multiple times".
        Cli::command().debug_assert();
    }

    #[test]
    fn hex_payload_rejects_non_ascii_without_panicking() {
        // `hex:a€` used to panic on a `&str` byte-index slice.
        let err = parse_payload("hex:a€").unwrap_err();
        assert!(err.contains("hex"), "{err}");
        assert_eq!(
            parse_payload("hex:deadBEEF").unwrap(),
            vec![0xde, 0xad, 0xbe, 0xef]
        );
        assert!(parse_payload("hex:abc").is_err());
    }

    #[test]
    fn text_payload_is_utf8_bytes() {
        assert_eq!(parse_payload("用户-1").unwrap(), "用户-1".as_bytes());
    }

    #[test]
    fn control_characters_are_escaped() {
        assert_eq!(printable("a\u{1b}[31mb"), "a\\u{1b}[31mb");
        assert_eq!(printable("用户\nok"), "用户\\u{a}ok");
        assert_eq!(printable("plain"), "plain");
    }

    #[test]
    fn scale_range_rejects_non_finite_values() {
        assert!(parse_scale("0.5,inf").is_err());
        assert!(parse_scale("nan,2").is_err());
        assert_eq!(parse_scale("0.5, 2").unwrap(), (0.5, 2.0));
    }
}
