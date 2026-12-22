// SPDX-License-Identifier: GPL-3.0-or-later
// Copyright (C) 2026 MusiThang <viktor.laszlo92@protonmail.com>

//! Wi-Fi, as its views show it: the survey of channels 1 to 13 and which is
//! least busy, the frames heard on the channel the radio sits on, and that
//! channel's airtime (its share, who spent it, and the rhythm of the gaps),
//! and the path from one router to the antenna.
//!
//! What a frame said is worded here, once: the Frames list draws these words
//! and the API serves them. A frame of another channel is only its start,
//! because nothing it said was read; a reading the screen cannot state, the
//! record leaves out.

use std::time::Instant;

use serde::Serialize;

use super::net::Sigma;
use super::{Clock, Group, Reading};
use crate::engine::testimony::{FeedSpan, Staleness, Testimony};
use crate::signal::wifi::dsss::path::{tone_hz, TONES};
use crate::signal::wifi::format::{Format, Heard};
use crate::signal::wifi::hesig::{HeKind, HePpdu};
use crate::state::paths::{
    PathNetwork, Picture, PAIRS_MIN, PICTURE_MIN, PICTURE_S, SILENT_S, WINDOW_S,
};
use crate::state::{Family, LeastBusy, RowKind, SdrMetrics, WifiRow, READING_COLUMNS};

/// The channels the survey visits.
const CHANNELS: std::ops::RangeInclusive<u8> = 1..=13;

/// A share of the time, by family.
#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct FamilyShare {
    pub family: &'static str,
    /// From 0 to 1.
    pub share: f64,
}

fn by_family(airtime: &[f64; 7]) -> Vec<FamilyShare> {
    Family::ALL
        .iter()
        .zip(airtime)
        .map(|(f, &share)| FamilyShare {
            family: f.label(),
            share,
        })
        .collect()
}

/// One channel of the survey.
#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct Channel {
    pub channel: u8,
    pub busy: Reading<Busy>,
    /// The share of its time its frames stated, by family, over its visits.
    pub airtime: Vec<FamilyShare>,
}

/// A channel's busy share over its visits.
#[derive(Clone, Copy, Debug, PartialEq, Serialize)]
pub struct Busy {
    /// The mean share, from 0 to 1.
    pub mean: f64,
    /// The standard error of the mean, once there are enough visits.
    pub sigma: Option<f64>,
    pub visits: usize,
    pub seconds: f64,
}

/// Which channel is least busy, or why none can be named yet.
#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct Verdict {
    /// `first_pass`, `no_spread_yet`, `alone`, `few` or `not_apart`.
    pub status: &'static str,
    /// The quietest channel and those within 2 sigma of it.
    pub channels: Vec<u8>,
    /// Channels visited so far, on the first pass.
    pub visited: Option<usize>,
    /// Passes more that would settle it, where that can be said.
    pub passes: Option<usize>,
}

/// The survey, for its route.
#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct Survey {
    /// Why Wi-Fi's receiver does not run, when it does not.
    pub refused: Option<String>,
    pub channels: Vec<Channel>,
    pub least_busy: Verdict,
}

/// The survey as it stands.
pub fn survey(m: &SdrMetrics, clock: Clock) -> Group<Survey> {
    let s = &m.net.wifi.survey;
    let channels = CHANNELS
        .map(|ch| Channel {
            channel: ch,
            busy: Reading::of(
                s.busy(ch).map(|b| Busy {
                    mean: b.mean,
                    sigma: b.sigma,
                    visits: b.visits,
                    seconds: b.seconds,
                }),
                || "not visited yet".to_string(),
            ),
            airtime: by_family(&s.airtime(ch)),
        })
        .collect();
    let least_busy = match s.least_busy() {
        LeastBusy::FirstPass { visited } => Verdict {
            status: "first_pass",
            channels: vec![],
            visited: Some(visited),
            passes: None,
        },
        LeastBusy::NoSpreadYet { passes } => Verdict {
            status: "no_spread_yet",
            channels: vec![],
            visited: None,
            passes: Some(passes),
        },
        LeastBusy::Alone(ch) => Verdict {
            status: "alone",
            channels: vec![ch],
            visited: None,
            passes: None,
        },
        LeastBusy::Few(chs) => Verdict {
            status: "few",
            channels: chs,
            visited: None,
            passes: None,
        },
        LeastBusy::NotApart { passes } => Verdict {
            status: "not_apart",
            channels: vec![],
            visited: None,
            passes,
        },
    };
    Group {
        testimony: testimony(m, clock),
        readings: Survey {
            refused: m.net.wifi.refused.clone(),
            channels,
            least_busy,
        },
    }
}

