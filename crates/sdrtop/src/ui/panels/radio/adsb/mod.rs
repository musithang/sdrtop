// SPDX-License-Identifier: GPL-3.0-or-later
// Copyright (C) 2026 MusiThang <viktor.laszlo92@protonmail.com>

//! The ADS-B screen's four panels, and what they share.
//!
//! - [`sky`]: the horizon unrolled, every aircraft where to look for it.
//! - [`passes`]: a lane each, when each comes closest and how high, the
//!   forecast labelled as one.
//! - [`map`]: north up, the station in the middle, the rings and airports.
//! - [`card`]: the chosen aircraft, every field with its age.
//!
//! All four read the same readings ([`aircraft`]) and the same choice
//! (`state.adsb.view.selected`), so no two can be about different aircraft.

pub mod card;
pub mod map;
pub mod passes;
#[cfg(test)]
pub(crate) mod sample;
pub mod sky;

pub use card::AdsbCardPanel;
pub use map::AdsbMapPanel;
pub use passes::AdsbPassesPanel;
pub use sky::AdsbSkyPanel;

use ratatui::{buffer::Buffer, layout::Rect, style::Style, text::Span, widgets::Paragraph, Frame};

use crate::engine::view::adsb::{Adsb, Aircraft, PathPoint, Plane};
use crate::engine::view::{Clock, Group};

/// The body width from which the card stands beside the passes.
pub(crate) const CARD_FROM: u16 = 150;
/// The body width from which the map stands beside them too.
pub(crate) const MAP_FROM: u16 = 185;

/// The engine's aircraft, as of [`clock`].
pub(crate) fn aircraft(state: &crate::ui::View<'_>) -> Group<Aircraft> {
    crate::engine::view::adsb::aircraft(state, clock())
}

/// The aircraft the screen is about: the one chosen while it is still
/// heard, else the first in the screen's order, the next to come closest.
/// The choice is by address, so it survives the list's reordering.
pub(crate) fn chosen<'a>(state: &crate::ui::View<'_>, planes: &'a [Plane]) -> Option<&'a Plane> {
    let at = state.adsb.view.selected;
    at.and_then(|at| planes.iter().find(|p| p.address() == at))
        .or_else(|| planes.first())
}

/// [`chosen`], from the engine's readings.
pub(crate) fn selected(state: &crate::ui::View<'_>) -> Option<Plane> {
    let planes = aircraft(state).readings.aircraft;
    chosen(state, &planes).cloned()
}

/// How high on the SKY's scale, 0 at the horizon to 1 straight up: the
/// elevation squeezed toward the zenith, `(el / 90) ^ 0.45`, so the low sky,
/// where nearly every aircraft is, has most of the rows. Below the horizon
/// is the horizon. The PASSES bars are on the same scale.
pub(crate) fn lift(elevation_deg: f64) -> f64 {
    (elevation_deg.clamp(0.0, 90.0) / 90.0).powf(0.45)
}

/// The straight course the forecast is made from: a fresh position, its
/// ground track and speed, its height and climb. Only where the engine
/// gave a closest point, so the SKY's dashed path and the PASSES lanes are
/// drawn from exactly the cases the forecast is.
pub(crate) struct Course {
    east_km: f64,
    north_km: f64,
    track_deg: f64,
    knots: f64,
    feet: f64,
    climb_fpm: f64,
    /// How old the position is, seconds: the course runs from there.
    age_s: f64,
}

impl Course {
    pub(crate) fn of(home: (f64, f64), p: &Plane) -> Option<Self> {
        p.closest.value()?;
        let pos = p.position.value()?;
        let course = p.course.value()?;
        let speed = p.ground_speed.value()?;
        let height = p.height.value()?;
        let (east_km, north_km) =
            crate::geo::sky::east_north(home, (pos.latitude_deg, pos.longitude_deg));
        Some(Self {
            east_km,
            north_km,
            track_deg: course.degrees,
            knots: speed.knots,
            feet: f64::from(height.feet),
            climb_fpm: p
                .climb
                .value()
                .map_or(0.0, |c| f64::from(c.feet_per_minute)),
            age_s: pos.age_s,
        })
    }

