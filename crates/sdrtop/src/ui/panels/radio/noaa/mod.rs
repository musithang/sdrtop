// SPDX-License-Identifier: GPL-3.0-or-later
// Copyright (C) 2026 MusiThang <viktor.laszlo92@protonmail.com>

//! The NOAA Weather Radio screen: seven stations that never stop, side by
//! side.
//!
//! - `now` (NOAA WEATHER RADIO): the channel listened to, how strong it is,
//!   and which transmitter it likely is.
//! - `channels` (SEVEN CHANNELS): a card for each, its spectrum and its
//!   waterfall under it.
//! - `map` (AROUND YOU): where the transmitters stand, on a screen wide
//!   enough for it beside the channels.
//! - `alerts` (ALERTS): what was heard warned of, on any of the seven; a
//!   warning in force takes `now`'s place (`warning`) until put aside.
//!
//! Every figure is the engine's (`engine::view::noaa`); what is here is only
//! how it is drawn. A level is measured, a transmitter's name is only the
//! nearest on NOAA's list, and the words beside it say so. One scale of
//! colour serves the numbers, the spectrum and the waterfall, so a colour is
//! the same level wherever it is.

pub mod alerts;
pub mod channels;
pub mod map;
pub mod now;
mod warning;

pub use alerts::NoaaAlertsPanel;
pub use channels::NoaaChannelsPanel;
pub use map::NoaaMapPanel;
pub use now::NoaaNowPanel;

use ratatui::style::Color;

use crate::engine::view::noaa::{Alert, Noaa};
use crate::engine::view::{Clock, Group};
use crate::palette::{magnitude_to_color_themed, ColorDepth};

/// The menu section the screen is filed under.
pub(crate) const SECTION: &str = "listen_weather";
/// The spans the waterfall walks, seconds.
pub(crate) const SPANS_S: [u32; 3] = [30, 600, 3600];
/// What the map's range walks, km to the edge; 0 fits it to the transmitters
/// the channels likely are.
pub(crate) const RANGES_KM: [u32; 5] = [0, 50, 100, 200, 400];
/// The screen's columns from which the map stands beside the channels: under
/// it the cards would have no room for their words.
pub(crate) const MAP_FROM: u16 = 180;
/// The level the hottest colour stands for, dB over the floor.
pub(crate) const TOP_DB: f32 = 45.0;

/// The engine's weather radio readings, now.
pub(crate) fn readings(state: &crate::ui::View<'_>) -> Group<Noaa> {
    crate::engine::view::noaa::noaa(state, Clock::now())
}

/// Now, Unix milliseconds by the host's clock.
pub(crate) fn now_ms() -> i64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_or(0, |d| d.as_millis() as i64)
}

/// The warnings and emergencies whose message still holds, newest first.
pub(crate) fn in_force(r: &Noaa, now: i64) -> Vec<&Alert> {
    r.alerts
        .iter()
        .filter(|a| a.holds(now))
        .filter(|a| {
            let kind = a.header.value().and_then(|h| h.kind.value().copied());
            matches!(kind, Some("warning" | "emergency"))
        })
        .collect()
}

/// The one of `force` that takes the top panel: the newest, unless all of
/// them were put aside.
pub(crate) fn shown<'a>(force: &[&'a Alert], put_by_ms: i64) -> Option<&'a Alert> {
    force
        .first()
        .copied()
        .filter(|a| a.heard_unix_ms > put_by_ms)
}

/// As many whole names as `room` columns hold, and how many more there are:
/// a name cut short could be another place's.
fn whole<S: AsRef<str>>(names: &[S], room: usize, noun: &str) -> String {
    let joined = |n: usize| {
        let some: Vec<&str> = names[..n].iter().map(AsRef::as_ref).collect();
        some.join(" · ")
    };
    let all = joined(names.len());
    if all.chars().count() <= room {
        return all;
    }
    (1..names.len())
        .rev()
        .map(|n| format!("{}  +{} more", joined(n), names.len() - n))
        .find(|words| words.chars().count() <= room)
        .unwrap_or_else(|| format!("{} {noun}", names.len()))
}

