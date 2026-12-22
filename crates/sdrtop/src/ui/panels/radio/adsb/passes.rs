// SPDX-License-Identifier: GPL-3.0-or-later
// Copyright (C) 2026 MusiThang <viktor.laszlo92@protonmail.com>

//! PASSES: a lane an aircraft, five minutes back to ten ahead, `now` a third
//! of the way along. The bar in each column is how high it stood in your
//! sky then, on the SKY's own scale ([`super::lift`]), so a pass reads as a
//! hill: up as it comes, down as it goes.
//!
//! **Heard and forecast are told apart everywhere.** Left of `now` the bars
//! are positions resolved, each at the height it said then, bright; right
//! of `now` they are the straight course from the newest one, dim, and the
//! foot of the panel says they hold only if it holds its course. The column
//! of the closest point is lit. An aircraft with no forecast says why in its
//! lane, in the engine's words.
//!
//! **Ordered by when each comes closest**, as the engine orders them: the
//! next first, then those that have passed, then the rest. At the right,
//! when, how close, and where to look then.

use ratatui::{
    buffer::Buffer,
    layout::Rect,
    style::{Modifier, Style},
    Frame,
};

use super::{centred, km, lift, put, Course};
use crate::engine::view::adsb::{Plane, FORECAST, NO_STATION};
use crate::geo::sphere;
use crate::ui::panel::{Panel, PanelChrome, Staleness};

pub struct AdsbPassesPanel;

/// The lane's reach back and ahead, seconds.
const BACK_S: f64 = 300.0;
const AHEAD_S: f64 = 600.0;

/// An eighth to eight eighths of a cell, filled from the bottom.
const BARS: [char; 8] = ['▁', '▂', '▃', '▄', '▅', '▆', '▇', '█'];

/// The name column, its marker included.
const NAME_W: u16 = 11;

/// The right-hand columns: `0:51  2.6 km  SE 77°`.
const WHEN_W: u16 = 27;

