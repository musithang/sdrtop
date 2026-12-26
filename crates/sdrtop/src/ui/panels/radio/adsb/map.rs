// SPDX-License-Identifier: GPL-3.0-or-later
// Copyright (C) 2026 MusiThang <viktor.laszlo92@protonmail.com>

//! MAP: north up, the station in the middle, true to scale out to the
//! range at the edge, with rings of ground distance. A ring does not claim
//! the receiver hears that far; the SKY's shaded horizon is where that is
//! measured.
//!
//! **An aircraft is drawn where its own position frames put it** (POLICY.md,
//! rule 2): one without a resolved position is in PASSES, not here. Its
//! mark points along its course, one of eight; `◆` when it has not said
//! one, hollow `◇` when the position is dated. The chosen one is lit, its
//! track behind it drawn, its course ahead dashed and its name always on;
//! off the map it is marked at the edge, toward where it is.

use ratatui::{
    buffer::Buffer,
    layout::Rect,
    style::{Color, Modifier, Style},
    Frame,
};

use super::{km, put, Course, Taken};
use crate::engine::view::adsb::{Plane, FORECAST, NO_STATION};
use crate::geo::sky::east_north;
use crate::ui::panel::{Panel, PanelChrome, Staleness};
use crate::ui::widgets::dots::{picture, Dots, Mark};

pub struct AdsbMapPanel;

/// Ring spacings, km: the largest that leaves at least two rings inside.
const RING_STEPS_KM: [f64; 7] = [5.0, 10.0, 20.0, 25.0, 50.0, 100.0, 200.0];

/// The kinds of airport drawn as landmarks: those an airliner uses.
const LANDMARKS: [&str; 2] = ["large_airport", "medium_airport"];

/// The course ahead of the chosen aircraft, seconds, as the SKY's.
const AHEAD_S: f64 = 600.0;

const P_RING: u8 = 1;
const P_TAIL: u8 = 2;
const P_AHEAD: u8 = 3;
const P_CHOSEN: u8 = 4;
const P_MARK: u8 = 5;

