// SPDX-License-Identifier: GPL-3.0-or-later
// Copyright (C) 2026 MusiThang <viktor.laszlo92@protonmail.com>

//! Extract the electrical network frequency trace from one PCM WAV channel.

use anyhow::{bail, ensure, Context, Result};
use monas::signal::doppler::{track::RealTracker, CarrierSetting};
use std::fs::File;
use std::io::{self, BufReader, BufWriter, Read, Seek, SeekFrom, Write};
use std::path::Path;

const USAGE: &str =
    "cargo run -p monas --example enf_trace -- FILE.wav CHANNEL HARMONIC [--nominal-hz 50|60]\n\
     CHANNEL is one-based. HARMONIC is 1 to 8. The grid is 50 Hz unless given.";
/// The highest mains harmonic followed.
const MAX_HARMONIC: u64 = 8;
/// How far from nominal, in grid Hz, a reading may lie. A synchronous grid
/// in normal operation stays well inside it. A motor's slip line, a few
/// percent below the mains, stays outside it.
const GRID_SEARCH_HZ: f64 = 0.25;
/// The span beyond the search band, on each side, that only measures the
/// noise floor: five resolution bins.
const NOISE_MARGIN_HZ: f64 = 1.25;
/// Widenings of that margin tried in turn when a real input's mirrored tone
/// would fold onto the line. The span sets the decimation, so a slightly
/// wider one moves the averaging rate off an exact multiple of the image.
const MARGIN_WIDENINGS_HZ: [f64; 4] = [0.0, 0.25, 0.5, 0.75];

struct WaveData {
    rate_hz: u32,
    channels: u16,
    bytes: u32,
}

impl WaveData {
    /// Read the format and leave the reader at the first PCM frame.
    fn locate(reader: &mut (impl Read + Seek)) -> Result<Self> {
        let file_end = reader.seek(SeekFrom::End(0))?;
        reader.rewind()?;
        let mut header = [0; 12];
        reader
            .read_exact(&mut header)
            .context("reading WAV header")?;
        ensure!(
            &header[..4] == b"RIFF" && &header[8..] == b"WAVE",
            "expected a little-endian RIFF WAV file"
        );
        let riff_end = 8 + u64::from(le_u32(&header[4..8]));
        ensure!((12..=file_end).contains(&riff_end), "invalid RIFF size");

        let mut next = 12;
        let mut format = None;
        while next + 8 <= riff_end {
            reader.seek(SeekFrom::Start(next))?;
            let mut chunk = [0; 8];
            reader.read_exact(&mut chunk)?;
            let bytes = le_u32(&chunk[4..]);
            next += 8 + u64::from(bytes) + u64::from(bytes % 2);
            ensure!(next <= riff_end, "WAV chunk extends beyond RIFF data");
            match &chunk[..4] {
                b"fmt " => {
                    ensure!(bytes >= 16, "WAV format chunk is too short");
                    let mut fields = [0; 16];
                    reader.read_exact(&mut fields)?;
                    ensure!(
                        le_u16(&fields[..2]) == 1 && le_u16(&fields[14..]) == 16,
                        "expected uncompressed signed 16-bit PCM WAV"
                    );
                    let channels = le_u16(&fields[2..4]);
                    let rate_hz = le_u32(&fields[4..8]);
                    let frame_bytes = u32::from(channels) * 2;
                    ensure!(
                        channels > 0
                            && rate_hz > 0
                            && frame_bytes == u32::from(le_u16(&fields[12..14])),
                        "invalid WAV sample rate or frame size"
                    );
                    format = Some((channels, rate_hz));
                }
                b"data" => {
                    let (channels, rate_hz) = format.context("WAV data precedes its format")?;
                    ensure!(
                        bytes > 0 && bytes.is_multiple_of(u32::from(channels) * 2),
                        "WAV data must contain whole PCM frames"
                    );
                    return Ok(Self {
                        rate_hz,
                        channels,
                        bytes,
                    });
                }
                _ => (),
            }
        }
        bail!("WAV has no data chunk");
    }
}

