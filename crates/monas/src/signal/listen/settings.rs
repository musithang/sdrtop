// SPDX-License-Identifier: GPL-3.0-or-later
// Copyright (C) 2026 MusiThang <viktor.laszlo92@protonmail.com>

//! What can be asked of listening, as the commands take it, and whether it
//! can be done.
//!
//! **Absolute, as every command.** A listen command names the mode and the
//! frequency, and the bandwidth and de-emphasis when they are not the
//! mode's own; it never means "as before". What it resolves to is decided
//! here on plain numbers, so the reason a setting is refused is the same
//! wherever it is asked.

use serde::{Deserialize, Serialize};

use super::{Deemphasis, ListenMode, SquelchKind};
use crate::state::listen::ListenTuning;

/// How a channel is turned into sound.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Demodulation {
    /// Envelope AM: aviation, short-wave broadcasting.
    Am,
    /// Narrow FM: voice on land mobile, marine, amateur.
    Nfm,
    /// Broadcast FM, stereo when the station sends its pilot.
    Wfm,
    /// The lower sideband: amateur voice under 10 MHz.
    Lsb,
    /// The upper sideband: amateur voice from 10 MHz up, and the utility
    /// stations of short wave.
    Usb,
    /// Morse, heard as a 700 Hz tone keyed as the carrier is.
    Cw,
    /// Sync AM: AM detected against its own carrier, which a fade does not
    /// distort; short-wave broadcasting.
    Sam,
}

impl From<Demodulation> for ListenMode {
    fn from(d: Demodulation) -> Self {
        match d {
            Demodulation::Am => ListenMode::Am,
            Demodulation::Nfm => ListenMode::Nfm,
            Demodulation::Wfm => ListenMode::Wfm,
            Demodulation::Lsb => ListenMode::Lsb,
            Demodulation::Usb => ListenMode::Usb,
            Demodulation::Cw => ListenMode::Cw,
            Demodulation::Sam => ListenMode::Sam,
        }
    }
}

impl From<ListenMode> for Demodulation {
    fn from(m: ListenMode) -> Self {
        match m {
            ListenMode::Am => Demodulation::Am,
            ListenMode::Nfm => Demodulation::Nfm,
            ListenMode::Wfm => Demodulation::Wfm,
            ListenMode::Lsb => Demodulation::Lsb,
            ListenMode::Usb => Demodulation::Usb,
            ListenMode::Cw => Demodulation::Cw,
            ListenMode::Sam => Demodulation::Sam,
        }
    }
}

/// What is to be heard, as the listen command takes it.
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
pub struct ListenSetting {
    /// How the channel is turned into sound.
    pub mode: Demodulation,
    /// The listening frequency, Hz.
    pub hz: u64,
    /// The channel's width edge to edge, Hz; the mode's own when left out
    /// (AM and SAM 8 kHz, NFM 12.5 kHz, WFM 200 kHz, LSB and USB 2.7 kHz, CW
    /// 500 Hz). A sideband's passband starts 300 Hz from the carrier and is
    /// this wide.
    pub bandwidth_hz: Option<f64>,
    /// Broadcast FM's de-emphasis, 50 or 75 µs; 50 when left out, as Europe
    /// and most of the world transmit. Only WFM uses it.
    pub deemphasis_us: Option<u32>,
}

