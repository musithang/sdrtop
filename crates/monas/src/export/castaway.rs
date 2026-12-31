// SPDX-License-Identifier: GPL-3.0-or-later
// Copyright (C) 2026 MusiThang <viktor.laszlo92@protonmail.com>

//! Castaway's sky, kept: how much was heard each way at each height, a row to
//! a cell, and read back to set another night against it.
//!
//! **There is no place in it.** The counts alone say something of the
//! latitude, since the satellites cross thickest towards the poles, but not
//! where the listener is.

use std::path::{Path, PathBuf};

use crate::engine::view::castaway::{placed, WAY_NAMES};
use crate::signal::castaway::sky::{Cell, Facing, HIGH, UP, WAYS};
use crate::state::castaway::Kept;
use crate::state::SdrMetrics;

pub const STEM: &str = "castaway-sky";
/// Steps are ten seconds with a satellite in the cell.
pub const HEADER: &str = "way,from_deg,steps_there,steps_heard,passes";
const LISTENED: &str = "listened";
const WINDOW: &str = "window faces";

pub fn rows(state: &SdrMetrics) -> Vec<String> {
    let Some(sky) = placed(&state.castaway).and_then(|(a, _)| a.solution.sky.as_ref()) else {
        return Vec::new();
    };
    let mut rows = Vec::with_capacity(UP * WAYS);
    for (r, row) in sky.strips().iter().enumerate() {
        for (way, c) in WAY_NAMES.iter().zip(row) {
            let from = r as f64 * HIGH;
            rows.push(format!("{way},{from},{},{},{}", c.there, c.heard, c.passes));
        }
    }
    rows
}

/// How long was listened, and which way it faces when that is known.
pub fn note(state: &SdrMetrics) -> Option<String> {
    let mut note = format!("{LISTENED} {:.0} s", state.castaway.listened_s);
    if let Some(Facing::Towards {
        bearing_deg,
        within_deg,
    }) = placed(&state.castaway)?.0.facing
    {
        note += &format!(", {WINDOW} {bearing_deg:.1} deg, within {within_deg:.1}");
    }
    Some(note)
}

/// The skies kept in `dir`, newest first.
pub fn kept(dir: &Path) -> Vec<PathBuf> {
    let mut all: Vec<PathBuf> = std::fs::read_dir(dir)
        .into_iter()
        .flatten()
        .flatten()
        .map(|e| e.path())
        .filter(|p| when(&name(p)).is_some())
        .collect();
    all.sort_unstable_by(|a, b| b.cmp(a));
    all
}

pub fn name(path: &Path) -> String {
    path.file_name()
        .map(|n| n.to_string_lossy().into_owned())
        .unwrap_or_default()
}

/// `castaway-sky-20261230-211400.csv` as `2026-12-30 21:14 UTC`.
fn when(name: &str) -> Option<String> {
    let t = name
        .strip_prefix(STEM)?
        .strip_prefix('-')?
        .strip_suffix(".csv")?;
    let digits = |s: &str| s.bytes().all(|b| b.is_ascii_digit());
    let (day, time) = t.split_once('-')?;
    if day.len() != 8 || time.len() != 6 || !digits(day) || !digits(time) {
        return None;
    }
    Some(format!(
        "{}-{}-{} {}:{} UTC",
        &day[..4],
        &day[4..6],
        &day[6..],
        &time[..2],
        &time[2..4]
    ))
}

pub fn read(path: &Path) -> Result<Kept, String> {
    let file = name(path);
    let bad = |why: &str| format!("cannot read {file}: {why}");
    let when = when(&file).ok_or_else(|| bad("not a kept sky's name"))?;
    let text = std::fs::read_to_string(path).map_err(|e| bad(&e.to_string()))?;
    let mut strips = vec![[Cell::default(); WAYS]; UP];
    let mut read = 0;
    let (mut window, mut listened_s) = (None, None);
    for line in text.lines() {
        if line.starts_with('#') {
            if let Some((_, said)) = line.split_once(WINDOW) {
                window = facing(said);
            }
            if let Some((_, said)) = line.split_once(LISTENED) {
                listened_s = said.split_once(" s").and_then(|(n, _)| number(n));
            }
            continue;
        }
        if line == HEADER || line.is_empty() {
            continue;
        }
        let (row, way, cell) = cell(line).ok_or_else(|| bad("a row is not one of a sky"))?;
        strips[row][way] = cell;
        read += 1;
    }
    if read != UP * WAYS {
        return Err(bad("it is not whole"));
    }
    let listened_s = listened_s.ok_or_else(|| bad("it does not say how long was listened"))?;
    Ok(Kept {
        file,
        when,
        listened_s,
        window,
        strips,
    })
}