impl Panel for AdsbMapPanel {
    fn name(&self) -> &'static str {
        "adsb_map"
    }

    fn reads_spectrum(&self) -> bool {
        false
    }

    fn min_size(&self) -> (u16, u16) {
        (30, 10)
    }

    fn column_width(&self, body: u16) -> Option<u16> {
        Some(if body < super::MAP_FROM { 0 } else { 53 })
    }

    fn chrome(&self, state: &crate::ui::View<'_>) -> PanelChrome {
        PanelChrome::new("Map")
            .stale_when(Staleness::NotStreaming)
            .suffix(format!(
                " north up · {} km to the edge",
                state.adsb.view.range_km
            ))
    }

    fn takes_mouse(&self) -> bool {
        true
    }

    fn hit(
        &self,
        inner: Rect,
        _bond: crate::ui::panel::Bond,
        column: u16,
        row: u16,
        state: &crate::ui::View<'_>,
        _focused: bool,
    ) -> Option<crate::ui::panel::Target> {
        let home = state.home.position()?;
        if inner.width < 10 || inner.height < 4 {
            return None;
        }
        let field = field(inner);
        let grain = state.canvas().and_then(|c| c.grain(field));
        let map = Map::new(field, f64::from(state.adsb.view.range_km.max(1)), grain);
        let planes = super::aircraft(state).readings.aircraft;
        let marks = planes.iter().filter_map(|p| {
            let pos = p.position.value()?;
            let (x, y) = map.cell(east_north(home, (pos.latitude_deg, pos.longitude_deg)));
            map.inside(x, y)
                .then(|| ((x as u16, y as u16), p.address()))
        });
        super::picked(column, row, marks).map(crate::ui::panel::Target::Aircraft)
    }

    fn render(
        &self,
        f: &mut Frame,
        inner: Rect,
        state: &crate::ui::View<'_>,
        theme: &crate::Theme,
        _focused: bool,
    ) {
        if let Some(why) = super::not_listening(state) {
            super::say(f, inner, &why, theme);
            return;
        }
        let quiet = Style::default().fg(theme.label);
        let buf = f.buffer_mut();
        let Some(home) = state.home.position() else {
            let why = format!("{NO_STATION}.");
            super::centred(
                buf,
                inner,
                &wrap(&why, inner.width)
                    .iter()
                    .map(String::as_str)
                    .collect::<Vec<_>>(),
                quiet,
            );
            return;
        };
        if inner.width < 10 || inner.height < 4 {
            return;
        }
        let planes = super::aircraft(state).readings.aircraft;
        let chosen = super::chosen(state, &planes).map(|p| p.icao.clone());
        let field = field(inner);
        let canvas = state.canvas();
        let grain = canvas.and_then(|c| c.grain(field));
        let map = Map::new(field, f64::from(state.adsb.view.range_km.max(1)), grain);

        // Dots first: rings, tails, the course ahead.
        let mut dots =
            Dots::parted(usize::from(field.width), usize::from(field.height)).fine(grain);
        let step = ring_step(map.range_km);
        let mut r = step;
        while r <= map.range_km * 1.42 {
            map.ring(&mut dots, r, theme.map_grid);
            r += step;
        }
        for p in &planes {
            let is_chosen = chosen.as_deref() == Some(p.icao.as_str());
            let c = if is_chosen {
                theme.value_hi
            } else {
                theme.map_land
            };
            let prio = if is_chosen { P_CHOSEN } else { P_TAIL };
            for run in super::runs(&p.path) {
                let track = run
                    .iter()
                    .map(|pt| map.dot(east_north(home, (pt.latitude_deg, pt.longitude_deg))));
                dots.curve(track, None, prio, c);
            }
            if is_chosen {
                if let Some(course) = Course::of(home, p) {
                    map.ahead(&mut dots, &course, theme.value_hi);
                }
            }
        }
        // In pixels the marks are in the picture, along their exact course.
        for p in &planes {
            let Some(pos) = p.position.value() else {
                continue;
            };
            let is_chosen = chosen.as_deref() == Some(p.icao.as_str());
            let colour = if is_chosen {
                theme.value_hi
            } else if pos.fresh {
                theme.value
            } else {
                theme.label
            };
            let shape = match p.course.value() {
                _ if !pos.fresh => Mark::Hollow,
                Some(course) => Mark::Arrow(course.degrees),
                None => Mark::Disc,
            };
            let at = map.dot(east_north(home, (pos.latitude_deg, pos.longitude_deg)));
            dots.mark(at, shape, P_MARK + u8::from(is_chosen), colour);
        }
        let pictured = picture(&[&dots], buf, field, canvas, |_| {});
        if !pictured {
            dots.render(buf, field);
        }

        // Then text: the rings' distances, north, the station, the marks
        // and the names, the chosen one placed first.
        let mut taken = Taken::new(field);
        let label = |taken: &mut Taken, buf: &mut Buffer, x: i32, y: i32, t: &str, st| {
            let w = t.chars().count();
            if taken.free(x, y, w) {
                put(buf, inner, x as u16, y as u16, t, st);
                taken.take(x, y, w);
            }
        };
        let grid = Style::default().fg(theme.map_grid);
        let (cx, cy) = map.cell((0.0, 0.0));
        put(
            buf,
            inner,
            cx as u16,
            cy as u16,
            "+",
            Style::default()
                .fg(theme.value)
                .add_modifier(Modifier::BOLD),
        );
        taken.take(cx, cy, 1);

        // Every mark first, so no name lands on one; the chosen aircraft's
        // name next, then the others' where they fit, the rings' last.
        let mut order: Vec<&Plane> = planes
            .iter()
            .filter(|p| p.position.value().is_some())
            .collect();
        order.sort_by_key(|p| chosen.as_deref() != Some(p.icao.as_str()));
        let mut off_map = 0;
        let mut named = Vec::new();
        for p in order {
            let pos = p.position.value().expect("filtered");
            let at = east_north(home, (pos.latitude_deg, pos.longitude_deg));
            let is_chosen = chosen.as_deref() == Some(p.icao.as_str());
            let (x, y) = map.cell(at);
            if !map.inside(x, y) {
                off_map += 1;
                if is_chosen {
                    map.edge(buf, &mut taken, at, p, theme);
                }
                continue;
            }
            let style = if is_chosen {
                Style::default()
                    .fg(theme.value_hi)
                    .add_modifier(Modifier::BOLD)
            } else if pos.fresh {
                Style::default().fg(theme.value)
            } else {
                quiet
            };
            if !pictured {
                put(buf, inner, x as u16, y as u16, &mark(p).to_string(), style);
            }
            taken.take(x, y, 1);
            named.push((x, y, p.name(), style, is_chosen));
        }
        for (x, y, name, style, is_chosen) in named {
            let w = name.chars().count() as i32;
            let spots = [
                (x + 2, y),
                (x - 1 - w, y),
                (x - w / 2, y - 1),
                (x - w / 2, y + 1),
            ];
            match spots
                .iter()
                .find(|&&(sx, sy)| taken.free(sx, sy, w as usize))
            {
                Some(&(sx, sy)) => {
                    put(buf, inner, sx as u16, sy as u16, name, style);
                    taken.take(sx, sy, w as usize);
                }
                None if is_chosen => {
                    // The chosen name is never dropped: over whatever is
                    // to its right, clipped at the frame.
                    put(buf, inner, (x + 2) as u16, y as u16, name, style);
                    taken.take(x + 2, y, w as usize);
                }
                None => {}
            }
        }
        // The airports where they fit, after every aircraft: landmarks,
        // never in the way.
        let mut airports = false;
        for (_, a) in monas::sked::airports::nearest(home.0, home.1, map.range_km * 1.5, 400) {
            if !LANDMARKS.contains(&a.kind) {
                continue;
            }
            let (x, y) = map.cell(east_north(home, (a.lat, a.lon)));
            let text = format!("△{}", a.ident);
            let w = text.chars().count();
            if map.inside(x, y) && taken.free(x, y, w) {
                put(buf, inner, x as u16, y as u16, &text, grid);
                taken.take(x, y, w);
                airports = true;
            }
        }
        label(&mut taken, buf, cx - 1, inner.y as i32, "N", quiet);
        let mut r = step;
        while r <= map.range_km {
            let (_, y) = map.cell((0.0, r));
            let t = format!("{r:.0} km");
            label(&mut taken, buf, cx + 1, y, &t, grid);
            r += step;
        }

        if let Some(canvas) = canvas.filter(|_| pictured) {
            canvas.labelled(buf, field);
        }

        // The foot: what a ring is, and what the dots ahead are.
        let foot = inner.bottom() - 1;
        let mut text = format!("rings {} apart: ground distance, not reach", km(step));
        if off_map > 0 {
            text = format!("{off_map} beyond the edge · {text}");
        }
        put(buf, inner, inner.x, foot, &fit(&text, inner.width), quiet);
        if inner.height > 6 {
            let ahead = chosen_has_course(&planes, chosen.as_deref(), home);
            if ahead {
                let t = format!("⠒ ahead, {FORECAST}");
                put(buf, inner, inner.x, foot - 1, &fit(&t, inner.width), quiet);
            }
            // Where the airports are from, wherever one is named.
            if airports {
                let t = "△ OurAirports";
                let x = inner.right().saturating_sub(t.chars().count() as u16);
                let clear = !ahead
                    || x > inner.x + 2 + format!("⠒ ahead, {FORECAST}").chars().count() as u16;
                if clear {
                    put(buf, inner, x, foot - 1, t, grid);
                }
            }
        }
    }
}

