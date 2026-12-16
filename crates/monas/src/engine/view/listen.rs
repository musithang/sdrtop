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
use crate::signal::rds::PTY_NAMES;
use crate::state::SdrMetrics;
use crate::state::{RDS_AGED_AFTER, RDS_DROPPED_AFTER};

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

/// RDS on the channel, as a listener says it: the station's name and what
/// it plays, the code for whoever wants it, and how old all of it is.
#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct RdsView {
    /// The station's name (PS). While it is still being read, the letters
    /// so far, the rest as spaces; `ps_whole` says which.
    pub ps: Reading<String>,
    /// Whether every letter of the name has been read.
    pub ps_whole: bool,
    /// The programme type, by its name in the European RDS table.
    pub pty: Reading<String>,
    /// Programme identification, the station's code, as four hex digits.
    pub pi: Reading<String>,
    /// RadioText, when the station sends it: while it is still being read,
    /// the letters so far; `rt_whole` says when it is all there.
    pub rt: Reading<String>,
    /// Whether all of the RadioText has been read.
    pub rt_whole: bool,
    /// Whether the decoder holds block sync now.
    pub sync: bool,
    /// Since the last good group, seconds.
    pub age_s: f64,
    /// Past the few seconds after which the name is said with its age.
    pub aged: bool,
}

/// A station's name as its RDS gave it, where it was heard: what the dial
/// prints, never a name from a list.
#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct NameView {
    /// The listening frequency it was heard on, Hz.
    pub hz: u64,
    pub ps: String,
    /// The programme type, by its name.
    pub pty: Option<String>,
    /// Since it was last read whole, seconds.
    pub age_s: f64,
}

/// What you hear, drawn: the spectrogram of the sound after the squelch.
#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct SoundSpectrum {
    /// The bands' edges, Hz, lowest first: one more than a column's values.
    pub edges_hz: Vec<f32>,
    /// The time a column stands for, seconds.
    pub column_s: f64,
    /// The columns, oldest first, each a band's power in dB under full scale,
    /// lowest band first.
    pub columns: Vec<Vec<f32>>,
}

/// One place the sound goes.
#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct SinkView {
    /// Which sink: `speakers`, ...
    pub sink: String,
    /// What it plays on, or why it cannot.
    pub playing_on: Reading<String>,
}

