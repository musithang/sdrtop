// SPDX-License-Identifier: GPL-3.0-or-later
// Copyright (C) 2026 MusiThang <viktor.laszlo92@protonmail.com>

//! The Castaway screen: what a radio that knows nothing has worked out from
//! Iridium's ring calls, a question to a panel.
//!
//! - [`sky`]: all the sky at once, every pass a thread across it, bright
//!   where it was heard. Before there is a place, the calls' pitch by time.
//! - [`place`], [`crystal`], [`window`], [`ways`], [`overhead`], [`when`]:
//!   the questions, each with how far off its answer may be or why there is
//!   none.
//!
//! And of one satellite, on a screen of its own: [`pass`], what was foretold
//! of its pass and what came; [`beams`], [`satellite`], [`says`], [`passes`].
//! It is the one the listener chose, and stays that one once it has set.
//!
//! All of them read one view ([`night`]), which the API serves too, so no two
//! can give different answers; the satellite's is [`followed`].
//!
//! **What gives way on a narrow screen.** Under [`WIDE`] columns the window
//! and what is in its way move under the place, and the crystal, the
//! satellites and the time are not drawn; under [`BESIDE`] the sky stands
//! alone, with a line under it for the place and the window.

pub mod beams;
pub mod crystal;
pub mod overhead;
pub mod pass;
pub mod passes;
pub mod place;
#[cfg(test)]
pub(crate) mod sample;
pub mod satellite;
pub mod says;
pub mod sky;
pub mod ways;
pub mod when;
pub mod window;

pub use beams::CastawayBeamsPanel;
pub use crystal::CastawayCrystalPanel;
pub use overhead::CastawayOverheadPanel;
pub use pass::CastawayPassPanel;
pub use passes::CastawayPassesPanel;
pub use place::CastawayPlacePanel;
pub use satellite::CastawaySatellitePanel;
pub use says::CastawaySaysPanel;
pub use sky::{CastawaySkyPanel, Shape};
pub use ways::CastawayWaysPanel;
pub use when::CastawayWhenPanel;
pub use window::CastawayWindowPanel;

use ratatui::{
    buffer::Buffer,
    layout::Rect,
    style::{Modifier, Style},
};

use crate::engine::view::castaway::Night;
use crate::engine::view::satellite::Satellite;
use crate::ui::panel::{PanelChrome, Staleness};
use crate::ui::panels::radio::adsb::put;
use crate::ui::screen::Question;

/// The sky unrolled.
pub(crate) const PANORAMA: &str = "radio_castaway_panorama";
/// The screen of one satellite.
pub(crate) const SATELLITE: &str = "radio_castaway_satellite";
/// The screen width from which every panel stands.
pub(crate) const WIDE: u16 = 185;
/// The screen width from which some stand beside the sky.
pub(crate) const BESIDE: u16 = 110;
/// The rows of a question with all it has to say, and of three of them.
const TALL: u16 = 12;

/// Where a panel that has two places in the layout stands: in the column of
/// its own, on a wide screen, or under the place on a narrower one.
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Stand {
    Aside,
    Under,
}

impl Stand {
    fn on(self, screen: Rect) -> bool {
        match self {
            Stand::Aside => screen.width >= WIDE,
            Stand::Under => (BESIDE..WIDE).contains(&screen.width),
        }
    }
}

/// A question's own rows where the column has them.
fn rows(column: u16) -> Option<u16> {
    (column >= 2 * TALL + 9).then_some(TALL)
}

/// All that has been worked out, now.
pub(crate) fn night(state: &crate::ui::View<'_>) -> Night {
    crate::engine::view::castaway::of(&state.castaway, now())
}

/// The satellite followed, by its number.
pub(crate) fn chosen(state: &crate::ui::View<'_>) -> Option<u8> {
    state.castaway.view.selected
}

/// All that is known of it, now.
pub(crate) fn followed(state: &crate::ui::View<'_>) -> Option<Satellite> {
    let n = chosen(state)?;
    Some(crate::engine::view::satellite::of(
        &state.castaway,
        n,
        now(),
    ))
}

/// The one to follow when none was chosen: the highest up that is heard.
/// `None` while one was chosen, or none is up.
pub(crate) fn to_follow(c: &crate::state::CastawayState) -> Option<u8> {
    if c.view.selected.is_some() || c.answer.is_none() {
        return None;
    }
    let night = crate::engine::view::castaway::of(c, now());
    let up = night.overhead.value()?;
    sky::pointed_at(up, None).or(up.first().map(|u| u.satellite))
}

/// Now, or in a test the moment its sample is of.
pub(crate) fn now() -> std::time::Instant {
    #[cfg(test)]
    if let Some(at) = CLOCK.with(std::cell::Cell::get) {
        return at;
    }
    std::time::Instant::now()
}

#[cfg(test)]
thread_local! {
    /// The moment a test's sample is of.
    pub(crate) static CLOCK: std::cell::Cell<Option<std::time::Instant>> =
        const { std::cell::Cell::new(None) };
}

