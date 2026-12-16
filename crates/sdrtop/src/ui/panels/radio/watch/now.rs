// SPDX-License-Identifier: GPL-3.0-or-later
// Copyright (C) 2026 MusiThang <viktor.laszlo92@protonmail.com>

//! NOW: who is talking on the watched band.
//!
//! On PMR446 everybody says the channel, so the channel is the big number;
//! beside it the code the handhelds would show and the tone it is, how long
//! this over has run, the level over the channel's own noise, and what the
//! follower is doing. In the middle the channel's last two minutes, a bar
//! per column at its level, so a back and forth shows as two levels without
//! the screen claiming two people. On the right the screen's one decision,
//! FOLLOW or LOCK, the squelch, the volume, the sink and the radio's gain.

use ratatui::{
    layout::Rect,
    style::{Modifier, Style},
    Frame,
};

use super::{clock_of, grouped_mhz, mmss, ordinal, ranges, readings};
use crate::engine::view::watch::{CallReading, Code, Watch};
use crate::palette::{magnitude_to_color_themed, ColorDepth};
use crate::signal::listen::settings::SquelchSetting;
use crate::signal::watch::FollowMode;
use crate::ui::panel::{Bond, Panel, PanelChrome, Staleness, Tag, Target};
use crate::ui::panels::radio::listen::hero::{fit, radio_column, sink_line, slider};
use crate::ui::panels::radio::listen::put;
use crate::ui::widgets::bigdigits;

pub struct WatchNowPanel;

/// The screen width from which the five-row digits are drawn.
const WIDE_FROM: u16 = 160;
/// The inner width under which NOW draws nothing.
const NARROWEST: u16 = 60;
/// The screen height under which NOW says it all on one line, so the
/// sixteen channels below keep their rows.
const SHORT_UNDER: u16 = 32;
/// The screen height from which the five-row digits are drawn.
const TALL_FROM: u16 = 38;
/// The outer width under which the right block narrows to numbers and the
/// gain column goes.
const NARROW_UNDER: u16 = 120;
/// The level the bars run to, dB over the channel's noise.
const LEVEL_TOP_DB: f64 = 48.0;
/// The level the conversation's bars run to, dB.
const STRIP_TOP_DB: f64 = 40.0;
/// The conversation strip's span, seconds.
const STRIP_S: f64 = 120.0;
/// The squelch slider's top, dB, as the Listen screen's.
const SNR_TOP_DB: f64 = 60.0;
/// An eighth to eight eighths of a cell, filled from the bottom.
const BLOCKS: [char; 8] = ['▁', '▂', '▃', '▄', '▅', '▆', '▇', '█'];
/// The quiet screen's dash, in place of a channel number.
const DASH5: [&str; 5] = ["    ", "    ", "▀▀▀▀", "    ", "    "];
const DASH3: [&str; 3] = ["   ", "▀▀▀", "   "];

/// Where everything sits in the panel's inner area.
struct Face {
    rows: u16,
    narrow: bool,
    /// Where the right block begins.
    rb: u16,
    /// Where the text beside the number begins.
    tx: u16,
    chips: [(Rect, FollowMode); 2],
}

impl Face {
    fn of(area: Rect, number: Option<u8>) -> Self {
        let rows = if area.height >= 5 { 5 } else { 3 };
        // On one line the block is the chips alone: the narrow width.
        let narrow = area.width + 2 < NARROW_UNDER || area.height < 3;
        let rb = area.right().saturating_sub(if narrow { 24 } else { 52 });
        let tx = match number {
            Some(n) => {
                let digits = n.to_string().chars().count() as u16;
                let glyph = if rows == 5 {
                    bigdigits::GLYPH5_W
                } else {
                    bigdigits::GLYPH_W
                } as u16;
                let end = area.x + 4 + digits * (glyph + 1);
                (end + 3).max(area.x + 16)
            }
            None => area.x + 14,
        };
        let follow = Rect::new(rb, area.y, 8, 1);
        let lock = Rect::new(rb + 9, area.y, 6, 1);
        Self {
            rows,
            narrow,
            rb,
            tx,
            chips: [(follow, FollowMode::Follow), (lock, FollowMode::Lock)],
        }
    }
}

/// The channel the face is about: listened to and talking, or held for its
/// reply. None when the band is quiet for the listener.
fn live_channel(r: &Watch) -> Option<usize> {
    let l = *r.listened.value()?;
    let c = r.channels.get(l)?;
    (c.open || r.hold_left_s.is_some()).then_some(l)
}

