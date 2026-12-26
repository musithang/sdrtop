// SPDX-License-Identifier: GPL-3.0-or-later
// Copyright (C) 2026 MusiThang <viktor.laszlo92@protonmail.com>

//! SOUND: what you hear, drawn, and how it is getting out.
//!
//! The spectrogram of the sound after the squelch, newest on the right, the
//! bands on a log scale so a voice and a song both fill it; under it the
//! output's health (latency, gaps, the sink's clock once a minute has
//! measured it) and where the sound goes.

use std::hash::{DefaultHasher, Hash, Hasher};
use std::sync::Arc;

use ratatui::{layout::Rect, style::Style, Frame};

use super::{put, readings};
use crate::engine::view::Reading;
use crate::palette::{magnitude_to_color_themed, ColorDepth};
use crate::signal::listen::heard::{FINE_KEPT, FLOOR_DB};
use crate::state::WaterfallPalette;
use crate::ui::panel::{Panel, PanelChrome, Staleness, Tag};
use crate::ui::picture::{Canvas, Picture, Scale};

/// The range drawn under the loudest band in view, dB.
const RANGE_DB: f32 = 60.0;
/// Rows under the picture: health, clock, sinks.
const UNDER: u16 = 3;
/// Rows at most for why a sink refused.
const MAX_WHY_ROWS: usize = 3;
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
        // A sink that refused says why under the rest, in as many rows as it
        // takes (three at most): "speakers (refused)" alone left nobody the
        // wiser.
        let why: Vec<String> = r
            .sinks
            .iter()
            .filter_map(|s| match &s.playing_on {
                Reading::Absent(why) => Some(format!("{}: {why}", s.sink)),
                Reading::Value(_) => None,
            })
            .collect();
        let why = wrap(&why.join("; "), area.width as usize, MAX_WHY_ROWS);
        let plot_h = area.height.saturating_sub(UNDER + why.len() as u16);
        let plot = Rect::new(
            area.x + GUTTER,
            area.y,
            area.width.saturating_sub(GUTTER),
            plot_h,
        );

        match &r.sound_spectrum {
            Reading::Value(s) if !s.columns.is_empty() && plot.width > 0 && plot.height > 0 => {
                // The top is the loudest column, but never less than the
                // range over the floor: silence (a squelch held shut) is
                // every band at the floor, and is the scale's bottom.
                let hi = s
                    .columns
                    .iter()
                    .flatten()
                    .fold(FLOOR_DB + RANGE_DB, |a, &b| a.max(b));
                let lo = hi - RANGE_DB;
                let fine = state.listen.heard_spectrum.as_ref().map(|h| &h.fine);
                let pictured = state
                    .canvas()
                    .zip(fine)
                    .is_some_and(|(c, fine)| pictured(buf, plot, fine, theme, c));
                let depth = ColorDepth::detect();
                let bands = s.edges_hz.len().saturating_sub(1);
                let halves = plot.height as usize * 2;
                // The band a half-row stands for, top half-row the highest.
                let band_of = |half: usize| ((halves - 1 - half) * bands / halves).min(bands - 1);
                let cols = if pictured { 0 } else { plot.width as usize };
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
                // The engine says it as the API would ("send the listen
                // command"); here there is a key for it.
                let why = if state.listen.tuning.is_none() {
                    "nothing is listened to: press f, or click the spectrum"
                } else {
                    why.as_str()
                };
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
        // Each part whole or not at all: "0 g" was a cut "0 gaps".
        let edge = area.right();
        let fits = |x: u16, text: &str| x + text.chars().count() as u16 <= edge;
        let mut x = put(buf, area, area.x, y, "48 kHz", label);
        if let Some(l) = o.latency_s.value() {
            let text = format!(" · {:.0} ms ahead", l * 1e3);
            if fits(x, &text) {
                x = put(buf, area, x, y, &text, label);
            }
        }
        let gaps = r.feed.gaps;
        let gap_style = if gaps > 0 {
            Style::default().fg(theme.status_warn)
        } else {
            label
        };
        let text = format!(" · {gaps} gaps");
        if fits(x, &text) {
            x = put(buf, area, x, y, &text, gap_style);
        }
        let text = format!(" · {} short", o.underruns);
        if o.underruns > 0 && fits(x, &text) {
            put(
                buf,
                area,
                x,
                y,
                &text,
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
        for (i, line) in why.iter().enumerate() {
            put(
                buf,
                area,
                area.x,
                y + 3 + i as u16,
                line,
                Style::default().fg(theme.status_warn),
            );
        }
    }
}

/// The sound as a picture, the newest column at the right edge of `plot`, as
/// far to the left as there are columns to fill cells with. `false` where the
/// terminal draws none.
fn pictured(
    buf: &mut ratatui::buffer::Buffer,
    plot: Rect,
    columns: &[Arc<[f32]>],
    theme: &crate::Theme,
    canvas: &Canvas,
) -> bool {
    let Some((cell, _)) = canvas.offers(plot, buf.area) else {
        return false;
    };
    let cell = usize::from(cell);
    // A pixel to a column, and more where all that is kept would not fill the
    // panel: a whole number of them, so each is as wide as the next.
    let each = (usize::from(plot.width) * cell).div_ceil(FINE_KEPT).max(1);
    let cells = (columns.len() * each / cell).min(usize::from(plot.width));
    let shown = &columns[columns.len() - (cells * cell).div_ceil(each)..];
    let area = Rect {
        x: plot.right() - cells as u16,
        width: cells as u16,
        ..plot
    };
    // The loudest in view is the top, over the floor by the range at least,
    // as with characters.
    let hi = shown
        .iter()
        .flat_map(|c| c.iter())
        .fold(FLOOR_DB + RANGE_DB, |a, &b| a.max(b));
    let scale = Scale {
        db_min: hi - RANGE_DB,
        db_max: hi,
        palette: WaterfallPalette::Classic,
        theme,
    };
    let colours = scale.colours();
    let mut version = DefaultHasher::new();
    colours.hash(&mut version);
    for level in [scale.db_min, scale.db_max]
        .iter()
        .chain(shown.iter().flat_map(|c| c.iter()))
    {
        level.to_bits().hash(&mut version);
    }
    canvas.take(buf, area, version.finish(), |wide, high| {
        let mut picture = Picture::new(wide, high, colours)?;
        for y in 0..high {
            // From the right edge, where the newest column ends.
            let line = picture.line_mut(y)?.rchunks_mut(each);
            for (pixels, column) in line.zip(shown.iter().rev()) {
                let band = (high - 1 - y) * column.len() / high;
                pixels.fill(scale.step(column[band]));
            }
        }
        Some(picture)
    })
}

/// `text` in lines of `width`, broken between words, at most `rows` of
/// them, the last ending in an ellipsis where more was left.
fn wrap(text: &str, width: usize, rows: usize) -> Vec<String> {
    let mut lines: Vec<String> = Vec::new();
    if text.is_empty() || width == 0 {
        return lines;
    }
    let mut line = String::new();
    for word in text.split(' ') {
        if !line.is_empty() && line.chars().count() + 1 + word.chars().count() > width {
            lines.push(std::mem::take(&mut line));
        }
        if !line.is_empty() {
            line.push(' ');
        }
        line.push_str(word);
    }
    lines.push(line);
    for l in &mut lines {
        if l.chars().count() > width {
            *l = l.chars().take(width - 1).collect::<String>() + "…";
        }
    }
    if lines.len() > rows {
        lines.truncate(rows);
        let last = &mut lines[rows - 1];
        let keep = last.chars().count().min(width - 1);
        *last = last.chars().take(keep).collect::<String>() + "…";
    }
    lines
}

#[cfg(test)]
mod tests {
    use super::*;

    /// **Silence is the bottom of the scale, never its top.** A squelch
    /// held shut sends silence, every band at the floor; with the scale's
    /// top taken from the loudest column, the silence was the loudest, and
    /// the whole picture turned the palette's hottest colour.
    #[test]
    fn silence_is_drawn_cold() {
        let mut m = super::super::sample::listening();
        let edges = m.listen.heard_spectrum.as_ref().unwrap().edges_hz.clone();
        let bands = edges.len() - 1;
        m.listen.heard_spectrum = Some(crate::state::listen::HeardSpectrum {
            edges_hz: edges,
            columns: std::sync::Arc::new(vec![vec![FLOOR_DB; bands]; 80]),
            column_s: 0.05,
            fine: Default::default(),
        });
        let buf = crate::ui::fixture::draw_buffer(ListenSoundPanel, 36, 20, &m);
        let theme = crate::Theme::sdr();
        let depth = ColorDepth::detect();
        let cold = magnitude_to_color_themed(0.0, 0.0, 1.0, depth, &theme);
        let hot = magnitude_to_color_themed(1.0, 0.0, 1.0, depth, &theme);
        assert_ne!(cold, hot);
        // A cell well inside the plot, past the gutter and the frame.
        let cell = &buf[(20, 3)];
        assert_eq!(cell.symbol(), "▀");
        assert_eq!(cell.fg, cold, "silence drawn as {:?}", cell.fg);
    }

    /// Where the terminal draws pictures the sound is one, against the right
    /// edge and as wide as there are columns: a pixel each, on cells of
    /// seven.
    #[test]
    fn where_the_terminal_draws_pictures_the_sound_is_one() {
        for (columns, cells) in [(7, 1), (120, 17), (400, 30)] {
            let mut m = super::super::sample::listening();
            let heard = m.listen.heard_spectrum.as_mut().unwrap();
            heard.fine = Arc::new(vec![Arc::from([-40.0; 160]); columns]);
            let (buf, places) = crate::ui::fixture::on_canvas(ListenSoundPanel, 36, 20, &m);
            assert_eq!(places.len(), 1, "{columns} columns");
            assert_eq!((places[0].right(), places[0].width), (35, cells));
            assert!(buf.content.iter().all(|c| c.symbol() != "▀"));
        }
    }

    /// All the sound that is kept fills the panel, however wide it is.
    #[test]
    fn a_wide_panel_is_filled_by_what_is_kept() {
        for width in 24..=200 {
            let mut m = super::super::sample::listening();
            let heard = m.listen.heard_spectrum.as_mut().unwrap();
            heard.fine = Arc::new(vec![Arc::from([-40.0; 160]); FINE_KEPT]);
            let (_, places) = crate::ui::fixture::on_canvas(ListenSoundPanel, width, 20, &m);
            assert_eq!(places[0].width, width - 2 - GUTTER, "{width} wide");
        }
    }

    /// The first column fills no cell yet: characters draw it.
    #[test]
    fn one_column_of_sound_is_still_drawn() {
        let mut m = super::super::sample::listening();
        let heard = m.listen.heard_spectrum.as_mut().unwrap();
        let bands = heard.edges_hz.len() - 1;
        heard.columns = std::sync::Arc::new(vec![vec![-40.0; bands]]);
        heard.fine = Arc::new(vec![Arc::from([-40.0; 160])]);
        let (buf, places) = crate::ui::fixture::on_canvas(ListenSoundPanel, 36, 20, &m);
        assert!(places.is_empty());
        assert!(buf.content.iter().any(|c| c.symbol() == "▀"));
    }

    /// A sink that refused says why, not only that it did.
    #[test]
    fn a_refused_sink_says_why() {
        let mut m = super::super::sample::listening();
        m.listen.sinks.insert(
            "speakers".into(),
            Err("no output device: the sound server is not running".into()),
        );
        let all = crate::ui::fixture::draw(ListenSoundPanel, 36, 20, &m).join("\n");
        assert!(all.contains("speakers (refused)"), "{all}");
        assert!(all.contains("speakers: no output device"), "{all}");
        assert!(all.contains("not running"), "{all}");
    }

    /// The health line keeps each part whole, however narrow the column.
    #[test]
    fn the_health_line_cuts_no_part_in_two() {
        let m = super::super::sample::listening();
        for w in 24..=50 {
            let rows = crate::ui::fixture::draw(ListenSoundPanel, w, 20, &m);
            let health = rows.iter().find(|r| r.contains("48 kHz")).unwrap();
            for part in health.split(" · ").skip(1) {
                let part = part.trim_end_matches(['│', ' ']);
                assert!(
                    part.ends_with("ahead") || part.ends_with("gaps") || part.ends_with("short"),
                    "at {w}: {health}"
                );
            }
        }
    }

    /// With nothing listened to, it says how to listen here, not what an
    /// API client would send.
    #[test]
    fn untuned_it_says_how_to_listen_here() {
        let mut m = super::super::sample::listening();
        m.listen.tuning = None;
        m.listen.heard_spectrum = None;
        let all = crate::ui::fixture::draw(ListenSoundPanel, 36, 20, &m).join("\n");
        assert!(!all.contains("command"), "{all}");
        assert!(all.contains("click the spectrum"), "{all}");
    }

    #[test]
    fn a_long_reason_wraps_between_words_and_stops_at_three_rows() {
        assert_eq!(wrap("one two three", 7, 3), ["one two", "three"]);
        let many = wrap("a b c d e f g h i j k l", 3, 3);
        assert_eq!(many.len(), 3);
        assert!(many[2].ends_with('…'), "{many:?}");
        assert!(wrap("", 10, 3).is_empty());
    }
}
