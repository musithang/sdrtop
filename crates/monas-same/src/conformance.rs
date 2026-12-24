// SPDX-License-Identifier: GPL-3.0-or-later
// Copyright (C) 2026 MusiThang <viktor.laszlo92@protonmail.com>

//! How far into the noise a header is read, and whether what is given is
//! ever wrong. The noise is white over the sound's 4 kHz, the ratio the
//! tones' power to all of it. Seeds are fixed, so a row that moves is the
//! receiver's doing.

use crate::receive::{Heard, Receiver};
use crate::testing::{quiet, thrice};
use monas_dsp::testkit::Rng;

const RATE: f64 = 8_000.0;

/// What `alerts` alerts of nine counties gave at `snr_db`.
#[derive(Debug, Default)]
struct Row {
    right: usize,
    wrong: usize,
    /// Ends of message heard where none was sent.
    ends: usize,
    unread: usize,
    missed: usize,
}

fn row(snr_db: f64, alerts: usize, seed: u64) -> Row {
    let mut rng = Rng::new(seed);
    // The tones' power is a half; a complex noise's real part has half its.
    let power = 10f64.powf(-snr_db / 10.0);
    let mut row = Row::default();
    for _ in 0..alerts {
        let mut places = String::new();
        for _ in 0..9 {
            places.push_str(&format!("-017{:03}", 1 + 2 * (rng.next_u64() % 100)));
        }
        let text = format!("ZCZC-WXR-SVR{places}+0045-3571730-KILX/NWS-");
        let mut sound = quiet(0.5, RATE);
        sound.extend(thrice(&text, RATE, 6.0));
        let noise = rng.noise(sound.len(), power);
        for (x, z) in sound.iter_mut().zip(noise) {
            *x += z.re;
        }
        let mut out = Vec::new();
        Receiver::new(RATE).unwrap().push(&sound, &mut out);
        let mut heard = false;
        for h in out {
            heard = true;
            match h {
                Heard::Message(m) if m.text == text => row.right += 1,
                Heard::Message(_) => row.wrong += 1,
                Heard::Unread { .. } => row.unread += 1,
                Heard::End { .. } => row.ends += 1,
            }
        }
        row.missed += usize::from(!heard);
    }
    row
}

/// All of them at 2 dB, most at none, and never a wrong one; those not
/// read are told as that.
#[test]
fn a_header_is_read_down_to_the_noises_own_level() {
    let clear = row(2.0, 12, 1);
    assert_eq!((clear.right, clear.wrong), (12, 0), "{clear:?}");
    let level = row(0.0, 24, 2);
    assert!(level.right >= 16 && level.wrong == 0, "{level:?}");
    let under = row(-3.0, 12, 3);
    assert!(under.unread >= 10 && under.wrong == 0, "{under:?}");
}

/// `cargo test -p monas-same -- --ignored --nocapture the_table`
#[test]
#[ignore]
fn the_table() {
    let snrs = [2.0, 1.0, 0.0, -1.0, -2.0, -4.0];
    for some in snrs.chunks(3) {
        std::thread::scope(|s| {
            let rows: Vec<_> = some
                .iter()
                .map(|&d| s.spawn(move || row(d, 250, 11)))
                .collect();
            for (snr, r) in some.iter().zip(rows) {
                println!("{snr:+} dB {:?}", r.join().unwrap());
            }
        });
    }
}

/// An hour of noise alone has nothing in it.
#[test]
#[ignore]
fn an_hour_of_noise() {
    let mut rng = Rng::new(5);
    let mut r = Receiver::new(RATE).unwrap();
    let mut out = Vec::new();
    for _ in 0..3600 {
        let z: Vec<f32> = rng.noise(8000, 1.0).iter().map(|z| z.re).collect();
        r.push(&z, &mut out);
    }
    assert_eq!(out, []);
}
