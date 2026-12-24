// SPDX-License-Identifier: GPL-3.0-or-later
// Copyright (C) 2026 MusiThang <viktor.laszlo92@protonmail.com>

//! Control: what can be asked of the radio, and the answer to each ask.
//!
//! A command is an absolute setting (this frequency, this stage at this
//! gain), never a keypress. How a key gets from where the radio is to where
//! it should go (one step along a table, one place along a vendor curve, a
//! total spread across the chain) is the key's business and stays with it;
//! what reaches the engine is the result, the same thing a script would
//! send. So there is one way the radio is changed, and one answer to it.
//!
//! **Two halves, split on what they may touch.** [`plan`] decides, on plain
//! data and with no device: a stage the radio does not have, a frequency it
//! does not tune, a rate outside its range is refused with the reason
//! (POLICY rule 2), and a gain off a stage's grid is moved onto it and the
//! move is said. [`Engine::apply`] then makes the one device call with no
//! lock held, writes back what the radio answered, and replies.

use serde::{Deserialize, Serialize};

use super::Engine;
use crate::state::SdrMetrics;

/// What can be asked of the radio. See the module comment.
#[derive(Clone, PartialEq, Debug, Serialize, Deserialize)]
#[serde(tag = "command", rename_all = "snake_case")]
pub enum Command {
    /// Tune to this frequency.
    Tune { hz: u64 },
    /// Run at this sample rate (on a swept analyser, this span).
    SampleRate { hz: f64 },
    /// Set one gain stage, by the name the radio gives it.
    Gain { stage: String, db: f64 },
    /// Set every gain stage at once, front to back.
    Gains { values: Vec<f64> },
    /// Switch the tuner's own AGC.
    Agc { on: bool },
    /// Switch the front-end boost: an amplifier, or the tuner's automatic
    /// gain, whichever the radio's boost is.
    Boost { on: bool },
    /// Back to the radio's own defaults: rate, gains, frequency, boost off.
    Reset,
    /// Compute what this view in this section asks for, by the terminal's
    /// own names for both.
    SetMode { section: String, view: String },
    /// Stream from the radio, or stop.
    Stream { on: bool },
    /// Take the DC offset out of the samples the spectrum, the demodulator
    /// and the constellation see; the statistics stay on the raw samples.
    DcBlock { on: bool },
    /// Set one of the radio's own options, by its id, to one of its choices.
    DeviceOption { id: String, choice: String },
    /// Show addresses `full`, by registrant (`oui`) or `masked`, on every
    /// screen and in every export and API answer alike.
    Addresses { show: String },
    /// The pager's view: text `masked` to its kind and length, and the one
    /// address it answers to (`mine`, none for every address).
    Pager { masked: bool, mine: Option<u32> },
    /// The carriers the doppler lab watches, one to four, each with its span
    /// and resolution (the ionosphere's when left out); the first is the one
    /// the others are differenced against.
    Doppler {
        carriers: Vec<crate::signal::doppler::CarrierSetting>,
    },
    /// The floor lab's bin width, and a span to serve at full resolution;
    /// an exposure under way starts again when the width changes.
    Floor {
        #[serde(flatten)]
        setting: crate::signal::floor::FloorSetting,
    },
    /// Start the floor's exposure again, from nothing.
    FloorReset,
    /// Listen to a channel: this mode at this frequency, anywhere in the
    /// captured span. The radio is retuned, and the reply says where, when
    /// the channel leaves the span or sits on its centre.
    Listen {
        #[serde(flatten)]
        setting: crate::signal::listen::settings::ListenSetting,
    },
    /// Stop listening.
    ListenOff,
    /// What opens the squelch.
    Squelch {
        #[serde(flatten)]
        setting: crate::signal::listen::settings::SquelchSetting,
    },
    /// The sound's level, from silence at 0 to full scale at 1, and whether
    /// it is muted.
    Volume { level: f32, muted: bool },
    /// The noise reduction on the voice modes (AM, sync AM, LSB, USB), on
    /// or off; on to begin with.
    Denoise { on: bool },
    /// Send the sound somewhere besides the speakers, or stop.
    AudioSink {
        #[serde(flatten)]
        sink: crate::signal::listen::settings::SinkSetting,
    },
    /// Watch a band whole, by its id ("pmr446"), or stop watching (left
    /// out). The radio moves to hold the band clear of DC, and the listener
    /// goes to its first channel. An amateur band ("ssb_20") is watched over
    /// its voice segment for the station's Region, the listener put on
    /// `at_hz` when given, else on the strongest voice once one is found.
    Watch {
        band: Option<String>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        at_hz: Option<u64>,
    },
    /// Whether the listener follows whoever talks on the watched band, or
    /// stays locked where it is.
    Follow {
        #[serde(with = "FollowModeName")]
        mode: crate::signal::watch::FollowMode,
    },
    /// Never follow a channel of the watched band (by its index, from 0),
    /// or follow it again.
    Skip { channel: usize, skipped: bool },
    /// Watch an airport's frequencies on the airband, by its ident
    /// ("LOWW"); left out, the nearest to the station's position, or with
    /// no position the airband whole around 121.500 MHz. The radio moves to
    /// hold the most of them, and the listener goes to the heaviest role.
    Airport { ident: Option<String> },
    /// Add the listener's own frequency to the airport watched, Hz (an
    /// airband channel, or its 8.33 kHz name: 118035000), and listen
    /// there, locked; the radio moves to hold it first. Left out, the own
    /// frequency goes. Another airport drops it.
    Custom { hz: Option<u64> },
    /// Play an over of the session back in place of live, by its id.
    PlayOver { id: u64 },
    /// Play back the over before the one last played, or the newest.
    PlayBack,
    /// Play the message kept after an alert of NOAA Weather Radio, in place
    /// of live, by its id; left out, the newest. One still read out is played
    /// on to its end.
    PlayAlert {
        #[serde(default, skip_serializing_if = "Option::is_none")]
        id: Option<u64>,
    },
    /// Play the listened frequency's sound again in place of live, from
    /// `back_s` seconds ago, for `for_s` seconds (left out, up to now).
    PlayEarlier {
        back_s: f64,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        for_s: Option<f64>,
    },
    /// Back to live, whatever is playing.
    Live,
    /// Visit every amateur band the radio can watch, a few seconds each,
    /// the listener with it, then return to the band and the tuning it
    /// began from; off, return at once. A watch, a listen, an airport or a
    /// frequency asked for meanwhile ends it where it is.
    Scan { on: bool },
    /// Follow the path from this router, by its address as
    /// `/v1/net/wifi/paths` lists it, or in full.
    PathRouter { address: String },
    /// Keep a new picture of the path followed: what it is held against
    /// starts again from here.
    PathPicture,
}

/// The router on the list a path command names: by its whole address, or as
/// the address mode shows it, when only one is shown so.
fn router_plan(m: &SdrMetrics, address: &str) -> Result<[u8; 6], String> {
    paths_only(m)?;
    let full = crate::state::AddressDisplay::Full;
    let named: Vec<[u8; 6]> = m
        .net
        .wifi
        .paths
        .networks
        .iter()
        .map(|n| n.bssid)
        .filter(|&b| {
            full.show_with(b, false, None, None, None)
                .eq_ignore_ascii_case(address)
                || m.net.show_address(b, false, None) == address
        })
        .collect();
    match named[..] {
        [one] => Ok(one),
        [] => Err(format!(
            "no router called {address} is heard to beacon in 802.11b on this channel"
        )),
        _ => Err(format!("{address} is more than one router here")),
    }
}

/// A path is followed on its own view only.
fn paths_only(m: &SdrMetrics) -> Result<(), String> {
    if m.mode.net.wifi_paths {
        Ok(())
    } else {
        Err("a router's path is followed in the wifi_paths mode only".to_string())
    }
}

/// The stretch of the last two minutes a play-earlier command plays, from
/// and to seconds of the listen feed: refused with its reason when the ring
/// does not reach that far back.
fn earlier_plan(m: &SdrMetrics, back_s: f64, for_s: Option<f64>) -> Result<(f64, f64), String> {
    if !(back_s.is_finite() && back_s > 0.0) || for_s.is_some_and(|f| !(f.is_finite() && f > 0.0)) {
        return Err("a playback goes back, and lasts, a number of seconds over nought".to_string());
    }
    let (start, end) = m
        .earlier
        .span()
        .ok_or_else(|| "nothing heard on this frequency yet".to_string())?;
    // A press half a second past what is kept plays all of it.
    if back_s > end - start + 0.5 {
        return Err(format!(
            "only {:.0} s back is kept on this frequency, not {back_s:.0} s",
            end - start
        ));
    }
    let from = (end - back_s).max(start);
    let to = for_s.map_or(end, |f| (from + f).min(end));
    Ok((from, to))
}

/// The over a playback command plays, and what the reply says of it: by
/// its id, or the one before the last played (the newest that has ended,
/// when none was), staying on the oldest once there.
fn playback_plan(
    m: &SdrMetrics,
    command: &Command,
) -> Result<(crate::state::listen::Playback, String), String> {
    let list = m.overs.list();
    let back = match command {
        Command::PlayOver { id } => list
            .iter()
            .position(|o| o.id == *id)
            .ok_or_else(|| "that over is no longer remembered".to_string())?,
        _ => {
            let ended: Vec<usize> = (0..list.len())
                .filter(|&i| list[i].end_s.is_some())
                .collect();
            if ended.is_empty() {
                return Err("nothing recorded yet".to_string());
            }
            let at = m
                .listen
                .last_played
                .and_then(|id| ended.iter().position(|&i| list[i].id == id))
                .map_or(0, |k| (k + 1).min(ended.len() - 1));
            ended[at]
        }
    };
    let o = &list[back];
    let p = crate::state::listen::Playback {
        id: o.id,
        kind: crate::state::listen::PlayKind::Over,
        played_s: 0.0,
        length_s: o.sound_s,
        back: back + 1,
        missed_s: 0.0,
    };
    let what = format!(
        "playing back {} over{} on {:.3} MHz, {:.1} s",
        if back == 0 {
            "the last".to_string()
        } else {
            format!("the {} back", back + 1)
        },
        if o.desk.is_empty() {
            String::new()
        } else {
            format!(" at {}", o.desk)
        },
        o.hz as f64 / 1e6,
        o.sound_s
    );
    Ok((p, what))
}

/// The alert a playback plays, and what the reply says of it.
fn alert_plan(
    m: &SdrMetrics,
    id: Option<u64>,
) -> Result<(crate::state::listen::Playback, String), String> {
    let list = m.alerts.list();
    let a = match id {
        Some(id) => list
            .iter()
            .find(|a| a.id == id)
            .ok_or("that alert is no longer remembered")?,
        None => list.first().ok_or("no alert has been heard yet")?,
    };
    // What plays is fed by the radio's own blocks, through the listener.
    if !m.radio.hw_streaming {
        return Err("the radio is stopped: nothing plays until it runs".to_string());
    }
    if m.listen.tuning.is_none() {
        return Err("nothing is listened to: pick a channel first".to_string());
    }
    let what = match &a.message {
        Some(m) => crate::signal::same::event::name(&m.header.event)
            .unwrap_or(&m.header.event)
            .to_string(),
        None => "an alert not read".to_string(),
    };
    let said = format!(
        "playing back {what} from {:.3} MHz, {:.1} s",
        a.hz as f64 / 1e6,
        a.sound_s
    );
    let p = crate::state::listen::Playback {
        id: a.id,
        kind: crate::state::listen::PlayKind::Alert,
        played_s: 0.0,
        length_s: a.sound_s,
        back: 0,
        missed_s: 0.0,
    };
    Ok((p, said))
}

/// Watch the band `id`, the radio moved to hold it: what a watch command
/// does, and what a band scan does at each band. The device call is made
/// with no lock held.
fn apply_watch(
    state: &std::sync::Mutex<SdrMetrics>,
    device: &dyn crate::hardware::SdrDevice,
    id: &str,
    at_hz: Option<u64>,
) -> Reply {
    let lock = || state.lock().unwrap_or_else(|e| e.into_inner());
    let decided = match watch_plan(&lock(), id, at_hz) {
        Ok(d) => d,
        Err(reason) => return Reply::Refused { reason },
    };
    let tuned = match device.set_frequency(decided.centre_hz) {
        Ok(tuned) => tuned,
        Err(e) => return refused(e),
    };
    let mut m = lock();
    m.radio.frequency = tuned;
    m.watch.watch(Some(decided.band));
    if let Some(ssb) = decided.ssb {
        // An amateur band is listened to where the listener
        // chose, never followed; one not on its segment lands
        // on the strongest voice once one is found.
        m.watch.follow = crate::signal::watch::FollowMode::Lock;
        if !ssb.stays {
            m.listen.tuning = Some(decided.tuning);
        }
        m.watch.land = ssb.lands;
    } else if decided.band.never_stops() {
        // Its stations never stop, so there is nobody to follow; a listener
        // already on one of its channels stays, any other goes to the
        // strongest once one is heard. The band asked for again while still
        // waiting for that waits on.
        m.watch.follow = crate::signal::watch::FollowMode::Lock;
        let on_channel = m.listen.tuning.is_some_and(|t| {
            t.mode == decided.tuning.mode
                && decided
                    .band
                    .channels()
                    .iter()
                    .any(|c| c.hz.abs_diff(t.hz) <= 2)
        });
        if !on_channel {
            m.listen.tuning = Some(decided.tuning);
        }
        m.watch.land |= !on_channel;
    } else if crate::signal::listen::bands::pieces(decided.band).is_empty() {
        m.listen.tuning = Some(decided.tuning);
    } else {
        // A broadcast band is listened to station by station,
        // never followed; a listener already on it stays, any
        // other lands on its best station once it is measured.
        m.watch.follow = crate::signal::watch::FollowMode::Lock;
        let (lo, hi) = decided.band.edges().unwrap_or((0.0, 0.0));
        let on_band = m
            .listen
            .tuning
            .is_some_and(|t| (lo..=hi).contains(&(t.hz as f64)));
        if !on_band {
            m.listen.tuning = Some(decided.tuning);
        }
        m.watch.land = !on_band;
    }
    let listened = m.listen.tuning.unwrap_or(decided.tuning);
    Reply::Applied {
        detail: format!(
            "watching {}, the radio at {:.6} MHz; listening to {}",
            decided.band.title,
            tuned as f64 / 1e6,
            listen_words(&listened)
        ),
    }
}

/// Whether the radio can be put on `band` to watch it, or why not.
pub fn ssb_reach(
    m: &SdrMetrics,
    band: &'static crate::signal::listen::bands::Band,
) -> Result<(), String> {
    ssb_watch_plan(m, band, None).map(|_| ())
}

/// The amateur bands a scan visits: every one this radio can be put on to
/// watch, lowest first; refused when there is none.
fn scan_plan(m: &SdrMetrics) -> Result<Vec<&'static str>, String> {
    if m.caps.acquisition != crate::hardware::AcquisitionKind::IqSamples {
        return Err(
            "this radio gives power traces, not samples: there are no bands to scan".to_string(),
        );
    }
    let bands: Vec<&'static str> = crate::signal::listen::bands::ssb()
        .filter(|b| ssb_watch_plan(m, b, None).is_ok())
        .map(|b| b.id)
        .collect();
    if bands.is_empty() {
        return Err("this radio reaches none of the amateur bands".to_string());
    }
    Ok(bands)
}

/// Begin a band scan on its first band; a scan already running starts
/// over, and still returns where the first began.
fn start_scan(
    state: &std::sync::Mutex<SdrMetrics>,
    device: &dyn crate::hardware::SdrDevice,
) -> Reply {
    let lock = || state.lock().unwrap_or_else(|e| e.into_inner());
    let (bands, from) = {
        let m = lock();
        let bands = match scan_plan(&m) {
            Ok(b) => b,
            Err(reason) => return Reply::Refused { reason },
        };
        let from = m
            .watch
            .scan
            .as_ref()
            .map_or((m.watch.band.map(|b| b.id), m.listen.tuning), |s| s.from);
        (bands, from)
    };
    let first = apply_watch(state, device, bands[0], None);
    if let Reply::Refused { .. } = first {
        return first;
    }
    let titles: Vec<&str> = bands
        .iter()
        .filter_map(|id| crate::signal::listen::bands::band(id).map(|b| b.title))
        .collect();
    let detail = format!(
        "scanning {} bands, {:.0} s each: {}",
        bands.len(),
        crate::state::watch::SCAN_HOLD_S,
        titles.join(", ")
    );
    lock().watch.scan = Some(crate::state::watch::Scan {
        bands,
        at: 0,
        since: std::time::Instant::now(),
        from,
    });
    Reply::Applied { detail }
}

