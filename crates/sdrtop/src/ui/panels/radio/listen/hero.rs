// SPDX-License-Identifier: GPL-3.0-or-later
// Copyright (C) 2026 MusiThang <viktor.laszlo92@protonmail.com>

//! LISTEN: the radio's face.
//!
//! The frequency in big digits, five rows where there is the room and three
//! where there is not, the digit the arrows and the wheel move lit; beside
//! it the mode, the station as RDS names it, and the channel's level over its
//! own noise; on the right the squelch, the volume and where the sound goes.

use ratatui::{
    layout::Rect,
    style::{Modifier, Style},
    Frame,
};

use super::{mhz, put, readings, step};
use crate::engine::view::listen::{Listen, Tuned};
use crate::hardware::StageReading;
use crate::signal::listen::settings::{Demodulation, SquelchSetting};
use crate::ui::panel::{Bond, Panel, PanelChrome, Staleness, Tag, Target};
use crate::ui::widgets::bigdigits;

/// The screen width from which the five-row digits are drawn.
const WIDE_FROM: u16 = 160;
/// The S-meter's top, dB over the channel's noise.
const SNR_TOP_DB: f64 = 60.0;

pub struct ListenPanel;

/// Where the parts of the face go in an inner rect, so a click is measured
/// against what was drawn.
struct Face {
    /// Each character of the readout, where it goes, and its place in Hz
    /// (`None` for the point).
    glyphs: Vec<(char, Rect, Option<u64>)>,
    /// Each digit's cells and its place, Hz.
    digits: Vec<(Rect, u64)>,
    rows: u16,
    /// Where the text beside the digits starts.
    text_x: u16,
    /// Where the right block starts.
    right_x: u16,
    chips: Vec<(Rect, Demodulation)>,
}

const MODES: [(Demodulation, &str); 6] = [
    (Demodulation::Am, "AM"),
    (Demodulation::Nfm, "NFM"),
    (Demodulation::Wfm, "WFM"),
    (Demodulation::Lsb, "LSB"),
    (Demodulation::Usb, "USB"),
    (Demodulation::Cw, "CW"),
];

/// The place, Hz, of each character of `freq` (a MHz string): `None` for the
/// point.
fn places(freq: &str) -> Vec<Option<u64>> {
    let (int, _) = freq.split_once('.').unwrap_or((freq, ""));
    let int_len = int.len() as u32;
    let mut out = Vec::new();
    let (mut whole, mut fraction) = (0u32, None::<u32>);
    for c in freq.chars() {
        if c == '.' {
            fraction = Some(0);
            out.push(None);
            continue;
        }
        let exp = match &mut fraction {
            // A megahertz digit: 10^6 for the last before the point.
            None => {
                whole += 1;
                Some(6 + int_len - whole)
            }
            // After the point: 10^5 for the first, down to hertz.
            Some(k) => {
                *k += 1;
                6u32.checked_sub(*k)
            }
        };
        out.push(exp.map(|e| 10u64.pow(e)));
    }
    out
}

impl Face {
    fn of(area: Rect, t: &Tuned) -> Face {
        let freq = mhz(t.hz);
        let five = area.height >= 6;
        let rows = if five { bigdigits::GLYPH5_ROWS } else { 3 } as u16;
        let mut x = area.x + 1;
        let mut glyphs = Vec::new();
        for (c, place) in freq.chars().zip(places(&freq)) {
            let w = if five {
                if c == '.' {
                    2
                } else {
                    bigdigits::GLYPH5_W
                }
            } else {
                bigdigits::GLYPH_W
            } as u16;
            glyphs.push((c, Rect::new(x, area.y, w, rows), place));
            x += w + if c == '.' && five { 0 } else { 1 };
        }
        let digits = glyphs
            .iter()
            .filter_map(|(_, r, p)| p.map(|p| (*r, p)))
            .collect();
        let text_x = x + 5;
        let narrow = area.width < 120;
        let right_x = area.right().saturating_sub(if narrow { 24 } else { 40 });
        let mut chips = Vec::new();
        let mut cx = text_x;
        for (mode, name) in MODES {
            let w = name.len() as u16 + 2;
            chips.push((Rect::new(cx, area.y, w, 1), mode));
            cx += w + 1;
        }
        Face {
            glyphs,
            digits,
            rows,
            text_x,
            right_x,
            chips,
        }
    }
}

