// SPDX-License-Identifier: GPL-3.0-or-later
// Copyright (C) 2026 MusiThang <viktor.laszlo92@protonmail.com>

//! The log-scaled bin chart: filled columns with an outline over their tops.
//! In pixels a column is as wide as its bin, with its top drawn on it; in
//! braille it is a line, and the outline goes from top to top.
//!
//! Same visual language as the spectrum trace, so the two read alike. Colour is
//! by zone, which is why the boundaries live in [`super::zones`] rather than as
//! comparisons written out here.

use ratatui::{layout::Rect, style::Color, widgets::canvas::Canvas as BrailleCanvas, Frame};

use super::zones::{self, Zone, BINS};
use crate::ui::picture::{rgb, Canvas, Ink};

/// What is left between a column and its bin's edge, as a part of the bin:
/// enough that rounding to pixels does not close it on the narrowest chart.
const GAP: f64 = 0.15;

pub(super) fn draw(
    f: &mut Frame,
    area: Rect,
    hist: &[u64; BINS],
    n_bins: usize,
    canvas: Option<&Canvas>,
    theme: &crate::Theme,
) {
    let colour_of = |bin: f64| match zones::zone_of(bin as usize) {
        Zone::Clip => theme.status_crit,
        Zone::Mid => theme.status_ok,
        Zone::Low => theme.label,
    };
    let bins = zones::heights(hist, n_bins);
    let (x, y) = ([0.0, n_bins as f64], [0.0, 1.0]);

    let columns = |ink: &mut dyn Ink, paper: [u8; 3]| {
        for &(bin, h) in &bins {
            let (left, right) = (bin + GAP, bin + 1.0 - GAP);
            let colour = colour_of(bin);
            ink.block((left, 0.0), (right, h), faded(colour, paper));
            ink.line((left, h), (right, h), colour);
        }
    };
    let pictured = canvas.is_some_and(|c| {
        c.paper()
            .is_some_and(|paper| c.plot(f.buffer_mut(), area, x, y, |ink| columns(ink, paper)))
    });
    if pictured {
        return;
    }

    let outline = |ink: &mut dyn Ink| {
        for &(bin, h) in &bins {
            ink.block((bin, 0.0), (bin + 1.0, h), colour_of(bin));
        }
        // Drawn after the fill so it sits over it.
        for pair in bins.windows(2) {
            let ((x0, h0), (x1, h1)) = (pair[0], pair[1]);
            ink.line((x0 + 0.5, h0), (x1 + 0.5, h1), colour_of(x1));
        }
    };
    let braille = BrailleCanvas::default().x_bounds(x).y_bounds(y);
    f.render_widget(braille.paint(|ctx| outline(ctx)), area);
}

/// `colour` thinned with the paper, for the body under a bright top. A
/// terminal's own colour has no parts to mix and stays as it is.
fn faded(colour: Color, paper: [u8; 3]) -> Color {
    let Some(ink) = rgb(colour) else {
        return colour;
    };
    let [r, g, b] =
        [0, 1, 2].map(|i| ((u16::from(ink[i]) * 2 + u16::from(paper[i]) * 3) / 5) as u8);
    Color::Rgb(r, g, b)
}
