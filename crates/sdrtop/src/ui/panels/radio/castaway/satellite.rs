// SPDX-License-Identifier: GPL-3.0-or-later
// Copyright (C) 2026 MusiThang <viktor.laszlo92@protonmail.com>

//! SATELLITE: where the followed one is, by its orbit: where to look, how far
//! it is and what lies under it. Its number is Iridium's own and not its name
//! in any catalogue, which the calls do not give.

use ratatui::{layout::Rect, Frame};

use super::{at, big, chosen, followed, not_yet, until, Inks};
use crate::geo::sphere::compass;
use crate::ui::panel::{Panel, PanelChrome};

pub struct CastawaySatellitePanel;

impl Panel for CastawaySatellitePanel {
    fn name(&self) -> &'static str {
        "castaway_satellite"
    }

    fn reads_spectrum(&self) -> bool {
        false
    }

    fn min_size(&self) -> (u16, u16) {
        (44, 8)
    }

    fn shown_on(&self, screen: Rect) -> bool {
        screen.width >= super::BESIDE
    }

    fn chrome(&self, state: &crate::ui::View<'_>) -> PanelChrome {
        let chrome = super::chrome("Satellite");
        match chosen(state) {
            Some(n) => chrome.suffix(format!(" {n}")),
            None => chrome,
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
        let buf = f.buffer_mut();
        let inks = Inks::of(theme);
        let Some(s) = followed(state) else {
            not_yet(buf, inner, "none", "no satellite is followed.", &inks);
            return;
        };
        let area = super::place::lowered(inner, 11);
        if let Some(n) = s.now.value() {
            let bearing = format!("{:.0}", n.bearing_deg.round() % 360.0);
            let x = big(buf, area, 1, 0, &bearing, inks.hi);
            at(buf, area, x, 0, "°", inks.hi);
            at(buf, area, x, 2, compass(n.bearing_deg), inks.strong);
            let x = big(
                buf,
                area,
                20,
                0,
                &format!("{:.0}", n.elevation_deg),
                inks.hi,
            );
            at(buf, area, x, 0, "°", inks.hi);
            at(buf, area, x, 2, "up", inks.strong);
            let goes = if n.coming_km_s >= 0.0 {
                "coming"
            } else {
                "going"
            };
            let rows = [
                (
                    "away",
                    format!(
                        "{:.0} km, {goes} at {:.1} km/s",
                        n.range_km,
                        n.coming_km_s.abs()
                    ),
                ),
                ("over", over(n.latitude_deg, n.longitude_deg)),
                ("height", format!("{:.0} km", n.height_km)),
                (
                    "sets",
                    s.pass
                        .value()
                        .map_or(String::new(), |p| format!("in {}", until(p.sets_in_s))),
                ),
            ];
            for (y, (name, value)) in (4..).zip(rows) {
                at(buf, area, 1, y, name, inks.quiet);
                at(buf, area, 9, y, &value, inks.value);
            }
        } else {
            let why = s.now.absent().unwrap_or_default();
            at(buf, area, 1, 0, why, inks.hi);
            let next = match s.next.value() {
                Some(n) => format!("comes up in {}", until(n.in_s)),
                None => s.next.absent().unwrap_or_default().to_string(),
            };
            at(buf, area, 1, 2, &next, inks.value);
            if let Some(ago) = s.heard_ago_s.value() {
                let heard = format!("last heard {} ago", super::short(*ago));
                at(buf, area, 1, 3, &heard, inks.quiet);
            }
        }
        let note = "The number is Iridium's own for it.";
        at(buf, area, 1, 9, note, inks.quiet);
    }
}

/// A place on the ground, as finely as a call gives it.
pub(super) fn over(lat: f64, lon: f64) -> String {
    let of = |v: f64, plus, minus| {
        let way = if v < 0.0 { minus } else { plus };
        format!("{:5.1}° {way}", v.abs())
    };
    format!("{} {}", of(lat, 'N', 'S'), of(lon, 'E', 'W'))
}

#[cfg(test)]
mod tests {
    use super::super::sample;
    use super::*;
    use crate::ui::fixture::draw;

    #[test]
    fn the_number_is_said_to_be_iridiums_own() {
        let (m, _clock) = sample::following(3.0);
        let text = draw(CastawaySatellitePanel, 46, 12, &m).join("\n");
        assert!(text.contains("Iridium's own"), "{text}");
        assert!(text.contains("km/s") && text.contains("sets"), "{text}");
    }

    #[test]
    fn one_that_has_set_says_when_it_comes_again() {
        let (mut m, _clock) = sample::after(3.0);
        let set = super::super::sample::one(&m, |s| {
            s.now.absent() == Some("under the horizon") && s.next.value().is_some()
        });
        m.castaway.view.selected = Some(set);
        let text = draw(CastawaySatellitePanel, 46, 12, &m).join("\n");
        assert!(text.contains("under the horizon"), "{text}");
        assert!(text.contains("comes up in"), "{text}");
    }
}
