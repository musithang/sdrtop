// SPDX-License-Identifier: GPL-3.0-or-later
// Copyright (C) 2026 MusiThang <viktor.laszlo92@protonmail.com>

//! The shortwave screen: AM broadcasting on the bands where the listener
//! is.
//!
//! - `bands` (BANDS): a tile per band, what the schedule has on it now and
//!   what was heard there.
//! - `now` (NOW): the station listened to, heard and scheduled apart.
//! - `clock` (CLOCK): UTC, the local time, day or night, the season.
//! - `stations` (STATIONS): the band's frequencies, heard or scheduled.
//! - `band` (BAND): the band's spectrum and its waterfall.
//!
//! Every figure is the engine's (`engine::view::shortwave`); what is here is
//! only how it is drawn. A station's name is only ever the schedule's: AM
//! carries none.

pub mod band;
pub mod bands;
pub mod clock;
pub mod now;
pub mod stations;

pub use band::SwBandPanel;
pub use bands::SwBandsPanel;
pub use clock::SwClockPanel;
pub use now::SwNowPanel;
pub use stations::SwStationsPanel;

use crate::engine::view::shortwave::{Scheduled, Shortwave};
use crate::engine::view::{Clock, Group};

/// The menu section the shortwave screen is filed under.
pub(crate) const SECTION: &str = "listen_sw";
/// The screen width from which CLOCK stands beside NOW.
pub(crate) const CLOCK_FROM: u16 = 140;
/// The screen width from which BAND stands beside STATIONS.
pub(crate) const BAND_FROM: u16 = 120;
/// The widths NOW offers and `W` walks, Hz, the widest first.
pub(crate) const WIDTHS_HZ: [f64; 3] = [9_000.0, 6_000.0, 4_000.0];

/// The engine's shortwave readings, now.
pub(crate) fn readings(state: &crate::ui::View<'_>) -> Group<Shortwave> {
    crate::engine::view::shortwave::shortwave(state, clock())
}

/// Now, or in a test the moment its sample is of: the schedule is read by
/// the clock.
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

/// A distance as the screen says it: `790 km`, `8 010 km`.
pub(crate) fn km(km: f64) -> String {
    let n = km.round() as u64;
    if n < 1000 {
        format!("{n} km")
    } else {
        format!("{} {:03} km", n / 1000, n % 1000)
    }
}

/// How long ago, shortly: `40 s`, `6 min`, `2 h`.
pub(crate) fn ago(s: f64) -> String {
    let s = s.max(0.0);
    if s < 60.0 {
        format!("{s:.0} s")
    } else if s < 3600.0 {
        format!("{:.0} min", (s / 60.0).floor())
    } else {
        format!("{:.0} h", (s / 3600.0).floor())
    }
}

/// Minutes after midnight as `19:00`; 1440 is `24:00`.
pub(crate) fn hhmm(min: u16) -> String {
    format!("{:02}:{:02}", min / 60, min % 60)
}

/// A compass point in words.
pub(crate) fn compass_word(point: &str) -> &'static str {
    match point {
        "N" => "north",
        "NE" => "northeast",
        "E" => "east",
        "SE" => "southeast",
        "S" => "south",
        "SW" => "southwest",
        "W" => "west",
        _ => "northwest",
    }
}

/// A broadcast in a line: `Radio Romania Int. · Romanian · to South Europe`.
pub(crate) fn broadcast_line(s: &Scheduled, to: bool) -> String {
    let target = s.target_words.value().cloned().unwrap_or(s.target.clone());
    let mut parts = vec![s.station.clone()];
    if !s.language.is_empty() {
        parts.push(s.language.clone());
    }
    parts.push(if to { format!("to {target}") } else { target });
    parts.join(" · ")
}

