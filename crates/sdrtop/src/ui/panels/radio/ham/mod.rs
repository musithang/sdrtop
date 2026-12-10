// SPDX-License-Identifier: GPL-3.0-or-later
// Copyright (C) 2026 MusiThang <viktor.laszlo92@protonmail.com>

//! The ham voice screen: the radio amateurs' SSB phone segments, 160 m to
//! 70 cm.
//!
//! - `bands` (BANDS): a tile per band, its sideband, and the voices heard
//!   there and when.
//! - `now` (NOW): the frequency listened to, how it is heard, and its last
//!   two minutes, who talked when.
//! - `waterfall` (WATERFALL): the whole segment as it was heard, and a loupe
//!   on the listened frequency.
//! - `voices` (VOICES): the signals in the segment by frequency.
//! - `beacons` (BEACONS): the NCDXF beacons on the band's beacon frequency.
//!
//! Every figure is the engine's (`engine::view::ham`, and the band's
//! history as the watch worker measured it); what is here is only how it is
//! drawn.

pub mod bands;
pub mod beacons;
pub mod now;
pub mod voices;
pub mod waterfall;

pub use bands::HamBandsPanel;
pub use beacons::HamBeaconsPanel;
pub use now::HamNowPanel;
pub use voices::HamVoicesPanel;
pub use waterfall::HamWaterfallPanel;

use crate::engine::view::ham::Ham;
use crate::engine::view::{Clock, Group};

/// The menu section the ham voice screen is filed under.
pub(crate) const SECTION: &str = "listen_ham";
/// The screen width from which VOICES stands at the right.
pub(crate) const VOICES_FROM: u16 = 120;
/// The screen size from which BEACONS stands under VOICES: columns, rows.
pub(crate) const BEACONS_FROM: (u16, u16) = (170, 38);
/// The widths NOW offers and `W` walks, Hz.
pub(crate) const WIDTHS_HZ: [f64; 3] = [2_400.0, 2_700.0, 3_000.0];
/// The loupe's reach either side of the listened frequency that `z`
/// walks, Hz.
pub(crate) const LOUPES_HZ: [u32; 3] = [5_000, 12_000, 25_000];

/// The engine's ham readings, now.
pub(crate) fn readings(state: &crate::ui::View<'_>) -> Group<Ham> {
    crate::engine::view::ham::ham(state, clock())
}

/// Now, or in a test the moment its sample is of: the beacons are read by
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

/// A frequency in kHz to 100 Hz, thousands apart: `14 240.0`.
pub(crate) fn khz(hz: f64) -> String {
    let tenths = (hz / 100.0).round().max(0.0) as u64;
    let (whole, frac) = (tenths / 10, tenths % 10);
    if whole >= 1000 {
        format!("{} {:03}.{frac}", whole / 1000, whole % 1000)
    } else {
        format!("{whole}.{frac}")
    }
}

/// Whole kHz, thousands apart: `14 125`.
pub(crate) fn whole_khz(hz: u64) -> String {
    let k = (hz as f64 / 1e3).round() as u64;
    if k >= 1000 {
        format!("{} {:03}", k / 1000, k % 1000)
    } else {
        k.to_string()
    }
}

/// How long, shortly: `40 s`, `6 min`, `2 h`.
pub(crate) fn ago(s: f64) -> String {
    crate::ui::panels::radio::shortwave::ago(s)
}

/// The ham voice screen as the approved render has it, for the panels'
/// tests: 20 m at 13:40:20 UTC on Wednesday 9 December 2026, listening
/// from Vienna on an Airspy HF+ to 14 240 kHz in USB, ten voices on the
/// band, VR2B's turn on the beacon frequency just begun.
#[cfg(test)]
pub(crate) mod sample {
    use std::cell::Cell;
    use std::collections::VecDeque;
    use std::sync::Arc;
    use std::time::{Duration, Instant, UNIX_EPOCH};

