// SPDX-License-Identifier: GPL-3.0-or-later
// Copyright (C) 2026 MusiThang <viktor.laszlo92@protonmail.com>

//! The frequency track: tone 0 through the transmission against the line
//! the decode fitted (its frequency and its drift), group by group.
//!
//! Hz from the decode's tone 0 up the side, the transmission's 12.64 s
//! across. The fitted line is drawn as it runs, so its drift shows as a
//! slope; each point is the trace's ([`crate::signal::ft8::trace::TrackPoint`]),
//! tone 0 over eight symbols, drawn with its own spread as a bar. A point
//! whose spread is a tenth of the tone spacing or more is too weak to say
//! where the tone was: it is not drawn, and the figures say how many there
//! were. The plot is +-2 Hz; a point past that is drawn at the edge as an
//! arrow, so a jump stays visible without being drawn where it was not.

use ratatui::{layout::Rect, style::Style, Frame};

use super::{say, shown_or_say, NARROW_BODY};
use crate::signal::ft8::modulate::{SYMBOLS, SYMBOL_SECONDS, TONE_SPACING};
use crate::state::ft8::DecodeEntry;
use crate::ui::panel::{Panel, PanelChrome, Staleness};
use crate::ui::panels::radio::ft8::{put, signed};
use crate::ui::picture::{Canvas, Ink};

pub struct Ft8TrackPanel;

/// The plot's half height, Hz.
pub const SPAN_HZ: f64 = 2.0;

/// A point is placed only with a spread under this: a tenth of the tone
/// spacing.
pub const TRACKED_SIGMA_HZ: f64 = TONE_SPACING / 10.0;

/// Tone 0 on the fitted line `at` seconds into the transmission.
pub fn on_the_line(f0: f64, drift: f64, at: f64) -> f64 {
    let length = SYMBOLS as f64 * SYMBOL_SECONDS;
    f0 + drift * (at - length / 2.0) / length
}

impl Panel for Ft8TrackPanel {
    fn name(&self) -> &'static str {
        "ft8_track"
    }

    fn reads_spectrum(&self) -> bool {
        false
    }

    fn min_size(&self) -> (u16, u16) {
        (30, 7)
    }

    fn column_width(&self, body: u16) -> Option<u16> {
        (body < NARROW_BODY).then_some(0)
    }

    fn chrome(&self, _state: &crate::ui::View<'_>) -> PanelChrome {
        PanelChrome::new("Frequency track").stale_when(Staleness::NotStreaming)
    }

    fn render(
        &self,
        f: &mut Frame,
        area: Rect,
        state: &crate::ui::View<'_>,
        theme: &crate::Theme,
        _focused: bool,
    ) {
        let buf = f.buffer_mut();
        let Some(d) = shown_or_say(buf, area, state, theme) else {
            return;
        };
        if area.height < 4 || area.width < 20 {
            say(buf, area, "too small for the track", theme);
            return;
        }
        draw(buf, area, &d, state.canvas(), theme);
    }
}

/// The track in pixels over `plot`, a row's middle being where its label's
/// is. Points past the plot are left to their arrows. `false` where it is to
/// be drawn in characters.
fn pictured(
    buf: &mut ratatui::buffer::Buffer,
    plot: Rect,
    d: &DecodeEntry,
    canvas: Option<&Canvas>,
    t: &crate::Theme,
) -> bool {
    let p = &d.decode.physics;
    let length = SYMBOLS as f64 * SYMBOL_SECONDS;
    let rows = f64::from(plot.height);
    let edge = SPAN_HZ * rows / (rows - 1.0).max(1.0);
    let line = |at: f64| (at, on_the_line(p.f0, p.drift, at) - p.f0);
    let draw = |ink: &mut dyn Ink| {
        ink.line(line(0.0), line(length), t.border_default);
        for pt in &d.decode.trace.f0_track {
            let hz = pt.hz - p.f0;
            if pt.sigma >= TRACKED_SIGMA_HZ || hz.abs() > SPAN_HZ {
                continue;
            }
            ink.line((pt.at, hz - pt.sigma), (pt.at, hz + pt.sigma), t.value);
            ink.mark((pt.at, hz), t.value_hi);
        }
    };
    canvas.is_some_and(|c| c.plot(buf, plot, [0.0, length], [-edge, edge], draw))
}

