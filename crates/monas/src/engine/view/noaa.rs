// SPDX-License-Identifier: GPL-3.0-or-later
// Copyright (C) 2026 MusiThang <viktor.laszlo92@protonmail.com>

//! NOAA Weather Radio's seven channels side by side: how strong each is, how
//! that has moved, and which transmitter it likely is.
//!
//! **The level is measured, the name is not.** A channel's level is what the
//! radio holds on it; the transmitter beside it is the nearest one the
//! National Weather Service lists there, and says so. With no position there
//! is no name.
//!
//! **Averages say over what.** A station fades from second to second, so the
//! level is the last [`LEVEL_S`] seconds' mean and the change sets half a
//! minute against half a minute ten minutes before.
//!
//! **An alert is what its header says.** The same header off two
//! transmitters is one alert heard twice. Its time is the *message's*: the
//! weather it warns of may outlast it.

use serde::Serialize;

use super::{Clock, Group, Reading};
use crate::engine::testimony::{Staleness, Testimony};
use crate::signal::same::{event, header::Header};
use crate::sked::noaa;
use crate::state::alerts::{AlertEnd, AlertMeta};
use crate::state::listen::PlayKind;
use crate::state::watch::{Seconds, CARRIER_HEARD_DB};
use crate::state::SdrMetrics;

/// The level is the mean of this many seconds.
pub const LEVEL_S: f64 = 5.0;
/// The change is between two means of this many seconds,
const CHANGE_MEAN_S: f64 = 30.0;
/// this far apart.
pub const CHANGE_OVER_S: f64 = 600.0;
/// The minutes of the hour given.
pub const MINUTES: usize = 60;

/// The transmitter a channel likely is: the nearest listed on it.
#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct Likely {
    pub call: &'static str,
    /// The place it is named after, and its state's two letters.
    pub site: &'static str,
    pub state: &'static str,
    pub watts: f64,
    pub km: f64,
    /// The way to it, degrees clockwise from north.
    pub bearing_deg: f64,
    /// The counties it serves, in alphabetical order.
    pub counties: Vec<&'static str>,
}

/// One of the seven channels.
#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct NoaaChannel {
    /// Its number, 1 to 7 by frequency.
    pub number: u8,
    /// Its frequency, Hz.
    pub hz: u64,
    /// Its level over the band's floor, dB.
    pub level_db: Reading<f64>,
    /// How much stronger it is than ten minutes ago, dB.
    pub change_db: Reading<f64>,
    /// Its level minute by minute over the last hour, oldest first; null for
    /// a minute with nothing measured.
    pub minutes_db: Vec<Option<f64>>,
    /// The transmitter it likely is.
    pub likely: Reading<Likely>,
}

/// A transmitter on the list round the station, on any of the channels.
#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct Listed {
    pub call: &'static str,
    /// Its channel's number.
    pub number: u8,
    pub km: f64,
    /// The way to it, degrees clockwise from north.
    pub bearing_deg: f64,
}

/// A place an alert is for.
#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct AlertPlace {
    /// Its six digits as sent: the part, the state, the county.
    pub code: String,
    /// The part of the county, as "northwest"; absent for all of it.
    pub part: Reading<&'static str>,
    /// The county; absent for a whole state and for a code not listed.
    pub county: Reading<&'static str>,
    /// Its state's two letters.
    pub state: Reading<&'static str>,
}

/// What an alert's header said.
#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct AlertHeader {
    /// The header as sent.
    pub text: String,
    /// The event's three letters.
    pub event: String,
    /// The event's name; absent for one not listed.
    pub name: Reading<&'static str>,
    /// `warning`, `watch`, `emergency`, `statement`, `test` or `control`.
    pub kind: Reading<&'static str>,
    /// Who began it.
    pub originator: Reading<&'static str>,
    /// The office or station that sent it, as `KILX/NWS`.
    pub sender: String,
    /// Where it is for.
    pub places: Vec<AlertPlace>,
    /// When it was sent.
    pub issued_unix_ms: Reading<i64>,
    /// Until when the message holds, which is not when the weather is over.
    pub holds_until_unix_ms: Reading<i64>,
}

