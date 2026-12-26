// SPDX-License-Identifier: GPL-3.0-or-later
// Copyright (C) 2026 MusiThang <viktor.laszlo92@protonmail.com>

//! AROUND YOU: north up, the station in the middle, the transmitter each
//! channel likely is where NOAA's list puts it, and a dot for every other one
//! listed.
//!
//! **The glow is a level, not a reach.** Round each transmitter its channel's
//! measured level burns in the waterfall's own colours, larger when stronger,
//! and the foot says so: how far a station carries is not something one
//! receiver can measure. A channel in the noise has no glow.
//!
//! The station's own position is on no line of it, so a picture of the screen
//! can be shown to anyone who does not know the towns.

use ratatui::{
    buffer::Buffer,
    layout::Rect,
    style::{Modifier, Style},
    Frame,
};

use super::{heat, readings, MAP_FROM, TOP_DB};
use crate::engine::view::noaa::Noaa;
use crate::palette::ColorDepth;
use crate::ui::panel::{Bond, Panel, PanelChrome, Staleness, Target};
use crate::ui::panels::radio::adsb::map::{ring_step, Map};
use crate::ui::panels::radio::adsb::{centred, Taken};
use crate::ui::panels::radio::listen::hero::fit;
use crate::ui::panels::radio::listen::put;
use crate::ui::picture::{Ink, STEPS};
use crate::ui::widgets::dots::{picture, Dots, Mark};

pub struct NoaaMapPanel;

/// The panel's columns, its frame in them.
const WIDTH: u16 = 53;
/// The foot's rows.
const FOOT: u16 = 2;
/// The glow's radius in dots: at no level, and for each dB over it, on a map
/// this many rows tall. A lower one has smaller glows, or they run together.
const GLOW_ROWS: f64 = 20.0;
const GLOW: (f64, f64) = (4.0, 0.28);
/// The dots' ranks: a line over a dot over a ring.
const P_LISTED: u8 = 2;
const P_LINE: u8 = 3;
const P_MARK: u8 = 4;
const DASH: (usize, usize) = (2, 2);

/// A place `km` off at `bearing_deg`, km east and north.
fn east_north(km: f64, bearing_deg: f64) -> (f64, f64) {
    let b = bearing_deg.to_radians();
    (km * b.sin(), km * b.cos())
}

/// How far the map reaches: as chosen, or so that every likely transmitter
/// is on it with room for its name.
fn range_km(r: &Noaa, chosen: u32) -> f64 {
    if chosen > 0 {
        return f64::from(chosen);
    }
    let far = r
        .channels
        .iter()
        .filter_map(|c| c.likely.value().map(|l| l.km))
        .fold(0.0, f64::max);
    ((far * 1.1 / 25.0).ceil() * 25.0).max(50.0)
}

/// A channel's transmitter on the map: its mark's cell, and its name's.
struct Place {
    index: usize,
    at: (i32, i32),
    /// Where the name begins, and the name; None when there was no room.
    name: Option<(i32, i32, String)>,
}

/// Where the seven stand, the names set so that none lies on another or on a
/// mark: the channel listened to first, then the stronger ones. A name with
/// no room gives way to its number alone.
fn places(map: &Map, field: Rect, r: &Noaa) -> Vec<Place> {
    let listened = r.listened.value().map(|&n| usize::from(n) - 1);
    let mut taken = Taken::new(field);
    let (hx, hy) = map.cell((0.0, 0.0));
    taken.take(hx, hy, 1);
    let mut out: Vec<Place> = r
        .channels
        .iter()
        .enumerate()
        .filter_map(|(index, c)| {
            let l = c.likely.value()?;
            let at = map.cell(east_north(l.km, l.bearing_deg));
            map.inside(at.0, at.1).then_some(Place {
                index,
                at,
                name: None,
            })
        })
        .collect();
    for p in &out {
        taken.take(p.at.0, p.at.1, 1);
    }
    let level = |i: usize| r.channels[i].level_db.value().copied().unwrap_or(-99.0);
    out.sort_by(|a, b| {
        let first = |p: &Place| listened != Some(p.index);
        first(a)
            .cmp(&first(b))
            .then(level(b.index).total_cmp(&level(a.index)))
    });
    for p in &mut out {
        let c = &r.channels[p.index];
        let site = c.likely.value().map_or("", |l| l.site);
        let (x, y) = p.at;
        p.name = [format!("{} {site}", c.number), c.number.to_string()]
            .into_iter()
            .find_map(|words| {
                let w = words.chars().count() as i32;
                [
                    (x + 2, y),
                    (x - 1 - w, y),
                    (x - w / 2, y - 1),
                    (x - w / 2, y + 1),
                    (x + 1, y - 1),
                    (x + 1, y + 1),
                    (x - w, y - 1),
                    (x - w, y + 1),
                ]
                .into_iter()
                // A cell of air at each end, or two names read as one.
                .find(|&(sx, sy)| {
                    map.inside(sx, sy)
                        && taken.free(sx, sy, w as usize)
                        && !hit_beside(&taken, field, sx - 1, sy)
                        && !hit_beside(&taken, field, sx + w, sy)
                        || (sx, sy) == (x + 2, y) && taken.free(sx, sy, w as usize + 1)
                })
                .map(|(sx, sy)| (sx, sy, words))
            });
        if let Some((sx, sy, words)) = &p.name {
            taken.take(*sx, *sy, words.chars().count());
        }
    }
    out
}