/// A code as the face says it: `code 8` then `88.5 Hz`, or the tone alone.
fn code_words(code: &Code) -> (Option<String>, String) {
    (
        code.number.map(|n| format!("code {n}")),
        format!("{:.1} Hz", code.hz),
    )
}

/// The calls on channel `l`, newest first, as the view orders them.
fn calls_on(r: &Watch, l: usize) -> impl Iterator<Item = &CallReading> {
    r.calls.iter().filter(move |c| c.channel as usize == l + 1)
}

impl Panel for WatchNowPanel {
    fn name(&self) -> &'static str {
        "watch_now"
    }

    fn min_size(&self) -> (u16, u16) {
        (80, 5)
    }

    fn reads_spectrum(&self) -> bool {
        false
    }

    fn focus_key(&self) -> Option<char> {
        Some('n')
    }

    fn focus_bindings(&self) -> &'static [(&'static str, &'static str)] {
        &[
            ("Shift+F", "Follow"),
            ("L", "Lock"),
            ("← →", "Channel, locked"),
            ("G", "This group only"),
            ("+ -", "Volume"),
            ("0", "Mute"),
        ]
    }

    fn preferred_height(&self, width: u16, state: &crate::ui::View<'_>) -> u16 {
        // Zero is a screen of unknown height, read as tall.
        let rows = state.ui.screen_rows;
        let tall = |at: u16| rows == 0 || rows >= at;
        if !tall(SHORT_UNDER) {
            3
        } else if width >= WIDE_FROM && tall(TALL_FROM) {
            7
        } else {
            6
        }
    }

    fn chrome(&self, state: &crate::ui::View<'_>) -> PanelChrome {
        let chrome = PanelChrome::deck("_NOW")
            .stale_when(Staleness::NotStreaming)
            .tag_if(state.listen.muted, Tag::Muted);
        match state.watch.band {
            Some(b) => chrome.suffix(format!(
                " · {} · {} channels watched",
                b.title,
                b.channels().len()
            )),
            None => chrome,
        }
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
        let r = &g.readings;
        r.band.value()?;
        let live = live_channel(r);
        let face = Face::of(area, live.map(|l| l as u8 + 1));
        let at = ratatui::layout::Position { x: column, y: row };
        if let Some((_, mode)) = face.chips.iter().find(|(rect, _)| rect.contains(at)) {
            return Some(Target::Follow(*mode));
        }
        let l = live?;
        let code = r.channels[l].code.value()?;
        let (number, hz) = code_words(code);
        let width = number.as_ref().map_or(hz.len(), String::len) as u16;
        Rect::new(face.tx, area.y, width, 1)
            .contains(at)
            .then_some(Target::WatchCode)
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
        let g = readings(state);
        let r = &g.readings;
        let buf = f.buffer_mut();
        let Some(title) = r.band.value() else {
            let line = "No band is watched.";
            let x = area.x + area.width.saturating_sub(line.len() as u16) / 2;
            put(buf, area, x, area.y + area.height / 2, line, value);
            return;
        };
        // The right block alone is 52 columns: narrower, nothing fits.
        if area.width < NARROWEST || area.height == 0 {
            return;
        }
        let live = live_channel(r).filter(|_| !r.outside_window);
        if area.height < 3 {
            let face = Face::of(area, None);
            one_line(buf, area, &face, r, live, state, theme);
            right_block(buf, area, &face, r, state, theme);
            return;
        }
        let face = Face::of(area, live.map(|l| l as u8 + 1));
        let (rows, tx, y) = (face.rows, face.tx, area.y);
        // The text stops short of the right block.
        let edge = face.rb.saturating_sub(3);
        let fit_put = |buf: &mut ratatui::buffer::Buffer, x: u16, y: u16, s: &str, st: Style| {
            let room = edge.saturating_sub(x) as usize;
            put(buf, area, x, y, &fit(s, room), st)
        };
        let status_y = if rows == 5 { y + 4 } else { y + 3 };

        put(buf, area, area.x + 1, y, "ch", label);
        match live {
            Some(l) => {
                let c = &r.channels[l];
                let digits = c.number.to_string();
                let mut x = area.x + 4;
                for ch in digits.chars() {
                    let style = lead.add_modifier(Modifier::BOLD);
                    if rows == 5 {
                        for (i, line) in bigdigits::glyph5(ch).iter().enumerate() {
                            put(buf, area, x, y + i as u16, line, style);
                        }
                        x += bigdigits::GLYPH5_W as u16 + 1;
                    } else {
                        for (i, line) in bigdigits::glyph(ch).iter().enumerate() {
                            put(buf, area, x, y + i as u16, line, style);
                        }
                        x += bigdigits::GLYPH_W as u16 + 1;
                    }
                }
                // The code, and how long this over has run.
                let mut cx = match c.code.value() {
                    Some(code) => {
                        let (number, hz) = code_words(code);
                        match number {
                            Some(n) => {
                                let cx = put(buf, area, tx, y, &n, lead);
                                put(buf, area, cx + 2, y, &hz, value)
                            }
                            None => put(buf, area, tx, y, &hz, value),
                        }
                    }
                    None => put(buf, area, tx, y, "code —", label),
                };
                let call = calls_on(r, l).next();
                let over = call.and_then(|c| c.spans.last());
                if c.open {
                    let ran = over.map_or(0.0, |o| o.began_ago_s);
                    cx = put(buf, area, cx + 3, y, "talking ", label);
                    put(buf, area, cx, y, &mmss(ran), lead);
                } else if let Some(end) = over.and_then(|o| o.ended_ago_s) {
                    cx = put(buf, area, cx + 3, y, "quiet ", label);
                    put(buf, area, cx, y, &mmss(end), value);
                }
                // The level, as bars and the number: no "near" or "far",
                // which it is not.
                let bw: u16 = if face.narrow { 10 } else { 16 };
                let lx = put(buf, area, tx, y + 1, "level ", label);
                let snr = c.snr_db.value().copied();
                let lit = snr.map_or(0, |db| {
                    ((db / LEVEL_TOP_DB).clamp(0.0, 1.0) * bw as f64).round() as u16
                });
                let ok = Style::default().fg(theme.status_ok);
                let mut bx = lx;
                for k in 0..bw {
                    bx = put(
                        buf,
                        area,
                        bx,
                        y + 1,
                        if k < lit { "▮" } else { "▯" },
                        if k < lit { ok } else { dim },
                    );
                }
                let words = match snr {
                    Some(db) => format!("{db:+.0} dB"),
                    None => "—".to_string(),
                };
                let nx = put(buf, area, bx + 1, y + 1, &words, value);
                // Whole or not at all: cut short it would say less.
                let noise = "over the channel's noise";
                if !face.narrow && snr.is_some() && nx + 1 + noise.len() as u16 <= edge {
                    put(buf, area, nx + 1, y + 1, noise, dim);
                }
                put(
                    buf,
                    area,
                    tx,
                    y + 2,
                    &format!("{} MHz", grouped_mhz(c.hz)),
                    label,
                );
                if rows == 5 {
                    if let Some(call) = call {
                        let mut peaks: Vec<f64> = call
                            .spans
                            .iter()
                            .rev()
                            .take(2)
                            .map(|o| o.peak_db.round())
                            .collect();
                        peaks.dedup();
                        let at = match peaks.as_slice() {
                            [a, b] if (a - b).abs() >= 3.0 => {
                                format!("overs at {a:+.0} and {b:+.0} dB")
                            }
                            [a, ..] => format!("at {a:+.0} dB"),
                            [] => String::new(),
                        };
                        let line = format!(
                            "{} over since {}, {at}",
                            ordinal(call.overs),
                            clock_of(call.began_unix_ms)
                        );
                        fit_put(buf, tx, y + 3, &line, value);
                    }
                }
                if rows == 5 || area.height >= 4 {
                    status(buf, area, tx, status_y, edge, r, Some(l), theme);
                }
                // The channel's last two minutes.
                let sx = tx + if rows == 5 { 58 } else { 50 };
                let sw = face.rb.saturating_sub(4).saturating_sub(sx);
                if sw >= 20 {
                    strip(buf, area, Rect::new(sx, y, sw, rows), r, l, theme);
                }
            }
            None => {
                let dash: &[&str] = if rows == 5 { &DASH5 } else { &DASH3 };
                for (i, line) in dash.iter().enumerate() {
                    put(buf, area, area.x + 4, y + i as u16, line, dim);
                }
                if r.outside_window {
                    let freq = state.radio.frequency as f64 / 1e6;
                    fit_put(
                        buf,
                        tx,
                        y,
                        &format!(
                            "{title} is outside the radio's window ({freq:.3} MHz): press o to bring it back"
                        ),
                        Style::default().fg(theme.status_warn),
                    );
                    fit_put(
                        buf,
                        tx,
                        y + 1,
                        "every channel reads absent until the radio holds the band again",
                        label,
                    );
                } else {
                    quiet(buf, area, tx, edge, r, theme);
                    if rows == 5 {
                        let line = if r.lit_at_default {
                            format!(
                                "lit at {:+.0} dB over each channel's noise: the squelch gives no level",
                                r.open_db
                            )
                        } else {
                            format!(
                                "the squelch opens at {:+.0} dB over each channel's noise",
                                r.open_db
                            )
                        };
                        fit_put(buf, tx, y + 4, &line, dim);
                    }
                }
            }
        }
        right_block(buf, area, &face, r, state, theme);
    }
}

