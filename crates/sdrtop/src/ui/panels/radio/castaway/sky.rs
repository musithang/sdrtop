// SPDX-License-Identifier: GPL-3.0-or-later
// Copyright (C) 2026 MusiThang <viktor.laszlo92@protonmail.com>

//! CASTAWAY: all the sky at once. The middle is straight up, the rim the
//! horizon, north at the top and east to the right, as on a map.
//!
//! **Every pass is a thread.** Bright where the satellite was heard, quieter
//! once that is two hours ago, for a whole day of them bright is a solid disc
//! with nothing to be seen in it; grey where it was up and nothing came, and dark where nobody has flown, which
//! says nothing of what is there. So what stands in the way is seen as the
//! ground it takes from the threads, and never drawn as a thing.
//!
//! **Before there is a place there is no sky**: where to look follows from
//! where one is. Until then the calls are drawn as they came, how far each
//! was off the channel against when, a satellite's a curve that falls as it
//! passes.

use std::collections::BTreeMap;
use std::sync::{Arc, Mutex};

use ratatui::{
    buffer::Buffer,
    layout::Rect,
    style::{Color, Style},
    Frame,
};

use super::{at, long, night, not_listening, now, Inks};
use crate::engine::view::castaway::{Night, Up};
use crate::geo::ellipsoid::Watcher;
use crate::geo::sphere::compass;
use crate::signal::castaway::sky::Trail;
use crate::state::castaway::Answer;
use crate::ui::panel::{Panel, PanelChrome};
use crate::ui::panels::radio::adsb::{centred, put, Taken};
use crate::ui::widgets::dots::{picture, Dots, Mark};

/// The threads are drawn once an answer and not once a frame: after two days
/// there are five hundred of them.
#[derive(Default)]
pub struct CastawaySkyPanel {
    drawn: Mutex<Option<Drawn>>,
}

/// The threads of an answer, and what they were drawn for.
struct Drawn {
    answer: Arc<Answer>,
    size: (u16, u16),
    grain: Option<(f64, f64)>,
    inks: [Color; 5],
    dots: Arc<Dots>,
}

impl CastawaySkyPanel {
    fn threads(
        &self,
        answer: &Arc<Answer>,
        area: Rect,
        grain: Option<(f64, f64)>,
        theme: &crate::Theme,
    ) -> Arc<Dots> {
        let size = (area.width, area.height);
        let inks = [
            theme.border_accent,
            theme.border_default,
            theme.border_dim,
            theme.map_grid,
            theme.label,
        ];
        let mut drawn = self.drawn.lock().unwrap_or_else(|e| e.into_inner());
        if let Some(d) = drawn.as_ref().filter(|d| {
            Arc::ptr_eq(&d.answer, answer) && (d.size, d.grain, d.inks) == (size, grain, inks)
        }) {
            return Arc::clone(&d.dots);
        }
        let dome = Dome::within(area);
        let mut dots = Dots::parted(area.width.into(), area.height.into()).fine(grain);
        if let Some(sky) = &answer.solution.sky {
            threads(&mut dots, dome, &sky.trails, answer.t, theme);
        }
        for (elevation, c) in [
            (0.0, theme.label),
            (30.0, theme.map_grid),
            (60.0, theme.map_grid),
        ] {
            let ring = (0..=180).map(|k| dome.xy(f64::from(k) * 2.0, elevation));
            dots.curve(ring, Some((1, 2)), P_GRID, c);
        }
        let dots = Arc::new(dots);
        *drawn = Some(Drawn {
            answer: Arc::clone(answer),
            size,
            grain,
            inks,
            dots: Arc::clone(&dots),
        });
        dots
    }
}

