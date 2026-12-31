// SPDX-License-Identifier: GPL-3.0-or-later
// Copyright (C) 2026 MusiThang <viktor.laszlo92@protonmail.com>

//! Presets to sections.
//!
//! The only part of the menu with logic, and the only part that imports no
//! `Theme`, knows no width and never sees ratatui. Presets go in, sections come
//! out, and the two things that can go wrong (a preset filed nowhere, two
//! presets claiming one number key) are answers rather than panics.
//!
//! Keeping it drawing-free is what makes it testable with real assertions
//! instead of a rendered buffer, the same reason `iq_diagnostics/verdict.rs`
//! imports no theme.

use std::collections::HashMap;

use crate::config::PresetConfig;

/// The section id that keeps a preset out of the menu altogether.
///
/// `observer` uses it: that layout is what you are given when another process
/// holds the radio, not something you pick, and offering it in a list of choices
/// would say otherwise.
pub const HIDDEN: &str = "hidden";

/// The section a preset lands in when it names none. Only exists when something
/// is actually in it, so a default install never shows an empty row.
pub const OTHER: &str = "other";

/// The heading the band and the Bluetooth sections are drawn under.
pub const BLUETOOTH: &str = "Bluetooth";

/// The heading Wi-Fi's groups (`signal::net::WIFI_SECTIONS`) are drawn under.
pub const WIFI_HEADING: &str = "Wi-Fi";

/// The section that stands for Wi-Fi while none of its groups holds a view:
/// listed whenever the band is, with [`WIFI_NOTE`] in place of a list, and
/// retired as soon as a group under [`WIFI_HEADING`] has something in it.
pub const WIFI: &str = "wifi";

/// What Wi-Fi's empty section says, rather than showing an empty list.
pub const WIFI_NOTE: &str = "The Wi-Fi bench is being built.";

/// Display order, titles and the heading each is drawn under, for the
/// sections the built-ins use. The title is the group's name everywhere: the
/// menu's tree draws it, and the header names the view's section by it.
///
/// A section id a user preset invents is not in here: it sorts after these by
/// id, and [`OTHER`] sorts last of all.
const KNOWN: &[(&str, &str, Option<&str>)] = &[
    // The ids are older than the names and stay, so a user's presets filed
    // under them keep working.
    ("command_rail", "Spectrum", None),
    ("lab", "Receiver", None),
    ("sweep", "Sweep", None),
    ("micro", "Compact", None),
    // The NET feature's four (`signal::net::SECTIONS`): on a radio that cannot
    // work in the 2.4 GHz band their presets never reach the layout engine,
    // and the menu lists them refused, with the gate's reason.
    (crate::signal::net::SECTIONS[0], "Overview", Some(BLUETOOTH)),
    (
        crate::signal::net::SECTIONS[1],
        "Low Energy",
        Some(BLUETOOTH),
    ),
    (crate::signal::net::SECTIONS[2], "Classic", Some(BLUETOOTH)),
    (
        crate::signal::net::SECTIONS[3],
        "Long range",
        Some(BLUETOOTH),
    ),
    // Wi-Fi's groups, under a heading of their own and never inside
    // Bluetooth's: the two benches are separate menus.
    (
        crate::signal::net::WIFI_SECTIONS[0],
        "Channel",
        Some(WIFI_HEADING),
    ),
    (
        crate::signal::net::WIFI_SECTIONS[1],
        "Room",
        Some(WIFI_HEADING),
    ),
    (
        crate::signal::net::WIFI_SECTIONS[2],
        "Network",
        Some(WIFI_HEADING),
    ),
    (
        crate::signal::net::WIFI_SECTIONS[3],
        "Transmitter",
        Some(WIFI_HEADING),
    ),
    (WIFI, "Wi-Fi", None),
    // The Lab tile's FT8: the Radio tile's decoder, measured.
    (crate::signal::ft8::LAB_SECTION, "FT8", None),
    // The Radio tile's groups: a pager, the aircraft, then FT8.
    (crate::signal::pocsag::SECTION, "POCSAG", None),
    (crate::signal::adsb::SECTION, "ADS-B", None),
    (crate::signal::castaway::SECTION, "Iridium", None),
    (crate::signal::ft8::SECTION, "FT8", None),
    (crate::signal::listen::SECTION, "Listen", None),
    // Listen's bands, each a row of the Radio tile of its own.
    ("listen_fm", "FM broadcast", None),
    ("listen_air", "Aviation", None),
    ("listen_marine", "Marine", None),
    ("listen_weather", "Weather radio", None),
    ("listen_sw", "Shortwave", None),
    ("listen_walkie", "Walkie-talkies", None),
    ("listen_ham", "Ham bands", None),
];

