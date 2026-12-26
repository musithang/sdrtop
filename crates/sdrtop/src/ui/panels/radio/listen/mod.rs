// SPDX-License-Identifier: GPL-3.0-or-later
// Copyright (C) 2026 MusiThang <viktor.laszlo92@protonmail.com>

//! The Listen screen: a radio, not an instrument panel with a speaker on it.
//!
//! Three panels of its own over the spectrum and the waterfall:
//!
//! - `hero` (LISTEN): the frequency in big digits, each a control, the mode,
//!   the station as RDS names it, the level over the channel's own noise,
//!   the squelch, the volume and where the sound goes.
//! - `dial` (DIAL): a scale under a fixed needle, with the stations whose
//!   names RDS gave.
//! - `sound` (SOUND): what you hear, drawn, and how the sound is getting out.
//!
//! Every figure is the engine's (`engine::view::listen`); what is here is
//! only how it is drawn, and the steps and widths the keys walk through.

pub mod dial;
pub mod hero;
pub mod sound;

pub use dial::ListenDialPanel;
pub use hero::ListenPanel;
pub use sound::ListenSoundPanel;

use ratatui::{buffer::Buffer, layout::Rect, style::Style};

use crate::engine::view::listen::Listen;
use crate::engine::view::{Clock, Group};
use crate::signal::listen::settings::Demodulation;

/// The Listen screen's layout for any frequency, by its name. The screen
/// itself is known by its `listen` panel, not by this name; the tests open
/// it by name.
#[cfg(test)]
pub const PRESET: &str = "listen";

/// The engine's listening readings, now.
/// Whether the noise reduction is working on what is heard: switched on,
/// and a voice mode (AM, sync AM, LSB, USB) tuned.
pub(crate) fn denoising(state: &crate::ui::View<'_>) -> bool {
    use crate::signal::listen::ListenMode;
    state.listen.denoise
        && state.listen.tuning.is_some_and(|t| {
            matches!(
                t.mode,
                ListenMode::Am | ListenMode::Sam | ListenMode::Lsb | ListenMode::Usb
            )
        })
}

pub(crate) fn readings(state: &crate::ui::View<'_>) -> Group<Listen> {
    crate::engine::view::listen::listen(state, Clock::now())
}

/// The window the spectrum and the waterfall draw, as a zoom and the
/// frequency it centres on: on the Listen screen, the listening frequency at
/// a zoom showing about ten channels' width, or the instrument's own zoom if
/// that is closer; elsewhere the instrument's own zoom, centred.
pub fn instrument_window(state: &crate::ui::View<'_>) -> (usize, Option<f64>) {
    let own = (state.waterfall.hz_zoom as usize).max(1);
    match state.listen.tuning {
        Some(t) if state.ui.listen_screen => {
            // The span drawn, which trails a new rate by a frame or two.
            let rate = state
                .waterfall
                .last_fft
                .as_ref()
                .map_or(state.radio.config_sample_rate, |f| f.sample_rate);
            let zoom = (rate / (10.0 * t.bandwidth_hz)).floor().max(1.0) as usize;
            (zoom.max(own), Some(t.hz as f64))
        }
        _ => (own, None),
    }
}

/// A frequency in MHz with three decimals, more when the hertz need them:
/// 92.800, 145.5125, 446.00625.
pub fn mhz(hz: u64) -> String {
    let s = format!("{:.6}", hz as f64 / 1e6);
    let (int, frac) = s.split_once('.').unwrap_or((&s, ""));
    let frac = frac.trim_end_matches('0');
    format!("{int}.{frac:0<3}")
}

/// The decimals of a megahertz that tell `hz` whole, at least `least`.
fn decimals(hz: u64, least: usize) -> usize {
    (least..6)
        .find(|&d| hz.is_multiple_of(10u64.pow(6 - d as u32)))
        .unwrap_or(6)
}