    use crate::signal::listen::bands::band;
    use crate::signal::listen::{Deemphasis, ListenMode};
    use crate::signal::watch::{Levels, Signal, SignalKind};
    use crate::state::listen::ListenTuning;
    use crate::state::watch::{BandHistory, BeaconHeard, Visit};
    use crate::state::SdrMetrics;

    thread_local! {
        /// The moment the panels' readings are of, in a test.
        pub static CLOCK: Cell<Option<u64>> = const { Cell::new(None) };
    }

    /// 13:40:20 UTC on Wednesday 9 December 2026, milliseconds since 1970.
    pub const AFTERNOON_MS: u64 = 1_796_823_620_000;
    /// The stream's clock at that moment, seconds: fifty minutes in.
    pub const NOW_S: f64 = 3_000.0;
    /// The history's bin, Hz.
    pub const BIN_HZ: f64 = 50.0;
    /// The first bin: 500 Hz under the beacon frequency, Hz.
    pub const FIRST_HZ: f64 = 14_099_500.0;
    /// The bins, to 14 350 kHz.
    pub const BINS: usize = 5_011;
    /// The floor, dB under full scale.
    pub const FLOOR_DBFS: f32 = -110.0;
    /// The rows of history, a tenth of a second each.
    pub const ROWS: usize = 160;

    /// The signals on the band: carrier kHz, kind, dB over the floor, on
    /// the air since and last heard, seconds before now.
    pub const HEARD: [(f64, SignalKind, f64, f64, f64); 12] = [
        (14_100.0, SignalKind::Carrier, 30.0, 3_000.0, 0.0),
        (14_140.0, SignalKind::Voice, 14.0, 720.0, 0.0),
        (14_155.0, SignalKind::Voice, 22.0, 1_860.0, 4.0),
        (14_178.0, SignalKind::Voice, 8.0, 40.0, 0.0),
        (14_195.0, SignalKind::Voice, 30.0, 2_640.0, 0.0),
        (14_205.0, SignalKind::Voice, 18.0, 540.0, 11.0),
        (14_222.0, SignalKind::Voice, 11.0, 1_020.0, 0.0),
        (14_230.0, SignalKind::Steady, 12.0, 2_000.0, 0.0),
        (14_240.0, SignalKind::Voice, 25.0, 360.0, 0.0),
        (14_270.0, SignalKind::Voice, 9.0, 50.0, 0.0),
        (14_285.0, SignalKind::Voice, 7.0, 1_380.0, 38.0),
        (14_313.0, SignalKind::Voice, 16.0, 900.0, 0.0),
    ];

    /// The listened frequency's overs in the last two minutes, seconds into
    /// them: from, to. The last is still on the air.
    pub const OVERS: [(f64, f64); 5] = [
        (3.0, 25.0),
        (27.0, 62.0),
        (64.0, 83.0),
        (85.0, 112.0),
        (115.0, 120.0),
    ];

    /// The listened frequency, Hz.
    pub const LISTENED_HZ: u64 = 14_240_000;

    /// One row of the band, `row` tenths of a second before now: each
    /// signal over its passband (a voice in bursts), the floor elsewhere.
    pub fn row(age: usize) -> Vec<f32> {
        (0..BINS)
            .map(|k| {
                let hz = FIRST_HZ + k as f64 * BIN_HZ;
                let ripple = ((k * 7 + age * 3) % 11) as f32 / 11.0;
                let mut v = FLOOR_DBFS + ripple;
                for &(c, kind, db, _, _) in &HEARD {
                    let c = c * 1e3;
                    let on = match kind {
                        SignalKind::Carrier => (hz - c).abs() <= BIN_HZ,
                        SignalKind::Steady => (hz - c).abs() <= 800.0,
                        SignalKind::Voice => {
                            (c + 300.0..=c + 2_700.0).contains(&hz)
                                && !(age / 7 + k).is_multiple_of(5)
                        }
                    };
                    if on {
                        v = v.max(FLOOR_DBFS + db as f32);
                    }
                }
                v
            })
            .collect()
    }

