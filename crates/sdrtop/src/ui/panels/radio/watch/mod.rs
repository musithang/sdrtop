// SPDX-License-Identifier: GPL-3.0-or-later
// Copyright (C) 2026 MusiThang <viktor.laszlo92@protonmail.com>

//! The band watch's screen: a band's every channel at once, for a band
//! people talk on in turns, such as PMR446.
//!
//! - `now` (NOW): who is talking, on which channel, with which code, and
//!   whether the sound follows them.
//! - `activity` (ACTIVITY): every channel against time.
//! - `calls` (CALLS): the conversations, the latest first.
//! - `band` (BAND): the band's spectrum and its last minute.
//!
//! Every figure is the engine's (`engine::view::watch`); what is here is
//! only how it is drawn.

pub mod activity;
pub mod band;
pub mod calls;
pub mod now;

pub use activity::WatchActivityPanel;
pub use band::WatchBandPanel;
pub use calls::WatchCallsPanel;
pub use now::WatchNowPanel;

use crate::engine::view::watch::Watch;
use crate::engine::view::{Clock, Group};

/// The engine's watch readings, now.
pub(crate) fn readings(state: &crate::ui::View<'_>) -> Group<Watch> {
    crate::engine::view::watch::watch(state, Clock::now())
}

/// A duration as the screen says it: `0:12`, `1:51`, `1 h`.
pub(crate) fn mmss(s: f64) -> String {
    let s = s.max(0.0) as u64;
    if s < 3600 {
        format!("{}:{:02}", s / 60, s % 60)
    } else {
        format!("{} h", s / 3600)
    }
}

/// A frequency as the handhelds' channel plan prints it: `446.031 25`.
pub(crate) fn grouped_mhz(hz: u64) -> String {
    let s = format!("{:.5}", hz as f64 / 1e6);
    let (int, frac) = s.split_once('.').unwrap_or((&s, ""));
    format!("{int}.{} {}", &frac[..3], &frac[3..])
}

/// The local time of day of a Unix time in milliseconds.
pub(crate) fn clock_of(unix_ms: u64) -> String {
    crate::ui::panels::core::log::fmt_clock(unix_ms / 1000)
}

/// Channel numbers as a list a person reads: `16`, `2, 4-6, 9`.
pub(crate) fn ranges(numbers: &[u8]) -> String {
    let mut out: Vec<String> = Vec::new();
    let mut i = 0;
    while i < numbers.len() {
        let mut j = i;
        while j + 1 < numbers.len() && numbers[j + 1] == numbers[j] + 1 {
            j += 1;
        }
        out.push(match j - i {
            0 => numbers[i].to_string(),
            1 => format!("{}, {}", numbers[i], numbers[j]),
            _ => format!("{}-{}", numbers[i], numbers[j]),
        });
        i = j + 1;
    }
    out.join(", ")
}

/// `1st`, `2nd`, `3rd`, `6th`, `11th`, `22nd`.
pub(crate) fn ordinal(n: u32) -> String {
    let suffix = match (n % 10, n % 100) {
        (_, 11..=13) => "th",
        (1, _) => "st",
        (2, _) => "nd",
        (3, _) => "rd",
        _ => "th",
    };
    format!("{n}{suffix}")
}

/// A state with PMR446 watched and half an hour of made-up traffic on it,
/// for the panels' tests: two people on ch 3 with code 8 talking back and
/// forth (on now, and followed), children on ch 1, a site crew on ch 7 with
/// code 12 talking over them unheard, a carrier stuck on ch 16 that was
/// skipped.
#[cfg(test)]
pub(crate) mod sample {
    use std::collections::{BTreeSet, VecDeque};
    use std::sync::Arc;
    use std::time::{Instant, SystemTime};

    use crate::signal::listen::bands::band;
    use crate::signal::listen::{Deemphasis, ListenMode};
    use crate::signal::watch::{ChannelPower, Levels, Tracker};
    use crate::state::listen::ListenTuning;
    use crate::state::SdrMetrics;

