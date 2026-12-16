// SPDX-License-Identifier: GPL-3.0-or-later
// Copyright (C) 2026 MusiThang <viktor.laszlo92@protonmail.com>

//! The airband screen: the airports near the station, the watched desk's
//! frequencies each with its level, the radio's window over them, every
//! over kept this session, the one playing back, and who is heard now.
//!
//! **Outside is not quiet.** A frequency the radio's window does not hold
//! is absent and says so; a level of nothing is never shown for it. The
//! same goes for a frequency OurAirports lists off the channel raster: it
//! is not a channel, and nothing can be heard on it.
//!
//! **Overs are dated on the wall clock**, so the overs of the airport
//! watched before stand on the same clock as this one's.

use serde::Serialize;

use super::{Clock, Group, Reading};
use crate::engine::testimony::{Staleness, Testimony};
use crate::signal::watch::{FollowMode, Tracker, USABLE_SPAN};
use crate::sked::airports;
use crate::state::SdrMetrics;

/// An airport near the station.
#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct NearAirport {
    /// Its ICAO ident, or OurAirports' own where it has none.
    pub ident: String,
    /// Its name as OurAirports gives it.
    pub name: String,
    /// How far from the station, km.
    pub km: f64,
    /// Which way from the station, degrees from true north.
    pub bearing_deg: f64,
    /// Whether it is the airport watched.
    pub watched: bool,
}

/// The airport watched.
#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct AirportName {
    /// Its ICAO ident, or OurAirports' own where it has none.
    pub ident: String,
    /// Its name as OurAirports gives it.
    pub name: String,
}

/// A frequency's channel, by its name on the raster.
#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct ChannelName {
    /// As a pilot dials it ("118.035").
    pub name: String,
    /// Where it is, Hz.
    pub hz: u64,
}

/// One frequency of the desk.
#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct DeskLine {
    /// Its role as OurAirports types it ("TWR", "ATIS").
    pub kind: String,
    /// What OurAirports says of it ("WIEN TURM").
    pub description: String,
    /// As OurAirports lists it, MHz.
    pub listed_mhz: f64,
    /// Its channel; absent for a frequency off the raster.
    pub channel: Reading<ChannelName>,
    /// Whether the radio's window holds it.
    pub inside: bool,
    /// What is on it over the band's floor, dB.
    pub snr_db: Reading<f64>,
    /// Whether an over is on it now.
    pub open: bool,
    /// Whether it is listened to.
    pub listened: bool,
    /// Why the follower passes it by, when it does.
    pub passed_by: Option<String>,
    /// Its weight when two open at once: the heavier is followed.
    pub weight: u32,
    /// How long ago its last over ended, seconds; 0 while one lasts.
    pub last_heard_s: Reading<f64>,
}

/// The radio's usable window.
#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct AirWindow {
    /// The low edge of what the radio hears clear of its own filter's
    /// slopes, Hz.
    pub lo_hz: f64,
    /// Its high edge, Hz.
    pub hi_hz: f64,
    /// The radio's centre, Hz.
    pub centre_hz: u64,
}

/// The live spectrum over the desk's watched frequencies.
#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct AirSpectrum {
    /// Its low and high edges: the lowest and highest frequency the
    /// window holds, Hz.
    pub lo_hz: f64,
    /// Its high edge, Hz.
    pub hi_hz: f64,
    /// From the low edge to the high, dB under full scale.
    pub dbfs: Vec<f32>,
    /// What one channel's width holds with nothing on it, dB under full
    /// scale.
    pub floor_dbfs: f64,
}

