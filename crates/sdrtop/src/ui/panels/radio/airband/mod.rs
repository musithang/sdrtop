// SPDX-License-Identifier: GPL-3.0-or-later
// Copyright (C) 2026 MusiThang <viktor.laszlo92@protonmail.com>

//! The airband screen: an airport's frequencies watched at once, and the
//! sky's dialogue on one timeline.
//!
//! - `now` (NOW): who is heard, or the over playing back and what live did
//!   meanwhile.
//! - `desk` (DESK): the airports near the station, and a tile per
//!   frequency of the one watched.
//! - `talk` (TALK): a lane per watched frequency against time.
//! - `overs` (OVERS): every over kept this session, newest first.
//! - `band` (AIRBAND): the whole airband, the radio's window over it.
//!
//! Every figure is the engine's (`engine::view::airband`); what is here is
//! only how it is drawn.

pub mod band;
pub mod desk;
pub mod now;
pub mod overs;
pub mod talk;

pub use band::AirBandPanel;
pub use desk::AirDeskPanel;
pub use now::AirNowPanel;
pub use overs::AirOversPanel;
pub use talk::AirTalkPanel;

use crate::engine::view::airband::{Airband, DeskLine};
use crate::engine::view::{Clock, Group};

/// The menu section the airband screen is filed under.
pub(crate) const SECTION: &str = "listen_air";
/// The screen width from which OVERS stands beside TALK.
pub(crate) const OVERS_FROM: u16 = 125;
/// The screen height from which the tall forms are drawn: NOW's five-row
/// digits and AIRBAND's spectrum row.
pub(crate) const TALL_FROM: u16 = 38;
/// How long ago a frequency last spoke and still lights its lamp, seconds.
pub(crate) const LIT_S: f64 = 15.0;
/// What the lanes and the NOW strip reach back, seconds: the span `z`
/// chose.
pub(crate) fn span_s(state: &crate::ui::View<'_>) -> f64 {
    f64::from(state.ui.airband_span_s.max(1))
}

/// A span in words: `2 min`.
pub(crate) fn span_words(span_s: f64) -> String {
    format!("{:.0} min", span_s / 60.0)
}
/// The level the bars' colour and height run to, dB over the floor.
pub(crate) const TOP_DB: f64 = 40.0;
/// An eighth to eight eighths of a cell, filled from the bottom.
pub(crate) const BLOCKS: [char; 8] = ['▁', '▂', '▃', '▄', '▅', '▆', '▇', '█'];

/// The engine's airband readings, now.
pub(crate) fn readings(state: &crate::ui::View<'_>) -> Group<Airband> {
    crate::engine::view::airband::airband(state, clock())
}

/// Now, or in a test the moment its sample is of: the overs are dated by
/// the wall clock.
pub(crate) fn clock() -> Clock {
    #[cfg(test)]
    if let Some(at) = sample::CLOCK.with(std::cell::Cell::get) {
        return Clock {
            now: std::time::Instant::now(),
            unix_ms: at,
        };
    }
    Clock::now()
}

/// An airport's ident as OurAirports' file has it, for the screen to keep.
pub(crate) fn airport_ident(ident: &str) -> Option<&'static str> {
    monas::sked::airports::airports()
        .iter()
        .find(|a| a.ident == ident)
        .map(|a| a.ident)
}

/// Whether a frequency is watched: a channel the radio's window holds.
pub(crate) fn watched(l: &DeskLine) -> bool {
    l.inside && l.channel.value().is_some()
}

/// Whether a frequency is the listener's own, added to the desk.
pub(crate) fn own(l: &DeskLine) -> bool {
    l.kind == monas::sked::airports::OWN_KIND
}

/// Whether a frequency is a broadcast loop, kept and never followed.
pub(crate) fn broadcast(l: &DeskLine) -> bool {
    l.passed_by
        .as_deref()
        .is_some_and(|w| w.starts_with("a broadcast"))
}

