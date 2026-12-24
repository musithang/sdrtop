// SPDX-License-Identifier: GPL-3.0-or-later
// Copyright (C) 2026 MusiThang <viktor.laszlo92@protonmail.com>

//! A header's text to its fields:
//! `ZCZC-ORG-EEE-PSSCCC-PSSCCC+TTTT-JJJHHMM-LLLLLLLL-`.
//!
//! **Read to the letter or not at all.** There is no checksum, so the shape
//! is part of the proof: every dash in its place, digits where digits stand,
//! an originator on the list, a purge time on its quarter hours. Only the
//! sender may be shorter than its eight: stations with a short name send it
//! as it is, with no spaces after.
//!
//! What a message says of time is when it was sent and how long the
//! *message* holds; the weather may outlast it (NWSI 10-1712 B.6), so nothing
//! here is called the event's end.

use crate::event;

/// The most places one header names.
pub const MOST_PLACES: usize = 31;

/// A place a message is for.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct Place {
    /// Which part of the county: 0 for all of it or a part not said.
    pub part: u8,
    /// The state's, territory's or stretch of sea's number.
    pub state: u8,
    /// The county's number in it; 0 is the whole state.
    pub county: u16,
}

impl Place {
    /// The six digits, as sent.
    pub fn code(&self) -> String {
        format!("{}{:02}{:03}", self.part, self.state, self.county)
    }

    /// The part's name (47 CFR 11.31 (c)); None for all of the county.
    pub fn part_name(&self) -> Option<&'static str> {
        const PARTS: [&str; 9] = [
            "northwest",
            "north",
            "northeast",
            "west",
            "central",
            "east",
            "southwest",
            "south",
            "southeast",
        ];
        PARTS.get(usize::from(self.part).checked_sub(1)?).copied()
    }
}

/// When a message was sent: the day of the year and the time, UTC. The year
/// is not sent.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Issued {
    /// 1 to 366.
    pub day: u16,
    pub hour: u8,
    pub minute: u8,
}

impl Issued {
    /// The moment in Unix seconds, in whichever year puts it nearest `near`,
    /// the time it was heard; None when that is half a year off or more, as a
    /// day 366 is with no leap year near.
    pub fn unix(&self, near: i64) -> Option<i64> {
        let about = 1970 + near.div_euclid(31_556_952);
        (about - 1..=about + 1)
            .filter(|&y| self.day <= if leap(y) { 366 } else { 365 })
            .map(|y| {
                let days = days_before(y) + i64::from(self.day) - 1;
                (days * 24 + i64::from(self.hour)) * 3600 + i64::from(self.minute) * 60
            })
            .find(|t| (t - near).abs() < 183 * 86_400)
    }
}

fn leap(y: i64) -> bool {
    y % 4 == 0 && (y % 100 != 0 || y % 400 == 0)
}

/// Days from 1970 to the first of January of `y`.
fn days_before(y: i64) -> i64 {
    let past = |y: i64| 365 * y + y.div_euclid(4) - y.div_euclid(100) + y.div_euclid(400);
    past(y - 1) - past(1969)
}

/// A header, read.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Header {
    /// Who began it, one of [`event::originator`]'s.
    pub originator: String,
    /// What it is about; [`event::name`] has the words for those listed.
    pub event: String,
    pub places: Vec<Place>,
    /// How long the message holds from when it was sent, minutes.
    pub valid_min: u32,
    pub issued: Issued,
    /// The office or station that sent it, as `KILX/NWS`.
    pub sender: String,
}

/// What is left to read of a header.
struct Rest<'a>(&'a [u8]);

impl<'a> Rest<'a> {
    fn take(&mut self, n: usize) -> Option<&'a [u8]> {
        let (a, b) = self.0.split_at_checked(n)?;
        self.0 = b;
        Some(a)
    }

    fn mark(&mut self, c: u8) -> Option<()> {
        (self.take(1)? == [c]).then_some(())
    }

    fn number(&mut self, digits: usize) -> Option<u32> {
        self.take(digits)?.iter().try_fold(0, |n, c| {
            c.is_ascii_digit().then(|| n * 10 + u32::from(c - b'0'))
        })
    }

    fn letters(&mut self) -> Option<String> {
        let a = self.take(3)?;
        a.iter()
            .all(u8::is_ascii_uppercase)
            .then(|| a.iter().map(|&c| char::from(c)).collect())
    }
}

