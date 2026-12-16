// SPDX-License-Identifier: GPL-3.0-or-later
// Copyright (C) 2026 MusiThang <viktor.laszlo92@protonmail.com>

//! The shortwave screen's readings: the broadcasting bands where the
//! listener is, the stations of the band watched, the listened station's
//! card and the clock.
//!
//! **Heard and scheduled are two witnesses, kept apart.** What is heard is
//! the band watch's measure of a carrier; what is scheduled is the embedded
//! EiBi schedule's word for what should be on the air, dated by its season.
//! AM carries no name, so a station's name is only ever the schedule's, and
//! a carrier heard where the schedule has nothing says so.
//!
//! **Where the listener is, or nothing.** The region, the allocation, what
//! is aimed at the listener, the distance to a site and the light along the
//! path all need the position set under Options; without one each says
//! so, and every band is shown with the regions it is allocated in.

use std::time::{Duration, SystemTime, UNIX_EPOCH};

use serde::Serialize;

use super::{Clock, Group, Reading};
use crate::engine::testimony::{Staleness, Testimony};
use crate::geo::{itu, sphere, sun};
use crate::signal::listen::bands::{self, Allocation, Band};
use crate::sked::{self, Broadcast, Schedule};
use crate::state::watch::Carrier;
use crate::state::SdrMetrics;

const NO_PLACE: &str = "no position: set it under Options, Station";
const NOT_WATCHING: &str = "no shortwave band is watched: send the watch command with one";
const NOT_MEASURED: &str = "not measured yet";
const NOT_HEARD: &str = "not heard: no carrier 10 dB over the floor and over its neighbours";
const ON_DC: &str = "on the radio's own DC, where its offset is no station";
const NO_SITE: &str = "the schedule names no site";
const OFF_RASTER: &str = "between the raster's frequencies: carriers are measured every 5 kHz";

/// Where the listener is, by the position set under Options.
#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct Place {
    /// Degrees north.
    pub lat: f64,
    /// Degrees east.
    pub lon: f64,
    /// The ITU Region, 1 to 3, by the Radio Regulations' lines A, B and C.
    pub region: u8,
    /// Whether the place is in the Tropical Zone of its Region.
    pub tropical: bool,
}

/// What a band is to broadcasting where the listener is.
#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct Allotted {
    /// The low edge of the part allocated to broadcasting here, kHz.
    pub lo_khz: u32,
    /// Its high edge, kHz.
    pub hi_khz: u32,
    /// Whether it is allocated here only inside the Tropical Zone, which
    /// the place is outside.
    pub tropics_only: bool,
}

/// A band as it was when last watched.
#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct VisitReading {
    /// How many carriers were heard on it.
    pub heard: usize,
    /// How long ago, seconds.
    pub ago_s: f64,
}

/// One broadcasting band.
#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct BandTile {
    /// What the watch command names it by.
    pub id: String,
    /// Its name in metres.
    pub metres: u32,
    /// The whole band's low edge, every Region's pieces together, kHz.
    pub lo_khz: u32,
    /// Its high edge, kHz.
    pub hi_khz: u32,
    /// The Regions it is allocated to broadcasting in, 1 to 3.
    pub regions: Vec<u8>,
    /// Whether a piece of it is allocated only inside the Tropical Zone.
    pub tropical_band: bool,
    /// What it is where the listener is.
    pub allocation: Reading<Allotted>,
    /// How many broadcasts the schedule has on it now.
    pub scheduled: usize,
    /// When it was last watched, and what was heard.
    pub visit: Reading<VisitReading>,
    /// Whether it is the band watched.
    pub current: bool,
}

/// The light along the path from the listener to a site.
#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct PathReading {
    /// Great-circle distance, km.
    pub km: f64,
    /// The bearing from the listener, degrees from north.
    pub bearing_deg: f64,
    /// That bearing as one of eight compass points.
    pub compass: String,
    /// The sun's altitude at the path's midpoint, degrees.
    pub midpoint_sun_deg: f64,
    /// Whether the midpoint is in darkness: the sun more than 6 degrees
    /// under the horizon.
    pub dark: bool,
}