fn le_u16(bytes: &[u8]) -> u16 {
    u16::from_le_bytes(bytes.try_into().expect("16-bit field"))
}

fn le_u32(bytes: &[u8]) -> u32 {
    u32::from_le_bytes(bytes.try_into().expect("32-bit field"))
}

/// The tracker setting for one mains harmonic and the half-width, in Hz at
/// that harmonic, where its line may be reported.
fn tone_setting(nominal_hz: u64, harmonic: u64) -> Result<(CarrierSetting, f64)> {
    ensure!(
        nominal_hz == 50 || nominal_hz == 60,
        "nominal grid frequency must be 50 or 60 Hz"
    );
    ensure!(
        (1..=MAX_HARMONIC).contains(&harmonic),
        "harmonic must be between 1 and {MAX_HARMONIC}"
    );
    let search_hz = GRID_SEARCH_HZ * harmonic as f64;
    let setting = CarrierSetting {
        hz: nominal_hz * harmonic,
        span_hz: search_hz + NOISE_MARGIN_HZ,
        resolution_hz: 0.25,
    };
    Ok((setting, search_hz))
}

/// A tracker for one harmonic at the file's rate, with the narrowest noise
/// margin whose decimation keeps the mirrored tone out of the span.
fn tracker_for(nominal_hz: u64, harmonic: u64, rate_hz: f64) -> Result<RealTracker> {
    let (setting, search_hz) = tone_setting(nominal_hz, harmonic)?;
    let mut refusal = String::new();
    for widening in MARGIN_WIDENINGS_HZ {
        let widened = CarrierSetting {
            span_hz: setting.span_hz + widening,
            ..setting
        };
        match RealTracker::new(widened, rate_hz).and_then(|t| t.search_within(search_hz)) {
            Ok(tracker) => return Ok(tracker),
            Err(why) => refusal = why,
        }
    }
    bail!(refusal)
}

fn extract(
    reader: &mut (impl Read + Seek),
    channel: u16,
    harmonic: u64,
    nominal_hz: u64,
    out: &mut impl Write,
) -> Result<()> {
    tone_setting(nominal_hz, harmonic)?;
    let wave = WaveData::locate(reader)?;
    ensure!(
        (1..=wave.channels).contains(&channel),
        "channel must be between 1 and {}",
        wave.channels
    );
    let mut tracker = tracker_for(nominal_hz, harmonic, f64::from(wave.rate_hz))?;

    let frame_bytes = usize::from(wave.channels) * 2;
    let channel_byte = usize::from(channel - 1) * 2;
    let block_frames = (32_768 / frame_bytes).max(1);
    let mut remaining = wave.bytes as usize / frame_bytes;
    let mut bytes = vec![0; block_frames * frame_bytes];
    let mut samples = Vec::with_capacity(block_frames);
    let mut windows = 0;

    writeln!(out, "elapsed_s,frequency_hz,tone_sigma_hz,reason")?;
    while remaining > 0 {
        let count = remaining.min(block_frames);
        let block = &mut bytes[..count * frame_bytes];
        reader.read_exact(block).context("reading WAV samples")?;
        samples.clear();
        samples.extend(block.chunks_exact(frame_bytes).map(|frame| {
            let sample = i16::from_le_bytes([frame[channel_byte], frame[channel_byte + 1]]);
            f32::from(sample) / 32_768.0
        }));
        for window in tracker.push(&samples) {
            windows += 1;
            let elapsed = window.elapsed_s;
            match window.line {
                Ok(line) => writeln!(
                    out,
                    "{elapsed:.9},{:.9},{:.6e},",
                    nominal_hz as f64 + line.hz / harmonic as f64,
                    line.sigma_hz / harmonic as f64
                )?,
                Err(reason) => writeln!(out, "{elapsed:.9},,,\"{}\"", reason.replace('"', "\"\""))?,
            }
        }
        remaining -= count;
    }
    ensure!(
        windows > 0,
        "recording is too short for a complete measurement window"
    );
    Ok(())
}