/// The shortwave screen as the approved render has it, for the panels'
/// tests: the embedded B26 schedule at 19:10 UTC on Wednesday 9 December
/// 2026, listening from Vienna on 41 m, Radio Romania International's
/// Romanian service on 7205 kHz heard at 28 dB.
#[cfg(test)]
pub(crate) mod sample {
    use std::cell::Cell;
    use std::collections::VecDeque;
    use std::sync::Arc;
    use std::time::{Duration, Instant, UNIX_EPOCH};

    use crate::signal::listen::bands::band;
    use crate::signal::listen::{Deemphasis, ListenMode};
    use crate::signal::watch::{ChannelPower, Levels};
    use crate::state::listen::ListenTuning;
    use crate::state::watch::{BandHistory, Carrier, Visit};
    use crate::state::SdrMetrics;

    thread_local! {
        /// The moment the panels' readings are of, in a test.
        pub static CLOCK: Cell<Option<u64>> = const { Cell::new(None) };
    }

    /// 19:10 UTC on Wednesday 9 December 2026, milliseconds since 1970.
    pub const EVENING_MS: u64 = 1_796_843_400_000;

    /// The carriers heard, kHz and dB over the band's floor: the render's,
    /// and 7300, where the schedule has nothing.
    pub const HEARD: [(u64, f64); 11] = [
        (7205, 28.0),
        (7215, 22.0),
        (7245, 17.0),
        (7265, 11.0),
        (7290, 15.0),
        (7300, 13.0),
        (7305, 20.0),
        (7325, 17.0),
        (7335, 12.0),
        (7360, 14.0),
        (7385, 16.0),
    ];

    /// The band's spectrum with the carriers on it, a bin each 223 Hz.
    fn spectrum(lo_hz: f64, hi_hz: f64) -> Vec<f32> {
        let bins = ((hi_hz - lo_hz) / 223.0) as usize;
        (0..bins)
            .map(|k| {
                let khz = (lo_hz + k as f64 * 223.0) / 1e3;
                let floor = -110.0 + 2.0 * ((k * 7 % 11) as f64 / 11.0);
                HEARD
                    .iter()
                    .map(|&(c, db)| {
                        let off = (khz - c as f64).abs();
                        if off < 0.3 {
                            -110.0 + db + 10.0
                        } else if off < 4.5 {
                            -110.0 + db - 8.0 - off * 2.0
                        } else {
                            -200.0
                        }
                    })
                    .fold(floor, f64::max) as f32
            })
            .collect()
    }

    /// The moment set for this thread's readings, and the state as the
    /// render has it.
    pub fn tuned() -> SdrMetrics {
        CLOCK.with(|c| c.set(Some(EVENING_MS)));
        let b = band("sw_41").unwrap();
        let mut m = SdrMetrics::fixture().streaming();
        m.home.latitude = Some(48.21);
        m.home.longitude = Some(16.37);
        m.radio.config_sample_rate = 912_000.0;
        m.radio.frequency = crate::signal::watch::worker::centre_for_band(b, 912_000.0)
            .unwrap()
            .round() as u64;
        m.watch.watch(Some(b));
        let channels = b.channels();
        let snr = |hz: u64| HEARD.iter().find(|h| h.0 * 1000 == hz).map(|h| h.1);
        let (lo, hi) = b.edges().unwrap();
        let rows = spectrum(lo, hi);
        m.watch.levels = Some((
            Instant::now(),
            Levels {
                channels: channels
                    .iter()
                    .map(|c| {
                        let s = snr(c.hz).unwrap_or(2.0);
                        Some(ChannelPower {
                            dbfs: s - 110.0,
                            snr_db: s,
                        })
                    })
                    .collect(),
                spectrum_dbfs: rows.clone(),
                floor_dbfs: -110.0,
            },
        ));
        m.watch.carriers = channels
            .iter()
            .map(|c| match snr(c.hz) {
                Some(_) => Carrier::Heard,
                None => Carrier::Quiet,
            })
            .collect();
        m.watch.history = Some(BandHistory {
            row_s: 0.1,
            rows: Arc::new((0..40).map(|_| rows.clone()).collect::<VecDeque<_>>()),
        });
        m.watch.listened_minute = (0..600)
            .map(|k| {
                let t = k as f64 * 0.1;
                (t, 24.0 + 5.0 * (t / 7.0).sin())
            })
            .collect();
        let evening = UNIX_EPOCH + Duration::from_millis(EVENING_MS);
        m.watch.visits.insert(
            "sw_41",
            Visit {
                heard: HEARD.len(),
                at: evening,
            },
        );
        m.watch.visits.insert(
            "sw_49",
            Visit {
                heard: 19,
                at: evening - Duration::from_secs(6 * 60),
            },
        );
        m.watch.visits.insert(
            "sw_31",
            Visit {
                heard: 27,
                at: evening - Duration::from_secs(14 * 60),
            },
        );
        m.listen.tuning = Some(ListenTuning {
            mode: ListenMode::Am,
            hz: 7_205_000,
            bandwidth_hz: 9_000.0,
            deemphasis: Deemphasis::Us50,
        });
        m.listen.volume = 0.6;
        m
    }