/// What a frame's signalling said, worded as the Frames list words it.
#[derive(Clone, Debug, Default, PartialEq, Serialize)]
pub struct Said {
    /// Its format (`HT`, `HE SU`, `11b long`), or for another channel's
    /// frame, how far off it is and what kind (`+5 MHz · OFDM`).
    pub format: String,
    /// `54 Mb/s`, `MCS 7`, where it was read.
    pub rate: Option<String>,
    /// Its length in octets, where it was read.
    pub length_bytes: Option<u32>,
    /// HE and later: the BSS colour and the direction.
    pub network: Option<String>,
}

/// A format's name, as its signalling said it.
pub fn format_name(heard: &Heard) -> &'static str {
    match heard.format {
        None => "unreadable",
        Some(Format::NonHt) => "non-HT",
        Some(Format::HtMixed(_)) => "HT",
        Some(Format::Greenfield(Ok(_))) => "HT GF",
        Some(Format::Greenfield(Err(_))) => "unreadable",
        Some(Format::Vht(_)) => "VHT",
        Some(Format::He { sig_a: Ok(a), .. }) => match a.ppdu {
            HePpdu::Su => "HE SU",
            HePpdu::ErSu => "HE ER SU",
            HePpdu::Mu => "HE MU",
            HePpdu::Tb => "HE TB",
        },
        Some(Format::He { kind, .. }) => match kind {
            HeKind::SuOrTb => "HE",
            HeKind::Mu => "HE MU",
            HeKind::ErSu => "HE ER SU",
        },
        Some(Format::USig { sig: Ok(u), .. }) if u.version == 0 => "EHT",
        Some(Format::USig { sig: Ok(_), .. }) => "after EHT",
        Some(Format::USig { sig: Err(_), .. }) => "unreadable",
    }
}

/// What a row's signalling said: its format, its rate, its length and, for
/// HE and later, its network.
pub fn said(kind: &RowKind) -> Said {
    let preamble = |p| match p {
        crate::signal::wifi::dsss::header::Preamble::Long => "long",
        crate::signal::wifi::dsss::header::Preamble::Short => "short",
    };
    let dsss = |header: &Result<crate::signal::wifi::dsss::header::Header, _>| match header {
        Ok(h) => (Some(format!("{} Mb/s", h.rate.mbps())), Some(h.octets())),
        Err(_) => (None, None),
    };
    let network = |bss: &crate::signal::wifi::hesig::Bss| {
        format!(
            "colour {} {}",
            bss.colour,
            if bss.uplink { "\u{2191}" } else { "\u{2193}" }
        )
    };
    match kind {
        RowKind::Ofdm(heard) => {
            let (rate, length_bytes) = match (heard.format, heard.lsig) {
                (Some(Format::NonHt), Some(Ok(l))) => (
                    Some(format!("{} Mb/s", l.rate.mbps())),
                    Some(u32::from(l.length)),
                ),
                (Some(Format::HtMixed(Ok(h)) | Format::Greenfield(Ok(h))), _) => {
                    (Some(format!("MCS {}", h.mcs)), Some(u32::from(h.length)))
                }
                _ => (None, None),
            };
            let network = match heard.format {
                Some(Format::He { sig_a: Ok(a), .. }) => Some(network(&a.bss)),
                Some(Format::USig { sig: Ok(u), .. }) => Some(network(&u.bss)),
                _ => None,
            };
            Said {
                format: format_name(heard).to_string(),
                rate,
                length_bytes,
                network,
            }
        }
        RowKind::Dsss {
            preamble: p,
            header,
        } => {
            let (rate, length_bytes) = dsss(header);
            Said {
                format: format!("11b {}", preamble(*p)),
                rate,
                length_bytes,
                network: None,
            }
        }
        RowKind::OtherOfdm { shift_mhz } => Said {
            format: format!("{shift_mhz:+} MHz \u{b7} OFDM"),
            ..Said::default()
        },
        RowKind::OtherDsss {
            shift_mhz, header, ..
        } => {
            let (rate, length_bytes) = dsss(header);
            Said {
                format: format!("{shift_mhz:+} MHz \u{b7} 11b"),
                rate,
                length_bytes,
                network: None,
            }
        }
    }
}

