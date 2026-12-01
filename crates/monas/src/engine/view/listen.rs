// SPDX-License-Identifier: GPL-3.0-or-later
// Copyright (C) 2026 MusiThang <viktor.laszlo92@protonmail.com>

//! What is listened to, and what the listening worker heard.
//!
//! **Two frequencies, never one.** The listening frequency and the radio's
//! centre are given apart, with the channel's offset between them, because
//! a click on a spectrum moves the first and not the second.
//!
//! **The level is the channel's, measured over its own noise.** Its power
//! and the floor beside it come from one spectrum of the stream before the
//! channel filter, so a quiet station made loud by the AM gain still reads
//! quiet here, and the gain says how much was added.

use std::time::Duration;

use serde::Serialize;

use super::pager::Feed;
use super::{Clock, Group, Reading};
use crate::engine::testimony::{Staleness, Testimony};
use crate::signal::listen::settings::{name, Demodulation, SquelchSetting};
use crate::signal::listen::{Deemphasis, SquelchState};
use crate::state::SdrMetrics;

/// How recent a loss of the feed must be to caveat the readings: they
/// describe the last block, and a block is well under this.
const LOSS_WITHIN: Duration = Duration::from_secs(1);

/// What is listened to.
#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct Tuned {
    /// How the channel is turned into sound.
    pub mode: Demodulation,
    /// The listening frequency, Hz.
    pub hz: u64,
    /// The channel's width edge to edge, Hz.
    pub bandwidth_hz: f64,
    /// Broadcast FM's de-emphasis, µs; WFM only uses it.
    pub deemphasis_us: u32,
    /// How far the channel sits from the radio's centre, Hz.
    pub offset_hz: i64,
}

/// The channel's level.
#[derive(Clone, Copy, Debug, PartialEq, Serialize)]
pub struct ChannelLevel {
    /// Everything inside the channel, dB under full scale.
    pub channel_dbfs: f64,
    /// What the channel would hold with nothing on it, from the floor
    /// beside it, dB under full scale.
    pub noise_dbfs: f64,
    /// What is on the channel over that noise, dB.
    pub snr_db: f64,
}

/// Whether the squelch lets the sound through, and why.
#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct SquelchView {
    /// What opens it.
    pub setting: SquelchSetting,
    /// Whether the sound goes through.
    pub open: bool,
    /// Why it is open or shut: the level it stands at against the one it
    /// opens at, the tone heard or missing.
    pub why: String,
}

/// How much faster the sink's clock runs than the radio's, ppm, with its
/// standard error.
#[derive(Clone, Copy, Debug, PartialEq, Serialize)]
pub struct ClockView {
    /// Positive when the sink runs fast.
    pub ppm: f64,
    /// The standard error, from the scatter over the minute measured.
    pub sigma_ppm: f64,
}

/// Where the sound stands on its way out.
#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct OutputView {
    /// Whether a sink takes the sound.
    pub taken: bool,
    /// Sound waiting for the sink, seconds.
    pub latency_s: Reading<f64>,
    /// How much faster the sink's clock runs than the radio's, over the
    /// last minute of it playing.
    pub clock: Reading<ClockView>,
    /// Times the sink found nothing to play, this run.
    pub underruns: u64,
    /// Times sound was dropped unplayed because too much waited, this run.
    pub overruns: u64,
}

/// One place the sound goes.
#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct SinkView {
    /// Which sink: `speakers`, ...
    pub sink: String,
    /// What it plays on, or why it cannot.
    pub playing_on: Reading<String>,
}

/// The listening readings, for their route.
#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct Listen {
    /// What is listened to, as the last listen command set it.
    pub tuned: Reading<Tuned>,
    /// The radio's centre, Hz.
    pub centre_hz: u64,
    /// The channel's power and noise, once measured.
    pub level: Reading<ChannelLevel>,
    /// Whether the squelch is open, and why.
    pub squelch: Reading<SquelchView>,
    /// Whether left and right differ: a broadcast whose pilot is locked.
    pub stereo: Reading<bool>,
    /// The broadcast pilot's deviation, Hz, while it is followed.
    pub pilot_hz: Reading<f32>,
    /// What the AM demodulator added to bring the carrier to full scale, dB.
    pub gain_db: Reading<f32>,
    /// The CTCSS tone on the channel, Hz.
    pub tone_hz: Reading<f32>,
    /// The loudest sample of the last block's sound after the squelch, dB
    /// under full scale.
    pub peak_dbfs: Reading<f64>,
    /// The sound's level, from silence at 0 to full scale at 1.
    pub volume: f32,
    /// Whether the sound is muted, whatever the volume.
    pub muted: bool,
    /// Where the sound stands on its way out.
    pub output: OutputView,
    /// Where the sound goes; empty when nowhere.
    pub sinks: Vec<SinkView>,
    /// The listening feed's account: each gap a fade in the sound.
    pub feed: Feed,
}

