// SPDX-License-Identifier: GPL-3.0-or-later
// Copyright (C) 2026 MusiThang <viktor.laszlo92@protonmail.com>

//! The ham voice screen's readings: the amateur bands and what was heard on
//! each, the watched band's voice segment by the plan of the listener's
//! Region, the signals in it, the listened frequency's last two minutes,
//! the beacons, and the clock.
//!
//! **What a signal is, not who.** A voice is found by its shape on the
//! spectrum (its width, and a level that comes and goes as speech does);
//! no call, name or country is ever given for one, because none is
//! measured.
//!
//! **The plan is the listener's Region's, or every Region's, marked.** The
//! voice segments differ by Region; with no position the widest of the
//! three is watched and says so, and no Region's marks are given.
//!
//! **A beacon is named only on a clock checked against the air.** Which
//! beacon sends is the host's clock read against the rotation; the call's
//! start, heard, says how far that clock is off. Off by more than a second,
//! no beacon is named at all.

use std::time::{SystemTime, UNIX_EPOCH};

use serde::Serialize;

use super::{Clock, Group, Reading};
use crate::engine::testimony::{Staleness, Testimony};
use crate::geo::{bandplan, itu, sun};
use crate::signal::listen::bands::{self, Band};
use crate::signal::listen::settings::Demodulation;
use crate::signal::listen::ListenMode;
use crate::signal::watch::{overs, SignalKind};
use crate::sked::ncdxf;
use crate::state::listen::PlayKind;
use crate::state::SdrMetrics;

const NO_PLACE: &str = "no position: set it under Options, Station";
const NOT_WATCHING: &str =
    "no amateur band is watched: send the watch command with one (\"ssb_20\")";
const NOT_MEASURED: &str = "not measured yet";
/// A signal that began this recently is new, seconds.
const NEW_S: f64 = 60.0;
/// A signal sits on a mark of the plan this near it, Hz: a voice's width.
const ON_MARK_HZ: f64 = 2_700.0;
/// A signal is the one listened to this near the listened frequency, Hz:
/// the finder places a voice to 100 Hz.
const LISTENED_HZ: f64 = 150.0;
/// How far the host's clock may be from the air's for the beacons to be
/// named, seconds.
const CLOCK_TOLERANCE_S: f64 = 1.0;
/// A beacon's last turn older than this is not shown as its last, seconds:
/// a cycle of the rotation and a turn.
const TURN_FRESH_S: f64 = 190.0;

/// Where the listener is, by the position set under Options.
#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct HamPlace {
    /// Degrees north.
    pub lat: f64,
    /// Degrees east.
    pub lon: f64,
    /// The ITU Region, 1 to 3, whose band plan is used.
    pub region: u8,
    /// The plan's document and edition.
    pub plan: String,
}

/// A band as it was when last watched.
#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct HamVisit {
    /// How many voices were found on it when it was left.
    pub voices: usize,
    /// How long ago, seconds.
    pub ago_s: f64,
}

/// A band's place in a running band scan.
#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct ScanMark {
    /// Whether the scan has been and gone.
    pub done: bool,
    /// Whether the scan is on it now.
    pub now: bool,
    /// How many voices it found there, once it has been.
    pub voices: Option<usize>,
}

/// One amateur band.
#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct HamTile {
    /// What the watch command names it by.
    pub id: String,
    /// Its name, `20 m`.
    pub title: String,
    /// The sideband its voices are in by convention, `LSB` or `USB`.
    pub sideband: String,
    /// Whether the radio can be put on it to watch it, or why not.
    pub tunable: Reading<bool>,
    /// When it was last watched, and how many voices were found.
    pub visit: Reading<HamVisit>,
    /// Whether it is the band watched.
    pub current: bool,
    /// Its place in the band scan, while one runs.
    pub scan: Option<ScanMark>,
}

/// A frequency the plan names.
#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct MarkReading {
    /// Its frequency, Hz.
    pub hz: u64,
    /// What the plan calls it.
    pub name: String,
    /// `beacons`, `dxpedition`, `sstv`, `qrp`, `emergency` or `calling`.
    pub kind: String,
}

/// A stretch of frequency, Hz.
#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct HzSpan {
    /// Its low edge, Hz.
    pub lo_hz: f64,
    /// Its high edge, Hz.
    pub hi_hz: f64,
}

