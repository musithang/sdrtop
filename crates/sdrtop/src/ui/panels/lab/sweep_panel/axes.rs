// SPDX-License-Identifier: GPL-3.0-or-later
// Copyright (C) 2026 MusiThang <viktor.laszlo92@protonmail.com>

//! The two axes: the dBFS gutter down the left and the frequency row underneath.
//!
//! Both are built as plain strings first so the arithmetic can be tested without
//! a frame - an axis that mislabels the plot is worse than no axis, and it is the
//! kind of error that is invisible until someone trusts a reading off it.

use ratatui::{
    layout::Rect,
    style::Style,
    text::{Line, Span},
    widgets::Paragraph,
    Frame,
};

use super::scale::AXIS_W;
use crate::state::mhz_decimals;

/// Below this many rows there is no room for a middle label without it crowding
/// the top or bottom one.
const MID_LABEL_MIN_H: usize = 5;

/// The gutter column, top to bottom: `Y_MAX`, optionally the midpoint, `Y_MIN`.
pub(super) fn gutter_labels(plot_h: usize, y_min: f32, y_max: f32) -> Vec<String> {
    (0..plot_h)
        .map(|r| {
            if r == 0 {
                format!("{:>4} ", y_max as i32)
            } else if r == plot_h - 1 {
                format!("{:>4} ", y_min as i32)
            } else if plot_h >= MID_LABEL_MIN_H && r == plot_h / 2 {
                format!("{:>4} ", ((y_max + y_min) / 2.0) as i32)
            } else {
                " ".repeat(AXIS_W as usize)
            }
        })
        .collect()
}

/// `start … mid … stop MHz`, left-padded past the gutter so the labels sit under
/// the plot rather than under the dBFS column. As fine as the sweep is narrow
/// ([`mhz_decimals`]). Without the room for three, the ends alone, and without
/// that for two, none.
pub(super) fn frequency_row(start_hz: u64, stop_hz: u64, plot_w: usize) -> String {
    let span = stop_hz.saturating_sub(start_hz);
    let written = |marks: &[u64]| -> Vec<String> {
        let n = mhz_decimals(marks, span);
        let mhz = |hz: &u64| format!("{:.n$}", *hz as f64 / 1e6);
        marks.iter().map(mhz).collect()
    };
    let three = written(&[start_hz, start_hz + span / 2, stop_hz]);
    let two = written(&[start_hz, stop_hz]);
    let unit = " MHz";
    let mut row = " ".repeat(AXIS_W as usize);
    let used: usize = three.iter().map(String::len).sum::<usize>() + unit.len();
    // The middle mark stands in the middle of the plot, two columns clear of
    // the ends.
    let at = plot_w.saturating_sub(three[1].len()) / 2;
    let after = plot_w.saturating_sub(at + three[1].len());
    if at >= three[0].len() + 2 && after >= three[2].len() + unit.len() + 2 {
        let left = at - three[0].len();
        let right = plot_w - used - left;
        row += &format!(
            "{}{:left$}{}{:right$}{}{unit}",
            three[0], "", three[1], "", three[2]
        );
        return row;
    }
    match plot_w.checked_sub(two[0].len() + two[1].len() + unit.len()) {
        Some(gap) if gap >= 2 => row += &format!("{}{:gap$}{}{unit}", two[0], "", two[1]),
        _ => row += &" ".repeat(plot_w),
    }
    row
}

pub(super) fn draw_gutter(
    f: &mut Frame,
    area: Rect,
    plot_h: usize,
    y_min: f32,
    y_max: f32,
    theme: &crate::Theme,
) {
    let lines: Vec<Line> = gutter_labels(plot_h, y_min, y_max)
        .into_iter()
        .map(|s| Line::from(Span::styled(s, Style::default().fg(theme.label))))
        .collect();
    f.render_widget(Paragraph::new(lines), area);
}

pub(super) fn draw_frequency(
    f: &mut Frame,
    area: Rect,
    start_hz: u64,
    stop_hz: u64,
    plot_w: usize,
    theme: &crate::Theme,
) {
    f.render_widget(
        Paragraph::new(Line::from(Span::styled(
            frequency_row(start_hz, stop_hz, plot_w),
            Style::default().fg(theme.label),
        ))),
        area,
    );
}