/// Whether the band was measured and the radio is off all of it.
pub(crate) fn outside(r: &Noaa) -> bool {
    !r.seconds.is_empty() && r.channels.iter().all(|c| c.level_db.value().is_none())
}

/// A span as the footer and the title say it.
pub(crate) fn span_words(s: u32) -> String {
    match s {
        0..=59 => format!("{s} s"),
        60..=3599 => format!("{} min", s / 60),
        _ => format!("{} h", s / 3600),
    }
}

/// The map's range as the footer says it.
pub(crate) fn range_words(km: u32) -> String {
    match km {
        0 => "fit".to_string(),
        km => format!("{km} km"),
    }
}

/// The colour a level of `db` over the floor has on the waterfall.
fn heat(db: f32, theme: &crate::Theme, depth: ColorDepth) -> Color {
    magnitude_to_color_themed(db, 0.0, TOP_DB, depth, theme)
}

/// The same scale for text: its coldest end is too dark to read on black,
/// so it begins a third of the way up.
fn ink(db: f64, theme: &crate::Theme, depth: ColorDepth) -> Color {
    let db = (db as f32).clamp(0.0, TOP_DB);
    heat(TOP_DB / 3.0 + db * 2.0 / 3.0, theme, depth)
}

/// The screen on a made-up evening in central Illinois: seven stations at
/// known levels, an hour of them, for the panels' tests and renders.
#[cfg(test)]
pub(crate) mod sample {
    use std::collections::VecDeque;
    use std::sync::Arc;
    use std::time::{Instant, SystemTime};

    use crate::signal::listen::bands::band;
    use crate::signal::listen::{Deemphasis, ListenMode};
    use crate::signal::watch::{ChannelPower, Levels};
    use crate::state::listen::ListenTuning;
    use crate::state::watch::{BandHistory, Second};
    use crate::state::SdrMetrics;

    /// Each channel's level now, dB, and ten minutes ago.
    pub const NOW_DB: [f64; 7] = [22.0, 9.0, 18.0, 41.0, 12.0, 33.0, 15.0];
    const BEFORE_DB: [f64; 7] = [22.0, 12.0, 17.0, 41.0, 13.0, 33.0, 9.0];
    /// The seconds kept: under an hour, so the hour shows where it begins.
    const SECONDS: usize = 3400;
    const BINS: usize = 336;
    const FLOOR_DB: f64 = -100.0;

    /// A number from 0 to 1 that looks like chance and is always the same.
    fn chance(a: usize, b: usize) -> f64 {
        let v = ((a * 12_989 + b * 78_233 + 37) as f64).sin() * 43_758.545;
        v - v.floor()
    }

    /// Channel `i`'s level `ago` seconds before now.
    fn level(i: usize, ago: usize) -> f64 {
        let t = (ago as f64 / 500.0).min(1.0);
        let fade = (ago as f64 / (140.0 + 31.0 * i as f64) + i as f64).sin();
        NOW_DB[i] + (BEFORE_DB[i] - NOW_DB[i]) * t + if ago > 60 { 0.9 * fade } else { 0.0 }
    }

    /// The band's spectrum with each station talking, or pausing, at `seed`.
    fn spectrum(levels: &[f64], seed: usize) -> Vec<f32> {
        (0..BINS)
            .map(|k| {
                let khz = (k as f64 + 0.5) * 175.0 / BINS as f64;
                let i = (khz / 25.0) as usize;
                let off = khz - 25.0 * i as f64 - 12.5;
                // Speech widens the signal; a pause leaves the carrier.
                let wide = if chance(seed / 2, i) < 0.2 {
                    1.1
                } else {
                    2.6 + 1.6 * chance(seed, i + 9)
                };
                let shape = 10f64.powf(levels[i.min(6)] / 10.0) * (-(off / wide).powi(2)).exp();
                let noise = 1.0 + 0.25 * (chance(seed, k + 40) - 0.5);
                (FLOOR_DB + 10.0 * (shape * 16.0 / (wide * 1.8) + noise).log10()) as f32
            })
            .collect()
    }