/// The face on one line, for a short screen: who is talking, their code,
/// how long, the level and the frequency; or how long it has been quiet.
fn one_line(
    buf: &mut ratatui::buffer::Buffer,
    area: Rect,
    face: &Face,
    r: &Watch,
    live: Option<usize>,
    state: &crate::ui::View<'_>,
    theme: &crate::Theme,
) {
    let label = Style::default().fg(theme.label);
    let value = Style::default().fg(theme.value);
    let lead = Style::default().fg(theme.value_hi);
    let edge = face.rb.saturating_sub(3);
    let y = area.y;
    let mut parts: Vec<(String, Style)> = Vec::new();
    if r.outside_window {
        parts.push((
            format!(
                "{} is outside the radio's window ({:.3} MHz): press o",
                r.band.value().map_or("the band", String::as_str),
                state.radio.frequency as f64 / 1e6
            ),
            Style::default().fg(theme.status_warn),
        ));
    } else if let Some(l) = live {
        let c = &r.channels[l];
        parts.push((
            format!("▶ ch {}", c.number),
            lead.add_modifier(Modifier::BOLD),
        ));
        if let Some(code) = c.code.value() {
            let (number, hz) = code_words(code);
            parts.push((number.map_or(hz.clone(), |n| format!("{n} · {hz}")), value));
        }
        if let Some(o) = calls_on(r, l).next().and_then(|c| c.spans.last()) {
            match o.ended_ago_s {
                None => parts.push((format!("talking {}", mmss(o.began_ago_s)), value)),
                Some(end) => parts.push((format!("quiet {}", mmss(end)), label)),
            }
        }
        if let Some(db) = c.snr_db.value() {
            parts.push((format!("{db:+.0} dB"), Style::default().fg(theme.status_ok)));
        }
        parts.push((format!("{} MHz", grouped_mhz(c.hz)), label));
    } else {
        let since = r
            .channels
            .iter()
            .filter_map(|c| c.last_heard_s.value().copied())
            .min_by(f64::total_cmp);
        parts.push((
            since.map_or("nothing heard yet".to_string(), |s| {
                format!("— quiet for {}", mmss(s))
            }),
            value,
        ));
        if let Some(c) = r.calls.first() {
            parts.push((format!("last ch {}", c.channel), label));
        }
    }
    let mut x = area.x + 1;
    for (text, style) in parts {
        let room = edge.saturating_sub(x) as usize;
        if text.chars().count() > room {
            break;
        }
        x = put(buf, area, x, y, &text, style) + 2;
    }
}