/// The site the schedule says a broadcast is sent from.
#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct SiteReading {
    /// The site's name, as the schedule's table of sites gives it.
    pub name: String,
    /// The country it is in.
    pub country: String,
    /// From the listener to it.
    pub path: Reading<PathReading>,
}

/// One broadcast, as the schedule gives it: what should be on the air, not
/// what was heard.
#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct Scheduled {
    /// The station, as the schedule names it.
    pub station: String,
    /// The country the station is of.
    pub country: String,
    /// The language, or languages, of the broadcast.
    pub language: String,
    /// The target area's code, as the schedule writes it.
    pub target: String,
    /// What that code names.
    pub target_words: Reading<String>,
    /// Whether the target area holds the listener.
    pub aimed: bool,
    /// When it begins, minutes after 00:00 UTC.
    pub start_utc_min: u16,
    /// When it ends, minutes after 00:00 UTC; 1440 is midnight.
    pub end_utc_min: u16,
    /// How long until it ends, seconds.
    pub left_s: f64,
    /// Where it is sent from.
    pub site: Reading<SiteReading>,
}

/// One raster frequency that is heard, scheduled or listened to.
#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct StationRow {
    /// The raster frequency, kHz.
    pub khz: u32,
    /// The carrier over the band's floor, dB, when one is heard.
    pub heard: Reading<f64>,
    /// What the schedule has on it now, aimed at the listener first, then
    /// the nearest.
    pub scheduled: Vec<Scheduled>,
    /// Whether any of it is aimed at the listener.
    pub aimed: bool,
    /// Whether it is the frequency listened to.
    pub listened: bool,
}

/// The station listened to.
#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct NowCard {
    /// The frequency listened to, kHz.
    pub khz: f64,
    /// The carrier over the band's floor, dB, when one is heard.
    pub heard: Reading<f64>,
    /// Its level over the last minute, oldest first, dB over the floor.
    pub minute: Vec<f64>,
    /// What the schedule has on it now.
    pub scheduled: Vec<Scheduled>,
    /// `AM` or `SAM`.
    pub mode: String,
    /// The listening width, Hz.
    pub width_hz: f64,
    /// Where sync AM's loop stands on the carrier.
    pub sync: Reading<super::listen::CarrierLock>,
}

/// The time, in UTC and where the listener is, and the schedule's season.
#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct ClockReading {
    /// Now, seconds since the Unix epoch.
    pub utc_unix_s: u64,
    /// The local time's offset from UTC, seconds, as the computer the
    /// engine runs on keeps it.
    pub local_offset_s: Reading<i32>,
    /// The sun's altitude at the listener, degrees.
    pub sun_alt_deg: Reading<f64>,
    /// Seconds to the top of the hour, when the stations say who they are.
    pub to_hour_s: u64,
    /// The schedule's season, `B26` for winter 2026/27.
    pub season: String,
    /// That season in words.
    pub season_words: String,
    /// The day the schedule was fetched, `YYYY-MM-DD`.
    pub fetched: String,
    /// The season now.
    pub now_season: String,
    /// Whether the schedule is the season now's.
    pub in_season: bool,
}

/// The shortwave screen's readings.
#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct Shortwave {
    /// The shortwave band watched.
    pub band: Reading<String>,
    /// Where the listener is.
    pub place: Reading<Place>,
    /// The bands allocated to broadcasting where the listener is, and the
    /// tropical ones marked; every band without a position.
    pub bands: Vec<BandTile>,
    /// The band's raster frequencies heard, scheduled or listened to, by
    /// frequency.
    pub stations: Vec<StationRow>,
    /// The station listened to.
    pub now: Reading<NowCard>,
    /// The time, and the schedule's season.
    pub clock: ClockReading,
}

/// The shortwave readings, with their testimony.
pub fn shortwave(m: &SdrMetrics, clock: Clock) -> Group<Shortwave> {
    shortwave_with(m, clock, sked::schedule())
}