    /// The session's length, seconds: it began 42:38 before now.
    pub const NOW_S: f64 = 2558.0;

    /// One over: channel (from 0), its code, when it began (seconds before
    /// now), how long it lasted (None: it lasts), its level, and whether the
    /// listener was on it.
    #[derive(Clone, Copy)]
    pub struct Tx {
        pub ch: usize,
        pub tone: Option<f32>,
        pub ago: f64,
        pub dur: Option<f64>,
        pub db: f64,
        pub heard: bool,
    }

    /// A conversation: overs (length, then the pause after it) from `ago`
    /// on, their levels taken in turn.
    fn conv(
        out: &mut Vec<Tx>,
        ch: usize,
        tone: Option<f32>,
        ago: f64,
        overs: &[(f64, f64)],
        levels: &[f64],
        heard: bool,
    ) {
        let mut t = ago;
        for (i, (d, gap)) in overs.iter().enumerate() {
            out.push(Tx {
                ch: ch - 1,
                tone,
                ago: t,
                dur: Some(*d),
                db: levels[i % levels.len()],
                heard,
            });
            t -= d + gap;
        }
    }

    pub fn traffic() -> Vec<Tx> {
        let mut tx = Vec::new();
        let c3 = Some(88.5);
        conv(
            &mut tx,
            3,
            c3,
            77.0,
            &[(8.0, 4.0), (5.0, 3.0), (12.0, 4.0), (6.0, 3.0), (9.0, 0.0)],
            &[31.0, 18.0],
            true,
        );
        tx.push(Tx {
            ch: 2,
            tone: c3,
            ago: 12.0,
            dur: None,
            db: 31.0,
            heard: true,
        });
        conv(
            &mut tx,
            3,
            c3,
            610.0,
            &[(6.0, 3.0), (11.0, 5.0), (4.0, 2.0), (7.0, 0.0)],
            &[29.0, 17.0],
            true,
        );
        conv(
            &mut tx,
            3,
            c3,
            1500.0,
            &[(9.0, 4.0), (6.0, 0.0)],
            &[30.0, 16.0],
            true,
        );
        conv(&mut tx, 1, None, 165.0, &[(4.0, 0.0)], &[19.0], true);
        conv(
            &mut tx,
            1,
            None,
            430.0,
            &[(3.0, 2.0), (5.0, 2.0), (2.0, 0.0)],
            &[21.0, 23.0],
            true,
        );
        conv(
            &mut tx,
            7,
            Some(100.0),
            92.0,
            &[(6.0, 2.0), (9.0, 2.0), (4.0, 0.0)],
            &[22.0, 14.0],
            false,
        );
        conv(
            &mut tx,
            7,
            Some(100.0),
            330.0,
            &[(5.0, 3.0), (8.0, 0.0)],
            &[21.0, 14.0],
            true,
        );
        conv(&mut tx, 9, Some(74.4), 720.0, &[(5.0, 0.0)], &[15.0], true);
        conv(&mut tx, 12, None, 52.0, &[(2.0, 0.0)], &[17.0], false);
        tx.push(Tx {
            ch: 15,
            tone: None,
            ago: 1100.0,
            dur: Some(820.0),
            db: 16.0,
            heard: false,
        });
        tx
    }

    /// The band's spectrum with `ch` (dBFS per channel) on it: a channel
    /// 12.5 kHz wide, 205 bins of about a kilohertz across 200 kHz, a
    /// little ripple on the floor so it reads as a floor.
    fn spectrum(ch: &[Option<ChannelPower>]) -> Vec<f32> {
        (0..205)
            .map(|k| {
                let khz = k as f64 * 200.0 / 205.0;
                let floor = -100.0 + 1.5 * ((k * 7 % 11) as f64 / 11.0);
                ch.iter()
                    .enumerate()
                    .filter_map(|(i, p)| {
                        let centre = 6.25 + 12.5 * i as f64;
                        let off = (khz - centre).abs();
                        let p = p.as_ref()?;
                        (p.snr_db > 0.0 && off < 5.0).then_some(p.dbfs - off * off * 0.8)
                    })
                    .fold(floor, f64::max) as f32
            })
            .collect()
    }