/// The band and the channel `hz` is on, as the band's source names it:
/// "Marine ch 16", "2 m V40", "Aviation 118.035"; "between channels" off the
/// grid; None off the band or on a band whose channels have no names.
fn channel_text(ui: &crate::ui::UiState, hz: u64) -> Option<String> {
    let band = ui.listen_band.filter(|b| b.contains(hz as f64))?;
    match band.at(hz) {
        Some(c) => {
            let name = c.name.as_deref()?;
            let ch = if name.starts_with(|c: char| c.is_ascii_digit()) && !name.contains('.') {
                "ch "
            } else {
                ""
            };
            Some(format!("{} {ch}{name}", band.title))
        }
        None if band.channels().iter().any(|c| c.name.is_some()) => {
            Some(format!("{}, between channels", band.title))
        }
        None => None,
    }
}

impl Panel for ListenPanel {
    fn name(&self) -> &'static str {
        "listen"
    }

    fn min_size(&self) -> (u16, u16) {
        (80, 6)
    }

    fn reads_spectrum(&self) -> bool {
        false
    }

    fn focus_key(&self) -> Option<char> {
        Some('n')
    }

    fn focus_bindings(&self) -> &'static [(&'static str, &'static str)] {
        &[
            ("← →", "Choose a digit"),
            ("↑ ↓", "Move it"),
            ("M", "Mode"),
            ("B", "Bandwidth"),
            ("T", "Step"),
            ("< >", "Squelch"),
            ("X", "Squelch on/off"),
            ("+ -", "Volume"),
            ("0", "Mute"),
        ]
    }

    fn preferred_height(&self, width: u16, _state: &crate::ui::View<'_>) -> u16 {
        if width >= WIDE_FROM {
            8
        } else {
            6
        }
    }

    fn chrome(&self, state: &crate::ui::View<'_>) -> PanelChrome {
        PanelChrome::deck("LISTE_N")
            .stale_when(Staleness::NotStreaming)
            .tag_if(state.listen.muted, Tag::Muted)
    }

    fn takes_mouse(&self) -> bool {
        true
    }

    fn hit(
        &self,
        area: Rect,
        _bond: Bond,
        column: u16,
        row: u16,
        state: &crate::ui::View<'_>,
        _focused: bool,
    ) -> Option<Target> {
        let g = readings(state);
        let t = g.readings.tuned.value()?;
        let face = Face::of(area, t);
        let at = ratatui::layout::Position { x: column, y: row };
        if let Some((_, place)) = face.digits.iter().find(|(r, _)| r.contains(at)) {
            return Some(Target::Digit(*place));
        }
        face.chips
            .iter()
            .find(|(r, _)| r.contains(at))
            .map(|(_, m)| Target::Mode(*m))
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
        let lead = Style::default().fg(theme.value_hi);
        let g = readings(state);
        let r = &g.readings;
        let buf = f.buffer_mut();
        let Some(t) = r.tuned.value() else {
            let lines = [
                ("Nothing is listened to.", value),
                (
                    "Click the spectrum, or press f and type a frequency.",
                    label,
                ),
            ];
            let top = area.y + area.height.saturating_sub(2) / 2;
            for (i, (line, style)) in lines.iter().enumerate() {
                let x = area.x + area.width.saturating_sub(line.len() as u16) / 2;
                put(buf, area, x, top + i as u16, line, *style);
            }
            return;
        };
        let face = Face::of(area, t);
        let active = state.ui.listen_digit.unwrap_or_else(|| {
            let s = step(&state.ui, t.mode);
            // The highest place the step moves.
            10u64.pow((s as f64).log10().floor() as u32)
        });
        for (c, rect, place) in &face.glyphs {
            let lit = *place == Some(active);
            let style = if lit {
                Style::default()
                    .fg(theme.border_focused)
                    .add_modifier(Modifier::BOLD)
            } else {
                lead.add_modifier(Modifier::BOLD)
            };
            if face.rows == 5 {
                for (i, line) in bigdigits::glyph5(*c).iter().enumerate() {
                    put(buf, area, rect.x, area.y + i as u16, line, style);
                }
            } else {
                for (i, line) in bigdigits::glyph(*c).iter().enumerate() {
                    put(buf, area, rect.x, area.y + i as u16, line, style);
                }
            }
            if lit {
                let bar = "▔".repeat(rect.width as usize);
                put(buf, area, rect.x, area.y + face.rows, &bar, lead);
            }
        }
        let after_digits = face.digits.last().map_or(area.x, |(r, _)| r.right() + 1);
        put(
            buf,
            area,
            after_digits,
            area.y + face.rows / 2 + 1,
            "MHz",
            label,
        );

        // The mode chips, the bandwidth and the step.
        let tx = face.text_x;
        for (rect, mode) in &face.chips {
            let name = MODES.iter().find(|(m, _)| m == mode).map_or("", |(_, n)| n);
            let style = if *mode == t.mode {
                lead.add_modifier(Modifier::REVERSED | Modifier::BOLD)
            } else {
                label
            };
            put(buf, area, rect.x, rect.y, &format!(" {name} "), style);
        }
        let x = face.chips.last().map_or(tx, |(r, _)| r.right() + 1);
        if x + 31 < face.right_x {
            let bw = format!("{}k", trim_k(t.bandwidth_hz));
            let st = format!("{}k", trim_k(step(&state.ui, t.mode) as f64));
            let mut cx = put(buf, area, x + 1, area.y, "BW ", label);
            cx = put(buf, area, cx, area.y, &bw, value);
            cx = put(buf, area, cx + 2, area.y, "STEP ", label);
            cx = put(buf, area, cx, area.y, &st, value);
            if t.mode == Demodulation::Wfm {
                put(
                    buf,
                    area,
                    cx + 2,
                    area.y,
                    &format!("DE {}µs", t.deemphasis_us),
                    label,
                );
            }
        }

        // What is on the channel: the station by name, or the mode's own
        // readings.
        let y1 = area.y + 1;
        let mut cx = tx;
        if let Some(text) = channel_text(&state.ui, t.hz) {
            cx = put(buf, area, cx, y1, &text, value) + 2;
        }
        match t.mode {
            Demodulation::Wfm => {
                if let Some(rds) = r.rds.value() {
                    if let Some(ps) = rds.ps.value() {
                        let style = if rds.ps_whole && !rds.aged {
                            lead.add_modifier(Modifier::BOLD)
                        } else {
                            label
                        };
                        cx = put(buf, area, cx, y1, ps.trim_end(), style) + 2;
                    }
                    if let Some(pty) = rds.pty.value() {
                        cx = put(buf, area, cx, y1, pty, value) + 2;
                    }
                    if rds.aged {
                        cx = put(buf, area, cx, y1, &format!("{:.0} s ago", rds.age_s), label) + 2;
                    }
                }
                match r.stereo.value() {
                    Some(true) => {
                        cx = put(
                            buf,
                            area,
                            cx,
                            y1,
                            "●STEREO",
                            Style::default().fg(theme.status_ok),
                        ) + 1
                    }
                    Some(false) => cx = put(buf, area, cx, y1, "○MONO", label) + 1,
                    None => {}
                }
                if let (Some(p), true) = (r.pilot_hz.value(), area.width >= 120) {
                    cx = put(
                        buf,
                        area,
                        cx,
                        y1,
                        &format!("pilot {:.1} kHz", p / 1e3),
                        label,
                    ) + 2;
                }
                if let (Some(pi), true) = (
                    r.rds.value().and_then(|rds| rds.pi.value()),
                    area.width >= 120,
                ) {
                    put(
                        buf,
                        area,
                        cx,
                        y1,
                        &format!("PI {pi}"),
                        Style::default().fg(theme.stale),
                    );
                }
            }
            Demodulation::Nfm => {
                if let Some(tone) = r.tone_hz.value() {
                    put(buf, area, cx, y1, &format!("CTCSS {tone:.1} Hz"), value);
                }
            }
            Demodulation::Am | Demodulation::Lsb | Demodulation::Usb | Demodulation::Cw => {
                if let Some(gain) = r.gain_db.value() {
                    put(buf, area, cx, y1, &format!("AGC +{gain:.0} dB"), value);
                }
            }
        }

        // The level, over the channel's own noise.
        let y2 = area.y + 2;
        let bar_w = face.right_x.saturating_sub(tx + 20).min(60) as usize;
        put(buf, area, tx, y2, "SNR", label);
        match r.level.value() {
            Some(l) => {
                for i in 0..bar_w {
                    let v = SNR_TOP_DB * i as f64 / bar_w as f64;
                    let (ch, color) = if v < l.snr_db {
                        let c = if v < 30.0 {
                            theme.status_ok
                        } else if v < 50.0 {
                            theme.status_warn
                        } else {
                            theme.status_crit
                        };
                        ("█", c)
                    } else {
                        ("·", theme.stale)
                    };
                    put(
                        buf,
                        area,
                        tx + 4 + i as u16,
                        y2,
                        ch,
                        Style::default().fg(color),
                    );
                }
                put(
                    buf,
                    area,
                    tx + 5 + bar_w as u16,
                    y2,
                    &format!("{:+.1} dB", l.snr_db),
                    lead,
                );
                if area.height > 3 {
                    for v in [0u16, 20, 40, 60] {
                        let at = tx + 4 + (v as usize * bar_w / 60) as u16;
                        let at = if v == 60 { at.saturating_sub(2) } else { at };
                        put(buf, area, at, y2 + 1, &v.to_string(), label);
                    }
                    put(
                        buf,
                        area,
                        tx + 5 + bar_w as u16,
                        y2 + 1,
                        "over noise",
                        label,
                    );
                }
            }
            None => {
                let why = r.level.absent().unwrap_or("");
                put(buf, area, tx + 4, y2, why, label);
            }
        }
        // RadioText, under the meter where there is a row for it.
        if let Some(rt) = r
            .rds
            .value()
            .and_then(|rds| rds.rt.value().map(|t| (t, rds.rt_whole)))
        {
            let y = area.y + face.rows.max(4);
            if y < area.bottom() {
                let style = if rt.1 { value } else { label };
                let room = face.right_x.saturating_sub(tx + 1) as usize;
                let text: String = rt.0.trim().chars().take(room).collect();
                put(buf, area, tx, y, &text, style);
            }
        }

        // The right block: squelch, volume, where the sound goes.
        let rb = face.right_x;
        let narrow = area.width < 120;
        put(buf, area, rb, area.y, "SQL", label);
        let (setting, open) = match r.squelch.value() {
            Some(s) => (
                match s.setting {
                    SquelchSetting::Off => "off".to_string(),
                    SquelchSetting::Snr { db } => format!("+{db:.0} dB"),
                    SquelchSetting::Tone { hz } => format!("{hz:.1} Hz"),
                },
                Some(s.open),
            ),
            None => ("off".to_string(), None),
        };
        let sx = put(buf, area, rb + 4, area.y, &setting, value);
        match open {
            Some(true) => put(
                buf,
                area,
                sx + 2,
                area.y,
                "◉ open",
                Style::default().fg(theme.status_ok),
            ),
            Some(false) => put(
                buf,
                area,
                sx + 2,
                area.y,
                "○ shut",
                Style::default().fg(theme.status_warn),
            ),
            None => sx,
        };
        put(buf, area, rb, y1, "VOL", label);
        let vol = if r.muted {
            "muted".to_string()
        } else if narrow {
            format!("{:.0}%", r.volume * 100.0)
        } else {
            let n = (r.volume * 8.0).round() as usize;
            format!(
                "{}{} {:.0}%",
                "▮".repeat(n),
                "▯".repeat(8 - n.min(8)),
                r.volume * 100.0
            )
        };
        put(
            buf,
            area,
            rb + 4,
            y1,
            &vol,
            if r.muted {
                Style::default().fg(theme.status_warn)
            } else {
                value
            },
        );
        let (to, style) = sink_line(r, narrow, theme);
        let room = area.right().saturating_sub(rb + 1) as usize;
        let mut line = format!("→ {to}");
        if line.chars().count() > room {
            line = line
                .chars()
                .take(room.saturating_sub(1))
                .collect::<String>()
                + "…";
        }
        put(buf, area, rb, y2, &line, style);

        // The radio's own gain, which ↑ ↓ (or a stage picked with , and .)
        // and a set: this screen's header has no room for its bars, and a
        // gain nobody can see is one nobody can set right.
        let y3 = area.y + 3;
        if y3 < area.bottom() {
            let mut x = put(buf, area, rb, y3, "RF", label);
            for (text, style) in rf_parts(state, narrow, theme) {
                let w = text.chars().count() as u16;
                if x + 1 + w > area.right() {
                    put(buf, area, x + 1, y3, "…", label);
                    break;
                }
                x = put(buf, area, x + 1, y3, &text, style);
            }
        }
    }
}