/// The frames heard on the radio's centre, newest first. The survey's visits
/// to other channels leave their frames in the ring too; they are those
/// channels' lists, not this one's.
pub fn shown(m: &SdrMetrics) -> Vec<&WifiRow> {
    let centre = m.radio.frequency as f64;
    m.net
        .wifi
        .rows
        .iter()
        .rev()
        .filter(|r| (r.carrier_hz - centre).abs() < 1.0)
        .collect()
}

/// One frame.
#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct Frame {
    /// Its place in the session's arrivals, from 1.
    pub seq: u64,
    /// The stream's clock it was heard on, and the run of it: starts compare
    /// only within one run of one clock.
    pub epoch: u64,
    pub run: u64,
    /// The stream pair its first sample arrived at.
    pub start: u64,
    pub age_s: u64,
    /// The centre of the channel it was sent on: ours, or another's.
    pub centre_hz: f64,
    /// Its family, for a frame of this channel; another channel's is none.
    pub family: Option<&'static str>,
    pub said: Said,
    /// The airtime it stated, where it was read.
    pub airtime_us: Option<u32>,
    /// From the end of the frame before it, where that is known.
    pub gap_us: Option<f64>,
    /// Its carrier against its channel's centre, corrected for our
    /// oscillator as on screen.
    pub offset_khz: Option<Sigma>,
    pub snr_db: Option<f64>,
}

/// The frames, for their route.
#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct Frames {
    pub channel: Option<u8>,
    pub refused: Option<String>,
    /// Frames heard this session, including those the list let go.
    pub heard_session: u64,
    /// Newest first; `since` leaves out those numbered up to it.
    pub frames: Vec<Frame>,
}

/// The frames on the radio's centre, numbered past `since`.
pub fn frames(m: &SdrMetrics, clock: Clock, since: Option<u64>) -> Group<Frames> {
    let now = Instant::now();
    let frames = shown(m)
        .into_iter()
        .filter(|r| since.is_none_or(|s| r.seq > s))
        .map(|r| Frame {
            seq: r.seq,
            epoch: r.epoch,
            run: r.run,
            start: r.start,
            age_s: now.saturating_duration_since(r.when).as_secs(),
            centre_hz: r.centre_hz(),
            family: r.family().map(Family::label),
            said: said(&r.kind),
            airtime_us: r.airtime_us,
            gap_us: r.gap_us,
            offset_khz: Sigma::of(
                r.offset_hz
                    .map(|o| m.radio.transmitter_offset(o, r.centre_hz(), now).khz),
            ),
            snr_db: r.snr_db,
        })
        .collect();
    Group {
        testimony: testimony(m, clock),
        readings: Frames {
            channel: m.net.wifi.channel,
            refused: m.net.wifi.refused.clone(),
            heard_session: m.net.wifi.rows_heard,
            frames,
        },
    }
}

/// The locked channel's share of the time over the last whole seconds.
#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct Share {
    /// The frames' share of the time, mean and standard error.
    pub frames: AirReading,
    /// The energy's busy share.
    pub busy: AirReading,
    pub airtime: Vec<FamilyShare>,
    pub columns: usize,
    pub heard_s: f64,
    pub span_s: f64,
}

#[derive(Clone, Copy, Debug, PartialEq, Serialize)]
pub struct AirReading {
    pub mean: f64,
    pub sigma: Option<f64>,
}

