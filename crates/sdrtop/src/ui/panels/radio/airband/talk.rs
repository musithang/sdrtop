// SPDX-License-Identifier: GPL-3.0-or-later
// Copyright (C) 2026 MusiThang <viktor.laszlo92@protonmail.com>

//! TALK: a lane per watched frequency against time, the oldest on the
//! left and now on the right; each over a bar as warm as it was strong, the
//! one on the air running to the arrow, a broadcast drawn as a loop. One
//! row names what is not watched: nothing is left off without a word.

use ratatui::{layout::Rect, style::Style, Frame};

use super::{broadcast, mhz, mmss, not_watched, readings, span_s, span_words, watched, TOP_DB};
use crate::engine::view::airband::Airband;
use crate::engine::view::airband::DeskLine;
use crate::palette::{magnitude_to_color_themed, ColorDepth};
use crate::ui::panel::Target;
use crate::ui::panel::{Panel, PanelChrome, Staleness};
use crate::ui::panels::radio::listen::hero::fit;
use crate::ui::panels::radio::listen::put;

pub struct AirTalkPanel;

/// The lane's name column, `TWR   119.400`, and its rule.
const NAME_W: u16 = 15;
/// The tail after the timeline: `◂ on air`, `0:24`, `quiet`.
const TAIL_W: u16 = 10;
/// The loop a broadcast lane is drawn as.
const LOOP_WORDS: &str = "~≋ a loop, always on: never followed ≋";

/// The group a role is drawn in: ground, tower, approach, information and
/// the rest, guard; a blank row between groups when there is room.
fn group(kind: &str) -> u8 {
    match kind.split('/').next().unwrap_or(kind) {
        "CLD" | "DEL" | "GND" | "RMP" => 0,
        "TWR" => 1,
        "DIR" | "APP" | "DEP" => 2,
        "GUARD" => 4,
        _ => 3,
    }
}

/// One row of lanes: a frequency, or every broadcast loop folded into one
/// when the rows run short.
#[derive(Clone, Debug, PartialEq)]
pub(crate) enum Lane {
    One(usize),
    Loops(Vec<usize>),
}

/// The lanes and their rows, given the rows they may take: the blank rows
/// between groups only where all fit, the broadcast loops folded into one
/// row where they do not. A lane past the last row is left off, and the
/// count of those is the second value.
pub(crate) fn rows(desk: &[DeskLine], room: u16) -> (Vec<(Lane, u16)>, usize) {
    let mut lanes: Vec<Lane> = (0..desk.len())
        .filter(|&i| watched(&desk[i]))
        .map(Lane::One)
        .collect();
    let first = |l: &Lane| match l {
        Lane::One(i) => *i,
        Lane::Loops(v) => v[0],
    };
    let gaps = lanes
        .windows(2)
        .filter(|w| group(&desk[first(&w[0])].kind) != group(&desk[first(&w[1])].kind))
        .count() as u16;
    let spaced = lanes.len() as u16 + gaps <= room;
    if lanes.len() as u16 > room {
        let loops: Vec<usize> = (0..desk.len())
            .filter(|&i| watched(&desk[i]) && broadcast(&desk[i]))
            .collect();
        if loops.len() > 1 {
            let at = lanes
                .iter()
                .position(|l| *l == Lane::One(loops[0]))
                .unwrap_or(0);
            lanes.retain(|l| !matches!(l, Lane::One(i) if loops.contains(i)));
            lanes.insert(at, Lane::Loops(loops));
        }
    }
    let mut out = Vec::new();
    let mut row = 0u16;
    let mut last = None;
    let total = lanes.len();
    for lane in lanes {
        let g = group(&desk[first(&lane)].kind);
        if spaced && last.is_some_and(|l| l != g) {
            row += 1;
        }
        if row >= room {
            break;
        }
        out.push((lane, row));
        row += 1;
        last = Some(g);
    }
    let left = total - out.len();
    (out, left)
}

