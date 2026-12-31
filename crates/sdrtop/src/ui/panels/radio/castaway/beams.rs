// SPDX-License-Identifier: GPL-3.0-or-later
// Copyright (C) 2026 MusiThang <viktor.laszlo92@protonmail.com>

//! BEAMS: where the 48 beams of a satellite lie on the ground under it, each
//! drawn once three calls have named it, with up the way it flies.
//!
//! **The lit one is the beam heard, and is not called the one you are
//! under**: strong beams come in from their sides, and most of the time
//! another one is nearer.

use ratatui::{buffer::Buffer, layout::Rect, style::Style, Frame};

use super::{at, followed, not_yet, Inks};
use crate::engine::view::satellite::Satellite;
use crate::signal::castaway::beams::BEAMS;
use crate::ui::panel::{Panel, PanelChrome};
use crate::ui::panels::radio::adsb::put;
use crate::ui::widgets::dots::Dots;

pub struct CastawayBeamsPanel;

/// The outermost beam's far edge from under the satellite, about.
const OUT_KM: f64 = 1700.0;
/// The circle a beam is drawn as: small enough to stand apart.
const BEAM_KM: f64 = 170.0;

impl Panel for CastawayBeamsPanel {
    fn name(&self) -> &'static str {
        "castaway_beams"
    }

    fn reads_spectrum(&self) -> bool {
        false
    }

    fn min_size(&self) -> (u16, u16) {
        (30, 8)
    }

    fn shown_on(&self, screen: Rect) -> bool {
        screen.width >= super::BESIDE
    }

    fn chrome(&self, _state: &crate::ui::View<'_>) -> PanelChrome {
        super::chrome("Beams").suffix(" · on the ground under it")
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
        if s.beams.value().is_none() {
            let why = s.beams.absent().unwrap_or_default();
            not_yet(buf, inner, "not yet", why, &inks);
            return;
        }
        if inner.width >= 24 && inner.height >= 6 {
            draw(buf, inner, &s, theme);
        }
    }
}

/// Where a point so far ahead and to the right falls, in dots.
#[derive(Clone, Copy)]
struct Ground {
    middle: (f64, f64),
    dots_a_km: f64,
}

impl Ground {
    fn within(area: Rect, out_km: f64) -> Self {
        let (w, h) = (f64::from(area.width) * 2.0, f64::from(area.height) * 4.0);
        Self {
            middle: (w / 2.0, h / 2.0),
            dots_a_km: (w / 2.0 - 2.0).min(h / 2.0 - 1.0) / out_km,
        }
    }

    fn xy(&self, ahead_km: f64, right_km: f64) -> (f64, f64) {
        (
            self.middle.0 + right_km * self.dots_a_km,
            self.middle.1 - ahead_km * self.dots_a_km,
        )
    }
}