/// The watched band's voice segment.
#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct SegmentReading {
    /// Its low edge, Hz.
    pub lo_hz: u64,
    /// Its high edge, Hz.
    pub hi_hz: u64,
    /// What the plan calls it.
    pub words: String,
    /// Whether it is every Region's together, no position being set.
    pub every_region: bool,
    /// The frequencies the Region's plan names on the band; none without a
    /// Region.
    pub marks: Vec<MarkReading>,
    /// The part of it inside the radio's usable span; the rest is outside
    /// the radio's window, not quiet.
    pub window: Reading<HzSpan>,
}

/// One over on the listened frequency.
#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct OverReading {
    /// How long ago it began, seconds.
    pub began_ago_s: f64,
    /// How long it lasted, seconds.
    pub length_s: f64,
    /// Its strongest, dB over the floor.
    pub peak_db: f64,
}

/// What is played back in place of live.
#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct HamPlaying {
    /// `earlier` for the last two minutes, `over` for an over of the
    /// airband's desk, `alert` for one of NOAA Weather Radio's.
    pub what: String,
    /// How long ago what plays began, seconds, for the last two minutes.
    pub from_ago_s: Option<f64>,
    /// How long it is, seconds.
    pub length_s: f64,
    /// How much of it has been played, seconds.
    pub played_s: f64,
    /// How long live was heard meanwhile, seconds.
    pub missed_s: f64,
}

/// The frequency listened to.
#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct HamNow {
    /// The frequency listened to, Hz: a voice's suppressed carrier.
    pub hz: u64,
    /// `LSB`, `USB`, or the mode's name when it is neither.
    pub sideband: String,
    /// The listening width, Hz.
    pub width_hz: f64,
    /// Its level now, dB over the floor, over the sideband's 300 to
    /// 2700 Hz.
    pub snr_db: Reading<f64>,
    /// Its level over the last two minutes, oldest first, dB over the
    /// floor, a value each level of the watch.
    pub two_minutes: Vec<f64>,
    /// How much of the stream one of those covers, seconds.
    pub level_every_s: f64,
    /// How long the over on the air now has lasted, seconds.
    pub on_air_s: Reading<f64>,
    /// The overs of the last two minutes: 6 dB over the floor for half a
    /// second or more, pauses under 0.8 s joined; oldest first.
    pub overs: Vec<OverReading>,
    /// What is played back in place of live.
    pub playing: Reading<HamPlaying>,
}

/// One signal found in the segment.
#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct SignalRow {
    /// A voice's suppressed carrier, a carrier's own frequency, a steady
    /// signal's edge, Hz, to 100 Hz.
    pub carrier_hz: f64,
    /// Its strongest of the last two seconds it was heard, dB over the
    /// floor.
    pub snr_db: f64,
    /// `voice`; or `carrier` or `steady` (data), which are not voices.
    pub kind: String,
    /// How long since it began, seconds.
    pub on_air_s: f64,
    /// How long since it was last heard, seconds.
    pub last_ago_s: f64,
    /// Whether it began in the last minute.
    pub new: bool,
    /// The plan's mark it sits on.
    pub mark: Option<String>,
    /// Whether it is the one listened to.
    pub listened: bool,
}

/// One beacon of the rotation.
#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct BeaconRow {
    /// Its call.
    pub call: String,
    /// Where it stands.
    pub place: String,
    /// Which of its four dashes (100 W, 10 W, 1 W, 0.1 W) were heard in
    /// its last turn.
    pub dashes: Reading<Vec<bool>>,
    /// Whether it is sending now.
    pub sending: bool,
}

/// The band's beacon frequency.
#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct BeaconBoard {
    /// The beacon frequency, Hz.
    pub freq_hz: u64,
    /// The beacon sending now, by its place in the rotation.
    pub sending: usize,
    /// How long its turn has left, seconds.
    pub left_s: f64,
    /// How late the host's clock is against the air, seconds; early is
    /// negative.
    pub clock_off_s: Reading<f64>,
    /// The eighteen, in the order they send.
    pub rows: Vec<BeaconRow>,
}

