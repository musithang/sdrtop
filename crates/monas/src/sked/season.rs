// SPDX-License-Identifier: GPL-3.0-or-later
// Copyright (C) 2026 MusiThang <viktor.laszlo92@protonmail.com>

//! The broadcasting seasons a shortwave schedule is written for.

use std::fmt;
use std::time::{SystemTime, UNIX_EPOCH};

use crate::export::provenance::civil_from_days;

/// A schedule season: A is summer, B is winter, named by the year it starts.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Season {
    pub summer: bool,
    pub year: u16,
}

impl Season {
    /// `A26`, `B26` to a season; None for anything else.
    pub fn parse(s: &str) -> Option<Season> {
        let summer = match s.as_bytes().first()? {
            b'A' => true,
            b'B' => false,
            _ => return None,
        };
        let digits = s.get(1..)?;
        if digits.len() != 2 || !digits.bytes().all(|b| b.is_ascii_digit()) {
            return None;
        }
        Some(Season {
            summer,
            year: 2000 + digits.parse::<u16>().ok()?,
        })
    }

    /// `winter 2026/27`, `summer 2026`.
    pub fn words(&self) -> String {
        if self.summer {
            format!("summer {}", self.year)
        } else {
            format!("winter {}/{:02}", self.year, (self.year + 1) % 100)
        }
    }
}

impl fmt::Display for Season {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let letter = if self.summer { 'A' } else { 'B' };
        write!(f, "{letter}{:02}", self.year % 100)
    }
}

/// The season in force at `at`.
///
/// Summer runs from the last Sunday of March to the last Sunday of October,
/// winter the rest, as the schedules change with the clocks; the change is
/// taken at 01:00 UTC, when Europe's clocks move.
pub fn season_at(at: SystemTime) -> Season {
    let secs = at
        .duration_since(UNIX_EPOCH)
        .map_or(0, |d| d.as_secs() as i64);
    let (year, _, _) = civil_from_days(secs.div_euclid(DAY));
    let summer_from = change(year, 3);
    let winter_from = change(year, 10);
    let year16 = |y: i64| y.clamp(0, i64::from(u16::MAX)) as u16;
    if secs < summer_from {
        Season {
            summer: false,
            year: year16(year - 1),
        }
    } else if secs < winter_from {
        Season {
            summer: true,
            year: year16(year),
        }
    } else {
        Season {
            summer: false,
            year: year16(year),
        }
    }
}

const DAY: i64 = 86_400;

/// 01:00 UTC on the last Sunday of `month` in `year`, as Unix seconds.
fn change(year: i64, month: u32) -> i64 {
    // The last day of March and of October is the 31st.
    let last = days_from_civil(year, month, 31);
    // 1970-01-01 was a Thursday: Sunday is 3 days on from it, modulo 7.
    let back = (last - 3).rem_euclid(7);
    (last - back) * DAY + 3600
}

/// `(year, month, day)` to days since 1970-01-01.
fn days_from_civil(y: i64, m: u32, d: u32) -> i64 {
    let (y, m) = if m <= 2 { (y - 1, m + 9) } else { (y, m - 3) };
    let era = y.div_euclid(400);
    let yoe = y.rem_euclid(400);
    let doy = (153 * i64::from(m) + 2) / 5 + i64::from(d) - 1;
    let doe = yoe * 365 + yoe / 4 - yoe / 100 + doy;
    era * 146_097 + doe - 719_468
}

/// `y-m-d h:00` UTC.
#[cfg(test)]
pub(crate) fn utc(y: i64, m: u32, d: u32, h: u64) -> SystemTime {
    let days = days_from_civil(y, m, d);
    UNIX_EPOCH + std::time::Duration::from_secs(days as u64 * DAY as u64 + h * 3600)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_seasons_turn_on_the_last_sundays() {
        let b26 = Season {
            summer: false,
            year: 2026,
        };
        let a27 = Season {
            summer: true,
            year: 2027,
        };
        assert_eq!(season_at(utc(2026, 10, 25, 2)), b26);
        assert_eq!(
            season_at(utc(2026, 10, 24, 12)),
            Season {
                summer: true,
                year: 2026
            }
        );
        assert_eq!(season_at(utc(2026, 12, 9, 19)), b26);
        assert_eq!(season_at(utc(2027, 1, 15, 0)), b26);
        assert_eq!(season_at(utc(2027, 3, 27, 23)), b26);
        assert_eq!(season_at(utc(2027, 3, 28, 2)), a27);
        assert_eq!(
            season_at(utc(2026, 2, 1, 0)),
            Season {
                summer: false,
                year: 2025
            }
        );
    }

    #[test]
    fn a_season_reads_and_writes_as_eibi_names_it() {
        let b26 = Season::parse("B26").unwrap();
        assert_eq!(
            b26,
            Season {
                summer: false,
                year: 2026
            }
        );
        assert_eq!(b26.to_string(), "B26");
        assert_eq!(b26.words(), "winter 2026/27");
        assert_eq!(Season::parse("A27").unwrap().words(), "summer 2027");
        assert_eq!(Season::parse("C26"), None);
        assert_eq!(Season::parse("B2"), None);
    }
}