/// Who spent the channel's airtime, by sender and rate.
#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct Spent {
    /// The spender and its rate, as the ledger names them.
    pub who: String,
    pub frames: usize,
    /// Frames that stated their length.
    pub stated: usize,
    pub air_us: f64,
    /// The share of the heard time.
    pub share: f64,
    pub per_s: f64,
    pub mean_us: Option<f64>,
}

/// The gaps between frames, binned, as the rhythm strip draws them.
#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct RhythmView {
    pub bins: Vec<u32>,
    pub under: u32,
    pub past: u32,
    pub corrected: u32,
    pub unplaced: u32,
}

/// The airtime views, for their route.
#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct Airtime {
    /// The channel the radio is locked on, when it is.
    pub channel: Option<u8>,
    pub share: Reading<Share>,
    pub ledger: Reading<Vec<Spent>>,
    pub rhythm: Reading<RhythmView>,
}

/// The channel the radio is locked on, when it is.
pub fn locked(m: &SdrMetrics) -> Option<u8> {
    (m.net.mode == crate::state::NetMode::Lock)
        .then(|| crate::signal::net::band::wifi_channel(m.radio.frequency))
        .flatten()
}

/// The locked channel's airtime: its share, its ledger, its rhythm.
pub fn airtime(m: &SdrMetrics, clock: Clock) -> Group<Airtime> {
    let ch = locked(m);
    let centre = m.radio.frequency as f64;
    let not_locked = || "not locked on a Wi-Fi channel".to_string();
    let share = match ch {
        None => Reading::Absent(not_locked()),
        Some(ch) => Reading::of(
            m.net
                .wifi
                .survey
                .share(ch, Instant::now(), READING_COLUMNS)
                .map(|r| Share {
                    frames: AirReading {
                        mean: r.frames.mean,
                        sigma: r.frames.sigma,
                    },
                    busy: AirReading {
                        mean: r.busy.mean,
                        sigma: r.busy.sigma,
                    },
                    airtime: by_family(&r.airtime),
                    columns: r.columns,
                    heard_s: r.heard_s,
                    span_s: r.span_s,
                }),
            || format!("no whole second heard yet in the last {READING_COLUMNS}"),
        ),
    };
    let ledger = match ch {
        None => Reading::Absent(not_locked()),
        Some(_) => Reading::of(
            m.net.wifi.ledger(centre).map(|l| {
                l.folded()
                    .iter()
                    .map(|row| Spent {
                        who: row.label(),
                        frames: row.frames,
                        stated: row.stated,
                        air_us: row.air_us,
                        share: l.share(row),
                        per_s: l.per_s(row),
                        mean_us: row.mean_us(),
                    })
                    .collect()
            }),
            || "no frame heard here yet".to_string(),
        ),
    };
    let rhythm = match ch {
        None => Reading::Absent(not_locked()),
        Some(_) => Reading::of(
            m.net.wifi.rhythm(centre).map(|r| RhythmView {
                bins: r.bins.to_vec(),
                under: r.under,
                past: r.past,
                corrected: r.corrected,
                unplaced: r.unplaced,
            }),
            || "no frame heard here yet".to_string(),
        ),
    };
    Group {
        testimony: testimony(m, clock),
        readings: Airtime {
            channel: ch,
            share,
            ledger,
            rhythm,
        },
    }
}

/// A network heard to beacon in 802.11b.
#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct Router {
    /// Its name as the address mode shows it; none for one that hides it.
    pub name: Option<String>,
    /// Its BSSID as the address mode shows it: what the `path_router`
    /// command takes.
    pub address: String,
    /// The one whose path is followed.
    pub followed: bool,
    /// How often it says it sends a beacon.
    pub interval_ms: Option<f64>,
    /// Its beacons read over the last 5 s, and how many were due.
    pub beacons: u16,
    pub due: Option<f64>,
    /// Since the last one read: it may be gone, or too weak to read.
    pub silent_s: f64,
}

