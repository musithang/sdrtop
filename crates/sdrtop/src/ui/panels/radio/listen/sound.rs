// SPDX-License-Identifier: GPL-3.0-or-later
// Copyright (C) 2026 MusiThang <viktor.laszlo92@protonmail.com>

//! SOUND: what you hear, drawn, and how it is getting out.
//!
//! The spectrogram of the sound after the squelch, newest on the right, the
//! bands on a log scale so a voice and a song both fill it; under it the
//! output's health (latency, gaps, the sink's clock once a minute has
//! measured it) and where the sound goes.

use ratatui::{layout::Rect, style::Style, Frame};

use super::{put, readings};
use crate::engine::view::Reading;
use crate::palette::{magnitude_to_color_themed, ColorDepth};
use crate::ui::panel::{Panel, PanelChrome, Staleness, Tag};

/// The range drawn under the loudest band in view, dB.
const RANGE_DB: f32 = 60.0;
/// Rows under the picture: health, clock, sinks.
const UNDER: u16 = 3;
/// The labels on the left, and their width.
const GUTTER: u16 = 4;

pub struct ListenSoundPanel;

impl Panel for ListenSoundPanel {
    fn name(&self) -> &'static str {
        "listen_sound"
    }

    fn min_size(&self) -> (u16, u16) {
        (24, 8)
    }

    fn reads_spectrum(&self) -> bool {
        false
    }

    fn focus_key(&self) -> Option<char> {
        Some('u')
    }

    /// Under 120 columns the spectrum needs the room more: the column goes,
    /// and LISTEN still says where the sound goes.
    fn column_width(&self, body: u16) -> Option<u16> {
        (body < 120).then_some(0)
    }

    fn chrome(&self, state: &crate::ui::View<'_>) -> PanelChrome {
        let taken = state.listen.output.taken;
        PanelChrome::deck("SO_UND")
            .stale_when(Staleness::NotStreaming)
            .tag_if(state.listen.tuning.is_some() && !taken, Tag::NoSink)
    }

    fn render(
        &self,
        f: &mut Frame,
        area: Rect,
        state: &crate::ui::View<'_>,
        theme: &crate::Theme,
        _focused: bool,
    ) {
        let label = Style::default().fg(theme.label);
        let value = Style::default().fg(theme.value);
        let g = readings(state);
        let r = &g.readings;
        let buf = f.buffer_mut();
        let plot_h = area.height.saturating_sub(UNDER);
        let plot = Rect::new(
            area.x + GUTTER,
            area.y,
            area.width.saturating_sub(GUTTER),
            plot_h,
        );

        match &r.sound_spectrum {
            Reading::Value(s) if !s.columns.is_empty() && plot.width > 0 && plot.height > 0 => {
                let hi = s.columns.iter().flatten().fold(f32::MIN, |a, &b| a.max(b));
                let lo = hi - RANGE_DB;
                let depth = ColorDepth::detect();
                let bands = s.edges_hz.len().saturating_sub(1);
                let halves = plot.height as usize * 2;
                // The band a half-row stands for, top half-row the highest.
                let band_of = |half: usize| ((halves - 1 - half) * bands / halves).min(bands - 1);
                let cols = plot.width as usize;
                let first = s.columns.len().saturating_sub(cols);
                let shown = &s.columns[first..];
                let x0 = plot.right() as usize - shown.len();
                for (i, column) in shown.iter().enumerate() {
                    for row in 0..plot.height as usize {
                        let top = column[band_of(2 * row)];
                        let bottom = column[band_of(2 * row + 1)];
                        let cell = &mut buf[((x0 + i) as u16, plot.y + row as u16)];
                        cell.set_char('▀')
                            .set_fg(magnitude_to_color_themed(top, lo, hi, depth, theme))
                            .set_bg(magnitude_to_color_themed(bottom, lo, hi, depth, theme));
                    }
                }
                // Labels where their frequencies fall, on the log scale.
                let (low, high) = (s.edges_hz[0] as f64, s.edges_hz[bands] as f64);
                for (hz, text) in [
                    (15_000.0, "15k"),
                    (4_000.0, " 4k"),
                    (1_000.0, " 1k"),
                    (200.0, "200"),
                ] {
                    if hz < low || hz > high {
                        continue;
                    }
                    let up = (hz / low).ln() / (high / low).ln();
                    let row = ((1.0 - up) * (plot.height as f64 - 1.0)).round() as u16;
                    put(buf, area, area.x, plot.y + row, text, label);
                }
            }
            Reading::Value(_) => {
                put(
                    buf,
                    area,
                    plot.x,
                    plot.y,
                    "drawing the first columns",
                    label,
                );
            }
            Reading::Absent(why) => {
                let words: Vec<&str> = why.split(' ').collect();
                let mut line = String::new();
                let mut y = plot.y;
                for w in words {
                    if line.len() + w.len() + 1 > plot.width as usize && !line.is_empty() {
                        put(buf, area, plot.x, y, &line, label);
                        y += 1;
                        line.clear();
                    }
                    if !line.is_empty() {
                        line.push(' ');
                    }
                    line.push_str(w);
                }
                put(buf, area, plot.x, y, &line, label);
            }
        }

        // The output's health, its clock, and where it goes.
        let y = area.y + plot_h;
        let o = &r.output;
        let mut x = put(buf, area, area.x, y, "48 kHz", label);
        if let Some(l) = o.latency_s.value() {
            x = put(
                buf,
                area,
                x,
                y,
                &format!(" · {:.0} ms ahead", l * 1e3),
                label,
            );
        }
        let gaps = r.feed.gaps;
        let gap_style = if gaps > 0 {
            Style::default().fg(theme.status_warn)
        } else {
            label
        };
        x = put(buf, area, x, y, &format!(" · {gaps} gaps"), gap_style);
        if o.underruns > 0 {
            put(
                buf,
                area,
                x,
                y,
                &format!(" · {} short", o.underruns),
                Style::default().fg(theme.status_warn),
            );
        }
        let clock = match o.clock.value() {
            Some(c) => format!("clock {:+.1} ±{:.1} ppm", c.ppm, c.sigma_ppm),
            None if o.taken => "clock: learning (a minute)".to_string(),
            None => "clock: no sink takes the sound".to_string(),
        };
        put(
            buf,
            area,
            area.x,
            y + 1,
            &clock,
            if o.clock.value().is_some() {
                value
            } else {
                label
            },
        );
        let sinks: Vec<String> = r
            .sinks
            .iter()
            .map(|s| match &s.playing_on {
                Reading::Value(_) => s.sink.clone(),
                Reading::Absent(_) => format!("{} (refused)", s.sink),
            })
            .collect();
        let to = if sinks.is_empty() {
            "→ nowhere".to_string()
        } else {
            format!("→ {}", sinks.join(" · "))
        };
        put(
            buf,
            area,
            area.x,
            y + 2,
            &to,
            if sinks.is_empty() {
                Style::default().fg(theme.status_warn)
            } else {
                label
            },
        );
    }
}
