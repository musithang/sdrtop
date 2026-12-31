// SPDX-License-Identifier: GPL-3.0-or-later
// Copyright (C) 2026 MusiThang <viktor.laszlo92@protonmail.com>

//! WHERE: the place, how far off it may be, and what it is from. Beside it a
//! ring of that size round the place, and every place worked out before,
//! so it is seen whether the answer has settled.
//!
//! Before the third pass it is no place yet, only the ground under a beam
//! that was heard, and it says so.

use ratatui::{buffer::Buffer, layout::Rect, Frame};

use super::{at, long, night, not_yet, when, Inks};
use crate::engine::view::castaway::Spot;
use crate::ui::panel::{Panel, PanelChrome};
use crate::ui::widgets::dots::Dots;

pub struct CastawayPlacePanel;

/// The ring's cells.
const RING: (u16, u16) = (16, 8);

impl Panel for CastawayPlacePanel {
    fn name(&self) -> &'static str {
        "castaway_place"
    }

    fn reads_spectrum(&self) -> bool {
        false
    }

    fn min_size(&self) -> (u16, u16) {
        (40, 5)
    }

    fn column_height(&self, column: u16) -> Option<u16> {
        super::rows(column)
    }

    fn shown_on(&self, screen: Rect) -> bool {
        screen.width >= super::BESIDE
    }

    fn chrome(&self, _state: &crate::ui::View<'_>) -> PanelChrome {
        super::chrome("Where")
    }

    fn render(
        &self,
        f: &mut Frame,
        inner: Rect,
        state: &crate::ui::View<'_>,
        theme: &crate::Theme,
        _focused: bool,
    ) {
        let elsewhere = when::stands(state, f.area().width);
        let buf = f.buffer_mut();
        let inks = Inks::of(theme);
        let night = night(state);
        let time = night.time.value().filter(|_| !elsewhere).map(when::line);
        // The first row is left empty where there are rows for it.
        let area = lowered(inner, 10);
        if let Some(p) = night.place.value() {
            let [lat, lon] = degrees(p.latitude_deg, p.longitude_deg, p.within_km);
            at(buf, area, 1, 0, &lat, inks.hi);
            at(buf, area, 1, 1, &lon, inks.hi);
            at(buf, area, 1, 2, &within(p.within_km), inks.strong);
            let known = format!("{} satellites", night.satellites_known);
            at(
                buf,
                area,
                1,
                4,
                &format!("{} passes", night.passes),
                inks.value,
            );
            at(buf, area, 1, 5, &known, inks.value);
            let row = if area.height > 6 { 6 } else { 3 };
            at(buf, area, 1, row, time.as_deref().unwrap_or(""), inks.value);
            at(buf, area, 1, 7, "no GPS, no orbit file", inks.quiet);
            let c = &state.castaway;
            if let Some((said, begun)) = c.said.first().zip(c.begun) {
                let first = format!("first said after {}", long(said.t - begun));
                at(buf, area, 1, 8, &first, inks.quiet);
            }
            ring(buf, area, state, p, theme);
        } else if let Some(u) = night.under.value() {
            let of = |v: f64, plus, minus| {
                let way = if v < 0.0 { minus } else { plus };
                format!("{:.0}° {way}", v.abs())
            };
            at(buf, area, 1, 0, &of(u.latitude_deg, 'N', 'S'), inks.hi);
            at(buf, area, 1, 1, &of(u.longitude_deg, 'E', 'W'), inks.hi);
            at(buf, area, 1, 2, &within(u.within_km), inks.strong);
            let under = format!("under beam {} of SV {}, no more", u.beam, u.satellite);
            at(buf, area, 1, 4, &under, inks.value);
            at(buf, area, 1, 5, time.as_deref().unwrap_or(""), inks.value);
            let why = night.place.absent().unwrap_or_default();
            let width = usize::from(area.width.saturating_sub(2));
            for (y, line) in (6..).zip(super::wrap(why, width)) {
                at(buf, area, 1, y, &line, inks.quiet);
            }
        } else {
            let why = night.place.absent().unwrap_or_default();
            not_yet(buf, inner, "not yet", why, &inks);
        }
    }
}

/// `area` a row lower where that leaves `rows`.
pub(super) fn lowered(area: Rect, rows: u16) -> Rect {
    if area.height < rows {
        return area;
    }
    Rect {
        y: area.y + 1,
        height: area.height - 1,
        ..area
    }
}

/// How far off, never smaller than it is known.
pub(super) fn within(km: f64) -> String {
    format!("± {:.0} km", km.ceil())
}