/// How much the path is changing now.
#[derive(Clone, Copy, Debug, PartialEq, Serialize)]
pub struct Changing {
    /// Each beacon against the one 0.3 s before it, in units of what noise
    /// alone gives: about 1 for a path that stays. The median over the last
    /// `window_s`.
    pub over_noise: f64,
    /// `over_noise` is over 1.35. No room that stayed was, and every one
    /// somebody walked in, in the takes that was judged on.
    pub changing: bool,
    pub window_s: f64,
}

/// How far the path is from the picture that was kept.
#[derive(Clone, Copy, Debug, PartialEq, Serialize)]
pub struct FromPicture {
    pub kept_s_ago: u64,
    /// The beacons the picture is the mean of.
    pub beacons: usize,
    /// The difference's power as a share of the picture's, in dB, over the
    /// last second, and what noise alone would give.
    pub change_db: f64,
    pub noise_db: f64,
}

/// The response at one tone.
#[derive(Clone, Copy, Debug, PartialEq, Serialize)]
pub struct Tone {
    /// From the channel's centre.
    pub offset_mhz: f64,
    /// Against the tones' mean.
    pub db: f64,
    pub sigma_db: f64,
}

/// One second of the path.
#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct PathSecond {
    /// Whole seconds since the network was followed.
    pub at_s: u64,
    pub beacons: u16,
    /// The feed lost samples in it.
    pub gap: bool,
    pub over_noise: Option<f64>,
    /// `over_noise` is over 1.35; none where there is no figure.
    pub changing: Option<bool>,
    /// One beacon's tones over the noise on them.
    pub tone_snr_db: Option<f64>,
    pub change_db: Option<f64>,
    pub noise_db: Option<f64>,
    /// How much stronger or weaker than in the picture, at each of
    /// `tones_mhz`; none in a second with no beacon or before the picture.
    pub difference_db: Option<Vec<Option<f64>>>,
}

/// The path from one router, for its route.
#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct Paths {
    /// The channel the radio is locked on, when it is.
    pub channel: Option<u8>,
    /// In the order they were first heard.
    pub networks: Vec<Router>,
    pub changing: Reading<Changing>,
    pub picture: Reading<FromPicture>,
    /// Over the last second: the whole way from the router to the antenna,
    /// both radios' filters in it.
    pub response: Reading<Vec<Tone>>,
    /// Where the tones of `difference_db` lie, from the channel's centre.
    pub tones_mhz: Vec<f64>,
    /// Oldest first, at most five minutes; `since` leaves out those up to
    /// it.
    pub seconds: Vec<PathSecond>,
}

/// Why there is no path to show, as a whole.
#[derive(Clone, Debug, PartialEq)]
pub enum NoPath {
    /// Not on one channel.
    NotLocked,
    /// The receiver does not run, and says why.
    NotRunning(String),
    /// Too soon to say.
    Listening,
    /// Nobody here beacons in 802.11b.
    NoBeacon,
    /// The followed network fell silent, this many seconds ago.
    Silent(f64),
}

impl NoPath {
    pub fn why(&self) -> String {
        match self {
            NoPath::NotLocked => "not locked on a Wi-Fi channel".to_string(),
            NoPath::NotRunning(why) => why.clone(),
            NoPath::Listening => "listening for 802.11b beacons".to_string(),
            NoPath::NoBeacon => format!(
                "no 802.11b beacon read in {SILENT_S:.0} s; a router that beacons in OFDM is not read yet"
            ),
            NoPath::Silent(s) => {
                format!("no beacon of this router read for {s:.0} s: gone, or too weak to read")
            },
        }
    }
}

/// Why there is no path at all, when there is none.
pub fn no_path(m: &SdrMetrics) -> Option<NoPath> {
    let p = &m.net.wifi.paths;
    if locked(m).is_none() {
        return Some(NoPath::NotLocked);
    }
    if let Some(why) = &m.net.wifi.refused {
        return Some(NoPath::NotRunning(why.clone()));
    }
    match p.network() {
        Some(n) if n.silent_s >= SILENT_S => Some(NoPath::Silent(n.silent_s)),
        Some(_) => None,
        None if p.networks.is_empty() && p.listened_s >= SILENT_S => Some(NoPath::NoBeacon),
        None => Some(NoPath::Listening),
    }
}

