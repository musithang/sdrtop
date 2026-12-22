// SPDX-License-Identifier: GPL-3.0-or-later
// Copyright (C) 2026 MusiThang <viktor.laszlo92@protonmail.com>

//! What the ADS-B receiver has heard: frame by frame, and aircraft by
//! aircraft.
//!
//! Written by `signal::adsb::worker`, read by the ADS-B views. A track and a
//! frame are each held behind an `Arc`, because the whole state is cloned for
//! every frame of the screen and a busy sky holds hundreds of both.
//!
//! **Every field is dated by the frame that said it** ([`Heard`]). An
//! aircraft's callsign, height, speed and position arrive in different frames
//! at different rates, so a track is not one reading but several, each with
//! its own age; nothing is refreshed by a frame that did not carry it, and a
//! true airspeed never fills the ground speed (POLICY.md, rule 2).
//!
//! **A position is a CPR pair's, or nothing.** One half fixes a place only
//! relative to a reference this receiver does not assume, so a lone half
//! leaves the aircraft unplaced and says why ([`NoPosition`]). The halves are
//! paired inside one receive epoch only: a break in the stream starts a new
//! epoch ([`AdsbState::break_epoch`]), and halves from either side of it are
//! never joined, because their sample times cannot be compared.
//!
//! **The aerial's horizon is measured** ([`AdsbState::horizon`]): for each
//! degree of bearing, the lowest elevation a position was ever resolved at
//! this session. Where nothing has flown it is `None`, never "blocked".
//!
//! The limits marked provisional are starting values, to be set from
//! captures of real traffic.

use std::collections::{BTreeMap, HashMap, VecDeque};
use std::sync::Arc;
use std::time::{Duration, Instant};

use crate::geo::sky;
use crate::signal::adsb::{
    resolve_airborne_cpr, AirspeedKind, Altitude, AltitudeSource, CprFormat, CprObservation,
    CprPairError, CprTimestamp, Df17Frame, Message, ReceiverStats, VelocityValue, VerticalRate,
};

pub use super::pager::PagerFeed as AdsbFeed;

/// Aircraft tracked at once; past it the one heard longest ago is let go.
/// Provisional.
pub const TRACKS_MAX: usize = 1000;

/// Frames kept, newest last. Provisional.
pub const FRAMES_MAX: usize = 2000;

/// An aircraft not heard for this long leaves the table. Provisional.
pub const TRACK_TTL: Duration = Duration::from_secs(60);

/// Frames an aircraft has to have sent before it is listed. The checksum has
/// 24 bits and the receiver tries about 13 000 readings of plain noise a
/// second against it, so one passes by chance every twenty minutes or so,
/// from an address nobody has. Two from the same address do not.
pub const FRAMES_TO_LIST: u64 = 2;

/// A position older than this is shown as dated history, not as where the
/// aircraft is. Provisional.
pub const POSITION_FRESH: Duration = Duration::from_secs(15);

/// Resolved positions kept per aircraft, for its track behind it: five
/// minutes at [`PATH_EVERY`], the PASSES lanes' reach back.
pub const PATH_MAX: usize = 300;

/// At most one position a second is kept in the track behind an aircraft:
/// it says a position about twice a second, and a tail drawn from every one
/// would hold half the minutes in the same memory.
pub const PATH_EVERY: Duration = Duration::from_secs(1);

/// Frame levels kept per aircraft, for its signal strip.
pub const LEVELS_MAX: usize = 64;

/// Degrees of bearing in [`AdsbState::horizon`]: one bin a degree.
pub const HORIZON_BINS: usize = 360;

/// Where in the stream, and when, a frame was received.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Stamp {
    /// The receive epoch: one unbroken run of samples at one tuning.
    pub epoch: u64,
    /// The frame's first IQ pair in the stream.
    pub pair: u64,
    /// Time since the epoch began, by the sample clock.
    pub elapsed: Duration,
    /// When the worker published it, for ages and expiry.
    pub at: Instant,
    /// The wall clock then, for display.
    pub unix_s: f64,
}

/// A value and the frame that said it.
#[derive(Clone, Debug, PartialEq)]
pub struct Heard<T> {
    pub value: T,
    pub stamp: Stamp,
}