/// A frequency as the desk lists it: `119.400`.
pub(crate) fn mhz(listed: f64) -> String {
    format!("{listed:.3}")
}

/// Minutes and seconds: `0:04`, `12:30`; hours past the hour.
pub(crate) fn mmss(s: f64) -> String {
    crate::ui::panels::radio::watch::mmss(s)
}

/// The level glyph of a peak, one cell high.
pub(crate) fn level_glyph(db: f64) -> char {
    let i = ((db / TOP_DB).clamp(0.0, 1.0) * 7.0).round() as usize;
    BLOCKS[i]
}

/// The frequencies the radio's window leaves out, and the ones that are no
/// channel, named: `not watched, outside the radio's window: RMP 131.625`.
/// None when every frequency is watched.
pub(crate) fn not_watched(desk: &[DeskLine]) -> Option<String> {
    let names = |pick: &dyn Fn(&DeskLine) -> bool| {
        desk.iter()
            .filter(|l| pick(l))
            .map(|l| format!("{} {}", l.kind, mhz(l.listed_mhz)))
            .collect::<Vec<_>>()
            .join(", ")
    };
    let outside = names(&|l| !l.inside && l.channel.value().is_some());
    let off = names(&|l| l.channel.value().is_none());
    let mut parts = Vec::new();
    if !outside.is_empty() {
        parts.push(format!("outside the radio's window: {outside}"));
    }
    if !off.is_empty() {
        parts.push(format!("not a channel: {off}"));
    }
    (!parts.is_empty()).then(|| format!("not watched, {}", parts.join("; ")))
}

/// The airband screen as the approved render has it, for the panels'
/// tests: Vienna watched at 10 MS/s from the city, the tower talking for
/// four seconds, the ground and the director heard before it.
#[cfg(test)]
pub(crate) mod sample {
    use std::cell::Cell;
    use std::sync::Arc;
    use std::time::Instant;

    use crate::signal::listen::{Deemphasis, ListenMode};
    use crate::signal::watch::{ChannelPower, Levels, Tracker};
    use crate::state::listen::ListenTuning;
    use crate::state::SdrMetrics;
    use monas::sked::airports;

    thread_local! {
        /// The moment the panels' readings are of, in a test.
        pub static CLOCK: Cell<Option<u64>> = const { Cell::new(None) };
    }

    /// 17:42:08 UTC on Sunday 6 December 2026, milliseconds since 1970.
    pub const NOW_MS: u64 = 1_796_578_928_000;
    /// The watch's own clock at that moment, seconds.
    pub const NOW_S: f64 = 600.0;
    pub const RATE: f64 = 10_000_000.0;

    /// One over: its role, when it began and ended (seconds ago; None while
    /// it lasts), its peak over the floor and whether it was heard.
    pub struct Tx {
        pub kind: &'static str,
        pub from_ago: f64,
        pub to_ago: Option<f64>,
        pub db: f64,
        pub heard: bool,
    }

    const fn tx(kind: &'static str, from_ago: f64, to_ago: f64, db: f64, heard: bool) -> Tx {
        Tx {
            kind,
            from_ago,
            to_ago: Some(to_ago),
            db,
            heard,
        }
    }

    /// The render's traffic, the tower on the air now.
    pub fn traffic() -> Vec<Tx> {
        vec![
            tx("GND", 109.0, 101.0, 30.0, false),
            tx("TWR", 102.0, 99.0, 25.0, true),
            tx("CLD", 93.0, 86.0, 20.0, false),
            tx("TWR", 87.0, 82.0, 38.0, true),
            tx("CLD", 64.0, 61.0, 12.0, false),
            tx("TWR", 62.0, 60.0, 22.0, true),
            tx("GND", 55.0, 50.0, 31.0, false),
            tx("TWR", 52.0, 49.0, 16.0, true),
            tx("DIR", 51.0, 48.0, 28.0, false),
            tx("GND", 48.0, 45.0, 10.0, false),
            Tx {
                kind: "TWR",
                from_ago: 4.0,
                to_ago: None,
                db: 30.0,
                heard: true,
            },
        ]
    }