/// The radio's gain as RF says it: the vendor curve's step where the knob
/// walks one, each stage by the driver's own name and its dB (or its
/// position, or AGC), the stage the arrows move marked, then the front-end
/// boost.
fn rf_parts(
    state: &crate::ui::View<'_>,
    narrow: bool,
    theme: &crate::Theme,
) -> Vec<(String, Style)> {
    let gm = &state.caps.gain;
    let label = Style::default().fg(theme.label);
    let value = Style::default().fg(if state.radio.hw_streaming {
        theme.value
    } else {
        theme.label
    });
    if state.observer.active {
        return vec![("\u{2014}".to_string(), label)];
    }
    let unit = if narrow { "" } else { " dB" };
    let mut out = Vec::new();
    if let Some(c) = state.curve_reading() {
        out.push((format!("{} {}", c.short, c.step_text()), value));
    }
    for (i, spec) in gm.stages().iter().enumerate() {
        let reading = match state.stage_reading(i) {
            Some(StageReading::Db(db)) => format!("{db:.0}{unit}"),
            Some(StageReading::Auto(_)) => "AGC".to_string(),
            Some(p @ StageReading::Position { .. }) => p.compact().trim().to_string(),
            None => format!("{:.0}{unit}", state.radio.stage_gain(i)),
        };
        let picked = state.ui.gain_stage == Some(i);
        let style = if picked {
            Style::default()
                .fg(theme.value_hi)
                .add_modifier(Modifier::BOLD)
        } else {
            value
        };
        let mark = if picked { "\u{25B8}" } else { "" };
        out.push((format!("{mark}{} {reading}", spec.name), style));
    }
    if gm.has_boost() {
        let on = state.radio.amp_enabled;
        out.push((
            format!("{} {}", gm.boost_label(), if on { "on" } else { "off" }),
            if on {
                Style::default().fg(theme.value_hi)
            } else {
                label
            },
        ));
    }
    out
}

