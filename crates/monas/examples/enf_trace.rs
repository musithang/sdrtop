// SPDX-License-Identifier: GPL-3.0-or-later
// Copyright (C) 2026 MusiThang <viktor.laszlo92@protonmail.com>

//! Extract the electrical network frequency trace from one PCM WAV channel.

use anyhow::{anyhow, bail, ensure, Context, Result};
use monas::signal::doppler::{track::RealTracker, CarrierSetting};
use std::fs::File;
use std::io::{self, BufReader, BufWriter, Read, Seek, SeekFrom, Write};
use std::path::Path;

const USAGE: &str = "cargo run -p monas --example enf_trace -- FILE.wav CHANNEL HARMONIC\n\
                    CHANNEL is one-based. HARMONIC is 1 or 2 for a nominal 50 Hz grid.";
const NOMINAL_HZ: u64 = 50;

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

fn extract(
    reader: &mut (impl Read + Seek),
    channel: u16,
    harmonic: u64,
    out: &mut impl Write,
) -> Result<()> {
    ensure!((1..=2).contains(&harmonic), "harmonic must be 1 or 2");
    let wave = WaveData::locate(reader)?;
    ensure!(
        (1..=wave.channels).contains(&channel),
        "channel must be between 1 and {}",
        wave.channels
    );
    let setting = CarrierSetting {
        hz: NOMINAL_HZ * harmonic,
        span_hz: 1.5,
        resolution_hz: 0.25,
    };
    let mut tracker =
        RealTracker::new(setting, f64::from(wave.rate_hz)).map_err(|why| anyhow!(why))?;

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
                    NOMINAL_HZ as f64 + line.hz / harmonic as f64,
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
    let [path, channel, harmonic] = args.as_slice() else {
        bail!("{USAGE}");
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
    extract(&mut wav, channel, harmonic, &mut out)?;
    out.flush()?;
    Ok(())
}
