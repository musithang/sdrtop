// SPDX-License-Identifier: GPL-3.0-or-later
// Copyright (C) 2026 MusiThang <viktor.laszlo92@protonmail.com>

//! The canvas itself: dBFS rings, the cloud, the fitted ellipse and the DC
//! crosshair, in a square.
//!
//! **Square, or the picture lies.** A terminal cell is about twice as tall as
//! it is wide, so the canvas is two columns for every row; drawn across the
//! panel's whole width, as it used to be, a perfect circle came out half as
//! wide again as it was tall, on the one panel that teaches an ellipse as
//! amplitude imbalance.
//!
//! **Zoomed to the cloud, with the scale written on it.** The outer ring is
//! the scale the RX poll chose for this cloud, the rings inside it 6 dB
//! apart, each labelled in dBFS; full scale is drawn when it is in view, and
//! so is the clip of a radio that clips before its converter. A fixed frame
//! of full scale put a -33 dBFS signal into a single dot.
//!
//! A terminal that draws pictures says how large its cells are, and there the
//! square is one of pixels.

use std::f64::consts::PI;

use ratatui::{layout::Rect, style::Color, Frame};

use super::cloud::HEAT;
use super::CIRCLE_SEGS;
use crate::ui::picture::{even, plot, Canvas, Ink, Label};

/// The rings, outermost first, 6 dB apart.
const RINGS: usize = 3;

/// How many times more pieces a circle is drawn in where they are pixels long:
/// their ends fall on whole pixels, and longer ones make it a polygon.
const FINER: usize = 8;

/// What the canvas draws besides the cloud.
pub(super) struct Face {
    /// The outer ring, dBFS: the canvas spans its radius each way.
    pub outer_db: f64,
    /// Where this radio clips before its converter, dBFS, when it does.
    pub clip_db: Option<f64>,
    pub ellipse: Option<(f64, f64, f64, f64, f64)>,
    /// The measured I/Q offset, as a fraction of full scale.
    pub dc: (f64, f64),
}

/// The radius of a level in dBFS, as a fraction of full scale.
pub(super) fn radius(dbfs: f64) -> f64 {
    10f64.powf(dbfs / 20.0)
}

/// Draw the scope face and the cloud on it, into a square `area`. `layers`
/// is the density-bucketed cloud from
/// [`cloud::density_layers`](super::cloud::density_layers) over the same
/// extent.
pub(super) fn draw(
    f: &mut Frame,
    area: Rect,
    layers: &[Vec<(f64, f64)>],
    face: &Face,
    canvas: Option<&Canvas>,
    theme: &crate::Theme,
) {
    let r = radius(face.outer_db);
    // Whole cells do not always make a square of pixels: what is over goes to
    // the longer side, and a circle stays one.
    let cell = canvas.and_then(|c| c.plots(area, f.area()));
    let (x, y) = match cell {
        Some(cell) => even([-r, r], [-r, r], area, cell),
        None => ([-r, r], [-r, r]),
    };
    // Each ring's level where it crosses the diagonal, clear of both axes.
    let mut labels: Vec<Label> = rings(face)
        .map(|(rad, db)| ((rad * 0.72, rad * 0.72), format!("{db:.0}"), theme.label))
        .collect();
    labels.push(((r * 0.92, -r * 0.08), "I".to_string(), theme.label));
    labels.push(((r * 0.03, r * 0.95), "Q".to_string(), theme.label));
    plot(f, area, canvas, x, y, &labels, |ink| {
        self::ink(
            ink,
            layers,
            face,
            if cell.is_some() { FINER } else { 1 },
            theme,
        );
    });
}

/// Each ring's radius and its level in dBFS, the outermost first.
fn rings(face: &Face) -> impl Iterator<Item = (f64, f64)> + '_ {
    (0..RINGS).map(|k| {
        let db = face.outer_db - 6.0 * k as f64;
        (radius(db), db + 0.0)
    })
}

fn ink(
    ink: &mut dyn Ink,
    layers: &[Vec<(f64, f64)>],
    face: &Face,
    finer: usize,
    theme: &crate::Theme,
) {
    let r = radius(face.outer_db);
    let (faint, crit) = (theme.border_dim, theme.status_crit);
    ink.line((-r, 0.0), (r, 0.0), faint);
    ink.line((0.0, -r), (0.0, r), faint);
    for (k, (rad, _)) in rings(face).enumerate() {
        let full_scale = k == 0 && face.outer_db >= 0.0;
        let colour = if full_scale { crit } else { faint };
        // A hair inside, so the outer ring is not cut by the edge.
        circle(ink, rad * 0.999, colour, k > 0, finer);
    }
    // A clip inside the view; full scale is the outer ring itself.
    if let Some(clip) = face.clip_db.filter(|&c| c < face.outer_db) {
        circle(ink, radius(clip), crit, true, finer);
    }

    // Sparse (cool) layers first, the dense (hot) core on top.
    for (layer, colour) in layers.iter().zip(HEAT) {
        for &at in layer {
            ink.dot(at, colour);
        }
    }

    if let Some((cx, cy, a, b, th)) = face.ellipse {
        let (ct, st) = (th.cos(), th.sin());
        let n = CIRCLE_SEGS * finer;
        let at = |k: usize| {
            let t = 2.0 * PI * k as f64 / n as f64;
            let (ex, ey) = (a * t.cos(), b * t.sin());
            (cx + ex * ct - ey * st, cy + ex * st + ey * ct)
        };
        for k in 0..n {
            ink.line(at(k), at(k + 1), theme.border_focused);
        }
    }

    // The DC offset, crosshair arms in proportion to the view.
    let arm = r * 0.05;
    let (i, q) = face.dc;
    ink.line((i - arm, q), (i + arm, q), theme.status_warn);
    ink.line((i, q - arm), (i, q + arm), theme.status_warn);
}

/// A circle about the origin, dashed where asked.
fn circle(ink: &mut dyn Ink, rad: f64, colour: Color, dashed: bool, finer: usize) {
    let n = 2 * CIRCLE_SEGS * finer;
    let at = |k: usize| {
        let a = 2.0 * PI * k as f64 / n as f64;
        (rad * a.cos(), rad * a.sin())
    };
    for k in (0..n).filter(|k| !dashed || (k / finer).is_multiple_of(2)) {
        ink.line(at(k), at(k + 1), colour);
    }
}