/// A position resolved from a CPR pair.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Fix {
    pub latitude_deg: f64,
    pub longitude_deg: f64,
    /// Which altitude family the pair came from: the barometric or the GNSS
    /// position messages.
    pub source: AltitudeSource,
    /// The two halves it was resolved from.
    pub even: CprTimestamp,
    pub odd: CprTimestamp,
}

/// Why an aircraft has no position.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
pub enum NoPosition {
    /// No airborne position frame heard from it.
    #[default]
    NotHeard,
    /// One CPR half heard, and not yet the other.
    LoneHalf(CprFormat),
    /// Both halves heard, but they could not be paired.
    Refused(CprPairError),
}

/// The ground vector of a subtype 1 or 2 velocity frame.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Ground {
    pub speed_kt: f64,
    /// None when the aircraft stands still.
    pub track_deg: Option<f64>,
}

/// The air vector of a subtype 3 or 4 velocity frame: never a ground speed.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Air {
    pub kind: AirspeedKind,
    pub speed_kt: VelocityValue,
    pub heading_deg: Option<f64>,
}

/// One aircraft, by its ICAO address.
#[derive(Clone, Debug, PartialEq)]
pub struct Track {
    pub icao: u32,
    pub first: Stamp,
    pub last: Stamp,
    pub frames: u64,
    pub callsign: Option<Heard<String>>,
    /// The type code and the category code, which mean something only
    /// together.
    pub category: Option<Heard<(u8, u8)>>,
    pub baro: Option<Heard<Altitude>>,
    pub gnss: Option<Heard<Altitude>>,
    pub ground: Option<Heard<Ground>>,
    pub air: Option<Heard<Air>>,
    pub vertical: Option<Heard<VerticalRate>>,
    pub position: Option<Heard<Fix>>,
    /// Why the newest airborne position frame did not resolve a position.
    /// Meaningful while `position` is none or dated.
    pub unresolved: NoPosition,
    /// Positions resolved, oldest first, at most [`PATH_MAX`].
    pub path: VecDeque<Heard<Place>>,
    /// Each frame's preamble contrast, oldest first, at most [`LEVELS_MAX`].
    pub levels: VecDeque<Heard<f32>>,
}

impl Track {
    fn new(icao: u32, stamp: Stamp) -> Self {
        Track {
            icao,
            first: stamp,
            last: stamp,
            frames: 0,
            callsign: None,
            category: None,
            baro: None,
            gnss: None,
            ground: None,
            air: None,
            vertical: None,
            position: None,
            unresolved: NoPosition::NotHeard,
            path: VecDeque::new(),
            levels: VecDeque::new(),
        }
    }

    /// Whether it has been heard often enough to be an aircraft and not
    /// chance ([`FRAMES_TO_LIST`]).
    pub fn listed(&self) -> bool {
        self.frames >= FRAMES_TO_LIST
    }

    /// The height in feet the newest position frame or altitude reported,
    /// the barometric first: what the sky's elevation is worked from.
    pub fn height_ft(&self) -> Option<i32> {
        let feet = |h: &Option<Heard<Altitude>>| match h.as_ref().map(|h| h.value) {
            Some(Altitude::Feet(f)) => Some(f),
            _ => None,
        };
        feet(&self.baro).or_else(|| feet(&self.gnss))
    }
}

/// A resolved position, with the height the aircraft had last said when it
/// was resolved: a tail drawn in the sky needs each point's own height, not
/// today's carried back.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Place {
    pub latitude_deg: f64,
    pub longitude_deg: f64,
    pub feet: Option<i32>,
}

/// One frame as it was received.
#[derive(Clone, Debug, PartialEq)]
pub struct FrameEntry {
    /// Its number this session, from 1, never reused.
    pub n: u64,
    pub stamp: Stamp,
    pub bytes: [u8; 14],
    pub contrast: f32,
}

