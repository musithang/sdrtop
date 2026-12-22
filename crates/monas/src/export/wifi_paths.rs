// SPDX-License-Identifier: GPL-3.0-or-later
// Copyright (C) 2026 MusiThang <viktor.laszlo92@protonmail.com>

//! The path from one router, a second to a row: how much it was changing,
//! how far it was from the kept picture, and by how much at each tone.
//!
//! **A second not measured is a row left empty, never a zero**: zero is a
//! path that did not change, and this is one nobody heard.

use crate::engine::view::wifi::{paths, router_words};
use crate::engine::view::Clock;
use crate::state::SdrMetrics;

/// The columns before the tones' own.
const FIXED: &str = "second,beacons,gap,over_noise,tone_snr_db,change_db,noise_db";

/// The header row: each tone's column named by where it lies from the
/// channel's centre.
pub fn header(state: &SdrMetrics) -> String {
    let tones = paths(state, Clock::now(), None).readings.tones_mhz;
    let named = tones.iter().map(|mhz| format!(",diff_db_at_{mhz:+.2}_mhz"));
    format!("{FIXED}{}", named.collect::<String>())
}

/// The engine's account of each second written as text.
pub fn rows(state: &SdrMetrics) -> Vec<String> {
    let opt = |v: Option<f64>| v.map(|v| format!("{v:.2}")).unwrap_or_default();
    let read = paths(state, Clock::now(), None).readings;
    let count = read.tones_mhz.len();
    read.seconds
        .iter()
        .map(|s| {
            let mut fields = vec![
                s.at_s.to_string(),
                s.beacons.to_string(),
                if s.gap { "yes" } else { "no" }.to_string(),
                opt(s.over_noise),
                opt(s.tone_snr_db),
                opt(s.change_db),
                opt(s.noise_db),
            ];
            match &s.difference_db {
                Some(tones) => fields.extend(tones.iter().map(|t| opt(*t))),
                None => fields.extend(std::iter::repeat_n(String::new(), count)),
            }
            fields.join(",")
        })
        .collect()
}

/// Whose path it is, or why the file is empty.
pub fn note(state: &SdrMetrics) -> String {
    let p = &state.net.wifi.paths;
    match p.network().filter(|_| !p.seconds.is_empty()) {
        Some(n) => format!(
            "the path from {} ({}) to the antenna, both radios' filters in it; over_noise is how \
             much it was changing, about 1 for a path that stays; the rest is against the kept \
             picture",
            router_words(state, n),
            state.net.show_address(n.bssid, false, None),
        ),
        None => {
            let why = crate::engine::view::wifi::no_path(state);
            let why = why.map_or("no second is over yet".to_string(), |w| w.why());
            format!("no path: {why}")
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn followed() -> SdrMetrics {
        let mut m = SdrMetrics::fixture().streaming();
        m.show_view("wifi_room", "wifi_paths");
        // No beacon from 10 s to 12 s.
        m.net.wifi.paths =
            crate::signal::net::paths::sample(15, |_| 0.3, |s| !(10.0..12.0).contains(&s));
        m
    }

    #[test]
    fn an_unmeasured_second_exports_empty_not_zero() {
        let m = followed();
        let (header, rows) = (header(&m), rows(&m));
        assert!(header.contains(",diff_db_at_-7.00_mhz,"), "{header}");
        assert!(header.ends_with(",diff_db_at_+7.00_mhz"), "{header}");
        assert_eq!(rows.len(), 15);
        for r in &rows {
            assert_eq!(r.split(',').count(), header.split(',').count(), "{r}");
        }
        assert!(rows[10].starts_with("10,0,no,"), "{}", rows[10]);
        let empty = rows[10].splitn(5, ',').last().unwrap();
        assert!(empty.chars().all(|c| c == ','), "{empty}");
    }

    #[test]
    fn the_export_is_the_records_numbers() {
        let m = followed();
        let s = &paths(&m, Clock::now(), None).readings.seconds[9];
        let fields: Vec<String> = rows(&m)[9].split(',').map(String::from).collect();
        assert_eq!(fields[3], format!("{:.2}", s.over_noise.unwrap()));
        assert_eq!(fields[5], format!("{:.2}", s.change_db.unwrap()));
        let tone = s.difference_db.as_ref().unwrap()[20].unwrap();
        assert_eq!(fields[7 + 20], format!("{tone:.2}"));
    }

    #[test]
    fn the_note_names_the_router_as_the_address_mode_does() {
        let mut m = followed();
        assert!(note(&m).contains("Workbench (02:00:00:00:00:01)"));
        m.net.address_display = crate::state::AddressDisplay::Masked;
        assert!(!note(&m).contains("Workbench") && !note(&m).contains("02:00"));
        m.net.wifi.paths = Default::default();
        assert!(note(&m).starts_with("no path: "), "{}", note(&m));
    }
}