impl Panel for AdsbPassesPanel {
    fn name(&self) -> &'static str {
        "adsb_passes"
    }

    fn reads_spectrum(&self) -> bool {
        false
    }

    fn min_size(&self) -> (u16, u16) {
        (60, 6)
    }

    fn chrome(&self, _state: &crate::ui::View<'_>) -> PanelChrome {
        PanelChrome::new("Passes")
            .stale_when(Staleness::NotStreaming)
            .suffix(" who comes closest to you, and when")
    }

    fn takes_mouse(&self) -> bool {
        true
    }

    fn hit(
        &self,
        inner: Rect,
        _bond: crate::ui::panel::Bond,
        _column: u16,
        row: u16,
        state: &crate::ui::View<'_>,
        _focused: bool,
    ) -> Option<crate::ui::panel::Target> {
        let planes = super::aircraft(state).readings.aircraft;
        let i = usize::from(row.checked_sub(inner.y + 1)?);
        (i < shown(inner, planes.len()))
            .then(|| crate::ui::panel::Target::Aircraft(planes[i].address()))
    }

    fn render(
        &self,
        f: &mut Frame,
        inner: Rect,
        state: &crate::ui::View<'_>,
        theme: &crate::Theme,
        _focused: bool,
    ) {
        let buf = f.buffer_mut();
        let quiet = Style::default().fg(theme.label);
        let planes = super::aircraft(state).readings.aircraft;
        if planes.is_empty() {
            match super::not_listening(state) {
                Some(why) => centred(buf, inner, &[&why], quiet),
                None => quiet_account(buf, inner, state, theme),
            }
            return;
        }
        if inner.height < 3 || inner.width < NAME_W + WHEN_W + 20 {
            return;
        }
        let home = state.home.position();
        let lane = Lane {
            x: inner.x + NAME_W,
            width: inner.width - NAME_W - WHEN_W - 2,
        };
        let when_x = lane.x + lane.width + 2;
        let chosen = super::chosen(state, &planes).map(|p| p.icao.clone());

        // The ruler: the lane's minutes, then the columns' names.
        let ruler = Style::default().fg(theme.border_dim);
        let y = inner.y;
        put(buf, inner, lane.x, y, "-5 min", ruler);
        let now = lane.x + lane.now();
        put(
            buf,
            inner,
            now.saturating_sub(1),
            y,
            "now",
            Style::default()
                .fg(theme.value)
                .add_modifier(Modifier::BOLD),
        );
        let five = lane.x + lane.col(300.0);
        if five > now + 5 {
            put(buf, inner, five.saturating_sub(2), y, "+5 min", ruler);
        }
        put(buf, inner, lane.x + lane.width - 7, y, "+10 min", ruler);
        put(buf, inner, when_x, y, "closest", ruler);
        put(buf, inner, when_x + WHEN_W - 5, y, "look", ruler);

        let shown = shown(inner, planes.len());
        let more = planes.len() - shown;
        for (i, p) in planes.iter().take(shown).enumerate() {
            let y = inner.y + 1 + i as u16;
            let is_chosen = chosen.as_deref() == Some(p.icao.as_str());
            let name_style = if is_chosen {
                Style::default()
                    .fg(theme.value_hi)
                    .add_modifier(Modifier::BOLD)
            } else {
                Style::default().fg(theme.value)
            };
            let name: String = p.name().chars().take(usize::from(NAME_W) - 2).collect();
            put(
                buf,
                inner,
                inner.x,
                y,
                if is_chosen { "›" } else { " " },
                name_style,
            );
            put(buf, inner, inner.x + 1, y, &name, name_style);
            let heard = if is_chosen {
                Style::default().fg(theme.value_hi)
            } else {
                Style::default().fg(theme.border_accent)
            };
            let styles = Styles {
                heard,
                ahead: Style::default().fg(theme.map_grid),
                closest: Style::default().fg(theme.value_hi),
                now: Style::default().fg(theme.value),
                quiet,
            };
            if home.is_none() && i == 0 {
                // Said once, across the lanes and the times: every lane
                // would say the same.
                let room = inner.right().saturating_sub(lane.x);
                put(
                    buf,
                    inner,
                    lane.x,
                    y,
                    &fit(&format!("{NO_STATION}."), room),
                    quiet,
                );
            }
            lane.draw(buf, inner, y, home, p, &styles);
            when(buf, inner, when_x, y, p, is_chosen, theme);
        }
        if more > 0 {
            let y = inner.y + 1 + shown as u16;
            put(
                buf,
                inner,
                inner.x + 1,
                y,
                &format!("+{} more, further down the order", more),
                quiet,
            );
        }

        // What the bars are, and that the dim ones are a forecast.
        let y = inner.bottom() - 1;
        let mut x = inner.x + 1;
        for (text, style) in [
            ("height in your sky, as above: ", quiet),
            ("▇", Style::default().fg(theme.border_accent)),
            (" heard  ", quiet),
            ("▇", Style::default().fg(theme.map_grid)),
            (" ", quiet),
            (FORECAST, quiet),
        ] {
            put(buf, inner, x, y, text, style);
            x += text.chars().count() as u16;
        }
    }
}

/// While nothing is heard: what came in and what the receiver made of it,
/// so an empty list can be told from a receiver that is not running. It
/// cannot be told from a deaf aerial, and says so.
fn quiet_account(buf: &mut Buffer, inner: Rect, state: &crate::ui::View<'_>, theme: &crate::Theme) {
    let quiet = Style::default().fg(theme.label);
    let value = Style::default().fg(theme.value);
    let r = super::receiver(state).readings;
    let f = r.funnel;
    let candidates =
        f.accepted + f.crc_rejected + f.unsupported_format + f.incomplete + f.ambiguous;
    let load = r.feed.load.map_or(String::new(), |l| {
        format!(", the receiver at {:.0} % of real time", l * 100.0)
    });
    let mut lines: Vec<(&str, String)> = vec![("blocks in", format!("{}{load}", r.feed.blocks_in))];
    if r.feed.gaps > 0 || r.feed.refused_session > 0 {
        lines.push((
            "lost",
            format!(
                "{} gaps, {} blocks refused",
                r.feed.gaps, r.feed.refused_session
            ),
        ));
    }
    lines.push(("preambles", candidates.to_string()));
    lines.push((
        "  of them",
        format!(
            "{} failed the checksum, {} another format, {} cut off, {} ambiguous",
            f.crc_rejected, f.unsupported_format, f.incomplete, f.ambiguous
        ),
    ));
    let once = if f.accepted > 0 {
        ", an aircraft is listed from its second"
    } else {
        ""
    };
    lines.push(("checksum", format!("{} passed{once}", f.accepted)));
    let top = inner.y + inner.height.saturating_sub(lines.len() as u16 + 4) / 2;
    let x = inner.x + 2;
    put(
        buf,
        inner,
        x,
        top,
        "Listening at 1090 MHz. No aircraft heard yet.",
        value,
    );
    for (i, (label, text)) in lines.iter().enumerate() {
        let y = top + 2 + i as u16;
        put(buf, inner, x, y, label, quiet);
        put(
            buf,
            inner,
            x + 12,
            y,
            &fit(text, inner.width.saturating_sub(15)),
            value,
        );
    }
    let y = top + 3 + lines.len() as u16;
    let note = "An empty sky and a deaf aerial look the same from here.";
    put(
        buf,
        inner,
        x,
        y,
        &fit(note, inner.width.saturating_sub(3)),
        quiet,
    );
}