/// The readings against `sked`.
pub(crate) fn shortwave_with(m: &SdrMetrics, clock: Clock, sked: &Schedule) -> Group<Shortwave> {
    let at = UNIX_EPOCH + Duration::from_millis(clock.unix_ms);
    let unix_s = clock.unix_ms / 1000;
    let place = m.home.position();
    let watched = m.watch.band.filter(|b| !bands::pieces(b).is_empty());
    let mut testimony = Testimony::resolve(
        m,
        Staleness::NotStreaming,
        None,
        m.watch.levels.as_ref().map(|(at, _)| clock.unix_ms_of(*at)),
    );
    if watched.is_none() {
        testimony.absent = Some(NOT_WATCHING.to_string());
    }
    let tiles = bands::shortwave()
        .filter_map(|b| tile(b, m, place, sked, at, clock, watched))
        .collect();
    let (stations, now) = match watched {
        None => (Vec::new(), Reading::Absent(NOT_WATCHING.to_string())),
        Some(b) => band_readings(m, b, place, sked, at, clock),
    };
    let subsolar = sun::subsolar(unix_s as f64);
    let season_now = sked::season_at(at);
    Group {
        testimony,
        readings: Shortwave {
            band: Reading::of(watched.map(|b| b.title.to_string()), || {
                NOT_WATCHING.to_string()
            }),
            place: Reading::of(
                place.map(|(lat, lon)| Place {
                    lat,
                    lon,
                    region: itu::region(lat, lon).number(),
                    tropical: itu::tropical(lat, lon),
                }),
                || NO_PLACE.to_string(),
            ),
            bands: tiles,
            stations,
            now,
            clock: ClockReading {
                utc_unix_s: unix_s,
                local_offset_s: Reading::of(local_offset_s(unix_s), || {
                    "the computer gives no local time zone".to_string()
                }),
                sun_alt_deg: Reading::of(place.map(|p| sun::altitude_deg(subsolar, p)), || {
                    NO_PLACE.to_string()
                }),
                to_hour_s: (3600 - unix_s % 3600) % 3600,
                season: sked.season.to_string(),
                season_words: sked.season.words(),
                fetched: sked.fetched.to_string(),
                now_season: season_now.to_string(),
                in_season: season_now == sked.season,
            },
        },
    }
}

/// A band's tile; None for a band not allocated where the listener is.
fn tile(
    b: &'static Band,
    m: &SdrMetrics,
    place: Option<(f64, f64)>,
    sked: &Schedule,
    at: SystemTime,
    clock: Clock,
    watched: Option<&'static Band>,
) -> Option<BandTile> {
    let (lo, hi) = khz_edges(b);
    let pieces = bands::pieces(b);
    let mut regions: Vec<u8> = pieces
        .iter()
        .flat_map(|p| p.regions.iter().map(|r| r.number()))
        .collect();
    regions.sort_unstable();
    regions.dedup();
    let allocation = match bands::allocation(b, place) {
        None => Reading::Absent(NO_PLACE.to_string()),
        Some(Allocation::Elsewhere(_)) => return None,
        Some(Allocation::Here { lo_khz, hi_khz }) => Reading::Value(Allotted {
            lo_khz,
            hi_khz,
            tropics_only: false,
        }),
        Some(Allocation::TropicsOnly) => Reading::Value(Allotted {
            lo_khz: lo,
            hi_khz: hi,
            tropics_only: true,
        }),
    };
    Some(BandTile {
        id: b.id.to_string(),
        metres: b.title.trim_end_matches(" m").parse().unwrap_or_default(),
        lo_khz: lo,
        hi_khz: hi,
        regions,
        tropical_band: pieces.iter().any(|p| p.tropics_only),
        allocation,
        scheduled: sked.on_air(lo as f32, hi as f32, at).len(),
        visit: Reading::of(
            m.watch.visits.get(b.id).map(|v| VisitReading {
                heard: v.heard,
                ago_s: clock.unix_ms.saturating_sub(unix_ms(v.at)) as f64 / 1e3,
            }),
            || "not watched since the program started".to_string(),
        ),
        current: watched.is_some_and(|w| w.id == b.id),
    })
}