    /// The tracker `traffic` makes, pushed a level each tenth of a second,
    /// the levels last pushed, and the last minute of spectrum, a row each.
    pub fn tracked(traffic: &[Tx]) -> (Tracker, Levels, VecDeque<Vec<f32>>) {
        let mut t = Tracker::new(16);
        let mut last = None;
        let mut history: VecDeque<Vec<f32>> = VecDeque::new();
        let steps = (NOW_S * 10.0) as usize;
        for k in 0..=steps {
            let at = k as f64 / 10.0;
            let ago = NOW_S - at;
            let mut ch = vec![
                Some(ChannelPower {
                    dbfs: -100.0,
                    snr_db: 0.0
                });
                16
            ];
            let mut listened = None;
            for x in traffic {
                let on = ago <= x.ago + 1e-9 && x.dur.is_none_or(|d| ago > x.ago - d + 1e-9);
                if on {
                    ch[x.ch] = Some(ChannelPower {
                        dbfs: x.db - 100.0,
                        snr_db: x.db,
                    });
                    if x.heard {
                        listened = Some((x.ch, x.tone));
                    }
                }
            }
            let levels = Levels {
                spectrum_dbfs: spectrum(&ch),
                channels: ch,
                floor_dbfs: -100.0,
            };
            if ago < 60.0 {
                history.push_back(levels.spectrum_dbfs.clone());
            }
            t.push(&levels, at, false, 12.0);
            t.note_listened(listened.map(|l| l.0), listened.and_then(|l| l.1));
            last = Some(levels);
        }
        (t, last.expect("a level"), history)
    }

    /// PMR446 watched, streaming, with [`traffic`] on it, listening on ch 3.
    pub fn watching() -> SdrMetrics {
        watching_with(&traffic(), 2)
    }

    /// PMR446 watched with `traffic`, listening on channel `listened` (from
    /// 0).
    pub fn watching_with(traffic: &[Tx], listened: usize) -> SdrMetrics {
        let mut m = SdrMetrics::fixture().streaming();
        m.radio.frequency = 445_600_000;
        m.radio.config_sample_rate = 2_400_000.0;
        m.watch.watch(band("pmr446"));
        let hz = band("pmr446").unwrap().channels()[listened].hz;
        m.listen.tuning = Some(ListenTuning {
            mode: ListenMode::Nfm,
            hz,
            bandwidth_hz: 12_500.0,
            deemphasis: Deemphasis::Us50,
        });
        let (tracker, levels, history) = tracked(traffic);
        m.watch.history = Some(crate::state::watch::BandHistory {
            row_s: 0.1,
            rows: Arc::new(history),
        });
        m.watch.tracker = Some(Arc::new(tracker));
        m.watch.levels = Some((Instant::now(), levels));
        m.watch.now_s = NOW_S;
        m.watch.now_wall = Some(SystemTime::now());
        m.watch.skipped = BTreeSet::from([15]);
        m.listen.squelch = crate::signal::listen::SquelchKind::Snr { open_db: 12.0 };
        m.watch.open_db = 12.0;
        m.watch.lit_at_default = false;
        m.listen.volume = 0.75;
        m
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_small_words_read_as_the_screen_says_them() {
        assert_eq!(mmss(12.4), "0:12");
        assert_eq!(mmss(111.0), "1:51");
        assert_eq!(mmss(7300.0), "2 h");
        assert_eq!(grouped_mhz(446_031_250), "446.031 25");
        assert_eq!(ordinal(1), "1st");
        assert_eq!(ordinal(6), "6th");
        assert_eq!(ordinal(12), "12th");
        assert_eq!(ordinal(22), "22nd");
        assert_eq!(ranges(&[16]), "16");
        assert_eq!(ranges(&[2, 4, 5, 6, 9, 10]), "2, 4-6, 9, 10");
    }
}
