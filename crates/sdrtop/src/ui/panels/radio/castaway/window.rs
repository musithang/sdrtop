// SPDX-License-Identifier: GPL-3.0-or-later
// Copyright (C) 2026 MusiThang <viktor.laszlo92@protonmail.com>

//! WINDOW: which way the aerial sees, from what came in and no compass, and
//! the share heard each way round it. Said once satellites have flown past
//! on every side: a side nobody has flown past is not a side that is shut.

use ratatui::{buffer::Buffer, layout::Rect, Frame};

use super::{at, big, night, not_yet, Inks, Stand};
use crate::engine::view::castaway::{against, Against, Turned, Window};
use crate::geo::sphere::compass;
use crate::ui::panel::{Panel, PanelChrome};
use crate::ui::widgets::dots::Dots;

pub struct CastawayWindowPanel(pub Stand);

/// The rose's cells.
const ROSE: (u16, u16) = (18, 9);

impl Panel for CastawayWindowPanel {
    fn name(&self) -> &'static str {
        match self.0 {
            Stand::Aside => "castaway_window",
            Stand::Under => "castaway_window_under",
        }
    }

    fn reads_spectrum(&self) -> bool {
        false
    }

    fn min_size(&self) -> (u16, u16) {
        (40, 6)
    }

    fn column_width(&self, body: u16) -> Option<u16> {
        Some(if body >= super::WIDE { 47 } else { 0 })
    }

    fn column_height(&self, column: u16) -> Option<u16> {
        super::rows(column)
    }

    fn beside_width(&self, screen: u16) -> Option<u16> {
        // The panorama says the way itself where there is no room.
        Some(match self.0 {
            Stand::Aside => 46,
            Stand::Under if screen >= 140 => 44,
            Stand::Under => 0,
        })
    }

    fn shown_on(&self, screen: Rect) -> bool {
        self.0.on(screen)
    }

    fn chrome(&self, _state: &crate::ui::View<'_>) -> PanelChrome {
        super::chrome("Window")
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
        let night = night(state);
        let text = Rect {
            width: if inner.width >= 24 + ROSE.0 && inner.height > ROSE.1 {
                inner.width - ROSE.0 - 1
            } else {
                inner.width
            },
            ..inner
        };
        match night.window.value() {
            None if night.place.value().is_none() => {
                let why = "needs the place first, then satellites on every side.";
                not_yet(buf, inner, "not yet", why, &inks);
                return;
            }
            None => {
                let why = night.window.absent().unwrap_or_default();
                not_yet(buf, text, "not yet", why, &inks);
            }
            Some(w) => {
                let area = super::place::lowered(text, 9);
                match w.bearing_deg.zip(w.within_deg) {
                    Some((b, within)) => {
                        let digits = format!("{:.0}", b.rem_euclid(360.0).round() % 360.0);
                        let x = big(buf, area, 1, 0, &digits, inks.hi);
                        at(buf, area, x, 0, "°", inks.hi);
                        let way = format!("{}  ± {within:.0}°", compass(b));
                        at(buf, area, 1, 3, &way, inks.strong);
                    }
                    None => {
                        at(buf, area, 1, 0, "all round", inks.hi);
                        at(buf, area, 1, 2, "no side is shut", inks.value);
                    }
                }
                let (lines, ink) = match against(&state.castaway) {
                    Some(a) => (since(&a), inks.value),
                    None => (
                        ["from what came in,".into(), "no compass".into()],
                        inks.quiet,
                    ),
                };
                at(buf, area, 1, 5, &lines[0], inks.quiet);
                at(buf, area, 1, 6, &lines[1], ink);
                at(buf, area, 1, 8, "rose: share heard", inks.quiet);
            }
        }
        if text.width < inner.width {
            let bearing = night.window.value().and_then(|w| w.bearing_deg);
            rose(buf, inner, state, bearing, theme);
        }
    }
}

/// The kept sky's way, and whether it has turned since.
fn since(a: &Against) -> [String; 2] {
    let was = match a.window {
        Some((b, within)) => format!("was {b:.0}° {} ± {within:.0}°", compass(b)),
        None => "had no one way then".into(),
    };
    let turned = match a.turned {
        Turned::Unknown => "not to be compared".into(),
        Turned::Unsure => "no turn to be sure of".into(),
        Turned::By(d) if d > 0.0 => format!("turned {d:.0}° clockwise"),
        Turned::By(d) => format!("{:.0}° anticlockwise", -d),
    };
    [was, turned]
}

/// The window in a few words.
pub(super) fn said(w: &Window) -> String {
    match w.bearing_deg.zip(w.within_deg) {
        Some((b, within)) => format!("{b:.0}° {} ± {within:.0}°", compass(b)),
        None => "all round".into(),
    }
}

/// The share heard each ten degrees round, north up; a way nobody has flown
/// past yet is a gap in the rim.
fn rose(
    buf: &mut Buffer,
    inner: Rect,
    state: &crate::ui::View<'_>,
    bearing: Option<f64>,
    theme: &crate::Theme,
) {
    let Some(shares) = state
        .castaway
        .answer
        .as_ref()
        .and_then(|a| Some(a.solution.sky.as_ref()?.round()))
    else {
        return;
    };
    let (w, h) = ROSE;
    let area = Rect::new(inner.right() - w - 1, inner.y + 1, w, h);
    let mut dots = Dots::parted(w.into(), h.into());
    let (r, middle) = (17.0, (f64::from(w), f64::from(h) * 2.0));
    let out = |deg: f64, d: f64| {
        let (s, c) = deg.to_radians().sin_cos();
        (middle.0 + d * s, middle.1 - d * c)
    };
    for (k, share) in shares.iter().enumerate() {
        let Some(share) = share else { continue };
        for part in 0..5 {
            let deg = k as f64 * 10.0 + 1.0 + f64::from(part) * 2.0;
            dots.point(out(deg, r), 1, theme.map_grid);
            let to = 2.0 + (r - 2.0) * share;
            dots.curve([out(deg, 2.0), out(deg, to)], None, 2, theme.border_default);
        }
    }
    if let Some(b) = bearing {
        dots.curve([middle, out(b, r)], None, 3, theme.value_hi);
    }
    dots.render(buf, area);
    let north = Inks::of(theme).strong;
    at(buf, inner, area.x - inner.x + w / 2, 0, "N", north);
}

#[cfg(test)]
mod tests {
    use super::super::sample;
    use super::*;
    use crate::ui::fixture::draw;

    #[test]
    fn the_window_says_how_many_bearings_are_missing() {
        let (m, _clock) = sample::after(1.0);
        let text = draw(CastawayWindowPanel(Stand::Aside), 47, 12, &m).join(" ");
        assert!(text.contains("not yet") && text.contains("36"), "{text}");
        assert!(!text.contains('±'), "{text}");
    }

    #[test]
    fn a_window_says_its_way_and_how_far_off() {
        let (m, _clock) = sample::after(3.0);
        let text = draw(CastawayWindowPanel(Stand::Aside), 47, 12, &m).join("\n");
        assert!(text.contains("± 20°") && text.contains("SW"), "{text}");
    }
}