/// The quiet face: for how long, the last conversation, what is watched.
fn quiet(
    buf: &mut ratatui::buffer::Buffer,
    area: Rect,
    tx: u16,
    edge: u16,
    r: &Watch,
    theme: &crate::Theme,
) {
    let label = Style::default().fg(theme.label);
    let value = Style::default().fg(theme.value);
    let room = |x: u16| edge.saturating_sub(x) as usize;
    let y = area.y;
    let since = r
        .channels
        .iter()
        .filter_map(|c| c.last_heard_s.value().copied())
        .min_by(f64::total_cmp);
    let first = match since {
        Some(s) => format!("quiet for {}", mmss(s)),
        None => "nothing heard yet".to_string(),
    };
    put(buf, area, tx, y, &fit(&first, room(tx)), value);
    if let Some(c) = r.calls.first() {
        let code = match c.code.value() {
            Some(code) => match code.number {
                Some(n) => format!("code {n}"),
                None => format!("{:.1} Hz", code.hz),
            },
            None => "—".to_string(),
        };
        let line = format!(
            "last: ch {} · {code} · {} · {} over{}",
            c.channel,
            clock_of(c.began_unix_ms),
            c.overs,
            if c.overs == 1 { "" } else { "s" }
        );
        put(buf, area, tx, y + 1, &fit(&line, room(tx)), label);
    }
    let skipped: Vec<u8> = r
        .channels
        .iter()
        .filter(|c| c.skipped)
        .map(|c| c.number)
        .collect();
    let line = match (r.follow, r.listened.value()) {
        (FollowMode::Lock, Some(l)) => format!("locked on ch {}", l + 1),
        (FollowMode::Lock, None) => "locked".to_string(),
        (FollowMode::Follow, _) if skipped.is_empty() => "following every channel".to_string(),
        (FollowMode::Follow, _) => {
            format!("following every channel but {} (skipped)", ranges(&skipped))
        }
    };
    put(buf, area, tx, y + 2, &fit(&line, room(tx)), label);
}