/// A satellite not heard for this long is up and silent.
const LATELY_S: f64 = 20.0;
/// The way flown lately is dotted.
const WAY_S: f64 = 300.0;
/// The least stretch of time the calls are drawn over.
const SPAN_S: f64 = 900.0;
/// A thread is bright for this long.
const BRIGHT_S: f64 = 7200.0;
/// And how far off the channel, either way.
const REACH_HZ: f64 = 42_000.0;
/// Listening for this long and hearing nothing is no accident: at this many
/// degrees north or south there is a satellite up all the time.
const SILENCE_S: f64 = 600.0;

const P_GRID: u8 = 2;
const P_MISSED: u8 = 1;
const P_BEFORE: u8 = 3;
const P_HEARD: u8 = 4;
const P_WAY: u8 = 5;
const P_MARK: u8 = 6;

impl Panel for CastawaySkyPanel {
    fn name(&self) -> &'static str {
        "castaway_sky"
    }

    fn reads_spectrum(&self) -> bool {
        false
    }

    fn min_size(&self) -> (u16, u16) {
        (40, 14)
    }

    fn column_width(&self, body: u16) -> Option<u16> {
        Some(if body >= super::WIDE {
            body - 95
        } else if body >= super::BESIDE {
            body - 48
        } else {
            body
        })
    }

    fn chrome(&self, state: &crate::ui::View<'_>) -> PanelChrome {
        let c = &state.castaway;
        let chrome = super::chrome("Castaway");
        match c.begun.zip(c.time(now())) {
            Some((begun, t)) => chrome.suffix(format!(
                " · {} since it knew nothing · {} calls",
                long(t - begun),
                thousands(c.calls)
            )),
            None => chrome.suffix(" · it knows nothing yet"),
        }
    }

    fn render(
        &self,
        f: &mut Frame,
        inner: Rect,
        state: &crate::ui::View<'_>,
        theme: &crate::Theme,
        _focused: bool,
    ) {
        if inner.width < 24 || inner.height < 8 {
            return;
        }
        let buf = f.buffer_mut();
        let inks = Inks::of(theme);
        let night = night(state);
        let alone = state.ui.screen_cols < super::BESIDE;
        // With nothing beside it the answers have its last row.
        let (sky, foot) = if alone {
            let foot = Rect::new(inner.x, inner.bottom() - 1, inner.width, 1);
            (
                Rect {
                    height: inner.height - 1,
                    ..inner
                },
                Some(foot),
            )
        } else {
            (inner, None)
        };
        if night.place.value().is_some() {
            dome(self, buf, sky, state, &night, theme);
        } else if state.castaway.calls > 0 {
            ladder(buf, sky, state, theme);
        } else {
            silence(buf, sky, state, &inks);
        }
        if let Some(foot) = foot {
            put(
                buf,
                foot,
                foot.x + 1,
                foot.y,
                &in_a_line(&night),
                inks.value,
            );
        }
        if let Some(why) = not_listening(state) {
            at(buf, inner, 1, 0, &why, inks.hi);
        }
    }
}

/// The place and the window in a line.
fn in_a_line(night: &Night) -> String {
    let Some(p) = night.place.value() else {
        return format!("Place: {}", night.place.absent().unwrap_or_default());
    };
    let place = super::place::said(p);
    match night.window.value() {
        Some(w) => format!("{place}  ·  window {}", super::window::said(w)),
        None => place,
    }
}

/// `41 234`.
pub(super) fn thousands(n: u64) -> String {
    let digits = n.to_string();
    let mut out = String::new();
    for (i, c) in digits.chars().enumerate() {
        if i > 0 && (digits.len() - i).is_multiple_of(3) {
            out.push(' ');
        }
        out.push(c);
    }
    out
}

/// Where a direction falls on the picture, in dots.
#[derive(Clone, Copy)]
pub(super) struct Dome {
    middle: (f64, f64),
    r: f64,
}

impl Dome {
    /// The largest in `area` with room for the ways round it.
    pub(super) fn within(area: Rect) -> Self {
        let (w, h) = (f64::from(area.width) * 2.0, f64::from(area.height) * 4.0);
        Self {
            middle: (w / 2.0, h / 2.0),
            r: (h / 2.0 - 5.0).min(w / 2.0 - 7.0),
        }
    }