/// The listening readings, with their testimony.
pub fn listen(m: &SdrMetrics, clock: Clock) -> Group<Listen> {
    let l = &m.listen;
    const NOT_LISTENING: &str = "nothing is listened to: send the listen command";
    let silent = || {
        l.silent_why.clone().unwrap_or_else(|| match l.tuning {
            None => NOT_LISTENING.to_string(),
            Some(_) => "nothing heard yet".to_string(),
        })
    };
    // Every reading of what was heard is absent for the same reason when
    // there is nothing heard.
    let heard = l.heard.as_ref().filter(|_| l.tuning.is_some());
    let from_heard = |what: &str| match heard {
        Some(_) => format!("no {what} on this channel"),
        None => silent(),
    };
    let tuned = l.tuning.map(|t| Tuned {
        mode: t.mode.into(),
        hz: t.hz,
        bandwidth_hz: t.bandwidth_hz,
        deemphasis_us: match t.deemphasis {
            Deemphasis::Us50 => 50,
            Deemphasis::Us75 => 75,
        },
        offset_hz: t.hz as i64 - m.radio.frequency as i64,
    });
    let level = heard.and_then(|h| h.level).map(|v| ChannelLevel {
        channel_dbfs: v.channel_dbfs,
        noise_dbfs: v.noise_dbfs,
        snr_db: v.snr_db,
    });
    let squelch = heard.map(|h| {
        let (open, why) = match &h.squelch {
            SquelchState::Open(why) => (true, why.clone()),
            SquelchState::Closed(why) => (false, why.clone()),
        };
        SquelchView {
            setting: l.squelch.into(),
            open,
            why,
        }
    });
    let mode = l.tuning.map(|t| Demodulation::from(t.mode));
    let only = |wanted: Demodulation, what: &'static str| {
        let m = mode.map_or("nothing".to_string(), |d| name(d).to_string());
        move || {
            if mode.is_some_and(|d| d != wanted) && heard.is_some() {
                format!("only {} has a {what}; this is {m}", name(wanted))
            } else {
                from_heard(what)
            }
        }
    };
    let out = &l.output;
    let output = OutputView {
        taken: out.taken,
        latency_s: Reading::of(out.latency_s, || "no sink takes the sound".to_string()),
        clock: Reading::of(
            out.clock.map(|c| ClockView {
                ppm: c.ppm,
                sigma_ppm: c.sigma_ppm,
            }),
            || {
                if out.taken {
                    "measured over a minute of the sink playing; not a minute yet".to_string()
                } else {
                    "no sink takes the sound".to_string()
                }
            },
        ),
        underruns: out.underruns,
        overruns: out.overruns,
    };
    let readings = Listen {
        tuned: Reading::of(tuned, || NOT_LISTENING.to_string()),
        centre_hz: m.radio.frequency,
        level: Reading::of(level, || match heard {
            Some(_) => "the channel's level is still being measured".to_string(),
            None => silent(),
        }),
        squelch: Reading::of(squelch, silent),
        stereo: Reading::of(heard.map(|h| h.stereo), silent),
        pilot_hz: Reading::of(
            heard.and_then(|h| h.pilot_hz),
            only(Demodulation::Wfm, "pilot"),
        ),
        gain_db: Reading::of(
            heard.and_then(|h| h.gain_db),
            only(Demodulation::Am, "gain"),
        ),
        tone_hz: Reading::of(
            heard.and_then(|h| h.tone_hz),
            only(Demodulation::Nfm, "tone"),
        ),
        peak_dbfs: Reading::of(heard.and_then(|h| h.peak_dbfs), || match heard {
            Some(_) => "the sound was silent".to_string(),
            None => silent(),
        }),
        volume: l.volume,
        muted: l.muted,
        output,
        sinks: l
            .sinks
            .iter()
            .map(|(sink, s)| SinkView {
                sink: sink.clone(),
                playing_on: match s {
                    Ok(on) => Reading::Value(on.clone()),
                    Err(why) => Reading::Absent(why.clone()),
                },
            })
            .collect(),
        feed: Feed::of(&l.feed),
    };
    let mut testimony = Testimony::resolve(
        m,
        Staleness::NotStreaming,
        None,
        heard.map(|h| clock.unix_ms_of(h.at)),
    );
    testimony.feed_loss = l
        .feed
        .last_loss
        .is_some_and(|t| clock.now.saturating_duration_since(t) <= LOSS_WITHIN);
    testimony.absent = match (l.tuning, &l.silent_why) {
        (None, _) => Some(NOT_LISTENING.to_string()),
        (Some(_), Some(why)) => Some(why.clone()),
        (Some(_), None) => None,
    };
    Group {
        testimony,
        readings,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::signal::listen::clock::ClockReading;
    use crate::signal::listen::{Level, ListenMode, SquelchKind};
    use crate::state::listen::{Heard, ListenTuning};
    use std::time::Instant;

    fn clock() -> Clock {
        Clock {
            now: Instant::now(),
            unix_ms: 1_795_000_000_000,
        }
    }

    fn listening(mode: ListenMode) -> SdrMetrics {
        let mut m = SdrMetrics::fixture().streaming();
        m.radio.frequency = 145_000_000;
        m.listen.tuning = Some(ListenTuning {
            mode,
            hz: 145_500_000,
            bandwidth_hz: 12_500.0,
            deemphasis: Deemphasis::Us50,
        });
        m
    }

    fn heard(m: &mut SdrMetrics, tone: Option<f32>) {
        m.listen.heard = Some(Heard {
            at: Instant::now(),
            level: Some(Level {
                channel_dbfs: -40.0,
                noise_dbfs: -70.0,
                snr_db: 29.99,
            }),
            squelch: SquelchState::Open("the 88.5 Hz tone is on".to_string()),
            stereo: false,
            pilot_hz: None,
            gain_db: None,
            tone_hz: tone,
            peak_dbfs: Some(-6.0),
        });
    }

    #[test]
    fn nothing_listened_to_is_absent_and_says_how_to_start() {
        let g = listen(&SdrMetrics::fixture(), clock());
        let why = g.testimony.absent.as_deref().unwrap();
        assert!(why.contains("send the listen command"), "{why}");
        assert_eq!(g.readings.tuned.absent(), Some(why));
        assert_eq!(g.readings.level.absent(), Some(why));
        assert_eq!(
            g.readings.output.clock.absent(),
            Some("no sink takes the sound")
        );
    }

    /// The view's readings are the worker's own, not a second account.
    #[test]
    fn the_readings_are_what_the_worker_measured() {
        let mut m = listening(ListenMode::Nfm);
        m.listen.squelch = SquelchKind::Tone { hz: 88.5 };
        heard(&mut m, Some(88.5));
        m.listen.output.taken = true;
        m.listen.output.latency_s = Some(0.151);
        m.listen.output.clock = Some(ClockReading {
            ppm: 41.2,
            sigma_ppm: 0.6,
        });
        m.listen.output.underruns = 3;
        m.listen.feed.gaps = 2;
        let g = listen(&m, clock());
        let r = &g.readings;
        assert_eq!(g.testimony.absent, None);
        let t = r.tuned.value().unwrap();
        assert_eq!(
            (t.hz, t.offset_hz, t.mode),
            (145_500_000, 500_000, Demodulation::Nfm)
        );
        assert_eq!(r.centre_hz, 145_000_000);
        let level = r.level.value().unwrap();
        assert_eq!(
            (level.channel_dbfs, level.noise_dbfs, level.snr_db),
            (-40.0, -70.0, 29.99)
        );
        let s = r.squelch.value().unwrap();
        assert!(s.open);
        assert_eq!(s.why, "the 88.5 Hz tone is on");
        assert_eq!(s.setting, SquelchSetting::Tone { hz: 88.5 });
        assert_eq!(r.tone_hz.value(), Some(&88.5));
        assert_eq!(r.peak_dbfs.value(), Some(&-6.0));
        assert_eq!(r.output.latency_s.value(), Some(&0.151));
        assert_eq!(
            r.output.clock.value(),
            Some(&ClockView {
                ppm: 41.2,
                sigma_ppm: 0.6
            })
        );
        assert_eq!((r.output.underruns, r.feed.gaps), (3, 2));
    }

    #[test]
    fn each_sink_says_what_it_plays_on_or_why_not() {
        let mut m = listening(ListenMode::Wfm);
        m.listen.sinks.insert(
            "speakers".into(),
            Err("there is no sound output device".into()),
        );
        let r = listen(&m, clock()).readings;
        assert_eq!(r.sinks.len(), 1);
        assert_eq!(r.sinks[0].sink, "speakers");
        assert_eq!(
            r.sinks[0].playing_on.absent(),
            Some("there is no sound output device")
        );
    }

    #[test]
    fn a_reading_another_mode_makes_says_whose_it_is() {
        let mut m = listening(ListenMode::Nfm);
        heard(&mut m, None);
        let r = listen(&m, clock()).readings;
        assert_eq!(
            r.pilot_hz.absent(),
            Some("only WFM has a pilot; this is NFM")
        );
        assert_eq!(r.gain_db.absent(), Some("only AM has a gain; this is NFM"));
        assert_eq!(r.tone_hz.absent(), Some("no tone on this channel"));
    }

    #[test]
    fn a_channel_that_cannot_be_heard_says_why_everywhere() {
        let mut m = listening(ListenMode::Nfm);
        m.listen.silent_why =
            Some("a channel 2000 kHz from the centre leaves the captured span".into());
        let g = listen(&m, clock());
        let why = g.testimony.absent.clone().unwrap();
        assert!(why.contains("captured span"));
        assert_eq!(g.readings.level.absent(), Some(why.as_str()));
        assert!(
            g.readings.tuned.value().is_some(),
            "what was asked is still said"
        );
    }

    #[test]
    fn a_recent_loss_of_the_feed_caveats_the_readings() {
        let mut m = listening(ListenMode::Nfm);
        heard(&mut m, None);
        m.listen.feed.last_loss = Some(Instant::now());
        assert!(listen(&m, clock()).testimony.feed_loss);
        m.listen.feed.last_loss = Instant::now().checked_sub(Duration::from_secs(5));
        assert!(!listen(&m, clock()).testimony.feed_loss);
    }
}