/// [`mhz`] at a width that holds still while the tuning steps: the decimals
/// every channel of the band needs, or off a band the step's, and blanks
/// before a frequency shorter than the band's highest. Only a frequency
/// between those steps, typed or set by a digit, is longer.
pub fn steady_mhz(ui: &crate::ui::UiState, mode: Demodulation, hz: u64) -> String {
    let (grid, whole) = match ui.listen_band {
        Some(b) => {
            let c = b.channels();
            (
                c.iter().map(|c| decimals(c.hz, 3)).max().unwrap_or(3),
                c.last().map_or(3, |c| (c.hz / 1_000_000).to_string().len()),
            )
        }
        None => (decimals(step(ui, mode), 3), 3),
    };
    let d = grid.max(decimals(hz, 3));
    format!("{:>w$.d$}", hz as f64 / 1e6, w = whole + 1 + d)
}

/// The steps a mode's tuning walks through, its own first: a broadcast
/// channel, a land-mobile channel and its half, an aviation or a broadcast
/// AM channel, and for a sideband 100 Hz, fine enough to bring a voice to
/// its pitch; for Morse 10 Hz, as its filter is narrow.
pub fn steps(mode: Demodulation) -> &'static [u64] {
    match mode {
        Demodulation::Wfm => &[100_000, 50_000, 200_000],
        Demodulation::Nfm => &[12_500, 6_250, 25_000, 5_000],
        Demodulation::Am | Demodulation::Sam => &[25_000, 10_000, 9_000, 5_000, 1_000],
        Demodulation::Lsb | Demodulation::Usb => &[100, 10, 1_000],
        Demodulation::Cw => &[10, 100, 1, 1_000],
    }
}

/// The bandwidths `b` walks through, the mode's own first.
pub fn bandwidths(mode: Demodulation) -> &'static [f64] {
    match mode {
        Demodulation::Wfm => &[200_000.0, 150_000.0, 250_000.0, 100_000.0],
        Demodulation::Nfm => &[12_500.0, 6_250.0, 25_000.0],
        Demodulation::Am | Demodulation::Sam => &[8_000.0, 5_000.0, 10_000.0, 3_000.0],
        Demodulation::Lsb | Demodulation::Usb => &[2_700.0, 2_400.0, 3_000.0, 1_800.0, 3_600.0],
        Demodulation::Cw => &[500.0, 250.0, 1_000.0, 200.0],
    }
}

/// The step in force for `mode`: on a band, the band's raster; else the one
/// chosen, if it is one of the mode's, else the mode's own.
pub fn step(ui: &crate::ui::UiState, mode: Demodulation) -> u64 {
    if let Some(b) = ui.listen_band {
        return b.step_hz;
    }
    ui.listen_step_hz
        .filter(|s| steps(mode).contains(s))
        .unwrap_or(steps(mode)[0])
}

/// The mode a frequency is usually heard in, for a click before anything was
/// listened to: short wave in AM, as its broadcasters send it, broadcast FM
/// in its band, aviation AM in its, NFM elsewhere.
pub fn usual_mode(hz: u64) -> Demodulation {
    match hz {
        ..30_000_000 => Demodulation::Am,
        87_500_000..=108_000_000 => Demodulation::Wfm,
        118_000_000..=137_000_000 => Demodulation::Am,
        _ => Demodulation::Nfm,
    }
}