impl ListenSetting {
    /// The tuning this asks for, on a stream at `rate_hz`, or why it cannot
    /// be heard there.
    pub fn resolve(&self, rate_hz: f64) -> Result<ListenTuning, String> {
        let mode = ListenMode::from(self.mode);
        let bandwidth_hz = self
            .bandwidth_hz
            .unwrap_or_else(|| mode.default_bandwidth_hz());
        let (low, high) = mode.bandwidth_range_hz();
        if !(bandwidth_hz.is_finite() && (low..=high).contains(&bandwidth_hz)) {
            return Err(format!(
                "{} takes a bandwidth from {} to {} kHz, not {} kHz",
                name(self.mode),
                low / 1e3,
                high / 1e3,
                bandwidth_hz / 1e3
            ));
        }
        let deemphasis = match self.deemphasis_us {
            None | Some(50) => Deemphasis::Us50,
            Some(75) => Deemphasis::Us75,
            Some(other) => {
                return Err(format!(
                    "de-emphasis is 50 or 75 µs, as broadcasters use, not {other}"
                ))
            }
        };
        if !(rate_hz.is_finite() && rate_hz >= mode.channel_rate_hz()) {
            return Err(format!(
                "{} needs a stream of at least {} kS/s, and the radio runs at {} kS/s",
                name(self.mode),
                mode.channel_rate_hz() / 1e3,
                rate_hz / 1e3
            ));
        }
        Ok(ListenTuning {
            mode,
            hz: self.hz,
            bandwidth_hz,
            deemphasis,
        })
    }
}

/// What opens the squelch, as the squelch command takes it.
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
#[serde(tag = "by", rename_all = "snake_case")]
pub enum SquelchSetting {
    /// Always open.
    Off,
    /// Open while the channel stands `db` over its own noise.
    Snr { db: f64 },
    /// Open while this CTCSS tone, Hz, is on the channel; NFM only.
    Tone { hz: f64 },
}

/// The most a squelch can ask the channel to stand over its noise, dB: past
/// it, nothing a receiver hears would open it.
pub const SQUELCH_MAX_DB: f64 = 60.0;

impl SquelchSetting {
    /// The squelch this asks for, or why there is none such. A tone must be
    /// one of the standard CTCSS tones, which are all a detector looks for.
    pub fn resolve(&self) -> Result<SquelchKind, String> {
        match *self {
            SquelchSetting::Off => Ok(SquelchKind::Off),
            SquelchSetting::Snr { db }
                if db.is_finite() && (0.0..=SQUELCH_MAX_DB).contains(&db) =>
            {
                Ok(SquelchKind::Snr { open_db: db })
            }
            SquelchSetting::Snr { db } => Err(format!(
                "a squelch opens from 0 to {SQUELCH_MAX_DB} dB over the noise, not {db}"
            )),
            SquelchSetting::Tone { hz } => monas_demod::CTCSS_TONES
                .iter()
                .find(|&&t| (t - hz).abs() < 0.05)
                .map(|&t| SquelchKind::Tone { hz: t })
                .ok_or_else(|| {
                    format!("{hz} Hz is not a CTCSS tone; they run from 67.0 to 254.1 Hz")
                }),
        }
    }
}

impl From<SquelchKind> for SquelchSetting {
    fn from(k: SquelchKind) -> Self {
        match k {
            SquelchKind::Off => SquelchSetting::Off,
            SquelchKind::Snr { open_db } => SquelchSetting::Snr { db: open_db },
            SquelchKind::Tone { hz } => SquelchSetting::Tone { hz },
        }
    }
}

/// Where the sound goes, as the audio_sink command takes it.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(tag = "sink", rename_all = "snake_case")]
pub enum SinkSetting {
    /// UDP datagrams as gqrx sends them: 48 kHz, signed 16-bit
    /// little-endian, the sound before the volume. `to` is `host:port`,
    /// 127.0.0.1:7355 when left out; `stereo` sends left and right
    /// interleaved, mono (their mean) when left out.
    Udp {
        on: bool,
        to: Option<String>,
        stereo: Option<bool>,
    },
    /// The same bytes over TCP, to every client that connects, each behind
    /// a queue of its own so a slow one loses its own sound and stalls
    /// nobody. `listen` is `host:port`, 127.0.0.1:7356 (this machine only)
    /// when left out; `stereo` as for UDP.
    Tcp {
        on: bool,
        listen: Option<String>,
        stereo: Option<bool>,
    },
}