/// End the scan, back on the band and the tuning it began from; None when
/// there was no scan.
fn stop_scan(
    state: &std::sync::Mutex<SdrMetrics>,
    device: &dyn crate::hardware::SdrDevice,
) -> Option<Reply> {
    let lock = || state.lock().unwrap_or_else(|e| e.into_inner());
    let (band, tuning) = lock().watch.scan.take()?.from;
    let reply = match band {
        Some(id) => apply_watch(state, device, id, tuning.map(|t| t.hz)),
        None => {
            lock().watch.watch(None);
            Reply::Applied {
                detail: "watching no band".to_string(),
            }
        }
    };
    let mut m = lock();
    m.watch.scan = None;
    if let Reply::Applied { .. } = reply {
        // The very tuning it began from: its mode and width too.
        if tuning.is_some() {
            m.listen.tuning = tuning;
        }
        m.watch.land = false;
    }
    Some(match reply {
        Reply::Applied { detail } => Reply::Applied {
            detail: format!("scan stopped; {detail}"),
        },
        refused => refused,
    })
}

/// Move a band scan on: after [`crate::state::watch::SCAN_HOLD_S`] on a
/// band, to the next, and after the last, back where it began. Called by
/// the poll that makes the radio's other timed moves, with no lock held.
pub fn advance_scan(
    state: &std::sync::Mutex<SdrMetrics>,
    device: &dyn crate::hardware::SdrDevice,
    now: std::time::Instant,
) {
    let lock = || state.lock().unwrap_or_else(|e| e.into_inner());
    let next = {
        let m = lock();
        let Some(s) = &m.watch.scan else {
            return;
        };
        if now.saturating_duration_since(s.since).as_secs_f64() < crate::state::watch::SCAN_HOLD_S {
            return;
        }
        s.bands.get(s.at + 1).map(|id| (s.at + 1, *id))
    };
    let Some((at, id)) = next else {
        let _ = stop_scan(state, device);
        return;
    };
    // A band the radio refuses now is passed by, its turn spent.
    let _ = apply_watch(state, device, id, None);
    if let Some(s) = &mut lock().watch.scan {
        s.at = at;
        s.since = now;
    }
}

/// How a follow mode is spelt in a command: "follow" or "lock".
#[derive(Serialize, Deserialize)]
#[serde(remote = "crate::signal::watch::FollowMode", rename_all = "snake_case")]
pub(crate) enum FollowModeName {
    Follow,
    Lock,
}

/// The highest pager address: an address is 21 bits.
pub const PAGER_ADDRESS_MAX: u32 = 0x1F_FFFF;

/// The answer to a command.
#[derive(Clone, PartialEq, Eq, Debug, Serialize)]
#[serde(tag = "reply", rename_all = "snake_case")]
pub enum Reply {
    /// Done; what the radio is now set to.
    Applied { detail: String },
    /// Not done, and why. Nothing was changed.
    Refused { reason: String },
}

/// A command in the form the radio will be given, and what had to be moved
/// to get there.
#[derive(Clone, PartialEq, Debug)]
pub struct Planned {
    pub command: Command,
    /// Said whenever the command was changed on its way to the radio.
    pub note: Option<String>,
}

impl Planned {
    fn as_asked(command: &Command) -> Self {
        Self {
            command: command.clone(),
            note: None,
        }
    }
}

/// Decide a command against the state: refuse it with the reason, or give
/// the form the radio will be set to. Never sees the device.
pub fn plan(m: &SdrMetrics, command: &Command) -> Result<Planned, String> {
    let caps = &m.caps;
    match command {
        Command::Tune { hz } => {
            if caps.tunes(*hz) {
                Ok(Planned::as_asked(command))
            } else {
                Err(format!(
                    "{:.6} MHz is not a frequency this radio tunes ({})",
                    *hz as f64 / 1e6,
                    caps.bands_text()
                ))
            }
        }
        Command::SampleRate { hz } => {
            let (lo, hi) = (caps.sample_rate_min_hz, caps.sample_rate_max_hz);
            if hz.is_finite() && (lo..=hi).contains(hz) {
                Ok(Planned::as_asked(command))
            } else {
                Err(format!(
                    "{:.3} MHz is outside this radio's {:.3} to {:.3} MHz",
                    hz / 1e6,
                    lo / 1e6,
                    hi / 1e6
                ))
            }
        }
        Command::Gain { stage, db } => {
            let stages = caps.gain.stages();
            let Some(spec) = stages.iter().find(|s| s.name == *stage) else {
                return Err(format!(
                    "this radio has no stage called {stage}; its stages are {}",
                    stage_names(&stages)
                ));
            };
            let legal = spec.snap(*db);
            Ok(Planned {
                command: Command::Gain {
                    stage: stage.clone(),
                    db: legal,
                },
                note: (legal != *db)
                    .then(|| format!("{stage}: {db} dB is not on its grid, set to {legal} dB")),
            })
        }
        Command::Gains { values } => {
            let stages = caps.gain.stages();
            if values.len() != stages.len() {
                return Err(format!(
                    "{} values for {} gain stages ({})",
                    values.len(),
                    stages.len(),
                    stage_names(&stages)
                ));
            }
            let legal: Vec<f64> = stages
                .iter()
                .zip(values)
                .map(|(spec, &db)| spec.snap(db))
                .collect();
            let moved: Vec<String> = stages
                .iter()
                .zip(values.iter().zip(&legal))
                .filter(|(_, (asked, set))| asked != set)
                .map(|(spec, (asked, set))| format!("{}: {asked} dB set to {set} dB", spec.name))
                .collect();
            Ok(Planned {
                command: Command::Gains { values: legal },
                note: (!moved.is_empty()).then(|| format!("off the grid: {}", moved.join(", "))),
            })
        }
        Command::Boost { .. } if !caps.gain.has_boost() => {
            Err("this radio has no front end boost".to_string())
        }
        Command::DeviceOption { id, choice } => {
            let Some(option) = m.device_options.iter().find(|o| o.id == *id) else {
                let ids: Vec<&str> = m.device_options.iter().map(|o| o.id.as_str()).collect();
                return Err(if ids.is_empty() {
                    format!("this radio offers no options, so not {id}")
                } else {
                    format!(
                        "this radio has no option {id}; it offers {}",
                        ids.join(", ")
                    )
                });
            };
            if option.choices.contains(choice) {
                return Ok(Planned::as_asked(command));
            }
            match option.integer_choice(choice) {
                Ok(canonical) => Ok(Planned {
                    command: Command::DeviceOption {
                        id: id.clone(),
                        choice: canonical.to_string(),
                    },
                    note: None,
                }),
                Err(_) => Err(format!(
                    "{} cannot be {choice}; it can be {}",
                    option.label,
                    option.choices.join(", ")
                )),
            }
        }
        Command::Addresses { show } => {
            if crate::state::AddressDisplay::named(show).is_some() {
                Ok(Planned::as_asked(command))
            } else {
                let names: Vec<&str> = crate::state::AddressDisplay::ALL
                    .iter()
                    .map(|m| m.label())
                    .collect();
                Err(format!(
                    "there is no address mode called {show}; the modes are {}",
                    names.join(", ")
                ))
            }
        }
        Command::Pager {
            mine: Some(ric), ..
        } if *ric > PAGER_ADDRESS_MAX => Err(format!(
            "{ric} is not a pager address: an address is 21 bits, at most {PAGER_ADDRESS_MAX}"
        )),
        Command::Pager { .. } => Ok(Planned::as_asked(command)),
        Command::Doppler { carriers } => {
            use crate::signal::doppler::{derive, placement, MAX_CARRIERS};
            if carriers.is_empty() {
                return Err("choose at least one carrier".to_string());
            }
            if carriers.len() > MAX_CARRIERS {
                return Err(format!(
                    "{} carriers asked for, at most {MAX_CARRIERS} are watched at once",
                    carriers.len()
                ));
            }
            let rate = m.radio.config_sample_rate;
            crate::signal::doppler::within_budget(carriers.len(), rate)?;
            for (i, c) in carriers.iter().enumerate() {
                derive(c, rate)
                    .and_then(|_| placement(c, m.radio.frequency, rate))
                    .map_err(|why| {
                        format!("carrier {} ({:.6} MHz): {why}", i + 1, c.hz as f64 / 1e6)
                    })?;
            }
            Ok(Planned::as_asked(command))
        }
        Command::Floor { setting } => {
            let d = crate::signal::floor::derive(setting, m.radio.config_sample_rate)?;
            if let Some(z) = setting.zoom {
                crate::signal::floor::settings::zoom_bins(z, &d, m.radio.frequency)
                    .map_err(|miss| miss.into_message())?;
            }
            Ok(Planned::as_asked(command))
        }
        Command::FloorReset => Ok(Planned::as_asked(command)),
        Command::Listen { setting } => {
            let decided = listen_plan(m, setting)?;
            let mut notes = Vec::new();
            if let Some(centre) = decided.centre_hz {
                notes.push(format!(
                    "the radio moves to {:.6} MHz to hold the channel",
                    centre as f64 / 1e6
                ));
            }
            if decided.tone_squelch_off {
                notes.push("the tone squelch goes off: it opens only on NFM".to_string());
            }
            Ok(Planned {
                command: command.clone(),
                note: (!notes.is_empty()).then(|| notes.join("; ")),
            })
        }
        Command::Squelch { setting } => {
            let kind = setting.resolve()?;
            match (kind, m.listen.tuning) {
                (crate::signal::listen::SquelchKind::Tone { .. }, Some(t))
                    if t.mode != crate::signal::listen::ListenMode::Nfm =>
                {
                    Err(format!(
                        "a tone squelch opens only on NFM, and this is {}",
                        crate::signal::listen::settings::name(t.mode.into())
                    ))
                }
                _ => Ok(Planned::as_asked(command)),
            }
        }
        Command::Volume { level, .. } => {
            if level.is_finite() && (0.0..=1.0).contains(level) {
                Ok(Planned::as_asked(command))
            } else {
                Err(format!("a volume runs from 0 to 1, not {level}"))
            }
        }
        Command::ListenOff => Ok(Planned::as_asked(command)),
        Command::Denoise { .. } => Ok(Planned::as_asked(command)),
        Command::PathRouter { address } => {
            router_plan(m, address)?;
            Ok(Planned::as_asked(command))
        }
        Command::PathPicture => {
            paths_only(m)?;
            if m.net.wifi.paths.chosen.is_none() {
                return Err("no router is followed yet".to_string());
            }
            Ok(Planned::as_asked(command))
        }
        Command::Watch { band: None, .. } => Ok(Planned::as_asked(command)),
        Command::Watch {
            band: Some(id),
            at_hz,
        } => {
            watch_plan(m, id, *at_hz)?;
            Ok(Planned::as_asked(command))
        }
        Command::Airport { ident } => {
            airport_plan(m, ident.as_deref())?;
            Ok(Planned::as_asked(command))
        }
        Command::Custom { hz } => {
            custom_plan(m, *hz)?;
            Ok(Planned::as_asked(command))
        }
        Command::Follow { .. } => Ok(Planned::as_asked(command)),
        Command::PlayOver { .. } | Command::PlayBack => {
            playback_plan(m, command)?;
            Ok(Planned::as_asked(command))
        }
        Command::PlayAlert { id } => {
            alert_plan(m, *id)?;
            Ok(Planned::as_asked(command))
        }
        Command::PlayEarlier { back_s, for_s } => {
            earlier_plan(m, *back_s, *for_s)?;
            Ok(Planned::as_asked(command))
        }
        Command::Live => Ok(Planned::as_asked(command)),
        Command::Scan { on: true } => {
            scan_plan(m)?;
            Ok(Planned::as_asked(command))
        }
        Command::Scan { on: false } => Ok(Planned::as_asked(command)),
        Command::Skip { channel, .. } => match m.watch.band {
            None => Err("no band is watched".to_string()),
            Some(b) => {
                let (what, count) = match &m.watch.desk {
                    Some(d) => (d.ident, d.freqs.len()),
                    None => (b.title, b.channels().len()),
                };
                if *channel >= count {
                    Err(format!(
                        "{what} has channels 0 to {}, not {channel}",
                        count.saturating_sub(1)
                    ))
                } else {
                    Ok(Planned::as_asked(command))
                }
            }
        },
        Command::AudioSink { sink } => match sink {
            crate::signal::listen::settings::SinkSetting::Udp {
                on: true,
                to,
                stereo,
            } => crate::audio::udp::UdpTarget::parse(to.as_deref(), stereo.unwrap_or(false))
                .map(|_| Planned::as_asked(command)),
            crate::signal::listen::settings::SinkSetting::Tcp {
                on: true,
                listen,
                stereo,
            } => crate::audio::tcp::TcpTarget::parse(listen.as_deref(), stereo.unwrap_or(false))
                .map(|_| Planned::as_asked(command)),
            crate::signal::listen::settings::SinkSetting::Udp { on: false, .. }
            | crate::signal::listen::settings::SinkSetting::Tcp { on: false, .. } => {
                Ok(Planned::as_asked(command))
            }
        },
        Command::Agc { .. }
        | Command::Boost { .. }
        | Command::Reset
        | Command::SetMode { .. }
        | Command::Stream { .. }
        | Command::DcBlock { .. } => Ok(Planned::as_asked(command)),
    }
}

/// What a watch command comes to: the band, where the radio sits for it,
/// and the tuning on its first channel.
struct WatchPlan {
    band: &'static crate::signal::listen::bands::Band,
    centre_hz: u64,
    tuning: crate::state::listen::ListenTuning,
    /// For an amateur band, where the listener goes.
    ssb: Option<SsbLanding>,
}

/// Where an amateur band's watch puts the listener: whether it stays where
/// it is (already on the segment), and whether it lands on the strongest
/// voice once one is found.
struct SsbLanding {
    stays: bool,
    lands: bool,
}

/// Decide a watch command against the state: refused for a band nobody
/// knows, a radio with no samples, a centre it does not tune.
fn watch_plan(m: &SdrMetrics, id: &str, at_hz: Option<u64>) -> Result<WatchPlan, String> {
    let band = crate::signal::listen::bands::band(id)
        .ok_or_else(|| format!("there is no band called {id}"))?;
    if m.caps.acquisition != crate::hardware::AcquisitionKind::IqSamples {
        return Err(
            "this radio gives power traces, not samples: there is no band to watch".to_string(),
        );
    }
    let rate = m.radio.config_sample_rate;
    if crate::signal::watch::worker::is_ssb(band) {
        return ssb_watch_plan(m, band, at_hz);
    }
    let first = band
        .channels()
        .first()
        .ok_or_else(|| format!("{} has no channels", band.title))?;
    let centre = crate::signal::watch::worker::centre_for_band(band, rate)
        .ok_or_else(|| format!("{} has no edges", band.title))?;
    let centre_hz = centre.round().max(0.0) as u64;
    if !m.caps.tunes(centre_hz) {
        return Err(format!(
            "{} is watched with the radio at {:.6} MHz, which it does not tune",
            band.title,
            centre_hz as f64 / 1e6
        ));
    }
    let setting = crate::signal::listen::settings::ListenSetting {
        mode: band.mode,
        hz: first.hz,
        bandwidth_hz: Some(band.bandwidth_hz),
        deemphasis_us: None,
    };
    Ok(WatchPlan {
        band,
        centre_hz,
        tuning: setting.resolve(rate)?,
        ssb: None,
    })
}