/// An alert on one of the channels it was heard on.
#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct AlertCopy {
    /// What the play_alert command plays it by.
    pub id: u64,
    /// Its channel's number.
    pub number: u8,
    /// The copies of the header heard by when it was given, of three.
    pub copies: u8,
    /// How many of them said the same, each on its own.
    pub agreed: Reading<u8>,
    /// How far the header's bits stood out from their own spread, dB.
    pub decision_db: Reading<f64>,
    /// How the message kept ended: `lasting`, `heard`, `no end heard`,
    /// `the next began` or `channel left`.
    pub end: &'static str,
    /// Whether the stream broke in it.
    pub gap: bool,
    /// The message kept, seconds.
    pub sound_s: f64,
    /// Whether it is being played back now.
    pub playing: bool,
}

/// An alert heard.
#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct Alert {
    /// When its first header began, by the host's clock.
    pub heard_unix_ms: i64,
    /// What it said; absent for a header that began and was not read.
    pub header: Reading<AlertHeader>,
    /// The channels it was heard on: those that kept the message whole
    /// first, then the clearest.
    pub on: Vec<AlertCopy>,
}

impl Alert {
    /// The order it was first heard in, whatever the host's clock did since.
    pub fn first_id(&self) -> Option<u64> {
        self.on.iter().map(|c| c.id).min()
    }

    /// Whether its message still holds at `now_unix_ms`. One not read, or
    /// whose day could not be placed, is not known to.
    pub fn holds(&self, now_unix_ms: i64) -> bool {
        self.header
            .value()
            .and_then(|h| h.holds_until_unix_ms.value())
            .is_some_and(|&until| now_unix_ms < until)
    }
}

/// The seven channels.
#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct Noaa {
    /// The number of the channel listened to.
    pub listened: Reading<u8>,
    /// The number of the strongest channel heard.
    pub strongest: Reading<u8>,
    pub channels: Vec<NoaaChannel>,
    /// Every transmitter listed within reach of the station, nearest first:
    /// what is there, whether it is heard or not.
    pub listed: Reading<Vec<Listed>>,
    /// Every alert heard this session, on any channel, newest first.
    pub alerts: Vec<Alert>,
    /// Whose list the transmitters are from.
    pub listing: &'static str,
    /// The day it was fetched.
    pub listing_fetched: &'static str,
    /// The last hour second by second, for the waterfall.
    #[serde(skip)]
    pub seconds: Seconds,
    /// The stream's clock at the last level, which the seconds' times are on.
    #[serde(skip)]
    pub now_s: f64,
}

const NOT_WATCHING: &str = "NOAA Weather Radio is not watched";
const NO_POSITION: &str = "your position is not set";
const NOT_MEASURED: &str = "not measured yet";

/// The mean level of channel `i` over the seconds that ended after `from`
/// and up to `to`, dB; None when none did.
fn mean(seconds: &Seconds, i: usize, from: f64, to: f64) -> Option<f64> {
    let (sum, n) = seconds
        .iter()
        .rev()
        .skip_while(|s| s.at_s > to)
        .take_while(|s| s.at_s > from)
        .filter_map(|s| s.snr_db.get(i).copied().flatten())
        .fold((0.0, 0u32), |(sum, n), v| (sum + v, n + 1));
    (n > 0).then(|| sum / f64::from(n))
}

/// The last hour minute by minute, oldest first, a row of channels each:
/// the mean of what was measured in it, dB. In one pass, since a screen asks
/// at every frame.
fn minutes(seconds: &Seconds, channels: usize) -> Vec<Vec<Option<f64>>> {
    let now = seconds.back().map_or(0.0, |s| s.at_s);
    let mut sums = vec![vec![(0.0, 0u32); MINUTES]; channels];
    for s in seconds.iter() {
        let back = ((now - s.at_s) / 60.0) as usize;
        if back >= MINUTES {
            continue;
        }
        for (row, db) in sums.iter_mut().zip(&s.snr_db) {
            if let Some(db) = db {
                let m = &mut row[MINUTES - 1 - back];
                *m = (m.0 + db, m.1 + 1);
            }
        }
    }
    sums.into_iter()
        .map(|row| {
            row.into_iter()
                .map(|(sum, n)| (n > 0).then(|| sum / f64::from(n)))
                .collect()
        })
        .collect()
}