/// The cells the map is drawn in: the foot keeps its rows, so a mark is
/// never under the legend.
fn field(inner: Rect) -> Rect {
    let foot_rows = if inner.height > 6 { 2 } else { 1 };
    Rect {
        height: inner.height.saturating_sub(foot_rows),
        ..inner
    }
}

fn chosen_has_course(planes: &[Plane], chosen: Option<&str>, home: (f64, f64)) -> bool {
    planes
        .iter()
        .find(|p| Some(p.icao.as_str()) == chosen)
        .is_some_and(|p| Course::of(home, p).is_some())
}

/// A mark along the course, one of eight: `◆` with none said, `◇` when the
/// position is dated.
fn mark(p: &Plane) -> char {
    if p.position.value().is_some_and(|pos| !pos.fresh) {
        return '◇';
    }
    let Some(course) = p.course.value() else {
        return '◆';
    };
    const ARROWS: [char; 8] = ['↑', '↗', '→', '↘', '↓', '↙', '←', '↖'];
    ARROWS[((course.degrees.rem_euclid(360.0) + 22.5) / 45.0) as usize % 8]
}

/// The ring spacing for a range: the largest step that leaves two rings
/// inside the edge.
pub(crate) fn ring_step(range_km: f64) -> f64 {
    RING_STEPS_KM
        .iter()
        .rev()
        .copied()
        .find(|&s| s * 2.0 <= range_km)
        .unwrap_or(RING_STEPS_KM[0])
}