/// One layout, as the menu shows it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Entry {
    /// The preset name, which is what `LayoutEngine::set_preset` wants.
    pub preset: String,
    /// The number key, if it won one.
    pub slot: Option<u8>,
    pub title: String,
    pub blurb: Option<String>,
    /// What the card says it shows (`PresetConfig::about`).
    pub about: Option<String>,
}

/// A named group of layouts.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Section {
    pub id: String,
    pub title: String,
    /// The heading this section is drawn under in the menu, if any: the
    /// sections sharing one sit together and are drawn indented below it. A
    /// heading is not a section, so the cursor never stops on it.
    pub parent: Option<&'static str>,
    /// What an empty section says in place of a list.
    pub note: Option<&'static str>,
    /// Slotted entries first in slot order, then the slotless ones by title.
    pub entries: Vec<Entry>,
}

/// Everything the menu draws, plus anything odd found while building it.
#[derive(Clone, Debug, PartialEq, Eq, Default)]
pub struct Menu {
    pub sections: Vec<Section>,
    /// Lines for the caller to log. Kept out of the build itself so this module
    /// stays pure: a slot collision is worth telling the user about, but not at
    /// the cost of this function needing a mutex.
    pub warnings: Vec<String>,
}

impl Menu {
    /// Look a section up by id. A test convenience, and marked as one: the app
    /// reaches sections by cursor position, never by name.
    #[cfg(test)]
    pub fn section(&self, id: &str) -> Option<&Section> {
        self.sections.iter().find(|s| s.id == id)
    }

    /// Where a preset sits, as `(section index, entry index)`, if the menu lists
    /// it at all. This is both the cursor position the menu opens on and the
    /// answer to "which section am I in".
    pub fn locate(&self, preset: &str) -> Option<(usize, usize)> {
        self.sections.iter().enumerate().find_map(|(si, s)| {
            s.entries
                .iter()
                .position(|e| e.preset == preset)
                .map(|ei| (si, ei))
        })
    }
}

/// Build the menu from the merged preset table.
pub fn build(presets: &HashMap<String, PresetConfig>) -> Menu {
    // A HashMap has no order, so sort by preset name first. Everything below
    // inherits that determinism, including which preset wins a contested slot.
    // Without this the menu would reshuffle itself between runs.
    let mut named: Vec<(&String, &PresetConfig)> = presets.iter().collect();
    named.sort_by(|a, b| a.0.cmp(b.0));

    let mut warnings = Vec::new();
    let mut grouped: HashMap<String, Vec<Entry>> = HashMap::new();

    for (name, preset) in named {
        let id = preset.section.as_deref().unwrap_or(OTHER);
        if id == HIDDEN {
            continue;
        }
        let bucket = grouped.entry(id.to_string()).or_default();

        // First by name keeps a contested slot. The loser stays on the list
        // without a key rather than disappearing: dropping it would hide a
        // layout the user wrote, which is a worse answer than "no shortcut".
        let slot = match preset.slot {
            Some(s) if bucket.iter().any(|e| e.slot == Some(s)) => {
                warnings.push(format!(
                    "preset '{name}' wanted slot {s} in section '{id}', which is taken"
                ));
                None
            }
            other => other,
        };

        bucket.push(Entry {
            preset: name.clone(),
            slot,
            title: preset.title.clone().unwrap_or_else(|| name.clone()),
            blurb: preset.blurb.clone(),
            about: preset.about.clone(),
        });
    }

    let mut sections: Vec<Section> = grouped
        .into_iter()
        .map(|(id, mut entries)| {
            // Slotted first in slot order, then the slotless by title. `None`
            // sorts after `Some` because the key leads with `slot.is_none()`.
            entries.sort_by(|a, b| {
                (a.slot.is_none(), a.slot, &a.title).cmp(&(b.slot.is_none(), b.slot, &b.title))
            });
            let title = section_title(&id);
            let parent = section_parent(&id);
            Section {
                id,
                title,
                parent,
                note: None,
                entries,
            }
        })
        .collect();

    // While no Wi-Fi group holds a view, Wi-Fi is listed anyway, as the band
    // is: exactly when one of the Bluetooth sections survived the gate, so a
    // radio that cannot reach 2.4 GHz is not shown a section it could never
    // use. The first Wi-Fi view retires it.
    if sections
        .iter()
        .any(|s| crate::signal::net::SECTIONS.contains(&s.id.as_str()))
        && !sections
            .iter()
            .any(|s| s.id == WIFI || s.parent == Some(WIFI_HEADING))
    {
        sections.push(Section {
            id: WIFI.to_string(),
            title: section_title(WIFI),
            parent: section_parent(WIFI),
            note: Some(WIFI_NOTE),
            entries: Vec::new(),
        });
    }

    sections.sort_by(|a, b| (section_rank(&a.id), &a.id).cmp(&(section_rank(&b.id), &b.id)));
    Menu { sections, warnings }
}