/// Whether what the radio delivers can be decoded.
#[derive(Clone, Copy, Debug, PartialEq, Default)]
pub enum Readiness {
    /// No block has reached the worker.
    #[default]
    Waiting,
    /// Tuned to 1090 MHz at a supported rate, and decoding.
    Listening,
    /// Tuned elsewhere: nothing is decoded.
    WrongCentre { centre_hz: u64 },
    /// At a rate this receiver is not qualified at: nothing is decoded.
    UnsupportedRate { rate_hz: f64 },
}

/// What the ADS-B view shows, set by its keys. The worker never touches it.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct AdsbView {
    /// The chosen aircraft by ICAO address: a resort does not move it.
    /// `None` follows the first in the list.
    pub selected: Option<u32>,
    /// The bearing the middle of the sky faces, degrees.
    pub facing_deg: u16,
    /// The map's edge, km.
    pub range_km: u16,
}

/// The map's ranges, km, in the order `z` steps through them.
pub const RANGES_KM: [u16; 6] = [25, 50, 100, 150, 250, 400];

/// How far the sky turns at a step, degrees.
pub const TURN_DEG: u16 = 45;

impl AdsbView {
    /// The next range, back to the first after the last; a range that is
    /// not one of them steps to the first above it.
    pub fn next_range(&mut self) -> u16 {
        self.range_km = RANGES_KM
            .iter()
            .copied()
            .find(|&r| r > self.range_km)
            .unwrap_or(RANGES_KM[0]);
        self.range_km
    }

    /// Turn the sky's middle a step clockwise or back.
    pub fn turn(&mut self, clockwise: bool) -> u16 {
        let step = if clockwise { TURN_DEG } else { 360 - TURN_DEG };
        self.facing_deg = (self.facing_deg + step) % 360;
        self.facing_deg
    }

    /// The aircraft one down or up `order` from the chosen one, the first
    /// when none is chosen or the chosen one has gone, held at the ends.
    pub fn step(&mut self, order: &[u32], down: bool) -> Option<u32> {
        if order.is_empty() {
            return None;
        }
        let at = self
            .selected
            .and_then(|s| order.iter().position(|&a| a == s));
        let next = match at {
            // Nothing chosen shows the first: a step down goes past it.
            None if down => order.len().min(2) - 1,
            None => 0,
            Some(i) if down => (i + 1).min(order.len() - 1),
            Some(i) => i.saturating_sub(1),
        };
        self.selected = Some(order[next]);
        self.selected
    }
}

impl Default for AdsbView {
    fn default() -> Self {
        AdsbView {
            selected: None,
            facing_deg: 180,
            range_km: 150,
        }
    }
}

#[derive(Clone, Debug)]
pub struct AdsbState {
    pub tracks: BTreeMap<u32, Arc<Track>>,
    /// Received frames, oldest first, at most [`FRAMES_MAX`].
    pub frames: VecDeque<Arc<FrameEntry>>,
    /// Frames accepted this session, including any let go.
    pub received: u64,
    /// The current receive epoch.
    pub epoch: u64,
    /// Per degree of bearing, the lowest elevation a position was resolved
    /// at this session; `None` where nothing was.
    pub horizon: [Option<f32>; HORIZON_BINS],
    /// The receiver's funnel over the session.
    pub stats: ReceiverStats,
    pub readiness: Readiness,
    pub feed: AdsbFeed,
    pub view: AdsbView,
    /// The newest even and odd half per aircraft and altitude family, waiting
    /// for its partner. Cleared with each epoch.
    halves: HashMap<(u32, bool), [Option<CprObservation>; 2]>,
}

impl Default for AdsbState {
    fn default() -> Self {
        AdsbState {
            tracks: BTreeMap::new(),
            frames: VecDeque::new(),
            received: 0,
            epoch: 0,
            horizon: [None; HORIZON_BINS],
            stats: ReceiverStats::default(),
            readiness: Readiness::Waiting,
            feed: AdsbFeed::default(),
            view: AdsbView::default(),
            halves: HashMap::new(),
        }
    }
}