    pub fn tuned() -> SdrMetrics {
        let b = band("noaa").unwrap();
        let mut m = SdrMetrics::fixture().rtlsdr().streaming();
        m.home.latitude = Some(40.5);
        m.home.longitude = Some(-89.4);
        m.radio.config_sample_rate = 2_400_000.0;
        m.radio.frequency = 162_000_000;
        m.watch.watch(Some(b));
        m.watch.now_s = SECONDS as f64;
        m.watch.now_wall = Some(SystemTime::now());
        let now = NOW_DB.to_vec();
        m.watch.levels = Some((
            Instant::now(),
            Levels {
                channels: now
                    .iter()
                    .map(|&s| {
                        Some(ChannelPower {
                            dbfs: s - 88.0,
                            snr_db: s,
                        })
                    })
                    .collect(),
                spectrum_dbfs: spectrum(&now, 1),
                floor_dbfs: -88.0,
            },
        ));
        m.watch.hour = Arc::new(
            (1..=SECONDS)
                .map(|s| {
                    let l: Vec<f64> = (0..7).map(|i| level(i, SECONDS - s)).collect();
                    Arc::new(Second {
                        at_s: s as f64,
                        spectrum_dbfs: spectrum(&l, s),
                        snr_db: l.into_iter().map(Some).collect(),
                    })
                })
                .collect(),
        );
        m.watch.history = Some(BandHistory {
            row_s: 0.1,
            rows: Arc::new(
                (0..600)
                    .map(|k| spectrum(&now, 9000 + k / 4))
                    .collect::<VecDeque<_>>(),
            ),
        });
        m.listen.tuning = Some(ListenTuning {
            mode: ListenMode::Nfm,
            hz: 162_475_000,
            bandwidth_hz: b.bandwidth_hz,
            deemphasis: Deemphasis::Us75,
        });
        m.listen.volume = 0.7;
        m
    }

    /// A header `ago_s` old, for `places`, that holds `hold` (`HHMM`).
    fn header(event: &str, places: &[&str], hold: &str, ago_s: i64) -> String {
        let t = super::now_ms() / 1000 - ago_s;
        let (mut days, mut year) = (t / 86_400, 1970);
        loop {
            let leap = year % 4 == 0 && (year % 100 != 0 || year % 400 == 0);
            let len = if leap { 366 } else { 365 };
            if days < len {
                break;
            }
            (days, year) = (days - len, year + 1);
        }
        format!(
            "ZCZC-WXR-{event}-{}+{hold}-{:03}{:02}{:02}-KILX/NWS-",
            places.join("-"),
            days + 1,
            t % 86_400 / 3600,
            t % 3600 / 60
        )
    }

    /// An alert heard on channel `index` `ago_s` ago, its message `sound_s`
    /// long.
    fn hear(m: &SdrMetrics, index: usize, text: &str, ago_s: i64, sound_s: f64) {
        use crate::signal::same::receive::{Copies, Message};
        let message = Message {
            header: crate::signal::same::header::read(text.as_bytes())
                .unwrap()
                .0,
            text: text.to_string(),
            copies: Copies {
                heard: 2,
                agreed: 2,
            },
            decision_db: NOW_DB[index],
            clock_ppm: 0,
            from: 0,
            to: 0,
        };
        let id = m.alerts.begin(
            index,
            162_400_000 + 25_000 * index as u64,
            (super::now_ms() / 1000 - ago_s) as f64,
            Some(message),
            2,
        );
        m.alerts
            .append(id, &vec![0.1; (sound_s * 8_000.0) as usize]);
        m.alerts.end(id, crate::state::alerts::AlertEnd::Heard, 0);
    }

    const NINE: [&str; 9] = [
        "017057", "017095", "017123", "017125", "017113", "017143", "017175", "017179", "017203",
    ];