    /// The moment set for this thread's readings, and the state as the
    /// render has it.
    pub fn tuned() -> SdrMetrics {
        tuned_with(&traffic())
    }

    pub fn tuned_with(traffic: &[Tx]) -> SdrMetrics {
        CLOCK.with(|c| c.set(Some(NOW_MS)));
        let desk = airports::desk("LOWW").expect("Vienna");
        let mut m = SdrMetrics::fixture().streaming();
        m.home.latitude = Some(48.21);
        m.home.longitude = Some(16.37);
        m.radio.config_sample_rate = RATE;
        m.radio.frequency = airports::centre_for_desk(&desk, RATE).unwrap().round() as u64;
        let inside = airports::inside(&desk, m.radio.frequency as f64, RATE);
        let index = |kind: &str| desk.freqs.iter().position(|f| f.kind == kind).unwrap();
        let hz = |i: usize| desk.freqs[i].hz.unwrap_or(0);
        // The log, a level each tenth of a second, as the watch keeps it.
        let n = desk.freqs.len();
        let mut tracker = Tracker::new(n);
        let mut last = None;
        for k in 0..=(NOW_S * 10.0) as usize {
            let t = k as f64 / 10.0;
            let ago = NOW_S - t;
            let channels = (0..n)
                .map(|i| {
                    (inside[i] && desk.freqs[i].hz.is_some()).then(|| {
                        let on = traffic.iter().find(|x| {
                            index(x.kind) == i
                                && ago <= x.from_ago
                                && x.to_ago.is_none_or(|to| ago > to)
                        });
                        let snr = on.map_or(0.0, |x| x.db);
                        ChannelPower {
                            dbfs: snr - 100.0,
                            snr_db: snr,
                        }
                    })
                })
                .collect();
            let levels = Levels {
                channels,
                spectrum_dbfs: vec![-100.0; 200],
                floor_dbfs: -100.0,
            };
            tracker.push(&levels, t, false, 12.0);
            last = Some(levels);
        }
        // The overs kept, as the watch would have kept them.
        let now = NOW_MS as f64 / 1e3;
        for x in traffic {
            let i = index(x.kind);
            let id = m
                .overs
                .begin("LOWW", i, hz(i), now - x.from_ago, &[0.0; 800]);
            if let Some(to) = x.to_ago {
                m.overs.end(id, now - to, x.db, x.heard, false);
            }
        }
        let twr = hz(index("TWR"));
        m.watch.watch_desk(Some(Arc::new(desk)));
        m.watch.tracker = Some(Arc::new(tracker));
        m.watch.levels = last.map(|l| (Instant::now(), l));
        m.watch.now_s = NOW_S;
        m.listen.tuning = Some(ListenTuning {
            mode: ListenMode::Am,
            hz: twr,
            bandwidth_hz: 5_000.0,
            deemphasis: Deemphasis::Us50,
        });
        m.listen.volume = 0.65;
        m
    }

    /// The same, with 122.975 MHz added as the listener's own and listened
    /// to.
    pub fn with_own() -> SdrMetrics {
        let mut m = tuned();
        let d = m.watch.desk.clone().unwrap();
        let own = airports::with_own(&d, 122.975, 122_975_000);
        m.watch.watch_desk(Some(Arc::new(own)));
        m.watch.own_hz = Some(122_975_000);
        if let Some(t) = &mut m.listen.tuning {
            t.hz = 122_975_000;
        }
        m
    }

    /// The same, with no position set.
    pub fn nowhere() -> SdrMetrics {
        let mut m = tuned();
        m.home.latitude = None;
        m.home.longitude = None;
        m
    }