/// Why the followed path has no figure for how much it changes now.
pub fn no_figure(p: &crate::state::paths::Paths) -> String {
    let window = WINDOW_S as usize;
    if p.seconds.len() < window {
        return format!("measuring: a figure needs {PAIRS_MIN} pairs of beacons");
    }
    let last = || p.seconds.iter().rev().take(window);
    if last().all(|s| s.tone_snr_db.is_none()) && last().any(|s| s.beacons > 0) {
        return "its beacons were read, but none gave a path".to_string();
    }
    let beacons = p.network().map_or(0, |n| n.beacons);
    if usize::from(beacons) > PAIRS_MIN && last().any(|s| s.gap) {
        return "the feed lost samples between its beacons".to_string();
    }
    match p.network().and_then(|n| n.due()) {
        Some(due) => format!("{beacons} beacons read of {due:.0} due in the last {window} s"),
        None => format!("{beacons} beacons read in the last {window} s"),
    }
}

/// Two decimals of a figure kept as `f32`, which is all it is good for.
fn centi(v: f32) -> f64 {
    (f64::from(v) * 100.0).round() / 100.0
}

/// The path from the router followed, its seconds past `since`.
pub fn paths(m: &SdrMetrics, clock: Clock, since: Option<u64>) -> Group<Paths> {
    let p = &m.net.wifi.paths;
    let none = no_path(m);
    // A reading of the path, or why there is no path, or why not this one.
    fn or<T>(none: &Option<NoPath>, value: Option<T>, why: impl FnOnce() -> String) -> Reading<T> {
        match none {
            Some(none) => Reading::Absent(none.why()),
            None => Reading::of(value, why),
        }
    }
    let last = p.seconds.back();
    let picture = match p.picture {
        Some(Picture::Kept { at, beacons }) => last.and_then(|s| {
            let since = s.since.as_ref()?;
            Some(FromPicture {
                kept_s_ago: (s.at + 1).saturating_sub(at),
                beacons,
                change_db: since.change_db,
                noise_db: since.noise_db,
            })
        }),
        _ => None,
    };
    let offsets: Vec<f64> = (0..TONES).map(|i| tone_hz(i) / 1e6).collect();
    let response = p.levels.map(|levels| {
        let tones = offsets.iter().zip(levels);
        tones
            .filter_map(|(&offset_mhz, l)| {
                let (db, sigma) = l?;
                Some(Tone {
                    offset_mhz,
                    db: centi(db),
                    sigma_db: centi(sigma),
                })
            })
            .collect()
    });
    Group {
        testimony: testimony(m, clock),
        readings: Paths {
            channel: locked(m),
            networks: p
                .networks
                .iter()
                .map(|n| Router {
                    name: router_name(m, n),
                    address: m.net.show_address(n.bssid, false, None),
                    followed: Some(n.bssid) == p.chosen,
                    interval_ms: (n.interval_tu > 0).then(|| f64::from(n.interval_tu) * 1.024),
                    beacons: n.beacons,
                    due: n.due(),
                    silent_s: n.silent_s,
                })
                .collect(),
            changing: or(
                &none,
                last.and_then(|s| s.over_noise.zip(s.changing()))
                    .map(|(over_noise, changing)| Changing {
                        over_noise,
                        changing,
                        window_s: WINDOW_S,
                    }),
                || no_figure(p),
            ),
            picture: or(&none, picture, || match p.picture {
                Some(Picture::Kept { .. }) => "no beacon in the last second".to_string(),
                Some(Picture::Taking { seconds, beacons }) => format!(
                    "keeping a picture: {seconds} s of {PICTURE_S}, {beacons} beacons of at least \
                     {PICTURE_MIN}"
                ),
                None => "no picture kept yet".to_string(),
            }),
            response: or(&none, response, || {
                "no beacon in the last second".to_string()
            }),
            tones_mhz: offsets,
            seconds: p
                .seconds
                .iter()
                .filter(|s| since.is_none_or(|n| s.at > n))
                .map(|s| PathSecond {
                    at_s: s.at,
                    beacons: s.beacons,
                    gap: s.gap,
                    over_noise: s.over_noise,
                    changing: s.changing(),
                    tone_snr_db: s.tone_snr_db,
                    change_db: s.since.as_ref().map(|c| c.change_db),
                    noise_db: s.since.as_ref().map(|c| c.noise_db),
                    difference_db: s
                        .since
                        .as_ref()
                        .map(|c| c.tones.iter().map(|t| t.map(|(db, _)| centi(db))).collect()),
                })
                .collect(),
        },
    }
}