fn header(h: &Header, text: &str, heard_s: f64) -> AlertHeader {
    let issued = h.issued.unix(heard_s as i64);
    let no_date = || "its day is not near today".to_string();
    AlertHeader {
        text: text.to_string(),
        event: h.event.clone(),
        name: Reading::of(event::name(&h.event), || "not a listed event".to_string()),
        kind: Reading::of(
            event::kind(&h.event).map(|k| match k {
                event::Kind::Warning => "warning",
                event::Kind::Watch => "watch",
                event::Kind::Emergency => "emergency",
                event::Kind::Statement => "statement",
                event::Kind::Test => "test",
                event::Kind::Control => "control",
            }),
            || "not a listed event".to_string(),
        ),
        originator: Reading::of(event::originator(&h.originator), || {
            "not a listed originator".to_string()
        }),
        sender: h.sender.clone(),
        places: h
            .places
            .iter()
            .map(|p| {
                let code = p.code();
                AlertPlace {
                    part: Reading::of(p.part_name(), || "all of it".to_string()),
                    county: Reading::of(noaa::county(&code).map(|c| c.name), || {
                        if p.county == 0 {
                            "the whole state".to_string()
                        } else {
                            "not on the list".to_string()
                        }
                    }),
                    state: Reading::of(noaa::state(&code), || "not on the list".to_string()),
                    code,
                }
            })
            .collect(),
        issued_unix_ms: Reading::of(issued.map(|s| s * 1_000), no_date),
        holds_until_unix_ms: Reading::of(
            issued.map(|s| (s + 60 * i64::from(h.valid_min)) * 1_000),
            no_date,
        ),
    }
}

fn alert_copy(a: &AlertMeta, playing: Option<u64>) -> AlertCopy {
    let read = a.message.as_ref();
    let not_read = || "not read".to_string();
    AlertCopy {
        id: a.id,
        number: a.channel as u8 + 1,
        copies: a.copies,
        agreed: Reading::of(read.map(|m| m.copies.agreed), not_read),
        decision_db: Reading::of(read.map(|m| m.decision_db), not_read),
        end: match a.end {
            None => "lasting",
            Some(AlertEnd::Heard) => "heard",
            Some(AlertEnd::Missed) => "no end heard",
            Some(AlertEnd::Next) => "the next began",
            Some(AlertEnd::Left) => "channel left",
        },
        gap: a.gap,
        sound_s: a.sound_s,
        playing: playing == Some(a.id),
    }
}

/// The alerts kept, the same header off several channels as one.
fn alerts(m: &SdrMetrics) -> Vec<Alert> {
    let playing = m
        .listen
        .playback
        .filter(|p| p.kind == PlayKind::Alert)
        .map(|p| p.id);
    let mut out: Vec<Alert> = Vec::new();
    for a in &m.alerts.list() {
        let copy = alert_copy(a, playing);
        let heard_unix_ms = (a.heard_s * 1e3) as i64;
        let same = a.message.as_ref().and_then(|read| {
            out.iter_mut()
                .find(|o| o.header.value().is_some_and(|h| h.text == read.text))
        });
        match same {
            Some(one) => {
                one.on.push(copy);
                one.heard_unix_ms = one.heard_unix_ms.min(heard_unix_ms);
            }
            None => out.push(Alert {
                heard_unix_ms,
                header: Reading::of(
                    a.message
                        .as_ref()
                        .map(|m| header(&m.header, &m.text, a.heard_s)),
                    || "an alert began and could not be read".to_string(),
                ),
                on: vec![copy],
            }),
        }
    }
    for a in &mut out {
        let clear = |c: &AlertCopy| c.decision_db.value().copied().unwrap_or(f64::MIN);
        let cut = |c: &AlertCopy| c.gap || c.end == "channel left";
        a.on.sort_by(|x, y| {
            cut(x)
                .cmp(&cut(y))
                .then_with(|| clear(y).total_cmp(&clear(x)))
        });
    }
    out.sort_by_key(|a| std::cmp::Reverse(a.heard_unix_ms));
    out
}

