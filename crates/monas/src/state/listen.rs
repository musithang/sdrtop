// SPDX-License-Identifier: GPL-3.0-or-later
// Copyright (C) 2026 MusiThang <viktor.laszlo92@protonmail.com>

//! Listening: what was asked to be heard, and what the worker heard.
//!
//! **Two frequencies.** The radio's centre is `radio.frequency`; the
//! listening frequency is here, and may sit anywhere in the captured span. A
//! move of the listening frequency inside the span costs no retune.

use std::collections::BTreeMap;
use std::time::Instant;

use crate::signal::listen::clock::ClockReading;
use crate::signal::listen::{Deemphasis, Level, ListenMode, SquelchKind, SquelchState};
use crate::state::PagerFeed;

/// What is to be heard.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct ListenTuning {
    pub mode: ListenMode,
    /// The listening frequency, Hz.
    pub hz: u64,
    /// The channel's width, edge to edge, Hz.
    pub bandwidth_hz: f64,
    pub deemphasis: Deemphasis,
}

/// What the worker heard on its last block.
#[derive(Clone, Debug, PartialEq)]
pub struct Heard {
    pub at: Instant,
    /// The channel's power and noise, once measured.
    pub level: Option<Level>,
    pub squelch: SquelchState,
    /// Whether left and right differ, and the broadcast pilot's deviation,
    /// Hz, while it is followed.
    pub stereo: bool,
    pub pilot_hz: Option<f32>,
    /// What the demodulator added to reach full scale, dB, where it adds
    /// anything (AM).
    pub gain_db: Option<f32>,
    /// The CTCSS tone on the channel, Hz.
    pub tone_hz: Option<f32>,
    /// Sync AM's loop on the carrier.
    pub sync: Option<crate::signal::listen::SyncLock>,
    /// The steady carriers a sideband's notch takes out, Hz of the sound.
    pub notched_hz: Vec<f32>,
    /// The share of the block the noise blanker cut out, 0 to 1; None
    /// where it does not run (FM).
    pub blanked: Option<f64>,
    /// The loudest sample of the block's sound after the squelch, dB under
    /// full scale; None for a block of silence.
    pub peak_dbfs: Option<f64>,
}

/// RDS on the channel listened to.
#[derive(Clone, Debug, PartialEq)]
pub struct ListenRds {
    /// What the decoder has read: the name, the programme type, PI, RadioText.
    pub data: crate::signal::rds::RdsData,
    /// Whether the decoder holds block sync now.
    pub sync: bool,
    /// When the last good group arrived.
    pub last_group: Option<Instant>,
}

/// A station's name as its RDS gave it, whole, remembered by the frequency
/// it was heard on, for the dial.
#[derive(Clone, Debug, PartialEq)]
pub struct StationName {
    pub ps: String,
    pub pty: Option<u8>,
    pub pi: Option<u16>,
    /// When it was last read whole.
    pub heard: Instant,
}

/// What you hear, drawn: the spectrogram of the sound after the squelch.
#[derive(Clone, Debug, PartialEq)]
pub struct HeardSpectrum {
    /// The bands' edges, Hz, lowest first.
    pub edges_hz: std::sync::Arc<Vec<f32>>,
    /// The columns, oldest first, each a band's power in dB under full scale.
    pub columns: std::sync::Arc<Vec<Vec<f32>>>,
    /// The time a column stands for, seconds.
    pub column_s: f64,
    /// The same sound in more bands and shorter columns, for a picture in
    /// pixels.
    pub fine: std::sync::Arc<Vec<std::sync::Arc<[f32]>>>,
}

/// The most names remembered: the ones longest unheard go first.
pub const MAX_NAMES: usize = 64;

/// Where the sound stands on its way out.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Output {
    /// Whether something takes the sound: a sink has pulled from the ring
    /// lately. Nothing below is measured while nothing is.
    pub taken: bool,
    /// Sound waiting in the ring, seconds.
    pub latency_s: Option<f64>,
    /// How much faster the sink's clock runs than the radio's, measured
    /// over the last minute; absent until a minute has run.
    pub clock: Option<ClockReading>,
    /// Times the sink found the ring empty, and times the ring was too full
    /// and dropped its oldest sound.
    pub underruns: u64,
    pub overruns: u64,
}

/// What a playback plays.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub enum PlayKind {
    /// An over of the session, by its id. See [`crate::state::overs`].
    #[default]
    Over,
    /// A clip of the listened frequency's last two minutes, by its id, from
    /// and to seconds of the listen feed. See [`crate::state::earlier`].
    Earlier { from_s: f64, to_s: f64 },
    /// An alert of NOAA Weather Radio, by its id. See
    /// [`crate::state::alerts`].
    Alert,
}

/// Something heard before, played back in place of live.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Playback {
    /// The over's id, or the clip's.
    pub id: u64,
    pub kind: PlayKind,
    /// How much of it has been played, and how long it is, seconds.
    pub played_s: f64,
    pub length_s: f64,
    /// Which over back it is, 1 the newest, when it was asked for.
    pub back: usize,
    /// How long the live channel was heard meanwhile, seconds: what the
    /// playback made you miss.
    pub missed_s: f64,
}

/// The listening state.
#[derive(Clone, Debug, PartialEq)]
pub struct ListenState {
    /// What is to be heard; None while nothing is, and the feed is off.
    pub tuning: Option<ListenTuning>,
    pub squelch: SquelchKind,
    /// The sound's level, from silence at 0 to full scale at 1.
    pub volume: f32,
    pub muted: bool,
    /// Whether the voice modes' noise reduction runs.
    pub denoise: bool,
    /// The last block's readings.
    pub heard: Option<Heard>,
    /// Why nothing can be heard, when nothing can: a channel the captured
    /// span does not hold, a stream too slow for the mode.
    pub silent_why: Option<String>,
    pub output: Output,
    /// Where the sound goes, by sink (`speakers`, ...): what each plays
    /// on, or why it cannot. A sink not wanted is not here.
    pub sinks: BTreeMap<String, Result<String, String>>,
    /// Where the sound is sent over UDP, when it is.
    pub udp: Option<crate::audio::udp::UdpTarget>,
    /// RDS on the channel, while it is broadcast FM and something was read.
    pub rds: Option<ListenRds>,
    /// The names read whole, by the frequency they were heard on.
    pub names: BTreeMap<u64, StationName>,
    /// What you hear, drawn.
    pub heard_spectrum: Option<HeardSpectrum>,
    /// Where the sound is served over TCP, when it is.
    pub tcp: Option<crate::audio::tcp::TcpTarget>,
    /// The feed's account. Its gaps are each a fade in the sound.
    pub feed: PagerFeed,
    /// An over played back in place of live, while one is.
    pub playback: Option<Playback>,
    /// The over last played back, which the next step back starts from;
    /// None once live is asked for again.
    pub last_played: Option<u64>,
}

impl Default for ListenState {
    fn default() -> Self {
        Self {
            tuning: None,
            squelch: SquelchKind::Off,
            volume: 1.0,
            muted: false,
            denoise: true,
            heard: None,
            silent_why: None,
            output: Output::default(),
            sinks: BTreeMap::new(),
            udp: None,
            tcp: None,
            rds: None,
            names: BTreeMap::new(),
            heard_spectrum: None,
            feed: PagerFeed::default(),
            playback: None,
            last_played: None,
        }
    }
}