fn draw(buf: &mut Buffer, inner: Rect, s: &Satellite, theme: &crate::Theme) {
    let inks = Inks::of(theme);
    let beams = s.beams.value().map_or(&[][..], Vec::as_slice);
    let last = s.last_beam.value();
    // The words are at the left, or under it where there is no room beside.
    let aside = inner.width >= 2 * inner.height + 26;
    let area = if aside {
        Rect {
            x: inner.x + 22,
            width: inner.width - 22,
            ..inner
        }
    } else {
        Rect {
            height: inner.height - 2,
            ..inner
        }
    };
    let you = s.you.value();
    // While it is low you lie outside of all of them.
    let far = you.map_or(0.0, |y| y.ahead_km.hypot(y.right_km) + 150.0);
    let ground = Ground::within(area, OUT_KM.max(far));
    let named = |beam: u8| {
        let calls = s.pass.value().map_or(&[][..], |p| &p.calls);
        calls.iter().any(|c| c.beam == Some(beam))
    };
    let mut dots = Dots::parted(area.width.into(), area.height.into());
    let mut lit = None;
    for b in beams {
        let (ink, layer) = match last {
            Some(l) if l.beam == b.beam => {
                lit = Some(b);
                (theme.value_hi, 4)
            }
            _ if named(b.beam) => (theme.border_accent, 3),
            _ => (theme.border_dim, 1),
        };
        let ring = (0..=24).map(|k| {
            let (s, c) = (f64::from(k) * 15.0).to_radians().sin_cos();
            ground.xy(b.ahead_km + BEAM_KM * c, b.right_km + BEAM_KM * s)
        });
        dots.curve(ring, None, layer, ink);
    }
    dots.render(buf, area);
    let cell = |(x, y): (f64, f64)| (area.x + (x / 2.0) as u16, area.y + (y / 4.0) as u16);
    let (x, y) = cell(ground.middle);
    put(buf, area, x, y, "◆", inks.value);
    if let Some(b) = lit {
        let (x, y) = cell(ground.xy(b.ahead_km, b.right_km));
        put(
            buf,
            area,
            x.saturating_sub(1),
            y,
            &b.beam.to_string(),
            inks.hi,
        );
    }
    if let Some(p) = you {
        let (x, y) = cell(ground.xy(p.ahead_km, p.right_km));
        let ink = Style::default().fg(theme.status_ok);
        // Its name goes where the picture has room for it.
        let left = x + 5 >= area.right();
        let (from, text) = if left {
            (x.saturating_sub(4), "you ✛")
        } else {
            (x, "✛ you")
        };
        put(buf, area, from, y, text, ink);
    }
    let heard = match last {
        Some(l) => format!("beam {}", l.beam),
        None => "none yet".into(),
    };
    let known = format!("{} of {BEAMS} known", beams.len());
    if aside {
        at(buf, inner, 1, 1, "heard last", inks.quiet);
        at(buf, inner, 1, 2, &heard, inks.hi);
        if let Some(l) = last {
            let ago = format!("{} ago", super::short(l.ago_s));
            at(buf, inner, 1, 3, &ago, inks.value);
        }
        at(buf, inner, 1, 5, &known, inks.value);
        let bright = Style::default().fg(theme.border_accent);
        at(buf, inner, 1, 7, "○", bright);
        at(buf, inner, 3, 7, "heard this pass", inks.quiet);
        at(buf, inner, 1, 8, "◆", inks.value);
        at(buf, inner, 3, 8, "under it", inks.quiet);
        at(buf, inner, 1, 9, "↑", inks.value);
        at(buf, inner, 3, 9, "the way it flies", inks.quiet);
        let not = [
            "Not the beam you",
            "are under: strong",
            "ones come in from",
            "their sides.",
        ];
        if inner.height >= 16 {
            for (y, line) in (11..).zip(not) {
                at(buf, inner, 1, y, line, inks.quiet);
            }
        }
    } else {
        let foot = inner.height - 1;
        at(buf, inner, 1, 0, "↑ flies", inks.quiet);
        let line = format!("heard last: {heard}  {known}");
        at(buf, inner, 1, foot, &line, inks.value);
    }
}

#[cfg(test)]
mod tests {
    use super::super::sample;
    use super::*;
    use crate::ui::fixture::draw;

    #[test]
    fn up_is_the_way_it_flies() {
        let g = Ground::within(Rect::new(0, 0, 40, 20), 1700.0);
        let (under, ahead, right) = (g.xy(0.0, 0.0), g.xy(900.0, 0.0), g.xy(0.0, 900.0));
        assert!(ahead.1 < under.1 && (ahead.0 - under.0).abs() < 1e-9);
        assert!(right.0 > under.0 && (right.1 - under.1).abs() < 1e-9);
    }

    /// What it may say of a beam is that it was heard.
    #[test]
    fn the_heard_beam_is_never_called_the_one_above_you() {
        let (m, _clock) = sample::following(3.0);
        for (w, h) in [(72, 21), (48, 21), (60, 14)] {
            let text = draw(CastawayBeamsPanel, w, h, &m).join("\n");
            assert!(text.contains("heard last"), "{text}");
            assert!(text.contains(" of 48 known"), "{text}");
            assert!(!text.contains("your beam") && !text.contains("you are under"));
        }
        let text = draw(CastawayBeamsPanel, 72, 21, &m).join("\n");
        assert!(text.contains("Not the beam you"), "{text}");
    }
}
