// SPDX-License-Identifier: GPL-3.0-or-later
// Copyright (C) 2026 MusiThang <viktor.laszlo92@protonmail.com>

//! Which of a device's formats to play in, and the sound spread over its
//! channels.
//!
//! **48 kHz or nothing.** The ring is at 48 kHz, and the worker's rate
//! converter already follows the sink's clock; a second conversion here to
//! some other rate would be a second place the pitch could drift. Every
//! sound server of the last decade takes 48 kHz, so a device that does not
//! is refused with what it does take, rather than played wrongly.
//!
//! **Stereo first.** Two channels take left and right as they are; more
//! take them on the first two and silence on the rest (a surround device's
//! front pair); one takes their mean.

use crate::signal::listen::ring::RATE_HZ;

/// A sample type a device asks for.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Format {
    F32,
    I32,
    I16,
    U16,
    /// Anything else: offered, never chosen.
    Other,
}

impl Format {
    fn rank(self) -> Option<u8> {
        match self {
            Format::F32 => Some(0),
            Format::I32 => Some(1),
            Format::I16 => Some(2),
            Format::U16 => Some(3),
            Format::Other => None,
        }
    }

    fn word(self) -> &'static str {
        match self {
            Format::F32 => "32-bit float",
            Format::I32 => "32-bit",
            Format::I16 => "16-bit",
            Format::U16 => "unsigned 16-bit",
            Format::Other => "another format",
        }
    }
}

/// One format a device offers: its channels, its range of rates, its
/// sample type.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Offer {
    pub channels: u16,
    pub min_hz: u32,
    pub max_hz: u32,
    pub format: Format,
}

/// The offer to play in, by its place in `offers`, or why none will do.
pub fn choose(offers: &[Offer]) -> Result<usize, String> {
    let rate = RATE_HZ as u32;
    let channels_rank = |c: u16| match c {
        2 => Some(0u16),
        0 => None,
        1 => Some(u16::MAX),
        more => Some(more),
    };
    offers
        .iter()
        .enumerate()
        .filter(|(_, o)| (o.min_hz..=o.max_hz).contains(&rate))
        .filter_map(|(i, o)| Some(((channels_rank(o.channels)?, o.format.rank()?), i)))
        .min()
        .map(|(_, i)| i)
        .ok_or_else(|| {
            let what: Vec<String> = offers
                .iter()
                .map(|o| {
                    let rates = if o.min_hz == o.max_hz {
                        format!("{} kHz", o.min_hz as f64 / 1e3)
                    } else {
                        format!("{} to {} kHz", o.min_hz as f64 / 1e3, o.max_hz as f64 / 1e3)
                    };
                    format!("{} channels at {rates}, {}", o.channels, o.format.word())
                })
                .collect();
            if what.is_empty() {
                "the sound device offers no output format".to_string()
            } else {
                format!(
                    "the sound device takes no 48 kHz output it can be given; it offers {}",
                    what.join("; ")
                )
            }
        })
}

/// The ring's interleaved left and right, `stereo`, over a device's
/// `channels`, each sample through `convert`. As many frames as both hold.
pub fn spread<T: Copy>(stereo: &[f32], channels: usize, out: &mut [T], convert: impl Fn(f32) -> T) {
    if channels == 0 {
        return;
    }
    let silence = convert(0.0);
    for (frame, lr) in out.chunks_mut(channels).zip(stereo.as_chunks::<2>().0) {
        let (l, r) = (lr[0].clamp(-1.0, 1.0), lr[1].clamp(-1.0, 1.0));
        match frame.len() {
            1 => frame[0] = convert(0.5 * (l + r)),
            _ => {
                frame[0] = convert(l);
                frame[1] = convert(r);
                frame[2..].fill(silence);
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn offer(channels: u16, min_hz: u32, max_hz: u32, format: Format) -> Offer {
        Offer {
            channels,
            min_hz,
            max_hz,
            format,
        }
    }

    #[test]
    fn stereo_float_at_48_khz_is_chosen_over_everything_else() {
        let offers = [
            offer(1, 8_000, 192_000, Format::F32),
            offer(6, 8_000, 192_000, Format::F32),
            offer(2, 8_000, 192_000, Format::I16),
            offer(2, 44_100, 48_000, Format::F32),
            offer(2, 8_000, 192_000, Format::Other),
        ];
        assert_eq!(choose(&offers), Ok(3));
    }

    #[test]
    fn more_channels_beat_one_and_fewer_beat_more() {
        let offers = [
            offer(1, 48_000, 48_000, Format::F32),
            offer(8, 48_000, 48_000, Format::F32),
            offer(4, 48_000, 48_000, Format::I16),
        ];
        assert_eq!(choose(&offers), Ok(2));
    }

    #[test]
    fn a_device_with_no_48_khz_is_refused_with_what_it_takes() {
        let why = choose(&[
            offer(2, 44_100, 44_100, Format::I16),
            offer(2, 96_000, 192_000, Format::F32),
        ])
        .unwrap_err();
        assert_eq!(
            why,
            "the sound device takes no 48 kHz output it can be given; it offers \
             2 channels at 44.1 kHz, 16-bit; 2 channels at 96 to 192 kHz, 32-bit float"
        );
        assert!(choose(&[]).unwrap_err().contains("no output format"));
    }

    #[test]
    fn stereo_spreads_over_one_two_and_six_channels() {
        let stereo = [0.5, -0.25, 0.1, 0.3];
        let mut two = [9.0f32; 4];
        spread(&stereo, 2, &mut two, |x| x);
        assert_eq!(two, [0.5, -0.25, 0.1, 0.3]);
        let mut one = [9.0f32; 2];
        spread(&stereo, 1, &mut one, |x| x);
        assert_eq!(one, [0.125, 0.2]);
        let mut six = [9.0f32; 12];
        spread(&stereo, 6, &mut six, |x| x);
        assert_eq!(&six[..6], &[0.5, -0.25, 0.0, 0.0, 0.0, 0.0]);
        assert_eq!(&six[6..8], &[0.1, 0.3]);
    }

    #[test]
    fn a_sample_past_full_scale_is_held_at_it() {
        let mut out = [0i16; 2];
        spread(&[1.7, -3.0], 2, &mut out, |x| (x * 32767.0) as i16);
        assert_eq!(out, [32767, -32767]);
    }
}
