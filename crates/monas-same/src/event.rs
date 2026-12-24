// SPDX-License-Identifier: GPL-3.0-or-later
// Copyright (C) 2026 MusiThang <viktor.laszlo92@protonmail.com>

//! The codes' words: who began a message and what it is about.
//!
//! The names are the lists' own: 47 CFR 11.31 (d) and (e), and NWSI 10-1712
//! A.4 for what only the weather radio sends (SQW and the control codes).

/// Who a message's first code says began it; None for a code not on the
/// list, whose messages the instruction has a receiver refuse.
pub fn originator(code: &str) -> Option<&'static str> {
    Some(match code {
        "EAS" => "EAS participant",
        "CIV" => "Civil authorities",
        "WXR" => "National Weather Service",
        "PEP" => "United States Government",
        _ => return None,
    })
}

/// How much an event asks of whoever hears it.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Kind {
    /// A threat, likely and near.
    Warning,
    /// The same, less sure of when, where or whether.
    Watch,
    /// Not itself the danger, but what may lead to it.
    Emergency,
    /// More about one of the others.
    Statement,
    /// A test or a demonstration: nothing is happening.
    Test,
    /// For the network's own staff and transmitters.
    Control,
}

use Kind::{Control, Emergency, Statement, Test, Warning, Watch};

/// Every event on the lists, by code.
const EVENTS: [(&str, &str, Kind); 62] = [
    ("ADR", "Administrative Message", Control),
    ("AVA", "Avalanche Watch", Watch),
    ("AVW", "Avalanche Warning", Warning),
    ("BLU", "Blue Alert", Warning),
    ("BZW", "Blizzard Warning", Warning),
    ("CAE", "Child Abduction Emergency", Emergency),
    ("CDW", "Civil Danger Warning", Warning),
    ("CEM", "Civil Emergency Message", Emergency),
    ("CFA", "Coastal Flood Watch", Watch),
    ("CFW", "Coastal Flood Warning", Warning),
    ("DMO", "Practice/Demo Warning", Test),
    ("DSW", "Dust Storm Warning", Warning),
    ("EAN", "Emergency Action Notification", Emergency),
    ("EQW", "Earthquake Warning", Warning),
    ("EVI", "Evacuation Immediate", Warning),
    ("EWW", "Extreme Wind Warning", Warning),
    ("FFA", "Flash Flood Watch", Watch),
    ("FFS", "Flash Flood Statement", Statement),
    ("FFW", "Flash Flood Warning", Warning),
    ("FLA", "Flood Watch", Watch),
    ("FLS", "Flood Statement", Statement),
    ("FLW", "Flood Warning", Warning),
    ("FRW", "Fire Warning", Warning),
    ("HLS", "Hurricane Statement", Statement),
    ("HMW", "Hazardous Materials Warning", Warning),
    ("HUA", "Hurricane Watch", Watch),
    ("HUW", "Hurricane Warning", Warning),
    ("HWA", "High Wind Watch", Watch),
    ("HWW", "High Wind Warning", Warning),
    ("LAE", "Local Area Emergency", Emergency),
    ("LEW", "Law Enforcement Warning", Warning),
    ("MEP", "Missing and Endangered Persons", Emergency),
    ("NIC", "National Information Center", Statement),
    ("NMN", "Network Message Notification", Control),
    ("NPT", "National Periodic Test", Test),
    ("NUW", "Nuclear Power Plant Warning", Warning),
    ("RHW", "Radiological Hazard Warning", Warning),
    ("RMT", "Required Monthly Test", Test),
    ("RWT", "Required Weekly Test", Test),
    ("SMW", "Special Marine Warning", Warning),
    ("SPS", "Special Weather Statement", Statement),
    ("SPW", "Shelter in Place Warning", Warning),
    ("SQW", "Snow Squall Warning", Warning),
    ("SSA", "Storm Surge Watch", Watch),
    ("SSW", "Storm Surge Warning", Warning),
    ("SVA", "Severe Thunderstorm Watch", Watch),
    ("SVR", "Severe Thunderstorm Warning", Warning),
    ("SVS", "Severe Weather Statement", Statement),
    ("TOA", "Tornado Watch", Watch),
    ("TOE", "911 Telephone Outage Emergency", Emergency),
    ("TOR", "Tornado Warning", Warning),
    ("TRA", "Tropical Storm Watch", Watch),
    ("TRW", "Tropical Storm Warning", Warning),
    ("TSA", "Tsunami Watch", Watch),
    ("TSW", "Tsunami Warning", Warning),
    ("TXB", "Transmitter Backup On", Control),
    ("TXF", "Transmitter Carrier Off", Control),
    ("TXO", "Transmitter Carrier On", Control),
    ("TXP", "Transmitter Primary On", Control),
    ("VOW", "Volcano Warning", Warning),
    ("WSA", "Winter Storm Watch", Watch),
    ("WSW", "Winter Storm Warning", Warning),
];

/// The event's name; None for a code not on the lists.
pub fn name(code: &str) -> Option<&'static str> {
    EVENTS.iter().find(|e| e.0 == code).map(|e| e.1)
}

/// What kind of event a code is. The lists' third letter says it for a code
/// newer than this one (W, A, E, S; NWSI 10-1712 A.5); None past that.
pub fn kind(code: &str) -> Option<Kind> {
    if let Some(e) = EVENTS.iter().find(|e| e.0 == code) {
        return Some(e.2);
    }
    match code.as_bytes().get(2)? {
        b'W' => Some(Warning),
        b'A' => Some(Watch),
        b'E' => Some(Emergency),
        b'S' => Some(Statement),
        _ => None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_list_is_in_order_and_each_code_once() {
        assert!(EVENTS.windows(2).all(|w| w[0].0 < w[1].0));
        assert!(EVENTS.iter().all(|e| e.0.len() == 3 && !e.1.is_empty()));
    }

    /// The third letter is the rule and the list its exceptions; the two
    /// agree wherever the instruction says they do.
    #[test]
    fn the_third_letter_agrees_with_the_list() {
        for (code, _, kind) in EVENTS {
            let by_letter = match code.as_bytes()[2] {
                b'W' => Warning,
                b'A' => Watch,
                b'E' => Emergency,
                b'S' => Statement,
                _ => continue,
            };
            assert_eq!(kind, by_letter, "{code}");
        }
    }

    #[test]
    fn a_code_not_on_the_list_has_a_kind_and_no_name() {
        assert_eq!((name("QQW"), kind("QQW")), (None, Some(Warning)));
        assert_eq!((name("QQQ"), kind("QQQ")), (None, None));
        assert_eq!(name("TOR"), Some("Tornado Warning"));
        assert_eq!(kind("RWT"), Some(Test));
        assert_eq!(originator("WXR"), Some("National Weather Service"));
        assert_eq!(originator("ABC"), None);
    }
}
