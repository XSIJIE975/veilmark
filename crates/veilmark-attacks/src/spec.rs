//! Textual attack specifications for the CLI (`jpeg:30`, `crop:0.1`, …).

use veilmark_core::image::Rgb8;

use crate::{
    brightness, crop, crop_h, crop_pad_back, crop_v, grayscale, jpeg, occlude, resize, rotate,
    salt_pepper,
};

/// Background invented where an attack has to fill pixels (crop borders,
/// rotation margins): white, like a screenshot canvas.
const WHITE: [u8; 3] = [255; 3];
/// Colour of occluding boxes and of pepper noise: black.
const BLACK: [u8; 3] = [0; 3];
/// Default LCG seed shared by the randomised attacks.
const DEFAULT_SEED: u64 = 0x9E37_79B9_7F4A_7C15;
/// Border fraction used by [`Attack::CropShift`].
const CROP_SHIFT_BORDER: f64 = 0.10;
/// Number of rectangles used by [`Attack::Occlude`].
const OCCLUDE_RECTS: usize = 3;
/// Every accepted form, listed in error messages.
const FORMS: &str = "jpeg:<1-100>, resize:<scale>, crop:<0-0.5>, cropv:<0-0.5>, \
                    croph:<0-0.5>, cropshift:<px>, brightness:<ratio>, gray, salt:<0-1>, \
                    occlude:<0-1>, rotate:<degrees>";

/// A textual attack spec for the CLI, e.g. `jpeg:30`, `resize:0.6`,
/// `crop:0.1`, `cropv:0.1`, `croph:0.1`, `croponly:0.1`, `cropshift:1`,
/// `brightness:0.8`, `gray`, `salt:0.01`, `occlude:0.15`, `rotate:45`.
#[derive(Debug, Clone, PartialEq)]
pub enum Attack {
    /// `jpeg:<q>` — re-encode at quality `q` in `1..=100`.
    Jpeg(u8),
    /// `resize:<s>` — scale by `s` (`0.6` shrinks, `2` grows).
    Resize(f64),
    /// `crop:<f>` — cut an `f` fraction off every side, then pad back to the
    /// original size on white at the original position (a crop whose
    /// parameters are known).
    Crop(f64),
    /// `cropv:<f>` — cut `f` off the top and bottom only, pad back (the
    /// original project's vertical crop plus padding).
    CropV(f64),
    /// `croph:<f>` — cut `f` off the left and right only, pad back.
    CropH(f64),
    /// `croponly:<f>` — cut an `f` fraction off every side and keep only the
    /// remaining region. This is the geometric attack `veilmark-recover` can
    /// undo against the original image.
    CropOnly(f64),
    /// `cropshift:<k>` — like `crop:0.1`, but the crop starts `k` pixels
    /// further right and down and is padded back at the *unshifted* position,
    /// so the block grid is misaligned by `k` pixels.
    CropShift(u32),
    /// `brightness:<r>` — multiply every channel by `r`.
    Brightness(f64),
    /// `gray` — convert to greyscale with the BT.601 luma weights.
    Grayscale,
    /// `salt:<r>` — set a fraction `r` of all pixels to black.
    Salt(f64),
    /// `occlude:<f>` — blank three rectangles, each covering a fraction `f`
    /// of every dimension.
    Occlude(f64),
    /// `rotate:<d>` — rotate `d` degrees clockwise on the same canvas.
    Rotate(f64),
}

impl Attack {
    /// Parses a spec string; `Err` carries a helpful message listing the
    /// accepted forms.
    ///
    /// The kind is case-insensitive and surrounding whitespace is ignored.
    /// ```
    /// # use veilmark_attacks::Attack;
    /// assert_eq!(Attack::parse(" JPEG:30 "), Ok(Attack::Jpeg(30)));
    /// assert!(Attack::parse("jpeg:101").is_err());
    /// ```
    pub fn parse(spec: &str) -> Result<Attack, String> {
        let spec = spec.trim();
        if spec.eq_ignore_ascii_case("gray") || spec.eq_ignore_ascii_case("grayscale") {
            return Ok(Attack::Grayscale);
        }
        let (kind, arg) = spec
            .split_once(':')
            .ok_or_else(|| invalid(spec, "expected `<kind>:<value>`"))?;
        let kind = kind.trim().to_ascii_lowercase();
        let arg = arg.trim();
        let num = || {
            arg.parse::<f64>()
                .map_err(|_| invalid(spec, "`{arg}` is not a number"))
        };
        match kind.as_str() {
            "jpeg" => {
                let q = num()?;
                if !(1.0..=100.0).contains(&q) || q.fract() != 0.0 {
                    return Err(invalid(spec, "quality must be an integer in 1..=100"));
                }
                Ok(Attack::Jpeg(q as u8))
            }
            "resize" => {
                let s = num()?;
                if !(s.is_finite() && s > 0.0) {
                    return Err(invalid(spec, "scale must be a finite number > 0"));
                }
                Ok(Attack::Resize(s))
            }
            "crop" => {
                let f = num()?;
                if !(0.0..0.5).contains(&f) {
                    return Err(invalid(spec, "border fraction must be in 0..0.5"));
                }
                Ok(Attack::Crop(f))
            }
            "croponly" => {
                let f = num()?;
                if !(0.0..0.5).contains(&f) {
                    return Err(invalid(spec, "border fraction must be in 0..0.5"));
                }
                Ok(Attack::CropOnly(f))
            }
            "cropv" => {
                let f = num()?;
                if !(0.0..0.5).contains(&f) {
                    return Err(invalid(spec, "border fraction must be in 0..0.5"));
                }
                Ok(Attack::CropV(f))
            }
            "croph" => {
                let f = num()?;
                if !(0.0..0.5).contains(&f) {
                    return Err(invalid(spec, "border fraction must be in 0..0.5"));
                }
                Ok(Attack::CropH(f))
            }
            "cropshift" => arg
                .parse::<u32>()
                .map(Attack::CropShift)
                .map_err(|_| invalid(spec, "offset must be a non-negative integer")),
            "brightness" => {
                let r = num()?;
                if !(r.is_finite() && r > 0.0) {
                    return Err(invalid(spec, "ratio must be a finite number > 0"));
                }
                Ok(Attack::Brightness(r))
            }
            "salt" => {
                let r = num()?;
                if !(0.0..=1.0).contains(&r) {
                    return Err(invalid(spec, "ratio must be in 0..=1"));
                }
                Ok(Attack::Salt(r))
            }
            "occlude" => {
                let f = num()?;
                if !(0.0..=1.0).contains(&f) {
                    return Err(invalid(spec, "fraction must be in 0..=1"));
                }
                Ok(Attack::Occlude(f))
            }
            "rotate" => {
                let d = num()?;
                if !d.is_finite() {
                    return Err(invalid(spec, "angle must be a finite number"));
                }
                Ok(Attack::Rotate(d))
            }
            _ => Err(invalid(spec, "unknown kind")),
        }
    }

