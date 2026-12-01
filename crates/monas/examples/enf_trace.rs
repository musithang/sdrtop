// SPDX-License-Identifier: GPL-3.0-or-later
// Copyright (C) 2026 MusiThang <viktor.laszlo92@protonmail.com>

//! Extract the electrical network frequency trace from PCM WAV channels and
//! mains harmonics, averaged window by window when there are several.

use anyhow::{bail, ensure, Context, Result};
use monas::signal::doppler::{track::RealTracker, CarrierSetting};
use std::fs::File;
use std::io::{self, BufReader, BufWriter, Read, Seek, SeekFrom, Write};
use std::path::Path;

const USAGE: &str =
    "cargo run -p monas --example enf_trace -- FILE.wav CHANNELS HARMONICS [--nominal-hz 50|60]\n\
     CHANNELS are one-based and HARMONICS 1 to 8, each one value or a list such as 1,2.\n\
     The grid is 50 Hz unless given.";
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

/// Trackers for the harmonics at the file's rate, one each, sharing the
/// narrowest span that holds them all and keeps every mirrored tone out of
/// it. The span sets the decimation and its filter, so trackers that share
/// it date their windows identically and their readings can be averaged.
fn trackers_for(nominal_hz: u64, harmonics: &[u64], rate_hz: f64) -> Result<Vec<RealTracker>> {
    let settings = harmonics
        .iter()
        .map(|&harmonic| tone_setting(nominal_hz, harmonic))
        .collect::<Result<Vec<_>>>()?;
    let span_hz = settings
        .iter()
        .map(|(setting, _)| setting.span_hz)
        .fold(0.0, f64::max);
    let mut refusal = String::new();
    'widen: for widening in MARGIN_WIDENINGS_HZ {
        let mut trackers = Vec::with_capacity(settings.len());
        for &(setting, search_hz) in &settings {
            let widened = CarrierSetting {
                span_hz: span_hz + widening,
                ..setting
            };
            match RealTracker::new(widened, rate_hz).and_then(|t| t.search_within(search_hz)) {
                Ok(tracker) => trackers.push(tracker),
                Err(why) => {
                    refusal = why;
                    continue 'widen;
                }
            }
        }
        return Ok(trackers);
    }
    bail!(refusal)
}

/// A comma-separated list of distinct values.
fn parse_list<T: std::str::FromStr + PartialEq>(text: &str, what: &str) -> Result<Vec<T>> {
    let mut values = Vec::new();
    for part in text.split(',') {
        let value: T = part
            .trim()
            .parse()
            .ok()
            .with_context(|| format!("invalid {what} {part:?}"))?;
        ensure!(!values.contains(&value), "{what} {part} is listed twice");
        values.push(value);
    }
    Ok(values)
}

/// One window of several sources: their readings in grid Hz, each weighted
/// by the inverse of its variance. A harmonic's error in grid hertz shrinks
/// by its order, so equal weights let a weaker harmonic spoil a stronger one.
fn write_combined(
    out: &mut impl Write,
    elapsed: f64,
    readings: &[(f64, f64)],
    first_refusal: Option<&str>,
) -> Result<()> {
    if readings.is_empty() {
        let why = format!(
            "no source gave a line; the first: {}",
            first_refusal.unwrap_or("none")
        );
        writeln!(out, "{elapsed:.9},,,\"{}\",0", why.replace('"', "\"\""))?;
        return Ok(());
    }
    let weight = |sigma: f64| 1.0 / (sigma * sigma).max(f64::MIN_POSITIVE);
    let total: f64 = readings.iter().map(|&(_, sigma)| weight(sigma)).sum();
    let hz = readings
        .iter()
        .map(|&(hz, sigma)| weight(sigma) * hz)
        .sum::<f64>()
        / total;
    // The sources' sigmas combined as if independent. Channels of one
    // microphone are not, so this is a lower bound.
    let sigma = total.sqrt().recip();
    writeln!(out, "{elapsed:.9},{hz:.9},{sigma:.6e},,{}", readings.len())?;
    Ok(())
}