/// The band's rows and the listened station's card.
fn band_readings(
    m: &SdrMetrics,
    b: &'static Band,
    place: Option<(f64, f64)>,
    sked: &Schedule,
    at: SystemTime,
    clock: Clock,
) -> (Vec<StationRow>, Reading<NowCard>) {
    let channels = b.channels();
    let (lo, hi) = khz_edges(b);
    let unix_s = clock.unix_ms / 1000;
    let mut on: Vec<Vec<&Broadcast>> = vec![Vec::new(); channels.len()];
    for bc in sked.on_air(lo as f32, hi as f32, at) {
        let hz = f64::from(bc.khz) * 1e3;
        let nearest = (0..channels.len()).min_by(|&x, &y| {
            let d = |i: usize| (channels[i].hz as f64 - hz).abs();
            d(x).total_cmp(&d(y))
        });
        if let Some(i) = nearest {
            on[i].push(bc);
        }
    }
    let levels = m.watch.levels.as_ref().map(|(_, l)| l);
    let outside = format!(
        "outside the radio's window ({:.3} MHz)",
        m.radio.frequency as f64 / 1e6
    );
    let heard = |i: usize| -> Reading<f64> {
        let (Some(l), Some(c)) = (levels, m.watch.carriers.get(i)) else {
            return Reading::Absent(NOT_MEASURED.to_string());
        };
        match c {
            Carrier::Heard => Reading::of(
                l.channels.get(i).copied().flatten().map(|p| p.snr_db),
                || outside.clone(),
            ),
            Carrier::Quiet => Reading::Absent(NOT_HEARD.to_string()),
            Carrier::OnDc => Reading::Absent(ON_DC.to_string()),
            Carrier::Outside => Reading::Absent(outside.clone()),
        }
    };
    let tuning = m.listen.tuning;
    let listened = tuning.and_then(|t| channels.iter().position(|c| c.hz.abs_diff(t.hz) <= 2));
    let schedule_of = |i: usize| -> Vec<Scheduled> {
        let mut out: Vec<Scheduled> = on[i]
            .iter()
            .map(|bc| scheduled(bc, sked, place, unix_s))
            .collect();
        let km = |s: &Scheduled| {
            s.site
                .value()
                .and_then(|site| site.path.value())
                .map_or(f64::INFINITY, |p| p.km)
        };
        out.sort_by(|a, b| b.aimed.cmp(&a.aimed).then(km(a).total_cmp(&km(b))));
        out
    };
    let rows = (0..channels.len())
        .filter(|&i| {
            matches!(m.watch.carriers.get(i), Some(Carrier::Heard))
                || !on[i].is_empty()
                || listened == Some(i)
        })
        .map(|i| {
            let scheduled = schedule_of(i);
            StationRow {
                khz: (channels[i].hz / 1000) as u32,
                heard: heard(i),
                aimed: scheduled.iter().any(|s| s.aimed),
                scheduled,
                listened: listened == Some(i),
            }
        })
        .collect();
    let now = match tuning {
        None => Reading::Absent("nothing is listened to".to_string()),
        Some(t) if !(lo..=hi).contains(&((t.hz / 1000) as u32)) => {
            Reading::Absent(format!("the listener is off {}", b.title))
        }
        Some(t) => Reading::Value(NowCard {
            khz: t.hz as f64 / 1e3,
            heard: listened.map_or_else(|| Reading::Absent(OFF_RASTER.to_string()), heard),
            minute: m.watch.listened_minute.iter().map(|&(_, db)| db).collect(),
            scheduled: listened.map_or_else(Vec::new, schedule_of),
            mode: crate::signal::listen::settings::name(t.mode.into()).to_string(),
            width_hz: t.bandwidth_hz,
            sync: super::listen::listen(m, clock).readings.sync,
        }),
    };
    (rows, now)
}