    pub(super) fn xy(&self, bearing_deg: f64, elevation_deg: f64) -> (f64, f64) {
        let (s, c) = bearing_deg.to_radians().sin_cos();
        let out = (90.0 - elevation_deg) / 90.0 * self.r;
        (self.middle.0 + out * s, self.middle.1 - out * c)
    }
}

/// The threads: each trail in the runs it was heard in and was not. A run
/// takes the next one's first point too, so the thread is whole.
fn threads(dots: &mut Dots, dome: Dome, trails: &[Trail], t: f64, theme: &crate::Theme) {
    for trail in trails {
        let mut from = 0;
        while from < trail.points.len() {
            let heard = trail.points[from].heard;
            let run = trail.points[from..]
                .iter()
                .take_while(|p| p.heard == heard)
                .count();
            let to = (from + run + 1).min(trail.points.len());
            let points = trail.points[from..to]
                .iter()
                .map(|p| dome.xy(p.bearing_deg.into(), p.elevation_deg.into()));
            let (p, c) = match heard {
                false => (P_MISSED, theme.border_dim),
                true if t - trail.points[from].t < BRIGHT_S => (P_HEARD, theme.border_accent),
                true => (P_BEFORE, theme.border_default),
            };
            dots.curve(points, None, p, c);
            from += run;
        }
    }
}