    /// The same, with no position set.
    pub fn nowhere() -> SdrMetrics {
        let mut m = tuned();
        m.home.latitude = None;
        m.home.longitude = None;
        m
    }

    /// The state's view with the screen `cols` by `rows`, as the app gives
    /// it.
    pub fn ui(cols: u16, rows: u16) -> crate::ui::UiState {
        crate::ui::UiState {
            screen_cols: cols,
            screen_rows: rows,
            shortwave_band: band("sw_41"),
            drawn_at_ms: u128::from(EVENING_MS),
            ..crate::ui::UiState::default()
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_small_words_read_as_the_screen_says_them() {
        assert_eq!(km(789.6), "790 km");
        assert_eq!(km(8010.2), "8 010 km");
        assert_eq!(ago(360.0), "6 min");
        assert_eq!(ago(42.0), "42 s");
        assert_eq!(hhmm(1140), "19:00");
        assert_eq!(compass_word("E"), "east");
    }

    #[test]
    fn the_sample_is_of_the_evening_it_says() {
        let s = sample::EVENING_MS / 1000;
        assert_eq!(clock::civil(s as i64), (2026, 12, 9, 2));
        assert_eq!(s % 86_400, 19 * 3600 + 600);
    }

    /// The screen through the real layout at the reference sizes: CLOCK
    /// beside NOW from 140 columns, the header's UTC under it; BAND beside
    /// STATIONS from 120; and a small terminal draws without a panic.
    #[test]
    fn the_screen_draws_at_every_size() {
        use std::collections::HashMap;
        let m = sample::tuned();
        let (mut engine, _) = crate::app::App::build_ui("listen_sw", &HashMap::new(), None, true);
        engine.set_preset("listen_sw");
        let theme = crate::Theme::sdr();
        let draw = |w: u16, h: u16| {
            let ui = crate::ui::UiState {
                active_preset: "listen_sw".into(),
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
        for title in ["BANDS╶", "NOW╶", "CLOCK╶", "BAND╶", "STATIONS╶"] {
            assert!(wide.contains(title), "{title} at 191:\n{wide}");
        }
        assert!(!wide.contains("19:10 UTC"), "the clock has it:\n{wide}");
        let mid = draw(130, 31);
        assert!(!mid.contains("CLOCK╶") && mid.contains("BAND╶"), "{mid}");
        assert!(mid.contains("19:10 UTC"), "the header has it:\n{mid}");
        let narrow = draw(100, 30);
        assert!(
            !narrow.contains("BAND╶ ·") && narrow.contains("STATIONS╶"),
            "{narrow}"
        );
        assert!(narrow.contains("NOW╶"), "{narrow}");
        draw(80, 24);
        draw(40, 12);
    }
}