/// `text` at `x`, `y`, clipped to `area`.
pub(crate) fn put(buf: &mut Buffer, area: Rect, x: u16, y: u16, text: &str, style: Style) -> u16 {
    let mut cx = x;
    if y >= area.top() && y < area.bottom() {
        for ch in text.chars() {
            if cx >= area.left() && cx < area.right() {
                buf[(cx, y)].set_char(ch).set_style(style);
            }
            cx += 1;
        }
    } else {
        cx += text.chars().count() as u16;
    }
    cx
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Just after a new rate is set, the frames drawn are still the old
    /// rate's: the zoom is the drawn span's, or the window would show more
    /// or less than ten channels until the next frame, about the wrong place.
    #[test]
    fn the_zoom_is_the_drawn_spans_not_the_rate_just_asked_for() {
        let mut m = sample::listening();
        let ui = crate::ui::UiState {
            listen_screen: true,
            ..Default::default()
        };
        let drawn = crate::ui::View::new(&m, &ui);
        let before = instrument_window(&drawn).0;
        // A quarter of the rate asked for; the frame is still the old one.
        m.radio.config_sample_rate /= 4.0;
        let view = crate::ui::View::new(&m, &ui);
        assert_eq!(instrument_window(&view).0, before);
    }

    #[test]
    fn a_frequency_has_three_decimals_and_more_when_it_needs_them() {
        assert_eq!(mhz(92_800_000), "92.800");
        assert_eq!(mhz(145_512_500), "145.5125");
        assert_eq!(mhz(446_006_250), "446.00625");
        assert_eq!(mhz(7_000_000), "7.000");
    }

    #[test]
    fn nothing_listened_to_says_how_to_start() {
        let m = crate::state::SdrMetrics::fixture();
        let lines = crate::ui::fixture::draw(ListenPanel, 120, 8, &m).join("\n");
        assert!(lines.contains("Nothing is listened to."), "{lines}");
        assert!(lines.contains("press f and type a frequency"), "{lines}");
    }

    /// The station by its name and what it plays, and the level over the
    /// channel's noise, as the engine read them.
    #[test]
    fn the_station_is_named_and_its_level_is_over_its_noise() {
        let m = sample::listening();
        let lines = crate::ui::fixture::draw(ListenPanel, 170, 8, &m).join("\n");
        for want in [
            "DANKO",
            "Culture",
            "●STEREO",
            "+35.7 dB",
            "over noise",
            "SQL ▮▮▯▯▯▯▯▯ +12 dB ◉",
            "Bakacsi Bela",
        ] {
            assert!(lines.contains(want), "{want} missing:\n{lines}");
        }
        let dial = crate::ui::fixture::draw(ListenDialPanel, 140, 5, &m).join("\n");
        assert!(dial.contains("DANKO") && dial.contains("▼"), "{dial}");
    }

    #[test]
    fn sound_gives_its_column_up_under_120_columns() {
        use crate::ui::panel::Panel;
        assert_eq!(ListenSoundPanel.column_width(119), Some(0));
        assert_eq!(ListenSoundPanel.column_width(150), None);
    }

    #[test]
    fn a_step_not_of_the_mode_falls_back_to_the_modes_own() {
        let mut ui = crate::ui::UiState::default();
        assert_eq!(step(&ui, Demodulation::Nfm), 12_500);
        ui.listen_step_hz = Some(100_000);
        assert_eq!(step(&ui, Demodulation::Wfm), 100_000);
        assert_eq!(step(&ui, Demodulation::Nfm), 12_500);
    }
}

/// A Listen screen to draw from: an FM station at 92.8 MHz in a band of a
/// few, the radio at 90.3 MHz and 10 MS/s as the engine put it, its RDS read,
/// a squelch at +12 dB, the speakers playing.
#[cfg(test)]
pub(crate) mod sample {
    use std::sync::Arc;
    use std::time::Instant;

    use crate::signal::listen::{Deemphasis, Level, ListenMode, SquelchKind, SquelchState};
    use crate::state::listen::{Heard, HeardSpectrum, ListenRds, ListenTuning, StationName};
    use crate::state::SdrMetrics;

    /// A carrier's shape over the bins: a broadcast station's flat top.
    fn station(bins: &mut [f32], centre: usize, half: usize, over: f32) {
        for (i, b) in bins.iter_mut().enumerate() {
            let d = (i as f32 - centre as f32).abs() / half as f32;
            if d < 1.6 {
                *b = b.max(-95.0 + over * (1.0 - (d / 1.6).powi(4)));
            }
        }
    }

