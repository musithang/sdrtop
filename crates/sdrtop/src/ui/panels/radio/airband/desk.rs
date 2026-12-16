// SPDX-License-Identifier: GPL-3.0-or-later
// Copyright (C) 2026 MusiThang <viktor.laszlo92@protonmail.com>

//! DESK: the airports near the station, nearest first, and a tile per
//! frequency of the one watched, its lamp lit while it talks and a while
//! after, a loop for a broadcast, a dot for one the radio cannot hear.

use ratatui::{
    layout::Rect,
    style::{Modifier, Style},
    Frame,
};

use super::{broadcast, mhz, readings, watched, LIT_S};
use crate::engine::view::airband::{Airband, DeskLine};
use crate::engine::view::Reading;
use crate::ui::panel::Target;
use crate::ui::panel::{Panel, PanelChrome, Staleness};
use crate::ui::panels::radio::listen::put;

pub struct AirDeskPanel;

/// A tile's width with room, and without.
const WIDE_TILE: u16 = 16;
const NARROW_TILE: u16 = 9;

/// The airport chips' columns and words, nearest first, as many as fit
/// before the watched airport's name.
fn chips(area: Rect, r: &Airband) -> Vec<(u16, String)> {
    let name = r
        .airport
        .value()
        .map_or(0, |a| a.name.chars().count() as u16);
    let name_x = area.right().saturating_sub(name + 2);
    let Some(near) = r.airports.value() else {
        return Vec::new();
    };
    let mut out = Vec::new();
    let mut ax = area.x + 1 + 3;
    for a in near {
        let chip = format!("{} {:.0} km", a.ident, a.km);
        let w = chip.chars().count() as u16;
        if ax + w + 3 > name_x {
            break;
        }
        out.push((ax, chip));
        ax += w + 3;
    }
    out
}

/// The tiles' width and how many fit.
fn tiles(area: Rect, n: usize) -> (u16, usize) {
    let n16 = n as u16;
    let room = area.width.saturating_sub(1);
    let tile = if room >= WIDE_TILE * n16 {
        WIDE_TILE
    } else {
        NARROW_TILE
    };
    (tile, usize::from(room / tile).min(n))
}

/// The desk's frequencies the tiles show, by index, in the slots that fit:
/// in the desk's order, the listener's own taking the last slot when it
/// would not fit, since it is the one asked for.
fn shown(desk: &[DeskLine], fits: usize) -> Vec<usize> {
    let mut out: Vec<usize> = (0..desk.len().min(fits)).collect();
    if let Some(own) = desk.iter().position(super::own) {
        if own >= fits && fits > 0 {
            out[fits - 1] = own;
        }
    }
    out
}

/// A frequency's lamp: talking now or lately, quiet, a broadcast loop, or
/// out of hearing.
pub(crate) fn lamp(l: &DeskLine) -> char {
    if broadcast(l) {
        '≋'
    } else if !watched(l) {
        '·'
    } else if l.open || l.last_heard_s.value().is_some_and(|s| *s <= LIT_S) {
        '●'
    } else {
        '○'
    }
}