/// Decide the watch of an amateur band: the radio holding its voice segment
/// for the station's Region (every Region's with no position) and its
/// beacon frequency, clear of DC; the listener on `at_hz` when given, where
/// it is when already on the segment, else on the plan's calling frequency
/// or the band's opening one, to land on the strongest voice.
fn ssb_watch_plan(
    m: &SdrMetrics,
    band: &'static crate::signal::listen::bands::Band,
    at_hz: Option<u64>,
) -> Result<WatchPlan, String> {
    use crate::signal::watch::worker::{ssb_centre_hz, ssb_watched};
    let rate = m.radio.config_sample_rate;
    let watched = ssb_watched(band, m.home.position())
        .ok_or_else(|| format!("{} is in no band plan", band.title))?;
    let centre_hz = ssb_centre_hz(watched.lo_hz, watched.hi_hz, rate).round() as u64;
    for (what, hz) in [
        ("the low edge", watched.segment.lo_hz),
        ("the high edge", watched.segment.hi_hz),
    ] {
        if !m.caps.tunes(hz) {
            return Err(format!(
                "{} is out of this radio's reach: its voice segment's {what}, {:.3} MHz, is not a frequency it tunes",
                band.title,
                hz as f64 / 1e6
            ));
        }
    }
    if !m.caps.tunes(centre_hz) {
        return Err(format!(
            "{} is watched with the radio at {:.6} MHz, which it does not tune",
            band.title,
            centre_hz as f64 / 1e6
        ));
    }
    let on_segment = |hz: u64| (watched.segment.lo_hz..=watched.segment.hi_hz).contains(&hz);
    let listened = m.listen.tuning.filter(|t| on_segment(t.hz));
    let calling = watched
        .marks
        .iter()
        .find(|k| k.kind == crate::geo::bandplan::MarkKind::Calling)
        .map(|k| k.hz);
    let opening = if on_segment(band.start_hz) {
        band.start_hz
    } else {
        watched.segment.lo_hz
    };
    let (hz, stays, lands) = match (at_hz, listened) {
        (Some(hz), _) => (hz, false, false),
        (None, Some(t)) => (t.hz, true, false),
        (None, None) => (calling.unwrap_or(opening), false, true),
    };
    let setting = crate::signal::listen::settings::ListenSetting {
        mode: band.mode,
        hz,
        bandwidth_hz: Some(band.bandwidth_hz),
        deemphasis_us: None,
    };
    Ok(WatchPlan {
        band,
        centre_hz,
        tuning: setting.resolve(rate)?,
        ssb: Some(SsbLanding { stays, lands }),
    })
}

/// What an airport command comes to: the desk (None for the airband
/// whole), where the radio sits, the tuning, and how to say what is watched.
struct AirportPlan {
    desk: Option<std::sync::Arc<crate::sked::airports::Desk>>,
    centre_hz: u64,
    tuning: crate::state::listen::ListenTuning,
    what: String,
}

/// How far from the station an airport is offered, km: far enough that a
/// capital's approach is in reach from most of its country.
pub const AIRPORT_REACH_KM: f64 = 250.0;

/// Decide an airport command: the named airport's desk, or the first one
/// offered (the nearest a controller answers at, else the nearest open),
/// or with no position (or none in reach) the airband whole with the radio
/// over 121.500 MHz. The listener goes to the heaviest role the radio holds
/// that is not a broadcast; the same airport keeps the listener's own
/// frequency.
fn airport_plan(m: &SdrMetrics, ident: Option<&str>) -> Result<AirportPlan, String> {
    use crate::sked::airports;
    if m.caps.acquisition != crate::hardware::AcquisitionKind::IqSamples {
        return Err(
            "this radio gives power traces, not samples: there is no airband to watch".to_string(),
        );
    }
    let (desk, what) = match ident {
        Some(id) => {
            let d = airports::desk(id)
                .ok_or_else(|| format!("there is no airport called {id} in OurAirports' file"))?;
            (Some(d), None)
        }
        None => match m.home.position() {
            None => (None, Some("the airband, no position set".to_string())),
            Some((lat, lon)) => match airports::offered(lat, lon, AIRPORT_REACH_KM, 1)
                .near
                .first()
            {
                Some((_, a)) => (airports::desk(a.ident), None),
                None => (
                    None,
                    Some(format!(
                        "the airband, no airport within {AIRPORT_REACH_KM:.0} km"
                    )),
                ),
            },
        },
    };
    // The listener's own frequency stays with the same airport.
    let desk = desk.map(|d| match own_of(m, d.ident) {
        Some((listed, hz)) => airports::with_own(&d, listed, hz),
        None => d,
    });
    place_desk(m, desk, what)
}

/// The listener's own frequency on airport `ident`'s desk as watched now:
/// its listed MHz and channel.
fn own_of(m: &SdrMetrics, ident: &str) -> Option<(f64, u64)> {
    let d = m.watch.desk.as_ref().filter(|d| d.ident == ident)?;
    d.freqs
        .iter()
        .find(|f| f.kind == crate::sked::airports::OWN_KIND)
        .and_then(|f| f.hz.map(|hz| (f.listed_mhz, hz)))
}

/// The own frequency's channel on `desk`, if it has one.
fn own_hz(desk: Option<&crate::sked::airports::Desk>) -> Option<u64> {
    desk?
        .freqs
        .iter()
        .find(|f| f.kind == crate::sked::airports::OWN_KIND)
        .and_then(|f| f.hz)
}

/// The own frequency as typed, MHz.
fn own_listed(desk: Option<&crate::sked::airports::Desk>) -> Option<f64> {
    desk?
        .freqs
        .iter()
        .find(|f| f.kind == crate::sked::airports::OWN_KIND)
        .map(|f| f.listed_mhz)
}

/// Decide an own-frequency command: the airport watched now, its desk
/// afresh with the own frequency added (or none, to take it off), placed
/// as an airport command places a desk.
fn custom_plan(m: &SdrMetrics, hz: Option<u64>) -> Result<AirportPlan, String> {
    use crate::sked::airports;
    let ident = m
        .watch
        .desk
        .as_ref()
        .filter(|_| m.watch.band.is_some_and(|b| b.id == "aviation"))
        .map(|d| d.ident)
        .ok_or_else(|| "no airport is watched: choose one first".to_string())?;
    let desk = airports::desk(ident)
        .ok_or_else(|| format!("there is no airport called {ident} in OurAirports' file"))?;
    let desk = match hz {
        None => desk,
        Some(hz) => {
            let listed = hz as f64 / 1e6;
            let channel = airports::channel_of(listed).ok_or_else(|| {
                format!("{listed:.3} MHz is not an airband channel (118 to 137 MHz)")
            })?;
            airports::with_own(&desk, listed, channel)
        }
    };
    place_desk(m, Some(desk), None)
}

/// Where the radio sits for `desk` (the airband whole around 121.500 MHz
/// with none), and whom the listener hears first: the heaviest role the
/// radio holds that is not a broadcast.
fn place_desk(
    m: &SdrMetrics,
    desk: Option<crate::sked::airports::Desk>,
    what: Option<String>,
) -> Result<AirportPlan, String> {
    use crate::sked::airports;
    let air = crate::signal::listen::bands::band("aviation")
        .ok_or_else(|| "there is no aviation band".to_string())?;
    let rate = m.radio.config_sample_rate;
    let guard = airports::Desk {
        ident: "",
        freqs: vec![airports::Freq {
            kind: "GUARD".to_string(),
            description: "emergency".to_string(),
            listed_mhz: 121.5,
            hz: Some(airports::GUARD_HZ),
            broadcast: false,
        }],
    };
    let placed = desk.as_ref().unwrap_or(&guard);
    let centre = airports::centre_for_desk(placed, rate)
        .ok_or_else(|| format!("{} lists no frequency that is a channel", placed.ident))?;
    let centre_hz = centre.round().max(0.0) as u64;
    if !m.caps.tunes(centre_hz) {
        return Err(format!(
            "the airband is watched with the radio at {:.6} MHz, which it does not tune",
            centre_hz as f64 / 1e6
        ));
    }
    let held = airports::inside(placed, centre, rate);
    let first = placed
        .freqs
        .iter()
        .zip(&held)
        .filter(|(f, h)| **h && !f.broadcast)
        .max_by_key(|(f, _)| airports::weight(&f.kind))
        .and_then(|(f, _)| f.hz)
        .unwrap_or(airports::GUARD_HZ);
    let setting = crate::signal::listen::settings::ListenSetting {
        mode: air.mode,
        hz: first,
        bandwidth_hz: Some(air.bandwidth_hz),
        deemphasis_us: None,
    };
    let what = what.unwrap_or_else(|| {
        let id = placed.ident;
        let name = airports::airports()
            .iter()
            .find(|a| a.ident == id)
            .map_or("", |a| a.name);
        format!("{id} ({name})")
    });
    Ok(AirportPlan {
        desk: desk.map(std::sync::Arc::new),
        centre_hz,
        tuning: setting.resolve(rate)?,
        what,
    })
}

/// Move the listener to `hz` with its mode and width kept, where the radio
/// already holds it: the follower's move, which must never retune the radio
/// out from under the band it watches. Refused while nothing is listened
/// to, or when `hz` is outside the radio's window.
pub(crate) fn retune_within_span(m: &mut SdrMetrics, hz: u64) -> Result<(), String> {
    let mut tuning = m
        .listen
        .tuning
        .ok_or_else(|| "nothing is listened to".to_string())?;
    let outside = crate::signal::listen::centre_for(
        hz as f64 + tuning.mode.passband_centre_hz(tuning.bandwidth_hz),
        m.radio.frequency as f64,
        m.radio.config_sample_rate,
        tuning.bandwidth_hz,
    );
    if outside.is_some() {
        return Err(format!(
            "{:.6} MHz is outside the radio's window",
            hz as f64 / 1e6
        ));
    }
    tuning.hz = hz;
    m.listen.tuning = Some(tuning);
    Ok(())
}

/// What a listen command comes to: the tuning, where the radio must move
/// to hold it, and whether a tone squelch has to go.
struct ListenPlan {
    tuning: crate::state::listen::ListenTuning,
    centre_hz: Option<u64>,
    tone_squelch_off: bool,
}

/// Decide a listen command against the state: refused with the reason
/// (a radio with no samples, a frequency it does not tune, a setting the
/// mode does not take, a stream too slow for it), or the tuning, with the
/// retune the channel needs to be heard.
fn listen_plan(
    m: &SdrMetrics,
    setting: &crate::signal::listen::settings::ListenSetting,
) -> Result<ListenPlan, String> {
    let caps = &m.caps;
    if caps.acquisition != crate::hardware::AcquisitionKind::IqSamples {
        return Err(
            "this radio gives power traces, not samples: there is no signal to listen to"
                .to_string(),
        );
    }
    let mhz = |hz: u64| hz as f64 / 1e6;
    if !caps.tunes(setting.hz) {
        return Err(format!(
            "{:.6} MHz is not a frequency this radio tunes ({})",
            mhz(setting.hz),
            caps.bands_text()
        ));
    }
    let rate = m.radio.config_sample_rate;
    let tuning = setting.resolve(rate)?;
    // Where the channel is cut out: a sideband's passband, off its carrier.
    let centre_hz = crate::signal::listen::centre_for(
        setting.hz as f64 + tuning.mode.passband_centre_hz(tuning.bandwidth_hz),
        m.radio.frequency as f64,
        rate,
        tuning.bandwidth_hz,
    )
    .map(|c| c.round().max(0.0) as u64);
    if let Some(c) = centre_hz.filter(|&c| !caps.tunes(c)) {
        return Err(format!(
            "{:.6} MHz can be heard only with the radio at {:.6} MHz, which it does not tune",
            mhz(setting.hz),
            mhz(c)
        ));
    }
    let tone_squelch_off = matches!(
        m.listen.squelch,
        crate::signal::listen::SquelchKind::Tone { .. }
    ) && tuning.mode != crate::signal::listen::ListenMode::Nfm;
    Ok(ListenPlan {
        tuning,
        centre_hz,
        tone_squelch_off,
    })
}

/// What is being listened to, as the replies say it: "NFM at 145.500000
/// MHz, 12.5 kHz wide".
fn listen_words(t: &crate::state::listen::ListenTuning) -> String {
    format!(
        "{} at {:.6} MHz, {} kHz wide",
        crate::signal::listen::settings::name(t.mode.into()),
        t.hz as f64 / 1e6,
        t.bandwidth_hz / 1e3
    )
}

/// What a planned floor setting will do at the tuning: "1 Hz bins over
/// 153.6 kHz; ±0.17 dB deep after 10 minutes", and its zoom.
fn floor_words(setting: &crate::signal::floor::FloorSetting, m: &SdrMetrics) -> String {
    use crate::signal::floor::chance::depth_db;
    use crate::signal::floor::settings::{grouped, ZoomSpan};
    let Ok(d) = crate::signal::floor::derive(setting, m.radio.config_sample_rate) else {
        return String::new();
    };
    let trim = |v: f64, places: usize| {
        let s = format!("{v:.places$}");
        let s = s.trim_end_matches('0').trim_end_matches('.');
        s.to_string()
    };
    let span_khz = d.usable.len() as f64 * d.bin_hz / 1000.0;
    let ten_minutes = (600.0 / (1.0 / d.bin_hz)).round() as u64;
    let mut words = format!(
        "{} Hz bins over {} kHz; ±{:.2} dB deep after 10 minutes",
        trim(d.bin_hz, 3),
        trim(span_khz, 1),
        depth_db(ten_minutes)
    );
    if let Some(ZoomSpan { from_hz, to_hz }) = setting.zoom {
        words.push_str(&format!(
            "; zoom {}–{} Hz",
            grouped(from_hz as usize),
            grouped(to_hz as usize)
        ));
    }
    words
}

fn stage_names(stages: &[crate::hardware::StageSpec]) -> String {
    stages
        .iter()
        .map(|s| s.name.as_str())
        .collect::<Vec<_>>()
        .join(", ")
}

impl Engine {
    /// Decide, apply and answer one command. The device call is made with no
    /// lock held; the state is written only with what the radio answered.
    pub fn apply(&self, command: Command) -> Reply {
        let reply = self.decide_and_apply(&command);
        // Asked to be somewhere, the listener has taken over from a scan.
        let takes_over = matches!(
            command,
            Command::Watch { .. }
                | Command::Listen { .. }
                | Command::Airport { .. }
                | Command::Custom { .. }
        );
        if takes_over && matches!(reply, Reply::Applied { .. }) {
            self.lock().watch.scan = None;
        }
        // Announced outside the state's lock: publishing never waits, but it
        // need not do its copying while every reader of the state waits.
        let events = std::sync::Arc::clone(&self.lock().events);
        events.publish(super::events::Event::Applied {
            command,
            reply: reply.clone(),
        });
        reply
    }