/// `text` cut to `width`, an ellipsis where cut.
fn fit(text: &str, width: u16) -> String {
    let width = usize::from(width);
    if text.chars().count() <= width {
        return text.to_string();
    }
    let mut out: String = text.chars().take(width.saturating_sub(1)).collect();
    out.push('…');
    out
}

/// Words to lines no wider than `width`.
fn wrap(text: &str, width: u16) -> Vec<String> {
    let width = usize::from(width.saturating_sub(2)).max(10);
    let mut lines = vec![String::new()];
    for word in text.split(' ') {
        let line = lines.last_mut().expect("one line");
        if !line.is_empty() && line.chars().count() + 1 + word.chars().count() > width {
            lines.push(word.to_string());
        } else {
            if !line.is_empty() {
                line.push(' ');
            }
            line.push_str(word);
        }
    }
    lines
}

/// The map's geometry: the station at the middle, the range at the
/// nearer edge. Braille dots are taken to be square (two across and four down
/// a cell twice as tall as wide), so one scale serves both axes; where the
/// terminal draws pixels it said how large a cell is, and each has its own.
pub(crate) struct Map {
    area: Rect,
    range_km: f64,
    /// The middle, in dots.
    cx: f64,
    cy: f64,
    /// Dots per km, across and up.
    scale: (f64, f64),
}

impl Map {
    /// `grain` is how many pixels a dot is worth, where the map is drawn in
    /// them.
    pub(crate) fn new(area: Rect, range_km: f64, grain: Option<(f64, f64)>) -> Self {
        let (gx, gy) = grain.unwrap_or((1.0, 1.0));
        let w = f64::from(area.width) * 2.0;
        let h = f64::from(area.height) * 4.0;
        Self {
            area,
            range_km,
            cx: w / 2.0,
            cy: h / 2.0,
            scale: {
                let pixels = (w * gx / 2.0).min(h * gy / 2.0) / range_km;
                (pixels / gx, pixels / gy)
            },
        }
    }

    pub(crate) fn range_km(&self) -> f64 {
        self.range_km
    }

    /// A place, km east and north, in dots.
    pub(crate) fn dot(&self, (e, n): (f64, f64)) -> (f64, f64) {
        (self.cx + e * self.scale.0, self.cy - n * self.scale.1)
    }

    /// A place, km east and north, as a cell of the buffer.
    pub(crate) fn cell(&self, at: (f64, f64)) -> (i32, i32) {
        let (x, y) = self.dot(at);
        (
            self.area.x as i32 + (x / 2.0).floor() as i32,
            self.area.y as i32 + (y / 4.0).floor() as i32,
        )
    }