fn dome(
    panel: &CastawaySkyPanel,
    buf: &mut Buffer,
    area: Rect,
    state: &crate::ui::View<'_>,
    night: &Night,
    theme: &crate::Theme,
) {
    let inks = Inks::of(theme);
    let Some(answer) = state.castaway.answer.as_ref() else {
        return;
    };
    let canvas = state.canvas();
    let t = state.castaway.time(now()).unwrap_or(0.0);
    let dome = Dome::within(area);
    let grain = canvas.and_then(|c| c.grain(area));
    let under = panel.threads(answer, area, grain, theme);
    let mut dots = Dots::parted(area.width.into(), area.height.into()).fine(grain);

    let mut taken = Taken::new(area);
    let cell = |(x, y): (f64, f64)| {
        (
            i32::from(area.x) + (x / 2.0).floor() as i32,
            i32::from(area.y) + (y / 4.0).floor() as i32,
        )
    };
    let up: &[Up] = night.overhead.value().map_or(&[], |v| v);
    let lately = |u: &Up| u.heard_ago_s < LATELY_S;
    let first = up.iter().find(|u| lately(u)).map(|u| u.satellite);
    let place = night.place.value().expect("asked before");
    let watcher = Watcher::new((place.latitude_deg, place.longitude_deg));
    let ink = |u: &Up| {
        if Some(u.satellite) == first {
            theme.value_hi
        } else if lately(u) {
            theme.border_focused
        } else {
            theme.label
        }
    };
    for u in up {
        let mark = if lately(u) {
            Mark::Diamond
        } else {
            Mark::Hollow
        };
        let here = dome.xy(u.bearing_deg, u.elevation_deg);
        if let Some(orbit) = answer.solution.orbits.get(&u.satellite) {
            let way = (0..=(WAY_S / 10.0) as usize)
                .map(|i| watcher.look(orbit.at(t - i as f64 * 10.0)))
                .take_while(|l| l.elevation_deg > 0.0)
                .map(|l| dome.xy(l.bearing_deg, l.elevation_deg));
            dots.curve(way, Some((1, 2)), P_WAY, ink(u));
        }
        dots.mark(here, mark, P_MARK, ink(u));
    }
    let window = night.window.value().and_then(|w| w.bearing_deg);
    if let Some(b) = window {
        dots.curve(
            [dome.xy(b, 0.0), dome.xy(b, -7.0)],
            None,
            P_MARK,
            theme.value_hi,
        );
    }
    let pictured = picture(&[&under, &dots], buf, area, canvas, |_| {});
    if !pictured {
        under.render(buf, area);
        dots.render(buf, area);
    }

    for (k, name) in ["N", "NE", "E", "SE", "S", "SW", "W", "NW"]
        .into_iter()
        .enumerate()
    {
        let (x, y) = cell(dome.xy(k as f64 * 45.0, -5.5));
        let x = x - i32::from(k >= 5) * (name.len() as i32 - 1);
        write(buf, area, &mut taken, (x, y), name, inks.strong);
    }
    for e in [30.0, 60.0] {
        let (x, y) = cell(dome.xy(0.0, e));
        write(
            buf,
            area,
            &mut taken,
            (x + 1, y),
            &format!("{e}°"),
            inks.quiet,
        );
    }
    if let Some(b) = window {
        let (x, y) = cell(dome.xy(b, -14.0));
        let text = format!("{b:.0}°");
        let left = (180.0..360.0).contains(&b);
        let x = if left {
            x - text.chars().count() as i32
        } else {
            x + 1
        };
        let y = y.min(i32::from(area.bottom()) - 1);
        write(buf, area, &mut taken, (x, y), &text, inks.hi);
    }
    legend(buf, area, &mut taken, theme);

    // Every mark before any name, so that no name covers one.
    for u in up {
        let (x, y) = cell(dome.xy(u.bearing_deg, u.elevation_deg));
        if !pictured && x >= 0 && y >= 0 {
            let ch = if lately(u) { "◆" } else { "◇" };
            put(
                buf,
                area,
                x as u16,
                y as u16,
                ch,
                Style::default().fg(ink(u)),
            );
        }
        taken.take(x, y, 1);
    }
    for u in up {
        let name = format!("SV {}", u.satellite);
        let info = if lately(u) {
            format!("{:.0}° {:.0} km", u.elevation_deg, u.range_km)
        } else {
            format!("{:.0}° not heard", u.elevation_deg)
        };
        let (x, y) = cell(dome.xy(u.bearing_deg, u.elevation_deg));
        let n = name.chars().count().max(info.chars().count());
        let right = x + 2;
        let left = x - 1 - n as i32;
        let place = [(right, y), (left, y), (right, y - 1), (left, y - 1)]
            .into_iter()
            .find(|&(x, y)| taken.free(x - 1, y, n + 2) && taken.free(x - 1, y + 1, n + 2));
        let Some((nx, ny)) = place else { continue };
        let quiet = if lately(u) { inks.value } else { inks.quiet };
        let pad = |s: &str| format!("{s:<n$}");
        write(
            buf,
            area,
            &mut taken,
            (nx, ny),
            &pad(&name),
            Style::default().fg(ink(u)),
        );
        write(buf, area, &mut taken, (nx, ny + 1), &pad(&info), quiet);
    }
    if let Some(canvas) = canvas.filter(|_| pictured) {
        canvas.labelled(buf, area);
    }
}

fn write(
    buf: &mut Buffer,
    area: Rect,
    taken: &mut Taken,
    (x, y): (i32, i32),
    text: &str,
    style: Style,
) {
    if x >= 0 && y >= 0 {
        put(buf, area, x as u16, y as u16, text, style);
        taken.take(x, y, text.chars().count());
    }
}

/// What the threads are, in the corners the dome leaves.
fn legend(buf: &mut Buffer, area: Rect, taken: &mut Taken, theme: &crate::Theme) {
    let quiet = Style::default().fg(theme.label);
    let (x, y) = (i32::from(area.x) + 1, i32::from(area.bottom()));
    for (row, c, text) in [
        (y - 3, theme.border_accent, "heard, last 2 h"),
        (y - 2, theme.border_default, "heard before"),
        (y - 1, theme.border_dim, "there, not heard"),
    ] {
        write(buf, area, taken, (x, row), "⠒⠒⠒", Style::default().fg(c));
        write(buf, area, taken, (x + 4, row), text, quiet);
    }
    let dark = "dark: nobody flew there";
    let x = i32::from(area.right()) - 1 - dark.len() as i32;
    if area.width >= 80 {
        write(buf, area, taken, (x, y - 1), dark, quiet);
    }
}