    /// The moment set for this thread's readings, and the state as the
    /// render has it.
    pub fn twenty() -> SdrMetrics {
        CLOCK.with(|c| c.set(Some(AFTERNOON_MS)));
        let b = band("ssb_20").unwrap();
        let mut m = SdrMetrics::fixture().airspyhf().streaming();
        m.home.latitude = Some(48.21);
        m.home.longitude = Some(16.37);
        m.radio.config_sample_rate = 912_000.0;
        m.radio.frequency = 14_325_000;
        m.watch.watch(Some(b));
        m.watch.now_s = NOW_S;
        m.watch.window = Some((14_125_000.0, 14_350_000.0));
        m.watch.grid = Some((FIRST_HZ, BIN_HZ));
        m.watch.floor = Arc::new(vec![FLOOR_DBFS; BINS]);
        let rows: VecDeque<Vec<f32>> = (0..ROWS).rev().map(row).collect();
        m.watch.levels = Some((
            Instant::now(),
            Levels {
                channels: Vec::new(),
                spectrum_dbfs: row(0),
                floor_dbfs: f64::from(FLOOR_DBFS),
            },
        ));
        m.watch.history = Some(BandHistory {
            row_s: 0.1,
            rows: Arc::new(rows),
        });
        m.watch.signals = Arc::new(
            HEARD
                .iter()
                .map(|&(c, kind, db, since, last)| Signal {
                    carrier_hz: c * 1e3,
                    snr_db: db,
                    kind,
                    first_s: NOW_S - since,
                    last_s: NOW_S - last,
                })
                .collect(),
        );
        m.watch.listened_two = (0..1200)
            .map(|i| {
                let t = i as f64 * 0.1;
                let on = OVERS
                    .iter()
                    .any(|&(a, b)| (a..b).contains(&t) || t >= 119.9);
                let db = if on {
                    25.0 - 3.0 * (t / 5.0).sin()
                } else {
                    1.0
                };
                (NOW_S - 120.0 + t, db)
            })
            .collect();
        let utc = (AFTERNOON_MS / 1000) as i64;
        let dashes = [
            ("4U1UN", [true, false, false, false]),
            ("4S7B", [true, false, false, false]),
            ("ZS6DN", [true, true, false, false]),
            ("5Z4B", [true, true, false, false]),
            ("4X6TU", [true, true, true, false]),
            ("OH2B", [true, true, true, true]),
            ("CS3B", [true, true, true, false]),
            ("LU4AA", [true, false, false, false]),
            ("RR9O", [true, true, false, false]),
            ("VR2B", [true, false, false, false]),
        ];
        let beacons = monas::sked::ncdxf::BEACONS;
        m.watch.beacon = Some(BeaconHeard {
            freq_hz: 14_100_000,
            slots: dashes
                .iter()
                .map(|(call, d)| {
                    let i = beacons.iter().position(|b| b.call == *call).unwrap();
                    (i, (utc - 100, *d))
                })
                .collect(),
            clock_off_s: Some(0.2),
        });
        let at = UNIX_EPOCH + Duration::from_millis(AFTERNOON_MS);
        for (id, heard, min) in [
            ("ssb_80", 9, 41),
            ("ssb_40", 14, 8),
            ("ssb_20", 10, 0),
            ("ssb_17", 4, 3),
            ("ssb_15", 6, 12),
            ("ssb_10", 2, 20),
        ] {
            m.watch.visits.insert(
                id,
                Visit {
                    heard,
                    at: at - Duration::from_secs(min * 60),
                },
            );
        }
        m.listen.tuning = Some(ListenTuning {
            mode: ListenMode::Usb,
            hz: LISTENED_HZ,
            bandwidth_hz: 2_700.0,
            deemphasis: Deemphasis::Us50,
        });
        m.listen.volume = 0.6;
        m
    }