/// Where the sound goes, as the right block says it.
fn sink_line(r: &Listen, narrow: bool, theme: &crate::Theme) -> (String, Style) {
    let speakers = r.sinks.iter().find(|s| s.sink == "speakers");
    match speakers.map(|s| &s.playing_on) {
        Some(crate::engine::view::Reading::Value(on)) => (
            if narrow {
                "speakers".to_string()
            } else {
                format!("speakers: {on}")
            },
            Style::default().fg(theme.value),
        ),
        Some(crate::engine::view::Reading::Absent(why)) => (
            format!("speakers: {why}"),
            Style::default().fg(theme.status_warn),
        ),
        None => match r.sinks.first() {
            Some(s) => (s.sink.clone(), Style::default().fg(theme.value)),
            None => (
                "nowhere".to_string(),
                Style::default().fg(theme.status_warn),
            ),
        },
    }
}

/// kHz without a trailing `.0`: 200, 12.5, 6.25.
fn trim_k(hz: f64) -> String {
    let k = format!("{:.2}", hz / 1e3);
    k.trim_end_matches('0').trim_end_matches('.').to_string()
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The radio's gain stages are on the screen, by their driver's names,
    /// and the one the arrows move is marked.
    #[test]
    fn the_radios_gain_is_on_the_screen_and_the_picked_stage_marked() {
        let m = super::super::sample::listening();
        let lines = crate::ui::fixture::draw(ListenPanel, 170, 8, &m).join("\n");
        let rf = lines.lines().find(|l| l.contains("RF LNA")).expect(&lines);
        for want in ["LNA 24 dB", "VGA 30 dB", "AMP off"] {
            assert!(rf.contains(want), "{want} missing: {rf}");
        }
        let ui = crate::ui::UiState {
            gain_stage: Some(1),
            ..Default::default()
        };
        let view = crate::ui::View::new(&m, &ui);
        let lines = crate::ui::fixture::draw_view(ListenPanel, 170, 8, &view).join("\n");
        assert!(lines.contains("\u{25B8}VGA 30 dB"), "{lines}");
    }

    #[test]
    fn a_channel_is_named_with_its_band() {
        let band = crate::signal::listen::bands::band;
        let mut ui = crate::ui::UiState {
            listen_band: band("marine"),
            ..Default::default()
        };
        assert_eq!(
            channel_text(&ui, 156_800_000).as_deref(),
            Some("Marine ch 16")
        );
        assert_eq!(
            channel_text(&ui, 156_810_000).as_deref(),
            Some("Marine, between channels")
        );
        assert_eq!(channel_text(&ui, 92_800_000), None);
        ui.listen_band = band("ham_2m");
        assert_eq!(channel_text(&ui, 145_500_000).as_deref(), Some("2 m V40"));
        ui.listen_band = band("aviation");
        assert_eq!(
            channel_text(&ui, 118_033_333).as_deref(),
            Some("Aviation 118.035")
        );
        ui.listen_band = band("fm_broadcast");
        assert_eq!(channel_text(&ui, 92_800_000), None);
    }

    #[test]
    fn each_digit_knows_its_place() {
        let p = places("92.800");
        assert_eq!(
            p,
            [
                Some(10_000_000),
                Some(1_000_000),
                None,
                Some(100_000),
                Some(10_000),
                Some(1_000)
            ]
        );
        assert_eq!(places("145.5125")[0], Some(100_000_000));
        assert_eq!(places("145.5125")[7], Some(100));
    }

    #[test]
    fn widths_lose_their_trailing_zeros() {
        assert_eq!(trim_k(200_000.0), "200");
        assert_eq!(trim_k(12_500.0), "12.5");
        assert_eq!(trim_k(6_250.0), "6.25");
    }
}