/// The calls' pitch by time, before there is a sky.
fn ladder(buf: &mut Buffer, area: Rect, state: &crate::ui::View<'_>, theme: &crate::Theme) {
    let inks = Inks::of(theme);
    let c = &state.castaway;
    let begun = c.begun.unwrap_or(0.0);
    let t = c.time(now()).unwrap_or(begun);
    let span = (t - begun).max(SPAN_S);
    let foot = [
        "Each mark is a call a satellite sends to everybody. How far it is off",
        "the channel says how fast it comes or goes, its bend how near it passes.",
    ];
    let told = area.width >= 76 && area.height >= 14;
    let plot = Rect {
        x: area.x + 5,
        y: area.y + 1,
        width: area.width.saturating_sub(7),
        height: area.height.saturating_sub(if told { 6 } else { 2 }),
    };
    let mut dots = Dots::parted(plot.width.into(), plot.height.into());
    let (w, h) = (dots.width() as f64, dots.height() as f64);
    let xy = |at: f64, hz: f64| {
        (
            (at - begun) / span * (w - 1.0),
            (h - 1.0) / 2.0 * (1.0 - hz / REACH_HZ),
        )
    };
    for khz in [-30, 0, 30] {
        let (_, y) = xy(begun, f64::from(khz) * 1e3);
        for x in (0..dots.width()).step_by(6) {
            dots.set(x as i64, y as i64, P_GRID, theme.map_grid);
        }
        let row = (y / 4.0) as u16;
        let label = if khz == 0 {
            "   0".to_string()
        } else {
            format!("{khz:+}k")
        };
        put(buf, area, area.x, plot.y + row, &label, inks.quiet);
    }
    // The satellite heard most has the first ink.
    let mut count: BTreeMap<u8, usize> = BTreeMap::new();
    for e in c.early.iter() {
        *count.entry(e.satellite).or_default() += 1;
    }
    let mut most: Vec<(u8, usize)> = count.into_iter().collect();
    most.sort_by_key(|(n, k)| (std::cmp::Reverse(*k), *n));
    let ink = |n: u8| match most.iter().position(|(m, _)| *m == n) {
        Some(0) => theme.value_hi,
        Some(1) => theme.border_accent,
        _ => theme.value,
    };
    let mut last: BTreeMap<u8, (f64, f64)> = BTreeMap::new();
    for e in c.early.iter() {
        let (x, y) = xy(e.t, e.offset_hz);
        dots.set(x as i64, y as i64, P_HEARD, ink(e.satellite));
        dots.set(x as i64, y as i64 + 1, P_HEARD, ink(e.satellite));
        last.insert(e.satellite, (x, y));
    }
    let (x, _) = xy(t, 0.0);
    dots.curve(
        [(x, 0.0), (x, h - 1.0)],
        Some((2, 2)),
        P_GRID,
        theme.value_hi,
    );
    dots.render(buf, plot);
    let mut taken = Taken::new(plot);
    for (n, _) in &most {
        let (x, y) = last[n];
        let name = format!("SV {n}");
        let x = i32::from(plot.x) + (x / 2.0) as i32 + 2;
        let y = i32::from(plot.y) + (y / 4.0) as i32;
        if taken.free(x, y, name.len() + 1) {
            write(
                buf,
                plot,
                &mut taken,
                (x, y),
                &name,
                Style::default().fg(ink(*n)),
            );
        }
    }
    // Minutes under it, a dozen at most.
    let step = [2, 5, 10, 30, 60, 120, 240, 720]
        .into_iter()
        .find(|m| span / 60.0 / f64::from(*m) <= 9.0)
        .unwrap_or(1440);
    for k in 0..=(span / 60.0) as i32 / step {
        let (x, _) = xy(begun + f64::from(k * step) * 60.0, 0.0);
        let text = if k == 0 {
            "0".into()
        } else {
            format!("{} min", k * step)
        };
        let x = plot.x + (x / 2.0) as u16;
        if x + text.len() as u16 <= area.right() {
            put(buf, area, x, plot.bottom(), &text, inks.quiet);
        }
    }
    if told {
        put(
            buf,
            area,
            area.x + 5,
            area.bottom() - 4,
            "There is no sky yet: where to look follows from where one is.",
            inks.value,
        );
        for (y, line) in (area.bottom() - 2..).zip(foot) {
            put(buf, area, area.x + 5, y, line, inks.quiet);
        }
    }
}

