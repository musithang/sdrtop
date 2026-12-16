// SPDX-License-Identifier: GPL-3.0-or-later
// Copyright (C) 2026 MusiThang <viktor.laszlo92@protonmail.com>

//! Watching a whole band of channels at once.
//!
//! - `band`: the band cut out of the radio's stream and slowed to a rate of
//!   its own, and every channel's level read from one spectrum of it, so the
//!   levels do not depend on the radio's rate or on any display's FFT.
//! - `track`: when each channel opened and closed, joined into
//!   conversations, with whether the listener heard them and their tone.
//! - `follow`: which channel the listener moves to, if any.
//! - `voice`: the signals of an amateur band's voice segment told apart
//!   (voices, carriers, data) from its spectrum, and the overs on one
//!   frequency from its level.
//! - `beacon`: what was heard of one turn of an International Beacon
//!   Project beacon: its dashes, and when its keying began.

pub mod band;
pub mod beacon;
pub mod follow;
pub mod lanes;
pub mod track;
pub mod voice;

pub use band::{
    heard, watch_centre_hz, BandSpec, BandWatch, ChannelPower, Levels, Measure, BAND_RATE_HZ,
    BELOW_HZ, CARRIER_HZ, DC_CLEARANCE_HZ, USABLE_SPAN,
};
pub use beacon::{dashes, keying_start, BEACON_HEARD_DB};
pub use follow::{next_channel, FollowMode, REPLY_HOLD_S};
pub use lanes::{LaneCutter, LANE_AUDIO_HZ};
pub use track::{Call, Over, Tracker, CLOSE_BELOW_DB, CONVERSATION_GAP_S, MAX_CALLS};
pub use voice::{overs, OverSpan, Sideband, Signal, SignalKind, VoiceFinder};