/// Whether the cell is on the map and written already.
fn hit_beside(taken: &Taken, field: Rect, x: i32, y: i32) -> bool {
    x >= field.left() as i32 && x < field.right() as i32 && !taken.free(x, y, 1)
}

/// The rows the map has, over its foot.
fn field(inner: Rect) -> Rect {
    Rect {
        height: inner.height.saturating_sub(FOOT),
        ..inner
    }
}

fn drawable(inner: Rect) -> bool {
    inner.width >= 24 && inner.height >= FOOT + 6
}

/// A channel's level on the map: where, in dots, how strong, and how far it
/// glows in dots.
struct Lamp {
    at: (f64, f64),
    db: f64,
    radius: f64,
}

/// How much less a glow is at its rim than in its middle.
const RIM: f64 = 0.8;

fn lights(field: Rect, map: &Map, r: &Noaa) -> Vec<Lamp> {
    let scale = (f64::from(field.height) / GLOW_ROWS).clamp(0.4, 1.0);
    r.channels
        .iter()
        .filter_map(|c| {
            let l = c.likely.value()?;
            let db = c.level_db.value().copied().filter(|&db| db > 0.0)?;
            let db = db.min(f64::from(TOP_DB));
            Some(Lamp {
                at: map.dot(east_north(l.km, l.bearing_deg)),
                db,
                radius: scale * (GLOW.0 + GLOW.1 * db),
            })
        })
        .collect()
}

/// The glow as discs, the weaker first, so that where two meet the stronger
/// is seen.
fn glow_in_pixels(ink: &mut dyn Ink, lights: &[Lamp], grain: (f64, f64), theme: &crate::Theme) {
    let top = f64::from(TOP_DB);
    for step in 0..STEPS {
        let db = top * step as f64 / STEPS as f64;
        let colour = heat(db as f32, theme, ColorDepth::TrueColor);
        for l in lights {
            // Out to where it has fallen to this.
            let share = (1.0 - db / l.db) / RIM;
            if share > 0.0 {
                let reach = l.radius * share.min(1.0).sqrt();
                // As far across as up, in pixels.
                ink.disc(l.at, (reach * grain.1 / grain.0, reach), colour);
            }
        }
    }
}

/// The levels' glow, two to a cell: the strongest where they meet.
fn glow(buf: &mut Buffer, field: Rect, lights: &[Lamp], theme: &crate::Theme) {
    let depth = ColorDepth::detect();
    let at = |x: u16, half: u16| {
        let (dx, dy) = (f64::from(x) * 2.0 + 1.0, f64::from(half) * 2.0 + 1.0);
        lights
            .iter()
            .filter_map(|l| {
                let d = (dx - l.at.0).hypot(dy - l.at.1) / l.radius;
                (d < 1.0).then_some(l.db * (1.0 - RIM * d * d))
            })
            .reduce(f64::max)
            .map(|db| heat(db as f32, theme, depth))
    };
    for y in 0..field.height {
        for x in 0..field.width {
            let (sym, style) = match (at(x, 2 * y), at(x, 2 * y + 1)) {
                (Some(a), Some(b)) => ("▀", Style::default().fg(a).bg(b)),
                (Some(a), None) => ("▀", Style::default().fg(a)),
                (None, Some(b)) => ("▄", Style::default().fg(b)),
                (None, None) => continue,
            };
            put(buf, field, field.x + x, field.y + y, sym, style);
        }
    }
}