fn facing(said: &str) -> Option<(f64, f64)> {
    let (bearing, within) = said.split_once("deg, within")?;
    number(bearing).zip(number(within))
}

fn number(s: &str) -> Option<f64> {
    s.trim().parse::<f64>().ok().filter(|v| v.is_finite())
}

fn cell(line: &str) -> Option<(usize, usize, Cell)> {
    let mut fields = line.split(',');
    let mut next = || fields.next();
    let way = next()?;
    let way = WAY_NAMES.iter().position(|w| *w == way)?;
    let row = (next()?.parse::<f64>().ok()? / HIGH).round();
    let row = (0.0..UP as f64).contains(&row).then_some(row as usize)?;
    let mut count = || next()?.parse::<u32>().ok();
    let cell = Cell {
        there: count()?,
        heard: count()?,
        passes: count()?,
    };
    (cell.heard <= cell.there).then_some((row, way, cell))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::signal::castaway::testing::{Fleet, Listener};
    use crate::signal::castaway::worker::testing::night;
    use crate::signal::castaway::Span;

    const AT: (f64, f64) = (47.497, 19.04);

    fn listened() -> SdrMetrics {
        let fleet = Fleet::new(6);
        let to = 3.0 * 3600.0;
        let calls = Listener {
            fleet: &fleet,
            place: AT,
            crystal: |_| 1.0,
            open: |bearing, _| {
                if (130.0..310.0).contains(&bearing) {
                    0.9
                } else {
                    0.02
                }
            },
            seed: 4,
        }
        .calls(0.0, to);
        let mut m = SdrMetrics::fixture().streaming();
        m.castaway = night(&calls, &[Span { from: 0.0, to }], &[to]);
        m
    }

    fn folder(name: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!("monas-{name}-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        dir
    }

    #[test]
    fn a_kept_sky_reads_back_as_it_was() {
        let dir = folder("kept-sky");
        let m = listened();
        let w = crate::export::castaway_sky(&m, &dir, 1_798_665_240, "test").unwrap();
        std::fs::write(dir.join("castaway-sky-notes.csv"), "mine").unwrap();
        assert_eq!(super::kept(&dir), std::slice::from_ref(&w.path));
        let k = read(&w.path).unwrap();
        let a = m.castaway.answer.as_ref().unwrap();
        assert_eq!(k.strips, a.solution.sky.as_ref().unwrap().strips());
        let Some(Facing::Towards { bearing_deg, .. }) = a.facing else {
            panic!("{:?}", a.facing)
        };
        assert!((k.window.unwrap().0 - bearing_deg).abs() < 0.06);
        assert!((k.listened_s - 10_800.0).abs() < 1.0);
        assert_eq!(k.when, "2026-12-30 21:14 UTC");
        // Half a file is no sky.
        let text = std::fs::read_to_string(&w.path).unwrap();
        std::fs::write(&w.path, &text[..text.len() / 2]).unwrap();
        assert!(read(&w.path).is_err());
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// Not the one worked out, and not the one set by hand.
    #[test]
    fn a_kept_sky_holds_no_place() {
        let dir = folder("kept-place");
        let mut m = listened();
        m.home.latitude = Some(AT.0);
        m.home.longitude = Some(AT.1);
        let w = crate::export::castaway_sky(&m, &dir, 0, "test").unwrap();
        let text = std::fs::read_to_string(&w.path).unwrap();
        for part in ["47.4", "47.5", "19.0", "latitude", "JN97"] {
            assert!(!text.contains(part), "{part}");
        }
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn without_a_sky_nothing_is_written() {
        let dir = folder("no-sky");
        let m = SdrMetrics::fixture();
        assert!(crate::export::castaway_sky(&m, &dir, 0, "test").is_err());
        assert!(super::kept(&dir).is_empty());
        let _ = std::fs::remove_dir_all(&dir);
    }
}
