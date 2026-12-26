// SPDX-License-Identifier: GPL-3.0-or-later
// Copyright (C) 2026 MusiThang <viktor.laszlo92@protonmail.com>

//! SKY: the horizon unrolled. Across, the bearing from the station, the
//! whole circle, the middle facing the way `←` and `→` turned it; up, the
//! elevation on the scale [`super::lift`] gives, squeezed toward the zenith
//! so the low sky, where nearly every aircraft is, has the rows. Each
//! aircraft is drawn where to look for it, from the station's own position
//! and the aircraft's newest position and height.
//!
//! **The aerial's horizon is measured, not drawn from a map.** Below the
//! lowest elevation a position was ever resolved from, bearing by bearing,
//! the sky is filled in like the skyline it is: nothing has been heard from that low there, this
//! session. A bearing nothing flew through says `unknown`; it is no claim of
//! an obstruction either way.
//!
//! **The chosen aircraft** carries its tail (each point at the height it
//! had then), a hairline down to its bearing, and, while its position is
//! fresh and it has said its ground vector, the dashed path ahead, labelled
//! as the forecast it is. A position past its freshness is drawn hollow and
//! quiet: where it was, not where it is.
//!
//! **No station position, no sky.** Where to look is worked from where you
//! are, and that is never guessed: the panel says where to set it, and the
//! aircraft are still listed under PASSES.
//!
//! Its height comes from the width: 17 rows on a wide screen, 13 below.

use ratatui::{
    buffer::Buffer,
    layout::Rect,
    style::{Color, Modifier, Style},
    Frame,
};

use super::{centred, km, lift, put, Taken};
use crate::engine::view::adsb::{Plane, FORECAST, NO_STATION};
use crate::geo::{sky, sphere, sun};
use crate::ui::panel::{Panel, PanelChrome, Staleness};
use crate::ui::picture::{Canvas, Ink};
use crate::ui::widgets::dots::{picture, Dots, Mark};

pub struct AdsbSkyPanel;

/// The elevations ruled across the sky, degrees.
const GRID_DEG: [f64; 5] = [60.0, 30.0, 15.0, 5.0, 1.0];

/// The gutter the elevation labels stand in, a blank column after them.
const GUTTER: u16 = 5;

/// How far ahead the chosen aircraft's course is drawn, seconds: the
/// PASSES lanes' reach.
const AHEAD_S: f64 = 600.0;

/// One point of the course ahead every this many seconds.
const AHEAD_STEP_S: f64 = 2.0;

/// A cell filled from the bottom, by eighths.
const EIGHTHS: [char; 8] = [' ', '▁', '▂', '▃', '▄', '▅', '▆', '▇'];

// Layer priorities: what matters wins a braille cell.
const P_GRID: u8 = 1;
const P_AHEAD: u8 = 2;
const P_HAIR: u8 = 3;
const P_TAIL: u8 = 4;
const P_MARK: u8 = 5;