    fn decide_and_apply(&self, command: &Command) -> Reply {
        let planned = match plan(&self.lock(), command) {
            Ok(planned) => planned,
            Err(reason) => return Reply::Refused { reason },
        };
        let said = |detail: String| match &planned.note {
            Some(note) => format!("{detail} ({note})"),
            None => detail,
        };
        let device = &self.device();
        match planned.command.clone() {
            Command::Tune { hz } => match device.set_frequency(hz) {
                Ok(tuned) => {
                    self.lock().radio.frequency = tuned;
                    Reply::Applied {
                        detail: said(format!("tuned to {:.6} MHz", tuned as f64 / 1e6)),
                    }
                }
                Err(e) => refused(e),
            },
            Command::SampleRate { hz } => match device.set_sample_rate(hz) {
                Ok(set) => {
                    let mut m = self.lock();
                    m.radio.config_sample_rate = set.rate_hz;
                    m.radio.bb_filter_hz = set.bb_filter_hz;
                    Reply::Applied {
                        detail: said(format!("running at {:.6} MHz", set.rate_hz / 1e6)),
                    }
                }
                Err(e) => refused(e),
            },
            Command::Gain { stage, db } => {
                let (index, single) = {
                    let m = self.lock();
                    let index = m.caps.gain.stages().iter().position(|s| s.name == stage);
                    (index, m.caps.gain.is_single())
                };
                // Planned against the same capabilities, which never change
                // while a radio is open.
                let Some(index) = index else {
                    return Reply::Refused {
                        reason: format!("this radio has no stage called {stage}"),
                    };
                };
                match device.set_stage_gain(index, &stage, db) {
                    Ok(()) => {
                        let mut m = self.lock();
                        m.radio.set_stage_gain(index, db);
                        // On a single-tuner radio a manual gain switches the
                        // tuner's AGC off in hardware.
                        if single {
                            m.radio.amp_enabled = false;
                        }
                        m.lab.rf_autotrack = false;
                        Reply::Applied {
                            detail: said(format!("{stage} at {db} dB")),
                        }
                    }
                    Err(e) => refused(e),
                }
            }
            Command::Gains { values } => match device.set_stage_gains(&values) {
                Ok(()) => {
                    let mut m = self.lock();
                    m.radio.gains = values.clone();
                    m.lab.rf_autotrack = false;
                    Reply::Applied {
                        detail: said(format!("gains {values:?} dB")),
                    }
                }
                Err(e) => refused(e),
            },
            Command::Agc { on } => match device.set_tuner_agc(on) {
                Ok(()) => {
                    self.lock().radio.amp_enabled = on;
                    Reply::Applied {
                        detail: format!("tuner AGC {}", on_off(on)),
                    }
                }
                Err(e) => refused(e),
            },
            Command::Boost { on } => {
                let boost = self.lock().caps.gain.boost().cloned();
                // Asked of the mechanism, not the shape: a radio with one knob
                // and a discrete amplifier exists. A misrouted call would answer
                // `Ok` through the trait's default and switch nothing.
                let result = match boost {
                    Some(crate::hardware::Boost::GainMode) => device.set_tuner_agc(on),
                    Some(crate::hardware::Boost::Element(_)) => device.set_amp_enable(on),
                    None => Err(anyhow::anyhow!("this radio has no front end boost")),
                };
                match result {
                    Ok(()) => {
                        let mut m = self.lock();
                        m.radio.amp_enabled = on;
                        m.lab.rf_autotrack = false;
                        Reply::Applied {
                            detail: format!("boost {}", on_off(on)),
                        }
                    }
                    Err(e) => refused(e),
                }
            }
            Command::Reset => self.reset(),
            Command::Stream { on } => {
                // The rx task starts and stops the stream on its next poll.
                self.lock().radio.rx_enabled = on;
                Reply::Applied {
                    detail: format!("streaming {}", on_off(on)),
                }
            }
            Command::DcBlock { on } => {
                self.lock().iq.cal.dc_block_on = on;
                Reply::Applied {
                    detail: format!("DC block {}", on_off(on)),
                }
            }
            Command::DeviceOption { id, choice } => {
                let device = std::sync::Arc::clone(device);
                match super::option::set(
                    &id,
                    &choice,
                    |id, choice| device.set_option(id, choice),
                    || device.options(),
                ) {
                    Ok(options) => {
                        let now = options
                            .iter()
                            .find(|o| o.id == id)
                            .map_or(choice.clone(), |o| o.selected_choice.clone());
                        self.lock().device_options = std::sync::Arc::new(options);
                        let retune =
                            match super::option::retune_after(device.as_ref(), &id, &self.state) {
                                Some(Ok(tuned)) => {
                                    self.lock().radio.frequency = tuned;
                                    format!(", retuned to {:.6} MHz", tuned as f64 / 1e6)
                                }
                                Some(Err(why)) => format!(", retune refused: {why}"),
                                None => String::new(),
                            };
                        Reply::Applied {
                            detail: format!("{id} is {now}{retune}"),
                        }
                    }
                    Err(e) => refused(e),
                }
            }
            Command::Addresses { show } => {
                // Planned: the name is one of the modes.
                if let Some(mode) = crate::state::AddressDisplay::named(&show) {
                    self.lock().net.address_display = mode;
                }
                Reply::Applied {
                    detail: format!("addresses shown {show}"),
                }
            }
            Command::Doppler { carriers } => {
                // Planned: every carrier fits the tuning and its limits.
                let words: Vec<String> = carriers
                    .iter()
                    .map(|c| {
                        format!(
                            "{:.6} MHz, ±{} Hz at {} Hz ({} s windows every {} s)",
                            c.hz as f64 / 1e6,
                            c.span_hz,
                            c.resolution_hz,
                            1.0 / c.resolution_hz,
                            0.5 / c.resolution_hz
                        )
                    })
                    .collect();
                self.lock().doppler.set_carriers(carriers);
                Reply::Applied {
                    detail: format!("watching {}", words.join("; ")),
                }
            }
            Command::Floor { setting } => {
                // Planned: the width fits the rate and the zoom the band.
                let detail = {
                    let mut m = self.lock();
                    let detail = floor_words(&setting, &m);
                    m.floor.setting = setting;
                    detail
                };
                Reply::Applied { detail }
            }
            Command::FloorReset => {
                self.lock().floor.reset_generation += 1;
                Reply::Applied {
                    detail: "the floor's exposure starts again".to_string(),
                }
            }
            Command::Pager { masked, mine } => {
                {
                    let mut m = self.lock();
                    m.pager.view.masked = masked;
                    m.pager.view.mine = mine;
                }
                Reply::Applied {
                    detail: format!(
                        "pager text {}, {}",
                        if masked { "masked" } else { "shown" },
                        mine.map_or("every address".to_string(), |r| format!("address {r} only"))
                    ),
                }
            }
            Command::Listen { setting } => {
                // Decided again under the lock it was planned under: the
                // tuning to set, and the retune it needs.
                let decided = match listen_plan(&self.lock(), &setting) {
                    Ok(d) => d,
                    Err(reason) => return Reply::Refused { reason },
                };
                let mut moved = String::new();
                if let Some(centre) = decided.centre_hz {
                    match device.set_frequency(centre) {
                        Ok(tuned) => {
                            self.lock().radio.frequency = tuned;
                            moved = format!(", the radio retuned to {:.6} MHz", tuned as f64 / 1e6);
                        }
                        Err(e) => return refused(e),
                    }
                }
                let mut m = self.lock();
                let mut squelch = "";
                if decided.tone_squelch_off {
                    m.listen.squelch = crate::signal::listen::SquelchKind::Off;
                    squelch = "; the tone squelch goes off: it opens only on NFM";
                }
                m.listen.tuning = Some(decided.tuning);
                // Chosen by hand: a watch still waiting to land does not
                // take the listener off it.
                m.watch.land = false;
                Reply::Applied {
                    detail: format!(
                        "listening to {}{moved}{squelch}",
                        listen_words(&decided.tuning)
                    ),
                }
            }
            Command::Watch { band: None, .. } => {
                self.lock().watch.watch(None);
                Reply::Applied {
                    detail: "watching no band".to_string(),
                }
            }
            Command::Watch {
                band: Some(id),
                at_hz,
            } => apply_watch(&self.state, device.as_ref(), &id, at_hz),
            Command::Scan { on: true } => start_scan(&self.state, device.as_ref()),
            Command::Scan { on: false } => match stop_scan(&self.state, device.as_ref()) {
                Some(reply) => reply,
                None => Reply::Applied {
                    detail: "no scan to stop".to_string(),
                },
            },
            Command::Airport { ident } => {
                let decided = match airport_plan(&self.lock(), ident.as_deref()) {
                    Ok(d) => d,
                    Err(reason) => return Reply::Refused { reason },
                };
                let tuned = match device.set_frequency(decided.centre_hz) {
                    Ok(tuned) => tuned,
                    Err(e) => return refused(e),
                };
                let mut m = self.lock();
                m.radio.frequency = tuned;
                m.watch.watch_desk(decided.desk);
                m.watch.own_hz = own_hz(m.watch.desk.as_deref());
                m.listen.tuning = Some(decided.tuning);
                Reply::Applied {
                    detail: format!(
                        "watching {}, the radio at {:.6} MHz; listening to {}",
                        decided.what,
                        tuned as f64 / 1e6,
                        listen_words(&decided.tuning)
                    ),
                }
            }
            Command::Custom { hz } => {
                let decided = match custom_plan(&self.lock(), hz) {
                    Ok(d) => d,
                    Err(reason) => return Reply::Refused { reason },
                };
                let tuned = match device.set_frequency(decided.centre_hz) {
                    Ok(tuned) => tuned,
                    Err(e) => return refused(e),
                };
                let mut m = self.lock();
                m.radio.frequency = tuned;
                m.watch.watch_desk(decided.desk);
                m.watch.own_hz = own_hz(m.watch.desk.as_deref());
                let detail = match m.watch.own_hz {
                    Some(own) => {
                        m.watch.follow = crate::signal::watch::FollowMode::Lock;
                        let listed =
                            own_listed(m.watch.desk.as_deref()).unwrap_or(own as f64 / 1e6);
                        format!(
                            "your own frequency {listed:.3} MHz added, the radio at {:.6} MHz; listening to {}, locked",
                            tuned as f64 / 1e6,
                            listen_words(&decided.tuning)
                        )
                    }
                    None => format!(
                        "your own frequency taken off, the radio at {:.6} MHz",
                        tuned as f64 / 1e6
                    ),
                };
                m.listen.tuning = Some(decided.tuning);
                Reply::Applied { detail }
            }
            Command::PlayOver { .. } | Command::PlayBack => {
                let mut m = self.lock();
                let (p, what) = match playback_plan(&m, command) {
                    Ok(decided) => decided,
                    Err(reason) => return Reply::Refused { reason },
                };
                m.listen.playback = Some(p);
                m.listen.last_played = Some(p.id);
                Reply::Applied { detail: what }
            }
            Command::PlayAlert { id } => {
                let mut m = self.lock();
                let (p, what) = match alert_plan(&m, id) {
                    Ok(decided) => decided,
                    Err(reason) => return Reply::Refused { reason },
                };
                m.listen.playback = Some(p);
                Reply::Applied { detail: what }
            }
            Command::PlayEarlier { back_s, for_s } => {
                let mut m = self.lock();
                let (from_s, to_s) = match earlier_plan(&m, back_s, for_s) {
                    Ok(d) => d,
                    Err(reason) => return Reply::Refused { reason },
                };
                let Some((id, audio)) = m.earlier.cut(from_s, to_s) else {
                    return Reply::Refused {
                        reason: "nothing heard on this frequency yet".to_string(),
                    };
                };
                let length_s = audio.len() as f64 / crate::signal::watch::LANE_AUDIO_HZ;
                m.listen.playback = Some(crate::state::listen::Playback {
                    id,
                    kind: crate::state::listen::PlayKind::Earlier { from_s, to_s },
                    played_s: 0.0,
                    length_s,
                    back: 0,
                    missed_s: 0.0,
                });
                Reply::Applied {
                    detail: format!("playing back from {back_s:.0} s ago, {length_s:.1} s"),
                }
            }
            Command::Live => {
                let mut m = self.lock();
                m.listen.playback = None;
                m.listen.last_played = None;
                Reply::Applied {
                    detail: "live".to_string(),
                }
            }
            Command::Follow { mode } => {
                let mut m = self.lock();
                if let Some(b) = m
                    .watch
                    .band
                    .filter(|b| b.never_stops() && mode == crate::signal::watch::FollowMode::Follow)
                {
                    return Reply::Refused {
                        reason: format!(
                            "{}'s stations never stop: there is nobody to follow",
                            b.title
                        ),
                    };
                }
                m.watch.follow = mode;
                Reply::Applied {
                    detail: match mode {
                        crate::signal::watch::FollowMode::Follow => "following whoever talks",
                        crate::signal::watch::FollowMode::Lock => "locked on this channel",
                    }
                    .to_string(),
                }
            }
            Command::Skip { channel, skipped } => {
                let mut m = self.lock();
                if skipped {
                    m.watch.skipped.insert(channel);
                } else {
                    m.watch.skipped.remove(&channel);
                }
                Reply::Applied {
                    detail: format!(
                        "channel {} {}",
                        channel + 1,
                        if skipped { "skipped" } else { "followed again" }
                    ),
                }
            }
            Command::ListenOff => {
                let mut m = self.lock();
                m.listen.tuning = None;
                m.listen.heard = None;
                m.listen.silent_why = None;
                m.listen.rds = None;
                m.listen.heard_spectrum = None;
                Reply::Applied {
                    detail: "not listening".to_string(),
                }
            }
            Command::Squelch { setting } => {
                // Planned: a level in range, or a standard tone on NFM.
                let Ok(kind) = setting.resolve() else {
                    return Reply::Refused {
                        reason: "the squelch changed under the command".to_string(),
                    };
                };
                self.lock().listen.squelch = kind;
                Reply::Applied {
                    detail: match kind {
                        crate::signal::listen::SquelchKind::Off => "the squelch is off".to_string(),
                        crate::signal::listen::SquelchKind::Snr { open_db } => {
                            format!("the squelch opens {open_db} dB over the noise")
                        }
                        crate::signal::listen::SquelchKind::Tone { hz } => {
                            format!("the squelch opens on the {hz} Hz tone")
                        }
                    },
                }
            }
            Command::AudioSink { sink } => match sink {
                crate::signal::listen::settings::SinkSetting::Udp { on, to, stereo } => {
                    let target = if on {
                        // Planned: an address and port.
                        match crate::audio::udp::UdpTarget::parse(
                            to.as_deref(),
                            stereo.unwrap_or(false),
                        ) {
                            Ok(t) => Some(t),
                            Err(reason) => return Reply::Refused { reason },
                        }
                    } else {
                        None
                    };
                    self.lock().listen.udp = target;
                    Reply::Applied {
                        detail: match target {
                            Some(t) => format!("the sound goes over UDP to {}", t.words()),
                            None => "no sound over UDP".to_string(),
                        },
                    }
                }
                crate::signal::listen::settings::SinkSetting::Tcp { on, listen, stereo } => {
                    let target = if on {
                        // Planned: an address and port.
                        match crate::audio::tcp::TcpTarget::parse(
                            listen.as_deref(),
                            stereo.unwrap_or(false),
                        ) {
                            Ok(t) => Some(t),
                            Err(reason) => return Reply::Refused { reason },
                        }
                    } else {
                        None
                    };
                    self.lock().listen.tcp = target;
                    Reply::Applied {
                        detail: match target {
                            Some(t) => format!(
                                "the sound is served over TCP on {}, {} 16-bit at 48 kHz",
                                t.listen,
                                if t.stereo { "stereo" } else { "mono" }
                            ),
                            None => "no sound over TCP".to_string(),
                        },
                    }
                }
            },
            Command::Volume { level, muted } => {
                {
                    let mut m = self.lock();
                    m.listen.volume = level;
                    m.listen.muted = muted;
                }
                Reply::Applied {
                    detail: format!(
                        "volume {:.0} %{}",
                        level * 100.0,
                        if muted { ", muted" } else { "" }
                    ),
                }
            }
            Command::PathRouter { address } => {
                let mut m = self.lock();
                let bssid = match router_plan(&m, &address) {
                    Ok(bssid) => bssid,
                    Err(reason) => return Reply::Refused { reason },
                };
                let p = &mut m.net.wifi.paths;
                p.asked.network = Some(bssid);
                // One asked for before belonged to the router before.
                p.asked.picture = false;
                let n = m.net.wifi.paths.networks.iter();
                let words = n
                    .filter(|n| n.bssid == bssid)
                    .map(|n| crate::engine::view::wifi::router_words(&m, n))
                    .collect::<String>();
                Reply::Applied {
                    detail: format!("following the path from {words}"),
                }
            }
            Command::PathPicture => {
                self.lock().net.wifi.paths.asked.picture = true;
                Reply::Applied {
                    detail: format!(
                        "keeping a new picture of the path, over the next {} s",
                        crate::state::paths::PICTURE_S
                    ),
                }
            }
            Command::Denoise { on } => {
                self.lock().listen.denoise = on;
                Reply::Applied {
                    detail: format!("noise reduction {}", if on { "on" } else { "off" }),
                }
            }
            Command::SetMode { section, view } => {
                self.lock().mode = super::mode::Mode::for_view(&section, &view);
                Reply::Applied {
                    detail: format!("computing for {view}"),
                }
            }
        }
    }

