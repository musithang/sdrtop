// SPDX-License-Identifier: GPL-3.0-or-later
// Copyright (C) 2026 MusiThang <viktor.laszlo92@protonmail.com>

//! CLOCK: the time in UTC, as the schedule and the stations keep it, in
//! three-row digits; the local time and date beside it; day or night where
//! the listener is; how long to the top of the hour, when the stations say
//! who they are; and the schedule's season.

use ratatui::{
    layout::Rect,
    style::{Modifier, Style},
    Frame,
};

use super::{readings, CLOCK_FROM};
use crate::ui::panel::{Panel, PanelChrome, Staleness};
use crate::ui::panels::radio::listen::put;
use crate::ui::widgets::bigdigits;

/// The columns CLOCK takes beside NOW.
const WIDTH: u16 = 40;
const WEEKDAYS: [&str; 7] = ["Mon", "Tue", "Wed", "Thu", "Fri", "Sat", "Sun"];
const MONTHS: [&str; 12] = [
    "Jan", "Feb", "Mar", "Apr", "May", "Jun", "Jul", "Aug", "Sep", "Oct", "Nov", "Dec",
];

/// `HH:MM` of `unix_s`.
fn hh_mm(unix_s: i64) -> String {
    let of_day = unix_s.rem_euclid(86_400);
    format!("{:02}:{:02}", of_day / 3600, of_day % 3600 / 60)
}

pub struct SwClockPanel;

/// The proleptic Gregorian date of `unix_s` seconds since 1970: year,
/// month, day, and the weekday from Monday as 0.
pub(crate) fn civil(unix_s: i64) -> (i64, u32, u32, u32) {
    let days = unix_s.div_euclid(86_400);
    let weekday = (days + 3).rem_euclid(7) as u32;
    let z = days + 719_468;
    let era = z.div_euclid(146_097);
    let doe = z - era * 146_097;
    let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let d = (doy - (153 * mp + 2) / 5 + 1) as u32;
    let m = if mp < 10 { mp + 3 } else { mp - 9 } as u32;
    let y = yoe + era * 400 + i64::from(m <= 2);
    (y, m, d, weekday)
}

impl Panel for SwClockPanel {
    fn name(&self) -> &'static str {
        "sw_clock"
    }

    fn min_size(&self) -> (u16, u16) {
        (WIDTH, 9)
    }

    fn reads_spectrum(&self) -> bool {
        false
    }

    fn supports_acquisition(&self, _acquisition: crate::hardware::AcquisitionKind) -> bool {
        true
    }

    fn beside_width(&self, screen: u16) -> Option<u16> {
        Some(if screen >= CLOCK_FROM { WIDTH } else { 0 })
    }

    fn chrome(&self, _state: &crate::ui::View<'_>) -> PanelChrome {
        PanelChrome::deck("CLOCK").stale_when(Staleness::Never)
    }

    fn render(
        &self,
        f: &mut Frame,
        area: Rect,
        state: &crate::ui::View<'_>,
        theme: &crate::Theme,
        _focused: bool,
    ) {
        let label = Style::default().fg(theme.label);
        let value = Style::default().fg(theme.value);
        let lead = Style::default()
            .fg(theme.value_hi)
            .add_modifier(Modifier::BOLD);
        let warn = Style::default().fg(theme.status_warn);
        let c = readings(state).readings.clock;
        let buf = f.buffer_mut();
        let (x, y) = (area.x + 1, area.y);
        let utc = c.utc_unix_s as i64;
        // The UTC time in the three-row digits.
        let mut gx = x;
        for ch in hh_mm(utc).chars() {
            for (i, line) in bigdigits::glyph(ch).iter().enumerate() {
                put(buf, area, gx, y + i as u16, line, lead);
            }
            gx += bigdigits::GLYPH_W as u16 + 1;
        }
        put(buf, area, gx, y + 2, "UTC", label);
        let rx = gx + 4;
        match c.local_offset_s.value() {
            Some(&off) => {
                let local = utc + i64::from(off);
                let (_, month, day, weekday) = civil(local);
                let nx = put(buf, area, rx, y, &hh_mm(local), value);
                put(buf, area, nx, y, " here", label);
                let date = format!(
                    "{} {day} {}",
                    WEEKDAYS[weekday as usize],
                    MONTHS[month as usize - 1]
                );
                put(buf, area, rx, y + 1, &date, value);
            }
            None => {
                put(buf, area, rx, y, "no local time", label);
            }
        }
        let light = match c.sun_alt_deg.value() {
            Some(&alt) if alt > 0.0 => format!("day here, the sun {alt:.0}° up"),
            Some(&alt) if alt > -6.0 => format!("twilight here, the sun {:.0}° under", -alt),
            Some(&alt) => format!("night here, the sun {:.0}° under", -alt),
            None => "day or night: set your position".to_string(),
        };
        put(buf, area, x, y + 3, &light, value);
        let to_hour = if c.to_hour_s >= 60 {
            format!("{} min", c.to_hour_s / 60)
        } else {
            format!("{} s", c.to_hour_s)
        };
        put(
            buf,
            area,
            x,
            y + 4,
            &format!("the top of the hour in {to_hour}:"),
            label,
        );
        put(buf, area, x, y + 5, "the stations say who they are", label);
        if c.in_season {
            put(
                buf,
                area,
                x,
                y + 6,
                &format!("EiBi {} · {}", c.season, c.season_words),
                label,
            );
        } else {
            put(
                buf,
                area,
                x,
                y + 6,
                &format!("EiBi {} is out of season: it is {}", c.season, c.now_season),
                warn,
            );
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::ui::fixture::draw_view;
    use crate::ui::panels::radio::shortwave::sample::{nowhere, tuned, ui, CLOCK};
    use crate::ui::View;

    fn text(m: &crate::state::SdrMetrics) -> String {
        draw_view(SwClockPanel, 40, 9, &View::new(m, &ui(191, 41))).join("\n")
    }

    #[test]
    fn utc_large_local_beside() {
        let t = text(&tuned());
        assert!(t.contains("█▀█"), "the digits: {t}");
        assert!(t.contains("UTC"), "{t}");
        assert!(t.contains(" here"), "{t}");
        assert!(t.contains("Wed 9 Dec"), "{t}");
        assert!(t.contains("night here, the sun"), "{t}");
        assert!(t.contains("the top of the hour in 50 min"), "{t}");
        assert!(t.contains("the stations say who they are"), "{t}");
        assert!(t.contains("EiBi B26 · winter 2026/27"), "{t}");
    }

    #[test]
    fn no_place_no_day_or_night() {
        let t = text(&nowhere());
        assert!(!t.contains("night here"), "{t}");
        assert!(t.contains("day or night: set your position"), "{t}");
    }

    #[test]
    fn out_of_season_says_so() {
        let m = tuned();
        // 1 May 2027, noon: summer, A27.
        CLOCK.with(|c| c.set(Some(1_809_172_800_000)));
        let t = text(&m);
        assert!(t.contains("B26 is out of season: it is A27"), "{t}");
    }

    #[test]
    fn a_date_is_the_calendars() {
        assert_eq!(civil(0), (1970, 1, 1, 3));
        assert_eq!(civil(1_809_172_800), (2027, 5, 1, 5));
    }
}