/// The header at the start of `text`, from its `ZCZC`, and how many bytes it
/// took; None when it is not one to the letter. What follows it is not
/// looked at.
pub fn read(text: &[u8]) -> Option<(Header, usize)> {
    let mut r = Rest(text);
    (r.take(4)? == b"ZCZC").then_some(())?;
    r.mark(b'-')?;
    let originator = r.letters()?;
    event::originator(&originator)?;
    r.mark(b'-')?;
    let event = r.letters()?;
    let mut places = Vec::new();
    loop {
        match r.take(1)? {
            b"-" if places.len() < MOST_PLACES => places.push(Place {
                part: r.number(1)? as u8,
                state: r.number(2)? as u8,
                county: r.number(3)? as u16,
            }),
            b"+" if !places.is_empty() => break,
            _ => return None,
        }
    }
    let (hours, minutes) = (r.number(2)?, r.number(2)?);
    let valid_min = hours * 60 + minutes;
    // Quarters up to an hour, halves past it.
    let step = if valid_min <= 60 { 15 } else { 30 };
    (minutes < 60 && valid_min > 0 && valid_min.is_multiple_of(step)).then_some(())?;
    r.mark(b'-')?;
    let issued = Issued {
        day: r.number(3)? as u16,
        hour: r.number(2)? as u8,
        minute: r.number(2)? as u8,
    };
    ((1..=366).contains(&issued.day) && issued.hour < 24 && issued.minute < 60).then_some(())?;
    r.mark(b'-')?;
    let long = r.0.iter().take(9).position(|&c| c == b'-')?;
    let sender = r.take(long)?;
    (long > 0
        && sender
            .iter()
            .all(|&c| matches!(c, b' '..=b'~') && c != b'+'))
    .then_some(())?;
    r.mark(b'-')?;
    let sender: String = sender.iter().map(|&c| char::from(c)).collect();
    Some((
        Header {
            originator,
            event,
            places,
            valid_min,
            issued,
            sender: sender.trim_end().to_string(),
        },
        text.len() - r.0.len(),
    ))
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The instruction's own example (NWSI 10-1712 A.3.1).
    const TORNADO: &str = "ZCZC-WXR-TOR-039173-039051-139069+0030-1591829-KCLE/NWS-";

    #[test]
    fn the_instructions_example_reads_as_it_explains_it() {
        let (h, n) = read(TORNADO.as_bytes()).unwrap();
        assert_eq!(n, TORNADO.len());
        assert_eq!((h.originator.as_str(), h.event.as_str()), ("WXR", "TOR"));
        assert_eq!(
            h.places.iter().map(Place::code).collect::<Vec<_>>(),
            ["039173", "039051", "139069"]
        );
        assert_eq!(h.places[2].part_name(), Some("northwest"));
        assert_eq!(h.places[0].part_name(), None);
        assert_eq!((h.valid_min, h.sender.as_str()), (30, "KCLE/NWS"));
        let i = h.issued;
        assert_eq!((i.day, i.hour, i.minute), (159, 18, 29));
    }

    #[test]
    fn what_follows_a_header_is_left() {
        let text = format!("{TORNADO}\u{1}x");
        assert_eq!(read(text.as_bytes()).unwrap().1, TORNADO.len());
    }

    #[test]
    fn a_short_sender_is_read_padded_or_not() {
        for sender in ["WTSP/TV", "WTSP/TV "] {
            let text = TORNADO.replace("KCLE/NWS", sender);
            assert_eq!(read(text.as_bytes()).unwrap().0.sender, "WTSP/TV");
        }
    }

    #[test]
    fn a_header_not_to_the_letter_is_refused() {
        for (from, to) in [
            ("ZCZC", "ZCZZ"),
            ("WXR", "WXX"),
            ("TOR", "T0R"),
            ("039051", "03905A"),
            ("+0030", "-0030"),
            ("+0030", "+0031"),
            ("+0030", "+0000"),
            ("+0030", "+0115"),
            ("+0030", "+0060"),
            ("1591829", "0001829"),
            ("1591829", "3671829"),
            ("1591829", "1592429"),
            ("1591829", "1591860"),
            ("NWS-", "NWS+"),
            ("KCLE/NWS-", "KCLE/NWS"),
            ("KCLE/NWS", ""),
            ("KCLE/NWS", "KCLEV/NWS"),
            ("-039173-039051-139069", ""),
        ] {
            let text = TORNADO.replacen(from, to, 1);
            assert_ne!(text, TORNADO);
            assert!(read(text.as_bytes()).is_none(), "{text}");
        }
        for n in 0..TORNADO.len() {
            assert!(read(&TORNADO.as_bytes()[..n]).is_none(), "cut at {n}");
        }
    }

    #[test]
    fn thirty_one_places_are_read_and_no_more() {
        let of = |n| {
            let places = "-017143".repeat(n);
            read(format!("ZCZC-WXR-SVA{places}+9930-0010000-KILX/NWS-").as_bytes())
        };
        assert_eq!(of(31).unwrap().0.places.len(), 31);
        assert_eq!(of(31).unwrap().0.valid_min, 99 * 60 + 30);
        assert!(of(32).is_none());
    }

    /// The year is the one the message was heard in, or across a new year
    /// the one before or after.
    #[test]
    fn the_year_is_the_nearest() {
        let at = |day, hour| Issued {
            day,
            hour,
            minute: 0,
        };
        // 2026-12-31 23:00 and 2027-01-01 01:00 UTC.
        let (eve, new) = (1_798_758_000, 1_798_765_200);
        assert_eq!(at(365, 23).unix(eve), Some(eve));
        assert_eq!(at(365, 23).unix(new), Some(eve));
        assert_eq!(at(1, 1).unix(eve), Some(new));
        // 2024-02-29 12:00, day 60; 2024-12-31, day 366 of a leap year.
        assert_eq!(at(60, 12).unix(1_709_208_000), Some(1_709_208_000));
        assert_eq!(at(366, 0).unix(1_735_603_200), Some(1_735_603_200));
        assert_eq!(at(366, 0).unix(1_798_758_000), None, "no leap year near");
    }
}
