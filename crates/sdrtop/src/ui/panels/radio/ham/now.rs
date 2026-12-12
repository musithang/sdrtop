// SPDX-License-Identifier: GPL-3.0-or-later
// Copyright (C) 2026 MusiThang <viktor.laszlo92@protonmail.com>

//! NOW: the frequency listened to. The dial frequency (the suppressed
//! carrier, as radio amateurs quote it) is the big number, to 10 Hz, the
//! digit the wheel moves marked; beside it how it is heard, its last
//! minute, how long it has been on the air and what the band plan says of
//! the segment. At the right, from a wide panel, the sideband and width
//! chips, the volume and where the sound goes. At the foot, OVERS: the
//! listened frequency's last two minutes, who talked when and how strong,
//! and whether the sound is live or played again.

use ratatui::{
    layout::Rect,
    style::{Modifier, Style},
    Frame,
};

use super::{ago, readings, whole_khz, WIDTHS_HZ};
use crate::engine::view::ham::{HamNow, OverReading};
use crate::engine::view::Reading;
use crate::palette::{magnitude_to_color_themed, ColorDepth};
use crate::signal::listen::settings::Demodulation;
use crate::ui::panel::{Panel, PanelChrome, Staleness, Tag, Target};
use crate::ui::panels::radio::listen::hero::{fit, sink_line, slider};
use crate::ui::panels::radio::listen::put;
use crate::ui::widgets::bigdigits;

pub struct HamNowPanel;

/// The inner width from which the controls stand at the right.
const CONTROLS_FROM: u16 = 120;
/// The controls' block, columns.
const CONTROLS_W: u16 = 31;
/// The labels' column, columns.
const LABEL_W: u16 = 7;
/// The inner rows from which the digits are five rows tall and the plan
/// has its row.
const TALL_FROM: u16 = 8;
/// The panel's rows on a tall body column, and on a short one.
const TALL_ROWS: u16 = 10;
const SHORT_ROWS: u16 = 9;
/// The body column's rows from which NOW is tall.
const TALL_COLUMN: u16 = 28;
/// The last minute's cells, and the top of their scale, dB over the floor.
const SPARK: usize = 40;
const SPARK_TOP_DB: f64 = 30.0;
const SPARKS: [char; 8] = ['▁', '▂', '▃', '▄', '▅', '▆', '▇', '█'];
/// What OVERS spans, seconds.
const OVERS_S: f64 = 120.0;
/// The top of OVERS' colours, dB over the floor.
const OVERS_TOP_DB: f32 = 30.0;

/// Where the chips stand in `area`, when it is wide enough for them.
struct Controls {
    left: u16,
    lsb: Rect,
    usb: Rect,
    widths: [(Rect, f64); 3],
}

impl Controls {
    fn of(area: Rect) -> Option<Self> {
        if area.width < CONTROLS_FROM {
            return None;
        }
        let rb = area.right() - CONTROLS_W;
        let chip = |i: u16| Rect::new(rb + i * 6, area.y, 5, 1);
        Some(Controls {
            left: rb,
            lsb: chip(0),
            usb: chip(1),
            widths: [
                (chip(2), WIDTHS_HZ[0]),
                (chip(3), WIDTHS_HZ[1]),
                (chip(4), WIDTHS_HZ[2]),
            ],
        })
    }
}

/// The digits' height in `rows` inner rows.
fn digit_rows(rows: u16) -> u16 {
    if rows >= TALL_FROM {
        5
    } else {
        3
    }
}

/// The dial frequency as the digits draw it: kHz to 10 Hz.
fn dial_text(hz: u64) -> String {
    format!("{}.{:02}", hz / 1000, hz % 1000 / 10)
}

/// Where each character of the digits begins, and its width: three
/// columns and a gap for a five-row digit, a point two; for the three-row
/// ones, `GLYPH_W` and a gap.
fn digit_columns(text: &str, x: u16, tall: bool) -> Vec<(char, u16, u16)> {
    let mut at = x;
    text.chars()
        .map(|c| {
            let w = match (tall, c) {
                (_, '.') => 2,
                (true, _) => bigdigits::GLYPH5_W as u16 + 1,
                (false, _) => bigdigits::GLYPH_W as u16 + 1,
            };
            let here = (c, at, w);
            at += w;
            here
        })
        .collect()
}