/// What the follower is doing, on one line.
#[allow(clippy::too_many_arguments)]
fn status(
    buf: &mut ratatui::buffer::Buffer,
    area: Rect,
    x: u16,
    y: u16,
    edge: u16,
    r: &Watch,
    l: Option<usize>,
    theme: &crate::Theme,
) {
    let label = Style::default().fg(theme.label);
    let lead = Style::default().fg(theme.value_hi);
    let dim = Style::default().fg(theme.stale);
    let warn = Style::default().fg(theme.status_warn);
    let number = l.map_or(0, |l| l + 1);
    let mut parts: Vec<(String, Style)> = Vec::new();
    if let (Some(left), FollowMode::Follow) = (r.hold_left_s, r.follow) {
        parts.push((
            format!("holding ch {number} for the reply, {:.0} s", left.ceil()),
            lead,
        ));
    } else {
        match r.follow {
            FollowMode::Lock => {
                parts.push((format!("locked on ch {number}"), lead));
                if let Some(missed) = meanwhile(r, l) {
                    parts.push((format!(" · {missed}"), warn));
                }
            }
            FollowMode::Follow => {
                parts.push(("following".to_string(), label));
                let skipped: Vec<u8> = r
                    .channels
                    .iter()
                    .filter(|c| c.skipped)
                    .map(|c| c.number)
                    .collect();
                if !skipped.is_empty() {
                    parts.push((format!(" · skipping {}", ranges(&skipped)), dim));
                }
            }
        }
    }
    if r.lit_at_default {
        parts.push((format!(" · lit at {:+.0} dB", r.open_db), dim));
    }
    let mut cx = x;
    for (text, style) in parts {
        let room = edge.saturating_sub(cx) as usize;
        if text.chars().count() > room {
            break;
        }
        cx = put(buf, area, cx, y, &text, style);
    }
}

/// What talked unheard while the listener was locked on its channel: the
/// longest conversation elsewhere that overlapped the listened channel's
/// present one.
fn meanwhile(r: &Watch, l: Option<usize>) -> Option<String> {
    let l = l?;
    let mine = calls_on(r, l).next()?;
    let began_ago = mine.spans.first()?.began_ago_s;
    let missed: Vec<&CallReading> = r
        .calls
        .iter()
        .filter(|c| c.channel as usize != l + 1 && !c.heard)
        .filter(|c| {
            c.spans
                .last()
                .is_some_and(|o| o.ended_ago_s.is_none_or(|e| e < began_ago))
        })
        .collect();
    let longest = missed
        .iter()
        .max_by(|a, b| a.length_s.total_cmp(&b.length_s))?;
    let more = missed.len() - 1;
    Some(format!(
        "ch {} talked {} meanwhile{}",
        longest.channel,
        mmss(longest.length_s),
        if more > 0 {
            format!(", and {more} more")
        } else {
            String::new()
        }
    ))
}

/// The listened channel's last two minutes: a column per slice of time, as
/// high and as warm as the strongest over in it.
fn strip(
    buf: &mut ratatui::buffer::Buffer,
    area: Rect,
    at: Rect,
    r: &Watch,
    l: usize,
    theme: &crate::Theme,
) {
    let label = Style::default().fg(theme.label);
    put(
        buf,
        area,
        at.x,
        at.y,
        &format!("ch {}, the last 2 min", l + 1),
        label,
    );
    put(buf, area, at.right().saturating_sub(3), at.y, "now", label);
    let h = at.height.saturating_sub(1) as usize;
    let w = at.width as usize;
    let per = STRIP_S / w as f64;
    let depth = ColorDepth::detect();
    for k in 0..w {
        let newer = (w - 1 - k) as f64 * per;
        let older = newer + per;
        let lv = calls_on(r, l)
            .flat_map(|c| c.spans.iter())
            .filter(|o| o.began_ago_s >= newer && o.ended_ago_s.unwrap_or(0.0) <= older)
            .map(|o| o.peak_db)
            .fold(0.0f64, f64::max);
        let eighths = (lv / STRIP_TOP_DB * h as f64 * 8.0) as usize;
        let x = at.x + k as u16;
        for row in 0..h {
            let ry = at.bottom() - 1 - row as u16;
            let part = eighths.saturating_sub(row * 8).min(8);
            if part > 0 {
                let glyph = BLOCKS[part - 1].to_string();
                let colour =
                    magnitude_to_color_themed(lv as f32, 0.0, STRIP_TOP_DB as f32, depth, theme);
                put(buf, area, x, ry, &glyph, Style::default().fg(colour));
            } else if row == 0 {
                put(buf, area, x, ry, "▁", Style::default().fg(theme.border_dim));
            }
        }
    }
}

