// SPDX-License-Identifier: GPL-3.0-or-later
// Copyright (C) 2026 MusiThang <viktor.laszlo92@protonmail.com>

//! The path from one router to the antenna, second by second, as
//! [`crate::signal::net::paths`] last worked it out from its beacons.
//!
//! **Two questions, never one word for both.** `over_noise` is how much the
//! path is changing now; `since` is how far it is from the picture that was
//! kept. A path that changed once and stayed is steady now, and far from the
//! picture.

use std::collections::VecDeque;
use std::sync::Arc;

use crate::signal::wifi::dsss::path::TONES;

/// How long what is changing now looks back, in seconds.
pub const WINDOW_S: f64 = 5.0;

/// How long a picture is taken over, in whole seconds, and the fewest
/// beacons one is made of: it waits on until it has them.
pub const PICTURE_S: u64 = 5;
pub const PICTURE_MIN: usize = 25;

/// The fewest pairs of beacons a figure is the median of: under half of what
/// [`WINDOW_S`] holds at the usual ten a second.
pub const PAIRS_MIN: usize = 20;

/// Over this the path is changing now, up to it it stays.
///
/// **Fixed before the takes it was judged on**, a HackRF One on channel 11
/// and a router a wall away, in windows of [`WINDOW_S`]: of 48 with the room
/// empty or somebody sitting in it, none was over (0.98 to 1.30); of 24 with
/// somebody walking in it, all were (3.17 to 12.97).
pub const CHANGING_OVER: f64 = 1.35;

/// How long without a beacon before a network counts as silent.
pub const SILENT_S: f64 = 10.0;

/// Seconds kept: five minutes.
pub const ROWS_KEPT: usize = 300;

/// Networks kept at once.
pub const NETWORKS_KEPT: usize = 32;

/// A level in dB and its one sigma.
pub type Level = (f32, f32);

/// A network heard to beacon in 802.11b.
#[derive(Clone, Debug, PartialEq)]
pub struct PathNetwork {
    pub bssid: [u8; 6],
    /// The octets as sent; `None` for a network that hides its name.
    pub ssid: Option<Vec<u8>>,
    pub interval_tu: u16,
    /// Its beacons read over the last [`WINDOW_S`].
    pub beacons: u16,
    /// Seconds since the last of them.
    pub silent_s: f64,
}

impl PathNetwork {
    /// The beacons it should have sent over [`WINDOW_S`], by its own word.
    /// `None` where it states no interval.
    pub fn due(&self) -> Option<f64> {
        (self.interval_tu > 0).then(|| WINDOW_S / (f64::from(self.interval_tu) * 1024e-6))
    }
}

/// One second of the path.
#[derive(Clone, Debug, PartialEq)]
pub struct PathSecond {
    /// Whole seconds since the network was chosen.
    pub at: u64,
    /// Beacons read in it.
    pub beacons: u16,
    /// The feed lost samples in it.
    pub gap: bool,
    /// How much the path was changing over the [`WINDOW_S`] that end here,
    /// in units of what noise alone gives. `None` under [`PAIRS_MIN`].
    pub over_noise: Option<f64>,
    /// One beacon's tones over the noise on them, in dB.
    pub tone_snr_db: Option<f64>,
    /// Against the kept picture; `None` with no beacon or no picture.
    pub since: Option<Since>,
}

impl PathSecond {
    /// Whether the path was changing over the [`WINDOW_S`] that end here.
    /// `None` where there is no figure to say it from.
    pub fn changing(&self) -> Option<bool> {
        self.over_noise.map(|v| v > CHANGING_OVER)
    }
}

/// How far a second is from the kept picture.
#[derive(Clone, Debug, PartialEq)]
pub struct Since {
    /// The difference's power as a share of the picture's, in dB, and what
    /// the noise of the two alone would give.
    pub change_db: f64,
    pub noise_db: f64,
    /// Tone by tone, stronger or weaker.
    pub tones: [Option<Level>; TONES],
}

/// The picture the path is held against.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Picture {
    /// Being taken: whole seconds so far, and beacons.
    Taking { seconds: u64, beacons: usize },
    /// Kept at this second, a mean of so many beacons.
    Kept { at: u64, beacons: usize },
}

/// What the Paths view shows.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Paths {
    /// Seconds listened on this channel.
    pub listened_s: f64,
    /// In the order they were first heard.
    pub networks: Vec<PathNetwork>,
    /// The one followed.
    pub chosen: Option<[u8; 6]>,
    pub picture: Option<Picture>,
    /// The last second's response, against its own mean.
    pub levels: Option<[Option<Level>; TONES]>,
    /// Oldest first, at most [`ROWS_KEPT`].
    pub seconds: VecDeque<Arc<PathSecond>>,
    /// Asked for, and taken by the worker at its next block.
    pub asked: Asked,
}

/// What was asked of the worker.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Asked {
    /// Follow this network.
    pub network: Option<[u8; 6]>,
    /// Keep a new picture.
    pub picture: bool,
}

impl Paths {
    /// The network followed.
    pub fn network(&self) -> Option<&PathNetwork> {
        let chosen = self.chosen?;
        self.networks.iter().find(|n| n.bssid == chosen)
    }

    /// The network after the one followed, or after the one just asked for.
    /// `None` when there is no other.
    pub fn next(&self) -> Option<[u8; 6]> {
        let now = self.asked.network.or(self.chosen);
        let at = self.networks.iter().position(|n| Some(n.bssid) == now);
        let next = at.map_or(0, |i| (i + 1) % self.networks.len().max(1));
        let next = self.networks.get(next)?.bssid;
        (Some(next) != now).then_some(next)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn changing_is_said_over_the_threshold_only_and_never_without_a_figure() {
        let second = |over_noise| PathSecond {
            at: 0,
            beacons: 10,
            gap: false,
            over_noise,
            tone_snr_db: None,
            since: None,
        };
        assert_eq!(second(Some(CHANGING_OVER)).changing(), Some(false));
        assert_eq!(second(Some(CHANGING_OVER + 0.01)).changing(), Some(true));
        assert_eq!(second(None).changing(), None);
    }
}