/// Nothing heard so far.
fn silence(buf: &mut Buffer, area: Rect, state: &crate::ui::View<'_>, inks: &Inks) {
    if not_listening(state).is_some() {
        centred(buf, area, &["No ring call heard yet."], inks.quiet);
        return;
    }
    let s = state.castaway.listened_s;
    let so_far = format!("Listening for Iridium's ring calls, {} so far.", short(s));
    let mut lines = vec![so_far.as_str(), "None heard yet."];
    if s >= SILENCE_S {
        lines.extend([
            "",
            "There is always a satellite up, so it is the aerial or its cable:",
            "this takes one made for 1626 MHz, with a view of the sky.",
            "Many GPS aerials filter it out.",
        ]);
    }
    centred(buf, area, &lines, inks.quiet);
}

use super::short;

/// The way a satellite is in words: `251° WSW`.
pub(super) fn way(bearing_deg: f64) -> String {
    format!("{:3.0}° {:<3}", bearing_deg, compass(bearing_deg))
}

#[cfg(test)]
mod tests {
    use super::super::sample;
    use super::*;
    use crate::state::SdrMetrics;
    use crate::ui::fixture::{draw, draw_buffer};

    const AREA: Rect = Rect {
        x: 0,
        y: 0,
        width: 94,
        height: 32,
    };

    #[test]
    fn north_is_up_and_east_is_right() {
        let d = Dome::within(AREA);
        let (n, e, s, w) = (
            d.xy(0.0, 0.0),
            d.xy(90.0, 0.0),
            d.xy(180.0, 0.0),
            d.xy(270.0, 0.0),
        );
        assert!(n.1 < s.1 && (n.0 - s.0).abs() < 1e-9);
        assert!(e.0 > w.0 && (e.1 - w.1).abs() < 1e-9);
        // Inside, with the ways' names round it.
        assert!(n.1 >= 4.0 && s.1 <= 124.0);
    }

    #[test]
    fn overhead_is_the_middle() {
        let d = Dome::within(AREA);
        assert_eq!(d.xy(123.0, 90.0), (94.0, 64.0));
    }

    /// Two passes over one another, one heard and one not: what was heard is
    /// what shows, whichever came later.
    #[test]
    fn heard_wins_a_cell_from_not_heard() {
        let pass = |heard| Trail {
            satellite: 1,
            pass: 1,
            points: (0..20)
                .map(|i| crate::signal::castaway::sky::Point {
                    t: f64::from(i) * 10.0,
                    bearing_deg: 90.0,
                    elevation_deg: i as f32 * 3.0,
                    heard,
                })
                .collect(),
        };
        let theme = crate::Theme::sdr();
        for order in [[true, false], [false, true]] {
            let mut dots = Dots::parted(94, 32);
            threads(
                &mut dots,
                Dome::within(AREA),
                &order.map(pass),
                200.0,
                &theme,
            );
            let mut buf = Buffer::empty(AREA);
            dots.render(&mut buf, AREA);
            let inks: Vec<_> = buf
                .content
                .iter()
                .filter(|c| c.symbol() != " ")
                .map(|c| c.fg)
                .collect();
            assert!(!inks.is_empty() && inks.iter().all(|c| *c == theme.border_accent));
        }
    }