/// The seven channels' readings, with their testimony.
pub fn noaa(m: &SdrMetrics, clock: Clock) -> Group<Noaa> {
    let w = &m.watch;
    let mut readings = Noaa {
        listened: Reading::Absent(NOT_WATCHING.to_string()),
        strongest: Reading::Absent(NOT_WATCHING.to_string()),
        channels: Vec::new(),
        listed: Reading::Absent(NOT_WATCHING.to_string()),
        alerts: alerts(m),
        listing: noaa::SOURCE,
        listing_fetched: noaa::fetched(),
        seconds: Seconds::default(),
        now_s: w.now_s,
    };
    let mut testimony = Testimony::resolve(
        m,
        Staleness::NotStreaming,
        None,
        w.levels.as_ref().map(|(at, _)| clock.unix_ms_of(*at)),
    );
    let Some(band) = w.band.filter(|b| b.id == "noaa") else {
        testimony.absent = Some(NOT_WATCHING.to_string());
        return Group {
            testimony,
            readings,
        };
    };
    let hour = &w.hour;
    let now = hour.back().map_or(0.0, |s| s.at_s);
    let position = m.home.position();
    let near = position.map(|(lat, lon)| noaa::within(lat, lon, noaa::REACH_KM));
    let likely = near.as_deref().map(noaa::nearest_on_each);
    let channels = band.channels();
    readings.listed = Reading::of(
        near.map(|near| {
            near.iter()
                .filter_map(|n| {
                    let i = channels.iter().position(|c| c.hz == n.transmitter.hz)?;
                    Some(Listed {
                        call: n.transmitter.call,
                        number: i as u8 + 1,
                        km: n.km,
                        bearing_deg: n.bearing_deg,
                    })
                })
                .collect()
        }),
        || NO_POSITION.to_string(),
    );
    let mut minutes = minutes(hour, channels.len());
    readings.channels = channels
        .iter()
        .enumerate()
        .map(|(i, c)| {
            let level = mean(hour, i, now - LEVEL_S, now);
            let then = now - CHANGE_OVER_S;
            let before = mean(hour, i, then - CHANGE_MEAN_S, then);
            let lately = mean(hour, i, now - CHANGE_MEAN_S, now);
            NoaaChannel {
                number: i as u8 + 1,
                hz: c.hz,
                level_db: Reading::of(level, || {
                    if hour.is_empty() {
                        NOT_MEASURED.to_string()
                    } else {
                        format!(
                            "outside the radio's window ({:.3} MHz)",
                            m.radio.frequency as f64 / 1e6
                        )
                    }
                }),
                change_db: Reading::of(lately.zip(before).map(|(a, b)| a - b), || {
                    "not measured ten minutes ago".to_string()
                }),
                minutes_db: std::mem::take(&mut minutes[i]),
                likely: match &likely {
                    None => Reading::Absent(NO_POSITION.to_string()),
                    Some(l) => Reading::of(
                        l.get(i).copied().flatten().map(|n| Likely {
                            call: n.transmitter.call,
                            site: n.transmitter.site,
                            state: n.transmitter.state,
                            watts: n.transmitter.watts,
                            km: n.km,
                            bearing_deg: n.bearing_deg,
                            counties: n.transmitter.counties(),
                        }),
                        || format!("none listed within {:.0} km", noaa::REACH_KM),
                    ),
                },
            }
        })
        .collect();
    readings.listened = match m.listen.tuning {
        None => Reading::Absent("nothing is listened to".to_string()),
        Some(t) => Reading::of(
            channels
                .iter()
                .position(|c| c.hz.abs_diff(t.hz) <= 2)
                .map(|i| i as u8 + 1),
            || "the listener is off the seven channels".to_string(),
        ),
    };
    let strongest = readings
        .channels
        .iter()
        .filter_map(|c| c.level_db.value().map(|&db| (c.number, db)))
        .filter(|&(_, db)| db >= CARRIER_HEARD_DB)
        .max_by(|a, b| a.1.total_cmp(&b.1));
    readings.strongest = Reading::of(strongest.map(|(n, _)| n), || {
        "no station heard yet".to_string()
    });
    readings.seconds = Seconds::clone(hour);
    Group {
        testimony,
        readings,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::state::watch::Second;
    use std::sync::Arc;

    /// A watch `len` seconds old, channel `i` at `level(i, second)`.
    fn watched(len: usize, level: impl Fn(usize, usize) -> Option<f64>) -> SdrMetrics {
        let mut m = SdrMetrics::fixture();
        m.home.latitude = Some(40.5);
        m.home.longitude = Some(-89.4);
        m.watch.watch(crate::signal::listen::bands::band("noaa"));
        m.watch.hour = Arc::new(
            (1..=len)
                .map(|s| {
                    Arc::new(Second {
                        at_s: s as f64,
                        snr_db: (0..7).map(|i| level(i, s)).collect(),
                        spectrum_dbfs: Vec::new(),
                    })
                })
                .collect(),
        );
        m
    }

    fn read(m: &SdrMetrics) -> Noaa {
        noaa(m, Clock::now()).readings
    }

    #[test]
    fn the_strongest_is_named_and_so_is_the_nearest_transmitter() {
        let r = read(&watched(20, |i, _| {
            Some([22.0, 9.0, 18.0, 41.0, 12.0, 33.0, 15.0][i])
        }));
        assert_eq!(r.strongest, Reading::Value(4));
        let four = &r.channels[3];
        assert_eq!(four.level_db, Reading::Value(41.0));
        let l = four.likely.value().expect("listed");
        assert_eq!((l.call, l.site, l.counties.len()), ("WXJ71", "Peoria", 9));
        assert_eq!(r.listing_fetched, crate::sked::noaa::fetched());
    }

    /// A message as the receiver gives it, `clear` dB clear.
    fn message(text: &str, clear: f64) -> crate::signal::same::receive::Message {
        use crate::signal::same::receive::{Copies, Message};
        Message {
            header: crate::signal::same::header::read(text.as_bytes())
                .unwrap()
                .0,
            text: text.to_string(),
            copies: Copies {
                heard: 2,
                agreed: 2,
            },
            decision_db: clear,
            clock_ppm: 0,
            from: 0,
            to: 0,
        }
    }

    /// Day 1 of 2026, 18:30 UTC.
    const HEARD_S: f64 = 1_767_292_200.0;
    const TORNADO: &str = "ZCZC-WXR-TOR-117143-017000-077555+0045-0011830-KILX/NWS-";

    #[test]
    fn one_header_off_two_channels_is_one_alert_the_clearest_first() {
        let m = watched(1, |_, _| Some(20.0));
        let first = m
            .alerts
            .begin(3, 162_475_000, HEARD_S, Some(message(TORNADO, 9.0)), 2);
        let clearer = m.alerts.begin(
            5,
            162_525_000,
            HEARD_S + 1.0,
            Some(message(TORNADO, 20.0)),
            2,
        );
        m.alerts.begin(0, 162_400_000, HEARD_S + 60.0, None, 1);
        let r = read(&m);
        assert_eq!(r.alerts.len(), 2);
        assert_eq!(
            r.alerts[0].header.absent(),
            Some("an alert began and could not be read")
        );
        let a = &r.alerts[1];
        assert_eq!(a.heard_unix_ms, HEARD_S as i64 * 1_000);
        let on: Vec<_> = a.on.iter().map(|c| (c.id, c.number)).collect();
        assert_eq!(on, [(clearer, 6), (first, 4)]);
        let h = a.header.value().unwrap();
        assert_eq!(h.name, Reading::Value("Tornado Warning"));
        assert_eq!(h.kind, Reading::Value("warning"));
        assert_eq!(h.issued_unix_ms, Reading::Value(HEARD_S as i64 * 1_000));
        assert_eq!(
            h.holds_until_unix_ms,
            Reading::Value((HEARD_S as i64 + 45 * 60) * 1_000)
        );
        let [part, state, sea] = &h.places[..] else {
            panic!("{:?}", h.places)
        };
        assert_eq!(part.county, Reading::Value("Peoria"));
        assert_eq!(part.part, Reading::Value("northwest"));
        assert_eq!(state.county.absent(), Some("the whole state"));
        assert_eq!(state.state, Reading::Value("IL"));
        assert_eq!(sea.county.absent(), Some("not on the list"));
    }

    /// What was heard is still there to play when the band is left.
    #[test]
    fn a_whole_message_goes_before_a_clearer_one_cut_short() {
        let m = SdrMetrics::fixture().rtlsdr().streaming();
        let whole = m
            .alerts
            .begin(3, 162_475_000, HEARD_S, Some(message(TORNADO, 20.0)), 2);
        m.alerts.end(whole, AlertEnd::Heard, 0);
        let cut = m
            .alerts
            .begin(5, 162_525_000, HEARD_S, Some(message(TORNADO, 30.0)), 2);
        m.alerts.end(cut, AlertEnd::Left, 0);
        let r = noaa(&m, Clock::now()).readings;
        assert_eq!(r.alerts[0].on[0].id, whole);
    }

    #[test]
    fn the_alerts_outlast_the_watch() {
        let mut m = watched(1, |_, _| Some(20.0));
        m.alerts
            .begin(3, 162_475_000, HEARD_S, Some(message(TORNADO, 9.0)), 2);
        m.watch.watch(None);
        let r = read(&m);
        assert!(r.channels.is_empty());
        assert_eq!(r.alerts.len(), 1);
    }

    #[test]
    fn under_ten_decibels_no_station_is_the_strongest() {
        let r = read(&watched(20, |_, _| Some(4.0)));
        assert_eq!(r.strongest.absent(), Some("no station heard yet"));
    }

    #[test]
    fn the_change_waits_for_ten_minutes_of_measuring() {
        let step = |_, s| Some(if s <= 100 { 10.0 } else { 16.0 });
        let young = read(&watched(300, step));
        assert_eq!(
            young.channels[0].change_db.absent(),
            Some("not measured ten minutes ago")
        );
        let old = read(&watched(690, step));
        let change = *old.channels[0].change_db.value().expect("measured");
        assert!((change - 6.0).abs() < 1e-9, "{change}");
    }

    #[test]
    fn the_hour_is_sixty_minutes_and_a_minute_unmeasured_is_a_hole() {
        let r = read(&watched(180, |_, s| {
            (!(61..=120).contains(&s)).then_some(20.0)
        }));
        let m = &r.channels[0].minutes_db;
        assert_eq!(m.len(), 60);
        assert_eq!(&m[57..], [Some(20.0), None, Some(20.0)]);
        assert!(m[..57].iter().all(Option::is_none));
    }

    #[test]
    fn with_no_position_no_transmitter_is_named() {
        let mut m = watched(20, |_, _| Some(20.0));
        m.home.latitude = None;
        assert_eq!(
            read(&m).channels[0].likely.absent(),
            Some("your position is not set")
        );
    }

    #[test]
    fn another_band_watched_is_not_weather_radio() {
        let mut m = SdrMetrics::fixture();
        m.watch.watch(crate::signal::listen::bands::band("pmr446"));
        let g = noaa(&m, Clock::now());
        assert_eq!(g.testimony.absent.as_deref(), Some(NOT_WATCHING));
        assert!(g.readings.channels.is_empty());
    }

    /// The list round the station holds each channel's likely transmitter
    /// and the others there too, none beyond the reach.
    #[test]
    fn what_is_listed_around_holds_the_likely_ones_and_more() {
        let mut m = watched(1, |_, _| Some(20.0));
        let r = noaa(&m, Clock::now()).readings;
        let listed = r.listed.value().unwrap();
        assert!(listed.len() > 7 && listed.iter().all(|l| l.km <= noaa::REACH_KM));
        for c in &r.channels {
            let likely = c.likely.value().unwrap();
            let first = listed.iter().find(|l| l.number == c.number).unwrap();
            assert_eq!(first.call, likely.call);
        }
        m.home.latitude = None;
        let r = noaa(&m, Clock::now()).readings;
        assert_eq!(r.listed.absent(), Some("your position is not set"));
    }
}