    pub(crate) fn inside(&self, x: i32, y: i32) -> bool {
        x >= self.area.left() as i32
            && x < self.area.right() as i32
            && y >= self.area.top() as i32
            && y < self.area.bottom() as i32
    }

    /// A ring of ground distance.
    pub(crate) fn ring(&self, dots: &mut Dots, km: f64, c: Color) {
        let around = (0..=360).map(|deg| {
            let a = f64::from(deg).to_radians();
            self.dot((km * a.sin(), km * a.cos()))
        });
        dots.curve(around, None, P_RING, c);
    }

    /// The chosen aircraft's course ahead, dashed.
    fn ahead(&self, dots: &mut Dots, course: &Course, c: Color) {
        let ahead = [0.0, AHEAD_S].map(|t| self.dot(course.ahead_km(t)));
        dots.curve(ahead, Some(super::DASH), P_AHEAD, c);
    }

    /// The chosen aircraft beyond the edge: an arrow on the frame toward
    /// it, with its name and how far.
    fn edge(
        &self,
        buf: &mut Buffer,
        taken: &mut Taken,
        at: (f64, f64),
        p: &Plane,
        theme: &crate::Theme,
    ) {
        let (dx, dy) = (at.0 * self.scale.0, -at.1 * self.scale.1);
        // Scale the direction to the nearer edge, in dots, inside a margin.
        let hx = self.cx - 2.0;
        let hy = self.cy - 4.0;
        let k = (hx / dx.abs().max(1e-9)).min(hy / dy.abs().max(1e-9));
        let (x, y) = self.cell_of_dots(self.cx + dx * k, self.cy + dy * k);
        let bearing = at.0.atan2(at.1).to_degrees().rem_euclid(360.0);
        const ARROWS: [char; 8] = ['↑', '↗', '→', '↘', '↓', '↙', '←', '↖'];
        let arrow = ARROWS[((bearing + 22.5) / 45.0) as usize % 8];
        let distance = at.0.hypot(at.1);
        let text = format!("{arrow} {} {}", p.name(), km(distance));
        let w = text.chars().count() as i32;
        let x = x.clamp(self.area.x as i32, self.area.right() as i32 - w);
        let style = Style::default()
            .fg(theme.value_hi)
            .add_modifier(Modifier::BOLD);
        put(buf, self.area, x as u16, y as u16, &text, style);
        taken.take(x, y, w as usize);
    }