fn extract(
    reader: &mut (impl Read + Seek),
    channels: &[u16],
    harmonics: &[u64],
    nominal_hz: u64,
    out: &mut impl Write,
) -> Result<()> {
    ensure!(
        !channels.is_empty() && !harmonics.is_empty(),
        "give at least one channel and one harmonic"
    );
    for &harmonic in harmonics {
        tone_setting(nominal_hz, harmonic)?;
    }
    let wave = WaveData::locate(reader)?;
    for &channel in channels {
        ensure!(
            (1..=wave.channels).contains(&channel),
            "channel must be between 1 and {}",
            wave.channels
        );
    }
    // One tracker per channel and harmonic, channel by channel.
    let mut sources = Vec::with_capacity(channels.len() * harmonics.len());
    for index in 0..channels.len() {
        let trackers = trackers_for(nominal_hz, harmonics, f64::from(wave.rate_hz))?;
        sources.extend(
            trackers
                .into_iter()
                .zip(harmonics)
                .map(|(t, &h)| (index, h, t)),
        );
    }
    let single = sources.len() == 1;

    let frame_bytes = usize::from(wave.channels) * 2;
    let block_frames = (32_768 / frame_bytes).max(1);
    let mut remaining = wave.bytes as usize / frame_bytes;
    let mut bytes = vec![0; block_frames * frame_bytes];
    let mut samples = vec![Vec::with_capacity(block_frames); channels.len()];
    let mut windows = 0;

    if single {
        writeln!(out, "elapsed_s,frequency_hz,tone_sigma_hz,reason")?;
    } else {
        writeln!(out, "elapsed_s,frequency_hz,tone_sigma_hz,reason,sources")?;
    }
    while remaining > 0 {
        let count = remaining.min(block_frames);
        let block = &mut bytes[..count * frame_bytes];
        reader.read_exact(block).context("reading WAV samples")?;
        for (channel, samples) in channels.iter().zip(&mut samples) {
            let channel_byte = usize::from(channel - 1) * 2;
            samples.clear();
            samples.extend(block.chunks_exact(frame_bytes).map(|frame| {
                let sample = i16::from_le_bytes([frame[channel_byte], frame[channel_byte + 1]]);
                f32::from(sample) / 32_768.0
            }));
        }
        let lines: Vec<_> = sources
            .iter_mut()
            .map(|(index, _, tracker)| tracker.push(&samples[*index]))
            .collect();
        let count_windows = lines[0].len();
        ensure!(
            lines.iter().all(|l| l.len() == count_windows),
            "the sources' measurement windows do not align"
        );
        for window in 0..count_windows {
            windows += 1;
            let elapsed = lines[0][window].elapsed_s;
            ensure!(
                lines
                    .iter()
                    .all(|l| (l[window].elapsed_s - elapsed).abs() < 1e-9),
                "the sources' measurement windows do not align"
            );
            let mut readings = Vec::new();
            let mut first_refusal = None;
            for (source, (_, harmonic, _)) in lines.iter().zip(&sources) {
                match &source[window].line {
                    Ok(line) => readings.push((
                        nominal_hz as f64 + line.hz / *harmonic as f64,
                        line.sigma_hz / *harmonic as f64,
                    )),
                    Err(why) => {
                        first_refusal.get_or_insert(why.as_str());
                    }
                }
            }
            if !single {
                write_combined(out, elapsed, &readings, first_refusal)?;
            } else if let Some(&(hz, sigma)) = readings.first() {
                writeln!(out, "{elapsed:.9},{hz:.9},{sigma:.6e},")?;
            } else {
                let why = first_refusal.unwrap_or_default();
                writeln!(out, "{elapsed:.9},,,\"{}\"", why.replace('"', "\"\""))?;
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
    let channels = parse_list(channel.to_str().context("invalid channel")?, "channel")?;
    let harmonics = parse_list(harmonic.to_str().context("invalid harmonic")?, "harmonic")?;
    let path = Path::new(path);
    let mut wav =
        BufReader::new(File::open(path).with_context(|| format!("opening {}", path.display()))?);
    let mut out = BufWriter::new(io::stdout().lock());
    extract(&mut wav, &channels, &harmonics, nominal, &mut out)?;
    out.flush()?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::f64::consts::TAU;
    use std::io::Cursor;

    fn wav(rate_hz: u32, samples: &[i16]) -> Cursor<Vec<u8>> {
        wav_channels(rate_hz, 1, samples)
    }

    fn wav_channels(rate_hz: u32, channels: u16, samples: &[i16]) -> Cursor<Vec<u8>> {
        let data_bytes = (samples.len() * 2) as u32;
        let mut bytes = Vec::new();
        bytes.extend_from_slice(b"RIFF");
        bytes.extend_from_slice(&(36 + data_bytes).to_le_bytes());
        bytes.extend_from_slice(b"WAVEfmt ");
        bytes.extend_from_slice(&16u32.to_le_bytes());
        bytes.extend_from_slice(&1u16.to_le_bytes());
        bytes.extend_from_slice(&channels.to_le_bytes());
        bytes.extend_from_slice(&rate_hz.to_le_bytes());
        bytes.extend_from_slice(&(rate_hz * 2 * u32::from(channels)).to_le_bytes());
        bytes.extend_from_slice(&(2 * channels).to_le_bytes());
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

    /// A deterministic white noise sample in [-1, 1).
    fn hiss(seed: &mut u64) -> f64 {
        *seed = seed
            .wrapping_mul(6_364_136_223_846_793_005)
            .wrapping_add(1_442_695_040_888_963_407);
        (*seed >> 11) as f64 / (1u64 << 52) as f64 - 1.0
    }

    /// Readings and their scatter about the truth, from the windows that
    /// `sources` sources read, or from every reading.
    fn scatter_hz(csv: &[u8], truth_hz: f64, sources: Option<&str>) -> (usize, f64) {
        let text = String::from_utf8(csv.to_vec()).unwrap();
        let values: Vec<f64> = text
            .lines()
            .skip(1)
            .filter(|line| sources.is_none_or(|count| line.split(',').nth(4) == Some(count)))
            .filter_map(|line| line.split(',').nth(1).unwrap().parse().ok())
            .collect();
        let mean_square =
            values.iter().map(|hz| (hz - truth_hz).powi(2)).sum::<f64>() / values.len() as f64;
        (values.len(), mean_square.sqrt())
    }

    #[test]
    fn harmonics_read_together_are_averaged_in_shared_windows() {
        let rate = 8_000;
        let samples: Vec<i16> = (0..20 * rate)
            .map(|sample| {
                let t = f64::from(sample) / f64::from(rate);
                let h2 = (TAU * 2.0 * 50.01 * t).sin();
                let h4 = (TAU * 4.0 * 50.01 * t).sin();
                (3_000.0 * (h2 + h4)).round() as i16
            })
            .collect();
        let mut out = Vec::new();
        extract(&mut wav(rate, &samples), &[1], &[2, 4], 50, &mut out).unwrap();
        let text = String::from_utf8(out.clone()).unwrap();
        assert!(text.starts_with("elapsed_s,frequency_hz,tone_sigma_hz,reason,sources\n"));
        assert!(
            text.lines().skip(1).all(|line| line.ends_with(",2")),
            "{text}"
        );
        for hz in readings(&out) {
            assert!((hz.unwrap() - 50.01).abs() < 0.001);
        }
    }

    /// Scatter about the truth for the second and fourth harmonics read
    /// alone and together, with the given tone amplitudes in noise.
    fn harmonic_scatter(second: f64, fourth: f64) -> [(usize, f64); 3] {
        let rate = 8_000;
        let mut seed = 0x454E46;
        let samples: Vec<i16> = (0..120 * rate)
            .map(|sample| {
                let t = f64::from(sample) / f64::from(rate);
                let tones =
                    second * (TAU * 2.0 * 50.02 * t).sin() + fourth * (TAU * 4.0 * 50.02 * t).sin();
                (tones + 8_000.0 * hiss(&mut seed)).round() as i16
            })
            .collect();
        [&[2][..], &[4], &[2, 4]].map(|harmonics| {
            let mut out = Vec::new();
            extract(&mut wav(rate, &samples), &[1], harmonics, 50, &mut out).unwrap();
            // Windows only one harmonic read carry that harmonic's precision
            // alone. Averaging shows in the windows both read.
            scatter_hz(&out, 50.02, (harmonics.len() > 1).then_some("2"))
        })
    }

    #[test]
    fn harmonics_of_equal_grid_precision_average_down_their_scatter() {
        // A harmonic's error shrinks by its order in grid hertz, so the second
        // needs twice the fourth's amplitude to match its precision.
        let [(_, alone2), (_, alone4), (both, together)] = harmonic_scatter(600.0, 300.0);
        assert!(both >= 40, "{both} windows read by both");
        assert!(
            together < 0.85 * alone2.min(alone4),
            "{together} against {alone2} and {alone4}"
        );
    }

    #[test]
    fn a_noisier_harmonic_does_not_drag_the_average_down() {
        let [(_, alone2), (_, alone4), (both, together)] = harmonic_scatter(300.0, 300.0);
        assert!(both >= 40, "{both} windows read by both");
        assert!(alone2 > 1.5 * alone4, "{alone2} against {alone4}");
        assert!(together < alone4, "{together} against {alone4}");
    }

    #[test]
    fn a_silent_channel_leaves_the_other_channels_readings_unchanged() {
        let rate = 8_000;
        let samples: Vec<i16> = (0..12 * rate)
            .flat_map(|sample| {
                let t = f64::from(sample) / f64::from(rate);
                [(6_000.0 * (TAU * 2.0 * 49.98 * t).sin()).round() as i16, 0]
            })
            .collect();
        let mut alone = Vec::new();
        extract(
            &mut wav_channels(rate, 2, &samples),
            &[1],
            &[2],
            50,
            &mut alone,
        )
        .unwrap();
        let mut together = Vec::new();
        extract(
            &mut wav_channels(rate, 2, &samples),
            &[1, 2],
            &[2],
            50,
            &mut together,
        )
        .unwrap();
        assert_eq!(readings(&alone), readings(&together));
        let text = String::from_utf8(together).unwrap();
        assert!(
            text.lines().skip(1).all(|line| line.ends_with(",1")),
            "{text}"
        );
    }

    #[test]
    fn source_lists_are_parsed_and_checked() {
        assert_eq!(parse_list::<u16>("1,2", "channel").unwrap(), vec![1, 2]);
        assert_eq!(parse_list::<u64>("4", "harmonic").unwrap(), vec![4]);
        assert!(parse_list::<u16>("1,,2", "channel").is_err());
        assert!(parse_list::<u16>("1,1", "channel").is_err());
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
        extract(&mut wav(rate, &samples), &[1], &[1], 50, &mut out).unwrap();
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
        extract(&mut wav(rate, &samples), &[1], &[1], 50, &mut out).unwrap();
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
        extract(&mut wav(rate, &samples), &[1], &[3], 50, &mut out).unwrap();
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
                    let result =
                        extract(&mut wav(rate, &quiet), &[1], &[harmonic], nominal, &mut out);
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
        extract(&mut wav(rate, &samples), &[1], &[1], 60, &mut out).unwrap();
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
        extract(&mut wav(rate, &samples), &[1], &[4], 50, &mut out).unwrap();
        for hz in readings(&out) {
            assert!((hz.unwrap() - 49.97).abs() < 0.001);
        }
    }
}