/// The column, from the inner left edge, an instant `ago_s` back draws at
/// on a panel `inner_w` wide reaching `span_s` back.
#[cfg(test)]
pub(crate) fn column_of(inner_w: u16, ago_s: f64, span_s: f64) -> u16 {
    let tl_w = inner_w - NAME_W - TAIL_W;
    NAME_W + timeline_column(tl_w, ago_s, span_s).clamp(0, i64::from(tl_w) - 1) as u16
}

/// The timeline's column an instant `ago_s` back draws at, from its left
/// edge; off the left end below zero.
fn timeline_column(tl_w: u16, ago_s: f64, span_s: f64) -> i64 {
    let per = span_s / f64::from(tl_w);
    i64::from(tl_w) - 1 - (ago_s / per).floor() as i64
}

/// The first and last timeline columns an over covers, clipped to the
/// timeline; the first past the last when it is off the timeline.
fn over_columns(o: &crate::engine::view::airband::AirOver, tl_w: u16, span_s: f64) -> (i64, i64) {
    let from = timeline_column(tl_w, o.began_ago_s, span_s).max(0);
    let to = timeline_column(tl_w, o.ended_ago_s.unwrap_or(0.0), span_s).min(i64::from(tl_w) - 1);
    (from, to)
}

/// Where TALK draws what: the timeline's left edge and width, the lanes
/// and their rows, how many were left off, whether the axis is drawn, and
/// the note of what is not watched.
pub(crate) struct Geometry {
    tl_x: u16,
    tl_w: u16,
    placed: Vec<(Lane, u16)>,
    left: usize,
    axis: bool,
    note: Option<String>,
}

/// TALK's geometry in `area`, or `None` where it is too small for a lane
/// or nothing is watched.
fn geometry(area: Rect, r: &Airband, _span_s: f64) -> Option<Geometry> {
    if r.desk.is_empty() || area.width <= NAME_W + TAIL_W + 4 || area.height < 3 {
        return None;
    }
    let note = r.outside_window.clone().or_else(|| not_watched(&r.desk));
    // The axis gives way before a lane does.
    let mut room = area.height - 1 - u16::from(note.is_some());
    let mut axis = true;
    if rows(&r.desk, room).1 > 0 {
        room += 1;
        axis = false;
    }
    let (placed, left) = rows(&r.desk, room);
    Some(Geometry {
        tl_x: area.x + NAME_W,
        tl_w: area.width - NAME_W - TAIL_W,
        placed,
        left,
        axis,
        note,
    })
}

/// The time axis's labels: the span's quarters, `-2:00` to `-0:30`.
fn tick(ago_s: f64) -> String {
    format!("-{}", mmss(ago_s))
}