impl Panel for AirDeskPanel {
    fn name(&self) -> &'static str {
        "air_desk"
    }

    fn min_size(&self) -> (u16, u16) {
        (60, 5)
    }

    fn reads_spectrum(&self) -> bool {
        false
    }

    fn focus_key(&self) -> Option<char> {
        Some('d')
    }

    fn preferred_height(&self, _width: u16, _state: &crate::ui::View<'_>) -> u16 {
        5
    }

    fn chrome(&self, state: &crate::ui::View<'_>) -> PanelChrome {
        let r = readings(state).readings;
        PanelChrome::deck("_DESK")
            .stale_when(Staleness::NotStreaming)
            .suffix(format!(
                " · {}frequencies from OurAirports, {}",
                r.airports_within.map_or_else(String::new, |n| format!(
                    "{n} airports within {:.0} km, towers first · ",
                    r.reach_km
                )),
                r.source.fetched
            ))
    }

    fn takes_mouse(&self) -> bool {
        true
    }

    fn hit(
        &self,
        area: Rect,
        _bond: crate::ui::panel::Bond,
        column: u16,
        row: u16,
        state: &crate::ui::View<'_>,
        _focused: bool,
    ) -> Option<Target> {
        let r = readings(state).readings;
        if row == area.y {
            let near = r.airports.value()?;
            let i = chips(area, &r)
                .iter()
                .position(|(cx, c)| (*cx..cx + c.chars().count() as u16).contains(&column))?;
            return super::airport_ident(&near[i].ident).map(Target::Airport);
        }
        if row != area.y + 1 && row != area.y + 2 {
            return None;
        }
        let (tile, fits) = tiles(area, r.desk.len());
        let slot = usize::from(column.checked_sub(area.x + 1)? / tile);
        let i = *shown(&r.desk, fits).get(slot)?;
        watched(&r.desk[i]).then_some(Target::Lane(i))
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
        let lead = Style::default().fg(theme.value_hi);
        let dim = Style::default().fg(theme.stale);
        let ok = Style::default().fg(theme.status_ok);
        let warn = Style::default().fg(theme.status_warn);
        let g = readings(state);
        let r = &g.readings;
        let buf = f.buffer_mut();
        let (x, y) = (area.x + 1, area.y);
        // The airports near, nearest first, the watched one lit; its whole
        // name at the right.
        let name = r
            .airport
            .value()
            .map(|a| a.name.clone())
            .unwrap_or_default();
        let name_x = area.right().saturating_sub(name.chars().count() as u16 + 2);
        match &r.airports {
            Reading::Value(near) => {
                put(buf, area, x, y, "◂  ", label);
                let chips = chips(area, r);
                for (i, &(cx, ref chip)) in chips.iter().enumerate() {
                    let style = if near[i].watched {
                        lead.add_modifier(Modifier::REVERSED | Modifier::BOLD)
                    } else {
                        value
                    };
                    put(buf, area, cx, y, chip, style);
                }
                let end = chips
                    .last()
                    .map_or(x + 3, |(cx, c)| cx + c.chars().count() as u16 + 3);
                put(buf, area, end.saturating_sub(1), y, "▸", label);
            }
            Reading::Absent(why) => {
                put(buf, area, x, y, why, dim);
            }
        }
        if name_x > x {
            put(buf, area, name_x, y, &name, value);
        }
        if r.desk.is_empty() {
            let why = r.airport.absent().unwrap_or("no airport is watched");
            put(buf, area, x, y + 1, why, dim);
            return;
        }
        // A tile per frequency: its role and lamp, then its MHz.
        let (tile, fits) = tiles(area, r.desk.len());
        let listened = |l: &DeskLine| l.listened;
        for (slot, &i) in shown(&r.desk, fits).iter().enumerate() {
            let l = &r.desk[i];
            let tx = x + slot as u16 * tile;
            let glass = if listened(l) {
                Style::default().bg(theme.passband())
            } else {
                Style::default()
            };
            let lamp = lamp(l);
            let kind_style = match lamp {
                '·' | '≋' => dim,
                _ if super::own(l) => warn.add_modifier(Modifier::ITALIC),
                _ if listened(l) => lead.add_modifier(Modifier::BOLD),
                _ => value,
            };
            let room = usize::from(tile - 4);
            let kind: String = if super::own(l) && l.kind.chars().count() > room {
                "OWN".to_string()
            } else {
                l.kind.chars().take(room).collect()
            };
            put(buf, area, tx, y + 1, &kind, kind_style.patch(glass));
            let lamp_style = match lamp {
                '●' => ok,
                '○' => value,
                '≋' => label,
                _ => dim,
            };
            put(
                buf,
                area,
                tx + tile - 4,
                y + 1,
                &lamp.to_string(),
                lamp_style.patch(glass),
            );
            let mhz_style = if watched(l) { value } else { dim };
            put(
                buf,
                area,
                tx,
                y + 2,
                &mhz(l.listed_mhz),
                mhz_style.patch(glass),
            );
        }
        if fits < r.desk.len() {
            let more = format!("+{}", r.desk.len() - fits);
            put(
                buf,
                area,
                area.right().saturating_sub(more.len() as u16 + 1),
                y + 1,
                &more,
                label,
            );
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::ui::fixture::draw_view;
    use crate::ui::panels::radio::airband::sample::*;
    use crate::ui::View;

    fn lines(m: &crate::state::SdrMetrics, w: u16) -> Vec<String> {
        draw_view(AirDeskPanel, w, 5, &View::new(m, &ui(w, 41)))
    }

    /// The lamp of the tile whose name is `kind`, the first such.
    fn lamp(l: &[String], kind: &str) -> char {
        let at = l[2]
            .find(&format!(" {kind} "))
            .unwrap_or_else(|| panic!("{kind}: {}", l[2]));
        l[2][at..]
            .chars()
            .skip(1)
            .find(|c| "●○·≋".contains(*c))
            .unwrap()
    }

    #[test]
    fn the_nearest_airports_and_the_source() {
        let m = tuned();
        let l = lines(&m, 191);
        let within = readings(&View::new(&m, &ui(191, 41)))
            .readings
            .airports_within
            .unwrap();
        let title = format!(
            "DESK╶ · {within} airports within 250 km, towers first · frequencies from OurAirports, "
        );
        assert!(l[0].contains(&title), "{}", l[0]);
        assert!(l[1].contains("LOWW 19 km"), "{}", l[1]);
        assert!(l[1].contains("Vienna International Airport"), "{}", l[1]);
        assert!(
            l[3].contains("122.125") && l[3].contains("121.500"),
            "{}",
            l[3]
        );
    }

    #[test]
    fn the_desk_lights_who_talks_and_dims_the_window_outside() {
        let l = lines(&tuned(), 191);
        assert_eq!(lamp(&l, "TWR"), '●');
        assert_eq!(lamp(&l, "CLD"), '○');
        assert_eq!(lamp(&l, "RMP"), '·');
        assert_eq!(lamp(&l, "INFO"), '·');
        assert_eq!(lamp(&l, "ATIS"), '≋');
        assert_eq!(lamp(&l, "GUARD"), '○');
    }

    #[test]
    fn at_100_columns_the_tiles_narrow() {
        let l = lines(&tuned(), 100);
        assert!(l[2].contains("GUARD"), "{}", l[2]);
        assert!(l[3].contains("121.500"), "{}", l[3]);
    }

    #[test]
    fn no_position_says_where_to_set_it() {
        let l = lines(&nowhere(), 191);
        assert!(
            l[0].contains("DESK╶ · frequencies from OurAirports, "),
            "{}",
            l[0]
        );
        assert!(l[1].contains("set it under Options, Station"), "{}", l[1]);
        assert!(l[2].contains("TWR"), "{}", l[2]);
    }

    #[test]
    fn any_size_draws_without_a_panic() {
        let m = tuned();
        for (w, h) in [(1, 1), (10, 3), (60, 5), (250, 5)] {
            draw_view(AirDeskPanel, w, h, &View::new(&m, &ui(w, 41)));
        }
    }

    #[test]
    fn an_own_frequency_has_a_tile_of_its_own() {
        let l = lines(&with_own(), 191);
        assert!(l[2].contains("CUSTOM"), "{}", l[2]);
        assert!(l[3].contains("122.975"), "{}", l[3]);
        let narrow = lines(&with_own(), 100);
        assert!(narrow[2].contains("OWN"), "{}", narrow[2]);
    }
}