/// The time, and the light where the listener is.
#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct HamClock {
    /// Now, seconds since the Unix epoch.
    pub utc_unix_s: u64,
    /// The sun's altitude at the listener, degrees.
    pub sun_alt_deg: Reading<f64>,
    /// Whether the sun is up at the listener.
    pub day: Reading<bool>,
    /// The local time's offset from UTC, seconds, as the computer keeps
    /// it.
    pub local_offset_s: Reading<i32>,
}

/// The ham voice screen's readings.
#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct Ham {
    /// The amateur band watched.
    pub band: Reading<String>,
    /// Where the listener is, and whose band plan is used.
    pub place: Reading<HamPlace>,
    /// Every amateur band, lowest first.
    pub bands: Vec<HamTile>,
    /// The watched band's voice segment.
    pub segment: Reading<SegmentReading>,
    /// The frequency listened to.
    pub now: Reading<HamNow>,
    /// The signals found in the segment, lowest first.
    pub voices: Vec<SignalRow>,
    /// The band's beacons.
    pub beacons: Reading<BeaconBoard>,
    /// The time, and the light where the listener is.
    pub clock: HamClock,
}

/// The ham readings, with their testimony.
pub fn ham(m: &SdrMetrics, clock: Clock) -> Group<Ham> {
    let unix_s = clock.unix_ms / 1000;
    let place = m.home.position();
    let watched = m
        .watch
        .band
        .filter(|b| crate::signal::watch::worker::is_ssb(b));
    let mut testimony = Testimony::resolve(
        m,
        Staleness::NotStreaming,
        None,
        m.watch.levels.as_ref().map(|(at, _)| clock.unix_ms_of(*at)),
    );
    if watched.is_none() {
        testimony.absent = Some(NOT_WATCHING.to_string());
    }
    let bands = bands::ssb().map(|b| tile(b, m, clock, watched)).collect();
    let (segment, voices, now, beacons) = match watched {
        None => (
            Reading::Absent(NOT_WATCHING.to_string()),
            Vec::new(),
            Reading::Absent(NOT_WATCHING.to_string()),
            Reading::Absent(NOT_WATCHING.to_string()),
        ),
        Some(b) => band_readings(m, b, place, clock),
    };
    let alt = place.map(|p| sun::altitude_deg(sun::subsolar(unix_s as f64), p));
    Group {
        testimony,
        readings: Ham {
            band: Reading::of(watched.map(|b| b.title.to_string()), || {
                NOT_WATCHING.to_string()
            }),
            place: Reading::of(
                place.map(|(lat, lon)| {
                    let region = itu::region(lat, lon);
                    HamPlace {
                        lat,
                        lon,
                        region: region.number(),
                        plan: bandplan::edition(region).to_string(),
                    }
                }),
                || NO_PLACE.to_string(),
            ),
            bands,
            segment,
            now,
            voices,
            beacons,
            clock: HamClock {
                utc_unix_s: unix_s,
                sun_alt_deg: Reading::of(alt, || NO_PLACE.to_string()),
                day: Reading::of(alt.map(|a| a > 0.0), || NO_PLACE.to_string()),
                local_offset_s: Reading::of(super::shortwave::local_offset_s(unix_s), || {
                    "the computer gives no local time zone".to_string()
                }),
            },
        },
    }
}

/// `LSB` or `USB` for a band's demodulation.
fn sideband_of_band(b: &Band) -> &'static str {
    match b.mode {
        Demodulation::Lsb => "LSB",
        _ => "USB",
    }
}

fn tile(b: &'static Band, m: &SdrMetrics, clock: Clock, watched: Option<&'static Band>) -> HamTile {
    let visit = |id: &str| m.watch.visits.get(id);
    let scan = m.watch.scan.as_ref().and_then(|s| {
        let i = s.bands.iter().position(|id| *id == b.id)?;
        Some(ScanMark {
            done: i < s.at,
            now: i == s.at,
            voices: (i < s.at).then(|| visit(b.id).map(|v| v.heard)).flatten(),
        })
    });
    HamTile {
        id: b.id.to_string(),
        title: b.title.to_string(),
        sideband: sideband_of_band(b).to_string(),
        tunable: match crate::engine::command::ssb_reach(m, b) {
            Ok(()) => Reading::Value(true),
            Err(_) => Reading::Absent(format!("not on {}", m.system.board_name)),
        },
        visit: Reading::of(
            visit(b.id).map(|v| HamVisit {
                voices: v.heard,
                ago_s: clock.unix_ms.saturating_sub(unix_ms(v.at)) as f64 / 1e3,
            }),
            || "not watched since the program started".to_string(),
        ),
        current: watched.is_some_and(|w| w.id == b.id),
        scan,
    }
}