#[cfg(test)]
mod tests {
    use super::*;
    const Y_MIN: f32 = -100.0;
    const Y_MAX: f32 = 0.0;

    #[test]
    fn the_gutter_labels_the_ends_of_the_window() {
        let g = gutter_labels(9, Y_MIN, Y_MAX);
        assert_eq!(g.len(), 9);
        assert!(g[0].trim() == "0", "top should be Y_MAX: {:?}", g[0]);
        assert!(g[8].trim() == "-100", "bottom should be Y_MIN: {:?}", g[8]);
        assert!(
            g[4].trim() == "-50",
            "middle should be the midpoint: {:?}",
            g[4]
        );
        // Every row is the same width, or the plot beside it would step in and out.
        assert!(g.iter().all(|s| s.chars().count() == AXIS_W as usize));
    }

    /// A short plot drops the middle label rather than crowding three labels into
    /// four rows.
    #[test]
    fn a_short_gutter_keeps_only_the_two_ends() {
        let g = gutter_labels(4, Y_MIN, Y_MAX);
        assert_eq!(g.len(), 4);
        assert_eq!(g[0].trim(), "0");
        assert_eq!(g[3].trim(), "-100");
        assert!(g[1].trim().is_empty() && g[2].trim().is_empty());
    }

    #[test]
    fn a_one_row_gutter_does_not_panic() {
        let g = gutter_labels(1, Y_MIN, Y_MAX);
        assert_eq!(g.len(), 1);
        // Row 0 is both the first and the last; the first branch wins.
        assert_eq!(g[0].trim(), "0");
        assert!(gutter_labels(0, Y_MIN, Y_MAX).is_empty());
    }

    /// The frequency row spans the swept band and starts past the gutter, so the
    /// labels line up with the plot they describe.
    #[test]
    fn the_frequency_row_spans_the_band_past_the_gutter() {
        let row = frequency_row(88_000_000, 108_000_000, 60);
        assert!(
            row.starts_with(&" ".repeat(AXIS_W as usize)),
            "the row must clear the gutter: {row:?}"
        );
        assert!(row.contains("88"), "{row:?}");
        assert!(row.contains("98"), "midpoint missing: {row:?}");
        assert!(row.trim_end().ends_with("108 MHz"), "{row:?}");
        assert_eq!(
            row.chars().count(),
            AXIS_W as usize + 60,
            "the row must be exactly the gutter plus the plot"
        );
    }

    /// A sweep a megahertz wide has three different marks, each the frequency
    /// it stands at.
    #[test]
    fn a_narrow_sweep_has_no_mark_twice() {
        let marks = |start, stop| {
            let row = frequency_row(start, stop, 60);
            assert_eq!(row.chars().count(), AXIS_W as usize + 60, "{row:?}");
            row.split_whitespace()
                .map(str::to_string)
                .collect::<Vec<_>>()
        };
        assert_eq!(
            marks(89_600_000, 90_500_000),
            ["89.60", "90.05", "90.50", "MHz"]
        );
        assert_eq!(
            marks(89_500_000, 90_500_000),
            ["89.5", "90.0", "90.5", "MHz"]
        );
        assert_eq!(
            marks(89_400_000, 90_500_000),
            ["89.40", "89.95", "90.50", "MHz"]
        );
        assert_eq!(marks(88_000_000, 108_000_000), ["88", "98", "108", "MHz"]);
    }

    /// A plot too narrow for all its marks gives up the middle one, then the
    /// ends: never a row wider than the plot, never two marks run together.
    #[test]
    fn a_narrow_frequency_row_still_fits_its_width() {
        for w in 0usize..40 {
            for (start, stop) in [(88_000_000, 108_000_000), (89_600_000, 90_500_000)] {
                let row = frequency_row(start, stop, w);
                assert_eq!(row.chars().count(), AXIS_W as usize + w, "w={w}: {row:?}");
                let marks = row.split_whitespace().count();
                assert!([0, 3, 4].contains(&marks), "w={w}: {row:?}");
            }
        }
        let row = frequency_row(89_600_000, 90_500_000, 16);
        assert_eq!(row.trim_start(), "89.6    90.5 MHz", "{row:?}");
    }
}