    /// Applies the attack to `img` and returns the result plus a short
    /// human-readable name — exactly the canonical spec string, so
    /// `Attack::parse(&name)` round-trips.
    ///
    /// Crop-style attacks pad with white, occlusion and salt use black, and
    /// the randomised attacks share a fixed seed, so the mapping from spec to
    /// bitmap is deterministic.
    pub fn apply(&self, img: &Rgb8) -> (String, Rgb8) {
        match *self {
            Attack::Jpeg(q) => (format!("jpeg:{q}"), jpeg(img, q)),
            Attack::Resize(s) => (format!("resize:{s}"), resize(img, s)),
            Attack::Crop(f) => {
                let (x, y, w, h) = border_rect(img.w, img.h, f);
                (
                    format!("crop:{f}"),
                    crop_pad_back(img, x, y, w, h, img.w, img.h, WHITE),
                )
            }
            Attack::CropOnly(f) => {
                let (x, y, w, h) = border_rect(img.w, img.h, f);
                (format!("croponly:{f}"), crop(img, x, y, w, h, WHITE))
            }
            Attack::CropV(f) => (format!("cropv:{f}"), crop_v(img, f, WHITE)),
            Attack::CropH(f) => (format!("croph:{f}"), crop_h(img, f, WHITE)),
            Attack::CropShift(k) => {
                let (x, y, w, h) = border_rect(img.w, img.h, CROP_SHIFT_BORDER);
                let piece = crop(img, x.saturating_add(k), y.saturating_add(k), w, h, WHITE);
                let mut canvas = Rgb8::filled(img.w, img.h, WHITE);
                canvas.paste(&piece, i64::from(x), i64::from(y));
                (format!("cropshift:{k}"), canvas)
            }
            Attack::Brightness(r) => (format!("brightness:{r}"), brightness(img, r)),
            Attack::Grayscale => ("gray".to_string(), grayscale(img)),
            Attack::Salt(r) => (
                format!("salt:{r}"),
                salt_pepper(img, r, DEFAULT_SEED, BLACK),
            ),
            Attack::Occlude(f) => (
                format!("occlude:{f}"),
                occlude(img, OCCLUDE_RECTS, f, DEFAULT_SEED, BLACK),
            ),
            Attack::Rotate(d) => (format!("rotate:{d}"), rotate(img, d, WHITE)),
        }
    }
}

/// The rectangle left after cutting a fraction `f` off every side of a
/// `W × H` image, as `(x0, y0, w, h)` with `x0 = ⌊W·f⌋`, `y0 = ⌊H·f⌋`,
/// `w = ⌊W·(1−2f)⌋` and `h = ⌊H·(1−2f)⌋`.
fn border_rect(w: u32, h: u32, f: f64) -> (u32, u32, u32, u32) {
    let x = (f64::from(w) * f).floor() as u32;
    let y = (f64::from(h) * f).floor() as u32;
    let inner_w = (f64::from(w) * (1.0 - 2.0 * f)).floor() as u32;
    let inner_h = (f64::from(h) * (1.0 - 2.0 * f)).floor() as u32;
    (
        x,
        y,
        inner_w.min(w.saturating_sub(x)),
        inner_h.min(h.saturating_sub(y)),
    )
}

/// Builds the error message for a rejected spec.
fn invalid(spec: &str, why: &str) -> String {
    format!("invalid attack `{spec}`: {why}; accepted forms: {FORMS}")
}