/// One over kept this session.
#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct AirOver {
    /// What the play_over command plays it by.
    pub id: u64,
    /// The airport it was heard at, by ident.
    pub desk: String,
    /// Its frequency's index on that desk.
    pub channel: usize,
    /// Its role there; empty for a desk no longer watched.
    pub kind: String,
    /// Its channel, Hz.
    pub hz: u64,
    /// When it began, milliseconds since the Unix epoch.
    pub began_unix_ms: u64,
    /// How long ago it began, seconds.
    pub began_ago_s: f64,
    /// How long ago it ended, seconds; null while it lasts.
    pub ended_ago_s: Option<f64>,
    /// How long it lasted, or has lasted so far, seconds.
    pub length_s: f64,
    /// Its strongest level over the band's floor, dB.
    pub peak_db: f64,
    /// Whether it was heard live.
    pub heard: bool,
    /// Whether the feed broke, or the radio moved, while it lasted.
    pub gap: bool,
    /// The sound kept of it, seconds.
    pub sound_s: f64,
    /// Whether it is the one playing back.
    pub playing: bool,
}

/// The over playing back.
#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct AirPlayback {
    /// The over's id, as in `overs`.
    pub id: u64,
    /// Which over back it is, 1 the newest, when it was asked for.
    pub back: usize,
    /// How much of it has been played, seconds.
    pub played_s: f64,
    /// How long it is, seconds.
    pub length_s: f64,
    /// How long the live channel was heard meanwhile, seconds.
    pub missed_s: f64,
    /// Its channel, Hz.
    pub hz: u64,
    /// Its role on the desk; empty for a desk no longer watched.
    pub kind: String,
}

/// Who is heard now.
#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct AirListening {
    /// The frequency listened to, Hz.
    pub hz: u64,
    /// Its role on the desk.
    pub kind: Reading<String>,
    /// How long the over on it has lasted, seconds.
    pub talking_for_s: Reading<f64>,
    /// Its level over its own noise, dB.
    pub snr_db: Reading<f64>,
}

/// Where the airports and their frequencies come from.
#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct AirSource {
    /// The source and its terms.
    pub name: String,
    /// The day the embedded copy was fetched.
    pub fetched: String,
}

/// The airband screen.
#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct Airband {
    /// The airport watched; absent while the airband is watched whole.
    pub airport: Reading<AirportName>,
    /// The airports offered near the station: those a controller answers
    /// at first, then those with flight information, then the rest, each
    /// the nearer first. A closed field is never offered.
    pub airports: Reading<Vec<NearAirport>>,
    /// How many open airports lie within reach, offered or not; absent
    /// with no position.
    pub airports_within: Option<usize>,
    /// How far from the station airports are offered, km.
    pub reach_km: f64,
    /// The listener's own frequency added to the desk, MHz as typed: its
    /// line is the desk's last, of kind `CUSTOM`. None while there is none.
    pub own_mhz: Option<f64>,
    /// The desk's frequencies in its order.
    pub desk: Vec<DeskLine>,
    /// What the radio hears clear of its filter's slopes.
    pub window: Reading<AirWindow>,
    /// The live spectrum over the watched frequencies.
    pub spectrum: Reading<AirSpectrum>,
    /// Why none of the desk is heard, when the radio's window holds none
    /// of it, and how to bring it back.
    pub outside_window: Option<String>,
    /// Every over kept, newest first.
    pub overs: Vec<AirOver>,
    /// When the oldest over kept began, milliseconds since the Unix epoch,
    /// once the ceiling has let any go; null while the whole session is
    /// kept.
    pub remembered_since_unix_ms: Option<u64>,
    /// The over playing back in place of live; absent, "live", while none.
    pub playback: Reading<AirPlayback>,
    /// Who is heard now.
    pub listening: Reading<AirListening>,
    /// Whether the listener follows whoever talks.
    #[serde(with = "crate::engine::command::FollowModeName")]
    pub follow: FollowMode,
    /// How much longer the channel just heard is held for its reply,
    /// seconds; null when nothing is held.
    pub hold_left_s: Option<f64>,
    /// Where the airports and their frequencies come from.
    pub source: AirSource,
}

const NOT_WATCHING: &str = "the airband is not watched: send the airport command";
const NO_PLACE: &str = "no position: set it under Options, Station";
const NOT_MEASURED: &str = "not measured yet";
const NOT_A_CHANNEL: &str = "not a channel";
/// How far the airports offered reach, km, and how many.
const NEAR_KM: f64 = crate::engine::command::AIRPORT_REACH_KM;
const NEAR_COUNT: usize = 8;