    /// The made-up window looks south-west: that quarter is bright and the
    /// one behind it is not, and the names round the rim are where they are
    /// on a map.
    #[test]
    fn the_window_is_seen_in_the_threads() {
        let (m, _clock) = sample::after(3.0);
        let theme = crate::Theme::sdr();
        let buf = draw_buffer(CastawaySkyPanel::default(), 96, 34, &m);
        let bright = |xs: std::ops::Range<u16>, ys: std::ops::Range<u16>| {
            ys.flat_map(|y| xs.clone().map(move |x| (x, y)))
                .filter(|&p| buf[p].fg == theme.border_accent)
                .count()
        };
        let (sw, ne) = (bright(20..48, 18..31), bright(49..76, 3..16));
        assert!(sw > 3 * ne.max(1), "{sw} {ne}");
        let lines = draw(CastawaySkyPanel::default(), 96, 34, &m);
        assert!(
            lines[0].contains("3 h 00 min since it knew nothing"),
            "{}",
            lines[0]
        );
        assert!(lines.iter().any(|l| l.contains("dark: nobody flew there")));
        assert!(lines.iter().any(|l| l.contains('◆')));
    }

    /// Drawn once an answer, and again for the next one, another size or
    /// another theme.
    #[test]
    fn a_new_answer_is_drawn_anew() {
        let (m, _clock) = sample::after(2.0);
        let answer = m.castaway.answer.unwrap();
        let next = Arc::new(Answer::clone(&answer));
        let panel = CastawaySkyPanel::default();
        let theme = crate::Theme::sdr();
        let first = panel.threads(&answer, AREA, None, &theme);
        assert!(Arc::ptr_eq(
            &first,
            &panel.threads(&answer, AREA, None, &theme)
        ));
        let second = panel.threads(&next, AREA, None, &theme);
        assert!(!Arc::ptr_eq(&first, &second));
        let small = Rect { width: 60, ..AREA };
        let third = panel.threads(&next, small, None, &theme);
        assert!(!Arc::ptr_eq(&second, &third));
        let other = panel.threads(&next, small, None, &theme.steeled());
        assert!(!Arc::ptr_eq(&third, &other));
    }

    #[test]
    fn without_a_place_it_draws_the_calls_and_says_why() {
        let (m, _clock) = sample::after(0.08);
        let text = draw(CastawaySkyPanel::default(), 96, 34, &m).join("\n");
        assert!(text.contains("There is no sky yet"), "{text}");
        assert!(text.contains("+30k") && text.contains("SV "), "{text}");
    }

    #[test]
    fn an_hour_of_silence_says_so() {
        let mut m = SdrMetrics::fixture().streaming();
        m.castaway.readiness = crate::state::castaway::Readiness::Listening;
        m.castaway.listened_s = 60.0;
        let early = draw(CastawaySkyPanel::default(), 96, 34, &m).join("\n");
        assert!(early.contains("None heard yet.") && !early.contains("aerial"));
        m.castaway.listened_s = 3600.0;
        let late = draw(CastawaySkyPanel::default(), 96, 34, &m).join("\n");
        assert!(
            late.contains("1 h 00 min so far") && late.contains("1626 MHz"),
            "{late}"
        );
    }

    #[test]
    fn tuned_elsewhere_it_says_where() {
        let mut m = SdrMetrics::fixture().streaming();
        m.castaway.readiness = crate::state::castaway::Readiness::Beside {
            centre_hz: 100_000_000,
            rate_hz: 2.5e6,
        };
        let text = draw(CastawaySkyPanel::default(), 96, 34, &m).join("\n");
        assert!(text.contains("tuned to 100.000 MHz"), "{text}");
    }

    #[test]
    fn thousands_are_set_apart() {
        assert_eq!(thousands(7), "7");
        assert_eq!(thousands(41_234), "41 234");
        assert_eq!(thousands(1_000_000), "1 000 000");
    }
}