/// The decimals of a degree a place this good is worth.
pub(crate) fn decimals(within_km: f64) -> i32 {
    if within_km < 5.0 {
        2
    } else {
        1
    }
}

/// The place in degrees, to as many decimals as it is good for.
pub(super) fn degrees(latitude_deg: f64, longitude_deg: f64, within_km: f64) -> [String; 2] {
    let places = decimals(within_km) as usize;
    let of = |v: f64, plus, minus| {
        let way = if v < 0.0 { minus } else { plus };
        format!("{:.places$}° {way}", v.abs())
    };
    [of(latitude_deg, 'N', 'S'), of(longitude_deg, 'E', 'W')]
}

/// The place in a line.
pub(super) fn said(p: &Spot) -> String {
    let [lat, lon] = degrees(p.latitude_deg, p.longitude_deg, p.within_km);
    format!("{lat}  {lon}  {}", within(p.within_km))
}

/// The ring of how far off it may be, and where it was said to be before.
fn ring(buf: &mut Buffer, area: Rect, state: &crate::ui::View<'_>, p: &Spot, theme: &crate::Theme) {
    let (w, h) = RING;
    if area.width < 26 + w || area.height < h + 1 {
        return;
    }
    let box_ = Rect::new(area.right() - w - 1, area.y, w, h);
    let mut dots = Dots::parted(w.into(), h.into());
    let middle = (f64::from(w), f64::from(h) * 2.0);
    let r = 13.0;
    let round = (0..=72).map(|k| {
        let (s, c) = (f64::from(k) * 5.0).to_radians().sin_cos();
        (middle.0 + r * s, middle.1 - r * c)
    });
    dots.curve(round, None, 1, theme.border_default);
    let km = 111.2 / p.within_km * r;
    let east = p.latitude_deg.to_radians().cos();
    for said in state.castaway.said.iter() {
        let x = middle.0 + (said.at.1 - p.longitude_deg) * east * km;
        let y = middle.1 - (said.at.0 - p.latitude_deg) * km;
        dots.set(x as i64, y as i64, 2, theme.border_accent);
    }
    dots.render(buf, box_);
    let text = format!("ring {:.0} km", p.within_km.ceil());
    let x = box_.x + (w - text.len() as u16) / 2 - area.x;
    let style = Inks::of(theme);
    at(buf, area, box_.x - area.x + w / 2, h / 2, "+", style.hi);
    at(buf, area, x, h, &text, style.quiet);
}

#[cfg(test)]
mod tests {
    use super::super::sample;
    use super::*;
    use crate::ui::fixture::draw;

    #[test]
    fn two_kilometres_are_never_written_as_less() {
        let (m, _clock) = sample::after(12.0);
        let text = draw(CastawayPlacePanel, 48, 12, &m).join("\n");
        let said = text.split("± ").nth(1).and_then(|t| t.split(" km").next());
        assert!(said.unwrap().parse::<u32>().unwrap() >= 2, "{text}");
        assert!(text.contains("47.50° N") && text.contains("19.0"), "{text}");
        assert_eq!(within(2.0), "± 2 km");
        assert_eq!(within(2.1), "± 3 km");
    }

    #[test]
    fn before_the_third_pass_it_says_which_beam() {
        let (m, _clock) = sample::after(0.08);
        let text = draw(CastawayPlacePanel, 48, 12, &m).join("\n");
        assert!(
            text.contains("under beam") && text.contains("passes it takes"),
            "{text}"
        );
        assert!(!text.contains("ring"), "{text}");
    }

    #[test]
    fn a_narrow_screen_has_the_time_under_the_place() {
        for hours in [2.0, 0.08] {
            let (mut m, _clock) = sample::after(hours);
            let without = draw(CastawayPlacePanel, 48, 12, &m).join("\n");
            assert!(!without.contains("UTC"), "{without}");
            sample::tell(&mut m, 0.4);
            let text = draw(CastawayPlacePanel, 48, 12, &m).join("\n");
            assert!(text.contains("21:14:07 UTC  ± 0.1 s"), "{text}");
        }
    }

    /// Calls of two places: no place, and what to do.
    #[test]
    fn a_radio_that_was_moved_is_told_so() {
        let (mut m, _clock) = sample::after(3.0);
        let mut a = crate::state::castaway::Answer::clone(m.castaway.answer.as_ref().unwrap());
        a.solution.place = crate::signal::castaway::Where::Unknown;
        m.castaway.answer = Some(std::sync::Arc::new(a));
        let text = draw(CastawayPlacePanel, 48, 12, &m).join("\n");
        assert!(
            text.contains("no one place fits") && text.contains("was moved"),
            "{text}"
        );
    }
}