/// How many lanes fit, of `n`: the ruler and the legend take a row each,
/// and when some do not fit, a row says how many.
fn shown(inner: Rect, n: usize) -> usize {
    let rows = usize::from(inner.height.saturating_sub(2));
    if n > rows {
        rows.saturating_sub(1)
    } else {
        n
    }
}

struct Styles {
    heard: Style,
    ahead: Style,
    closest: Style,
    now: Style,
    quiet: Style,
}

/// The lane's columns: `width` of them from `x`, five minutes back to ten
/// ahead.
struct Lane {
    x: u16,
    width: u16,
}

impl Lane {
    fn span(&self) -> f64 {
        BACK_S + AHEAD_S
    }

    /// The column of a moment `t` seconds from now.
    fn col(&self, t: f64) -> u16 {
        let c = (t + BACK_S) / self.span() * f64::from(self.width);
        (c.max(0.0) as u16).min(self.width.saturating_sub(1))
    }

    fn now(&self) -> u16 {
        self.col(0.0)
    }

    /// The moments a column spans, seconds from now.
    fn window(&self, col: u16) -> (f64, f64) {
        let per = self.span() / f64::from(self.width);
        let t0 = f64::from(col) * per - BACK_S;
        (t0, t0 + per)
    }

    fn draw(
        &self,
        buf: &mut Buffer,
        inner: Rect,
        y: u16,
        home: Option<(f64, f64)>,
        p: &Plane,
        s: &Styles,
    ) {
        let now = self.now();
        let Some(home) = home else {
            return;
        };
        // Heard: the highest it stood in each column's minutes, each point
        // at the height it said then.
        let mut any_heard = false;
        for col in 0..now {
            let (t0, t1) = self.window(col);
            let high = p
                .path
                .iter()
                .filter(|pt| -pt.age_s >= t0 && -pt.age_s < t1)
                .filter_map(|pt| {
                    let feet = pt.feet?;
                    Some(
                        crate::geo::sky::look(
                            home,
                            (pt.latitude_deg, pt.longitude_deg),
                            f64::from(feet) * 0.3048,
                        )
                        .elevation_deg,
                    )
                })
                .fold(None, |m: Option<f64>, e| Some(m.map_or(e, |m| m.max(e))));
            if let Some(el) = high {
                put(buf, inner, self.x + col, y, &bar(el).to_string(), s.heard);
                any_heard = true;
            }
        }
        put(buf, inner, self.x + now, y, "│", s.now);

        // Ahead: the course, if the engine forecast one; else why not.
        let Some(course) = Course::of(home, p) else {
            let why = p
                .closest
                .absent()
                .or_else(|| p.position.absent())
                .unwrap_or_default();
            let (x, room) = if any_heard {
                (self.x + now + 2, self.width - now - 2)
            } else {
                (self.x, self.width)
            };
            put(buf, inner, x, y, &fit(why, room), s.quiet);
            return;
        };
        let closest = p.closest.value().map(|c| c.in_s);
        let closest_col = closest
            .filter(|&t| t > 0.0 && t < AHEAD_S)
            .map(|t| self.col(t));
        for col in now + 1..self.width {
            let (t0, t1) = self.window(col);
            let l = course.at((t0 + t1) / 2.0);
            if l.elevation_deg < 0.0 {
                continue;
            }
            let style = if Some(col) == closest_col {
                s.closest
            } else {
                s.ahead
            };
            put(
                buf,
                inner,
                self.x + col,
                y,
                &bar(l.elevation_deg).to_string(),
                style,
            );
        }
    }
}