/// One broadcast as the screen shows it.
fn scheduled(bc: &Broadcast, sked: &Schedule, place: Option<(f64, f64)>, unix_s: u64) -> Scheduled {
    let of_day = (unix_s % 86_400) as i64;
    let end = i64::from(bc.end_min) * 60;
    let left = (end - of_day).rem_euclid(86_400);
    let country = |code: &str| sked.country(code).unwrap_or(code).to_string();
    let subsolar = sun::subsolar(unix_s as f64);
    Scheduled {
        station: bc.station.to_string(),
        country: country(bc.country),
        language: bc.language.to_string(),
        target: bc.target.to_string(),
        target_words: Reading::of(sked.target(bc.target), || {
            "a code the schedule's tables do not give".to_string()
        }),
        aimed: place.is_some_and(|(lat, lon)| sked::aims_at(bc.target, lat, lon)),
        start_utc_min: bc.start_min,
        end_utc_min: bc.end_min,
        left_s: left as f64,
        site: Reading::of(
            bc.site.map(|site| SiteReading {
                name: site.name.to_string(),
                country: country(site.country),
                path: Reading::of(
                    place.map(|home| {
                        let to = (site.lat, site.lon);
                        let km = sphere::distance_km(home, to);
                        let bearing = sphere::bearing_deg(home, to);
                        let mid = sphere::destination(home, bearing, km / 2.0);
                        let alt = sun::altitude_deg(subsolar, mid);
                        PathReading {
                            km,
                            bearing_deg: bearing,
                            compass: sphere::compass(bearing).to_string(),
                            midpoint_sun_deg: alt,
                            dark: alt < sun::TWILIGHT_DEG,
                        }
                    }),
                    || NO_PLACE.to_string(),
                ),
            }),
            || NO_SITE.to_string(),
        ),
    }
}

/// A shortwave band's edges, kHz: its lowest and highest carriers, every
/// Region's pieces together.
pub fn khz_edges(b: &Band) -> (u32, u32) {
    let pieces = bands::pieces(b);
    let lo = pieces.iter().map(|p| p.lo_khz).min().unwrap_or(0);
    let hi = pieces.iter().map(|p| p.hi_khz).max().unwrap_or(0);
    (lo, hi)
}

fn unix_ms(t: SystemTime) -> u64 {
    t.duration_since(UNIX_EPOCH)
        .map_or(0, |d| u64::try_from(d.as_millis()).unwrap_or(u64::MAX))
}

/// The local time's offset from UTC at `unix_s`, as the computer keeps it.
#[cfg(unix)]
pub(crate) fn local_offset_s(unix_s: u64) -> Option<i32> {
    let t = libc::time_t::try_from(unix_s).ok()?;
    // SAFETY: `localtime_r` writes into our own `tm` and returns a pointer to
    // it, or null on failure; only a scalar field is read.
    unsafe {
        let mut tm: libc::tm = std::mem::zeroed();
        if libc::localtime_r(&t, &mut tm).is_null() {
            return None;
        }
        i32::try_from(tm.tm_gmtoff).ok()
    }
}