    /// A quiet day: the weekly test off two transmitters, and a warning
    /// whose time is up.
    pub fn alerted() -> SdrMetrics {
        let m = tuned();
        let old = header("SVR", &["017143", "017179"], "0045", 9_000);
        hear(&m, 3, &old, 8_990, 48.0);
        let test = header("RWT", &NINE, "0100", 4_000);
        hear(&m, 3, &test, 3_990, 31.0);
        m
    }

    /// The same day later: a watch, then two warnings, the last just read
    /// and heard on two channels.
    pub fn warned() -> SdrMetrics {
        let m = alerted();
        hear(&m, 3, &header("TOA", &NINE, "0600", 2_400), 2_390, 65.0);
        let one = header("SVR", &["017143", "017179"], "0100", 1_300);
        hear(&m, 3, &one, 1_290, 52.0);
        let four = ["017123", "017143", "017179", "017203"];
        let tornado = header("TOR", &four, "0045", 400);
        hear(&m, 5, &tornado, 389, 70.0);
        hear(&m, 3, &tornado, 390, 74.0);
        m
    }

    pub fn ui(cols: u16, rows: u16) -> crate::ui::UiState {
        crate::ui::UiState {
            screen_cols: cols,
            screen_rows: rows,
            active_preset: "listen_noaa".into(),
            section: super::SECTION.into(),
            noaa_screen: true,
            ..crate::ui::UiState::default()
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The whole screen through the real layout: both panels at every size,
    /// a waterfall on each, and a small terminal draws without a panic.
    #[test]
    fn the_screen_draws_at_every_size() {
        use std::collections::HashMap;
        let m = sample::alerted();
        let (mut engine, _) = crate::app::App::build_ui("listen_noaa", &HashMap::new(), None, true);
        engine.set_preset("listen_noaa");
        let theme = crate::Theme::sdr();
        let draw = |w: u16, h: u16| {
            let ui = sample::ui(w, h);
            let mut t = ratatui::Terminal::new(ratatui::backend::TestBackend::new(w, h)).unwrap();
            t.draw(|f| engine.draw(f, &crate::ui::View::new(&m, &ui), &theme))
                .unwrap();
            let buf = t.backend().buffer().clone();
            (0..h)
                .map(|y| (0..w).map(|x| buf[(x, y)].symbol()).collect::<String>())
                .collect::<Vec<_>>()
        };
        for (w, h, falls) in [(191, 41, 10), (152, 32, 6), (100, 30, 6)] {
            let l = draw(w, h);
            let t = l.join("\n");
            assert_eq!(t.contains("AROUND YOU"), w >= MAP_FROM, "{w}x{h}:\n{t}");
            assert!(t.contains("ALERTS"), "{w}x{h}:\n{t}");
            assert!(t.contains("Required Weekly Test"), "{w}x{h}:\n{t}");
            for word in [
                "NOAA WEATHER RADIO",
                "SEVEN CHANNELS",
                "Peoria",
                "Champaign",
                "now",
            ] {
                assert!(t.contains(word), "{word} at {w}x{h}:\n{t}");
            }
            let rows = l.iter().filter(|r| r.matches('▀').count() > w as usize / 2);
            assert!(rows.count() >= falls, "the waterfall at {w}x{h}:\n{t}");
        }
        draw(80, 24);
        draw(40, 12);
        draw(12, 6);
    }

    #[test]
    fn a_name_is_whole_or_counted() {
        let names = ["Peoria", "Tazewell", "Woodford"];
        assert_eq!(whole(&names, 40, "places"), "Peoria · Tazewell · Woodford");
        assert_eq!(whole(&names, 26, "places"), "Peoria · Tazewell  +1 more");
        assert_eq!(whole(&names, 9, "places"), "3 places");
    }

    #[test]
    fn a_span_reads_in_its_own_unit() {
        assert_eq!(SPANS_S.map(span_words), ["30 s", "10 min", "1 h"]);
    }
}