/// The bar for an elevation: at least an eighth for anything above the
/// horizon, so a low pass is still a line and not a gap.
fn bar(elevation_deg: f64) -> char {
    let eighths = (lift(elevation_deg) * 8.0).ceil() as usize;
    BARS[eighths.clamp(1, 8) - 1]
}

/// `text` cut to `width` columns, an ellipsis where it was cut.
fn fit(text: &str, width: u16) -> String {
    let width = usize::from(width);
    if text.chars().count() <= width {
        return text.to_string();
    }
    let mut out: String = text.chars().take(width.saturating_sub(1)).collect();
    out.push('…');
    out
}

/// `m:ss`, or minutes alone past an hour's worth.
fn clock(seconds: f64) -> String {
    let s = seconds.abs().round() as u64;
    if s >= 6000 {
        format!("{} min", s / 60)
    } else {
        format!("{}:{:02}", s / 60, s % 60)
    }
}

/// The right-hand columns: when it comes closest, how close, and where to
/// look then; or how long ago it passed; or how far it is now.
fn when(
    buf: &mut Buffer,
    inner: Rect,
    x: u16,
    y: u16,
    p: &Plane,
    chosen: bool,
    theme: &crate::Theme,
) {
    let quiet = Style::default().fg(theme.label);
    let value = Style::default().fg(theme.value);
    match (p.closest.value(), p.look.value()) {
        (Some(c), _) if c.in_s >= 0.0 => {
            let lead = if chosen {
                Style::default()
                    .fg(theme.value_hi)
                    .add_modifier(Modifier::BOLD)
            } else {
                value
            };
            let t = clock(c.in_s);
            put(buf, inner, x, y, &format!("{t:>5}"), lead);
            put(
                buf,
                inner,
                x + 6,
                y,
                &format!("{:>7}", km(c.distance_km)),
                value,
            );
            let look = format!(
                "{:>2} {:>2.0}°",
                sphere::compass(c.bearing_deg),
                c.elevation_deg.max(0.0)
            );
            put(
                buf,
                inner,
                x + 15,
                y,
                &look,
                if chosen { lead } else { value },
            );
        }
        (Some(c), _) => {
            put(
                buf,
                inner,
                x,
                y,
                &format!("passed {} ago", clock(c.in_s)),
                quiet,
            );
        }
        (None, Some(l)) => {
            put(
                buf,
                inner,
                x,
                y,
                &format!("{} now", km(l.distance_km)),
                quiet,
            );
        }
        (None, None) => {}
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::ui::panels::radio::adsb::sample;

    fn draw(m: &crate::state::SdrMetrics, w: u16, h: u16) -> Vec<String> {
        crate::ui::fixture::draw(AdsbPassesPanel, w, h, m)
    }

    fn row<'a>(lines: &'a [String], name: &str) -> &'a str {
        lines
            .iter()
            .find(|l| l.contains(name))
            .unwrap_or_else(|| panic!("no {name}:\n{}", lines.join("\n")))
    }

    /// A click on a lane picks its aircraft; the ruler and the count of
    /// those not shown pick nothing.
    #[test]
    fn a_click_on_a_lane_picks_its_aircraft() {
        let _clock = sample::at_noon();
        let m = sample::busy();
        let view = crate::ui::View::of(&m);
        let planes = super::super::aircraft(&view).readings.aircraft;
        let inner = Rect::new(1, 1, 90, 6);
        let hit = |r| AdsbPassesPanel.hit(inner, crate::ui::panel::Bond::None, 30, r, &view, false);
        assert_eq!(hit(1), None, "the ruler");
        assert_eq!(
            hit(2),
            Some(crate::ui::panel::Target::Aircraft(planes[0].address()))
        );
        assert_eq!(
            hit(4),
            Some(crate::ui::panel::Target::Aircraft(planes[2].address()))
        );
        assert_eq!(hit(5), None, "the count of the rest");
    }

    /// The bar is the SKY's scale in eighths, an eighth at least.
    #[test]
    fn a_bar_is_the_sky_scale_in_eighths() {
        assert_eq!(bar(90.0), '█');
        assert_eq!(bar(0.1), '▁');
        assert_eq!(bar(-2.0), '▁');
        assert_eq!(bar(42.0), '▆');
    }

    /// The next to come closest is first, with when, how close and where
    /// to look then; the forecast is labelled at the foot.
    #[test]
    fn the_next_to_come_closest_leads() {
        let _clock = sample::at_noon();
        let lines = draw(&sample::busy(), 92, 17);
        assert!(lines[2].contains("›WZZ2417"), "{}", lines.join("\n"));
        let wzz = row(&lines, "WZZ2417");
        assert!(wzz.contains('│'), "{wzz}");
        assert!(wzz.contains(" km "), "{wzz}");
        assert!(lines.join("\n").contains(FORECAST));
    }

    /// One that has passed says how long ago; one with no velocity says so
    /// in its lane and how far it is now; one with half a pair says that.
    #[test]
    fn each_lane_without_a_forecast_says_why() {
        let _clock = sample::at_noon();
        let lines = draw(&sample::busy(), 92, 20);
        let all = lines.join("\n");
        assert!(
            row(&lines, "EZY61PH").contains("no ground velocity heard"),
            "{all}"
        );
        assert!(row(&lines, "EZY61PH").contains("94 km now"), "{all}");
        assert!(
            row(&lines, "DLH4TN").contains("one CPR half heard"),
            "{all}"
        );
        assert!(row(&lines, "KLM1985").contains("s old"), "{all}");
        assert!(all.contains("passed "), "{all}");
    }

    /// Heard minutes are left of now, the forecast right of it.
    #[test]
    fn heard_is_left_of_now_and_the_forecast_right() {
        let _clock = sample::at_noon();
        let lines = draw(&sample::busy(), 92, 17);
        // Inside the frame: the row's first and last cells are its border.
        let wzz: String = row(&lines, "WZZ2417").chars().skip(1).collect();
        let now = wzz.chars().position(|c| c == '│').unwrap();
        let before: String = wzz.chars().take(now).collect();
        let after: String = wzz.chars().skip(now + 1).take(20).collect();
        assert!(before.chars().any(|c| BARS.contains(&c)), "{wzz}");
        assert!(after.chars().any(|c| BARS.contains(&c)), "{wzz}");
    }

    /// More aircraft than rows: the last row says how many are not shown.
    #[test]
    fn what_does_not_fit_is_counted() {
        let _clock = sample::at_noon();
        let lines = draw(&sample::busy(), 92, 8);
        assert!(lines.join("\n").contains("more, further down the order"));
    }

    /// Nothing heard: the account of what came in, and what it cannot tell.
    #[test]
    fn nothing_heard_gives_the_quiet_account() {
        let mut m = sample::busy();
        m.adsb.tracks.clear();
        m.adsb.stats.crc_rejected = 41;
        m.adsb.feed.blocks_in = 1200;
        let all = draw(&m, 92, 12).join("\n");
        assert!(all.contains("No aircraft heard yet."), "{all}");
        assert!(all.contains("41 failed the checksum"), "{all}");
        assert!(all.contains("0 passed"), "{all}");
        assert!(all.contains("a deaf aerial look the same"), "{all}");
    }

    /// No station: no lanes and no forecast, and the reason.
    #[test]
    fn without_a_station_no_lane_is_drawn() {
        let mut m = sample::busy();
        m.home = Default::default();
        let all = draw(&m, 92, 17).join("\n");
        assert_eq!(all.matches("Options › Station").count(), 1, "{all}");
        let bad: Vec<char> = all
            .chars()
            .filter(|c| BARS.contains(c) && *c != '▇')
            .collect();
        assert!(bad.is_empty(), "{bad:?}");
    }
}
