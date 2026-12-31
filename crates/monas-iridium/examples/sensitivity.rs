// SPDX-License-Identifier: GPL-3.0-or-later
// Copyright (C) 2026 MusiThang <viktor.laszlo92@protonmail.com>

//! How weak a call can be and still be read, against how weak it could be read
//! by anyone. `sensitivity [bursts a level] [seconds of
//! noise] [levels in dB, with commas] [broadcast]`.
//!
//! For each level: calls lost by a decoder nobody could better, given all
//! there is to know about the burst (a floor: only the losses that can be
//! proven are counted); by this crate's decoder given the same; by the whole
//! receiver given nothing but samples; and by the usual hard decisions with
//! two repairs a block, given the same as the first two. The last columns are
//! calls the receiver got wrong and did not know it.
//!
//! With `broadcast` as the last word the receiver alone is tried, on those.

use monas_dsp::testkit::Rng;
use monas_iridium::testing::{add, frame, given, known, known_broadcast, usual, Known, Sits};
use monas_iridium::{code::Map, Broadcast, Message, Receiver, RingCall, Search};
use num_complex::Complex;

fn call(rng: &mut Rng) -> RingCall {
    loop {
        let r = [rng.next_u64(), rng.next_u64(), rng.next_u64()].map(|v| v as u32 & 0x1F_FFFF);
        if let Some(c) = RingCall::from_info(r) {
            return RingCall { interval: 48, ..c };
        }
    }
}

fn broadcast(rng: &mut Rng) -> Broadcast {
    loop {
        let r = [(); 4].map(|_| rng.next_u64() as u32 & 0x1F_FFFF);
        if let Some(b) = Broadcast::from_info(r) {
            return b;
        }
    }
}

/// Of `bursts` broadcasts: lost by anyone, lost with all given, lost by the
/// receiver, wrong, and without a word; and the seconds a burst took.
fn broadcasts(db: f64, bursts: usize) -> [f64; 6] {
    let mut rng = Rng::new(5000 + (db * 100.0) as i64 as u64);
    let (noise, mut map) = (10f64.powf(-db / 10.0), Map::default());
    let mut out = [0.0; 6];
    for _ in 0..bursts {
        let sent = broadcast(&mut rng);
        let given = known_broadcast(&mut map, &rng.noise(143, noise), noise as f32, &sent);
        let ([right, wrong, no_word], took) = heard(&mut rng, &sent, noise);
        out[0] += (given == Known::BeyondAnyone) as usize as f64;
        out[1] += (given != Known::Right) as usize as f64;
        out[2] += (right == 0) as usize as f64;
        out[3] += wrong as f64;
        out[4] += no_word as f64;
        out[5] += took / bursts as f64;
    }
    out
}

/// A burst that sits anywhere in noise, given to the receiver as samples:
/// how often it was read right, how often wrong, and whether no word was
/// found; and the time it took.
fn heard<M: Message + PartialEq>(rng: &mut Rng, sent: &M, noise: f64) -> ([usize; 3], f64) {
    let mut x = rng.noise(6000, noise);
    let sits = Sits {
        at: 1500.0 + 700.0 * rng.unit(),
        offset_hz: 80_000.0 * (rng.unit() - 0.5),
        drift_hz_s: 600.0 * (rng.unit() - 0.5),
        phase: rng.unit(),
        energy: 1.0,
    };
    add(&mut x, &frame(sent, 32, (rng.next_u64() & 3) as u8), sits);
    let mut got = Vec::new();
    let mut r = Receiver::<M>::new(Search {
        centre_hz: 0.0,
        half_width_hz: 45_000.0,
    })
    .expect("the band fits");
    let begun = std::time::Instant::now();
    r.push(0, &x, &mut |h| got.push(h));
    r.finish(&mut |h| got.push(h));
    let took = begun.elapsed().as_secs_f64();
    let right = got.iter().filter(|h| h.call == *sent).count();
    let no_word = (r.stats().words == 0) as usize;
    ([right, got.len() - right, no_word], took)
}

