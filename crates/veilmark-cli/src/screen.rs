//! `screen-tile` and `screen-extract`: the *screen* watermark — the one a
//! web page repeats over its whole viewport. The frontend renders the tile
//! (the wasm package exports the builder); this tool writes the same tile
//! as a file, and reads screenshots back.

#![forbid(unsafe_code)]

use std::fmt::Write as _;

use veilmark_core::screen::ScreenProbe;

/// Everything known about a read, as one `key=value` line for stderr.
pub(crate) fn diagnostics(probe: &ScreenProbe, elapsed_ms: u128) -> String {
    let mut line = format!(
        "pilot_z={:.2} tile_px={:.2} flat={:.3} folds={} ({} ms)",
        probe.pilot_z,
        probe.tile_px,
        probe.flat_coverage,
        probe.tried.len(),
        elapsed_ms
    );
    let _ = write!(line, " confidence={:.3}", probe.confidence);
    if let Some(r) = &probe.report {
        let origin = r.origin;
        let _ = write!(
            line,
            " origin=({},{}) ber={:.4}",
            origin.0, origin.1, r.ber_estimate
        );
    }
    line
}

/// The read as a JSON object (`--json`): what decoded — the payload is
/// four bytes as hex — or why nothing did.
pub(crate) fn to_json(probe: &ScreenProbe) -> String {
    let mut s = String::from("{\"detected\":");
    s.push_str(if probe.report.is_some() {
        "true"
    } else {
        "false"
    });
    let _ = write!(s, ",\"confidence\":{:.4}", probe.confidence);
    if let Some(r) = &probe.report {
        let origin = r.origin;
        let _ = write!(
            s,
            ",\"payload\":\"{}\",\"origin\":[{},{}],\"ber_estimate\":{:.4}",
            r.payload_hex(),
            origin.0,
            origin.1,
            r.ber_estimate
        );
    }
    // `tile_px` is 0 when nothing was folded at all (an image with no flat
    // area): report that as null rather than as a period.
    let _ = write!(
        s,
        ",\"pilot_z\":{:.3},\"tile_px\":{},\"flat_coverage\":{:.4},\"folds\":{}}}",
        probe.pilot_z,
        number_or_null(probe.tile_px),
        probe.flat_coverage,
        probe.tried.len()
    );
    s
}

/// `0` → `null`: the probe of an image without any readable area carries
/// zeros, which are not measurements.
fn number_or_null(v: f32) -> String {
    if v == 0.0 {
        "null".to_owned()
    } else {
        format!("{v:.3}")
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use veilmark_core::screen::ScreenReport;

    #[test]
    fn json_of_a_detection_and_of_a_miss() {
        let mut probe = ScreenProbe {
            report: Some(ScreenReport {
                payload: vec![0x00, 0x12, 0x34, 0x56],
                tile_px: 384.0,
                origin: (3, 5),
                pilot_z: 12.5,
                flat_coverage: 0.6,
                ber_estimate: 0.0,
                confidence: 0.5,
            }),
            pilot_z: 12.5,
            tile_px: 384.0,
            confidence: 0.5,
            flat_coverage: 0.6,
            tried: vec![256.0, 384.0],
        };
        assert_eq!(
            to_json(&probe),
            "{\"detected\":true,\"confidence\":0.5000,\"payload\":\"00123456\",\"origin\":[3,5],\
             \"ber_estimate\":0.0000,\"pilot_z\":12.500,\"tile_px\":384.000,\
             \"flat_coverage\":0.6000,\"folds\":2}"
        );
        probe.report = None;
        assert_eq!(
            to_json(&probe),
            "{\"detected\":false,\"confidence\":0.5000,\"pilot_z\":12.500,\"tile_px\":384.000,\
             \"flat_coverage\":0.6000,\"folds\":2}"
        );
        (
            probe.pilot_z,
            probe.tile_px,
            probe.confidence,
            probe.flat_coverage,
        ) = (0.0, 0.0, 0.0, 0.0);
        assert_eq!(
            to_json(&probe),
            "{\"detected\":false,\"confidence\":0.0000,\"pilot_z\":0.000,\"tile_px\":null,\
             \"flat_coverage\":0.0000,\"folds\":2}"
        );
    }
}