fn mark_kind(k: bandplan::MarkKind) -> &'static str {
    use bandplan::MarkKind::*;
    match k {
        Beacons => "beacons",
        Dxpedition => "dxpedition",
        Sstv => "sstv",
        Qrp => "qrp",
        Emergency => "emergency",
        Calling => "calling",
    }
}

fn kind_name(k: SignalKind) -> &'static str {
    match k {
        SignalKind::Voice => "voice",
        SignalKind::Carrier => "carrier",
        SignalKind::Steady => "steady",
    }
}

/// The watched band's segment, signals, listened frequency and beacons.
fn band_readings(
    m: &SdrMetrics,
    b: &'static Band,
    place: Option<(f64, f64)>,
    clock: Clock,
) -> (
    Reading<SegmentReading>,
    Vec<SignalRow>,
    Reading<HamNow>,
    Reading<BeaconBoard>,
) {
    let Some(span) = crate::signal::watch::worker::ssb_watched(b, place) else {
        let why = format!("{} is in no band plan", b.title);
        return (
            Reading::Absent(why.clone()),
            Vec::new(),
            Reading::Absent(why.clone()),
            Reading::Absent(why),
        );
    };
    let w = &m.watch;
    let outside = format!(
        "outside the radio's window ({:.3} MHz)",
        m.radio.frequency as f64 / 1e6
    );
    let segment = Reading::Value(SegmentReading {
        lo_hz: span.segment.lo_hz,
        hi_hz: span.segment.hi_hz,
        words: span.segment.words.to_string(),
        every_region: place.is_none(),
        marks: span
            .marks
            .iter()
            .map(|k| MarkReading {
                hz: k.hz,
                name: k.name.to_string(),
                kind: mark_kind(k.kind).to_string(),
            })
            .collect(),
        window: Reading::of(
            w.window.map(|(lo_hz, hi_hz)| HzSpan { lo_hz, hi_hz }),
            || NOT_MEASURED.to_string(),
        ),
    });

    let tuning = m.listen.tuning;
    let now_s = w.now_s;
    let voices = w
        .signals
        .iter()
        .map(|s| SignalRow {
            carrier_hz: s.carrier_hz,
            snr_db: s.snr_db,
            kind: kind_name(s.kind).to_string(),
            on_air_s: (now_s - s.first_s).max(0.0),
            last_ago_s: (now_s - s.last_s).max(0.0),
            new: now_s - s.first_s < NEW_S,
            mark: span
                .marks
                .iter()
                .filter(|k| k.kind != bandplan::MarkKind::Beacons)
                .find(|k| (k.hz as f64 - s.carrier_hz).abs() <= ON_MARK_HZ)
                .map(|k| k.name.to_string()),
            listened: tuning.is_some_and(|t| (t.hz as f64 - s.carrier_hz).abs() <= LISTENED_HZ),
        })
        .collect();

    let on_segment = |hz: u64| (span.segment.lo_hz..=span.segment.hi_hz).contains(&hz);
    let now = match tuning {
        None => Reading::Absent("nothing is listened to".to_string()),
        Some(t) if !on_segment(t.hz) => {
            Reading::Absent(format!("the listener is off {}'s voice segment", b.title))
        }
        Some(t) => Reading::Value(now_card(m, t, &outside)),
    };

    let beacons = beacon_board(m, span.beacon_hz, b, clock, &outside);
    (segment, voices, now, beacons)
}

