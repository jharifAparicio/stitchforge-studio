//! Embroidery lettering engine: baselines (`Straight`, `Arc`, `Circle`), envelopes, and height-adaptive reinforcement.

use kurbo::{BezPath, Point};
use serde::{Deserialize, Serialize};

use crate::glyphs::{kerning_pair, lookup_glyph};
use crate::run::{RunParams, RunVariant, generate_run};
use crate::satin::{SatinColumn, SatinParams, generate_satin};
use crate::stitch::{SanitizeOptions, StitchCommand, sanitize_stitches};
use crate::tie::{TieParams, wrap_with_ties};

/// Parametric baseline curve along which glyphs are placed.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize, Default)]
pub enum BaselineKind {
    #[default]
    Straight,
    Arc {
        radius_mm: f64,
    },
    Circle {
        radius_mm: f64,
    },
}

/// Envelope distortion applied to glyph coordinates `(u, v)` before baseline mapping.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
pub enum EnvelopeKind {
    #[default]
    None,
    Bridge,
    Pennant,
    Perspective,
    Diamond,
}

/// Height-conditioned underlay strategy for embroidered text.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum LetterUnderlay {
    None,
    CenterRun,
    EdgeAndCenter,
}

/// Parameters controlling text-to-stitch synthesis.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct LetteringParams {
    pub text: String,
    pub height_mm: f64,
    pub letter_spacing_mm: f64,
    pub baseline: BaselineKind,
    pub envelope: EnvelopeKind,
    pub origin_mm: (f64, f64),
}

impl Default for LetteringParams {
    fn default() -> Self {
        Self {
            text: "STITCH".to_string(),
            height_mm: 12.0,
            letter_spacing_mm: 1.4,
            baseline: BaselineKind::Straight,
            envelope: EnvelopeKind::None,
            origin_mm: (0.0, 0.0),
        }
    }
}

/// Chooses appropriate reinforcement based on lettering height in millimeters.
#[must_use]
pub fn underlay_for_letter_height(height_mm: f64) -> LetterUnderlay {
    if height_mm < 5.5 {
        LetterUnderlay::None
    } else if height_mm <= 12.0 {
        LetterUnderlay::CenterRun
    } else {
        LetterUnderlay::EdgeAndCenter
    }
}

/// Generates [`StitchCommand`]s for embroidered lettering with kerning, envelopes, and baselines.
#[must_use]
pub fn generate_lettering(params: &LetteringParams) -> Vec<StitchCommand> {
    let height = params.height_mm.clamp(3.0, 120.0);
    let chars: Vec<char> = params.text.chars().collect();
    if chars.is_empty() {
        return Vec::new();
    }

    // 1. Lay out glyph strokes in normalized baseline space (x_mm, y_frac in 0..1).
    let mut cursor_x = 0.0_f64;
    let mut placed_strokes: Vec<(usize, Vec<(f64, f64)>)> = Vec::new();

    for (idx, &ch) in chars.iter().enumerate() {
        if idx > 0 {
            let kern = kerning_pair(chars[idx - 1], ch) * height;
            cursor_x += kern + params.letter_spacing_mm;
        }
        let glyph = lookup_glyph(ch);
        for stroke in &glyph.strokes {
            let pts: Vec<(f64, f64)> = stroke
                .iter()
                .map(|&(gx, gy)| (cursor_x + gx * height, gy))
                .collect();
            placed_strokes.push((idx, pts));
        }
        cursor_x += glyph.advance * height;
    }

    let total_width = cursor_x.max(1.0);
    let underlay_mode = underlay_for_letter_height(height);
    let stroke_width_mm = (height * 0.14).clamp(1.0, 4.2);
    let use_satin = height >= 6.0;

    let mut all_cmds = Vec::new();
    let mut last_glyph_idx: Option<usize> = None;

    for (glyph_idx, stroke) in placed_strokes {
        if stroke.len() < 2 {
            continue;
        }

        let mapped: Vec<Point> = stroke
            .iter()
            .map(|&(x_mm, v)| {
                let u_norm = (x_mm / total_width).clamp(0.0, 1.0);
                let v_env = apply_envelope(u_norm, v, params.envelope);
                map_to_baseline(
                    x_mm,
                    v_env * height,
                    total_width,
                    params.baseline,
                    params.origin_mm,
                )
            })
            .collect();

        if let Some(prev_g) = last_glyph_idx
            && prev_g != glyph_idx
        {
            all_cmds.push(StitchCommand::Trim);
        }
        last_glyph_idx = Some(glyph_idx);

        let spine_path = points_to_open_bezpath(&mapped);
        let mut stroke_cmds = Vec::new();

        if use_satin {
            if underlay_mode != LetterUnderlay::None {
                stroke_cmds.extend(generate_run(
                    &spine_path,
                    RunParams {
                        variant: RunVariant::Single,
                        nominal_length_mm: 2.2,
                        ..RunParams::default()
                    },
                ));
            }
            let (ra, rb) = offset_polyline_rails(&mapped, stroke_width_mm * 0.5);
            let col = SatinColumn {
                rail_a: points_to_open_bezpath(&ra),
                rail_b: points_to_open_bezpath(&rb),
                rungs: Vec::new(),
            };
            stroke_cmds.extend(generate_satin(&col, SatinParams::default()));
        } else {
            stroke_cmds.extend(generate_run(
                &spine_path,
                RunParams {
                    variant: RunVariant::Triple,
                    min_length_mm: 0.60,
                    nominal_length_mm: 1.60,
                    ..RunParams::default()
                },
            ));
        }

        let tied = wrap_with_ties(&stroke_cmds, TieParams::default());
        all_cmds.extend(tied);
    }

    sanitize_stitches(&all_cmds, SanitizeOptions::default())
}