    /// Where it will be `in_s` seconds from now, km east and north of the
    /// station, if it holds its course.
    pub(crate) fn ahead_km(&self, in_s: f64) -> (f64, f64) {
        crate::geo::sky::ahead(
            self.east_km,
            self.north_km,
            self.track_deg,
            self.knots,
            self.age_s + in_s,
        )
    }

    /// Where to look `in_s` seconds from now, if it holds its course.
    pub(crate) fn at(&self, in_s: f64) -> crate::geo::sky::Look {
        let since = self.age_s + in_s;
        let (e, n) = crate::geo::sky::ahead(
            self.east_km,
            self.north_km,
            self.track_deg,
            self.knots,
            since,
        );
        let feet = (self.feet + self.climb_fpm * since / 60.0).max(0.0);
        crate::geo::sky::look_at(e, n, feet * 0.3048)
    }
}

/// The dashes of a course ahead, dots lit and skipped, on the SKY and the
/// MAP alike.
pub(crate) const DASH: (usize, usize) = (2, 3);

/// A silence longer than this breaks an aircraft's track, seconds: where it
/// flew meanwhile was not heard, so no line is drawn there.
const SILENCE_S: f64 = 20.0;

/// Faster than any airliner by three, km a second: two positions further
/// apart than this allows were not flown between, one of them is wrong.
const TOO_FAST_KM_S: f64 = 1.0;

/// The track in the runs it was heard in and could have been flown in.
pub(crate) fn runs(path: &[PathPoint]) -> impl Iterator<Item = &[PathPoint]> {
    path.chunk_by(|a, b| {
        let apart_s = (a.age_s - b.age_s).abs();
        let km = crate::geo::sphere::distance_km(
            (a.latitude_deg, a.longitude_deg),
            (b.latitude_deg, b.longitude_deg),
        );
        apart_s <= SILENCE_S && km <= 1.0 + apart_s * TOO_FAST_KM_S
    })
}

/// A distance as the screen writes it: tenths of a kilometre near, whole
/// kilometres from twenty.
pub(crate) fn km(distance_km: f64) -> String {
    if distance_km < 20.0 {
        format!("{distance_km:.1} km")
    } else {
        format!("{distance_km:.0} km")
    }
}

/// Write `text` at (`x`, `y`), clipped to `area`.
pub(crate) fn put(buf: &mut Buffer, area: Rect, x: u16, y: u16, text: &str, style: Style) {
    if y < area.top() || y >= area.bottom() {
        return;
    }
    for (x, ch) in (x..).zip(text.chars()) {
        if x >= area.left() && x < area.right() {
            buf[(x, y)].set_char(ch).set_style(style);
        }
    }
}

/// The cells already written, so a label never lands on another.
pub(crate) struct Taken {
    area: Rect,
    cells: Vec<bool>,
}

impl Taken {
    pub(crate) fn new(area: Rect) -> Self {
        Self {
            area,
            cells: vec![false; usize::from(area.width) * usize::from(area.height)],
        }
    }

    fn index(&self, x: u16, y: u16) -> Option<usize> {
        let inside = x >= self.area.left()
            && x < self.area.right()
            && y >= self.area.top()
            && y < self.area.bottom();
        inside.then(|| {
            usize::from(y - self.area.y) * usize::from(self.area.width)
                + usize::from(x - self.area.x)
        })
    }

    /// Whether `width` cells from (`x`, `y`) are inside and free.
    pub(crate) fn free(&self, x: i32, y: i32, width: usize) -> bool {
        if x < 0 || y < 0 {
            return false;
        }
        (0..width).all(|i| {
            self.index(x as u16 + i as u16, y as u16)
                .is_some_and(|at| !self.cells[at])
        })
    }

    pub(crate) fn take(&mut self, x: i32, y: i32, width: usize) {
        for i in 0..width as i32 {
            if x + i >= 0 && y >= 0 {
                if let Some(at) = self.index((x + i) as u16, y as u16) {
                    self.cells[at] = true;
                }
            }
        }
    }
}