/// The mode as it is written: `NFM`.
pub fn name(d: Demodulation) -> &'static str {
    match d {
        Demodulation::Am => "AM",
        Demodulation::Nfm => "NFM",
        Demodulation::Wfm => "WFM",
        Demodulation::Lsb => "LSB",
        Demodulation::Usb => "USB",
        Demodulation::Cw => "CW",
        Demodulation::Sam => "SAM",
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn nfm(hz: u64) -> ListenSetting {
        ListenSetting {
            mode: Demodulation::Nfm,
            hz,
            bandwidth_hz: None,
            deemphasis_us: None,
        }
    }

    #[test]
    fn left_out_settings_are_the_modes_own() {
        let t = nfm(145_500_000).resolve(2.4e6).unwrap();
        assert_eq!(t.bandwidth_hz, 12_500.0);
        assert_eq!(t.deemphasis, Deemphasis::Us50);
        assert_eq!(t.mode, ListenMode::Nfm);
    }

    #[test]
    fn a_bandwidth_the_mode_does_not_take_is_refused_with_its_range() {
        let why = ListenSetting {
            bandwidth_hz: Some(200_000.0),
            ..nfm(1)
        }
        .resolve(2.4e6)
        .unwrap_err();
        assert!(
            why.contains("NFM takes a bandwidth from 5 to 25 kHz"),
            "{why}"
        );
    }

    #[test]
    fn a_stream_too_slow_for_the_mode_is_refused() {
        let why = ListenSetting {
            mode: Demodulation::Wfm,
            ..nfm(100_000_000)
        }
        .resolve(192_000.0)
        .unwrap_err();
        assert!(why.contains("at least 384 kS/s"), "{why}");
    }

    #[test]
    fn de_emphasis_is_fifty_or_seventy_five() {
        let us75 = ListenSetting {
            deemphasis_us: Some(75),
            ..nfm(1)
        };
        assert_eq!(us75.resolve(1e6).unwrap().deemphasis, Deemphasis::Us75);
        let other = ListenSetting {
            deemphasis_us: Some(60),
            ..nfm(1)
        };
        assert!(other.resolve(1e6).unwrap_err().contains("50 or 75"));
    }

    #[test]
    fn a_squelch_is_a_level_or_a_standard_tone() {
        assert_eq!(
            SquelchSetting::Snr { db: 12.0 }.resolve(),
            Ok(SquelchKind::Snr { open_db: 12.0 })
        );
        assert!(SquelchSetting::Snr { db: -3.0 }.resolve().is_err());
        assert_eq!(
            SquelchSetting::Tone { hz: 88.5 }.resolve(),
            Ok(SquelchKind::Tone { hz: 88.5 })
        );
        let why = SquelchSetting::Tone { hz: 90.0 }.resolve().unwrap_err();
        assert!(why.contains("not a CTCSS tone"), "{why}");
    }

    #[test]
    fn the_settings_read_as_their_commands_write_them() {
        let s: SquelchSetting = serde_json::from_str(r#"{"by":"tone","hz":88.5}"#).unwrap();
        assert_eq!(s, SquelchSetting::Tone { hz: 88.5 });
        let l: ListenSetting = serde_json::from_str(r#"{"mode":"wfm","hz":100000000}"#).unwrap();
        assert_eq!(l.mode, Demodulation::Wfm);
        assert_eq!(l.bandwidth_hz, None);
    }

    #[test]
    fn sam_is_a_word_the_api_takes() {
        let l: ListenSetting = serde_json::from_str(r#"{"mode":"sam","hz":7205000}"#).unwrap();
        assert_eq!(l.mode, Demodulation::Sam);
        assert_eq!(ListenMode::from(Demodulation::Sam), ListenMode::Sam);
        assert_eq!(Demodulation::from(ListenMode::Sam), Demodulation::Sam);
        assert_eq!(name(Demodulation::Sam), "SAM");
        let t = l.resolve(912_000.0).unwrap();
        assert_eq!(t.bandwidth_hz, ListenMode::Sam.default_bandwidth_hz());
    }
}