    /// The same, with no position set.
    pub fn nowhere() -> SdrMetrics {
        let mut m = twenty();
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
            ham_band: band("ssb_20"),
            drawn_at_ms: u128::from(AFTERNOON_MS),
            ..crate::ui::UiState::default()
        }
    }

    /// `preset`'s screen through the real layout, `w` by `h`, as lines.
    pub fn screen(m: &SdrMetrics, w: u16, h: u16) -> String {
        use std::collections::HashMap;
        let (mut engine, _) =
            crate::app::App::build_ui(super::SECTION, &HashMap::new(), None, true);
        engine.set_preset(super::SECTION);
        let theme = crate::Theme::sdr();
        let ui = crate::ui::UiState {
            active_preset: super::SECTION.into(),
            section: super::SECTION.into(),
            ..ui(w, h)
        };
        let mut t = ratatui::Terminal::new(ratatui::backend::TestBackend::new(w, h)).unwrap();
        t.draw(|f| engine.draw(f, &crate::ui::View::new(m, &ui), &theme))
            .unwrap();
        let buf = t.backend().buffer().clone();
        (0..h)
            .map(|y| (0..w).map(|x| buf[(x, y)].symbol()).collect::<String>())
            .collect::<Vec<_>>()
            .join("\n")
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_small_words_read_as_the_screen_says_them() {
        assert_eq!(khz(14_240_000.0), "14 240.0");
        assert_eq!(khz(1_843_049.0), "1 843.0");
        assert_eq!(khz(144_300_000.0), "144 300.0");
        assert_eq!(whole_khz(14_125_000), "14 125");
        assert_eq!(ago(720.0), "12 min");
    }

    #[test]
    fn the_sample_is_of_the_afternoon_it_says() {
        let s = sample::AFTERNOON_MS / 1000;
        assert_eq!(
            crate::ui::panels::radio::shortwave::clock::civil(s as i64),
            (2026, 12, 9, 2)
        );
        assert_eq!(s % 86_400, 13 * 3600 + 40 * 60 + 20);
    }

    /// BEACONS goes first, under 170 columns or 38 rows.
    #[test]
    fn beacons_go_under_170_by_38() {
        let m = sample::twenty();
        assert!(sample::screen(&m, 191, 41).contains("BEACONS╶"));
        assert!(sample::screen(&m, 191, 41).contains("VOICES╶"));
        let short = sample::screen(&m, 191, 37);
        assert!(
            !short.contains("BEACONS╶") && short.contains("VOICES╶"),
            "{short}"
        );
        let narrow = sample::screen(&m, 169, 41);
        assert!(
            !narrow.contains("BEACONS╶") && narrow.contains("VOICES╶"),
            "{narrow}"
        );
    }

    /// VOICES gives way under 120 columns; NOW and the waterfall take the
    /// width.
    #[test]
    fn voices_go_under_120() {
        let m = sample::twenty();
        let mid = sample::screen(&m, 130, 31);
        assert!(
            mid.contains("VOICES╶") && !mid.contains("BEACONS╶"),
            "{mid}"
        );
        let narrow = sample::screen(&m, 119, 31);
        assert!(!narrow.contains("VOICES╶"), "{narrow}");
        assert!(
            narrow.contains("NOW╶") && narrow.contains("WATERFALL╶"),
            "{narrow}"
        );
    }

    /// The screen through the real layout at the reference sizes, and on a
    /// small terminal without a panic.
    #[test]
    fn the_screen_draws_at_every_size() {
        let m = sample::twenty();
        let wide = sample::screen(&m, 191, 41);
        for title in ["BANDS╶", "NOW╶", "WATERFALL╶", "VOICES╶", "BEACONS╶"] {
            assert!(wide.contains(title), "{title} at 191:\n{wide}");
        }
        let mid = sample::screen(&m, 130, 31);
        for title in ["BANDS╶", "NOW╶", "WATERFALL╶", "VOICES╶"] {
            assert!(mid.contains(title), "{title} at 130:\n{mid}");
        }
        let narrow = sample::screen(&m, 100, 30);
        for title in ["BANDS╶", "NOW╶", "WATERFALL╶"] {
            assert!(narrow.contains(title), "{title} at 100:\n{narrow}");
        }
        sample::screen(&m, 80, 24);
        sample::screen(&m, 40, 12);
        sample::screen(&sample::nowhere(), 191, 41);
    }
}