/// The right block: FOLLOW or LOCK, the squelch, the volume, the sink, and
/// beside them on a wide screen the radio's gain.
fn right_block(
    buf: &mut ratatui::buffer::Buffer,
    area: Rect,
    face: &Face,
    r: &Watch,
    state: &crate::ui::View<'_>,
    theme: &crate::Theme,
) {
    let label = Style::default().fg(theme.label);
    let value = Style::default().fg(theme.value);
    let lead = Style::default().fg(theme.value_hi);
    let dim = Style::default().fg(theme.stale);
    let rb = face.rb;
    let y = area.y;
    for row in 0..area.height {
        put(buf, area, rb - 2, y + row, "│", dim);
    }
    let short = area.height < 3;
    for (rect, mode) in &face.chips {
        let name = match mode {
            FollowMode::Follow => " FOLLOW ",
            FollowMode::Lock => " LOCK ",
        };
        let style = if *mode == r.follow {
            lead.add_modifier(Modifier::REVERSED | Modifier::BOLD)
        } else {
            label
        };
        put(buf, area, rect.x, rect.y, name, style);
    }
    // Shift: a bare `f` is the frequency entry.
    put(buf, area, face.chips[1].0.right() + 1, y, "⇧F L", dim);
    if short {
        return;
    }
    let listen = crate::engine::view::listen::listen(state, crate::engine::view::Clock::now());
    let l = &listen.readings;
    let sx = put(buf, area, rb, y + 1, "SQL ", label);
    let setting: SquelchSetting = state.listen.squelch.into();
    let (frac, words) = match setting {
        SquelchSetting::Off => (0.0, "off".to_string()),
        SquelchSetting::Snr { db } => (db / SNR_TOP_DB, format!("{db:+.0} dB")),
        SquelchSetting::Tone { hz } => (0.0, format!("tone {hz:.1} Hz")),
    };
    if face.narrow {
        put(buf, area, sx, y + 1, &words, value);
    } else {
        let sx = slider(buf, area, sx, y + 1, frac, value, theme);
        put(buf, area, sx + 1, y + 1, &words, value);
    }
    let vx = put(buf, area, rb, y + 2, "VOL ", label);
    if l.muted {
        put(
            buf,
            area,
            vx,
            y + 2,
            "muted",
            Style::default().fg(theme.status_warn),
        );
    } else if face.narrow {
        put(
            buf,
            area,
            vx,
            y + 2,
            &format!("{:.0}%", l.volume * 100.0),
            value,
        );
    } else {
        let vx = slider(buf, area, vx, y + 2, l.volume as f64, value, theme);
        put(
            buf,
            area,
            vx + 1,
            y + 2,
            &format!("{:.0}%", l.volume * 100.0),
            value,
        );
    }
    let (to, style) = match l.sinks.iter().find(|s| s.sink == "speakers") {
        // Why there is no sound, in its first words: the block is narrow.
        Some(s) if s.playing_on.absent().is_some() => {
            let why = s.playing_on.absent().unwrap_or_default();
            let first = why.split(':').next().unwrap_or(why);
            (
                first
                    .strip_prefix("this build has ")
                    .unwrap_or(first)
                    .to_string(),
                Style::default().fg(theme.status_warn),
            )
        }
        _ => sink_line(l, face.narrow, theme),
    };
    put(
        buf,
        area,
        rb,
        y + 3,
        &fit(&format!("→ {to}"), if face.narrow { 22 } else { 25 }),
        style,
    );
    if !face.narrow {
        let x2 = rb + 27;
        for row in 0..area.height {
            put(buf, area, x2 - 2, y + row, "│", dim);
        }
        let column = Rect::new(area.x, area.y, area.width, area.height.min(4));
        radio_column(buf, column, x2, state, theme);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::signal::watch::FollowMode;
    use crate::ui::fixture::draw;
    use crate::ui::panels::radio::watch::sample::{traffic, watching, watching_with, Tx};
    use crate::ui::widgets::bigdigits;

    fn text(lines: &[String]) -> String {
        lines.join("\n")
    }

    #[test]
    fn any_size_draws_without_a_panic() {
        let m = crate::ui::panels::radio::watch::sample::watching();
        for w in [1u16, 10, 40, 60, 100, 191] {
            for h in 1..10 {
                crate::ui::fixture::draw(WatchNowPanel, w, h, &m);
            }
        }
    }

    #[test]
    fn the_channel_is_the_big_number() {
        let wide = draw(WatchNowPanel, 191, 7, &watching());
        assert!(wide[1].contains("ch"), "{}", text(&wide));
        let five = bigdigits::glyph5('3');
        for (i, row) in five.iter().enumerate() {
            assert!(wide[1 + i].contains(row), "{}", text(&wide));
        }
        let narrow = draw(WatchNowPanel, 152, 6, &watching());
        let three = bigdigits::glyph('3');
        for (i, row) in three.iter().enumerate() {
            assert!(narrow[1 + i].contains(row), "{}", text(&narrow));
        }
        assert!(
            wide[0].contains("NOW╶ · PMR446 · 16 channels watched"),
            "{}",
            wide[0]
        );
    }

    #[test]
    fn it_says_the_code_with_its_number() {
        let t = text(&draw(WatchNowPanel, 191, 7, &watching()));
        assert!(t.contains("code 8"), "{t}");
        assert!(t.contains("88.5 Hz"), "{t}");
        assert!(t.contains("talking 0:1"), "{t}");
        assert!(t.contains("+31 dB over the channel's noise"), "{t}");
        assert!(t.contains("446.031 25 MHz"), "{t}");
    }

    #[test]
    fn a_back_and_forth_shows_two_levels_in_the_last_two_minutes() {
        let lines = draw(WatchNowPanel, 191, 7, &watching());
        let t = text(&lines);
        assert!(t.contains("ch 3, the last 2 min"), "{t}");
        let x = lines[1].find("ch 3, the last 2 min").unwrap();
        let strip = |row: &str| -> usize {
            row.chars()
                .skip(lines[1][..x].chars().count())
                .take(40)
                .filter(|c| "▁▂▃▄▅▆▇█".contains(*c) && *c != '▁')
                .count()
        };
        let top = strip(&lines[2]);
        let bottom = strip(&lines[5]);
        assert!(
            bottom > 0 && top < bottom,
            "top {top}, bottom {bottom}\n{t}"
        );
    }

    fn without_live() -> Vec<Tx> {
        traffic().into_iter().filter(|x| x.dur.is_some()).collect()
    }

    #[test]
    fn quiet_it_says_for_how_long_and_the_last_call() {
        let t = text(&draw(
            WatchNowPanel,
            191,
            7,
            &watching_with(&without_live(), 2),
        ));
        assert!(t.contains("quiet for 0:2"), "{t}");
        assert!(t.contains("last: ch 3 · code 8 ·"), "{t}");
        assert!(t.contains("5 overs"), "{t}");
        assert!(
            t.contains("following every channel but 16 (skipped)"),
            "{t}"
        );
        assert!(
            t.contains("the squelch opens at +12 dB over each channel's noise"),
            "{t}"
        );
    }

    #[test]
    fn locked_it_says_what_was_missed_meanwhile() {
        let mut m = watching();
        m.watch.follow = FollowMode::Lock;
        let t = text(&draw(WatchNowPanel, 191, 7, &m));
        assert!(t.contains("locked on ch 3"), "{t}");
        assert!(t.contains("ch 7 talked 0:23 meanwhile"), "{t}");
    }

    #[test]
    fn off_the_band_it_says_how_to_bring_it_back() {
        let mut m = watching();
        m.radio.frequency = 433_920_000;
        if let Some((_, l)) = m.watch.levels.as_mut() {
            l.channels = vec![None; 16];
        }
        let t = text(&draw(WatchNowPanel, 191, 7, &m));
        assert!(
            t.contains(
                "PMR446 is outside the radio's window (433.920 MHz): press o to bring it back"
            ),
            "{t}"
        );
    }

    #[test]
    fn after_an_over_it_holds_for_the_reply() {
        let mut tx = without_live();
        tx.push(Tx {
            ch: 2,
            tone: Some(88.5),
            ago: 4.0,
            dur: Some(3.0),
            db: 30.0,
            heard: true,
        });
        let mut m = watching_with(&tx, 2);
        m.watch.hold_left_s = Some(4.0);
        let t = text(&draw(WatchNowPanel, 191, 7, &m));
        assert!(t.contains("holding ch 3 for the reply, 4 s"), "{t}");
    }

    #[test]
    fn a_silent_build_still_follows_and_says_so() {
        let mut m = watching();
        m.listen.sinks.insert(
            "speakers".into(),
            Err("this build has no local sound: it was built without the audio feature".into()),
        );
        let t = text(&draw(WatchNowPanel, 191, 7, &m));
        assert!(t.contains("following"), "{t}");
        assert!(t.contains("no local sound"), "{t}");
    }

    #[test]
    fn with_the_squelch_off_it_says_where_the_board_lights() {
        let mut m = watching_with(&without_live(), 2);
        m.listen.squelch = crate::signal::listen::SquelchKind::Off;
        m.watch.lit_at_default = true;
        let t = text(&draw(WatchNowPanel, 191, 7, &m));
        assert!(t.contains("lit at +12 dB"), "{t}");
    }

    #[test]
    fn a_short_screen_says_it_on_one_line_and_keeps_the_chips() {
        let m = watching();
        let mut view = crate::ui::View::of(&m);
        view.ui.to_mut().screen_rows = 30;
        assert_eq!(WatchNowPanel.preferred_height(100, &view), 3);
        view.ui.to_mut().screen_rows = 41;
        assert_eq!(WatchNowPanel.preferred_height(191, &view), 7);
        view.ui.to_mut().screen_rows = 32;
        assert_eq!(WatchNowPanel.preferred_height(191, &view), 6);
        let lines = draw(WatchNowPanel, 100, 3, &m);
        let t = text(&lines);
        assert!(lines[1].contains("▶ ch 3"), "{t}");
        assert!(lines[1].contains("code 8"), "{t}");
        assert!(lines[1].contains("+31 dB"), "{t}");
        assert!(
            lines[1].contains(" FOLLOW ") && lines[1].contains(" LOCK "),
            "{t}"
        );
        let quiet = text(&draw(
            WatchNowPanel,
            100,
            3,
            &watching_with(&without_live(), 2),
        ));
        assert!(quiet.contains("quiet for 0:2"), "{quiet}");
    }

    #[test]
    fn the_right_block_is_ruled_off_the_whole_height_and_names_shift_f() {
        let lines = draw(WatchNowPanel, 191, 7, &watching());
        let col = lines[1][..lines[1].find(" FOLLOW ").unwrap()]
            .chars()
            .count()
            - 2;
        for (i, row) in lines[1..6].iter().enumerate() {
            assert_eq!(row.chars().nth(col), Some('│'), "row {i}\n{}", text(&lines));
        }
        assert!(lines[1].contains("⇧F L"), "{}", lines[1]);
        // At the narrowest wide face the text stops short of the rule.
        let tight = draw(WatchNowPanel, 120, 7, &watching());
        let col = tight[1][..tight[1].find(" FOLLOW ").unwrap()]
            .chars()
            .count()
            - 2;
        for row in &tight[1..6] {
            let around: String = row.chars().skip(col - 1).take(3).collect();
            assert!(
                around.starts_with(' ') && around.chars().nth(1) == Some('│'),
                "{around:?}\n{}",
                text(&tight)
            );
        }
        let one = draw(WatchNowPanel, 100, 3, &watching());
        assert!(one[1].contains("⇧F L"), "{}", one[1]);
    }

    #[test]
    fn on_one_line_the_chips_sit_at_the_right_edge() {
        let lines = draw(WatchNowPanel, 130, 3, &watching());
        let row = &lines[1];
        let at = row[..row.find(" FOLLOW ").unwrap()].chars().count();
        assert!(at >= 130 - 26, "chips at {at}\n{row}");
    }

    #[test]
    fn follow_and_lock_are_chips_that_click() {
        let m = watching();
        let lines = draw(WatchNowPanel, 191, 7, &m);
        let row = &lines[1];
        let col = |s: &str| row[..row.find(s).unwrap()].chars().count() as u16;
        let view = crate::ui::View::of(&m);
        let inner = Rect::new(1, 1, 189, 5);
        let hit = |x: u16| WatchNowPanel.hit(inner, Bond::None, x + 1, 1, &view, false);
        assert_eq!(
            hit(col(" FOLLOW ")),
            Some(Target::Follow(FollowMode::Follow))
        );
        assert_eq!(hit(col(" LOCK ")), Some(Target::Follow(FollowMode::Lock)));
        let code = lines[1].find("code 8").unwrap();
        assert_eq!(
            hit(lines[1][..code].chars().count() as u16),
            Some(Target::WatchCode)
        );
    }
}