#[cfg(not(unix))]
pub(crate) fn local_offset_s(_unix_s: u64) -> Option<i32> {
    None
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::signal::listen::bands::band;
    use crate::signal::listen::{Deemphasis, ListenMode};
    use crate::signal::watch::{ChannelPower, Levels};
    use crate::sked::{parse, utc, Schedule};
    use crate::state::listen::ListenTuning;
    use crate::state::watch::Carrier;
    use std::time::{Duration, Instant, UNIX_EPOCH};

    const SKED: &str = "# season B26\n\
# fetched 2026-12-05\n\
c\tROU\tRomania\n\
c\tCHN\tChina\n\
c\tAUT\tAustria\n\
b\t7205\t1900\t2100\tevery\t\t\tROU\tRadio Romania Int.\tRomanian\tEu\tGalbeni\tROU\t46.75\t26.69\n\
b\t7205\t1800\t2000\tevery\t\t\tCHN\tChina Radio Int.\tGerman\tEu\tKashi\tCHN\t39.4\t75.9\n\
b\t7205\t1900\t2000\tevery\t\t\tAUT\tA Local Test\tEnglish\tNAm\tMoosbrunn\tAUT\t48.0\t16.47\n\
b\t7350\t1900\t2000\tevery\t\t\tCHN\tChina Radio Int.\tEnglish\tFE\t\t\t\t\n\
b\t7250\t0600\t0700\tevery\t\t\tROU\tNot Now\tEnglish\tEu\t\t\t\t\n";

    fn sked() -> Schedule {
        parse(SKED).expect("the fixture parses")
    }

    /// 19:10 UTC on Wednesday 9 December 2026, or `at`.
    fn clock_at(at: std::time::SystemTime) -> Clock {
        Clock {
            now: Instant::now(),
            unix_ms: at.duration_since(UNIX_EPOCH).unwrap().as_millis() as u64,
        }
    }

    fn evening() -> Clock {
        clock_at(utc(2026, 12, 9, 19) + Duration::from_secs(600))
    }

    fn at(m: &SdrMetrics, clock: Clock) -> Shortwave {
        shortwave_with(m, clock, &sked()).readings
    }

    fn placed(lat: f64, lon: f64) -> SdrMetrics {
        let mut m = SdrMetrics::fixture();
        m.home.latitude = Some(lat);
        m.home.longitude = Some(lon);
        m
    }

    fn vienna() -> SdrMetrics {
        placed(48.21, 16.37)
    }

    /// 41 m watched, the listener on 7205, carriers heard at `heard`
    /// (kHz, dB over the floor).
    fn watching(mut m: SdrMetrics, heard: &[(u64, f64)]) -> SdrMetrics {
        let b = band("sw_41").unwrap();
        m.watch.watch(Some(b));
        let channels = b.channels();
        let snr = |hz: u64| heard.iter().find(|h| h.0 * 1000 == hz).map(|h| h.1);
        m.watch.levels = Some((
            Instant::now(),
            Levels {
                channels: channels
                    .iter()
                    .map(|c| {
                        let s = snr(c.hz).unwrap_or(1.0);
                        Some(ChannelPower {
                            dbfs: s - 100.0,
                            snr_db: s,
                        })
                    })
                    .collect(),
                spectrum_dbfs: vec![-100.0; 64],
                floor_dbfs: -100.0,
            },
        ));
        m.watch.carriers = channels
            .iter()
            .map(|c| {
                if snr(c.hz).is_some() {
                    Carrier::Heard
                } else {
                    Carrier::Quiet
                }
            })
            .collect();
        m.listen.tuning = Some(ListenTuning {
            mode: ListenMode::Am,
            hz: 7_205_000,
            bandwidth_hz: 9_000.0,
            deemphasis: Deemphasis::Us50,
        });
        m
    }

    fn row(s: &Shortwave, khz: u32) -> &StationRow {
        s.stations
            .iter()
            .find(|r| r.khz == khz)
            .unwrap_or_else(|| panic!("no row at {khz}"))
    }

    #[test]
    fn with_no_place_every_band_shows_and_nothing_is_aimed() {
        let s = at(&watching(SdrMetrics::fixture(), &[(7205, 28.0)]), evening());
        assert!(s.place.absent().is_some_and(|w| w.contains("position")));
        assert_eq!(
            s.bands.len(),
            crate::signal::listen::bands::shortwave().count()
        );
        assert!(s.bands.iter().all(|b| b.allocation.absent().is_some()));
        let tile = s.bands.iter().find(|b| b.id == "sw_75").unwrap();
        assert_eq!(tile.regions, vec![1, 3]);
        let rri = &row(&s, 7205).scheduled[0];
        assert!(!rri.aimed && !row(&s, 7205).aimed);
        let site = rri.site.value().expect("the schedule names Galbeni");
        assert!(site.path.absent().is_some_and(|w| w.contains("position")));
    }

    #[test]
    fn in_region_two_forty_one_metres_is_seventy_three_to_seventy_four() {
        let s = at(&placed(40.71, -74.0), evening());
        let p = s.place.value().unwrap();
        assert_eq!((p.region, p.tropical), (2, false));
        let tile = |id: &str| s.bands.iter().find(|b| b.id == id);
        let a = tile("sw_41").unwrap().allocation.value().unwrap();
        assert_eq!((a.lo_khz, a.hi_khz, a.tropics_only), (7300, 7400, false));
        let tropics = tile("sw_90").expect("a tropical band is shown, marked");
        assert!(tropics.allocation.value().unwrap().tropics_only);
        assert!(tile("sw_75").is_none(), "75 m is not Region 2's");
    }

    #[test]
    fn the_card_keeps_heard_apart_from_scheduled() {
        let s = at(&watching(vienna(), &[(7205, 28.0)]), evening());
        let now = s.now.value().expect("listening on the band");
        assert_eq!(now.khz, 7205.0);
        assert_eq!(now.heard.value(), Some(&28.0));
        assert_eq!(now.mode, "AM");
        let names: Vec<&str> = now.scheduled.iter().map(|b| b.station.as_str()).collect();
        assert_eq!(
            names,
            ["Radio Romania Int.", "China Radio Int.", "A Local Test"],
            "aimed first, then the nearer"
        );
        assert!(now.scheduled[0].aimed && now.scheduled[1].aimed && !now.scheduled[2].aimed);
        assert_eq!(
            now.scheduled[0].target_words.value().map(String::as_str),
            Some("Europe")
        );
        assert_eq!(now.scheduled[0].left_s, 110.0 * 60.0, "to 21:00");
        let r = row(&s, 7205);
        assert!(r.listened && r.aimed);
        assert_eq!(r.heard.value(), Some(&28.0));
        assert!(
            s.stations.iter().all(|r| r.khz != 7250),
            "not on the air now"
        );
        assert!(row(&s, 7350)
            .heard
            .absent()
            .is_some_and(|w| w.contains("not heard")));
    }

    #[test]
    fn a_site_far_off_says_how_far_and_whether_dark() {
        let s = at(&watching(vienna(), &[]), evening());
        let rri = &row(&s, 7205).scheduled[0];
        let site = rri.site.value().unwrap();
        assert_eq!(
            (site.name.as_str(), site.country.as_str()),
            ("Galbeni", "Romania")
        );
        let path = site.path.value().unwrap();
        assert!((path.km - 790.0).abs() < 10.0, "{} km", path.km);
        assert_eq!(path.compass, "E");
        assert!(
            path.dark,
            "the sun at the midpoint: {}",
            path.midpoint_sun_deg
        );
        let cri = &row(&s, 7350).scheduled[0];
        assert!(cri.site.absent().is_some_and(|w| w.contains("no site")));
    }

    #[test]
    fn an_unscheduled_carrier_has_no_schedule() {
        let s = at(&watching(vienna(), &[(7300, 22.0)]), evening());
        let r = row(&s, 7300);
        assert!(r.scheduled.is_empty() && !r.aimed);
        assert_eq!(r.heard.value(), Some(&22.0));
    }

    #[test]
    fn out_of_season_it_says_so() {
        let s = at(&vienna(), clock_at(utc(2027, 5, 1, 12)));
        assert!(!s.clock.in_season);
        assert_eq!(
            (s.clock.season.as_str(), s.clock.now_season.as_str()),
            ("B26", "A27")
        );
        let s = at(&vienna(), evening());
        assert!(s.clock.in_season);
        assert_eq!(s.clock.to_hour_s, 50 * 60);
        assert!(s.clock.sun_alt_deg.value().is_some_and(|a| *a < -6.0));
    }

    #[test]
    fn outside_the_window_stations_say_so() {
        let mut m = watching(vienna(), &[]);
        let (_, levels) = m.watch.levels.as_mut().unwrap();
        levels.channels.iter_mut().for_each(|c| *c = None);
        m.watch
            .carriers
            .iter_mut()
            .for_each(|c| *c = Carrier::Outside);
        let s = at(&m, evening());
        let r = row(&s, 7205);
        assert!(r
            .heard
            .absent()
            .is_some_and(|w| w.contains("outside the radio's window")));
        assert!(s.stations.iter().all(|r| r.heard.value().is_none()));
    }

    #[test]
    fn a_band_runs_from_its_lowest_carrier_to_its_highest() {
        let s = at(&vienna(), evening());
        let tile = s.bands.iter().find(|b| b.id == "sw_41").unwrap();
        assert_eq!((tile.lo_khz, tile.hi_khz), (7200, 7450));
        assert_eq!(khz_edges(band("sw_60").unwrap()), (4750, 5060));
    }
}