    /// Back to the radio's own defaults. Every device call is made before the
    /// state is touched, and the state is written only if all of them
    /// succeeded: a half-applied reset would leave the readouts describing a
    /// radio that is not in that state.
    fn reset(&self) -> Reply {
        let caps = std::sync::Arc::clone(&self.lock().caps);
        let device = &self.device();
        let def_freq = caps.default_frequency_hz;
        let def_sr = caps.default_sample_rate_hz;
        // Every stage the radio has, where a first run would put it: one
        // whose knob starts on a vendor curve goes back onto it.
        let curve = caps.gain.default_curve();
        let gains = caps.gain.start_gains(curve, def_freq);

        // The rate is the radio's own default, so a driver has no reason to
        // round it; taking what it reports anyway keeps one account of where
        // the recorded rate comes from.
        let (sr_result, settled_sr, bb_bw) = match device.set_sample_rate(def_sr) {
            Ok(set) => (Ok(()), set.rate_hz, set.bb_filter_hz),
            Err(e) => (
                Err(e),
                def_sr,
                crate::hardware::native::hackrf::compute_bb_filter_bw(def_sr),
            ),
        };
        let mut results = vec![device.set_stage_gains(&gains)];
        // Where the radio tuned, which a receiver on a tuning grid may round.
        let mut tuned_freq = def_freq;
        results.extend([
            device.set_frequency(def_freq).map(|hz| tuned_freq = hz),
            sr_result,
            device.set_amp_enable(false),
        ]);

        let failures: Vec<String> = results
            .iter()
            .filter_map(|r| r.as_ref().err().map(|e| e.to_string()))
            .collect();
        if !failures.is_empty() {
            return Reply::Refused {
                reason: failures.join("; "),
            };
        }
        let mut m = self.lock();
        m.radio.gains = gains;
        m.radio.gain_curve = curve;
        m.radio.amp_enabled = false;
        m.lab.rf_autotrack = false;
        m.radio.frequency = tuned_freq;
        m.radio.config_sample_rate = settled_sr;
        m.radio.bb_filter_hz = bb_bw;
        Reply::Applied {
            detail: "settings reset to defaults".to_string(),
        }
    }
}

fn refused(e: anyhow::Error) -> Reply {
    Reply::Refused {
        reason: e.to_string(),
    }
}