/// Words over whatever is there, on the terminal's own ground, so they read
/// on the glow too.
fn over(buf: &mut Buffer, field: Rect, (x, y): (i32, i32), words: &str, style: Style) {
    for k in 0..words.chars().count() as i32 {
        if x + k >= field.left() as i32 && x + k < field.right() as i32 {
            buf[((x + k) as u16, y as u16)].reset();
        }
    }
    put(buf, field, x as u16, y as u16, words, style);
}

impl Panel for NoaaMapPanel {
    fn name(&self) -> &'static str {
        "noaa_map"
    }

    fn min_size(&self) -> (u16, u16) {
        (30, 10)
    }

    fn reads_spectrum(&self) -> bool {
        false
    }

    fn column_width(&self, body: u16) -> Option<u16> {
        Some(if body >= MAP_FROM { WIDTH } else { 0 })
    }

    fn takes_mouse(&self) -> bool {
        true
    }

    fn chrome(&self, state: &crate::ui::View<'_>) -> PanelChrome {
        let chrome = PanelChrome::deck("AROUND YOU").stale_when(Staleness::NotStreaming);
        if state.home.position().is_none() {
            return chrome;
        }
        let r = readings(state).readings;
        let km = range_km(&r, state.ui.noaa_range_km);
        let beyond = r
            .channels
            .iter()
            .filter(|c| c.likely.value().is_some_and(|l| l.km > km))
            .count();
        chrome.suffix(if beyond > 0 {
            format!(" · {km:.0} km to the edge · {beyond} beyond it")
        } else {
            format!(" · north up · {km:.0} km to the edge")
        })
    }

    fn hit(
        &self,
        inner: Rect,
        _bond: Bond,
        column: u16,
        row: u16,
        state: &crate::ui::View<'_>,
        _focused: bool,
    ) -> Option<Target> {
        if !drawable(inner) {
            return None;
        }
        let r = readings(state).readings;
        let field = field(inner);
        let grain = state.canvas().and_then(|c| c.grain(field));
        let map = Map::new(field, range_km(&r, state.ui.noaa_range_km), grain);
        let (column, row) = (i32::from(column), i32::from(row));
        let places = places(&map, field, &r);
        // On a name, else the nearest mark a cell or two off.
        let named = places.iter().find(|p| {
            p.name.as_ref().is_some_and(|(x, y, words)| {
                row == *y && (*x..*x + words.chars().count() as i32).contains(&column)
            })
        });
        named
            .or_else(|| {
                places
                    .iter()
                    .map(|p| ((column - p.at.0).abs() + 2 * (row - p.at.1).abs(), p))
                    .filter(|(off, _)| *off <= 2)
                    .min_by_key(|(off, _)| *off)
                    .map(|(_, p)| p)
            })
            .map(|p| Target::WatchChannel(p.index))
    }

    fn render(
        &self,
        f: &mut Frame,
        inner: Rect,
        state: &crate::ui::View<'_>,
        theme: &crate::Theme,
        _focused: bool,
    ) {
        let label = Style::default().fg(theme.label);
        let value = Style::default().fg(theme.value);
        let lead = Style::default()
            .fg(theme.value_hi)
            .add_modifier(Modifier::BOLD);
        let buf = f.buffer_mut();
        if !drawable(inner) {
            return;
        }
        let r = readings(state).readings;
        let listed = match r.listed.value() {
            Some(l) if !l.is_empty() => l,
            Some(_) => {
                let within = format!("within {:.0} km of you.", monas::sked::noaa::REACH_KM);
                centred(buf, inner, &["NOAA lists no transmitter", &within], label);
                return;
            }
            None if state.home.position().is_none() => {
                let lines = [
                    "Set your position under Options › Station,",
                    "and the transmitters round you stand here.",
                ];
                centred(buf, inner, &lines, label);
                return;
            }
            None => {
                centred(buf, inner, &["Nothing is watched."], label);
                return;
            }
        };
        let field = field(inner);
        let canvas = state.canvas();
        let grain = canvas.and_then(|c| c.grain(field));
        let map = Map::new(field, range_km(&r, state.ui.noaa_range_km), grain);
        let listened = r
            .listened
            .value()
            .and_then(|n| r.channels.get(usize::from(*n) - 1));
        let lights = lights(field, &map, &r);

        // The rings, the others listed, the way to aim for the one listened to.
        let mut dots =
            Dots::parted(usize::from(field.width), usize::from(field.height)).fine(grain);
        let step = ring_step(map.range_km());
        let mut km = step;
        while km <= map.range_km() * 1.42 {
            map.ring(&mut dots, km, theme.stale);
            km += step;
        }
        for l in listed {
            dots.point(
                map.dot(east_north(l.km, l.bearing_deg)),
                P_LISTED,
                theme.value,
            );
        }
        if let Some(l) = listened.and_then(|c| c.likely.value()) {
            let way = [0.0, map.range_km() * 1.5].map(|km| map.dot(east_north(km, l.bearing_deg)));
            dots.curve(way, Some(DASH), P_LINE, theme.border_accent);
        }
        for l in r.channels.iter().filter_map(|c| c.likely.value()) {
            let at = map.dot(east_north(l.km, l.bearing_deg));
            dots.mark(at, Mark::Disc, P_MARK, theme.value);
        }
        let pictured = picture(&[&dots], buf, field, canvas, |ink| {
            glow_in_pixels(ink, &lights, grain.unwrap_or((1.0, 1.0)), theme);
        });
        if !pictured {
            glow(buf, field, &lights, theme);
            dots.render(buf, field);
        }

        // The rings' distances, where nothing worth more stands: half of
        // one under a name reads as another number.
        let (hx, hy) = map.cell((0.0, 0.0));
        let places = places(&map, field, &r);
        let covered = |x: i32, y: i32, w: i32| {
            let meets = |at: i32, row: i32, len: i32| row == y && at <= x + w && x <= at + len;
            places.iter().any(|p| {
                meets(p.at.0, p.at.1, 1)
                    || p.name.as_ref().is_some_and(|(nx, ny, words)| {
                        meets(*nx, *ny, words.chars().count() as i32)
                    })
            })
        };
        let mut km = step;
        while km <= map.range_km() {
            let (x, y) = map.cell((0.0, km));
            let words = format!("{km:.0} km");
            if map.inside(x, y) && !covered(x - 2, y, words.chars().count() as i32) {
                over(buf, field, (x - 2, y), &words, label);
            }
            km += step;
        }
        for p in &places {
            let on = listened.is_some_and(|c| usize::from(c.number) == p.index + 1);
            let style = if on { lead } else { value };
            if let Some((x, y, words)) = &p.name {
                over(buf, field, (*x, *y), words, style);
            }
        }
        for p in places.iter().filter(|_| !pictured) {
            over(buf, field, p.at, "●", value);
        }
        let home = Style::default()
            .fg(theme.map_home)
            .add_modifier(Modifier::BOLD);
        over(buf, field, (hx, hy), "+", home);
        if let Some(canvas) = canvas.filter(|_| pictured) {
            canvas.labelled(buf, field);
        }

        // The foot: what is measured here and what is only listed.
        let foot = inner.bottom() - 2;
        let width = usize::from(inner.width).saturating_sub(2);
        put(
            buf,
            inner,
            inner.x + 1,
            foot,
            &fit("glow: the level measured, not how far it carries", width),
            label,
        );
        let words = "● the nearest on its channel   ⠂ others listed";
        put(buf, inner, inner.x + 1, foot + 1, &fit(words, width), label);
    }
}