/// The aircraft a click at (`column`, `row`) lands on, from where each
/// mark is drawn: on its mark or a cell or two off, or on the name that
/// stands right of it; the nearest when two are near.
pub(crate) fn picked(
    column: u16,
    row: u16,
    marks: impl IntoIterator<Item = ((u16, u16), u32)>,
) -> Option<u32> {
    marks
        .into_iter()
        .filter_map(|((x, y), address)| {
            let dx = i32::from(column) - i32::from(x);
            let dy = (i32::from(row) - i32::from(y)).abs();
            let cost = match dy {
                // On the name: nearer than any mark but its own, so a mark
                // a cell off still wins.
                0 if (2..=10).contains(&dx) => 2 + dx / 8,
                0 | 1 => dx.abs() + 2 * dy,
                _ => return None,
            };
            (cost <= 3).then_some((cost, address))
        })
        .min_by_key(|&(cost, _)| cost)
        .map(|(_, address)| address)
}

/// Lines in the middle of `area`, one under another.
pub(crate) fn centred(buf: &mut Buffer, area: Rect, lines: &[&str], style: Style) {
    let top = area.y + area.height.saturating_sub(lines.len() as u16) / 2;
    for (i, line) in lines.iter().enumerate() {
        let w = line.chars().count() as u16;
        let x = area.x + area.width.saturating_sub(w) / 2;
        put(buf, area, x, top + i as u16, line, style);
    }
}

/// The engine's receiver summary, as of [`clock`].
pub(crate) fn receiver(state: &crate::ui::View<'_>) -> Group<Adsb> {
    crate::engine::view::adsb::adsb(state, clock())
}

/// Now, or in a test the moment its sample is of: the sun is placed by the
/// wall clock.
pub(crate) fn clock() -> Clock {
    #[cfg(test)]
    if let Some(at) = CLOCK.with(std::cell::Cell::get) {
        return Clock {
            now: std::time::Instant::now(),
            unix_ms: at,
        };
    }
    Clock::now()
}

#[cfg(test)]
mod tests {
    /// A track is broken where the aircraft was not heard for a while.
    #[test]
    fn a_silence_breaks_the_track() {
        let point = |age_s| super::PathPoint {
            age_s,
            latitude_deg: 47.0,
            longitude_deg: 19.0,
            feet: None,
        };
        let path = [90.0, 89.0, 40.0, 39.0, 38.0].map(point);
        let runs: Vec<usize> = super::runs(&path).map(<[_]>::len).collect();
        assert_eq!(runs, [2, 3]);
    }

    /// Positions no aircraft flies between in the time are not joined.
    #[test]
    fn a_jump_breaks_the_track() {
        let point = |age_s, latitude_deg| super::PathPoint {
            age_s,
            latitude_deg,
            longitude_deg: 14.0,
            feet: None,
        };
        let path = [point(3.0, 31.1), point(2.0, 36.956), point(1.0, 36.954)];
        let runs: Vec<usize> = super::runs(&path).map(<[_]>::len).collect();
        assert_eq!(runs, [1, 2]);
    }

    #[test]
    fn a_click_goes_to_the_nearest_mark_or_the_name_beside_it() {
        let marks = [((10, 5), 1), ((14, 5), 2), ((10, 9), 3)];
        assert_eq!(super::picked(10, 5, marks), Some(1));
        assert_eq!(super::picked(13, 5, marks), Some(2));
        assert_eq!(super::picked(19, 9, marks), Some(3), "its name");
        assert_eq!(super::picked(10, 7, marks), None, "between rows");
        assert_eq!(super::picked(40, 5, marks), None);
    }
}

#[cfg(test)]
thread_local! {
    /// The wall clock a test's sample is of.
    pub(crate) static CLOCK: std::cell::Cell<Option<u64>> = const { std::cell::Cell::new(None) };
}

/// Why nothing is shown, when it is not the sky's fault: the radio stopped,
/// or tuned where ADS-B is not read. `None` while it is listening.
pub(crate) fn not_listening(state: &crate::ui::View<'_>) -> Option<String> {
    if !state.radio.hw_streaming {
        return Some("RX is stopped.".into());
    }
    let (_, detail) = crate::engine::view::adsb::readiness(state.adsb.readiness);
    detail.map(|d| {
        let mut d = d;
        if let Some(first) = d.get_mut(0..1) {
            first.make_ascii_uppercase();
        }
        format!("{d}.")
    })
}

/// One quiet line at the top of `area`.
pub(crate) fn say(f: &mut Frame, area: Rect, text: &str, theme: &crate::Theme) {
    f.render_widget(
        Paragraph::new(Span::styled(
            format!(" {text}"),
            Style::default().fg(theme.label),
        )),
        area,
    );
}