fn main() -> Result<()> {
    let args: Vec<_> = std::env::args_os().skip(1).collect();
    if args.len() == 1 && matches!(args[0].to_str(), Some("--help" | "-h")) {
        println!("{USAGE}");
        return Ok(());
    }
    let (path, channel, harmonic, nominal) = match args.as_slice() {
        [path, channel, harmonic] => (path, channel, harmonic, None),
        [path, channel, harmonic, flag, nominal] if flag == "--nominal-hz" => {
            (path, channel, harmonic, Some(nominal))
        }
        _ => bail!("{USAGE}"),
    };
    let nominal = match nominal {
        Some(value) => value
            .to_str()
            .context("invalid nominal frequency")?
            .parse()
            .context("invalid nominal frequency")?,
        None => 50,
    };
    let channel = channel
        .to_str()
        .context("invalid channel")?
        .parse()
        .context("invalid channel")?;
    let harmonic = harmonic
        .to_str()
        .context("invalid harmonic")?
        .parse()
        .context("invalid harmonic")?;
    let path = Path::new(path);
    let mut wav =
        BufReader::new(File::open(path).with_context(|| format!("opening {}", path.display()))?);
    let mut out = BufWriter::new(io::stdout().lock());
    extract(&mut wav, channel, harmonic, nominal, &mut out)?;
    out.flush()?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::f64::consts::TAU;
    use std::io::Cursor;

    fn wav(rate_hz: u32, samples: &[i16]) -> Cursor<Vec<u8>> {
        let data_bytes = (samples.len() * 2) as u32;
        let mut bytes = Vec::new();
        bytes.extend_from_slice(b"RIFF");
        bytes.extend_from_slice(&(36 + data_bytes).to_le_bytes());
        bytes.extend_from_slice(b"WAVEfmt ");
        bytes.extend_from_slice(&16u32.to_le_bytes());
        bytes.extend_from_slice(&1u16.to_le_bytes());
        bytes.extend_from_slice(&1u16.to_le_bytes());
        bytes.extend_from_slice(&rate_hz.to_le_bytes());
        bytes.extend_from_slice(&(rate_hz * 2).to_le_bytes());
        bytes.extend_from_slice(&2u16.to_le_bytes());
        bytes.extend_from_slice(&16u16.to_le_bytes());
        bytes.extend_from_slice(b"data");
        bytes.extend_from_slice(&data_bytes.to_le_bytes());
        for sample in samples {
            bytes.extend_from_slice(&sample.to_le_bytes());
        }
        Cursor::new(bytes)
    }

    fn readings(csv: &[u8]) -> Vec<Option<f64>> {
        String::from_utf8(csv.to_vec())
            .unwrap()
            .lines()
            .skip(1)
            .map(|line| line.split(',').nth(1).unwrap().parse().ok())
            .collect()
    }

    #[test]
    fn the_search_band_scales_with_the_harmonic() {
        let (setting, search_hz) = tone_setting(50, 4).unwrap();
        assert_eq!(setting.hz, 200);
        assert_eq!(search_hz, 1.0);
        assert!(setting.span_hz > search_hz);
    }

    #[test]
    fn a_sixty_hertz_grid_uses_its_own_harmonics() {
        assert_eq!(tone_setting(60, 3).unwrap().0.hz, 180);
    }

    #[test]
    fn unsupported_grids_and_harmonics_are_refused() {
        assert!(tone_setting(55, 1).is_err());
        assert!(tone_setting(50, 0).is_err());
        assert!(tone_setting(50, 9).is_err());
    }

    #[test]
    fn a_motor_line_near_the_fundamental_is_not_read_as_the_grid() {
        let rate = 8_000;
        let samples: Vec<i16> = (0..30 * rate)
            .map(|sample| {
                let t = f64::from(sample) / f64::from(rate);
                let motor = 8_000.0 * (TAU * 48.71 * t).sin();
                let mains = 2_000.0 * (TAU * 50.02 * t).sin();
                (motor + mains).round() as i16
            })
            .collect();
        let mut out = Vec::new();
        extract(&mut wav(rate, &samples), 1, 1, 50, &mut out).unwrap();
        let readings = readings(&out);
        assert!(readings.len() >= 10);
        for hz in readings {
            let hz = hz.expect("the grid line is read");
            assert!((hz - 50.02).abs() < 0.005, "{hz} Hz");
        }
    }

    #[test]
    fn refining_an_inside_bin_does_not_report_an_outside_tone() {
        let rate = 400;
        let samples: Vec<i16> = (0..12 * rate)
            .map(|sample| {
                let t = f64::from(sample) / f64::from(rate);
                (12_000.0 * (TAU * 50.26 * t).sin()).round() as i16
            })
            .collect();
        let mut out = Vec::new();
        extract(&mut wav(rate, &samples), 1, 1, 50, &mut out).unwrap();
        let readings = readings(&out);
        assert!(!readings.is_empty());
        assert!(readings.iter().all(Option::is_none), "{readings:?}");
    }

    #[test]
    fn a_strong_outside_tones_sidelobe_is_not_read_as_the_grid() {
        let rate = 8_000;
        let samples: Vec<i16> = (0..12 * rate)
            .map(|sample| {
                let t = f64::from(sample) / f64::from(rate);
                (12_000.0 * (TAU * 150.753 * t).sin()).round() as i16
            })
            .collect();
        let mut out = Vec::new();
        extract(&mut wav(rate, &samples), 1, 3, 50, &mut out).unwrap();
        let readings = readings(&out);
        assert!(!readings.is_empty());
        assert!(readings.iter().all(Option::is_none), "{readings:?}");
    }

    #[test]
    fn every_harmonic_is_followed_at_common_audio_rates() {
        for rate in [8_000, 16_000, 44_100, 48_000] {
            let quiet: Vec<i16> = (0..10 * rate).map(|i| (i % 7) as i16 - 3).collect();
            for nominal in [50, 60] {
                for harmonic in 1..=MAX_HARMONIC {
                    let mut out = Vec::new();
                    let result = extract(&mut wav(rate, &quiet), 1, harmonic, nominal, &mut out);
                    assert!(
                        result.is_ok(),
                        "{rate} S/s, {nominal} Hz grid, harmonic {harmonic}: {result:?}"
                    );
                }
            }
        }
    }

    #[test]
    fn a_sixty_hertz_fundamental_is_read_at_44_1_khz() {
        let rate = 44_100;
        let samples: Vec<i16> = (0..12 * rate)
            .map(|sample| {
                let t = f64::from(sample) / f64::from(rate);
                (4_000.0 * (TAU * 60.02 * t).sin()).round() as i16
            })
            .collect();
        let mut out = Vec::new();
        extract(&mut wav(rate, &samples), 1, 1, 60, &mut out).unwrap();
        let readings = readings(&out);
        assert!(!readings.is_empty());
        for hz in readings {
            assert!((hz.unwrap() - 60.02).abs() < 0.001);
        }
    }

    #[test]
    fn the_fourth_harmonic_is_reported_in_grid_hertz() {
        let rate = 8_000;
        let samples: Vec<i16> = (0..20 * rate)
            .map(|sample| {
                let t = f64::from(sample) / f64::from(rate);
                (4_000.0 * (TAU * 4.0 * 49.97 * t).sin()).round() as i16
            })
            .collect();
        let mut out = Vec::new();
        extract(&mut wav(rate, &samples), 1, 4, 50, &mut out).unwrap();
        for hz in readings(&out) {
            assert!((hz.unwrap() - 49.97).abs() < 0.001);
        }
    }
}