/// The airband readings, with their testimony.
pub fn airband(m: &SdrMetrics, clock: Clock) -> Group<Airband> {
    let w = &m.watch;
    let desk = w.desk.as_deref();
    let now_s = clock.unix_ms as f64 / 1e3;
    let mut testimony = Testimony::resolve(
        m,
        Staleness::NotStreaming,
        None,
        w.levels.as_ref().map(|(at, _)| clock.unix_ms_of(*at)),
    );
    let watched = w.band.is_some_and(|b| b.id == "aviation");
    if !watched {
        testimony.absent = Some(NOT_WATCHING.to_string());
    }

    let offered = m
        .home
        .position()
        .map(|(lat, lon)| (lat, lon, airports::offered(lat, lon, NEAR_KM, NEAR_COUNT)));
    let airports_within = offered.as_ref().map(|(_, _, o)| o.within);
    let airports = match offered {
        None => Reading::Absent(NO_PLACE.to_string()),
        Some((lat, lon, o)) => Reading::Value(
            o.near
                .into_iter()
                .map(|(km, a)| NearAirport {
                    ident: a.ident.to_string(),
                    name: a.name.to_string(),
                    km,
                    bearing_deg: crate::geo::sphere::bearing_deg((lat, lon), (a.lat, a.lon)),
                    watched: desk.is_some_and(|d| d.ident == a.ident),
                })
                .collect(),
        ),
    };
    let airport = match desk {
        Some(d) => Reading::Value(AirportName {
            ident: d.ident.to_string(),
            name: airports::airports()
                .iter()
                .find(|a| a.ident == d.ident)
                .map_or_else(String::new, |a| a.name.to_string()),
        }),
        None if watched => Reading::Absent(match m.home.position() {
            None => format!("{NO_PLACE}; the airband is watched whole"),
            Some(_) => "no airport within reach; the airband is watched whole".to_string(),
        }),
        None => Reading::Absent(NOT_WATCHING.to_string()),
    };

    let rate = m.radio.config_sample_rate;
    let centre = m.radio.frequency;
    let usable = USABLE_SPAN * rate / 2.0;
    let window = if watched && rate > 0.0 {
        Reading::Value(AirWindow {
            lo_hz: centre as f64 - usable,
            hi_hz: centre as f64 + usable,
            centre_hz: centre,
        })
    } else {
        Reading::Absent(NOT_WATCHING.to_string())
    };

    let held = desk.map_or_else(Vec::new, |d| airports::inside(d, centre as f64, rate));
    let outside_window = desk
        .filter(|_| watched)
        .filter(|d| d.freqs.iter().zip(&held).all(|(f, h)| f.hz.is_none() || !h))
        .map(|_| {
            format!(
                "the desk is outside the radio's window ({:.3} MHz): choose the airport again to bring it back",
                centre as f64 / 1e6
            )
        });
    let outside_one = format!(
        "outside the radio's window ({:.3} MHz)",
        centre as f64 / 1e6
    );

    let levels = w.levels.as_ref().map(|(_, l)| l);
    let tracker = w.tracker.as_deref();
    let open: Vec<(usize, f64, f64)> = tracker.map_or_else(Vec::new, Tracker::open);
    let lag = w.levels.as_ref().map_or(0.0, |(at, _)| {
        clock.now.saturating_duration_since(*at).as_secs_f64()
    });
    let age = |t: f64| (w.now_s - t).max(0.0) + lag;
    let listened_hz = m.listen.tuning.map(|t| t.hz);

    let desk_lines: Vec<DeskLine> = match desk.filter(|_| watched) {
        None => Vec::new(),
        Some(d) => d
            .freqs
            .iter()
            .enumerate()
            .map(|(i, f)| {
                let inside = held.get(i).copied().unwrap_or(false);
                let snr_db = match f.hz {
                    None => Reading::Absent(NOT_A_CHANNEL.to_string()),
                    Some(_) => match (&outside_window, inside, levels) {
                        (Some(why), _, _) => Reading::Absent(why.clone()),
                        (None, false, _) => Reading::Absent(outside_one.clone()),
                        (None, true, None) => Reading::Absent(NOT_MEASURED.to_string()),
                        (None, true, Some(l)) => Reading::of(
                            l.channels.get(i).copied().flatten().map(|p| p.snr_db),
                            || NOT_MEASURED.to_string(),
                        ),
                    },
                };
                let last = tracker.and_then(|t| t.calls().iter().rev().find(|c| c.channel == i));
                DeskLine {
                    kind: f.kind.clone(),
                    description: f.description.clone(),
                    listed_mhz: f.listed_mhz,
                    channel: Reading::of(
                        f.hz.map(|hz| ChannelName {
                            name: channel_name(hz, f.listed_mhz),
                            hz,
                        }),
                        || NOT_A_CHANNEL.to_string(),
                    ),
                    inside,
                    snr_db,
                    open: open.iter().any(|o| o.0 == i),
                    listened: f.hz.is_some() && f.hz == listened_hz,
                    passed_by: if f.broadcast {
                        Some("a broadcast, always on: kept, never followed".to_string())
                    } else if w.skipped.contains(&i) {
                        Some("skipped".to_string())
                    } else {
                        None
                    },
                    weight: airports::weight(&f.kind),
                    last_heard_s: Reading::of(last.map(|c| c.end_s().map_or(0.0, age)), || {
                        "nothing heard on it this session".to_string()
                    }),
                }
            })
            .collect(),
    };

    // The band's spectrum spans the frequencies the window holds, or all
    // of them when it holds none, as the watch measures it.
    let spectrum = match (desk.filter(|_| watched), levels) {
        (None, _) => Reading::Absent(NOT_WATCHING.to_string()),
        (Some(_), None) => Reading::Absent(NOT_MEASURED.to_string()),
        (Some(_), Some(_)) if outside_window.is_some() => {
            Reading::Absent(outside_window.clone().unwrap_or_default())
        }
        (Some(d), Some(l)) => {
            let held_hz: Vec<f64> = d
                .freqs
                .iter()
                .zip(&held)
                .filter(|(_, h)| **h)
                .filter_map(|(f, _)| f.hz.map(|h| h as f64))
                .collect();
            let lo_hz = held_hz.iter().copied().fold(f64::INFINITY, f64::min);
            let hi_hz = held_hz.iter().copied().fold(f64::NEG_INFINITY, f64::max);
            if lo_hz.is_finite() && hi_hz > lo_hz {
                Reading::Value(AirSpectrum {
                    lo_hz,
                    hi_hz,
                    dbfs: l.spectrum_dbfs.clone(),
                    floor_dbfs: l.floor_dbfs,
                })
            } else {
                Reading::Absent("one frequency is no span to draw".to_string())
            }
        }
    };

    let kind_at = |ident: &str, ch: usize| {
        desk.filter(|d| d.ident == ident)
            .and_then(|d| d.freqs.get(ch))
            .map_or_else(String::new, |f| f.kind.clone())
    };
    // A clip of the listened frequency is no over of the desk.
    let over_playing = m
        .listen
        .playback
        .filter(|p| p.kind == crate::state::listen::PlayKind::Over);
    let playing = over_playing.map(|p| p.id);
    let list = m.overs.list();
    let overs = list
        .iter()
        .map(|o| AirOver {
            id: o.id,
            desk: o.desk.to_string(),
            channel: o.channel,
            kind: kind_at(o.desk, o.channel),
            hz: o.hz,
            began_unix_ms: (o.start_s * 1e3).max(0.0) as u64,
            began_ago_s: (now_s - o.start_s).max(0.0),
            ended_ago_s: o.end_s.map(|e| (now_s - e).max(0.0)),
            length_s: (o.end_s.unwrap_or(now_s) - o.start_s).max(0.0),
            peak_db: o.peak_db,
            heard: o.heard,
            gap: o.gap,
            sound_s: o.sound_s,
            playing: Some(o.id) == playing,
        })
        .collect();
    let playback = Reading::of(
        over_playing.map(|p| {
            let o = list.iter().find(|o| o.id == p.id);
            AirPlayback {
                id: p.id,
                back: p.back,
                played_s: p.played_s,
                length_s: p.length_s,
                missed_s: p.missed_s,
                hz: o.map_or(0, |o| o.hz),
                kind: o.map_or_else(String::new, |o| kind_at(o.desk, o.channel)),
            }
        }),
        || "live".to_string(),
    );

    let listening = match m.listen.tuning {
        None => Reading::Absent("nothing is listened to".to_string()),
        Some(t) => {
            let ch = desk.and_then(|d| d.freqs.iter().position(|f| f.hz == Some(t.hz)));
            Reading::Value(AirListening {
                hz: t.hz,
                kind: Reading::of(ch.map(|i| desk.unwrap().freqs[i].kind.clone()), || {
                    "not on the desk".to_string()
                }),
                talking_for_s: Reading::of(
                    ch.and_then(|i| open.iter().find(|o| o.0 == i))
                        .map(|o| age(o.1)),
                    || "quiet".to_string(),
                ),
                snr_db: Reading::of(
                    m.listen
                        .heard
                        .as_ref()
                        .and_then(|h| h.level)
                        .map(|l| l.snr_db),
                    || NOT_MEASURED.to_string(),
                ),
            })
        }
    };

    Group {
        testimony,
        readings: Airband {
            airport,
            airports,
            airports_within,
            reach_km: NEAR_KM,
            own_mhz: desk.and_then(|d| {
                d.freqs
                    .iter()
                    .find(|f| f.kind == airports::OWN_KIND)
                    .map(|f| f.listed_mhz)
            }),
            desk: desk_lines,
            window,
            spectrum,
            outside_window,
            overs,
            remembered_since_unix_ms: m.overs.remembered_from().map(|s| (s * 1e3) as u64),
            playback,
            listening,
            follow: w.follow,
            hold_left_s: w.hold_left_s,
            source: AirSource {
                name: airports::SOURCE.to_string(),
                fetched: airports::fetched().to_string(),
            },
        },
    }
}