    pub fn listening() -> SdrMetrics {
        let mut m = SdrMetrics::fixture().streaming();
        m.radio.frequency = 90_300_000;
        m.radio.config_sample_rate = 10_000_000.0;
        let n = 2048;
        let bin = 10_000_000.0 / n as f64;
        let at = |hz: f64| ((hz - (90_300_000.0 - 5_000_000.0)) / bin) as usize;
        let mut seed = 7u32;
        let mut noise = move || {
            seed = seed.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
            (seed >> 16) as f32 / 65_536.0 * 4.0 - 2.0
        };
        let frame = |noise: &mut dyn FnMut() -> f32| {
            let mut bins: Vec<f32> = (0..n).map(|_| -95.0 + noise()).collect();
            station(&mut bins, at(92_800_000.0), 18, 38.0);
            station(&mut bins, at(93_300_000.0), 14, 12.0);
            station(&mut bins, at(85_300_000.0), 6, 14.0);
            Arc::new(bins)
        };
        let bins = frame(&mut noise);
        m.waterfall.last_fft = Some(crate::state::FftFrame {
            bins_dbfs: Arc::clone(&bins),
            peak_hold: Arc::clone(&bins),
            noise_floor: -95.0,
            center_freq_hz: 90_300_000,
            axis_start_hz: 85_300_000.0,
            sample_rate: 10_000_000.0,
            timestamp: Instant::now(),
            peak_to_nf_db: 38.0,
            occupied_bw_hz: 200_000,
            enbw_hz: bin,
            bin_axis: crate::state::BinAxis::FftBins,
        });
        for _ in 0..80 {
            let row = frame(&mut noise);
            m.waterfall
                .buffer
                .rows
                .push_back((Instant::now(), row, None));
        }
        m.listen.tuning = Some(ListenTuning {
            mode: ListenMode::Wfm,
            hz: 92_800_000,
            bandwidth_hz: 200_000.0,
            deemphasis: Deemphasis::Us50,
        });
        m.listen.squelch = SquelchKind::Snr { open_db: 12.0 };
        m.listen.volume = 0.7;
        m.listen.heard = Some(Heard {
            at: Instant::now(),
            level: Some(Level {
                channel_dbfs: -33.1,
                noise_dbfs: -68.7,
                snr_db: 35.7,
            }),
            squelch: SquelchState::Open("35.7 dB over the noise, over the 12.0 it opens at".into()),
            stereo: true,
            pilot_hz: Some(6_661.6),
            gain_db: None,
            tone_hz: None,
            sync: None,
            notched_hz: Vec::new(),
            blanked: None,
            peak_dbfs: Some(-5.0),
        });
        m.listen.rds = Some(ListenRds {
            data: crate::signal::rds::RdsData {
                pi: Some(0xB206),
                pty: Some(7),
                ps: Some("DANKO".into()),
                ps_whole: true,
                rt: Some("Bakacsi Bela - Bizony igy van ez, szivem".into()),
                rt_whole: true,
                ..Default::default()
            },
            sync: true,
            last_group: Some(Instant::now()),
        });
        m.listen.names.insert(
            92_800_000,
            StationName {
                ps: "DANKO".into(),
                pty: Some(7),
                pi: Some(0xB206),
                heard: Instant::now(),
            },
        );
        // A song's spectrogram: a bass line, a voice's formants, a top end.
        let edges: Vec<f32> = (0..=32)
            .map(|i| (200.0 * (15_000.0f64 / 200.0).powf(i as f64 / 32.0)) as f32)
            .collect();
        let columns = (0..80)
            .map(|c| {
                (0..32)
                    .map(|b| {
                        let beat = ((c as f32 * 0.7).sin() * 6.0).abs();
                        -30.0 - b as f32 * 1.4 + beat + ((c * 7 + b * 13) % 11) as f32 * 0.9
                    })
                    .collect()
            })
            .collect();
        let fine = (0..320)
            .map(|c| {
                (0..160)
                    .map(|b| -35.0 - b as f32 * 0.28 + ((c * 7 + b * 13) % 11) as f32)
                    .collect()
            })
            .collect();
        m.listen.heard_spectrum = Some(HeardSpectrum {
            edges_hz: Arc::new(edges),
            columns: Arc::new(columns),
            column_s: 0.05,
            fine: Arc::new(fine),
        });
        m.listen.output.taken = true;
        m.listen.output.latency_s = Some(0.151);
        m.listen.sinks.insert(
            "speakers".into(),
            Ok("Default Audio Device, 2 channels".into()),
        );
        m
    }
}