/// The place in Hz of the digit at `i` of `text`, a power of ten.
fn place_of(text: &str, i: usize) -> Option<u64> {
    let point = text.find('.')?;
    let c = text.chars().nth(i)?;
    if !c.is_ascii_digit() {
        return None;
    }
    // kHz before the point, tens and hundreds of Hz after.
    Some(if i < point {
        1000 * 10u64.pow((point - i - 1) as u32)
    } else {
        10u64.pow((2 - (i - point - 1)) as u32)
    })
}

/// The last minute as a line of up to `SPARK` cells, each the mean of its
/// share.
fn sparkline(n: &HamNow) -> String {
    let all = &n.two_minutes;
    if all.is_empty() {
        return String::new();
    }
    let keep = if n.level_every_s > 0.0 {
        ((60.0 / n.level_every_s).round() as usize).min(all.len())
    } else {
        all.len()
    };
    let minute = &all[all.len() - keep..];
    let cells = SPARK.min(minute.len());
    (0..cells)
        .map(|k| {
            let a = k * minute.len() / cells;
            let b = ((k + 1) * minute.len() / cells).max(a + 1);
            let mean = minute[a..b].iter().sum::<f64>() / (b - a) as f64;
            SPARKS[((mean / SPARK_TOP_DB).clamp(0.0, 1.0) * 7.0).round() as usize]
        })
        .collect()
}

/// The over heard in the strip's cell spanning `newer` to `older` seconds
/// back, the strongest where two share it.
fn over_in(overs: &[OverReading], newer: f64, older: f64) -> Option<&OverReading> {
    overs
        .iter()
        .filter(|o| {
            let ends = o.began_ago_s - o.length_s;
            o.began_ago_s > newer && ends < older
        })
        .max_by(|a, b| a.peak_db.total_cmp(&b.peak_db))
}

/// The OVERS strip's three rows in `area`: its heading, the strip and its
/// scale, when there is room for them.
fn overs_rows(area: Rect) -> Option<(u16, u16, u16)> {
    let digits = digit_rows(area.height);
    (area.height >= digits + 3).then(|| {
        let y = area.bottom() - 3;
        (y, y + 1, y + 2)
    })
}

/// How many seconds back the strip's column `x` stands, in a strip from
/// `x0` of `w` cells.
fn back_at(x: u16, x0: u16, w: u16) -> f64 {
    let k = f64::from(x.saturating_sub(x0));
    OVERS_S * (1.0 - k / f64::from(w.max(1)))
}

/// What OVERS says at its right: live and the key, or what is played.
fn playing_words(n: &HamNow) -> String {
    match n.playing.value() {
        None => "▶ live   Shift+R back 15 s".to_string(),
        Some(p) => {
            let from = p
                .from_ago_s
                .map_or("an over".to_string(), |s| format!("-{:.0} s", s.max(0.0)));
            format!(
                "▶ {from} · {:.0} of {:.0} s · live missed {:.0} s   Esc live",
                p.played_s, p.length_s, p.missed_s
            )
        }
    }
}