fn on_off(on: bool) -> &'static str {
    if on {
        "on"
    } else {
        "off"
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::engine::testing::{engine_on, Bench};
    use crate::state::SdrMetrics;
    use std::sync::Arc;

    /// A router is followed by its whole address or by what the address mode
    /// shows of it, on the view that follows one; the worker is asked, once.
    #[test]
    fn a_router_is_chosen_by_what_the_list_calls_it() {
        let (engine, _) = engine_on(Bench::new());
        let ask = |address: &str| {
            engine.apply(Command::PathRouter {
                address: address.to_string(),
            })
        };
        let refused = |r: Reply| match r {
            Reply::Refused { reason } => reason,
            other => panic!("{other:?}"),
        };
        assert!(refused(ask("02:00:00:00:00:01")).contains("wifi_paths mode only"));
        assert!(refused(engine.apply(Command::PathPicture)).contains("wifi_paths mode only"));
        {
            let mut m = engine.lock();
            m.show_view("wifi_room", "wifi_paths");
        }
        assert!(refused(engine.apply(Command::PathPicture)).contains("no router"));
        {
            let mut m = engine.lock();
            m.net.wifi.paths = crate::signal::net::paths::sample(3, |_| 0.3, |_| true);
            for last in 1..=2 {
                m.net.address_book.number([2, 0, 0, 0, 0, last]);
            }
        }
        let asked = || engine.snapshot().net.wifi.paths.asked;
        assert!(refused(ask("02:00:00:00:00:09")).contains("no router called"));
        assert_eq!(asked(), Default::default());

        let Reply::Applied { detail } = ask("02:00:00:00:00:01") else {
            panic!("refused");
        };
        assert_eq!(detail, "following the path from Workbench");
        assert_eq!(asked().network, Some([2, 0, 0, 0, 0, 1]));

        engine.lock().net.address_display = crate::state::AddressDisplay::Masked;
        let shown = engine
            .snapshot()
            .net
            .show_address([2, 0, 0, 0, 0, 2], false, None);
        assert!(shown.ends_with("#2"), "{shown}");
        let Reply::Applied { detail } = ask(&shown) else {
            panic!("refused");
        };
        assert!(!detail.contains("02:00"), "{detail}");
        assert_eq!(asked().network, Some([2, 0, 0, 0, 0, 2]));

        assert!(matches!(
            engine.apply(Command::PathPicture),
            Reply::Applied { .. }
        ));
        assert!(asked().picture);
        let said: Command =
            serde_json::from_str(r##"{"command":"path_router","address":"#2"}"##).unwrap();
        assert!(matches!(said, Command::PathRouter { .. }));
    }

    /// A value off the stage's grid lands on the nearest legal one, and the
    /// answer names both: a client that asked for one figure and got another
    /// is told, never left to find out from the readout.
    #[test]
    fn a_gain_by_name_lands_on_a_legal_value_and_says_so() {
        let m = SdrMetrics::fixture().rtlsdr();
        let stage = m.caps.gain.stages()[0].clone();
        let asked = (stage.table[3] + stage.table[4]) / 2.0 + 0.01;
        let legal = stage.snap(asked);
        assert_ne!(asked, legal, "the request must be off the grid");

        let planned = plan(
            &m,
            &Command::Gain {
                stage: stage.name.clone(),
                db: asked,
            },
        )
        .expect("a stage the radio has");
        assert_eq!(
            planned.command,
            Command::Gain {
                stage: stage.name.clone(),
                db: legal
            }
        );
        let note = planned.note.expect("the snap is said");
        assert!(note.contains(&format!("{asked}")), "{note}");
        assert!(note.contains(&format!("{legal}")), "{note}");
    }

    /// A value already on the grid passes untouched and says nothing.
    #[test]
    fn a_legal_gain_passes_untouched() {
        let m = SdrMetrics::fixture();
        let stage = m.caps.gain.stages()[0].clone();
        let planned = plan(
            &m,
            &Command::Gain {
                stage: stage.name.clone(),
                db: stage.min_db,
            },
        )
        .unwrap();
        assert_eq!(planned.note, None);
    }

    /// The display switches reach every reader of the state: an address
    /// mode by its name, the pager's mask and own address; a name that is no
    /// mode, or an address wider than 21 bits, is refused with why.
    #[test]
    fn the_display_switches_are_set_or_refused_with_why() {
        let (engine, _) = engine_on(Bench::new());
        let reply = engine.apply(Command::Addresses {
            show: "masked".into(),
        });
        assert!(matches!(reply, Reply::Applied { .. }), "{reply:?}");
        assert_eq!(
            engine.snapshot().net.address_display,
            crate::state::AddressDisplay::Masked
        );
        let Reply::Refused { reason } = engine.apply(Command::Addresses {
            show: "hidden".into(),
        }) else {
            panic!("an unknown mode was applied");
        };
        assert!(reason.contains("full, oui, masked"), "{reason}");

        let reply = engine.apply(Command::Pager {
            masked: true,
            mine: Some(1234),
        });
        assert!(matches!(reply, Reply::Applied { .. }), "{reply:?}");
        let view = engine.snapshot().pager.view;
        assert!(view.masked);
        assert_eq!(view.mine, Some(1234));
        let Reply::Refused { reason } = engine.apply(Command::Pager {
            masked: false,
            mine: Some(PAGER_ADDRESS_MAX + 1),
        }) else {
            panic!("a 22-bit address was applied");
        };
        assert!(reason.contains("21 bits"), "{reason}");
        assert!(
            engine.snapshot().pager.view.masked,
            "a refusal changed nothing"
        );

        // On the wire, as a client sends them.
        let json: Command =
            serde_json::from_str(r#"{"command":"pager","masked":true,"mine":null}"#).unwrap();
        assert_eq!(
            json,
            Command::Pager {
                masked: true,
                mine: None
            }
        );
    }

    /// Carriers a few kilohertz either side of where the bench is tuned.
    fn near(m: &SdrMetrics, khz: &[i64]) -> Vec<crate::signal::doppler::CarrierSetting> {
        khz.iter()
            .map(|k| crate::signal::doppler::CarrierSetting {
                hz: (m.radio.frequency as i64 + k * 1000) as u64,
                span_hz: 25.0,
                resolution_hz: 0.1,
            })
            .collect()
    }

    /// A carrier the tuning cannot hold is refused with its reason, and
    /// nothing changes.
    #[test]
    fn the_doppler_command_is_refused_with_the_carriers_reason() {
        let (engine, _) = engine_on(Bench::new());
        let m = engine.snapshot();
        let mut carriers = near(&m, &[20]);
        carriers.push(crate::signal::doppler::CarrierSetting {
            hz: m.radio.frequency + 200,
            ..carriers[0]
        });
        let Reply::Refused { reason } = engine.apply(Command::Doppler { carriers }) else {
            panic!("a carrier on the DC was applied");
        };
        assert!(reason.contains("DC"), "{reason}");
        assert!(
            engine.snapshot().doppler.carriers.is_empty(),
            "a refusal changed nothing"
        );
    }

    #[test]
    fn more_than_four_carriers_are_refused() {
        let (engine, _) = engine_on(Bench::new());
        let carriers = near(&engine.snapshot(), &[20, 24, 28, 32, 36]);
        let Reply::Refused { reason } = engine.apply(Command::Doppler { carriers }) else {
            panic!("five carriers were applied");
        };
        assert!(reason.contains("at most 4"), "{reason}");
        let Reply::Refused { reason } = engine.apply(Command::Doppler { carriers: vec![] }) else {
            panic!("no carrier was applied");
        };
        assert!(reason.contains("at least one"), "{reason}");
    }

    /// On the wire a carrier needs only its frequency.
    #[test]
    fn defaults_fill_span_and_resolution() {
        let c: Command = serde_json::from_str(
            r#"{"command":"doppler","carriers":[{"hz":9996000},{"hz":10000000}]}"#,
        )
        .unwrap();
        let Command::Doppler { carriers } = c else {
            panic!("{c:?}")
        };
        assert_eq!(
            (
                carriers[1].hz,
                carriers[1].span_hz,
                carriers[1].resolution_hz
            ),
            (10_000_000, 25.0, 0.1)
        );
    }

    #[test]
    fn an_applied_command_sets_the_carriers_and_says_their_windows() {
        let (engine, _) = engine_on(Bench::new());
        let carriers = near(&engine.snapshot(), &[20, 24]);
        let Reply::Applied { detail } = engine.apply(Command::Doppler {
            carriers: carriers.clone(),
        }) else {
            panic!("refused");
        };
        assert!(detail.contains("10 s windows"), "{detail}");
        let m = engine.snapshot();
        assert_eq!(m.doppler.carriers, carriers);
        assert_eq!(m.doppler.tracks.len(), 2);
    }

    /// The bench tuned as the HF+ on 31 m: 9 980 kHz at 192 kS/s.
    fn on_2m() -> (super::super::Engine, Arc<Bench>) {
        let (engine, bench) = engine_on(Bench::new());
        {
            let mut m = engine.lock();
            m.radio.frequency = 145_000_000;
            m.radio.config_sample_rate = 2_400_000.0;
        }
        (engine, bench)
    }

    fn listen(mode: &str, hz: u64) -> Command {
        serde_json::from_value(serde_json::json!({"command": "listen", "mode": mode, "hz": hz}))
            .unwrap()
    }

    /// A sideband is placed by its passband, not its carrier: a carrier
    /// just inside the usable span whose voice lies past it retunes.
    #[test]
    fn a_sideband_is_placed_by_its_passband() {
        let (engine, bench) = on_2m();
        // The usable span ends 960 kHz up; the channel's own half width in.
        let Reply::Applied { detail } = engine.apply(listen("usb", 145_958_000)) else {
            panic!("refused")
        };
        assert_eq!(
            detail.split(',').next(),
            Some("listening to USB at 145.958000 MHz")
        );
        assert_eq!(bench.tuned.lock().unwrap().len(), 1, "{detail}");
        let (engine, bench) = on_2m();
        engine.apply(listen("lsb", 145_958_000));
        assert!(bench.tuned.lock().unwrap().is_empty(), "LSB lies inside");
    }

    /// A channel inside the span is heard where the radio is: nothing is
    /// retuned, and the reply says what is listened to.
    #[test]
    fn a_channel_in_the_span_is_listened_to_without_a_retune() {
        let (engine, bench) = on_2m();
        let Reply::Applied { detail } = engine.apply(listen("nfm", 145_500_000)) else {
            panic!("refused")
        };
        assert_eq!(detail, "listening to NFM at 145.500000 MHz, 12.5 kHz wide");
        assert!(bench.tuned.lock().unwrap().is_empty());
        let t = engine.snapshot().listen.tuning.unwrap();
        assert_eq!((t.hz, t.bandwidth_hz), (145_500_000, 12_500.0));
    }

    /// A channel outside the span, or on its centre, moves the radio so the
    /// channel sits a quarter of the span in, and the reply says where.
    #[test]
    fn a_channel_off_the_span_or_on_its_centre_retunes_the_radio_and_says_so() {
        let (engine, bench) = on_2m();
        let Reply::Applied { detail } = engine.apply(listen("nfm", 147_000_000)) else {
            panic!("refused")
        };
        assert!(
            detail.ends_with("the radio retuned to 147.600000 MHz"),
            "{detail}"
        );
        assert_eq!(engine.snapshot().radio.frequency, 147_600_000);
        let Reply::Applied { detail } = engine.apply(listen("nfm", 147_600_000)) else {
            panic!("refused")
        };
        // On the centre it stays on its own side: the radio moves below it.
        assert!(detail.contains("retuned to 147.000000 MHz"), "{detail}");
        assert_eq!(*bench.tuned.lock().unwrap(), vec![147_600_000, 147_000_000]);
        let planned = plan(&engine.snapshot(), &listen("nfm", 150_000_000)).unwrap();
        assert!(
            planned
                .note
                .is_some_and(|n| n.contains("the radio moves to")),
            "the plan says the retune before it is made"
        );
    }

    #[test]
    fn a_listen_that_cannot_be_heard_is_refused_with_why() {
        let (engine, _) = on_2m();
        let refused = |c: Command| match engine.apply(c) {
            Reply::Refused { reason } => reason,
            other => panic!("applied: {other:?}"),
        };
        assert!(refused(listen("nfm", 1)).contains("not a frequency this radio tunes"));
        let wide: Command = serde_json::from_value(serde_json::json!(
            {"command": "listen", "mode": "am", "hz": 145_100_000, "bandwidth_hz": 50_000.0}
        ))
        .unwrap();
        assert!(refused(wide).contains("AM takes a bandwidth from 3 to 10 kHz"));
        engine.lock().radio.config_sample_rate = 250_000.0;
        assert!(refused(listen("wfm", 145_000_000)).contains("at least 384 kS/s"));
        assert_eq!(engine.snapshot().listen.tuning, None);
    }

    #[test]
    fn a_radio_with_no_samples_has_nothing_to_listen_to() {
        let mut m = SdrMetrics::fixture();
        let mut caps = (*m.caps).clone();
        caps.acquisition = crate::hardware::AcquisitionKind::PowerTrace;
        m.caps = Arc::new(caps);
        let why = plan(&m, &listen("am", 100_000_000)).unwrap_err();
        assert!(why.contains("power traces, not samples"), "{why}");
    }

    /// A tone squelch is NFM's: refused on another mode, and turned off,
    /// said, when the mode changes away from NFM.
    #[test]
    fn a_tone_squelch_belongs_to_nfm() {
        let (engine, _) = on_2m();
        let tone: Command = serde_json::from_value(
            serde_json::json!({"command": "squelch", "by": "tone", "hz": 88.5}),
        )
        .unwrap();
        engine.apply(listen("am", 145_100_000));
        let Reply::Refused { reason } = engine.apply(tone.clone()) else {
            panic!("applied")
        };
        assert!(reason.contains("only on NFM, and this is AM"), "{reason}");
        engine.apply(listen("nfm", 145_100_000));
        let Reply::Applied { detail } = engine.apply(tone) else {
            panic!("refused")
        };
        assert_eq!(detail, "the squelch opens on the 88.5 Hz tone");
        let Reply::Applied { detail } = engine.apply(listen("am", 145_100_000)) else {
            panic!("refused")
        };
        assert!(detail.contains("the tone squelch goes off"), "{detail}");
        assert_eq!(
            engine.snapshot().listen.squelch,
            crate::signal::listen::SquelchKind::Off
        );
    }

    #[test]
    fn the_noise_reduction_is_switched() {
        let (engine, _) = on_2m();
        assert!(engine.snapshot().listen.denoise);
        let Reply::Applied { detail } = engine.apply(Command::Denoise { on: false }) else {
            panic!("refused");
        };
        assert_eq!(detail, "noise reduction off");
        assert!(!engine.snapshot().listen.denoise);
        let parsed: Command = serde_json::from_str(r#"{"command":"denoise","on":true}"#).unwrap();
        assert!(matches!(parsed, Command::Denoise { on: true }));
    }

    #[test]
    fn volume_runs_from_zero_to_one_and_listen_off_stops() {
        let (engine, _) = on_2m();
        assert!(matches!(
            engine.apply(Command::Volume {
                level: 1.5,
                muted: false
            }),
            Reply::Refused { .. }
        ));
        let Reply::Applied { detail } = engine.apply(Command::Volume {
            level: 0.25,
            muted: true,
        }) else {
            panic!("refused")
        };
        assert_eq!(detail, "volume 25 %, muted");
        let m = engine.snapshot();
        assert_eq!((m.listen.volume, m.listen.muted), (0.25, true));
        engine.apply(listen("nfm", 145_500_000));
        engine.apply(Command::ListenOff);
        assert_eq!(engine.snapshot().listen.tuning, None);
    }

    #[test]
    fn udp_is_switched_by_command_and_a_bad_address_is_refused() {
        let (engine, _) = on_2m();
        let udp = |v: serde_json::Value| -> Command { serde_json::from_value(v).unwrap() };
        let Reply::Applied { detail } = engine.apply(udp(
            serde_json::json!({"command": "audio_sink", "sink": "udp", "on": true}),
        )) else {
            panic!("refused")
        };
        assert_eq!(
            detail,
            "the sound goes over UDP to 127.0.0.1:7355, mono 16-bit at 48 kHz"
        );
        assert!(engine.snapshot().listen.udp.is_some());
        let Reply::Refused { reason } = engine.apply(udp(
            serde_json::json!({"command": "audio_sink", "sink": "udp", "on": true, "to": "radio.local"}),
        )) else {
            panic!("applied")
        };
        assert!(reason.contains("not an address and port"), "{reason}");
        assert!(
            engine.snapshot().listen.udp.is_some(),
            "a refusal changes nothing"
        );
        engine.apply(udp(
            serde_json::json!({"command": "audio_sink", "sink": "udp", "on": false}),
        ));
        assert_eq!(engine.snapshot().listen.udp, None);
    }

    #[test]
    fn tcp_is_switched_by_command_on_loopback_unless_told_otherwise() {
        let (engine, _) = on_2m();
        let tcp = |v: serde_json::Value| -> Command { serde_json::from_value(v).unwrap() };
        let Reply::Applied { detail } = engine.apply(tcp(
            serde_json::json!({"command": "audio_sink", "sink": "tcp", "on": true}),
        )) else {
            panic!("refused")
        };
        assert_eq!(
            detail,
            "the sound is served over TCP on 127.0.0.1:7356, mono 16-bit at 48 kHz"
        );
        let Reply::Refused { reason } = engine.apply(tcp(
            serde_json::json!({"command": "audio_sink", "sink": "tcp", "on": true, "listen": "*:7356"}),
        )) else {
            panic!("applied")
        };
        assert!(reason.contains("not an address and port"), "{reason}");
        engine.apply(tcp(
            serde_json::json!({"command": "audio_sink", "sink": "tcp", "on": false}),
        ));
        assert_eq!(engine.snapshot().listen.tcp, None);
    }

    #[test]
    fn the_listen_commands_read_as_a_client_writes_them() {
        let c: Command = serde_json::from_str(
            r#"{"command":"listen","mode":"wfm","hz":100000000,"deemphasis_us":75}"#,
        )
        .unwrap();
        let Command::Listen { setting } = c else {
            panic!("{c:?}")
        };
        assert_eq!(setting.deemphasis_us, Some(75));
        let c: Command =
            serde_json::from_str(r#"{"command":"squelch","by":"snr","db":10}"#).unwrap();
        assert_eq!(
            c,
            Command::Squelch {
                setting: crate::signal::listen::settings::SquelchSetting::Snr { db: 10.0 }
            }
        );
        let c: Command = serde_json::from_str(r#"{"command":"listen_off"}"#).unwrap();
        assert_eq!(c, Command::ListenOff);
    }

    fn watch(band: Option<&str>) -> Command {
        Command::Watch {
            band: band.map(str::to_string),
            at_hz: None,
        }
    }

    #[test]
    fn watching_a_band_moves_the_radio_to_hold_it_off_dc() {
        let (engine, bench) = on_2m();
        let Reply::Applied { detail } = engine.apply(watch(Some("pmr446"))) else {
            panic!("refused")
        };
        assert!(detail.contains("watching PMR446"), "{detail}");
        assert_eq!(bench.tuned.lock().unwrap().last(), Some(&445_600_000));
        let m = engine.snapshot();
        assert_eq!(m.radio.frequency, 445_600_000);
        assert_eq!(m.watch.band.map(|b| b.id), Some("pmr446"));
        let t = m.listen.tuning.expect("listening");
        assert_eq!(t.mode, crate::signal::listen::ListenMode::Nfm);
        assert_eq!(t.hz, 446_006_250);
        assert_eq!(t.bandwidth_hz, 12_500.0);
    }

    #[test]
    fn weather_radio_opens_to_land_and_a_channel_picked_by_hand_stays() {
        let (engine, _) = on_2m();
        engine.apply(watch(Some("noaa")));
        let m = engine.snapshot();
        assert_eq!(m.watch.follow, crate::signal::watch::FollowMode::Lock);
        assert!(m.watch.land);
        assert_eq!(m.listen.tuning.unwrap().bandwidth_hz, 16_000.0);
        // Asked for again before it landed, it still means to.
        engine.apply(watch(Some("noaa")));
        assert!(engine.snapshot().watch.land);
        let follow = Command::Follow {
            mode: crate::signal::watch::FollowMode::Follow,
        };
        let Reply::Refused { reason } = engine.apply(follow) else {
            panic!("applied")
        };
        assert!(reason.contains("never stop"), "{reason}");
        engine.apply(listen("nfm", 162_550_000));
        let m = engine.snapshot();
        assert!(!m.watch.land, "the listener chose");
        assert_eq!(m.listen.tuning.unwrap().hz, 162_550_000);
        // The band asked for again leaves the listener where it is.
        engine.apply(watch(Some("noaa")));
        let m = engine.snapshot();
        assert!(!m.watch.land);
        assert_eq!(m.listen.tuning.unwrap().hz, 162_550_000);
    }

    #[test]
    fn watching_nothing_stops_the_watch() {
        let (engine, _) = on_2m();
        engine.apply(watch(Some("pmr446")));
        let Reply::Applied { detail } = engine.apply(watch(None)) else {
            panic!("refused")
        };
        assert_eq!(detail, "watching no band");
        assert!(engine.snapshot().watch.band.is_none());
    }

    #[test]
    fn an_unknown_band_is_refused_by_name() {
        let (engine, bench) = on_2m();
        let Reply::Refused { reason } = engine.apply(watch(Some("cb27"))) else {
            panic!("applied")
        };
        assert!(reason.contains("cb27"), "{reason}");
        assert!(bench.tuned.lock().unwrap().is_empty());
    }

    #[test]
    fn skip_and_follow_are_kept() {
        let (engine, _) = on_2m();
        engine.apply(watch(Some("pmr446")));
        let c: Command = serde_json::from_str(r#"{"command":"follow","mode":"lock"}"#).unwrap();
        assert!(matches!(engine.apply(c), Reply::Applied { .. }));
        let c: Command =
            serde_json::from_str(r#"{"command":"skip","channel":15,"skipped":true}"#).unwrap();
        assert!(matches!(engine.apply(c), Reply::Applied { .. }));
        let m = engine.snapshot();
        assert_eq!(m.watch.follow, crate::signal::watch::FollowMode::Lock);
        assert!(m.watch.skipped.contains(&15));
        let Reply::Refused { reason } = engine.apply(Command::Skip {
            channel: 16,
            skipped: true,
        }) else {
            panic!("applied")
        };
        assert!(reason.contains("16"), "{reason}");
    }

    fn on_airband() -> (super::super::Engine, Arc<Bench>) {
        let (engine, bench) = engine_on(Bench::new());
        {
            let mut m = engine.lock();
            m.radio.frequency = 100_000_000;
            m.radio.config_sample_rate = 10_000_000.0;
        }
        (engine, bench)
    }

    fn airport(ident: Option<&str>) -> Command {
        Command::Airport {
            ident: ident.map(str::to_string),
        }
    }

    /// An engine with `n` overs kept, each a tenth of a second, oldest
    /// first by id.
    fn with_overs(n: usize) -> (super::super::Engine, Vec<u64>) {
        let (engine, _) = on_airband();
        let ids = {
            let m = engine.lock();
            (0..n)
                .map(|k| {
                    let id = m.overs.begin("LOWW", 0, 119_400_000, k as f64, &[0.1; 800]);
                    m.overs.end(id, k as f64 + 0.1, 20.0, false, false);
                    id
                })
                .collect()
        };
        (engine, ids)
    }

    #[test]
    fn play_back_walks_back_one_over_each_time() {
        let (engine, ids) = with_overs(3);
        for (want, back) in [(ids[2], 1), (ids[1], 2), (ids[0], 3), (ids[0], 3)] {
            let reply = engine.apply(Command::PlayBack);
            assert!(matches!(reply, Reply::Applied { .. }), "{reply:?}");
            let p = engine.snapshot().listen.playback.expect("playing");
            assert_eq!((p.id, p.back), (want, back));
            assert!((p.length_s - 0.1).abs() < 1e-9 && p.played_s == 0.0);
        }
    }

    #[test]
    fn live_ends_the_playback_and_the_walk_back() {
        let (engine, ids) = with_overs(2);
        engine.apply(Command::PlayBack);
        engine.apply(Command::PlayBack);
        engine.apply(Command::Live);
        assert_eq!(engine.snapshot().listen.playback, None);
        engine.apply(Command::PlayBack);
        assert_eq!(engine.snapshot().listen.playback.unwrap().id, ids[1]);
    }

    #[test]
    fn an_over_is_played_by_its_id() {
        let (engine, ids) = with_overs(3);
        engine.apply(Command::PlayOver { id: ids[1] });
        let p = engine.snapshot().listen.playback.expect("playing");
        assert_eq!((p.id, p.back), (ids[1], 2));
    }

    #[test]
    fn playing_a_forgotten_over_is_refused() {
        let (engine, _) = with_overs(1);
        let Reply::Refused { reason } = engine.apply(Command::PlayOver { id: 99 }) else {
            panic!("applied")
        };
        assert_eq!(reason, "that over is no longer remembered");
    }

    #[test]
    fn an_alert_is_played_by_its_id_or_the_newest() {
        let (engine, _) = on_airband();
        {
            let mut m = engine.lock();
            m.radio.hw_streaming = true;
            m.listen.tuning = Some(
                crate::signal::listen::settings::ListenSetting {
                    mode: crate::signal::listen::ListenMode::Nfm.into(),
                    hz: 100_100_000,
                    bandwidth_hz: None,
                    deemphasis_us: None,
                }
                .resolve(10_000_000.0)
                .unwrap(),
            );
        }
        let reason = |id| match engine.apply(Command::PlayAlert { id }) {
            Reply::Refused { reason } => reason,
            other => panic!("{other:?}"),
        };
        assert_eq!(reason(None), "no alert has been heard yet");
        let ids: Vec<u64> = {
            let m = engine.lock();
            (0..2)
                .map(|c| {
                    let id = m.alerts.begin(c, 162_400_000, 0.0, None, 1);
                    m.alerts.append(id, &[0.1; 800]);
                    id
                })
                .collect()
        };
        for (ask, want) in [(None, ids[1]), (Some(ids[0]), ids[0])] {
            let reply = engine.apply(Command::PlayAlert { id: ask });
            assert!(matches!(reply, Reply::Applied { .. }), "{reply:?}");
            let p = engine.snapshot().listen.playback.expect("playing");
            assert_eq!(
                (p.id, p.kind),
                (want, crate::state::listen::PlayKind::Alert)
            );
            assert!((p.length_s - 0.1).abs() < 1e-9);
        }
        assert_eq!(reason(Some(99)), "that alert is no longer remembered");
        engine.lock().listen.playback = None;
        engine.lock().radio.hw_streaming = false;
        assert_eq!(
            reason(None),
            "the radio is stopped: nothing plays until it runs"
        );
        assert_eq!(engine.snapshot().listen.playback, None);
    }

    #[test]
    fn nothing_recorded_refuses_and_live_goes_on() {
        let (engine, _) = on_airband();
        let Reply::Refused { reason } = engine.apply(Command::PlayBack) else {
            panic!("applied")
        };
        assert_eq!(reason, "nothing recorded yet");
        assert_eq!(engine.snapshot().listen.playback, None);
    }

    #[test]
    fn an_over_still_on_the_air_is_not_walked_back_to() {
        let (engine, ids) = with_overs(1);
        engine
            .lock()
            .overs
            .begin("LOWW", 1, 121_600_000, 5.0, &[0.1; 80]);
        engine.apply(Command::PlayBack);
        assert_eq!(engine.snapshot().listen.playback.unwrap().id, ids[0]);
    }

    /// An engine whose ring holds `secs` of the listened frequency, a tenth
    /// of a second at a time.
    fn heard_for(secs: f64) -> super::super::Engine {
        let (engine, _) = on_airband();
        {
            let m = engine.lock();
            let block = vec![0.25f32; 800];
            for k in 1..=(secs * 10.0).round() as usize {
                m.earlier.push(k as f64 * 0.1, 119_400_000, &block);
            }
        }
        engine
    }

    fn earlier(back_s: f64, for_s: Option<f64>) -> Command {
        Command::PlayEarlier { back_s, for_s }
    }

    fn played_stretch(engine: &super::super::Engine) -> (f64, f64, f64) {
        let p = engine.snapshot().listen.playback.expect("playing");
        let crate::state::listen::PlayKind::Earlier { from_s, to_s } = p.kind else {
            panic!("{p:?}")
        };
        (from_s, to_s, p.length_s)
    }

    #[test]
    fn fifteen_seconds_back_plays_fifteen_seconds() {
        let engine = heard_for(60.0);
        let Reply::Applied { detail } = engine.apply(earlier(15.0, None)) else {
            panic!("refused")
        };
        assert_eq!(detail, "playing back from 15 s ago, 15.0 s");
        let (from, to, len) = played_stretch(&engine);
        assert!((from - 45.0).abs() < 1e-6 && (to - 60.0).abs() < 1e-6);
        assert!((len - 15.0).abs() < 1e-3);
    }

    #[test]
    fn pressing_again_goes_further_back() {
        let engine = heard_for(60.0);
        engine.apply(earlier(15.0, None));
        engine.apply(earlier(30.0, None));
        let (from, to, len) = played_stretch(&engine);
        assert!((from - 30.0).abs() < 1e-6 && (to - 60.0).abs() < 1e-6);
        assert!((len - 30.0).abs() < 1e-3);
    }

    #[test]
    fn a_click_plays_from_there_for_its_length() {
        let engine = heard_for(60.0);
        engine.apply(earlier(40.0, Some(4.5)));
        let (from, to, len) = played_stretch(&engine);
        assert!((from - 20.0).abs() < 1e-6 && (to - 24.5).abs() < 1e-6);
        assert!((len - 4.5).abs() < 1e-3);
    }

    #[test]
    fn nothing_that_far_back_is_refused() {
        let engine = heard_for(20.0);
        let Reply::Refused { reason } = engine.apply(earlier(45.0, None)) else {
            panic!("applied")
        };
        assert_eq!(reason, "only 20 s back is kept on this frequency, not 45 s");
        assert_eq!(engine.snapshot().listen.playback, None);
        let (empty, _) = on_airband();
        let Reply::Refused { reason } = empty.apply(earlier(15.0, None)) else {
            panic!("applied")
        };
        assert_eq!(reason, "nothing heard on this frequency yet");
    }

    #[test]
    fn the_playback_commands_are_spelt_as_their_docs_say() {
        for (text, want) in [
            (
                r#"{"command":"play_over","id":4}"#,
                Command::PlayOver { id: 4 },
            ),
            (r#"{"command":"play_back"}"#, Command::PlayBack),
            (
                r#"{"command":"play_alert"}"#,
                Command::PlayAlert { id: None },
            ),
            (
                r#"{"command":"play_alert","id":2}"#,
                Command::PlayAlert { id: Some(2) },
            ),
            (r#"{"command":"live"}"#, Command::Live),
            (
                r#"{"command":"play_earlier","back_s":15}"#,
                earlier(15.0, None),
            ),
            (
                r#"{"command":"play_earlier","back_s":40,"for_s":4.5}"#,
                earlier(40.0, Some(4.5)),
            ),
        ] {
            assert_eq!(serde_json::from_str::<Command>(text).unwrap(), want);
        }
    }

    #[test]
    fn choosing_an_airport_tunes_over_its_desk() {
        let (engine, bench) = on_airband();
        let Reply::Applied { detail } = engine.apply(airport(Some("LOWW"))) else {
            panic!("refused")
        };
        assert!(detail.contains("LOWW"), "{detail}");
        let desk = crate::sked::airports::desk("LOWW").unwrap();
        let centre = crate::sked::airports::centre_for_desk(&desk, 10_000_000.0)
            .unwrap()
            .round() as u64;
        assert_eq!(bench.tuned.lock().unwrap().last(), Some(&centre));
        let m = engine.snapshot();
        assert_eq!(m.watch.band.map(|b| b.id), Some("aviation"));
        assert_eq!(m.watch.desk.as_ref().map(|d| d.ident), Some("LOWW"));
        let t = m.listen.tuning.expect("listening");
        assert_eq!(t.mode, crate::signal::listen::ListenMode::Am);
        // The tower weighs most and the radio holds it.
        assert_eq!(t.hz, 119_400_000);
    }

    #[test]
    fn the_nearest_airport_is_taken_when_none_is_named() {
        let (engine, _) = on_airband();
        {
            let mut m = engine.lock();
            m.home.latitude = Some(48.21);
            m.home.longitude = Some(16.37);
        }
        assert!(matches!(engine.apply(airport(None)), Reply::Applied { .. }));
        let m = engine.snapshot();
        assert_eq!(m.watch.desk.as_ref().map(|d| d.ident), Some("LOWW"));
    }

    /// From Pécs a closed field and an airstrip lie nearer than any
    /// controller: the airport taken is one a controller answers at.
    #[test]
    fn the_airport_taken_is_one_a_controller_answers_at() {
        let (engine, _) = on_airband();
        {
            let mut m = engine.lock();
            m.home.latitude = Some(46.07);
            m.home.longitude = Some(18.23);
        }
        assert!(matches!(engine.apply(airport(None)), Reply::Applied { .. }));
        let m = engine.snapshot();
        let ident = m.watch.desk.as_ref().map(|d| d.ident).unwrap();
        assert_eq!(crate::sked::airports::tier(ident), 2, "{ident}");
    }

    #[test]
    fn no_position_watches_the_airband_whole_around_guard() {
        let (engine, _) = on_airband();
        let Reply::Applied { detail } = engine.apply(airport(None)) else {
            panic!("refused")
        };
        assert!(detail.contains("no position"), "{detail}");
        let m = engine.snapshot();
        assert_eq!(m.watch.band.map(|b| b.id), Some("aviation"));
        assert!(m.watch.desk.is_none());
        assert_eq!(m.listen.tuning.unwrap().hz, 121_500_000);
        let span = 0.4 * 10_000_000.0;
        assert!((m.radio.frequency as f64 - 121_500_000.0).abs() < span);
    }

    #[test]
    fn an_unknown_airport_is_refused_by_name() {
        let (engine, bench) = on_airband();
        let Reply::Refused { reason } = engine.apply(airport(Some("NOPE"))) else {
            panic!("applied")
        };
        assert!(reason.contains("NOPE"), "{reason}");
        assert!(bench.tuned.lock().unwrap().is_empty());
    }

    #[test]
    fn a_desk_channel_can_be_skipped_and_one_past_it_cannot() {
        let (engine, _) = on_airband();
        engine.apply(airport(Some("LOWW")));
        let n = engine.snapshot().watch.desk.unwrap().freqs.len();
        assert!(matches!(
            engine.apply(Command::Skip {
                channel: n - 1,
                skipped: true
            }),
            Reply::Applied { .. }
        ));
        assert!(matches!(
            engine.apply(Command::Skip {
                channel: n,
                skipped: true
            }),
            Reply::Refused { .. }
        ));
    }

    /// Vienna watched from the city.
    fn on_loww() -> super::super::Engine {
        let (engine, _) = on_airband();
        {
            let mut m = engine.lock();
            m.home.latitude = Some(48.21);
            m.home.longitude = Some(16.37);
        }
        assert!(matches!(
            engine.apply(airport(Some("LOWW"))),
            Reply::Applied { .. }
        ));
        engine
    }

    fn custom(hz: Option<u64>) -> Command {
        Command::Custom { hz }
    }

    fn own_line(m: &SdrMetrics) -> Option<crate::sked::airports::Freq> {
        m.watch
            .desk
            .as_ref()
            .and_then(|d| d.freqs.iter().find(|f| f.kind == "CUSTOM").cloned())
    }

    #[test]
    fn an_own_frequency_joins_the_desk_and_is_listened_to_locked() {
        let engine = on_loww();
        let n = engine.snapshot().watch.desk.unwrap().freqs.len();
        let Reply::Applied { detail } = engine.apply(custom(Some(122_975_000))) else {
            panic!("refused")
        };
        assert!(detail.contains("122.975"), "{detail}");
        let m = engine.snapshot();
        let d = m.watch.desk.clone().unwrap();
        assert_eq!(d.ident, "LOWW");
        assert_eq!(d.freqs.len(), n + 1, "the desk's own keep their indices");
        assert_eq!(d.freqs[n].kind, "CUSTOM");
        assert_eq!(d.freqs[n].hz, Some(122_975_000));
        assert!(d.freqs[n].description.contains("not on LOWW's list"));
        assert_eq!(m.watch.own_hz, Some(122_975_000));
        assert_eq!(m.listen.tuning.unwrap().hz, 122_975_000);
        assert_eq!(m.watch.follow, crate::signal::watch::FollowMode::Lock);
        let held =
            crate::sked::airports::inside(&d, m.radio.frequency as f64, m.radio.config_sample_rate);
        assert!(held[n], "the radio holds the own frequency");
    }

    #[test]
    fn an_eight_point_three_three_name_is_its_channel() {
        let engine = on_loww();
        engine.apply(custom(Some(118_035_000)));
        let m = engine.snapshot();
        assert_eq!(own_line(&m).and_then(|f| f.hz), Some(118_033_333));
    }

    #[test]
    fn an_own_frequency_goes_with_another_airport_and_stays_with_the_same() {
        let engine = on_loww();
        engine.apply(custom(Some(122_975_000)));
        engine.apply(airport(Some("LOWW")));
        assert!(
            own_line(&engine.snapshot()).is_some(),
            "the same airport keeps it"
        );
        engine.apply(airport(Some("LOAV")));
        let m = engine.snapshot();
        assert!(own_line(&m).is_none());
        assert_eq!(m.watch.own_hz, None);
    }

    #[test]
    fn no_own_frequency_takes_it_off() {
        let engine = on_loww();
        let n = engine.snapshot().watch.desk.unwrap().freqs.len();
        engine.apply(custom(Some(122_975_000)));
        assert!(matches!(engine.apply(custom(None)), Reply::Applied { .. }));
        let m = engine.snapshot();
        assert_eq!(m.watch.desk.unwrap().freqs.len(), n);
        assert_eq!(m.watch.own_hz, None);
    }

    #[test]
    fn an_own_frequency_off_the_airband_or_with_no_airport_is_refused() {
        let engine = on_loww();
        let Reply::Refused { reason } = engine.apply(custom(Some(145_500_000))) else {
            panic!("applied")
        };
        assert!(
            reason.contains("145.500") && reason.contains("airband"),
            "{reason}"
        );
        let (engine, _) = on_airband();
        let Reply::Refused { reason } = engine.apply(custom(Some(122_975_000))) else {
            panic!("applied")
        };
        assert!(reason.contains("airport"), "{reason}");
    }

    #[test]
    fn the_custom_command_is_spelt_as_its_docs_say() {
        let c: Command = serde_json::from_str(r#"{"command":"custom","hz":122975000}"#).unwrap();
        assert_eq!(c, custom(Some(122_975_000)));
        let c: Command = serde_json::from_str(r#"{"command":"custom"}"#).unwrap();
        assert_eq!(c, custom(None));
    }

    #[test]
    fn the_airport_command_is_spelt_as_its_docs_say() {
        let c: Command = serde_json::from_str(r#"{"command":"airport","ident":"LOWW"}"#).unwrap();
        assert_eq!(c, airport(Some("LOWW")));
        let c: Command = serde_json::from_str(r#"{"command":"airport"}"#).unwrap();
        assert_eq!(c, airport(None));
    }

    fn on_hf() -> (super::super::Engine, Arc<Bench>) {
        let (engine, bench) = engine_on(Bench::new());
        {
            let mut m = engine.lock();
            m.radio.frequency = 10_000_000;
            m.radio.config_sample_rate = 912_000.0;
        }
        (engine, bench)
    }

    #[test]
    fn watching_shortwave_locks_centres_and_waits_to_land() {
        let (engine, bench) = on_hf();
        engine.lock().watch.follow = crate::signal::watch::FollowMode::Follow;
        let Reply::Applied { detail } = engine.apply(watch(Some("sw_41"))) else {
            panic!("refused")
        };
        assert!(detail.contains("watching 41 m"), "{detail}");
        let band = crate::signal::listen::bands::band("sw_41").unwrap();
        let centre = crate::signal::watch::worker::centre_for_band(band, 912_000.0)
            .unwrap()
            .round() as u64;
        assert_eq!(bench.tuned.lock().unwrap().last(), Some(&centre));
        let m = engine.snapshot();
        assert_eq!(m.watch.follow, crate::signal::watch::FollowMode::Lock);
        assert!(m.watch.land);
        let t = m.listen.tuning.expect("listening");
        assert_eq!(t.mode, crate::signal::listen::ListenMode::Am);
        assert_eq!((t.hz, t.bandwidth_hz), (7_200_000, 9_000.0));
    }

    /// The HF+ at 912 kS/s holds 20 m's voice segment and its beacon clear
    /// of DC; the listener goes to the band's opening frequency in USB, to
    /// land on the strongest voice.
    #[test]
    fn watching_twenty_metres_centres_the_segment() {
        let (engine, bench) = on_hf();
        engine.lock().caps = Arc::new(
            crate::state::SdrMetrics::fixture()
                .airspyhf()
                .caps
                .as_ref()
                .clone(),
        );
        let Reply::Applied { detail } = engine.apply(watch(Some("ssb_20"))) else {
            panic!("refused")
        };
        assert!(detail.contains("watching 20 m"), "{detail}");
        let band = crate::signal::listen::bands::band("ssb_20").unwrap();
        let m = engine.snapshot();
        let span = crate::signal::watch::worker::ssb_watched(band, m.home.position()).unwrap();
        let centre = *bench.tuned.lock().unwrap().last().unwrap() as f64;
        let usable = crate::signal::watch::USABLE_SPAN * 912_000.0 / 2.0;
        assert!(centre - usable <= span.lo_hz && span.hi_hz <= centre + usable);
        assert!(
            span.lo_hz - centre >= crate::signal::watch::DC_CLEARANCE_HZ,
            "DC {centre} too near {}",
            span.lo_hz
        );
        assert_eq!(m.watch.follow, crate::signal::watch::FollowMode::Lock);
        assert!(m.watch.land);
        let t = m.listen.tuning.expect("listening");
        assert_eq!(t.mode, crate::signal::listen::ListenMode::Usb);
        assert_eq!((t.hz, t.bandwidth_hz), (band.start_hz, 2_700.0));
    }

    #[test]
    fn a_remembered_frequency_wins() {
        let (engine, _) = on_hf();
        let Reply::Applied { .. } = engine.apply(Command::Watch {
            band: Some("ssb_20".to_string()),
            at_hz: Some(14_222_000),
        }) else {
            panic!("refused")
        };
        let m = engine.snapshot();
        assert_eq!(m.listen.tuning.unwrap().hz, 14_222_000);
        assert!(!m.watch.land);
    }

    /// The Airspy R2 starts at 24 MHz: 40 m is refused, and says why.
    #[test]
    fn a_band_beyond_the_radio_is_refused_with_its_reason() {
        let (engine, bench) = on_hf();
        engine.lock().caps = Arc::new(crate::hardware::native::airspy::caps());
        let Reply::Refused { reason } = engine.apply(watch(Some("ssb_40"))) else {
            panic!("applied")
        };
        assert!(
            reason.contains("40 m is out of this radio's reach"),
            "{reason}"
        );
        assert!(bench.tuned.lock().unwrap().is_empty());
        assert!(engine.snapshot().watch.band.is_none());
    }

    #[test]
    fn the_watch_command_carries_a_remembered_frequency() {
        let c: Command =
            serde_json::from_str(r#"{"command":"watch","band":"ssb_20","at_hz":14222000}"#)
                .unwrap();
        assert_eq!(
            c,
            Command::Watch {
                band: Some("ssb_20".to_string()),
                at_hz: Some(14_222_000)
            }
        );
        let c: Command = serde_json::from_str(r#"{"command":"watch","band":"pmr446"}"#).unwrap();
        assert_eq!(c, watch(Some("pmr446")));
    }

    /// The HF+ at 912 kS/s, watching 20 m with the listener on 14 222 kHz
    /// in LSB 2.4 kHz wide: a tuning the scan must give back as it was.
    fn on_twenty() -> super::super::Engine {
        let (engine, _) = on_hf();
        engine.lock().caps = Arc::new(
            crate::state::SdrMetrics::fixture()
                .airspyhf()
                .caps
                .as_ref()
                .clone(),
        );
        engine.apply(Command::Watch {
            band: Some("ssb_20".to_string()),
            at_hz: Some(14_222_000),
        });
        {
            let mut m = engine.lock();
            let t = m.listen.tuning.as_mut().unwrap();
            t.mode = crate::signal::listen::ListenMode::Lsb;
            t.bandwidth_hz = 2_400.0;
        }
        engine
    }

    fn scan_from(engine: &super::super::Engine, at: std::time::Instant) {
        advance_scan(&engine.state, engine.device().as_ref(), at);
    }

    fn scanned(engine: &super::super::Engine) -> Option<(usize, &'static str)> {
        let m = engine.snapshot();
        let s = m.watch.scan?;
        Some((s.at, m.watch.band?.id))
    }

    #[test]
    fn the_scan_visits_every_band_the_radio_can_tune() {
        let engine = on_twenty();
        let Reply::Applied { detail } = engine.apply(Command::Scan { on: true }) else {
            panic!("refused")
        };
        assert!(
            detail.starts_with("scanning 10 bands, 6 s each: 160 m, 80 m"),
            "{detail}"
        );
        let bands = engine.snapshot().watch.scan.unwrap().bands;
        let want: Vec<&str> = crate::signal::listen::bands::ssb()
            .map(|b| b.id)
            .filter(|id| *id != "ssb_70")
            .collect();
        assert_eq!(bands, want);
        let t0 = engine.snapshot().watch.scan.unwrap().since;
        let mut seen = vec![scanned(&engine).unwrap().1];
        for k in 1..bands.len() {
            scan_from(
                &engine,
                t0 + std::time::Duration::from_secs_f64(6.0 * k as f64),
            );
            seen.push(scanned(&engine).expect("scanning").1);
        }
        assert_eq!(seen, want);
    }

    #[test]
    fn each_band_is_held_six_seconds() {
        let engine = on_twenty();
        engine.apply(Command::Scan { on: true });
        let t0 = engine.snapshot().watch.scan.unwrap().since;
        let s = |secs: f64| t0 + std::time::Duration::from_secs_f64(secs);
        scan_from(&engine, s(5.9));
        assert_eq!(scanned(&engine), Some((0, "ssb_160")));
        scan_from(&engine, s(6.0));
        assert_eq!(scanned(&engine), Some((1, "ssb_80")));
        scan_from(&engine, s(11.9));
        assert_eq!(scanned(&engine), Some((1, "ssb_80")));
        scan_from(&engine, s(12.0));
        assert_eq!(scanned(&engine), Some((2, "ssb_60")));
    }

    #[test]
    fn the_scan_returns_where_it_began() {
        let engine = on_twenty();
        let before = engine.snapshot().listen.tuning;
        engine.apply(Command::Scan { on: true });
        let t0 = engine.snapshot().watch.scan.unwrap().since;
        for k in 1..=10 {
            scan_from(
                &engine,
                t0 + std::time::Duration::from_secs_f64(6.0 * k as f64),
            );
        }
        let m = engine.snapshot();
        assert_eq!(m.watch.scan, None);
        assert_eq!(m.watch.band.map(|b| b.id), Some("ssb_20"));
        assert_eq!(m.listen.tuning, before);
        assert!(!m.watch.land);
    }

    #[test]
    fn stopping_returns_at_once() {
        let engine = on_twenty();
        let before = engine.snapshot().listen.tuning;
        engine.apply(Command::Scan { on: true });
        let t0 = engine.snapshot().watch.scan.unwrap().since;
        scan_from(&engine, t0 + std::time::Duration::from_secs(6));
        let Reply::Applied { detail } = engine.apply(Command::Scan { on: false }) else {
            panic!("refused")
        };
        assert!(
            detail.starts_with("scan stopped; watching 20 m"),
            "{detail}"
        );
        let m = engine.snapshot();
        assert_eq!(m.watch.scan, None);
        assert_eq!(m.watch.band.map(|b| b.id), Some("ssb_20"));
        assert_eq!(m.listen.tuning, before);
    }

    #[test]
    fn a_users_retune_stops_the_scan() {
        let engine = on_twenty();
        engine.apply(Command::Scan { on: true });
        let Reply::Applied { .. } = engine.apply(Command::Watch {
            band: Some("ssb_40".to_string()),
            at_hz: None,
        }) else {
            panic!("refused")
        };
        let m = engine.snapshot();
        assert_eq!(m.watch.scan, None);
        assert_eq!(m.watch.band.map(|b| b.id), Some("ssb_40"));
        // Nothing more moves it.
        scan_from(
            &engine,
            std::time::Instant::now() + std::time::Duration::from_secs(60),
        );
        assert_eq!(engine.snapshot().watch.band.map(|b| b.id), Some("ssb_40"));
    }

    #[test]
    fn the_scan_command_is_spelt_as_its_docs_say() {
        let c: Command = serde_json::from_str(r#"{"command":"scan","on":true}"#).unwrap();
        assert_eq!(c, Command::Scan { on: true });
    }

    #[test]
    fn a_listener_already_on_the_band_stays_where_it_is() {
        let (engine, _) = on_hf();
        engine.lock().listen.tuning = Some(crate::state::listen::ListenTuning {
            mode: crate::signal::listen::ListenMode::Sam,
            hz: 7_305_000,
            bandwidth_hz: 6_000.0,
            deemphasis: crate::signal::listen::Deemphasis::Us50,
        });
        assert!(matches!(
            engine.apply(watch(Some("sw_41"))),
            Reply::Applied { .. }
        ));
        let m = engine.snapshot();
        let t = m.listen.tuning.unwrap();
        assert_eq!(
            (t.hz, t.mode),
            (7_305_000, crate::signal::listen::ListenMode::Sam)
        );
        assert!(!m.watch.land);
    }

    #[test]
    fn a_radio_that_cannot_reach_the_band_refuses_and_says_why() {
        let (engine, bench) = on_hf();
        std::sync::Arc::make_mut(&mut engine.lock().caps).freq_min_hz = 24_000_000;
        let Reply::Refused { reason } = engine.apply(watch(Some("sw_41"))) else {
            panic!("applied")
        };
        assert!(
            reason.contains("41 m") && reason.contains("does not tune"),
            "{reason}"
        );
        assert!(bench.tuned.lock().unwrap().is_empty());
        assert!(engine.snapshot().watch.band.is_none());
    }

    fn on_31m() -> super::super::Engine {
        let (engine, _) = engine_on(Bench::new());
        {
            let mut m = engine.lock();
            m.radio.frequency = 9_980_000;
            m.radio.config_sample_rate = 192_000.0;
        }
        engine
    }

    /// The floor command answers with the band its bins cover and the depth
    /// ten minutes reach, computed from the tuning.
    #[test]
    fn the_floor_command_says_its_span_and_depth() {
        let engine = on_31m();
        let c: Command = serde_json::from_str(
            r#"{"command":"floor","bin_hz":1.0,"zoom":{"from_hz":9975000,"to_hz":9977000}}"#,
        )
        .unwrap();
        let Reply::Applied { detail } = engine.apply(c) else {
            panic!("refused");
        };
        assert!(
            detail.starts_with("1 Hz bins over 153.6 kHz; ±0.17 dB deep after 10 minutes"),
            "{detail}"
        );
        assert!(detail.contains("zoom 9 975 000–9 977 000 Hz"), "{detail}");
        let m = engine.snapshot();
        assert_eq!(m.floor.setting.bin_hz, 1.0);
        assert_eq!(
            m.floor.setting.zoom,
            Some(crate::signal::floor::ZoomSpan {
                from_hz: 9_975_000,
                to_hz: 9_977_000
            })
        );
        // A width the rate cannot give is refused with the limit, and
        // changes nothing.
        let Reply::Refused { reason } =
            engine.apply(serde_json::from_str(r#"{"command":"floor","bin_hz":0.1}"#).unwrap())
        else {
            panic!("0.1 Hz applied");
        };
        assert!(reason.contains("0.25 Hz"), "{reason}");
        assert_eq!(engine.snapshot().floor.setting.bin_hz, 1.0);
    }

    #[test]
    fn a_zoom_outside_the_band_is_refused() {
        let engine = on_31m();
        let Reply::Refused { reason } = engine.apply(
            serde_json::from_str(
                r#"{"command":"floor","bin_hz":1.0,"zoom":{"from_hz":10070000,"to_hz":10071000}}"#,
            )
            .unwrap(),
        ) else {
            panic!("a zoom outside the band applied");
        };
        assert!(reason.contains("outside the band examined"), "{reason}");
        assert!(engine.snapshot().floor.setting.zoom.is_none());
    }

    #[test]
    fn a_zoom_wider_than_8192_bins_is_refused() {
        let engine = on_31m();
        let Reply::Refused { reason } = engine.apply(
            serde_json::from_str(
                r#"{"command":"floor","bin_hz":1.0,"zoom":{"from_hz":9960000,"to_hz":9970000}}"#,
            )
            .unwrap(),
        ) else {
            panic!("10 001 bins applied");
        };
        assert!(reason.contains("at most 8 192"), "{reason}");
    }

    #[test]
    fn floor_reset_restarts_the_exposure() {
        let engine = on_31m();
        let c: Command = serde_json::from_str(r#"{"command":"floor_reset"}"#).unwrap();
        assert_eq!(c, Command::FloorReset);
        let before = engine.snapshot().floor.reset_generation;
        let reply = engine.apply(c);
        assert!(matches!(reply, Reply::Applied { .. }), "{reply:?}");
        assert_eq!(engine.snapshot().floor.reset_generation, before + 1);
    }

    #[test]
    fn a_stage_the_radio_does_not_have_is_refused_by_name() {
        let m = SdrMetrics::fixture();
        let why = plan(
            &m,
            &Command::Gain {
                stage: "IFGR".into(),
                db: 20.0,
            },
        )
        .unwrap_err();
        assert!(why.contains("IFGR"), "{why}");
        for stage in m.caps.gain.stages() {
            assert!(why.contains(&stage.name), "the stages it has: {why}");
        }
    }

    #[test]
    fn gains_for_the_wrong_number_of_stages_are_refused() {
        let m = SdrMetrics::fixture();
        let why = plan(&m, &Command::Gains { values: vec![8.0] }).unwrap_err();
        assert!(why.contains('2'), "how many it has: {why}");
    }

    #[test]
    fn a_frequency_outside_the_range_is_refused_with_the_range() {
        let m = SdrMetrics::fixture();
        let why = plan(&m, &Command::Tune { hz: 1 }).unwrap_err();
        assert!(why.contains(&m.caps.bands_text()), "{why}");
    }

    #[test]
    fn a_sample_rate_outside_the_range_is_refused_with_the_range() {
        let m = SdrMetrics::fixture();
        let why = plan(&m, &Command::SampleRate { hz: 1.0 }).unwrap_err();
        assert!(why.contains("MHz"), "{why}");
    }

    #[test]
    fn a_boost_on_a_radio_without_one_is_refused() {
        let mut m = SdrMetrics::fixture();
        Arc::make_mut(&mut m.caps).gain = crate::hardware::GainModel::new(
            vec![crate::hardware::StageSpec::ranged("TUNER", 0.0, 40.0, 1.0)],
            "TUNER",
            "TUN",
        );
        assert!(!m.caps.gain.has_boost());
        assert!(plan(&m, &Command::Boost { on: true }).is_err());
    }

    #[test]
    fn set_mode_is_always_applied() {
        let (engine, _) = engine_on(Bench::new());
        let reply = engine.apply(Command::SetMode {
            section: crate::signal::net::SECTION.into(),
            view: "net_survey".into(),
        });
        assert!(matches!(reply, Reply::Applied { .. }), "{reply:?}");
        let m = engine.snapshot();
        assert!(m.mode.feeds.net && m.mode.net.survey);
    }

    /// Two masters, the person at the keys and a script: the last command
    /// wins, both are answered, and the state holds what the radio was last
    /// told.
    #[test]
    fn the_last_of_two_commands_wins_and_both_are_answered() {
        let (engine, device) = engine_on(Bench::new());
        let first = engine.apply(Command::Tune { hz: 100_000_000 });
        let second = engine.apply(Command::Tune { hz: 200_000_000 });
        assert!(matches!(first, Reply::Applied { .. }), "{first:?}");
        assert!(matches!(second, Reply::Applied { .. }), "{second:?}");
        assert_eq!(engine.snapshot().radio.frequency, 200_000_000);
        assert_eq!(
            *device.tuned.lock().unwrap(),
            vec![100_000_000, 200_000_000]
        );
    }

    /// The radio refusing is an answer with its reason, and the state keeps
    /// describing the radio as it is, not as it was asked to be.
    #[test]
    fn a_refusal_by_the_radio_changes_nothing_and_says_why() {
        let (engine, _) = engine_on(Bench {
            refuse_gain: true,
            ..Bench::new()
        });
        let before = engine.snapshot().radio.gains.clone();
        let stage = engine.snapshot().caps.gain.stages()[0].name.clone();
        let reply = engine.apply(Command::Gain { stage, db: 16.0 });
        match reply {
            Reply::Refused { reason } => assert!(reason.contains("the radio said no"), "{reason}"),
            other => panic!("applied: {other:?}"),
        }
        assert_eq!(engine.snapshot().radio.gains, before);
    }

    /// A gain set from anywhere takes the RF bench off autotrack, as a key
    /// always has: the operator, not the tracker, now owns the chain.
    #[test]
    fn a_gain_applied_lands_in_the_state_and_stops_autotrack() {
        let (engine, _) = engine_on(Bench::new());
        engine.with_state(|m| m.lab.rf_autotrack = true);
        let stage = engine.snapshot().caps.gain.stages()[1].clone();
        let reply = engine.apply(Command::Gain {
            stage: stage.name.clone(),
            db: stage.max_db,
        });
        assert!(matches!(reply, Reply::Applied { .. }), "{reply:?}");
        let m = engine.snapshot();
        assert_eq!(m.radio.stage_gain(1), stage.max_db);
        assert!(!m.lab.rf_autotrack);
    }

    /// Every command is announced to every client, whoever sent it: the
    /// person at the keys sees what a script did, and the other way round.
    #[test]
    fn a_command_is_announced_to_every_subscriber() {
        let (engine, _) = engine_on(Bench::new());
        let watching = engine.subscribe(8);
        let reply = engine.apply(Command::Tune { hz: 100_000_000 });
        let got = watching.try_next().expect("announced");
        assert_eq!(
            got.event,
            crate::engine::events::Event::Applied {
                command: Command::Tune { hz: 100_000_000 },
                reply,
            }
        );
    }

    fn with_an_option(m: &mut SdrMetrics) {
        m.device_options = Arc::new(vec![crate::hardware::DeviceOption {
            id: "bias".into(),
            label: "Bias tee".into(),
            choices: vec!["Off".into(), "On".into()],
            selected_choice: "Off".into(),
            integer_range: None,
        }]);
    }

    /// An option the radio does not offer, or a choice it does not list, is
    /// refused with what it does offer.
    #[test]
    fn a_device_option_the_radio_does_not_offer_is_refused_with_what_it_does() {
        let mut m = SdrMetrics::fixture();
        with_an_option(&mut m);
        let why = plan(
            &m,
            &Command::DeviceOption {
                id: "lna_boost".into(),
                choice: "On".into(),
            },
        )
        .unwrap_err();
        assert!(why.contains("lna_boost") && why.contains("bias"), "{why}");
        let why = plan(
            &m,
            &Command::DeviceOption {
                id: "bias".into(),
                choice: "Maybe".into(),
            },
        )
        .unwrap_err();
        assert!(why.contains("Off") && why.contains("On"), "{why}");
        assert!(plan(
            &m,
            &Command::DeviceOption {
                id: "bias".into(),
                choice: "On".into()
            }
        )
        .is_ok());
    }

    /// An option set through the engine leaves the options as the radio
    /// reports them afterwards.
    #[test]
    fn a_device_option_applied_is_the_radios_word_afterwards() {
        let (engine, device) = engine_on(Bench::new());
        engine.with_state(with_an_option);
        let reply = engine.apply(Command::DeviceOption {
            id: "bias".into(),
            choice: "On".into(),
        });
        assert!(matches!(reply, Reply::Applied { .. }), "{reply:?}");
        assert_eq!(
            *device.options_set.lock().unwrap(),
            vec![("bias".to_string(), "On".to_string())]
        );
        assert_eq!(engine.snapshot().device_options[0].selected_choice, "On");
    }

    #[test]
    fn streaming_and_the_dc_block_land_in_the_state() {
        let (engine, _) = engine_on(Bench::new());
        engine.apply(Command::Stream { on: true });
        engine.apply(Command::DcBlock { on: true });
        let m = engine.snapshot();
        assert!(m.radio.rx_enabled && m.iq.cal.dc_block_on);
        engine.apply(Command::Stream { on: false });
        assert!(!engine.snapshot().radio.rx_enabled);
    }
}