impl AdsbState {
    /// A CRC-valid frame, received at `stamp` with its preamble `contrast`.
    /// `home` is the listener's position, for the horizon; without one the
    /// horizon is left as it is.
    pub fn heard(
        &mut self,
        frame: &Df17Frame,
        contrast: f32,
        stamp: Stamp,
        home: Option<(f64, f64)>,
    ) {
        self.received += 1;
        self.frames.push_back(Arc::new(FrameEntry {
            n: self.received,
            stamp,
            bytes: *frame.bytes(),
            contrast,
        }));
        while self.frames.len() > FRAMES_MAX {
            self.frames.pop_front();
        }

        let icao = frame.icao_address();
        if !self.tracks.contains_key(&icao) && self.tracks.len() >= TRACKS_MAX {
            let oldest = self
                .tracks
                .values()
                .min_by_key(|t| t.last.at)
                .map(|t| t.icao);
            if let Some(oldest) = oldest {
                self.tracks.remove(&oldest);
            }
        }
        let entry = self
            .tracks
            .entry(icao)
            .or_insert_with(|| Arc::new(Track::new(icao, stamp)));
        let track = Arc::make_mut(entry);
        track.frames += 1;
        track.last = stamp;
        track.levels.push_back(Heard {
            value: contrast,
            stamp,
        });
        while track.levels.len() > LEVELS_MAX {
            track.levels.pop_front();
        }

        match frame.message() {
            Message::Identification(id) => {
                if let Ok(callsign) = id.callsign {
                    track.callsign = dated(stamp, callsign);
                }
                if let Some(code) = id.category_code {
                    track.category = dated(stamp, (frame.type_code(), code));
                }
            }
            Message::AirbornePosition(p) => {
                if p.altitude != Altitude::Unavailable {
                    match p.altitude_source {
                        AltitudeSource::Barometric => track.baro = dated(stamp, p.altitude),
                        AltitudeSource::Geometric => track.gnss = dated(stamp, p.altitude),
                    }
                }
                let time = CprTimestamp {
                    epoch: stamp.epoch,
                    first_pair: stamp.pair,
                    elapsed: stamp.elapsed,
                };
                if let Some(half) = CprObservation::from_frame(frame, time) {
                    let key = (icao, p.altitude_source == AltitudeSource::Geometric);
                    let slots = self.halves.entry(key).or_default();
                    let (mine, other) = match p.cpr_format {
                        CprFormat::Even => (0, 1),
                        CprFormat::Odd => (1, 0),
                    };
                    slots[mine] = Some(half);
                    match slots[other] {
                        None => track.unresolved = NoPosition::LoneHalf(p.cpr_format),
                        Some(partner) => match resolve_airborne_cpr(half, partner) {
                            Err(why) => track.unresolved = NoPosition::Refused(why),
                            Ok(fix) => {
                                let place = (fix.latitude_deg, fix.longitude_deg);
                                track.position = dated(
                                    stamp,
                                    Fix {
                                        latitude_deg: fix.latitude_deg,
                                        longitude_deg: fix.longitude_deg,
                                        source: fix.altitude_source,
                                        even: fix.even,
                                        odd: fix.odd,
                                    },
                                );
                                let due = track.path.back().is_none_or(|last| {
                                    stamp.at.saturating_duration_since(last.stamp.at) >= PATH_EVERY
                                });
                                if due {
                                    track.path.push_back(Heard {
                                        value: Place {
                                            latitude_deg: fix.latitude_deg,
                                            longitude_deg: fix.longitude_deg,
                                            feet: track.height_ft(),
                                        },
                                        stamp,
                                    });
                                }
                                while track.path.len() > PATH_MAX {
                                    track.path.pop_front();
                                }
                                if let (Some(home), Some(ft)) = (home, track.height_ft()) {
                                    let look = sky::look(home, place, f64::from(ft) * 0.3048);
                                    let bin = (look.bearing_deg as usize) % HORIZON_BINS;
                                    let el = look.elevation_deg as f32;
                                    if self.horizon[bin].is_none_or(|low| el < low) {
                                        self.horizon[bin] = Some(el);
                                    }
                                }
                            }
                        },
                    }
                }
            }
            Message::AirborneVelocity(v) => {
                match v.horizontal {
                    crate::signal::adsb::HorizontalVelocity::Ground { .. } => {
                        if let Some((speed_kt, track_deg)) = v.horizontal.ground_speed_and_track() {
                            track.ground = dated(
                                stamp,
                                Ground {
                                    speed_kt,
                                    track_deg,
                                },
                            );
                        }
                    }
                    crate::signal::adsb::HorizontalVelocity::Air {
                        kind,
                        speed_knots,
                        heading_deg,
                    } => {
                        track.air = dated(
                            stamp,
                            Air {
                                kind,
                                speed_kt: speed_knots,
                                heading_deg,
                            },
                        );
                    }
                }
                if let Some(rate) = v.vertical_rate {
                    if rate.feet_per_minute != VelocityValue::Unavailable {
                        track.vertical = dated(stamp, rate);
                    }
                }
            }
            Message::UnsupportedTypeCode(_) | Message::UnsupportedVelocitySubtype(_) => {}
        }
    }