#[cfg(test)]
mod tests {
    use super::super::sample::{tuned, ui};
    use super::*;
    use crate::ui::fixture::draw_view;
    use crate::ui::View;

    const SITES: [&str; 7] = [
        "1 Springfield",
        "2 Princeton",
        "3 Odell",
        "4 Peoria",
        "5 Macomb",
        "6 Bloomington",
        "7 Champaign",
    ];

    fn screen(m: &crate::state::SdrMetrics, range: u32) -> String {
        let mut u = ui(191, 41);
        u.noaa_range_km = range;
        draw_view(NoaaMapPanel, WIDTH, 26, &View::new(m, &u)).join("\n")
    }

    #[test]
    fn the_seven_are_named_whole_and_fit_the_map() {
        let t = screen(&tuned(), 0);
        for site in SITES {
            assert!(t.contains(site), "{site}:\n{t}");
        }
        assert_eq!(t.matches('●').count(), 7 + 1, "the foot's one too:\n{t}");
        assert!(t.contains("125 km to the edge"), "{t}");
    }

    /// With the alerts under it the map is low: a ring's distance is whole or
    /// not there.
    #[test]
    fn a_rings_distance_is_never_half_covered() {
        for h in 12..28 {
            let v = ui(191, 41);
            let l = draw_view(NoaaMapPanel, WIDTH, h, &View::new(&tuned(), &v));
            for row in &l[1..] {
                for (at, _) in row.match_indices(" km") {
                    let before: Vec<char> = row[..at].chars().rev().collect();
                    let digits = before.iter().take_while(|c| c.is_ascii_digit()).count();
                    let km: String = before[..digits].iter().rev().collect();
                    assert!(["25", "50", "100"].contains(&km.as_str()), "{h}: {row}");
                }
                assert!(!row.contains("●0"), "{h}: {row}");
            }
        }
    }