fn now_card(m: &SdrMetrics, t: crate::state::listen::ListenTuning, outside: &str) -> HamNow {
    let w = &m.watch;
    let two: Vec<(f64, f64)> = w.listened_two.iter().copied().collect();
    let found = overs(&two);
    let last_t = two.last().map(|l| l.0);
    let open = found
        .last()
        .filter(|o| Some(o.end_s) == last_t && two.last().is_some_and(|l| l.1 >= 6.0));
    let in_window = w
        .window
        .is_some_and(|(lo, hi)| (lo..=hi).contains(&(t.hz as f64)));
    HamNow {
        hz: t.hz,
        sideband: match t.mode {
            ListenMode::Lsb => "LSB".to_string(),
            ListenMode::Usb => "USB".to_string(),
            other => crate::signal::listen::settings::name(other.into()).to_string(),
        },
        width_hz: t.bandwidth_hz,
        snr_db: match two.last() {
            Some(&(_, db)) => Reading::Value(db),
            None if w.window.is_some() && !in_window => Reading::Absent(outside.to_string()),
            None => Reading::Absent(NOT_MEASURED.to_string()),
        },
        two_minutes: two.iter().map(|&(_, db)| db).collect(),
        level_every_s: match (two.first(), two.last()) {
            (Some(a), Some(b)) if two.len() > 1 => (b.0 - a.0) / (two.len() - 1) as f64,
            _ => 0.0,
        },
        on_air_s: Reading::of(open.map(|o| o.end_s - o.start_s), || {
            "no over on the air".to_string()
        }),
        overs: found
            .iter()
            .map(|o| OverReading {
                began_ago_s: (w.now_s - o.start_s).max(0.0),
                length_s: o.end_s - o.start_s,
                peak_db: o.peak_db,
            })
            .collect(),
        playing: Reading::of(
            m.listen.playback.map(|p| HamPlaying {
                what: match p.kind {
                    PlayKind::Earlier { .. } => "earlier",
                    PlayKind::Over => "over",
                    PlayKind::Alert => "alert",
                }
                .to_string(),
                from_ago_s: match p.kind {
                    PlayKind::Earlier { from_s, .. } => {
                        m.earlier.span().map(|(_, end)| (end - from_s).max(0.0))
                    }
                    PlayKind::Over | PlayKind::Alert => None,
                },
                length_s: p.length_s,
                played_s: p.played_s,
                missed_s: p.missed_s,
            }),
            || "live".to_string(),
        ),
    }
}

/// The band's beacons: which sends now by the host's clock, and each one's
/// dashes in its last turn, while the clock is within a second of the
/// air's.
fn beacon_board(
    m: &SdrMetrics,
    beacon_hz: Option<u64>,
    b: &'static Band,
    clock: Clock,
    outside: &str,
) -> Reading<BeaconBoard> {
    let Some(freq) = beacon_hz else {
        return Reading::Absent(format!("{} has no beacon frequency", b.title));
    };
    let Some(heard) = m.watch.beacon.as_ref().filter(|h| h.freq_hz == freq) else {
        return Reading::Absent(match m.watch.window {
            Some(_) => format!("{:.3} MHz is {outside}", freq as f64 / 1e6),
            None => NOT_MEASURED.to_string(),
        });
    };
    if let Some(off) = heard.clock_off_s.filter(|o| o.abs() > CLOCK_TOLERANCE_S) {
        return Reading::Absent(format!("the clock is off by {:.1} s: set NTP", off.abs()));
    }
    let utc = clock.unix_ms as f64 / 1e3;
    let Some((sending, start)) = ncdxf::sending(freq, utc.floor() as i64) else {
        return Reading::Absent(format!(
            "{:.3} MHz is not a beacon frequency",
            freq as f64 / 1e6
        ));
    };
    let rows = ncdxf::BEACONS
        .iter()
        .enumerate()
        .map(|(i, bc)| BeaconRow {
            call: bc.call.to_string(),
            place: bc.place.to_string(),
            dashes: match heard.slots.get(&i) {
                Some(&(at, d)) if utc - at as f64 <= TURN_FRESH_S => Reading::Value(d.to_vec()),
                _ => Reading::Absent("no turn heard in the last three minutes".to_string()),
            },
            sending: i == sending,
        })
        .collect();
    Reading::Value(BeaconBoard {
        freq_hz: freq,
        sending,
        left_s: (start + ncdxf::SLOT_S) as f64 - utc,
        clock_off_s: Reading::of(heard.clock_off_s, || {
            "waiting for a beacon's call to check the clock against".to_string()
        }),
        rows,
    })
}