/// A network's name as the address mode shows it; none for a hidden one.
fn router_name(m: &SdrMetrics, n: &PathNetwork) -> Option<String> {
    let ssid = n.ssid.as_deref()?;
    Some(m.net.show_name(&String::from_utf8_lossy(ssid)))
}

/// What a router is called in words: its name, or its address where it
/// hides it.
pub fn router_words(m: &SdrMetrics, n: &PathNetwork) -> String {
    router_name(m, n).unwrap_or_else(|| m.net.show_address(n.bssid, false, None))
}

fn testimony(m: &SdrMetrics, clock: Clock) -> Testimony {
    Testimony::resolve(
        m,
        Staleness::NotStreaming,
        Some(FeedSpan::Session),
        m.net.health.last_block.map(|t| clock.unix_ms_of(t)),
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    fn clock() -> Clock {
        Clock {
            now: Instant::now(),
            unix_ms: 1_788_632_561_000,
        }
    }

    /// Before any visit, every channel says it was not visited, and the
    /// verdict says the first pass is still running.
    #[test]
    fn an_unvisited_survey_says_so() {
        let g = survey(&SdrMetrics::fixture(), clock());
        assert_eq!(g.readings.channels.len(), 13);
        assert!(g
            .readings
            .channels
            .iter()
            .all(|c| c.busy.absent() == Some("not visited yet")));
        assert_eq!(g.readings.least_busy.status, "first_pass");
    }

    /// Off a Wi-Fi channel, the airtime views say why they have nothing.
    #[test]
    fn airtime_off_a_channel_says_why() {
        let g = airtime(&SdrMetrics::fixture(), clock());
        assert_eq!(g.readings.channel, None);
        assert_eq!(
            g.readings.share.absent(),
            Some("not locked on a Wi-Fi channel")
        );
        assert!(frames(&SdrMetrics::fixture(), clock(), None)
            .readings
            .frames
            .is_empty());
    }

    /// The Paths view on channel 11, `p` what its worker left.
    fn on_paths(p: crate::state::paths::Paths) -> SdrMetrics {
        let mut m = SdrMetrics::fixture().streaming();
        m.show_view("wifi_room", "wifi_paths");
        m.net.mode = crate::state::NetMode::Lock;
        m.radio.frequency = 2_462_000_000;
        m.net.wifi.channel = Some(11);
        for n in &p.networks {
            m.net.address_book.number(n.bssid);
        }
        m.net.wifi.paths = p;
        m
    }

    fn followed(seconds: u64) -> SdrMetrics {
        on_paths(crate::signal::net::paths::sample(
            seconds,
            |_| 0.3,
            |_| true,
        ))
    }

    #[test]
    fn a_followed_path_has_every_reading() {
        let g = paths(&followed(20), clock(), None).readings;
        assert_eq!(g.channel, Some(11));
        let now = g.changing.value().expect("a figure").over_noise;
        assert!((0.8..1.3).contains(&now), "{now}");
        let from = g.picture.value().expect("a picture");
        assert_eq!(from.kept_s_ago, 15);
        assert!((from.change_db - from.noise_db).abs() < 3.0, "{from:?}");
        assert_eq!(g.response.value().map(Vec::len), Some(42));
        assert_eq!(g.seconds.len(), 20);
        assert_eq!(g.seconds[4].difference_db, None, "the picture's own");
        assert_eq!(g.seconds[5].difference_db.as_ref().map(Vec::len), Some(42));
        let (a, b) = (&g.networks[0], &g.networks[1]);
        assert_eq!(a.name.as_deref(), Some("Workbench"));
        assert_eq!(
            (a.address.as_str(), a.followed),
            ("02:00:00:00:00:01", true)
        );
        assert_eq!((b.name.as_deref(), b.followed), (None, false));
        assert_eq!(a.due.map(|d| d.round()), Some(49.0));
        let later = paths(&followed(20), clock(), Some(16)).readings.seconds;
        assert_eq!(
            later.iter().map(|s| s.at_s).collect::<Vec<_>>(),
            [17, 18, 19]
        );
    }

    #[test]
    fn each_silence_of_a_path_says_its_own_reason() {
        let why = |m: &SdrMetrics| {
            let g = paths(m, clock(), None).readings;
            let all = [g.changing.absent(), g.picture.absent(), g.response.absent()];
            assert!(all.iter().all(|a| *a == all[0]), "{all:?}");
            all[0].expect("absent").to_string()
        };
        let mut m = followed(20);
        m.net.mode = crate::state::NetMode::Survey;
        assert_eq!(why(&m), "not locked on a Wi-Fi channel");
        let mut m = followed(20);
        m.net.wifi.refused = Some("too slow".into());
        assert_eq!(why(&m), "too slow");
        let empty = |listened_s| {
            on_paths(crate::state::paths::Paths {
                listened_s,
                ..Default::default()
            })
        };
        assert_eq!(why(&empty(9.0)), "listening for 802.11b beacons");
        assert!(why(&empty(10.0)).contains("beacons in OFDM is not read yet"));
        let gone = crate::signal::net::paths::sample(30, |_| 0.3, |s| s < 18.0);
        assert_eq!(
            why(&on_paths(gone)),
            "no beacon of this router read for 12 s: gone, or too weak to read"
        );
    }

    /// A router just gone has no figure for now, a while before it is
    /// called silent, and its old seconds stand as they were.
    #[test]
    fn a_router_just_gone_has_no_now() {
        let p = crate::signal::net::paths::sample(24, |_| 0.3, |s| s < 18.0);
        let g = paths(&on_paths(p), clock(), None).readings;
        assert_eq!(
            g.changing.absent(),
            Some("0 beacons read of 49 due in the last 5 s")
        );
        assert_eq!(g.picture.absent(), Some("no beacon in the last second"));
        assert_eq!(g.response.absent(), Some("no beacon in the last second"));
        assert!(g.seconds[16].over_noise.is_some());
    }

    #[test]
    fn a_path_not_measured_yet_says_what_it_waits_for() {
        let g = paths(&followed(2), clock(), None).readings;
        assert_eq!(
            g.changing.absent(),
            Some("measuring: a figure needs 20 pairs of beacons")
        );
        let why = g.picture.absent().unwrap();
        assert!(why.starts_with("keeping a picture: 2 s of 5"), "{why}");
        let p = crate::signal::net::paths::sample(
            20,
            |_| 0.3,
            |s| ((s * 10.0) as u64).is_multiple_of(4),
        );
        let g = paths(&on_paths(p), clock(), None).readings;
        let why = g.changing.absent().unwrap();
        assert!(why.contains("beacons read of 49 due"), "{why}");
    }

    /// No name and no address leaves in the masked mode, in any field.
    #[test]
    fn a_masked_name_is_masked_in_the_record() {
        let mut m = followed(20);
        m.net.address_display = crate::state::AddressDisplay::Masked;
        let said = serde_json::to_string(&paths(&m, clock(), None)).unwrap();
        assert!(
            !said.contains("Workbench") && !said.contains("02:00"),
            "{said}"
        );
        assert!(
            said.contains("name, 9 chars") && said.contains("#1"),
            "{said}"
        );
    }

    /// Another channel's frame is only how far off it is and its kind.
    #[test]
    fn another_channels_frame_says_only_where_it_was() {
        let s = said(&RowKind::OtherOfdm { shift_mhz: -5 });
        assert_eq!(s.format, "-5 MHz \u{b7} OFDM");
        assert_eq!((s.rate, s.length_bytes, s.network), (None, None, None));
    }
}