    #[test]
    fn those_off_a_near_map_are_counted() {
        let t = screen(&tuned(), 50);
        assert!(t.contains("4 Peoria") && t.contains("6 Bloomington"), "{t}");
        assert!(t.contains("5 beyond it") && !t.contains("Macomb"), "{t}");
    }

    /// Every name stands clear of the others at every range.
    #[test]
    fn no_name_lies_on_another() {
        let m = tuned();
        let r = readings(&View::new(&m, &ui(191, 41))).readings;
        for (w, h) in [(51, 21), (40, 12), (30, 8)] {
            let field = Rect::new(3, 2, w, h);
            for range in [50, 100, 125, 200, 400] {
                let map = Map::new(field, f64::from(range), None);
                let mut cells = std::collections::HashSet::new();
                for p in places(&map, field, &r) {
                    assert!(cells.insert(p.at) || range > 200);
                    let Some((x, y, words)) = p.name else {
                        continue;
                    };
                    for k in 0..words.chars().count() as i32 {
                        assert!(cells.insert((x + k, y)), "{words} at {range} km, {w}x{h}");
                        assert!(map.inside(x + k, y));
                    }
                }
            }
        }
    }

    #[test]
    fn a_channel_in_the_noise_has_no_glow() {
        let mut m = tuned();
        for s in std::sync::Arc::make_mut(&mut m.watch.hour) {
            std::sync::Arc::make_mut(s).snr_db = vec![Some(-3.0); 7];
        }
        let t = screen(&m, 0);
        assert!(!t.contains('▀') && t.contains("4 Peoria"), "{t}");
    }

    #[test]
    fn with_no_position_or_no_transmitter_it_says_so() {
        let mut m = tuned();
        m.home.latitude = None;
        assert!(screen(&m, 0).contains("Set your position under Options"));
        // Budapest.
        (m.home.latitude, m.home.longitude) = (Some(47.5), Some(19.0));
        assert!(screen(&m, 0).contains("NOAA lists no transmitter"));
    }

    #[test]
    fn a_click_on_a_mark_or_a_name_is_its_channel() {
        let m = tuned();
        let u = ui(191, 41);
        let v = View::new(&m, &u);
        let inner = Rect::new(1, 1, WIDTH - 2, 24);
        let r = readings(&v).readings;
        let field = field(inner);
        for p in places(&Map::new(field, range_km(&r, 0), None), field, &r) {
            let (nx, ny, _) = p.name.unwrap();
            for (x, y) in [p.at, (nx, ny)] {
                let hit = NoaaMapPanel.hit(inner, Bond::None, x as u16, y as u16, &v, false);
                assert!(
                    matches!(hit, Some(Target::WatchChannel(i)) if i == p.index),
                    "{} at {x},{y}: {hit:?}",
                    p.index
                );
            }
        }
    }

    #[test]
    fn any_size_draws_without_a_panic() {
        let m = tuned();
        for (w, h) in [(1, 1), (30, 9), (26, 11), (53, 14), (90, 60)] {
            draw_view(NoaaMapPanel, w, h, &View::new(&m, &ui(191, 41)));
        }
    }

    /// The glow, the rings and the marks are the picture, the names are over
    /// it, whole.
    #[test]
    fn in_pixels_the_names_are_over_the_map() {
        let (pixels, places) =
            crate::ui::fixture::on_canvas_with(NoaaMapPanel, WIDTH, 26, &tuned(), &ui(191, 41));
        assert_eq!(places.len(), 1);
        let t: String = pixels.content.iter().map(|c| c.symbol()).collect();
        for site in SITES {
            assert!(t.contains(site), "{site}: {t}");
        }
        assert_eq!(t.matches('●').count(), 1, "the foot's alone: {t}");
        assert!(!t.contains('▀'), "{t}");
    }

    /// As far north as east, whatever shape the cells are.
    #[test]
    fn in_pixels_a_ring_is_round() {
        for grain in [(3.5, 4.25), (5.0, 4.0)] {
            let map = Map::new(Rect::new(0, 0, 50, 20), 100.0, Some(grain));
            let (home, east, north) = (
                map.dot((0.0, 0.0)),
                map.dot((60.0, 0.0)),
                map.dot((0.0, 60.0)),
            );
            let (across, up) = ((east.0 - home.0) * grain.0, (home.1 - north.1) * grain.1);
            assert!((across - up).abs() < 1e-9, "{across} {up}");
        }
    }
}