fn unix_ms(t: SystemTime) -> u64 {
    t.duration_since(UNIX_EPOCH)
        .map_or(0, |d| u64::try_from(d.as_millis()).unwrap_or(u64::MAX))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::signal::watch::Signal;
    use crate::state::listen::ListenTuning;
    use crate::state::watch::{BeaconHeard, Visit};
    use std::sync::Arc;
    use std::time::{Duration, Instant};

    /// 2026-12-10 13:40:20 UTC.
    const AT_MS: u64 = 1_796_910_020_000;

    fn clock() -> Clock {
        Clock {
            now: Instant::now(),
            unix_ms: AT_MS,
        }
    }

    /// Watching 20 m from Budapest on the HF+, the listener on 14 195 kHz
    /// in USB, two minutes into the watch.
    fn on_twenty() -> SdrMetrics {
        let mut m = SdrMetrics::fixture().airspyhf();
        m.home.latitude = Some(47.5);
        m.home.longitude = Some(19.05);
        m.radio.frequency = 14_000_000;
        m.radio.config_sample_rate = 912_000.0;
        m.watch.watch(bands::band("ssb_20"));
        m.watch.now_s = 120.0;
        m.watch.window = Some((14_125_000.0, 14_350_000.0));
        m.listen.tuning = Some(ListenTuning {
            mode: ListenMode::Usb,
            hz: 14_195_000,
            bandwidth_hz: 2_700.0,
            deemphasis: crate::signal::listen::Deemphasis::Us50,
        });
        m
    }

    fn signal(hz: f64, kind: SignalKind, first_s: f64, last_s: f64) -> Signal {
        Signal {
            carrier_hz: hz,
            snr_db: 20.0,
            kind,
            first_s,
            last_s,
        }
    }

    #[test]
    fn with_no_place_the_widest_segment_and_no_plan() {
        let mut m = on_twenty();
        m.home.latitude = None;
        m.home.longitude = None;
        let r = ham(&m, clock()).readings;
        assert_eq!(r.place.absent(), Some(NO_PLACE));
        let s = r.segment.value().expect("a segment");
        let widest = bandplan::widest("ssb_20").unwrap();
        assert_eq!((s.lo_hz, s.hi_hz), (widest.lo_hz, widest.hi_hz));
        assert!(s.every_region && s.marks.is_empty());
        assert_eq!(r.clock.day.absent(), Some(NO_PLACE));
    }

    #[test]
    fn a_tile_says_how_long_ago_and_how_many() {
        let mut m = on_twenty();
        m.watch.visits.insert(
            "ssb_40",
            Visit {
                heard: 7,
                at: UNIX_EPOCH + Duration::from_millis(AT_MS - 90_000),
            },
        );
        let r = ham(&m, clock()).readings;
        let forty = r.bands.iter().find(|t| t.id == "ssb_40").unwrap();
        let v = forty.visit.value().expect("visited");
        assert_eq!((v.voices, v.ago_s), (7, 90.0));
        assert_eq!(forty.sideband, "LSB");
        let twenty = r.bands.iter().find(|t| t.id == "ssb_20").unwrap();
        assert!(twenty.current && !forty.current);
        assert_eq!(
            twenty.visit.absent(),
            Some("not watched since the program started")
        );
    }

    #[test]
    fn a_tile_beyond_the_radio_says_so() {
        let r = ham(&on_twenty(), clock()).readings;
        let seventy = r.bands.iter().find(|t| t.id == "ssb_70").unwrap();
        assert_eq!(
            seventy.tunable.absent(),
            Some("not on Airspy HF+ Discovery")
        );
        let two = r.bands.iter().find(|t| t.id == "ssb_2").unwrap();
        assert_eq!(two.tunable, Reading::Value(true));
    }

    #[test]
    fn the_card_holds_the_overs_of_two_minutes() {
        let mut m = on_twenty();
        // Two overs: 10 s to 14 s and 100 s to now, 0.1 s a level.
        m.watch.listened_two = (0..1200)
            .map(|i| {
                let t = i as f64 * 0.1;
                let on = (10.0..14.0).contains(&t) || t >= 100.0;
                (t, if on { 18.0 } else { 0.0 })
            })
            .collect();
        m.watch.now_s = 119.9;
        let now = ham(&m, clock()).readings.now;
        let card = now.value().expect("a card");
        assert_eq!(card.overs.len(), 2, "{:?}", card.overs);
        assert!((card.overs[0].began_ago_s - 109.9).abs() < 0.01);
        assert!((card.overs[0].length_s - 4.0).abs() < 0.11);
        let on_air = card.on_air_s.value().copied().expect("on the air");
        assert!((on_air - 19.9).abs() < 0.11, "{on_air}");
        assert_eq!(card.snr_db, Reading::Value(18.0));
        assert_eq!(card.two_minutes.len(), 1200);
        assert_eq!(card.playing.absent(), Some("live"));
    }

    #[test]
    fn a_carrier_row_is_not_a_voice() {
        let mut m = on_twenty();
        m.watch.signals = Arc::new(vec![
            signal(14_195_000.0, SignalKind::Voice, 30.0, 119.0),
            signal(14_250_000.0, SignalKind::Carrier, 0.0, 120.0),
        ]);
        let v = ham(&m, clock()).readings.voices;
        assert_eq!(v[0].kind, "voice");
        assert!(v[0].listened);
        assert_eq!(v[1].kind, "carrier");
        assert!(!v[1].listened);
    }

    #[test]
    fn new_means_the_last_minute() {
        let mut m = on_twenty();
        m.watch.signals = Arc::new(vec![
            signal(14_195_000.0, SignalKind::Voice, 61.0, 119.0),
            signal(14_240_000.0, SignalKind::Voice, 59.0, 119.0),
        ]);
        let v = ham(&m, clock()).readings.voices;
        assert!(v[0].new && !v[1].new);
        assert!((v[0].on_air_s - 59.0).abs() < 1e-9 && (v[1].last_ago_s - 1.0).abs() < 1e-9);
    }

    /// 14.100 MHz at 13:40:20 UTC: VR2B's turn has just begun.
    #[test]
    fn vr2b_sends_at_thirteen_forty_twenty() {
        let mut m = on_twenty();
        let vr2b = ncdxf::BEACONS
            .iter()
            .position(|b| b.call == "VR2B")
            .unwrap();
        m.watch.beacon = Some(BeaconHeard {
            freq_hz: 14_100_000,
            slots: [(
                vr2b,
                ((AT_MS / 1000) as i64 - 180, [true, true, false, false]),
            )]
            .into(),
            clock_off_s: Some(0.2),
        });
        let r = ham(&m, clock()).readings;
        let board = r.beacons.value().expect("a board");
        assert_eq!(board.rows[board.sending].call, "VR2B");
        assert!(board.rows[board.sending].sending);
        assert!((board.left_s - 10.0).abs() < 1e-9);
        assert_eq!(
            board.rows[vr2b].dashes,
            Reading::Value(vec![true, true, false, false])
        );
        assert_eq!(board.clock_off_s, Reading::Value(0.2));
        let other = (vr2b + 1) % 18;
        assert!(board.rows[other].dashes.absent().is_some());
    }

    #[test]
    fn a_wrong_clock_withholds_the_beacons() {
        let mut m = on_twenty();
        m.watch.beacon = Some(BeaconHeard {
            freq_hz: 14_100_000,
            slots: Default::default(),
            clock_off_s: Some(2.4),
        });
        let r = ham(&m, clock()).readings;
        assert_eq!(
            r.beacons.absent(),
            Some("the clock is off by 2.4 s: set NTP")
        );
    }

    #[test]
    fn a_band_with_no_beacon_says_so() {
        let mut m = on_twenty();
        m.watch.watch(bands::band("ssb_40"));
        let r = ham(&m, clock()).readings;
        assert_eq!(r.beacons.absent(), Some("40 m has no beacon frequency"));
        m.watch.watch(bands::band("ssb_20"));
        m.watch.window = Some((14_200_000.0, 14_350_000.0));
        let r = ham(&m, clock()).readings;
        assert!(
            r.beacons
                .absent()
                .is_some_and(|w| w.starts_with("14.100 MHz is outside the radio's window")),
            "{:?}",
            r.beacons
        );
    }

    #[test]
    fn nothing_watched_says_how_to_start() {
        let mut m = on_twenty();
        m.watch.watch(None);
        let g = ham(&m, clock());
        assert_eq!(g.testimony.absent.as_deref(), Some(NOT_WATCHING));
        assert_eq!(g.readings.bands.len(), 11);
        assert_eq!(g.readings.now.absent(), Some(NOT_WATCHING));
    }
}