fn draw(
    buf: &mut ratatui::buffer::Buffer,
    area: Rect,
    d: &DecodeEntry,
    canvas: Option<&Canvas>,
    t: &crate::Theme,
) {
    let tr = &d.decode.trace;
    let p = &d.decode.physics;
    let label = Style::default().fg(t.label);
    let value = Style::default().fg(t.value);
    // Plot rows; then the time axis, the figures and, with room, the key.
    let keyed = area.height >= 9;
    let room = area.height - if keyed { 3 } else { 2 };
    // An odd number of plot rows, so f0 has a row of its own: on an even
    // count it fell on the boundary of two, and the smallest drift moved
    // the line a whole row halfway along.
    let rows = if room.is_multiple_of(2) {
        room - 1
    } else {
        room
    };
    let x0 = area.x + 8;
    let plot_w = area.width.saturating_sub(9).max(2);
    let length = SYMBOLS as f64 * SYMBOL_SECONDS;
    let row_of = |hz: f64| -> u16 {
        let k = (SPAN_HZ - hz.clamp(-SPAN_HZ, SPAN_HZ)) / (2.0 * SPAN_HZ);
        (k * f64::from(rows - 1)).round() as u16
    };
    let col_of = |at: f64| -> u16 { x0 + ((at / length) * f64::from(plot_w - 1)).round() as u16 };
    // The scale: Hz from the decode's tone 0.
    let mut ticks = vec![(SPAN_HZ, "+2 Hz"), (0.0, "   f0"), (-SPAN_HZ, "-2 Hz")];
    if rows >= 7 {
        ticks.extend([(1.0, "   +1"), (-1.0, "   -1")]);
    }
    for (hz, text) in ticks {
        put(buf, area, area.x + 1, area.y + row_of(hz), text, label);
    }
    let plot = Rect::new(x0, area.y, plot_w, rows).intersection(area);
    let pictured = pictured(buf, plot, d, canvas, t);
    // The fitted line, its drift as a slope: tone 0 at every braille dot
    // across, four dots to a row, so a small drift reads as a gentle slope
    // rather than a step.
    const BIT: [[u8; 2]; 4] = [[0x01, 0x08], [0x02, 0x10], [0x04, 0x20], [0x40, 0x80]];
    let (dots_w, dots_h) = (usize::from(plot_w) * 2, usize::from(rows) * 4);
    let mut dots = vec![vec![0u8; usize::from(plot_w)]; usize::from(rows)];
    for dx in 0..dots_w {
        let at = dx as f64 / (dots_w - 1) as f64 * length;
        let hz = on_the_line(p.f0, p.drift, at) - p.f0;
        let k = (SPAN_HZ - hz.clamp(-SPAN_HZ, SPAN_HZ)) / (2.0 * SPAN_HZ);
        let fy = (k * (dots_h - 1) as f64).round() as usize;
        dots[fy / 4][dx / 2] |= BIT[fy % 4][dx % 2];
    }
    for (r, row) in dots.iter().enumerate() {
        for (c, &b) in row.iter().enumerate() {
            if b != 0 && !pictured {
                let ch = char::from_u32(0x2800 + u32::from(b)).unwrap_or(' ');
                put(
                    buf,
                    area,
                    x0 + c as u16,
                    area.y + r as u16,
                    &ch.to_string(),
                    Style::default().fg(t.border_default),
                );
            }
        }
    }
    // The points: each where the samples put tone 0, with its spread.
    let mut weak = 0;
    for pt in &tr.f0_track {
        if pt.sigma >= TRACKED_SIGMA_HZ {
            weak += 1;
            continue;
        }
        let col = col_of(pt.at);
        let hz = pt.hz - p.f0;
        if pictured && hz.abs() <= SPAN_HZ {
            continue;
        }
        let (top, bottom) = (row_of(hz + pt.sigma), row_of(hz - pt.sigma));
        for r in top..=bottom {
            put(buf, area, col, area.y + r, "│", value);
        }
        let mark = if hz > SPAN_HZ {
            "▲"
        } else if hz < -SPAN_HZ {
            "▼"
        } else {
            "●"
        };
        put(
            buf,
            area,
            col,
            area.y + row_of(hz),
            mark,
            Style::default().fg(t.value_hi),
        );
    }
    if let Some(canvas) = canvas.filter(|_| pictured) {
        canvas.labelled(buf, plot);
    }
    // Time across.
    let axis = area.y + room;
    put(buf, area, x0, axis, "0 s", label);
    let mid = col_of(length / 2.0);
    put(buf, area, mid.saturating_sub(1), axis, "6.3", label);
    put(
        buf,
        area,
        (x0 + plot_w).saturating_sub(6),
        axis,
        "12.6 s",
        label,
    );
    // The figures.
    let fig = axis + 1;
    let x = put(buf, area, x0, fig, "f0 ", label);
    let x = put(buf, area, x, fig, &format!("{:.2} Hz", p.f0), value);
    let x = put(buf, area, x, fig, "  drift ", label);
    let x = put(
        buf,
        area,
        x,
        fig,
        &format!("{} Hz", signed(p.drift, 2)),
        value,
    );
    if weak > 0 {
        put(
            buf,
            area,
            x,
            fig,
            &format!("  {weak} too weak to place"),
            label,
        );
    }
    if keyed {
        let key = fig + 1;
        let x = put(buf, area, x0, key, "●", Style::default().fg(t.value_hi));
        let x = put(buf, area, x + 1, key, "8 symbols  ", label);
        let x = put(buf, area, x, key, "│", value);
        let x = put(buf, area, x + 1, key, "1 sigma  ", label);
        let x = put(
            buf,
            area,
            x,
            key,
            if pictured { "──" } else { "⠒⠒" },
            Style::default().fg(t.border_default),
        );
        put(buf, area, x + 1, key, "fitted f0 and drift", label);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::state::SdrMetrics;
    use crate::ui::fixture::draw as render;
    use std::sync::Arc;

    #[test]
    fn every_tracked_point_is_drawn_and_the_weak_ones_are_dots() {
        let m = SdrMetrics::fixture().streaming().ft8_traced();
        for d in &m.ft8.decodes {
            let mut m = m.clone();
            m.ft8.view.selected = d.decode.message.sender().map(str::to_string);
            let crate::state::ft8::Shown::Decode(s) = m.ft8.shown() else {
                panic!()
            };
            let tracked = s
                .decode
                .trace
                .f0_track
                .iter()
                .filter(|p| p.sigma < TRACKED_SIGMA_HZ)
                .count();
            let lines = render(Ft8TrackPanel, 63, 18, &m).join("\n");
            // Less the one in the key.
            let placed = lines.matches('●').count() - 1
                + lines.matches('▲').count()
                + lines.matches('▼').count();
            assert_eq!(placed, tracked, "{lines}");
            assert!(
                lines.contains(&format!("f0 {:.2} Hz", s.decode.physics.f0)),
                "{lines}"
            );
        }
    }

    /// A point 3 Hz off its line is drawn at the edge as an arrow, not
    /// placed where it was not; one with a spread of a tenth of the tone
    /// spacing is only a dot.
    #[test]
    fn a_point_off_the_plot_is_an_arrow_and_a_weak_one_a_dot() {
        let mut m = SdrMetrics::fixture().streaming().ft8_traced();
        let entry = m.ft8.decodes.back().unwrap().clone();
        let mut d = (*entry).clone();
        let mut trace = (*d.decode.trace).clone();
        let p = d.decode.physics;
        for (i, pt) in trace.f0_track.iter_mut().enumerate() {
            pt.sigma = if i == 1 { TRACKED_SIGMA_HZ } else { 0.05 };
            pt.hz = on_the_line(p.f0, p.drift, pt.at) + if i == 0 { 3.0 } else { 0.0 };
        }
        d.decode.trace = Arc::new(trace);
        *m.ft8.decodes.back_mut().unwrap() = Arc::new(d);
        m.ft8.view.selected = None;
        let lines = render(Ft8TrackPanel, 63, 18, &m).join("\n");
        assert_eq!(lines.matches('▲').count(), 1, "{lines}");
        assert!(lines.contains("1 too weak to place"), "{lines}");
        // Eight placed, and one in the key.
        assert_eq!(lines.matches('●').count(), 8 + 1, "{lines}");
    }

    /// In pixels the points and the line are a picture beside the scale, and
    /// a point past the plot is still an arrow on its edge.
    #[test]
    fn in_pixels_the_points_are_in_the_picture() {
        let mut m = SdrMetrics::fixture().streaming().ft8_traced();
        let entry = m.ft8.decodes.back().unwrap().clone();
        let mut d = (*entry).clone();
        let mut trace = (*d.decode.trace).clone();
        let p = d.decode.physics;
        for (i, pt) in trace.f0_track.iter_mut().enumerate() {
            pt.sigma = 0.05;
            pt.hz = on_the_line(p.f0, p.drift, pt.at) + if i == 0 { 3.0 } else { 0.0 };
        }
        d.decode.trace = Arc::new(trace);
        *m.ft8.decodes.back_mut().unwrap() = Arc::new(d);
        m.ft8.view.selected = None;
        let (buf, places) = crate::ui::fixture::on_canvas(Ft8TrackPanel, 63, 18, &m);
        assert_eq!(places.len(), 1);
        let on_it: String = places[0].positions().map(|at| buf[at].symbol()).collect();
        assert_eq!(on_it.trim(), "▲", "{on_it:?}");
        let beside: String = (1..places[0].x)
            .map(|x| buf[(x, places[0].y)].symbol())
            .collect();
        assert_eq!(beside.trim(), "+2 Hz");
    }

    /// A small drift stays a gentle slope on f0's own row, whatever the
    /// panel's height: no row boundary sits on f0.
    #[test]
    fn a_small_drift_keeps_the_line_on_f0s_row() {
        let mut m = SdrMetrics::fixture().streaming().ft8_traced();
        let entry = m.ft8.decodes.back().unwrap().clone();
        let mut d = (*entry).clone();
        d.decode.physics.drift = 0.25;
        *m.ft8.decodes.back_mut().unwrap() = std::sync::Arc::new(d);
        m.ft8.view.selected = None;
        for h in [14u16, 15, 16, 17, 18] {
            let lines = render(Ft8TrackPanel, 63, h, &m);
            let f0_row = lines.iter().position(|l| l.contains("   f0 ")).unwrap();
            let line_rows: Vec<usize> = lines
                .iter()
                .enumerate()
                .take(f0_row + 3)
                .filter(|(_, l)| {
                    l.chars()
                        .skip(9)
                        .any(|c| ('\u{2801}'..='\u{28ff}').contains(&c))
                })
                .map(|(i, _)| i)
                .collect();
            assert_eq!(
                line_rows,
                vec![f0_row],
                "height {h}: the line on rows {line_rows:?}"
            );
        }
    }

    #[test]
    fn it_gives_way_on_a_narrow_body() {
        assert_eq!(Ft8TrackPanel.column_width(149), Some(0));
        assert_eq!(Ft8TrackPanel.column_width(189), None);
    }
}