/// A channel's name as a pilot dials it: the one of its names that is the
/// listed frequency, else its first.
fn channel_name(hz: u64, listed_mhz: f64) -> String {
    let listed = format!("{listed_mhz:.3}");
    let names = crate::signal::listen::bands::band("aviation")
        .and_then(|b| b.at(hz))
        .and_then(|c| c.name.clone());
    match names {
        Some(n) => n
            .split(" / ")
            .find(|p| *p == listed)
            .or_else(|| n.split(" / ").next())
            .unwrap_or(&listed)
            .to_string(),
        None => listed,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::signal::listen::{Deemphasis, ListenMode};
    use crate::state::listen::ListenTuning;
    use std::sync::Arc;
    use std::time::Instant;

    const RATE: f64 = 10_000_000.0;
    const NOW_MS: u64 = 1_795_000_000_000;

    fn clock() -> Clock {
        Clock {
            now: Instant::now(),
            unix_ms: NOW_MS,
        }
    }

    /// Vienna watched at 10 MS/s, the radio where the airport command puts
    /// it, the listener on the tower.
    fn on_loww() -> SdrMetrics {
        let mut m = SdrMetrics::fixture().streaming();
        m.radio.config_sample_rate = RATE;
        let desk = airports::desk("LOWW").expect("Vienna");
        m.radio.frequency = airports::centre_for_desk(&desk, RATE).unwrap().round() as u64;
        let twr = desk
            .freqs
            .iter()
            .find(|f| f.kind == "TWR")
            .unwrap()
            .hz
            .unwrap();
        m.watch.watch_desk(Some(Arc::new(desk)));
        m.listen.tuning = Some(ListenTuning {
            mode: ListenMode::Am,
            hz: twr,
            bandwidth_hz: 5_000.0,
            deemphasis: Deemphasis::Us50,
        });
        m
    }

    fn line<'a>(a: &'a Airband, kind: &str) -> &'a DeskLine {
        a.desk.iter().find(|l| l.kind == kind).unwrap()
    }

    #[test]
    fn nothing_watched_says_how_to_start() {
        let g = airband(&SdrMetrics::fixture(), clock());
        assert!(g
            .testimony
            .absent
            .as_deref()
            .is_some_and(|w| w.contains("airport command")));
    }

    #[test]
    fn the_desk_is_served_in_its_order_with_guard_last() {
        let a = airband(&on_loww(), clock()).readings;
        assert_eq!(a.airport.value().unwrap().ident, "LOWW");
        assert_eq!(a.desk.last().unwrap().kind, "GUARD");
        assert!(line(&a, "TWR").listened);
        assert_eq!(line(&a, "TWR").weight, 5);
    }

    #[test]
    fn outside_the_window_is_absent_not_quiet() {
        let a = airband(&on_loww(), clock()).readings;
        let outside = a
            .desk
            .iter()
            .find(|l| !l.inside && l.channel.value().is_some())
            .expect("10 MS/s does not hold all of Vienna");
        assert!(outside
            .snr_db
            .absent()
            .is_some_and(|w| w.contains("outside the radio's window")));
        let inside = line(&a, "TWR");
        assert!(inside.inside);
        assert_eq!(inside.snr_db.absent(), Some("not measured yet"));
        let w = a.window.value().unwrap();
        assert!((w.hi_hz - w.lo_hz - USABLE_SPAN * RATE).abs() < 1.0);
    }

    #[test]
    fn an_off_raster_frequency_is_not_a_channel() {
        let a = airband(&on_loww(), clock()).readings;
        let info = a
            .desk
            .iter()
            .find(|l| l.listed_mhz == 118.52)
            .expect("INFO 118.52");
        assert_eq!(info.channel.absent(), Some("not a channel"));
        assert_eq!(info.snr_db.absent(), Some("not a channel"));
    }

    #[test]
    fn no_position_is_absent_with_where_to_set_it() {
        let a = airband(&on_loww(), clock()).readings;
        assert!(a
            .airports
            .absent()
            .is_some_and(|w| w.contains("Options, Station")));
        let mut m = on_loww();
        m.home.latitude = Some(48.11);
        m.home.longitude = Some(16.57);
        let a = airband(&m, clock()).readings;
        let near = a.airports.value().expect("airports near");
        assert_eq!(near[0].ident, "LOWW");
        assert!(near[0].watched && near[0].km < 5.0);
        let tiers: Vec<u8> = near.iter().map(|n| airports::tier(&n.ident)).collect();
        assert!(tiers.windows(2).all(|w| w[0] >= w[1]), "{tiers:?}");
        assert_eq!(a.reach_km, crate::engine::command::AIRPORT_REACH_KM);
        assert!(a.airports_within.is_some_and(|n| n > near.len()));
    }

    #[test]
    fn the_own_frequency_is_served_as_a_lane_and_named() {
        let mut m = on_loww();
        assert_eq!(airband(&m, clock()).readings.own_mhz, None);
        let d = m.watch.desk.clone().unwrap();
        let own = airports::with_own(&d, 122.975, 122_975_000);
        m.watch.watch_desk(Some(Arc::new(own)));
        m.watch.own_hz = Some(122_975_000);
        let a = airband(&m, clock()).readings;
        assert_eq!(a.own_mhz, Some(122.975));
        let l = line(&a, "CUSTOM");
        assert_eq!(l.description, "your own frequency, not on LOWW's list");
        assert_eq!(l.channel.value().map(|c| c.hz), Some(122_975_000));
        assert!(l.passed_by.is_none(), "followed as any lane");
    }

    #[test]
    fn the_source_and_its_date_are_served() {
        let a = airband(&on_loww(), clock()).readings;
        assert!(a.source.name.contains("OurAirports"));
        assert_eq!(a.source.fetched, airports::fetched());
    }

    #[test]
    fn a_broadcast_lane_says_it_is_not_followed() {
        let a = airband(&on_loww(), clock()).readings;
        assert!(line(&a, "ATIS")
            .passed_by
            .as_deref()
            .is_some_and(|w| w.contains("never followed")));
        assert_eq!(line(&a, "TWR").passed_by, None);
    }

    #[test]
    fn the_desk_outside_the_radio_says_how_to_bring_it_back() {
        let mut m = on_loww();
        m.radio.frequency = 100_000_000;
        let a = airband(&m, clock()).readings;
        let why = a.outside_window.expect("outside");
        assert!(why.contains("bring it back"), "{why}");
        for l in a.desk.iter().filter(|l| l.channel.value().is_some()) {
            assert_eq!(l.snr_db.absent(), Some(why.as_str()), "{}", l.kind);
        }
    }

    #[test]
    fn overs_are_served_newest_first_on_the_wall_clock() {
        let m = on_loww();
        let now_s = NOW_MS as f64 / 1e3;
        let a = m
            .overs
            .begin("LOWW", 3, 119_400_000, now_s - 30.0, &[0.1; 8_000]);
        m.overs.end(a, now_s - 28.0, 25.0, true, false);
        let b = m
            .overs
            .begin("LOWW", 3, 119_400_000, now_s - 5.0, &[0.1; 800]);
        let mut m = m;
        m.listen.playback = Some(crate::state::listen::Playback {
            id: a,
            kind: crate::state::listen::PlayKind::Over,
            played_s: 0.5,
            length_s: 1.0,
            back: 2,
            missed_s: 0.0,
        });
        let r = airband(&m, clock()).readings;
        assert_eq!(r.overs.iter().map(|o| o.id).collect::<Vec<_>>(), [b, a]);
        let (new, old) = (&r.overs[0], &r.overs[1]);
        assert!((old.began_ago_s - 30.0).abs() < 1e-6);
        assert!((old.length_s - 2.0).abs() < 1e-6);
        assert_eq!(new.ended_ago_s, None);
        assert!((new.length_s - 5.0).abs() < 1e-6);
        assert!(old.playing && !new.playing);
        assert_eq!(r.playback.value().unwrap().id, a);
        assert_eq!(r.remembered_since_unix_ms, None);
    }

    #[test]
    fn live_is_said_when_nothing_plays() {
        let a = airband(&on_loww(), clock()).readings;
        assert_eq!(a.playback.absent(), Some("live"));
        let l = a.listening.value().expect("listening");
        assert_eq!(l.kind.value().map(String::as_str), Some("TWR"));
        assert!(l.talking_for_s.absent().is_some());
    }

    #[test]
    fn the_spectrum_spans_the_frequencies_the_window_holds() {
        let mut m = on_loww();
        let a = airband(&m, clock()).readings;
        assert_eq!(a.spectrum.absent(), Some("not measured yet"));
        m.watch.levels = Some((
            Instant::now(),
            crate::signal::watch::Levels {
                channels: Vec::new(),
                spectrum_dbfs: vec![-100.0; 50],
                floor_dbfs: -100.0,
            },
        ));
        let a = airband(&m, clock()).readings;
        let s = a.spectrum.value().expect("measured");
        let held: Vec<u64> = a
            .desk
            .iter()
            .filter(|l| l.inside)
            .filter_map(|l| l.channel.value().map(|c| c.hz))
            .collect();
        assert_eq!(s.lo_hz, *held.iter().min().unwrap() as f64);
        assert_eq!(s.hi_hz, *held.iter().max().unwrap() as f64);
        assert_eq!(s.dbfs.len(), 50);
    }

    #[test]
    fn the_view_serialises() {
        let g = airband(&on_loww(), clock());
        let json = serde_json::to_value(&g).unwrap();
        assert!(json["desk"].as_array().is_some_and(|d| !d.is_empty()));
        assert_eq!(json["playback"]["absent"], "live");
        assert_eq!(json["follow"], "follow");
        assert!(json["source"]["fetched"].is_string());
    }
}