    /// The same, playing back the ground's over of 48 s ago.
    pub fn replaying() -> SdrMetrics {
        let mut m = tuned();
        let list = m.overs.list();
        let (back, o) = list
            .iter()
            .enumerate()
            .find(|(_, o)| o.channel == 1 && o.end_s.is_some())
            .map(|(i, o)| (i + 1, o.clone()))
            .unwrap();
        m.listen.playback = Some(crate::state::listen::Playback {
            id: o.id,
            kind: crate::state::listen::PlayKind::Over,
            played_s: 1.5,
            length_s: 3.0,
            back,
            missed_s: 3.0,
        });
        m
    }

    /// The state's view with the screen `cols` by `rows`, as the app gives
    /// it.
    pub fn ui(cols: u16, rows: u16) -> crate::ui::UiState {
        crate::ui::UiState {
            screen_cols: cols,
            screen_rows: rows,
            drawn_at_ms: u128::from(NOW_MS),
            ..crate::ui::UiState::default()
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_sample_is_vienna_with_the_tower_on_the_air() {
        let m = sample::tuned();
        let r = readings(&crate::ui::View::new(&m, &sample::ui(191, 41))).readings;
        assert_eq!(r.airport.value().unwrap().ident, "LOWW");
        let twr = r.desk.iter().find(|l| l.kind == "TWR").unwrap();
        assert!(twr.open && twr.listened);
        let talking = r.listening.value().unwrap().talking_for_s.value().copied();
        assert!(
            talking.is_some_and(|s| (s - 4.0).abs() < 0.2),
            "{talking:?}"
        );
        assert_eq!(r.overs.len(), sample::traffic().len());
    }

    /// The screen through the real layout at the reference sizes: OVERS
    /// beside TALK from 125 columns, and a small terminal draws without a
    /// panic.
    #[test]
    fn the_screen_draws_at_every_size() {
        use std::collections::HashMap;
        let m = sample::tuned();
        let (mut engine, _) = crate::app::App::build_ui(SECTION, &HashMap::new(), None, true);
        engine.set_preset(SECTION);
        let theme = crate::Theme::sdr();
        let draw = |w: u16, h: u16| {
            let ui = crate::ui::UiState {
                active_preset: SECTION.into(),
                ..sample::ui(w, h)
            };
            let mut t = ratatui::Terminal::new(ratatui::backend::TestBackend::new(w, h)).unwrap();
            t.draw(|f| engine.draw(f, &crate::ui::View::new(&m, &ui), &theme))
                .unwrap();
            let buf = t.backend().buffer().clone();
            (0..h)
                .map(|y| (0..w).map(|x| buf[(x, y)].symbol()).collect::<String>())
                .collect::<Vec<_>>()
                .join("\n")
        };
        let wide = draw(191, 41);
        for title in ["NOW╶", "DESK╶", "TALK╶", "OVERS╶", "AIRBAND╶", "▼"] {
            assert!(wide.contains(title), "{title} at 191:\n{wide}");
        }
        for lane in ["GUARD 121.500│", "◂ on air", "└-2:00"] {
            assert!(wide.contains(lane), "{lane} at 191:\n{wide}");
        }
        let mid = draw(130, 31);
        // Thirty-one rows under a boxed footer hold four lanes: the rest are
        // named, never dropped without a word.
        assert!(
            mid.contains("OVERS╶") && mid.contains("TWR   119.400│"),
            "{mid}"
        );
        assert!(mid.contains("more lanes need a taller window"), "{mid}");
        let narrow = draw(100, 30);
        assert!(!narrow.contains("OVERS╶"), "{narrow}");
        for must in ["NOW╶", "TWR   119.400│", "not watched, ", "AIRBAND╶"] {
            assert!(narrow.contains(must), "{must} at 100:\n{narrow}");
        }
        draw(80, 24);
        draw(40, 12);
    }

    #[test]
    fn what_is_not_watched_is_named_in_one_line() {
        let m = sample::tuned();
        let r = readings(&crate::ui::View::new(&m, &sample::ui(191, 41))).readings;
        assert_eq!(
            not_watched(&r.desk).as_deref(),
            Some(
                "not watched, outside the radio's window: RMP 131.625, APP 134.675; \
                 not a channel: INFO 118.520"
            )
        );
    }
}