/// A section's title as the menu shows it: the known ones' own, `Other`, or
/// the id itself for one a user preset invented. Also what the NET header
/// calls the section it is in.
pub fn section_title(id: &str) -> String {
    if let Some((_, title, _)) = KNOWN.iter().find(|(k, _, _)| *k == id) {
        return (*title).to_string();
    }
    if id == OTHER {
        return "Other".to_string();
    }
    id.to_string()
}

/// The heading a section is drawn under: the known ones' own, none for a
/// section a user invented.
fn section_parent(id: &str) -> Option<&'static str> {
    KNOWN
        .iter()
        .find(|(k, _, _)| *k == id)
        .and_then(|(_, _, parent)| *parent)
}

/// Known sections in their declared order, then anything a user invented, then
/// Other, which is always last.
fn section_rank(id: &str) -> usize {
    if id == OTHER {
        return KNOWN.len() + 1;
    }
    KNOWN
        .iter()
        .position(|(k, _, _)| *k == id)
        .unwrap_or(KNOWN.len())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::config::LayoutConfig;

    fn bare_preset(section: Option<&str>, slot: Option<u8>) -> PresetConfig {
        PresetConfig {
            section: section.map(str::to_string),
            slot,
            ..Default::default()
        }
    }

    /// The built-ins land in these sections, in order: the Lab's own, the
    /// four Bluetooth groups, the band first among them, Wi-Fi's Channel and
    /// Room, the FT8 Lab, then the Radio tile's POCSAG, ADS-B, FT8, Listen and its five bands.
    #[test]
    fn the_builtins_build_their_sections_in_order() {
        let menu = build(&LayoutConfig::default_config().presets);
        let ids: Vec<&str> = menu.sections.iter().map(|s| s.id.as_str()).collect();
        assert_eq!(
            ids,
            [
                "command_rail",
                "lab",
                "sweep",
                "micro",
                "net",
                "le",
                "classic",
                "coded",
                "wifi_channel",
                "wifi_room",
                "ft8_lab",
                "pocsag",
                "adsb",
                "castaway",
                "ft8",
                "listen",
                "listen_fm",
                "listen_air",
                "listen_marine",
                "listen_weather",
                "listen_sw",
                "listen_walkie",
                "listen_ham"
            ]
        );
        assert!(menu.warnings.is_empty(), "{:?}", menu.warnings);
    }

    /// The NET feature's sections come after Micro: the band first, then
    /// each Bluetooth, each under its own title.
    #[test]
    fn the_net_sections_sort_in_order_with_their_titles() {
        let mut presets = LayoutConfig::default_config().presets;
        presets.insert("a_le".into(), bare_preset(Some("le"), Some(9)));
        presets.insert("a_classic".into(), bare_preset(Some("classic"), Some(9)));
        let menu = build(&presets);
        let ids: Vec<&str> = menu.sections.iter().map(|s| s.id.as_str()).collect();
        assert_eq!(
            ids,
            [
                "command_rail",
                "lab",
                "sweep",
                "micro",
                "net",
                "le",
                "classic",
                "coded",
                "wifi_channel",
                "wifi_room",
                "ft8_lab",
                "pocsag",
                "adsb",
                "castaway",
                "ft8",
                "listen",
                "listen_fm",
                "listen_air",
                "listen_marine",
                "listen_weather",
                "listen_sw",
                "listen_walkie",
                "listen_ham"
            ]
        );
        assert_eq!(menu.section("net").unwrap().title, "Overview");
        assert_eq!(menu.section("le").unwrap().title, "Low Energy");
        assert_eq!(menu.section("classic").unwrap().title, "Classic");
        assert_eq!(menu.section("coded").unwrap().title, "Long range");
    }

    /// The Bluetooth item holds the band and the three Bluetooth sections,
    /// each a group numbered from one; nothing else has a parent.
    #[test]
    fn bluetooth_holds_the_band_and_its_three_groups() {
        let menu = build(&LayoutConfig::default_config().presets);
        let parented: Vec<(&str, Option<&str>)> = menu
            .sections
            .iter()
            .map(|s| (s.id.as_str(), s.parent))
            .collect();
        assert_eq!(
            parented,
            [
                ("command_rail", None),
                ("lab", None),
                ("sweep", None),
                ("micro", None),
                ("net", Some("Bluetooth")),
                ("le", Some("Bluetooth")),
                ("classic", Some("Bluetooth")),
                ("coded", Some("Bluetooth")),
                ("wifi_channel", Some("Wi-Fi")),
                ("wifi_room", Some("Wi-Fi")),
                ("ft8_lab", None),
                ("pocsag", None),
                ("adsb", None),
                ("castaway", None),
                ("ft8", None),
                ("listen", None),
                ("listen_fm", None),
                ("listen_air", None),
                ("listen_marine", None),
                ("listen_weather", None),
                ("listen_sw", None),
                ("listen_walkie", None),
                ("listen_ham", None),
            ]
        );
    }

    /// Without a Wi-Fi view (a user who removed the built-in, say), Wi-Fi
    /// is listed with nothing in it, and says so rather than showing an
    /// empty list.
    #[test]
    fn wifi_without_a_view_is_listed_empty_and_says_why() {
        let mut presets = LayoutConfig::default_config().presets;
        presets.retain(|_, p| {
            !p.section
                .as_deref()
                .is_some_and(crate::signal::net::is_wifi)
        });
        let menu = build(&presets);
        let wifi = menu.section("wifi").expect("Wi-Fi is listed");
        assert_eq!(wifi.title, "Wi-Fi");
        assert!(wifi.entries.is_empty());
        assert!(
            wifi.note.is_some_and(|n| n.contains("being built")),
            "{:?}",
            wifi.note
        );
        assert!(
            menu.sections
                .iter()
                .all(|s| s.id == "wifi" || s.note.is_none()),
            "only the empty section carries a note"
        );
    }

    /// Wi-Fi is gated with Bluetooth: on a radio the band refuses, every NET
    /// preset is dropped before the menu is built, and Wi-Fi goes with them
    /// rather than standing alone as a promise the radio cannot keep.
    #[test]
    fn wifi_is_absent_when_the_band_is() {
        let mut presets = LayoutConfig::default_config().presets;
        presets.retain(|_, p| !p.section.as_deref().is_some_and(crate::signal::net::is_net));
        let menu = build(&presets);
        assert!(menu.section("wifi").is_none());
        assert!(menu.section("net").is_none());
    }

    /// A view filed under a Wi-Fi group gets that group's section, titled
    /// as the group and drawn under the Wi-Fi heading, after LE Coded.
    #[test]
    fn a_wifi_preset_files_under_its_heading() {
        let mut presets = LayoutConfig::default_config().presets;
        presets.insert(
            "wifi_view".into(),
            bare_preset(Some("wifi_channel"), Some(1)),
        );
        let menu = build(&presets);
        let channel = menu.section("wifi_channel").expect("Channel is listed");
        assert_eq!(channel.title, "Channel");
        assert_eq!(channel.parent, Some(WIFI_HEADING));
        assert!(channel.note.is_none());
        let ids: Vec<&str> = menu.sections.iter().map(|s| s.id.as_str()).collect();
        let coded = ids.iter().position(|&s| s == "coded").unwrap();
        let wifi = ids.iter().position(|&s| s == "wifi_channel").unwrap();
        assert_eq!(wifi, coded + 1, "{ids:?}");
    }

    /// Once a Wi-Fi group holds a view, the empty Wi-Fi item and its note
    /// are gone: the heading has something real under it.
    #[test]
    fn the_wifi_placeholder_retires_once_a_group_holds_a_view() {
        let mut presets = LayoutConfig::default_config().presets;
        presets.insert(
            "wifi_view".into(),
            bare_preset(Some("wifi_channel"), Some(1)),
        );
        let menu = build(&presets);
        assert!(menu.section(WIFI).is_none());
        assert!(menu.sections.iter().all(|s| s.note.is_none()));
    }

    /// A Wi-Fi group with nothing filed under it is not listed: Room,
    /// Network and Transmitter appear with their first view.
    #[test]
    fn an_empty_wifi_group_is_not_listed() {
        let mut presets = LayoutConfig::default_config().presets;
        presets.insert(
            "wifi_view".into(),
            bare_preset(Some("wifi_channel"), Some(1)),
        );
        let menu = build(&presets);
        for id in ["wifi_network", "wifi_transmitter"] {
            assert!(menu.section(id).is_none(), "{id}");
        }
    }

    /// A user preset filed under the band's id lands in its Overview.
    #[test]
    fn a_preset_filed_under_net_lands_in_the_overview() {
        let mut presets = LayoutConfig::default_config().presets;
        presets.insert("my_band".into(), bare_preset(Some("net"), Some(9)));
        let menu = build(&presets);
        let band = menu.section("net").unwrap();
        assert_eq!(band.title, "Overview");
        assert!(band.entries.iter().any(|e| e.preset == "my_band"));
    }

    /// The NET feature's views, a section each for the band and the two
    /// Bluetooths, numbered from one in each.
    #[test]
    fn the_net_feature_is_three_sections() {
        let menu = build(&LayoutConfig::default_config().presets);
        let titles = |id: &str| -> Vec<(Option<u8>, String)> {
            menu.section(id)
                .unwrap()
                .entries
                .iter()
                .map(|e| (e.slot, e.title.clone()))
                .collect()
        };
        let want = |v: &[(u8, &str)]| -> Vec<(Option<u8>, String)> {
            v.iter().map(|(s, t)| (Some(*s), t.to_string())).collect()
        };
        assert_eq!(
            titles("net"),
            want(&[(1, "Radio check"), (2, "Bluetooth survey")])
        );
        assert_eq!(
            titles("le"),
            want(&[(1, "LE devices"), (2, "Advertising"), (3, "One LE link")])
        );
        assert_eq!(
            titles("classic"),
            want(&[(1, "Piconets nearby"), (2, "Packets"), (3, "Both ends")])
        );
    }

    /// Slot order, not file order and not hash order.
    #[test]
    fn entries_come_out_in_slot_order() {
        let menu = build(&LayoutConfig::default_config().presets);
        let lab = menu.section("lab").expect("lab section");
        let names: Vec<&str> = lab.entries.iter().map(|e| e.preset.as_str()).collect();
        assert_eq!(names, ["lab_iq", "lab_rf", "lab_timing", "lab_signal"]);
    }

    /// `main` was unreachable before this change: a built-in layout that no key
    /// selected, findable only by accident in the `[P]` cycle.
    #[test]
    fn the_classic_layout_is_reachable() {
        let menu = build(&LayoutConfig::default_config().presets);
        let rail = menu.section("command_rail").expect("rail section");
        let classic = rail
            .entries
            .iter()
            .find(|e| e.preset == "main")
            .expect("main must be in the menu");
        assert_eq!(classic.slot, Some(5));
        assert_eq!(classic.title, "Classic screen");
    }

    /// Sweep keeps `lab_sweep` under its own section without renaming it. The
    /// name drives `is_lab_mode` and the sweep task, so the section had to be
    /// data for this to be possible at all.
    #[test]
    fn the_sweep_section_holds_a_lab_prefixed_preset() {
        let menu = build(&LayoutConfig::default_config().presets);
        let sweep = menu.section("sweep").expect("sweep section");
        let names: Vec<&str> = sweep.entries.iter().map(|e| e.preset.as_str()).collect();
        assert_eq!(names, ["lab_sweep", "micro_sweep"]);
    }

    /// `observer` is given, not chosen, so it stays out of the menu.
    #[test]
    fn hidden_presets_are_not_listed() {
        let menu = build(&LayoutConfig::default_config().presets);
        assert!(menu.locate("observer").is_none());
    }

    /// A user preset with no section is still reachable, in Other, which exists
    /// only when something is in it.
    #[test]
    fn a_preset_without_a_section_lands_in_other() {
        let mut presets = LayoutConfig::default_config().presets;
        presets.insert("my_thing".into(), bare_preset(None, None));
        let menu = build(&presets);

        let other = menu.section(OTHER).expect("other section");
        assert_eq!(other.title, "Other");
        assert_eq!(other.entries.len(), 1);
        // No title declared, so the preset name is the title.
        assert_eq!(other.entries[0].title, "my_thing");
        assert_eq!(other.entries[0].slot, None);
        // Other sorts last, after the four built-in sections.
        assert_eq!(menu.sections.last().unwrap().id, OTHER);
    }

    /// Nothing lands in Other unless something asks to.
    #[test]
    fn other_is_absent_when_every_preset_is_filed() {
        let menu = build(&LayoutConfig::default_config().presets);
        assert!(menu.section(OTHER).is_none());
    }

    /// A section id nobody declared still works: it sorts after the known ones
    /// and takes its id as its title.
    #[test]
    fn an_invented_section_sorts_after_the_known_ones() {
        let mut presets = LayoutConfig::default_config().presets;
        presets.insert("mine".into(), bare_preset(Some("nightwatch"), Some(1)));
        let menu = build(&presets);

        let ids: Vec<&str> = menu.sections.iter().map(|s| s.id.as_str()).collect();
        assert_eq!(
            ids,
            [
                "command_rail",
                "lab",
                "sweep",
                "micro",
                "net",
                "le",
                "classic",
                "coded",
                "wifi_channel",
                "wifi_room",
                "ft8_lab",
                "pocsag",
                "adsb",
                "castaway",
                "ft8",
                "listen",
                "listen_fm",
                "listen_air",
                "listen_marine",
                "listen_weather",
                "listen_sw",
                "listen_walkie",
                "listen_ham",
                "nightwatch"
            ]
        );
        assert_eq!(menu.section("nightwatch").unwrap().title, "nightwatch");
    }

    /// Two presets cannot own one number key in one section. The first by name
    /// keeps it, the second stays listed without a key, and the caller is told.
    #[test]
    fn a_slot_collision_is_reported_and_the_loser_stays_listed() {
        let mut presets = LayoutConfig::default_config().presets;
        presets.insert("zz_intruder".into(), bare_preset(Some("lab"), Some(1)));
        let menu = build(&presets);
        let lab = menu.section("lab").expect("lab section");

        let iq = lab.entries.iter().find(|e| e.preset == "lab_iq").unwrap();
        let intruder = lab
            .entries
            .iter()
            .find(|e| e.preset == "zz_intruder")
            .expect("the loser must still be listed");
        assert_eq!(iq.slot, Some(1), "the first by name keeps the slot");
        assert_eq!(
            intruder.slot, None,
            "the loser keeps its place, loses its key"
        );

        assert_eq!(menu.warnings.len(), 1);
        assert!(
            menu.warnings[0].contains("zz_intruder") && menu.warnings[0].contains("lab"),
            "the warning must name the preset and the section: {:?}",
            menu.warnings[0]
        );
    }

    /// The same slot in two different sections is the whole point, not a clash.
    #[test]
    fn the_same_slot_in_two_sections_is_fine() {
        let menu = build(&LayoutConfig::default_config().presets);
        assert!(menu.warnings.is_empty());
        for section in ["command_rail", "lab", "sweep", "micro", "net"] {
            let s = menu.section(section).unwrap();
            assert_eq!(s.entries[0].slot, Some(1), "{section} has no slot 1");
        }
    }

    /// Building twice gives the same answer. `presets` is a `HashMap`, so an
    /// iteration-order dependency here would surface as a menu that reshuffles
    /// itself between runs, which is exactly the kind of bug nobody reports.
    #[test]
    fn the_build_is_deterministic() {
        let presets = LayoutConfig::default_config().presets;
        assert_eq!(build(&presets), build(&presets));
    }

    /// An empty config is not a crash. `LayoutConfig` can in principle carry no
    /// presets at all, and the menu has to render that as nothing rather than
    /// panic on an empty section list.
    #[test]
    fn an_empty_preset_table_builds_an_empty_menu() {
        let menu = build(&HashMap::new());
        assert!(menu.sections.is_empty());
        assert!(menu.warnings.is_empty());
        assert!(menu.locate("anything").is_none());
    }
}