/// A question before something is lost or taken over, with what it is about.
pub(crate) fn asked(q: Question, state: &crate::ui::View<'_>) -> String {
    match q {
        Question::ForgetNight => format!(
            "Forget all {} calls and begin again?",
            sky::thousands(state.castaway.calls)
        ),
        Question::TakePlace {
            latitude_deg,
            longitude_deg,
            within_km,
        } => {
            let [lat, lon] = place::degrees(latitude_deg, longitude_deg, within_km);
            let instead = match state.home.position() {
                Some(_) => ", instead of the one there",
                None => "",
            };
            let within = place::within(within_km);
            format!("Make {lat} {lon} {within} your station{instead}?")
        }
    }
}

fn chrome(title: &'static str) -> PanelChrome {
    PanelChrome::new(title).stale_when(Staleness::NotStreaming)
}

/// Why nothing new is heard, when it is not the sky's fault. `None` while it
/// is listening.
pub(crate) fn not_listening(state: &crate::ui::View<'_>) -> Option<String> {
    if !state.radio.hw_streaming {
        return Some("RX is stopped.".into());
    }
    let (_, why) = crate::engine::view::castaway::readiness(state.castaway.readiness);
    why.map(|w| format!("Not listening: {w}."))
}

/// How long, as the screen says it.
pub(crate) fn long(s: f64) -> String {
    let m = ((s + 0.5) / 60.0) as u64;
    if m >= 60 {
        format!("{} h {:02} min", m / 60, m % 60)
    } else {
        format!("{m} min")
    }
}

/// How long ago, or until, to the second while that matters.
pub(crate) fn short(s: f64) -> String {
    let n = s.max(0.0) as u64;
    match n {
        0..100 => format!("{n} s"),
        100..3600 => format!("{} min {:02} s", n / 60, n % 60),
        _ => long(s),
    }
}

/// How long until something an orbit says: to the second for twenty minutes,
/// and no finer than it is known beyond.
pub(crate) fn until(s: f64) -> String {
    if s < 1200.0 {
        short(s)
    } else {
        long(s)
    }
}

/// `text` in lines of at most `width`, broken between words.
pub(crate) fn wrap(text: &str, width: usize) -> Vec<String> {
    let mut lines = vec![String::new()];
    for word in text.split_whitespace() {
        let last = lines.last_mut().expect("there is one");
        if last.is_empty() {
            last.push_str(word);
        } else if last.chars().count() + 1 + word.chars().count() <= width {
            last.push(' ');
            last.push_str(word);
        } else {
            lines.push(word.to_string());
        }
    }
    lines
}

/// The inks of the screen.
pub(crate) struct Inks {
    pub quiet: Style,
    pub value: Style,
    /// The answer itself.
    pub hi: Style,
    pub strong: Style,
}

impl Inks {
    pub(crate) fn of(theme: &crate::Theme) -> Self {
        let ink = |c| Style::default().fg(c);
        Self {
            quiet: ink(theme.label),
            value: ink(theme.value),
            hi: ink(theme.value_hi).add_modifier(Modifier::BOLD),
            strong: ink(theme.value).add_modifier(Modifier::BOLD),
        }
    }
}

/// `text` at a row and a column of `area`, which it does not leave.
fn at(buf: &mut Buffer, area: Rect, x: u16, y: u16, text: &str, style: Style) {
    put(buf, area, area.x + x, area.y + y, text, style);
}

/// No answer: that, and why.
fn not_yet(buf: &mut Buffer, area: Rect, head: &str, why: &str, inks: &Inks) {
    at(buf, area, 1, 1, head, inks.strong);
    let width = usize::from(area.width.saturating_sub(2));
    for (y, line) in (3..).zip(wrap(why, width)) {
        at(buf, area, 1, y, &line, inks.quiet);
    }
}

/// `text` in large digits, from (`x`, `y`) of `area`; the column after it.
fn big(buf: &mut Buffer, area: Rect, x: u16, y: u16, text: &str, style: Style) -> u16 {
    use crate::ui::widgets::bigdigits::{glyph, GLYPH_W};
    let mut x = x;
    for ch in text.chars() {
        for (row, cells) in (y..).zip(glyph(ch)) {
            at(buf, area, x, row, cells, style);
        }
        x += GLYPH_W as u16 + 1;
    }
    x
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn times_are_said_as_people_say_them() {
        assert_eq!(long(59.0), "0 min");
        assert_eq!(long(43_200.0), "12 h 00 min");
        assert_eq!(short(12.7), "12 s");
        assert_eq!(short(192.0), "3 min 12 s");
        assert_eq!(short(-4.0), "0 s");
    }

    #[test]
    fn minutes_only_beyond_twenty() {
        assert_eq!(until(1199.0), "19 min 59 s");
        assert_eq!(until(1230.0), "20 min");
        assert_eq!(until(5890.0), "1 h 38 min");
    }

    #[test]
    fn a_reason_is_broken_between_words() {
        assert_eq!(wrap("one two three", 7), ["one two", "three"]);
        assert_eq!(wrap("unbreakable", 4), ["unbreakable"]);
    }
}