    /// The stream broke, or was retuned: a new epoch begins, and no half
    /// waiting from the old one is paired across it.
    pub fn break_epoch(&mut self) {
        self.epoch += 1;
        self.halves.clear();
    }

    /// Let go of every aircraft not heard for [`TRACK_TTL`], and their
    /// waiting halves.
    pub fn expire(&mut self, now: Instant) {
        self.tracks
            .retain(|_, t| now.saturating_duration_since(t.last.at) <= TRACK_TTL);
        let tracks = &self.tracks;
        self.halves.retain(|(icao, _), _| tracks.contains_key(icao));
    }

    /// Everything heard, forgotten; the epoch moves on, the user's view stays.
    pub fn clear(&mut self) {
        let view = self.view;
        let epoch = self.epoch + 1;
        *self = AdsbState::default();
        self.view = view;
        self.epoch = epoch;
    }
}

/// `value`, said by the frame at `stamp`.
fn dated<T>(stamp: Stamp, value: T) -> Option<Heard<T>> {
    Some(Heard { value, stamp })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::signal::adsb::testing::{
        IDENTIFICATION, POSITION_EVEN, POSITION_ODD, VELOCITY_AIR, VELOCITY_GROUND,
    };

    fn frame(bytes: [u8; 14]) -> Df17Frame {
        Df17Frame::try_from(bytes.as_slice()).unwrap()
    }

    fn stamp(base: Instant, epoch: u64, seconds: f64) -> Stamp {
        Stamp {
            epoch,
            pair: (seconds * 2.5e6) as u64,
            elapsed: Duration::from_secs_f64(seconds),
            at: base + Duration::from_secs_f64(seconds),
            unix_s: 1.8e9 + seconds,
        }
    }

    const POS_40621D: u32 = 0x40_62_1D;

    /// The published identification names KLM1023, dated by its frame.
    #[test]
    fn an_identification_names_the_aircraft() {
        let base = Instant::now();
        let mut s = AdsbState::default();
        s.heard(&frame(IDENTIFICATION), 0.8, stamp(base, 0, 1.0), None);
        let t = &s.tracks[&0x48_40_D6];
        let callsign = t.callsign.as_ref().unwrap();
        assert_eq!(callsign.value, "KLM1023");
        assert_eq!(callsign.stamp.elapsed, Duration::from_secs(1));
        assert_eq!((t.frames, s.received, s.frames.len()), (1, 1, 1));
        assert!(t.position.is_none());
    }

    /// The published pair resolves to its published place in either order,
    /// and a lone half says it is waiting for the other.
    #[test]
    fn a_cpr_pair_places_the_aircraft_in_either_order() {
        for (first, second) in [(POSITION_ODD, POSITION_EVEN), (POSITION_EVEN, POSITION_ODD)] {
            let base = Instant::now();
            let mut s = AdsbState::default();
            s.heard(&frame(first), 0.5, stamp(base, 0, 0.0), None);
            let t = &s.tracks[&POS_40621D];
            assert!(t.position.is_none());
            assert!(matches!(t.unresolved, NoPosition::LoneHalf(_)));
            assert_eq!(t.baro.as_ref().unwrap().value, Altitude::Feet(38_000));

            s.heard(&frame(second), 0.5, stamp(base, 0, 2.0), None);
            let t = &s.tracks[&POS_40621D];
            let fix = t.position.as_ref().unwrap();
            if second == POSITION_EVEN {
                assert!((fix.value.latitude_deg - 52.2572021484).abs() < 1e-6);
                assert!((fix.value.longitude_deg - 3.9193725586).abs() < 1e-6);
            }
            assert_eq!(t.path.len(), 1);
            assert_eq!(t.path[0].value.feet, Some(38_000));
        }
    }

    /// Positions half a second apart keep one point in the track; a second
    /// on, the next.
    #[test]
    fn the_track_behind_keeps_a_point_a_second() {
        let base = Instant::now();
        let mut s = AdsbState::default();
        let at = |seconds: f64| Stamp {
            epoch: 0,
            pair: (seconds * 2.5e6) as u64,
            elapsed: Duration::from_secs_f64(seconds),
            at: base + Duration::from_secs_f64(seconds),
            unix_s: 0.0,
        };
        let odd = frame(POSITION_ODD);
        let even = frame(POSITION_EVEN);
        s.heard(&odd, 0.5, at(0.0), None);
        s.heard(&even, 0.5, at(0.5), None);
        s.heard(&odd, 0.5, at(1.0), None);
        s.heard(&even, 0.5, at(1.6), None);
        assert_eq!(s.tracks[&POS_40621D].path.len(), 2);
    }

    #[test]
    fn the_range_steps_through_and_wraps() {
        let mut v = AdsbView::default();
        assert_eq!(v.next_range(), 250);
        assert_eq!(v.next_range(), 400);
        assert_eq!(v.next_range(), 25);
        v.range_km = 120;
        assert_eq!(v.next_range(), 150);
    }

    #[test]
    fn the_sky_turns_by_eighths_both_ways() {
        let mut v = AdsbView::default();
        assert_eq!(v.turn(true), 225);
        v.facing_deg = 0;
        assert_eq!(v.turn(false), 315);
    }

    /// The choice is by address: a reorder keeps it, a step moves from it,
    /// and nothing chosen starts from the first shown.
    #[test]
    fn a_step_moves_from_the_chosen_address() {
        let mut v = AdsbView::default();
        assert_eq!(v.step(&[7, 8, 9], true), Some(8));
        assert_eq!(v.step(&[9, 8, 7], true), Some(7));
        assert_eq!(v.step(&[9, 8, 7], true), Some(7));
        assert_eq!(v.step(&[9, 8, 7], false), Some(8));
        assert_eq!(v.step(&[], false), None);
        let mut v = AdsbView::default();
        assert_eq!(v.step(&[7, 8], false), Some(7));
    }

    /// Halves from either side of a break are never paired.
    #[test]
    fn no_pair_is_made_across_an_epoch() {
        let base = Instant::now();
        let mut s = AdsbState::default();
        s.heard(&frame(POSITION_ODD), 0.5, stamp(base, 0, 0.0), None);
        s.break_epoch();
        s.heard(&frame(POSITION_EVEN), 0.5, stamp(base, 1, 2.0), None);
        let t = &s.tracks[&POS_40621D];
        assert!(t.position.is_none());
        assert_eq!(t.unresolved, NoPosition::LoneHalf(CprFormat::Even));
    }

    /// Halves more than ten seconds apart are refused, and say so.
    #[test]
    fn halves_too_far_apart_are_refused_with_the_reason() {
        let base = Instant::now();
        let mut s = AdsbState::default();
        s.heard(&frame(POSITION_ODD), 0.5, stamp(base, 0, 0.0), None);
        s.heard(&frame(POSITION_EVEN), 0.5, stamp(base, 0, 12.0), None);
        let t = &s.tracks[&POS_40621D];
        assert!(t.position.is_none());
        assert_eq!(t.unresolved, NoPosition::Refused(CprPairError::Stale));
    }

    /// A ground vector fills the ground speed; an air vector never does.
    #[test]
    fn an_airspeed_never_fills_the_ground_speed() {
        let base = Instant::now();
        let mut s = AdsbState::default();
        s.heard(&frame(VELOCITY_GROUND), 0.5, stamp(base, 0, 0.0), None);
        s.heard(&frame(VELOCITY_AIR), 0.5, stamp(base, 0, 1.0), None);
        let ground = &s.tracks[&0x48_50_20];
        let g = ground.ground.as_ref().unwrap().value;
        assert!((g.track_deg.unwrap() - 182.88).abs() < 0.01);
        assert!(ground.air.is_none());
        let vr = ground.vertical.as_ref().unwrap().value;
        assert_eq!(vr.feet_per_minute, VelocityValue::Nominal(-832));

        let air = &s.tracks[&0xA0_5F_21];
        assert!(air.ground.is_none());
        let a = air.air.as_ref().unwrap().value;
        assert_eq!(
            (a.kind, a.speed_kt),
            (AirspeedKind::True, VelocityValue::Nominal(375))
        );
    }

    /// An aircraft not heard for a minute is let go; one heard is kept.
    #[test]
    fn a_silent_aircraft_is_let_go_after_its_ttl() {
        let base = Instant::now();
        let mut s = AdsbState::default();
        s.heard(&frame(IDENTIFICATION), 0.5, stamp(base, 0, 0.0), None);
        s.heard(&frame(VELOCITY_GROUND), 0.5, stamp(base, 0, 30.0), None);
        s.expire(base + TRACK_TTL + Duration::from_secs(1));
        assert!(!s.tracks.contains_key(&0x48_40_D6));
        assert!(s.tracks.contains_key(&0x48_50_20));
    }

    /// Past the table's capacity the aircraft heard longest ago goes.
    #[test]
    fn past_capacity_the_longest_silent_aircraft_goes() {
        let base = Instant::now();
        let mut s = AdsbState::default();
        s.heard(&frame(IDENTIFICATION), 0.5, stamp(base, 0, 0.0), None);
        for i in 1..TRACKS_MAX as u32 {
            let t = Track::new(i, stamp(base, 0, 1.0));
            s.tracks.insert(i, Arc::new(t));
        }
        assert_eq!(s.tracks.len(), TRACKS_MAX);
        s.heard(&frame(VELOCITY_GROUND), 0.5, stamp(base, 0, 2.0), None);
        assert_eq!(s.tracks.len(), TRACKS_MAX);
        assert!(!s.tracks.contains_key(&0x48_40_D6));
        assert!(s.tracks.contains_key(&0x48_50_20));
    }

    /// A resolved position lowers the horizon at its bearing only, with a
    /// station position; elsewhere it stays unknown.
    #[test]
    fn a_resolved_position_marks_the_horizon_at_its_bearing() {
        let base = Instant::now();
        let home = (52.0, 3.0);
        let mut s = AdsbState::default();
        s.heard(&frame(POSITION_ODD), 0.5, stamp(base, 0, 0.0), Some(home));
        s.heard(&frame(POSITION_EVEN), 0.5, stamp(base, 0, 2.0), Some(home));
        let look = sky::look(home, (52.2572021484, 3.9193725586), 38_000.0 * 0.3048);
        let bin = look.bearing_deg as usize;
        let el = s.horizon[bin].unwrap();
        assert!((f64::from(el) - look.elevation_deg).abs() < 1e-4);
        assert_eq!(s.horizon.iter().filter(|b| b.is_some()).count(), 1);

        let mut nowhere = AdsbState::default();
        nowhere.heard(&frame(POSITION_ODD), 0.5, stamp(base, 0, 0.0), None);
        nowhere.heard(&frame(POSITION_EVEN), 0.5, stamp(base, 0, 2.0), None);
        assert!(nowhere.horizon.iter().all(Option::is_none));
    }

    /// The frame history keeps the newest, numbered without reuse.
    #[test]
    fn the_frame_history_keeps_the_newest() {
        let base = Instant::now();
        let mut s = AdsbState::default();
        for i in 0..FRAMES_MAX + 5 {
            s.heard(
                &frame(VELOCITY_GROUND),
                0.5,
                stamp(base, 0, i as f64 * 0.01),
                None,
            );
        }
        assert_eq!(s.frames.len(), FRAMES_MAX);
        assert_eq!(s.frames.front().unwrap().n, 6);
        assert_eq!(s.frames.back().unwrap().n, FRAMES_MAX as u64 + 5);
    }
}