impl Panel for HamNowPanel {
    fn name(&self) -> &'static str {
        "ham_now"
    }

    fn min_size(&self) -> (u16, u16) {
        (60, 8)
    }

    fn reads_spectrum(&self) -> bool {
        false
    }

    fn focus_key(&self) -> Option<char> {
        Some('n')
    }

    fn takes_mouse(&self) -> bool {
        true
    }

    fn column_height(&self, column: u16) -> Option<u16> {
        Some(if column >= TALL_COLUMN {
            TALL_ROWS
        } else {
            SHORT_ROWS
        })
    }

    fn hit(
        &self,
        area: Rect,
        _bond: crate::ui::panel::Bond,
        column: u16,
        row: u16,
        state: &crate::ui::View<'_>,
        _focused: bool,
    ) -> Option<Target> {
        let g = readings(state);
        let n = g.readings.now.value()?;
        let at = ratatui::layout::Position { x: column, y: row };
        if let Some((_, strip, _)) = overs_rows(area) {
            let (x0, w) = (area.x + 1, area.width.saturating_sub(2));
            if row == strip && column >= x0 && column < x0 + w {
                return Some(Target::Earlier(back_at(column, x0, w)));
            }
        }
        let digits = digit_rows(area.height);
        if row >= area.y && row < area.y + digits {
            let text = dial_text(n.hz);
            let digit = digit_columns(&text, area.x + 1, digits == 5)
                .iter()
                .enumerate()
                .find(|(_, &(_, x, w))| column >= x && column < x + w)
                .and_then(|(i, _)| place_of(&text, i));
            if let Some(place) = digit {
                return Some(Target::Digit(place));
            }
        }
        let c = Controls::of(area)?;
        if c.lsb.contains(at) {
            return Some(Target::Mode(Demodulation::Lsb));
        }
        if c.usb.contains(at) {
            return Some(Target::Mode(Demodulation::Usb));
        }
        c.widths
            .iter()
            .find(|(r, _)| r.contains(at))
            .map(|(_, w)| Target::Width(*w as u32))
    }

    fn preferred_height(&self, _width: u16, _state: &crate::ui::View<'_>) -> u16 {
        TALL_ROWS
    }

    fn chrome(&self, state: &crate::ui::View<'_>) -> PanelChrome {
        let chrome = PanelChrome::deck("_NOW")
            .stale_when(Staleness::NotStreaming)
            .tag_if(state.listen.muted, Tag::Muted)
            .tag_if(
                crate::ui::panels::radio::listen::denoising(state),
                Tag::Denoised,
            );
        let g = readings(state);
        match (g.readings.band.value(), g.readings.now.value()) {
            (Some(b), Some(n)) => chrome.suffix(format!(
                " · {b} · {} · {:.1} kHz",
                n.sideband,
                n.width_hz / 1e3
            )),
            (Some(b), None) => chrome.suffix(format!(" · {b}")),
            _ => chrome,
        }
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
        let dim = Style::default().fg(theme.stale);
        let accent = Style::default().fg(theme.border_accent);
        let g = readings(state);
        let r = &g.readings;
        let buf = f.buffer_mut();
        let n = match &r.now {
            Reading::Value(n) => n,
            Reading::Absent(why) => {
                let x = area.x + area.width.saturating_sub(why.chars().count() as u16) / 2;
                put(buf, area, x, area.y + area.height / 2, why, value);
                return;
            }
        };
        let (x, y) = (area.x + 1, area.y);
        let digits = digit_rows(area.height);
        let tall = digits == 5;
        // The dial frequency, the big number.
        let text = dial_text(n.hz);
        let big = lead.add_modifier(Modifier::BOLD);
        let cols = digit_columns(&text, x, tall);
        for &(c, cx, _) in &cols {
            if tall {
                for (i, line) in bigdigits::glyph5(c).iter().enumerate() {
                    put(buf, area, cx, y + i as u16, line, big);
                }
            } else {
                for (i, line) in bigdigits::glyph(c).iter().enumerate() {
                    put(buf, area, cx, y + i as u16, line, big);
                }
            }
        }
        let gx = cols.last().map_or(x, |&(_, cx, w)| cx + w);
        // The digit the wheel moves, marked under the short digits; the
        // tall ones have no free row under them.
        let step = state.ui.listen_digit.unwrap_or(10);
        if !tall {
            if let Some(&(_, cx, w)) = cols
                .iter()
                .enumerate()
                .find(|(i, _)| place_of(&text, *i) == Some(step))
                .map(|(_, c)| c)
            {
                let mark = "▔".repeat(w.saturating_sub(1) as usize);
                put(buf, area, cx, y + digits, &mark, accent);
            }
        }
        put(buf, area, gx + 1, y + digits - 2, "kHz", label);
        put(buf, area, gx + 1, y + digits - 1, &n.sideband, label);
        let lx = gx + 6;
        let tx = lx + LABEL_W;
        let controls = Controls::of(area);
        let edge = controls
            .as_ref()
            .map_or(area.right(), |c| c.left.saturating_sub(2));
        let room = |from: u16| edge.saturating_sub(from) as usize;
        // How it is heard.
        put(buf, area, lx, y, "heard", label);
        match &n.snr_db {
            Reading::Value(db) => {
                let vx = put(buf, area, tx, y, &format!("{db:+.0} dB"), lead);
                put(
                    buf,
                    area,
                    vx + 1,
                    y,
                    &fit("over the band's floor", room(vx + 1)),
                    label,
                );
            }
            Reading::Absent(why) => {
                put(buf, area, tx, y, &fit(why, room(tx)), dim);
            }
        }
        put(buf, area, lx, y + 1, "minute", label);
        let spark = sparkline(n);
        let ok = Style::default().fg(theme.border_accent);
        put(buf, area, tx, y + 1, &fit(&spark, room(tx)), ok);
        put(buf, area, lx, y + 2, "on air", label);
        let on_air = match n.on_air_s.value() {
            Some(s) => format!("{} · {} overs in the last 2 min", ago(*s), n.overs.len()),
            None => format!("quiet · {} overs in the last 2 min", n.overs.len()),
        };
        put(buf, area, tx, y + 2, &fit(&on_air, room(tx)), value);
        if tall {
            if let Some(seg) = r.segment.value() {
                put(buf, area, lx, y + 3, "plan", label);
                let words = if seg.every_region {
                    format!(
                        "every region's phone · {}-{}",
                        whole_khz(seg.lo_hz),
                        whole_khz(seg.hi_hz)
                    )
                } else {
                    format!(
                        "{} · {}-{}",
                        seg.words,
                        whole_khz(seg.lo_hz),
                        whole_khz(seg.hi_hz)
                    )
                };
                put(buf, area, tx, y + 3, &fit(&words, room(tx)), value);
            }
        }
        // OVERS: the last two minutes, a cell each few seconds.
        if let Some((head, strip, scale)) = overs_rows(area) {
            let hx = put(buf, area, x, head, "OVERS", label);
            let play = playing_words(n);
            let px = area.right().saturating_sub(play.chars().count() as u16 + 1);
            let playing = n.playing.value().is_some();
            put(
                buf,
                area,
                px,
                head,
                &play,
                if playing { lead } else { value },
            );
            put(
                buf,
                area,
                hx + 2,
                head,
                &fit(
                    "this frequency, two minutes: who talked when, how strong",
                    px.saturating_sub(hx + 4) as usize,
                ),
                dim,
            );
            let w = area.width.saturating_sub(2);
            let depth = ColorDepth::detect();
            for k in 0..w {
                let cx = x + k;
                let older = back_at(cx, x, w);
                let newer = back_at(cx + 1, x, w);
                match over_in(&n.overs, newer, older) {
                    Some(o) => {
                        let colour = magnitude_to_color_themed(
                            o.peak_db as f32,
                            0.0,
                            OVERS_TOP_DB,
                            depth,
                            theme,
                        );
                        put(buf, area, cx, strip, "█", Style::default().fg(colour));
                    }
                    None => {
                        put(buf, area, cx, strip, "·", dim);
                    }
                }
            }
            put(buf, area, x, scale, "-2 min", label);
            let mid = "-1 min";
            put(buf, area, x + w / 2 - 3, scale, mid, label);
            put(buf, area, (x + w).saturating_sub(3), scale, "now", label);
        }
        let Some(c) = controls else {
            return;
        };
        // The controls: the sideband, the width, the volume, the sound.
        let chip = |on: bool| {
            if on {
                Style::default().fg(theme.value_hi).bg(theme.passband())
            } else {
                label
            }
        };
        put(buf, area, c.lsb.x, y, " LSB ", chip(n.sideband == "LSB"));
        put(buf, area, c.usb.x, y, " USB ", chip(n.sideband == "USB"));
        for (at, w) in c.widths {
            let on = (n.width_hz - w).abs() < 1.0;
            put(buf, area, at.x, y, &format!(" {:.1} ", w / 1e3), chip(on));
        }
        let vx = put(buf, area, c.left + 1, y + 1, "VOL", label) + 2;
        slider(
            buf,
            area,
            vx,
            y + 1,
            f64::from(state.listen.volume),
            Style::default().fg(theme.status_ok),
            theme,
        );
        let listen = crate::ui::panels::radio::listen::readings(state).readings;
        let (sink, style) = sink_line(&listen, true, theme);
        let sx = put(buf, area, c.left + 1, y + 2, "→ ", label);
        put(
            buf,
            area,
            sx,
            y + 2,
            &fit(&sink, area.right().saturating_sub(sx) as usize),
            style,
        );
        // What is taken out of the sound, while anything is: what is heard
        // is then not all that is on the air.
        let mut taken = Vec::new();
        if let Some(notched) = listen.notched_hz.value().filter(|n| !n.is_empty()) {
            let at: Vec<String> = notched.iter().map(|hz| format!("{hz:.0}")).collect();
            taken.push(format!("notch {} Hz", at.join(" · ")));
        }
        if let Some(share) = listen.blanked.value().filter(|&&s| s > 0.0) {
            taken.push(format!("blanker {:.1} %", 100.0 * share));
        }
        let x = c.left + 1;
        for (row, line) in (y + 3..area.bottom()).zip(&taken) {
            put(
                buf,
                area,
                x,
                row,
                &fit(line, area.right().saturating_sub(x) as usize),
                Style::default().fg(theme.value),
            );
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::ui::fixture::{draw_buffer_view, draw_view};
    use crate::ui::panels::radio::ham::sample::{twenty, ui};
    use crate::ui::View;

    fn lines(m: &crate::state::SdrMetrics, w: u16, h: u16) -> Vec<String> {
        draw_view(HamNowPanel, w, h, &View::new(m, &ui(191, 41)))
    }

    fn row<'a>(l: &'a [String], has: &str) -> &'a str {
        l.iter()
            .find(|r| r.contains(has))
            .unwrap_or_else(|| panic!("no row with {has}:\n{}", l.join("\n")))
    }

    /// A carrier the notch takes out, and what the blanker cuts, are named
    /// under the sound's way out, and nothing is said while neither takes
    /// anything.
    #[test]
    fn what_is_taken_out_is_named() {
        let mut m = twenty();
        assert!(!lines(&m, 191, 12).iter().any(|r| r.contains("notch")));
        m.listen.heard = Some(crate::state::listen::Heard {
            at: std::time::Instant::now(),
            level: None,
            squelch: crate::signal::listen::SquelchState::Open("off".into()),
            stereo: false,
            pilot_hz: None,
            gain_db: None,
            tone_hz: None,
            sync: None,
            notched_hz: vec![1_537.3, 2_210.0],
            blanked: Some(0.0042),
            peak_dbfs: None,
        });
        let l = lines(&m, 191, 12);
        assert!(
            row(&l, "notch").contains("notch 1537 · 2210 Hz")
                && row(&l, "blanker").contains("blanker 0.4 %"),
            "{}",
            l.join("\n")
        );
    }

    /// The title says the noise reduction is on while it works on a voice.
    #[test]
    fn the_title_says_the_noise_is_reduced() {
        let mut m = twenty();
        assert!(lines(&m, 191, 12)[0].contains("NR"));
        m.listen.denoise = false;
        assert!(!lines(&m, 191, 12)[0].contains("NR"));
    }

    #[test]
    fn the_dial_frequency_to_ten_hertz() {
        let l = lines(&twenty(), 133, 10);
        assert!(l[0].contains("NOW╶ · 20 m · USB · 2.7 kHz"), "{}", l[0]);
        assert_eq!(dial_text(14_240_000), "14240.00");
        assert_eq!(dial_text(14_240_010), "14240.01");
        let t = l.join("\n");
        assert!(row(&l, "kHz").contains("kHz"), "{t}");
        assert!(
            row(&l, "heard").contains("+28 dB over the band's floor"),
            "{t}"
        );
        assert!(row(&l, "plan").contains("· 14 125-14 350"), "{t}");
        assert!(
            row(&l, "on air").contains("5 overs in the last 2 min"),
            "{t}"
        );
        assert_eq!(place_of("14240.00", 0), Some(10_000_000));
        assert_eq!(place_of("14240.00", 4), Some(1_000));
        assert_eq!(place_of("14240.00", 7), Some(10));
    }

    #[test]
    fn small_digits_on_a_short_screen() {
        let tall = lines(&twenty(), 133, 10);
        let short = lines(&twenty(), 133, 9);
        // Five rows of digits, then OVERS; three, the mark, then OVERS.
        assert!(tall[6].contains("OVERS"), "{}", tall.join("\n"));
        assert!(short[5].contains("OVERS"), "{}", short.join("\n"));
        assert!(short[4].contains('▔'), "{}", short.join("\n"));
        assert!(!short.join("\n").contains("plan "), "{}", short.join("\n"));
    }

    #[test]
    fn overs_strip_spans_two_minutes() {
        let m = twenty();
        let l = lines(&m, 133, 10);
        let strip = &l[7];
        assert!(strip.contains('█') && strip.contains('·'), "{strip}");
        let scale = &l[8];
        assert!(
            scale.contains("-2 min")
                && scale.contains("-1 min")
                && scale.trim_end_matches('│').trim_end().ends_with("now"),
            "{scale}"
        );
        // The quiet before the first over, at the strip's start.
        assert!(strip.starts_with("│ ·"), "{strip}");
        // A click on the strip asks for that moment.
        let area = Rect::new(1, 1, 131, 8);
        let u = ui(191, 41);
        let v = View::new(&m, &u);
        let t = HamNowPanel.hit(area, crate::ui::panel::Bond::None, 2 + 65, 7, &v, false);
        match t {
            Some(Target::Earlier(s)) => assert!((s - 60.0).abs() < 2.0, "{s}"),
            other => panic!("{other:?}"),
        }
        // The strongest cell is in the colours' top.
        let buf = draw_buffer_view(HamNowPanel, 133, 10, &v);
        let any = (2..130).any(|x| buf[(x, 7)].symbol() == "█");
        assert!(any);
    }

    #[test]
    fn playback_says_what_plays() {
        let mut m = twenty();
        let l = lines(&m, 133, 10);
        assert!(row(&l, "OVERS").contains("▶ live   Shift+R back 15 s"));
        m.listen.playback = Some(crate::state::listen::Playback {
            kind: crate::state::listen::PlayKind::Earlier {
                from_s: 0.0,
                to_s: 15.0,
            },
            id: 0,
            length_s: 15.0,
            played_s: 4.0,
            back: 0,
            missed_s: 4.0,
        });
        let l = lines(&m, 133, 10);
        let o = row(&l, "OVERS");
        assert!(o.contains("4 of 15 s · live missed 4 s   Esc live"), "{o}");
    }

    #[test]
    fn the_chips_stand_at_the_right_and_are_hit() {
        let m = twenty();
        let l = lines(&m, 133, 10);
        let first = &l[1];
        assert!(first.contains(" LSB   USB   2.4   2.7   3.0 "), "{first}");
        assert!(row(&l, "VOL").contains('▮'));
        let x = first
            .find(" 3.0 ")
            .map(|i| first[..i].chars().count())
            .unwrap() as u16;
        let u = ui(191, 41);
        let v = View::new(&m, &u);
        let area = Rect::new(1, 1, 131, 8);
        assert_eq!(
            HamNowPanel.hit(area, crate::ui::panel::Bond::None, x + 1, 1, &v, false),
            Some(Target::Width(3000))
        );
        let x = first
            .find(" LSB ")
            .map(|i| first[..i].chars().count())
            .unwrap() as u16;
        assert_eq!(
            HamNowPanel.hit(area, crate::ui::panel::Bond::None, x + 1, 1, &v, false),
            Some(Target::Mode(Demodulation::Lsb))
        );
    }
}