/// Where sync AM's loop stands on the carrier.
#[derive(Clone, Copy, Debug, PartialEq, Serialize)]
pub struct CarrierLock {
    /// Whether the loop holds the carrier in phase; when it does not, the
    /// sound is the envelope's.
    pub locked: bool,
    /// How far the carrier is off the listening frequency, Hz.
    pub offset_hz: f64,
    /// The upper sideband's share of the sound, while locked: 0.5 with
    /// both sides heard alike, toward 0 with the upper left out for a
    /// neighbour on it, toward 1 with the lower; null while not locked.
    pub upper_share: Option<f64>,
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
    /// Sync AM's loop on the carrier.
    pub sync: Reading<CarrierLock>,
    /// The steady carriers a sideband's notch takes out of the sound, Hz
    /// of the sound; empty while it takes none.
    pub notched_hz: Reading<Vec<f32>>,
    /// The share of the last block the noise blanker cut out of the
    /// radio's stream, 0 to 1.
    pub blanked: Reading<f64>,
    /// The loudest sample of the last block's sound after the squelch, dB
    /// under full scale.
    pub peak_dbfs: Reading<f64>,
    /// The sound's level, from silence at 0 to full scale at 1.
    pub volume: f32,
    /// Whether the sound is muted, whatever the volume.
    pub muted: bool,
    /// Whether the voice modes' noise reduction is switched on.
    pub denoise: bool,
    /// Where the sound stands on its way out.
    pub output: OutputView,
    /// Where the sound goes; empty when nowhere.
    pub sinks: Vec<SinkView>,
    /// RDS on the channel listened to.
    pub rds: Reading<RdsView>,
    /// The names read whole on this run, by frequency, lowest first.
    pub names: Vec<NameView>,
    /// What you hear, drawn.
    pub sound_spectrum: Reading<SoundSpectrum>,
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
        sync: Reading::of(
            heard.and_then(|h| h.sync).map(|s| CarrierLock {
                locked: s.locked,
                offset_hz: s.offset_hz,
                upper_share: s.upper_share,
            }),
            only(Demodulation::Sam, "carrier lock"),
        ),
        notched_hz: Reading::of(
            heard
                .filter(|_| matches!(mode, Some(Demodulation::Lsb | Demodulation::Usb)))
                .map(|h| h.notched_hz.clone()),
            || match (mode, heard) {
                (Some(d), Some(_)) if !matches!(d, Demodulation::Lsb | Demodulation::Usb) => {
                    format!("only LSB and USB have a notch; this is {}", name(d))
                }
                _ => from_heard("notch"),
            },
        ),
        blanked: Reading::of(heard.and_then(|h| h.blanked), || match (mode, heard) {
            (Some(d @ (Demodulation::Nfm | Demodulation::Wfm)), Some(_)) => {
                format!("FM's limiter takes the clicks; this is {}", name(d))
            }
            _ => from_heard("blanker"),
        }),
        peak_dbfs: Reading::of(heard.and_then(|h| h.peak_dbfs), || match heard {
            Some(_) => "the sound was silent".to_string(),
            None => silent(),
        }),
        volume: l.volume,
        muted: l.muted,
        denoise: l.denoise,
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
        rds: rds_view(l, mode, clock),
        sound_spectrum: Reading::of(
            l.heard_spectrum
                .as_ref()
                .filter(|_| heard.is_some())
                .map(|h| SoundSpectrum {
                    edges_hz: h.edges_hz.to_vec(),
                    column_s: h.column_s,
                    columns: h.columns.to_vec(),
                }),
            silent,
        ),
        names: l
            .names
            .iter()
            .map(|(hz, n)| NameView {
                hz: *hz,
                ps: n.ps.clone(),
                pty: n.pty.map(pty_name),
                age_s: clock.now.saturating_duration_since(n.heard).as_secs_f64(),
            })
            .collect(),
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

/// A programme type's name in the European RDS table.
fn pty_name(pty: u8) -> String {
    PTY_NAMES
        .get(pty as usize)
        .map_or_else(|| format!("type {pty}"), |n| (*n).to_string())
}

/// RDS as the view gives it: absent with the reason off broadcast FM, before
/// anything was read, and once the groups stopped too long ago to stand for
/// the station; aged, with its age, before that.
fn rds_view(
    l: &crate::state::ListenState,
    mode: Option<Demodulation>,
    clock: Clock,
) -> Reading<RdsView> {
    match mode {
        None => return Reading::Absent("nothing is listened to".to_string()),
        Some(Demodulation::Wfm) => {}
        Some(other) => {
            return Reading::Absent(format!("RDS is broadcast FM's; this is {}", name(other)))
        }
    }
    let Some(r) = l.rds.as_ref() else {
        return Reading::Absent("no RDS read yet".to_string());
    };
    let Some(last) = r.last_group else {
        return Reading::Absent(
            "no RDS read yet: the station may not send it, or the signal is too weak for it"
                .to_string(),
        );
    };
    let age = clock.now.saturating_duration_since(last);
    if age > RDS_DROPPED_AFTER {
        return Reading::Absent(format!(
            "no RDS group for {:.0} s: what was read no longer stands for the station",
            age.as_secs_f64()
        ));
    }
    let d = &r.data;
    Reading::Value(RdsView {
        ps: Reading::of(d.ps.clone(), || {
            "no letter of the name read yet".to_string()
        }),
        ps_whole: d.ps_whole,
        pty: Reading::of(d.pty.map(pty_name), || {
            "no programme type read yet".to_string()
        }),
        pi: Reading::of(d.pi.map(|pi| format!("{pi:04X}")), || {
            "no PI read yet".to_string()
        }),
        rt: Reading::of(d.rt.clone(), || "no RadioText sent".to_string()),
        rt_whole: d.rt_whole,
        sync: r.sync,
        age_s: age.as_secs_f64(),
        aged: age > RDS_AGED_AFTER,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::signal::listen::clock::ClockReading;
    use crate::signal::listen::SyncLock;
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
            sync: None,
            notched_hz: Vec::new(),
            blanked: None,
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

    /// RDS speaks names: the programme type by its name, the PI in hex, the
    /// remembered names with theirs; a channel of another mode says whose RDS
    /// is, and a station silent too long is no longer named.
    #[test]
    fn rds_is_given_by_name_and_says_when_it_cannot() {
        use crate::state::listen::{ListenRds, StationName};
        let mut m = listening(ListenMode::Wfm);
        let now = Instant::now();
        m.listen.rds = Some(ListenRds {
            data: crate::signal::rds::RdsData {
                pi: Some(0xB206),
                pty: Some(7),
                ps: Some("DANK".into()),
                ps_whole: false,
                ..Default::default()
            },
            sync: true,
            last_group: Some(now),
        });
        m.listen.names.insert(
            92_800_000,
            StationName {
                ps: "DANKO".into(),
                pty: Some(7),
                pi: Some(0xB206),
                heard: now,
            },
        );
        let r = listen(&m, clock()).readings;
        let rds = r.rds.value().unwrap();
        assert_eq!(rds.ps.value().map(String::as_str), Some("DANK"));
        assert!(!rds.ps_whole);
        assert_eq!(rds.pty.value().map(String::as_str), Some("Culture"));
        assert_eq!(rds.pi.value().map(String::as_str), Some("B206"));
        assert_eq!(rds.rt.absent(), Some("no RadioText sent"));
        assert_eq!(r.names.len(), 1);
        assert_eq!(
            (r.names[0].hz, r.names[0].ps.as_str()),
            (92_800_000, "DANKO")
        );
        assert_eq!(r.names[0].pty.as_deref(), Some("Culture"));

        m.listen.rds.as_mut().unwrap().last_group =
            now.checked_sub(RDS_DROPPED_AFTER + Duration::from_secs(1));
        let why = listen(&m, clock())
            .readings
            .rds
            .absent()
            .map(str::to_string);
        assert!(why.is_some_and(|w| w.contains("no longer stands for the station")));

        let nfm = listening(ListenMode::Nfm);
        assert_eq!(
            listen(&nfm, clock()).readings.rds.absent(),
            Some("RDS is broadcast FM's; this is NFM")
        );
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

    #[test]
    fn sync_am_reports_its_lock_and_other_modes_say_whose_it_is() {
        let lock = SyncLock {
            locked: true,
            offset_hz: 12.5,
            upper_share: Some(0.2),
        };
        let mut m = listening(ListenMode::Sam);
        heard(&mut m, None);
        m.listen.heard.as_mut().unwrap().sync = Some(lock);
        assert_eq!(
            listen(&m, clock()).readings.sync.value(),
            Some(&CarrierLock {
                locked: true,
                offset_hz: 12.5,
                upper_share: Some(0.2),
            })
        );
        let mut m = listening(ListenMode::Am);
        heard(&mut m, None);
        assert_eq!(
            listen(&m, clock()).readings.sync.absent(),
            Some("only SAM has a carrier lock; this is AM")
        );
    }
}