fn level(db: f64, bursts: usize) -> [usize; 6] {
    let mut rng = Rng::new(1000 + (db * 100.0) as i64 as u64);
    let noise = 10f64.powf(-db / 10.0);
    let mut map = Map::default();
    let mut lost = [0; 6];
    for _ in 0..bursts {
        let sent = call(&mut rng);
        let y = given(&sent, &rng.noise(124, noise));
        match known(&mut map, y, noise as f32, &sent) {
            Known::Right => {}
            Known::BeyondAnyone => {
                lost[0] += 1;
                lost[1] += 1;
            }
            Known::Wrong => lost[1] += 1,
        }
        lost[3] += (usual(&y) != Some(sent.info())) as usize;
        let ([right, wrong, no_word], _) = heard(&mut rng, &sent, noise);
        lost[2] += (right == 0) as usize;
        lost[4] += wrong;
        lost[5] += no_word;
    }
    lost
}

fn noise_only<M: Message>(seconds: usize) -> (monas_iridium::Stats, f64) {
    let mut rng = Rng::new(99);
    let mut r = Receiver::<M>::new(Search {
        centre_hz: 0.0,
        half_width_hz: 45_000.0,
    })
    .expect("the band fits");
    let mut spent = 0.0;
    for s in 0..seconds {
        let x: Vec<Complex<f32>> = rng.noise(250_000, 1.0);
        let t = std::time::Instant::now();
        r.push(s as u64 * 250_000, &x, &mut |_| {});
        spent += t.elapsed().as_secs_f64();
    }
    (r.stats(), spent / seconds as f64)
}

fn main() {
    let arg = |n, d| {
        std::env::args()
            .nth(n)
            .and_then(|a| a.parse().ok())
            .unwrap_or(d)
    };
    let (bursts, seconds) = (arg(1, 500usize), arg(2, 600usize));
    let levels: Vec<f64> = match std::env::args().nth(3) {
        Some(l) => l.split(',').filter_map(|v| v.parse().ok()).collect(),
        None => (2..=16).map(|i| i as f64 * 0.5).collect(),
    };
    if std::env::args().nth(4).as_deref() == Some("broadcast") {
        println!("Es/N0 dB  lost %: floor  given all  receiver | wrong  no word  ms a burst  ({bursts} a level)");
        std::thread::scope(|s| {
            let rows: Vec<_> = levels
                .iter()
                .map(|db| (db, s.spawn(|| broadcasts(*db, bursts))))
                .collect();
            for (db, row) in rows {
                let [floor, given, lost, wrong, no_word, took] = row.join().expect("a level");
                let [floor, given, lost] = [floor, given, lost].map(|v| 100.0 * v / bursts as f64);
                println!(
                    "{db:8.1} {floor:14.1} {given:10.1} {lost:9.1} | {wrong:5} {no_word:8} {:11.2}",
                    1e3 * took
                );
            }
        });
        let (stats, load) = noise_only::<Broadcast>(seconds);
        println!(
            "{seconds} s of noise: {stats:?}, {:.2} % of a core",
            100.0 * load
        );
        return;
    }
    let next = std::sync::atomic::AtomicUsize::new(0);
    let table = std::sync::Mutex::new(vec![[0; 6]; levels.len()]);
    std::thread::scope(|s| {
        for _ in 0..3 {
            s.spawn(|| loop {
                let i = next.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
                let Some(db) = levels.get(i) else { break };
                let row = level(*db, bursts);
                table.lock().expect("no panic elsewhere")[i] = row;
            });
        }
    });
    println!(
        "Es/N0 dB  lost %: floor  given all  receiver  usual | wrong  no word  ({bursts} a level)"
    );
    for (db, row) in levels.iter().zip(table.lock().expect("done").iter()) {
        let p = |i: usize| 100.0 * row[i] as f64 / bursts as f64;
        println!(
            "{db:8.1} {:14.1} {:10.1} {:9.1} {:6.1} | {:5} {:8}",
            p(0),
            p(1),
            p(2),
            p(3),
            row[4],
            row[5]
        );
    }
    let (stats, load) = noise_only::<RingCall>(seconds);
    println!(
        "{seconds} s of noise: {stats:?}, {:.2} % of a core",
        100.0 * load
    );
}