impl Panel for AdsbSkyPanel {
    fn name(&self) -> &'static str {
        "adsb_sky"
    }

    fn reads_spectrum(&self) -> bool {
        false
    }

    fn min_size(&self) -> (u16, u16) {
        (60, 8)
    }

    fn preferred_height(&self, available_width: u16, _state: &crate::ui::View<'_>) -> u16 {
        height(available_width)
    }

    fn chrome(&self, state: &crate::ui::View<'_>) -> PanelChrome {
        let r = super::receiver(state).readings;
        PanelChrome::new("Sky")
            .stale_when(Staleness::NotStreaming)
            .suffix(format!(
                " {} aircraft · {} placed · the middle is {}",
                r.tracked,
                r.placed,
                sphere::compass(f64::from(state.adsb.view.facing_deg))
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
        state.home.position()?;
        if inner.height < 4 || inner.width <= GUTTER + 10 {
            return None;
        }
        let sky = Sky::of(inner, state);
        let planes = super::aircraft(state).readings.aircraft;
        let marks = planes.iter().filter_map(|p| {
            let l = p.look.value()?;
            Some((
                sky.cell(sky.x(l.bearing_deg), sky.y(l.elevation_deg)),
                p.address(),
            ))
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
        let buf = f.buffer_mut();
        let quiet = Style::default().fg(theme.label);
        let planes = super::aircraft(state).readings.aircraft;
        let Some(home) = state.home.position() else {
            let heard = format!(
                "{} aircraft heard: PASSES lists them without a direction.",
                planes.len()
            );
            let mut why = NO_STATION.to_string();
            if let Some(first) = why.get_mut(0..1) {
                first.make_ascii_uppercase();
            }
            centred(buf, inner, &[&format!("{why}."), &heard], quiet);
            return;
        };
        if inner.height < 4 || inner.width <= GUTTER + 10 {
            return;
        }
        let sky = Sky::of(inner, state);
        let mut taken = Taken::new(inner);
        let canvas = state.canvas();
        let grain = canvas.and_then(|c| c.grain(sky.plot));
        let mut dots =
            Dots::parted(usize::from(sky.plot.width), usize::from(sky.plot.height)).fine(grain);
        let ground = sky.ground(&state.adsb.horizon);
        let shaded = ground.iter().any(|&g| g > 0);
        sky.grid(&mut dots, &ground, theme.map_grid);

        let chosen = super::chosen(state, &planes).filter(|p| p.look.value().is_some());
        let mut ahead = false;
        if let Some(p) = chosen {
            sky.tail(&mut dots, home, p, theme.value_hi);
            ahead = sky.ahead(&mut dots, home, p, theme.label);
            if let Some(l) = p.look.value() {
                sky.hairline(&mut dots, l.bearing_deg, l.elevation_deg, theme.value_hi);
            }
        }
        for p in &planes {
            let Some(l) = p.look.value() else { continue };
            let is_chosen = chosen.is_some_and(|c| c.icao == p.icao);
            let colour = if is_chosen {
                theme.value_hi
            } else if p.position.value().is_some_and(|pos| pos.fresh) {
                theme.value
            } else {
                theme.label
            };
            let shape = match marker(home, p) {
                '►' => Mark::Arrow(90.0),
                '◄' => Mark::Arrow(270.0),
                '◇' => Mark::Hollow,
                _ => Mark::Disc,
            };
            let at = (sky.x(l.bearing_deg), sky.y(l.elevation_deg));
            dots.mark(at, shape, P_MARK + u8::from(is_chosen), colour);
        }
        let pictured = picture(&[&dots], buf, sky.plot, canvas, |ink| {
            sky.skyline_in_pixels(ink, &state.adsb.horizon, theme.map_grid);
        });
        if !pictured {
            sky.skyline(buf, &ground, theme.map_grid);
            dots.render(buf, sky.plot);
        }

        sky.elevations(buf, &mut taken, quiet);
        sky.bearings(
            buf,
            inner,
            &mut taken,
            quiet,
            Style::default().fg(theme.value),
        );
        sky.unknown(buf, &mut taken, &state.adsb.horizon, quiet);

        // The markers first, every one, so no label covers one; then the sun
        // where it is free; then the names, the chosen aircraft's first and
        // the rest from the highest down.
        let mut shown: Vec<(&Plane, (u16, u16))> = Vec::new();
        for p in &planes {
            let Some(l) = p.look.value() else { continue };
            let (x, y) = sky.cell(sky.x(l.bearing_deg), sky.y(l.elevation_deg));
            let fresh = p.position.value().is_some_and(|pos| pos.fresh);
            let is_chosen = chosen.is_some_and(|c| c.icao == p.icao);
            let style = if is_chosen {
                Style::default()
                    .fg(theme.value_hi)
                    .add_modifier(Modifier::BOLD)
            } else if fresh {
                Style::default().fg(theme.value)
            } else {
                quiet
            };
            if !pictured {
                put(buf, inner, x, y, &marker(home, p).to_string(), style);
            }
            taken.take(i32::from(x), i32::from(y), 1);
            shown.push((p, (x, y)));
        }
        sky.sun(buf, home, &mut taken, Style::default().fg(theme.peak_hold));

        shown.sort_by(|(a, _), (b, _)| {
            let chosen_first = |p: &Plane| chosen.is_none_or(|c| c.icao != p.icao);
            let el = |p: &Plane| p.look.value().map_or(0.0, |l| l.elevation_deg);
            chosen_first(a)
                .cmp(&chosen_first(b))
                .then(el(b).total_cmp(&el(a)))
        });
        for (p, at) in shown {
            let is_chosen = chosen.is_some_and(|c| c.icao == p.icao);
            let fresh = p.position.value().is_some_and(|pos| pos.fresh);
            let name_style = if is_chosen {
                Style::default()
                    .fg(theme.value_hi)
                    .add_modifier(Modifier::BOLD)
            } else if fresh {
                Style::default().fg(theme.value)
            } else {
                quiet
            };
            let info_style = if is_chosen {
                Style::default().fg(theme.value_hi)
            } else {
                quiet
            };
            label(
                buf,
                inner,
                sky.plot,
                &mut taken,
                at,
                p,
                is_chosen,
                (name_style, info_style),
            );
        }

        sky.legend(buf, &mut taken, shaded, ahead, quiet);
        sky.mend(buf, &ground, pictured, theme.map_grid);
        if let Some(why) = super::not_listening(state) {
            put(buf, inner, sky.plot.x + 1, sky.plot.y, &why, quiet);
        } else if planes.iter().all(|p| p.look.value().is_none()) {
            let line = if planes.is_empty() {
                "Listening at 1090 MHz. No aircraft heard yet.".to_string()
            } else {
                format!(
                    "{} aircraft heard, none placed yet: a position takes both halves of a CPR pair.",
                    planes.len()
                )
            };
            let mid = Rect::new(
                sky.plot.x,
                sky.plot.y + sky.plot.height / 3,
                sky.plot.width,
                1,
            );
            centred(buf, mid, &[&line], quiet);
        }
        if let Some(canvas) = canvas.filter(|_| pictured) {
            canvas.labelled(buf, sky.plot);
        }
    }
}

/// Rows from the width: 15 rows of sky and its frame on a wide screen, 11
/// below.
pub(crate) fn height(width: u16) -> u16 {
    if width >= super::CARD_FROM {
        17
    } else {
        13
    }
}

/// The aircraft's marker: which way it crosses the sky, `►` toward the
/// right, `◄` toward the left, `◆` with no course said; hollow `◇` when its
/// position is past its freshness.
fn marker(home: (f64, f64), p: &Plane) -> char {
    let Some(pos) = p.position.value() else {
        return '◆';
    };
    if !pos.fresh {
        return '◇';
    }
    let (Some(course), Some(speed), Some(look)) =
        (p.course.value(), p.ground_speed.value(), p.look.value())
    else {
        return '◆';
    };
    let (e, n) = sky::east_north(home, (pos.latitude_deg, pos.longitude_deg));
    let (e, n) = sky::ahead(e, n, course.degrees, speed.knots, 20.0);
    let later = sky::look_at(e, n, 0.0).bearing_deg;
    let turn = (later - look.bearing_deg + 540.0).rem_euclid(360.0) - 180.0;
    if turn >= 0.0 {
        '►'
    } else {
        '◄'
    }
}

/// The name, and under it where to look: `16° 37 km`, beside the marker
/// at `at`, on the first side where both fit; the name alone where only it
/// does; nothing where nothing does. The chosen aircraft is named even
/// over another label, and says how old a dated position is.
#[allow(clippy::too_many_arguments)]
fn label(
    buf: &mut Buffer,
    inner: Rect,
    plot: Rect,
    taken: &mut Taken,
    at: (u16, u16),
    p: &Plane,
    chosen: bool,
    (name_style, info_style): (Style, Style),
) {
    let Some(l) = p.look.value() else { return };
    let name = p.name().to_string();
    let mut info = format!("{:.0}° {}", l.elevation_deg, km(l.distance_km));
    if let Some(pos) = p.position.value().filter(|pos| !pos.fresh) {
        info.push_str(&format!(" · {:.0} s ago", pos.age_s));
    }
    let (x, y) = (i32::from(at.0), i32::from(at.1));
    let (top, bottom) = (i32::from(plot.y), i32::from(plot.bottom()));
    let nw = name.chars().count() as i32;
    let iw = info.chars().count() as i32;
    let inside = |row: i32| row >= top && row < bottom;
    // Right below, right above, left below, left above: the name on the
    // marker's row or the one over it, where to look on the next.
    let both = [
        ((x + 2, y), (x + 2, y + 1)),
        ((x + 2, y - 1), (x + 2, y)),
        ((x - 1 - nw, y), (x - 1 - iw, y + 1)),
        ((x - 1 - nw, y - 1), (x - 1 - iw, y)),
    ];
    let fits = |taken: &Taken, (nx, ny): (i32, i32), w: i32| {
        inside(ny) && taken.free(nx - 1, ny, w as usize + 2)
    };
    let mut place = both
        .iter()
        .find(|(n, i)| fits(taken, *n, nw) && fits(taken, *i, iw))
        .map(|&(n, i)| (n, Some(i)));
    if place.is_none() {
        place = [(x + 2, y), (x - 1 - nw, y)]
            .into_iter()
            .find(|&n| fits(taken, n, nw))
            .map(|n| (n, None));
    }
    if place.is_none() && chosen {
        place = Some((both[0].0, Some(both[0].1)));
    }
    let Some(((nx, ny), info_at)) = place else {
        return;
    };
    put(buf, inner, nx.max(0) as u16, ny as u16, &name, name_style);
    taken.take(nx - 1, ny, nw as usize + 2);
    if let Some((ix, iy)) = info_at.filter(|&(_, iy)| inside(iy)) {
        put(buf, inner, ix.max(0) as u16, iy as u16, &info, info_style);
        taken.take(ix - 1, iy, iw as usize + 2);
    }
}

/// The plot and which way its middle faces.
struct Sky {
    /// The cells the sky is drawn in: the inner rect less the elevation
    /// gutter and the bearing row.
    plot: Rect,
    facing: f64,
}

impl Sky {
    /// The sky drawn in `inner`; its size is checked before.
    fn of(inner: Rect, state: &crate::ui::View<'_>) -> Self {
        Sky {
            plot: Rect::new(
                inner.x + GUTTER,
                inner.y,
                inner.width - GUTTER,
                inner.height - 1,
            ),
            facing: f64::from(state.adsb.view.facing_deg),
        }
    }

    fn w(&self) -> f64 {
        f64::from(self.plot.width) * 2.0
    }

    fn h(&self) -> f64 {
        f64::from(self.plot.height) * 4.0
    }

    /// The dot column of `bearing`: the left edge is half a turn from the
    /// middle.
    fn x(&self, bearing: f64) -> f64 {
        (bearing - self.facing + 180.0).rem_euclid(360.0) / 360.0 * self.w()
    }

    /// The dot row of `elevation`, 0 at the top.
    fn y(&self, elevation: f64) -> f64 {
        (self.h() - 1.0) * (1.0 - lift(elevation))
    }

    /// The bearing at the middle of dot column `x`.
    fn bearing_at(&self, x: f64) -> f64 {
        (self.facing - 180.0 + (x + 0.5) / self.w() * 360.0).rem_euclid(360.0)
    }

    /// The cell a dot falls in.
    fn cell(&self, x: f64, y: f64) -> (u16, u16) {
        let col = ((x / 2.0) as u16).min(self.plot.width.saturating_sub(1));
        let row = ((y / 4.0) as u16).min(self.plot.height.saturating_sub(1));
        (self.plot.x + col, self.plot.y + row)
    }

    /// A line through directions, broken where it runs off one side of the
    /// sky and comes back on the other. Whether any of it was drawn.
    fn trace(
        &self,
        dots: &mut Dots,
        looks: &[(f64, f64)],
        dash: Option<(usize, usize)>,
        p: u8,
        c: Color,
    ) -> bool {
        let at: Vec<(f64, f64)> = looks
            .iter()
            .map(|&(bearing, elevation)| (self.x(bearing), self.y(elevation)))
            .collect();
        for run in at.chunk_by(|a, b| (a.0 - b.0).abs() < self.w() / 2.0) {
            dots.curve(run.iter().copied(), dash, p, c);
        }
        !at.is_empty()
    }

    /// The ruled elevations, a dot every four columns, above the skyline.
    fn grid(&self, dots: &mut Dots, ground: &[u16], c: Color) {
        for el in GRID_DEG {
            let y = self.y(el).round() as i64;
            for x in (0..self.w() as i64).step_by(8) {
                let top = self.h() as i64 - i64::from(ground[x as usize / 2].div_ceil(8)) * 4;
                if y < top {
                    dots.set(x, y, P_GRID, c);
                }
            }
        }
    }

    /// How high the never-heard sky stands in each column, in eighths of a
    /// row: up to the lowest elevation heard from any bearing in it, 0 where
    /// nothing has been heard at all.
    fn ground(&self, horizon: &[Option<f32>]) -> Vec<u16> {
        (0..self.plot.width)
            .map(|col| {
                let low = [0.0, 1.0]
                    .into_iter()
                    .filter_map(|half| {
                        let bearing = self.bearing_at(f64::from(col) * 2.0 + half);
                        horizon[bearing as usize % horizon.len()]
                    })
                    .reduce(f32::min);
                low.map_or(0, |low| {
                    (lift(f64::from(low)) * f64::from(self.plot.height) * 8.0) as u16
                })
            })
            .collect()
    }

    /// The skyline, solid: whole cells as background, so a name standing on
    /// it stays on it, and the top of each column to an eighth of a row.
    fn skyline(&self, buf: &mut Buffer, ground: &[u16], c: Color) {
        for (x, &eighths) in (self.plot.x..).zip(ground) {
            let full = eighths / 8;
            for row in 0..full {
                buf[(x, self.plot.bottom() - 1 - row)].set_bg(c);
            }
            if let Some(top) = self.top(eighths) {
                buf[(x, top)]
                    .set_char(EIGHTHS[usize::from(eighths % 8)])
                    .set_fg(c);
            }
        }
    }

    /// The same for each bearing by itself.
    fn skyline_in_pixels(&self, ink: &mut dyn Ink, horizon: &[Option<f32>], c: Color) {
        let each = 360.0 / horizon.len() as f64;
        for (i, low) in horizon.iter().enumerate() {
            let Some(low) = low else { continue };
            let from = self.x(i as f64 * each);
            let to = (from + self.w() / horizon.len() as f64).min(self.w());
            let top = self.h() * (1.0 - lift(f64::from(*low)));
            if top < self.h() {
                ink.block((from, self.h()), (to, top), c);
            }
        }
    }

    /// The row of a column's part-filled cell, where it has one.
    fn top(&self, eighths: u16) -> Option<u16> {
        let up = eighths / 8;
        (!eighths.is_multiple_of(8) && up < self.plot.height).then(|| self.plot.bottom() - 1 - up)
    }

    /// Where a line or a name was written over the skyline's top, it stands
    /// on ground if those cells were mostly ground: decided for the whole
    /// name at once, so its background is never patched. On a picture what
    /// was written on the ground under the top stands on it too.
    fn mend(&self, buf: &mut Buffer, ground: &[u16], pictured: bool, c: Color) {
        if pictured {
            for (x, &eighths) in (self.plot.x..).zip(ground) {
                for row in 0..eighths / 8 {
                    let cell = &mut buf[(x, self.plot.bottom() - 1 - row)];
                    if !Canvas::seen_through(cell) {
                        cell.set_bg(c);
                    }
                }
            }
        }
        let over: Vec<(u16, Option<u16>, u16)> = (self.plot.x..)
            .zip(ground)
            .map(|(x, &eighths)| {
                let part = eighths % 8;
                let top = self.top(eighths).filter(|&row| {
                    let cell = &buf[(x, row)];
                    if pictured {
                        !Canvas::seen_through(cell)
                    } else {
                        cell.symbol() != EIGHTHS[usize::from(part)].to_string()
                    }
                });
                (x, top, part)
            })
            .collect();
        for run in over.chunk_by(|a, b| a.1 == b.1) {
            let Some(row) = run[0].1 else { continue };
            let filled: usize = run.iter().map(|r| usize::from(r.2)).sum();
            if filled >= run.len() * 4 {
                for &(x, ..) in run {
                    buf[(x, row)].set_bg(c);
                }
            }
        }
    }

    /// The chosen aircraft's tail: each resolved position at the height it
    /// had then, joined; a point with no height is left out rather than
    /// drawn at today's, and a silence is left open rather than drawn
    /// across.
    fn tail(&self, dots: &mut Dots, home: (f64, f64), p: &Plane, c: Color) {
        for run in super::runs(&p.path) {
            let looks: Vec<(f64, f64)> = run
                .iter()
                .filter_map(|point| {
                    let l = sky::look(
                        home,
                        (point.latitude_deg, point.longitude_deg),
                        f64::from(point.feet?) * 0.3048,
                    );
                    Some((l.bearing_deg, l.elevation_deg))
                })
                .collect();
            self.trace(dots, &looks, None, P_TAIL, c);
        }
    }

    /// The chosen aircraft's course ahead, dashed, if it holds it, until
    /// it sinks below the horizon. Whether it was drawn.
    fn ahead(&self, dots: &mut Dots, home: (f64, f64), p: &Plane, c: Color) -> bool {
        let Some(course) = super::Course::of(home, p) else {
            return false;
        };
        let steps = (AHEAD_S / AHEAD_STEP_S) as u32;
        let looks: Vec<(f64, f64)> = (1..=steps)
            .map(|i| course.at(f64::from(i) * AHEAD_STEP_S))
            .take_while(|l| l.elevation_deg >= 0.0)
            .map(|l| (l.bearing_deg, l.elevation_deg))
            .collect();
        self.trace(dots, &looks, Some(super::DASH), P_AHEAD, c)
    }

    /// A dotted line from the chosen aircraft down to its bearing.
    fn hairline(&self, dots: &mut Dots, bearing: f64, elevation: f64, c: Color) {
        let x = self.x(bearing) as i64;
        let from = self.y(elevation).round() as i64 + 3;
        for y in (from..self.h() as i64).step_by(2) {
            dots.set(x, y, P_HAIR, c);
        }
    }

    /// The elevations in the gutter, each on its own row.
    fn elevations(&self, buf: &mut Buffer, taken: &mut Taken, style: Style) {
        let area = Rect::new(self.plot.x - GUTTER, self.plot.y, GUTTER, self.plot.height);
        for el in GRID_DEG {
            let (_, row) = self.cell(0.0, self.y(el).round());
            let x = i32::from(area.x);
            if taken.free(x, i32::from(row), GUTTER as usize) {
                put(buf, area, area.x, row, &format!("{:>3.0}° ", el), style);
                taken.take(x, i32::from(row), GUTTER as usize);
            }
        }
    }

    /// The bearings along the bottom: the eight compass points, and the
    /// degrees between them where there is room.
    fn bearings(
        &self,
        buf: &mut Buffer,
        inner: Rect,
        taken: &mut Taken,
        quiet: Style,
        loud: Style,
    ) {
        let row = inner.bottom() - 1;
        let per_degree = f64::from(self.plot.width) / 360.0;
        let step = if per_degree * 15.0 >= 6.0 {
            15
        } else if per_degree * 45.0 >= 5.0 {
            45
        } else {
            90
        };
        // The compass points first, so they win any crowding.
        let mut marks: Vec<u32> = (0..360).step_by(step).collect();
        marks.sort_by_key(|b| b % 45 != 0);
        for b in marks {
            let (text, style) = if b % 45 == 0 {
                (sphere::compass(f64::from(b)).to_string(), loud)
            } else {
                (format!("{b}°"), quiet)
            };
            let w = text.chars().count() as i32;
            let (col, _) = self.cell(self.x(f64::from(b)), 0.0);
            let x = i32::from(col) - (w - 1) / 2;
            if x >= i32::from(self.plot.x) && taken.free(x - 1, i32::from(row), w as usize + 2) {
                put(buf, inner, x as u16, row, &text, style);
                taken.take(x, i32::from(row), w as usize);
            }
        }
    }

    /// `unknown` in each run of bearings nothing has been heard through,
    /// where it fits.
    fn unknown(&self, buf: &mut Buffer, taken: &mut Taken, horizon: &[Option<f32>], style: Style) {
        let row = self.plot.bottom() - 1;
        let blank = |col: u16| {
            let x = f64::from(col) * 2.0 + 1.0;
            horizon[self.bearing_at(x) as usize % horizon.len()].is_none()
        };
        let mut col = 0;
        while col < self.plot.width {
            if !blank(col) {
                col += 1;
                continue;
            }
            let start = col;
            while col < self.plot.width && blank(col) {
                col += 1;
            }
            let run = col - start;
            if run >= 9 {
                let x = self.plot.x + start + (run - 7) / 2;
                if taken.free(i32::from(x), i32::from(row), 7) {
                    put(buf, self.plot, x, row, "unknown", style);
                    taken.take(i32::from(x), i32::from(row), 7);
                }
            }
        }
    }

    /// The sun, where it is above the horizon: its bearing is the great
    /// circle's toward the point it stands over.
    fn sun(&self, buf: &mut Buffer, home: (f64, f64), taken: &mut Taken, style: Style) {
        let unix = super::clock().unix_ms as f64 / 1000.0;
        let under = sun::subsolar(unix);
        let elevation = sun::altitude_deg(under, home);
        if elevation < 0.0 {
            return;
        }
        let bearing = sphere::bearing_deg(home, under);
        let (x, y) = self.cell(self.x(bearing), self.y(elevation));
        let (x, y) = (i32::from(x), i32::from(y));
        if taken.free(x, y, 1) {
            put(buf, self.plot, x as u16, y as u16, "☼", style);
            taken.take(x, y, 1);
            if taken.free(x + 1, y, 4) {
                put(buf, self.plot, x as u16 + 2, y as u16, "sun", style);
                taken.take(x + 1, y, 4);
            }
        }
    }

    /// What the dots mean, at the top right, as far as it fits.
    fn legend(&self, buf: &mut Buffer, taken: &mut Taken, shaded: bool, ahead: bool, style: Style) {
        let mut parts = Vec::new();
        if ahead {
            parts.push(format!("⠒ ahead, {FORECAST}"));
        }
        if shaded {
            parts.push("shaded: never heard from that low".to_string());
        }
        let text = parts.join("   ");
        let w = text.chars().count() as u16;
        if w == 0 || w + 2 > self.plot.width {
            return;
        }
        let x = self.plot.right() - w - 1;
        let y = self.plot.y;
        if taken.free(i32::from(x) - 1, i32::from(y), usize::from(w) + 1) {
            put(buf, self.plot, x, y, &text, style);
            taken.take(i32::from(x), i32::from(y), usize::from(w));
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::ui::panels::radio::adsb::sample;

    fn text(lines: &[String]) -> String {
        lines.join("\n")
    }

    fn draw(m: &crate::state::SdrMetrics, w: u16, h: u16) -> Vec<String> {
        crate::ui::fixture::draw(AdsbSkyPanel, w, h, m)
    }

    /// The scale: the horizon at the bottom, straight up at the top, and
    /// a degree above the horizon an eighth of the way up already.
    #[test]
    fn a_click_on_a_mark_or_beside_it_picks_that_aircraft() {
        let _clock = sample::at_noon();
        let m = sample::busy();
        let view = crate::ui::View::of(&m);
        let inner = Rect::new(1, 1, 189, 15);
        let sky = Sky::of(inner, &view);
        let planes = super::super::aircraft(&view).readings.aircraft;
        let ryr = planes.iter().find(|p| p.name() == "RYR8KX").unwrap();
        let l = ryr.look.value().unwrap();
        let (x, y) = sky.cell(sky.x(l.bearing_deg), sky.y(l.elevation_deg));
        let hit = |c, r| AdsbSkyPanel.hit(inner, crate::ui::panel::Bond::None, c, r, &view, false);
        let ryr_at = Some(crate::ui::panel::Target::Aircraft(ryr.address()));
        assert_eq!(hit(x, y), ryr_at);
        assert_eq!(hit(x + 4, y), ryr_at, "on its name");
        assert_eq!(hit(inner.x + 1, inner.y), None, "the empty sky");
    }

    #[test]
    fn the_low_sky_has_the_rows() {
        assert_eq!(lift(0.0), 0.0);
        assert_eq!(lift(90.0), 1.0);
        assert_eq!(lift(-3.0), 0.0);
        assert!(lift(1.0) > 0.12 && lift(1.0) < 0.14);
        assert!(lift(5.0) > 0.25 && lift(5.0) < 0.3);
    }

    /// Every placed aircraft at the three sizes the screen is drawn at, the
    /// chosen one named with where to look.
    #[test]
    fn the_busy_sky_is_drawn_at_every_size() {
        let _clock = sample::at_noon();
        let m = sample::busy();
        for (w, h) in [(191u16, 17u16), (152, 17), (100, 13)] {
            let all = text(&draw(&m, w, h));
            assert!(all.contains("WZZ2417"), "{w}x{h}\n{all}");
            assert!(all.contains("42° 12.1 km"), "{w}x{h}\n{all}");
            assert!(all.contains("the middle is S"), "{w}x{h}\n{all}");
            assert!(all.contains(" N "), "{w}x{h}\n{all}");
        }
    }

    /// The chosen aircraft's course ahead is drawn and said to be a
    /// forecast.
    #[test]
    fn the_course_ahead_is_labelled_a_forecast() {
        let _clock = sample::at_noon();
        let all = text(&draw(&sample::busy(), 191, 17));
        assert!(all.contains(FORECAST), "{all}");
    }

    /// The sun stands at its own bearing and height for the moment.
    #[test]
    fn the_sun_is_in_the_sky_by_day() {
        let _clock = sample::at_noon();
        assert!(text(&draw(&sample::busy(), 191, 17)).contains("☼ sun"));
    }

    /// A bearing nothing has been heard through says so; one that has been
    /// is shaded under its lowest elevation.
    #[test]
    fn an_unheard_bearing_says_unknown() {
        let _clock = sample::at_noon();
        let all = text(&draw(&sample::busy(), 191, 17));
        assert!(all.contains("unknown"), "{all}");
        assert!(all.contains("shaded: never heard from that low"), "{all}");
    }

    /// The skyline stands only where something has been heard: the east,
    /// never heard through, has none.
    #[test]
    fn the_skyline_stands_only_where_something_was_heard() {
        let m = sample::busy();
        let view = crate::ui::View::of(&m);
        let sky = Sky::of(Rect::new(1, 1, 189, 15), &view);
        let ground = sky.ground(&m.adsb.horizon);
        let at = |bearing: f64| ground[(sky.x(bearing) / 2.0) as usize];
        assert_eq!(at(115.0), 0);
        assert!(at(180.0) > 0);
        assert!(at(30.0) > at(150.0), "the buildings to the north");
    }

    /// Turned to face north, the north is in the middle and the title says
    /// so.
    #[test]
    fn turned_north_the_north_is_in_the_middle() {
        let _clock = sample::at_noon();
        let mut m = sample::busy();
        m.adsb.view.facing_deg = 0;
        let lines = draw(&m, 191, 17);
        assert!(lines[0].contains("the middle is N"), "{}", lines[0]);
        let axis = &lines[lines.len() - 2];
        let mid = axis.chars().count() / 2;
        let around: String = axis.chars().skip(mid - 4).take(8).collect();
        assert!(around.contains('N'), "{axis}");
    }

    /// No station position: no sky, and the reason with where to set it.
    #[test]
    fn without_a_station_the_sky_says_where_to_set_one() {
        let mut m = sample::busy();
        m.home = Default::default();
        let all = text(&draw(&m, 191, 17));
        assert!(all.contains("Options › Station"), "{all}");
        assert!(!all.contains('☼'), "{all}");
    }

    /// Nothing heard yet: the sky is drawn empty and says it is listening.
    #[test]
    fn an_empty_sky_says_it_is_listening() {
        let _clock = sample::at_noon();
        let mut m = sample::busy();
        m.adsb.tracks.clear();
        let all = text(&draw(&m, 100, 13));
        assert!(all.contains("No aircraft heard yet"), "{all}");
    }

    /// A position past its freshness is drawn hollow, where it was.
    #[test]
    fn a_dated_position_is_drawn_hollow() {
        let _clock = sample::at_noon();
        let m = sample::busy();
        let planes = crate::engine::view::adsb::aircraft(&m, super::super::clock())
            .readings
            .aircraft;
        assert!(planes
            .iter()
            .any(|p| p.position.value().is_some_and(|pos| !pos.fresh)));
        assert!(text(&draw(&m, 191, 17)).contains('◇'));
    }

    /// The skyline, the tails and the marks are the picture; the names and
    /// the scale are where they are in characters.
    #[test]
    fn in_pixels_the_words_stay_where_they_are() {
        let _clock = sample::at_noon();
        let m = sample::busy();
        for (w, h) in [(191u16, 17u16), (100, 13)] {
            let (pixels, places) = crate::ui::fixture::on_canvas(AdsbSkyPanel, w, h, &m);
            assert_eq!(places.len(), 1);
            let row = |y: u16| -> Vec<char> {
                let cell = |x| pixels[(x, y)].symbol().chars().next().unwrap_or(' ');
                (0..w).map(cell).collect()
            };
            for (y, line) in draw(&m, w, h).iter().enumerate() {
                let drawn = row(y as u16);
                for (x, c) in line.chars().enumerate() {
                    if c.is_ascii_alphanumeric() {
                        assert_eq!(drawn[x], c, "{w}x{h} at {x},{y}: {line}");
                    }
                }
            }
        }
    }
}