impl Panel for AirTalkPanel {
    fn name(&self) -> &'static str {
        "air_talk"
    }

    fn min_size(&self) -> (u16, u16) {
        (60, 6)
    }

    fn reads_spectrum(&self) -> bool {
        false
    }

    fn focus_key(&self) -> Option<char> {
        Some('t')
    }

    fn chrome(&self, state: &crate::ui::View<'_>) -> PanelChrome {
        PanelChrome::deck("_TALK")
            .stale_when(Staleness::NotStreaming)
            .suffix(format!(
                " · every frequency, the last {} · click an over to hear it again",
                span_words(span_s(state))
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
        let span = span_s(state);
        let g = geometry(area, &r, span)?;
        let (lane, _) = g.placed.iter().find(|(_, y)| area.y + y == row)?;
        let Lane::One(i) = *lane else {
            return None;
        };
        if column < g.tl_x {
            return (column >= area.x).then_some(Target::Lane(i));
        }
        if column >= g.tl_x + g.tl_w {
            return None;
        }
        let k = column - g.tl_x;
        let ident = r.airport.value().map_or("", |a| a.ident.as_str());
        r.overs
            .iter()
            .filter(|o| o.desk == ident && o.channel == i)
            .find(|o| {
                let (from, to) = over_columns(o, g.tl_w, span);
                (from..=to).contains(&i64::from(k))
            })
            .map(|o| Target::Over(o.id))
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
        let warn = Style::default().fg(theme.status_warn);
        let faint = Style::default().fg(theme.border_dim);
        let g = readings(state);
        let r = &g.readings;
        let buf = f.buffer_mut();
        let x = area.x + 1;
        if r.desk.is_empty() {
            let why = g
                .testimony
                .absent
                .as_deref()
                .or(r.airport.absent())
                .unwrap_or("no airport is watched");
            put(buf, area, x, area.y, why, value);
            return;
        }
        let span = span_s(state);
        let Some(Geometry {
            tl_x,
            tl_w,
            placed,
            left,
            axis,
            note,
        }) = geometry(area, r, span)
        else {
            return;
        };
        let axis_y = area.bottom() - 1;
        let ident = r.airport.value().map_or("", |a| a.ident.as_str());
        let playing = r.playback.value().map(|p| p.id);
        let depth = ColorDepth::detect();
        let gone = r.outside_window.is_some();
        for (lane, row) in &placed {
            let y = area.y + row;
            let i = match lane {
                Lane::One(i) => *i,
                Lane::Loops(all) => {
                    let names = all
                        .iter()
                        .map(|&i| mhz(r.desk[i].listed_mhz))
                        .collect::<Vec<_>>()
                        .join(" ");
                    let kind = fit(&r.desk[all[0]].kind, 5);
                    let words = format!("{kind:<6}{names}  ≋ loops, always on: never followed");
                    put(
                        buf,
                        area,
                        x,
                        y,
                        &fit(&words, usize::from(area.width - 2)),
                        dim,
                    );
                    continue;
                }
            };
            let l = &r.desk[i];
            let name_style = if gone {
                dim
            } else if super::own(l) {
                warn
            } else if l.listened {
                lead
            } else {
                value
            };
            put(
                buf,
                area,
                x,
                y,
                &format!("{:<6}{}", fit(&l.kind, 5), mhz(l.listed_mhz)),
                name_style,
            );
            put(buf, area, tl_x - 1, y, "│", faint);
            if broadcast(l) {
                let words: String = LOOP_WORDS
                    .chars()
                    .chain("~≋".chars().cycle())
                    .take(usize::from(tl_w))
                    .collect();
                put(buf, area, tl_x, y, &words, dim);
                continue;
            }
            for k in (0..tl_w).step_by(4) {
                put(buf, area, tl_x + k, y, "·", faint);
            }
            for o in r.overs.iter().filter(|o| o.desk == ident && o.channel == i) {
                let (from, to) = over_columns(o, tl_w, span);
                if to < 0 || from > to {
                    continue;
                }
                let on = Some(o.id) == playing;
                let style = if gone {
                    dim
                } else if on {
                    lead
                } else {
                    Style::default().fg(magnitude_to_color_themed(
                        o.peak_db as f32,
                        0.0,
                        TOP_DB as f32,
                        depth,
                        theme,
                    ))
                };
                for k in from..=to {
                    let glyph = if on && k == from { "▶" } else { "█" };
                    put(buf, area, tl_x + k as u16, y, glyph, style);
                }
            }
            let tail = tl_x + tl_w;
            if l.open {
                put(
                    buf,
                    area,
                    tail,
                    y,
                    "◂ on air",
                    if gone { dim } else { lead },
                );
            } else {
                let words = l
                    .last_heard_s
                    .value()
                    .map_or("quiet".to_string(), |s| mmss(*s));
                put(
                    buf,
                    area,
                    tail + 2,
                    y,
                    &words,
                    if gone { dim } else { label },
                );
            }
        }
        // What is left off, and what is not watched, on the one row: a lane
        // left off without a word reads as quiet.
        let ny = placed.last().map_or(area.y, |(_, row)| area.y + row + 1);
        let more = (left > 0).then(|| format!("▾ {left} more lanes need a taller window"));
        let words = match (more, note) {
            (Some(m), Some(n)) => Some(format!("{m} · {n}")),
            (m, n) => m.or(n),
        };
        if let Some(words) = words {
            let style = if gone { warn } else { dim };
            let ny = ny.min(area.bottom() - 1 - u16::from(axis));
            put(
                buf,
                area,
                x,
                ny,
                &fit(&words, usize::from(area.width - 2)),
                style,
            );
        }
        if !axis {
            return;
        }
        // The axis: the span's quarters, now at the right.
        put(buf, area, tl_x - 1, axis_y, "└", faint);
        put(
            buf,
            area,
            tl_x,
            axis_y,
            &"─".repeat(usize::from(tl_w)),
            faint,
        );
        for q in 0..4u16 {
            let ago = span * f64::from(4 - q) / 4.0;
            put(buf, area, tl_x + tl_w * q / 4, axis_y, &tick(ago), label);
        }
        put(buf, area, tl_x + tl_w - 3, axis_y, "now", label);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::ui::fixture::draw_view;
    use crate::ui::panels::radio::airband::sample::*;
    use crate::ui::View;

    fn row<'a>(l: &'a [String], has: &str) -> &'a str {
        l.iter()
            .find(|r| r.contains(has))
            .unwrap_or_else(|| panic!("no row with {has}:\n{}", l.join("\n")))
    }

    fn lines(m: &crate::state::SdrMetrics, w: u16, h: u16) -> Vec<String> {
        draw_view(AirTalkPanel, w, h, &View::new(m, &ui(191, 41)))
    }

    #[test]
    fn a_lane_per_watched_frequency() {
        let l = lines(&tuned(), 139, 17);
        assert!(
            l[0].contains("TALK╶ · every frequency, the last 2 min"),
            "{}",
            l[0]
        );
        for lane in [
            "CLD   122.125│",
            "GND   121.600│",
            "TWR   119.400│",
            "GUARD 121.500│",
        ] {
            row(&l, lane);
        }
        assert!(!l.iter().any(|r| r.contains("RMP   131.625│")));
    }

    #[test]
    fn talk_names_what_is_not_watched_in_one_row() {
        let l = lines(&tuned(), 139, 17);
        assert!(row(&l, "not watched, ")
            .contains("outside the radio's window: RMP 131.625, APP 134.675"));
    }

    #[test]
    fn the_atis_lane_is_drawn_as_a_loop() {
        let l = lines(&tuned(), 139, 17);
        assert!(row(&l, "ATIS  121.730│").contains("a loop, always on: never followed"));
    }

    #[test]
    fn the_live_over_runs_to_the_arrow() {
        let l = lines(&tuned(), 139, 17);
        let twr = row(&l, "TWR   119.400│");
        assert!(twr.contains("█◂ on air"), "{twr}");
        assert!(row(&l, "GUARD 121.500│").contains("quiet"));
        assert!(row(&l, "CLD   122.125│").contains("1:01"));
    }

    #[test]
    fn the_axis_runs_to_now() {
        let l = lines(&tuned(), 139, 17);
        let axis = row(&l, "└-2:00");
        assert!(
            axis.contains("-1:00") && axis.trim_end().ends_with("now          │"),
            "{axis}"
        );
    }

    #[test]
    fn the_over_playing_is_marked() {
        let l = lines(&replaying(), 139, 17);
        assert!(row(&l, "GND   121.600│").contains('▶'));
    }

    #[test]
    fn a_short_panel_drops_the_group_gaps_first() {
        let l = lines(&tuned(), 100, 10);
        row(&l, "GUARD 121.500│");
        row(&l, "not watched, ");
        row(&l, "└-2:00");
    }

    #[test]
    fn any_size_draws_without_a_panic() {
        let m = tuned();
        for (w, h) in [(1, 1), (10, 3), (60, 6), (250, 30)] {
            draw_view(AirTalkPanel, w, h, &View::new(&m, &ui(191, 41)));
        }
    }
}