    fn cell_of_dots(&self, x: f64, y: f64) -> (i32, i32) {
        (
            self.area.x as i32 + (x / 2.0).floor() as i32,
            self.area.y as i32 + (y / 4.0).floor() as i32,
        )
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::ui::panels::radio::adsb::sample;

    fn draw(m: &crate::state::SdrMetrics, w: u16, h: u16) -> Vec<String> {
        crate::ui::fixture::draw(AdsbMapPanel, w, h, m)
    }

    /// A click on a mark picks its aircraft, and the chosen one is the one
    /// every panel shows, whatever the size: the card names it.
    #[test]
    fn a_click_on_the_map_picks_and_every_panel_follows() {
        let _clock = sample::at_noon();
        let mut m = sample::busy();
        let inner = Rect::new(1, 1, 51, 15);
        let (address, at) = {
            let view = crate::ui::View::of(&m);
            let planes = super::super::aircraft(&view).readings.aircraft;
            let home = view.home.position().unwrap();
            let map = Map::new(field(inner), f64::from(view.adsb.view.range_km), None);
            let thy = planes.iter().find(|p| p.name() == "THY1MJ").unwrap();
            let pos = thy.position.value().unwrap();
            let (x, y) = map.cell(east_north(home, (pos.latitude_deg, pos.longitude_deg)));
            let hit = AdsbMapPanel.hit(
                inner,
                crate::ui::panel::Bond::None,
                x as u16,
                y as u16,
                &view,
                false,
            );
            assert_eq!(hit, Some(crate::ui::panel::Target::Aircraft(thy.address())));
            (thy.address(), (x, y))
        };
        assert!(at.0 > 0);
        m.adsb.view.selected = Some(address);
        for (w, h) in [(48, 17), (40, 12)] {
            let card = crate::ui::fixture::draw(super::super::AdsbCardPanel, w, h, &m);
            assert!(card[0].contains("THY1MJ"), "{w}x{h}: {}", card[0]);
        }
    }

    /// Rings two or more inside the edge, at a round step.
    #[test]
    fn the_rings_are_a_round_step_apart() {
        assert_eq!(ring_step(150.0), 50.0);
        assert_eq!(ring_step(25.0), 10.0);
        assert_eq!(ring_step(400.0), 200.0);
    }

    /// The mark points along the course; none said is a diamond.
    #[test]
    fn the_mark_points_along_the_course() {
        let _clock = sample::at_noon();
        let planes = crate::engine::view::adsb::aircraft(&sample::busy(), super::super::clock())
            .readings
            .aircraft;
        let wzz = planes.iter().find(|p| p.name() == "WZZ2417").unwrap();
        assert_eq!(mark(wzz), '↗');
        let ezy = planes.iter().find(|p| p.name() == "EZY61PH").unwrap();
        assert_eq!(mark(ezy), '◆');
    }

    /// The station in the middle, north at the top, the chosen aircraft
    /// named, and what a ring is.
    #[test]
    fn the_map_is_drawn_around_the_station() {
        let _clock = sample::at_noon();
        let lines = draw(&sample::busy(), 53, 17);
        let all = lines.join("\n");
        assert!(all.contains('+'), "{all}");
        assert!(lines[1].contains('N'), "{all}");
        assert!(all.contains("WZZ2417"), "{all}");
        assert!(all.contains("ground distance, not reach"), "{all}");
        assert!(all.contains(FORECAST), "{all}");
        assert!(all.contains("50 km"), "{all}");
    }

    /// Only aircraft with a position: one with half a pair is not drawn.
    #[test]
    fn only_a_resolved_position_is_drawn() {
        let _clock = sample::at_noon();
        let all = draw(&sample::busy(), 53, 17).join("\n");
        assert!(!all.contains("DLH4TN"), "{all}");
    }

    /// A short range puts the far ones beyond the edge, counted, and the
    /// chosen one is marked at the edge toward it.
    #[test]
    fn beyond_the_edge_is_counted_and_the_chosen_marked() {
        let _clock = sample::at_noon();
        let mut m = sample::busy();
        m.adsb.view.range_km = 5;
        let all = draw(&m, 53, 17).join("\n");
        assert!(all.contains("beyond the edge"), "{all}");
        assert!(all.contains("↙ WZZ2417 12.1 km"), "{all}");
    }

    /// No station: no map, and where to set one.
    #[test]
    fn without_a_station_the_map_says_where_to_set_one() {
        let mut m = sample::busy();
        m.home = Default::default();
        let all = draw(&m, 53, 17).join("\n");
        assert!(
            all.contains("Options ›") && all.contains("Station."),
            "{all}"
        );
        assert!(!all.contains('+'), "{all}");
    }

    /// The marks and the lines are the picture, the names are over it.
    #[test]
    fn in_pixels_the_names_are_over_the_map() {
        let _clock = sample::at_noon();
        let m = sample::busy();
        let (pixels, places) = crate::ui::fixture::on_canvas(AdsbMapPanel, 100, 30, &m);
        assert_eq!(places.len(), 1);
        let t: String = pixels.content.iter().map(|c| c.symbol()).collect();
        assert!(t.contains("RYR8KX"), "{t}");
        let braille = |c: &str| ("\u{2801}"..="\u{28ff}").contains(&c);
        let place = places[0];
        for y in place.top()..place.bottom() {
            for x in place.left()..place.right() {
                assert!(!braille(pixels[(x, y)].symbol()), "{x},{y}");
            }
        }
    }
}