fn apply_envelope(u: f64, v: f64, env: EnvelopeKind) -> f64 {
    let arch = (u * std::f64::consts::PI).sin();
    match env {
        EnvelopeKind::None => v,
        EnvelopeKind::Bridge => {
            let bottom = 0.28 * arch;
            bottom + v * (1.0 - bottom)
        }
        EnvelopeKind::Pennant => {
            let scale = 1.0 - 0.55 * u;
            0.5 + (v - 0.5) * scale
        }
        EnvelopeKind::Perspective => {
            let scale = 0.55 + 0.45 * u;
            0.5 + (v - 0.5) * scale
        }
        EnvelopeKind::Diamond => {
            let bulge = 0.35 * arch;
            0.5 + (v - 0.5) * (0.65 + bulge)
        }
    }
}

fn map_to_baseline(
    x_mm: f64,
    y_mm: f64,
    total_width: f64,
    baseline: BaselineKind,
    origin: (f64, f64),
) -> Point {
    let centered_x = x_mm - total_width * 0.5;
    match baseline {
        BaselineKind::Straight => Point::new(origin.0 + centered_x, origin.1 + y_mm),
        BaselineKind::Arc { radius_mm } => {
            let r_base = radius_mm.abs().max(total_width * 0.35);
            let theta = centered_x / r_base;
            let r = r_base + y_mm;
            Point::new(
                origin.0 + r * theta.sin(),
                origin.1 + r * theta.cos() - r_base,
            )
        }
        BaselineKind::Circle { radius_mm } => {
            let r_base = radius_mm.abs().max(total_width / std::f64::consts::TAU);
            let theta = centered_x / r_base;
            let r = r_base + y_mm;
            Point::new(origin.0 + r * theta.sin(), origin.1 + r * theta.cos())
        }
    }
}

fn points_to_open_bezpath(pts: &[Point]) -> BezPath {
    let mut p = BezPath::new();
    if let Some(&first) = pts.first() {
        p.move_to(first);
        for &pt in &pts[1..] {
            p.line_to(pt);
        }
    }
    p
}

fn offset_polyline_rails(pts: &[Point], half_w: f64) -> (Vec<Point>, Vec<Point>) {
    let mut ra = Vec::with_capacity(pts.len());
    let mut rb = Vec::with_capacity(pts.len());

    for (i, &pt) in pts.iter().enumerate() {
        let prev = if i > 0 { pts[i - 1] } else { pt };
        let next = if i + 1 < pts.len() { pts[i + 1] } else { pt };
        let d = next - prev;
        let len = d.hypot();
        let n = if len <= 1e-9 {
            kurbo::Vec2::new(0.0, 1.0)
        } else {
            kurbo::Vec2::new(-d.y / len, d.x / len)
        };
        ra.push(pt + n * half_w);
        rb.push(pt - n * half_w);
    }

    (ra, rb)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::stitch::{ABS_MIN_STITCH_LENGTH_MM, compute_stats};

    #[test]
    fn lettering_generates_kerning_and_baseline_arcs_safely() {
        let straight = generate_lettering(&LetteringParams {
            text: "AV".to_string(),
            height_mm: 14.0,
            baseline: BaselineKind::Straight,
            ..LetteringParams::default()
        });
        assert!(straight.len() > 20);

        let arced = generate_lettering(&LetteringParams {
            text: "STITCH".to_string(),
            height_mm: 12.0,
            baseline: BaselineKind::Arc { radius_mm: 30.0 },
            envelope: EnvelopeKind::Bridge,
            ..LetteringParams::default()
        });
        assert!(arced.len() > 40);

        // Enforce physical safety >= 0.30 mm on all normal stitches.
        let mut prev: Option<(f64, f64)> = None;
        for &cmd in &arced {
            match cmd {
                StitchCommand::Jump(x, y) => prev = Some((x, y)),
                StitchCommand::Stitch(x, y) => {
                    if let Some((px, py)) = prev {
                        let d = (x - px).hypot(y - py);
                        assert!(d == 0.0 || d >= ABS_MIN_STITCH_LENGTH_MM - 1e-6);
                    }
                    prev = Some((x, y));
                }
                _ => {}
            }
        }

        // Micro-text < 5.5 mm selects None underlay & triple run.
        assert_eq!(underlay_for_letter_height(4.5), LetterUnderlay::None);
        assert_eq!(underlay_for_letter_height(10.0), LetterUnderlay::CenterRun);
        assert_eq!(
            underlay_for_letter_height(18.0),
            LetterUnderlay::EdgeAndCenter
        );

        let micro = generate_lettering(&LetteringParams {
            text: "HI".to_string(),
            height_mm: 4.5,
            ..LetteringParams::default()
        });
        let stats = compute_stats(&micro);
        assert!(stats.stitch_count > 6);
    }
}
