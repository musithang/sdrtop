// SPDX-License-Identifier: GPL-3.0-or-later
// Copyright (C) 2026 MusiThang <viktor.laszlo92@protonmail.com>

//! PASS: how far off the channel the followed satellite's calls came, by
//! time, over the curve foretold before it rose.
//!
//! **The curve is not drawn through the calls.** It was worked out from
//! earlier passes and is not touched again, so it can be wrong, and the
//! figure says by how much. Where nothing was foretold there is no curve, and
//! it says why. On the whole pass a second's lateness is too little to be
//! seen, so under it the same calls are drawn less what was foretold.

use ratatui::{buffer::Buffer, layout::Rect, style::Style, Frame};

use super::{at, big, chosen, followed, not_listening, until, Inks};
use crate::engine::view::satellite::{Passing, Satellite};
use crate::ui::panel::{Panel, PanelChrome};
use crate::ui::panels::radio::adsb::{centred, put};
use crate::ui::widgets::dots::Dots;

pub struct CastawayPassPanel;

/// How far off the channel is drawn, either way.
const REACH_HZ: f64 = 42_000.0;
/// Shown before it rises and after it sets.
const EDGE_S: f64 = 20.0;
/// Rows of the lower picture, and the panel's that leave room for it.
const LOWER: u16 = 5;
const TALL: u16 = 17;

const P_GRID: u8 = 1;
const P_FORETOLD: u8 = 2;
const P_NOW: u8 = 3;
const P_FOUND: u8 = 4;
const P_HEARD: u8 = 5;

impl Panel for CastawayPassPanel {
    fn name(&self) -> &'static str {
        "castaway_pass"
    }

    fn reads_spectrum(&self) -> bool {
        false
    }

    fn min_size(&self) -> (u16, u16) {
        (40, 8)
    }

    fn column_width(&self, body: u16) -> Option<u16> {
        Some(if body >= super::WIDE {
            body - 72
        } else if body >= super::BESIDE {
            body - 48
        } else {
            body
        })
    }

    fn chrome(&self, state: &crate::ui::View<'_>) -> PanelChrome {
        let chrome = super::chrome("Pass");
        match chosen(state) {
            Some(n) => chrome.suffix(format!(" · SV {n}")),
            None => chrome,
        }
    }

    fn render(
        &self,
        f: &mut Frame,
        inner: Rect,
        state: &crate::ui::View<'_>,
        theme: &crate::Theme,
        _focused: bool,
    ) {
        if inner.width < 24 || inner.height < 6 {
            return;
        }
        let buf = f.buffer_mut();
        let inks = Inks::of(theme);
        let alone = state.ui.screen_cols < super::BESIDE;
        // With nothing beside it the satellite has its last row.
        let area = Rect {
            height: inner.height - u16::from(alone),
            ..inner
        };
        match followed(state) {
            None => {
                let night = super::night(state);
                let why = night.place.absent().unwrap_or("none is up now");
                let lines = ["No satellite to follow yet:", why];
                centred(buf, area, &lines, inks.quiet);
            }
            Some(s) => {
                match s.pass.value() {
                    Some(pass) => draw(buf, area, &s, pass, theme),
                    None => {
                        let why = s.pass.absent().unwrap_or_default();
                        centred(buf, area, &["No pass to show:", why], inks.quiet);
                    }
                }
                if alone {
                    let y = inner.height - 1;
                    at(buf, inner, 1, y, &in_a_line(&s), inks.value);
                }
            }
        }
        if let Some(why) = not_listening(state) {
            at(buf, inner, 1, 0, &why, inks.hi);
        }
    }
}

/// The satellite in a line, where the panels beside are not drawn.
fn in_a_line(s: &Satellite) -> String {
    match (s.now.value(), s.pass.value(), s.next.value()) {
        (Some(n), Some(p), _) => format!(
            "{}  {:.0}° up  {:.0} km  sets in {}",
            super::sky::way(n.bearing_deg).trim(),
            n.elevation_deg,
            n.range_km,
            until(p.sets_in_s)
        ),
        (_, _, Some(n)) => format!("comes up in {}", until(n.in_s)),
        _ => s.next.absent().unwrap_or_default().to_string(),
    }
}

/// The pictures' common width in time: columns to seconds from now.
struct Across {
    from: f64,
    to: f64,
    dots: f64,
}

impl Across {
    fn x(&self, in_s: f64) -> f64 {
        (in_s - self.from) / (self.to - self.from) * (self.dots - 1.0)
    }
}

fn draw(buf: &mut Buffer, area: Rect, s: &Satellite, pass: &Passing, theme: &crate::Theme) {
    let inks = Inks::of(theme);
    let foretold = s.foretold.value();
    let lower = foretold.is_some() && area.height >= TALL;
    let plot = Rect {
        x: area.x + 6,
        y: area.y,
        width: area.width.saturating_sub(8),
        height: area.height - 2 - if lower { LOWER + 1 } else { 0 },
    };
    let across = Across {
        from: -pass.rose_ago_s - EDGE_S,
        to: pass.sets_in_s + EDGE_S,
        dots: f64::from(plot.width) * 2.0,
    };
    let mut dots = Dots::parted(plot.width.into(), plot.height.into());
    let h = dots.height() as f64;
    let y = |hz: f64| (h - 1.0) / 2.0 * (1.0 - hz / REACH_HZ);
    for khz in [-30, 0, 30] {
        let row = y(f64::from(khz) * 1e3);
        for x in (0..dots.width()).step_by(6) {
            dots.set(x as i64, row as i64, P_GRID, theme.map_grid);
        }
        let label = match khz {
            0 => "    0".to_string(),
            _ => format!(" {khz:+}k"),
        };
        let row = plot.y + (row / 4.0) as u16;
        put(buf, area, area.x, row, &label, inks.quiet);
    }
    if let Some(f) = foretold {
        let curve = f.points.iter().map(|p| (across.x(p.in_s), y(p.offset_hz)));
        dots.curve(curve, Some((2, 2)), P_FORETOLD, theme.label);
    }
    for w in &pass.unread {
        let (x, y) = (across.x(-w.ago_s), y(w.offset_hz));
        dots.set(x as i64, y as i64, P_FOUND, theme.value);
    }
    for c in &pass.calls {
        let (x, y) = (across.x(-c.ago_s), y(c.offset_hz));
        dots.set(x as i64, y as i64, P_HEARD, theme.border_accent);
        dots.set(x as i64, y as i64 + 1, P_HEARD, theme.border_accent);
    }
    let up = pass.sets_in_s > 0.0;
    if up {
        let x = across.x(0.0);
        dots.curve(
            [(x, 0.0), (x, h - 1.0)],
            Some((2, 2)),
            P_NOW,
            theme.value_hi,
        );
    }
    dots.render(buf, plot);
    if lower {
        let below = Rect {
            y: plot.bottom() + 1,
            height: LOWER,
            ..plot
        };
        differences(buf, area, below, &across, pass, theme);
    }
    minutes(buf, area, plot, &across, pass, &inks);
    legend(buf, area, pass, foretold.is_some(), theme);
    verdict(buf, plot, s, pass, &inks);
}

/// Each call less what was foretold of it.
fn differences(
    buf: &mut Buffer,
    area: Rect,
    plot: Rect,
    across: &Across,
    pass: &Passing,
    theme: &crate::Theme,
) {
    let inks = Inks::of(theme);
    let off = |c: &crate::engine::view::satellite::CallSaid| c.off_foretold_hz;
    let mut far: Vec<f64> = pass.calls.iter().filter_map(off).map(f64::abs).collect();
    far.sort_by(f64::total_cmp);
    // Nearly all of them; a call read wrong does not press the rest flat.
    let most = far.get(far.len() * 95 / 100).copied().unwrap_or(0.0);
    let reach = [500.0, 1000.0, 2000.0, 5000.0, 10_000.0]
        .into_iter()
        .find(|r| most < *r)
        .unwrap_or(20_000.0);
    let mut dots = Dots::parted(plot.width.into(), plot.height.into());
    let h = dots.height() as f64;
    let y = |hz: f64| (h - 1.0) / 2.0 * (1.0 - hz / reach);
    for x in (0..dots.width()).step_by(4) {
        dots.set(x as i64, y(0.0) as i64, P_FORETOLD, theme.label);
    }
    for c in &pass.calls {
        if let Some(hz) = off(c).filter(|hz| hz.abs() <= reach) {
            let at = (across.x(-c.ago_s), y(hz));
            dots.point(at, P_HEARD, theme.border_accent);
        }
    }
    if pass.sets_in_s > 0.0 {
        let x = across.x(0.0);
        dots.curve(
            [(x, 0.0), (x, h - 1.0)],
            Some((2, 2)),
            P_NOW,
            theme.value_hi,
        );
    }
    dots.render(buf, plot);
    let foot = plot.bottom() - 1;
    for (row, label) in [
        (plot.y, format!("{reach:+5.0}")),
        (foot, format!("{:+5.0}", -reach)),
    ] {
        put(buf, area, area.x, row, &label, inks.quiet);
    }
    put(buf, area, area.x + 3, plot.y + 2, "Hz", inks.quiet);
}

/// Minutes since it rose, under the upper picture, and where it is highest.
fn minutes(buf: &mut Buffer, area: Rect, plot: Rect, across: &Across, pass: &Passing, inks: &Inks) {
    let row = plot.bottom();
    let column = |in_s: f64| plot.x + (across.x(in_s) / 2.0).max(0.0) as u16;
    let lasts = pass.rose_ago_s + pass.sets_in_s;
    // The highest first, so that a minute never writes over it.
    let top = format!("▲ {:.0}° up, {:.0} km", pass.highest_deg, pass.nearest_km);
    let from = column(pass.highest_in_s);
    let to = from + top.chars().count() as u16;
    put(buf, area, from, row, &top, inks.value);
    for m in (0..=(lasts / 60.0) as u32).step_by(2) {
        let text = if m == 0 {
            "rose".to_string()
        } else {
            format!("{m} min")
        };
        let x = column(f64::from(m) * 60.0 - pass.rose_ago_s);
        let end = x + text.len() as u16;
        if (end < from || x > to + 1) && end <= area.right() {
            put(buf, area, x, row, &text, inks.quiet);
        }
    }
}

/// What the marks are, along the last row, and where nobody listened.
fn legend(buf: &mut Buffer, area: Rect, pass: &Passing, foretold: bool, theme: &crate::Theme) {
    let inks = Inks::of(theme);
    let row = area.bottom() - 1;
    let mut x = area.x + 6;
    let mut key = |buf: &mut Buffer, mark: &str, ink: Style, text: &str| {
        let wide = (mark.chars().count() + 1 + text.chars().count()) as u16;
        if x + wide < area.right() {
            put(buf, area, x, row, mark, ink);
            put(
                buf,
                area,
                x + mark.chars().count() as u16 + 1,
                row,
                text,
                inks.quiet,
            );
            x += wide + 3;
        }
    };
    let ink = |c| Style::default().fg(c);
    key(buf, "⠒⠒", ink(theme.border_accent), "heard");
    if !pass.unread.is_empty() {
        key(buf, "⠒⠒", ink(theme.value), "too weak to read");
    }
    if foretold {
        key(buf, "╌╌", ink(theme.label), "foretold before it rose");
    }
    let deaf: f64 = pass
        .not_listening
        .iter()
        .map(|g| g.from_ago_s - g.to_ago_s)
        .sum();
    if deaf >= 1.0 {
        let text = format!(
            "the radio was not listening for {} of it",
            super::short(deaf)
        );
        key(buf, "!", inks.hi, &text);
    }
}

/// How late it came, in the corner the curve leaves.
fn verdict(buf: &mut Buffer, plot: Rect, s: &Satellite, pass: &Passing, inks: &Inks) {
    const WIDE: u16 = 32;
    if plot.width < WIDE + 24 || plot.height < 8 {
        return;
    }
    let area = Rect {
        x: plot.right() - WIDE,
        width: WIDE,
        ..plot
    };
    let reason = |buf: &mut Buffer, head: &str, why: &str| {
        at(buf, area, 0, 1, head, inks.strong);
        let lines = super::wrap(why, WIDE.into());
        for (y, line) in (2..).zip(lines) {
            at(buf, area, 0, y, &line, inks.quiet);
        }
    };
    let Some(f) = s.foretold.value() else {
        let why = s.foretold.absent().unwrap_or_default();
        reason(buf, "not foretold", why);
        return;
    };
    let said = format!("foretold {} before it rose", super::long(f.made_before_s));
    // On a low picture the curve is there already.
    let said = if plot.height < 10 { "" } else { &said };
    match s.late.value() {
        Some(l) => {
            let within = l.within_s.max(0.1);
            let tenths = |s: f64| (s * 10.0).round();
            if tenths(l.by_s.abs()) <= tenths(within) {
                // Less than it can tell is no lateness.
                at(buf, area, 0, 1, "as foretold", inks.hi);
                let to = format!("to within {:.1} s", within.max(l.by_s.abs()));
                at(buf, area, 0, 3, &to, inks.strong);
            } else {
                let x = big(buf, area, 0, 1, &format!("{:.1}", l.by_s.abs()), inks.hi);
                let how = if l.by_s > 0.0 { "s later" } else { "s earlier" };
                at(buf, area, x, 2, how, inks.strong);
                at(buf, area, x, 3, "than foretold", inks.strong);
                at(buf, area, 0, 4, &format!("± {within:.1} s"), inks.value);
            }
            at(buf, area, 0, 5, said, inks.quiet);
        }
        None => {
            let why = if pass.calls.is_empty() && pass.sets_in_s > 0.0 {
                "none of its calls has been heard on this pass"
            } else {
                s.late.absent().unwrap_or_default()
            };
            reason(buf, "how late: not yet", why);
            at(buf, area, 0, 5, said, inks.quiet);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::super::sample;
    use super::*;
    use crate::ui::fixture::{draw, draw_buffer};

    /// Bright marks are calls that came, and what was foretold has an ink of
    /// its own, before now and after.
    #[test]
    fn a_forecast_never_looks_heard() {
        let (m, _clock) = sample::following(3.0);
        let theme = crate::Theme::sdr();
        let buf = draw_buffer(CastawayPassPanel, 118, 21, &m);
        let ink = |x: u16, c| {
            (2..11).any(|y| {
                let cell = &buf[(x, y)];
                cell.fg == c && cell.symbol() != " "
            })
        };
        let now = (8..110u16)
            .find(|x| {
                (1..12)
                    .filter(|y| buf[(*x, *y)].fg == theme.value_hi)
                    .count()
                    >= 8
            })
            .expect("the line of now");
        assert!((8..now).any(|x| ink(x, theme.border_accent)));
        assert!((now + 1..117).all(|x| !(1..20).any(|y| {
            let cell = &buf[(x, y)];
            cell.fg == theme.border_accent && cell.symbol() != " "
        })));
    }

    /// A burst that could not be read is neither a call nor left out.
    #[test]
    fn what_was_found_and_not_read_has_its_own_ink() {
        let (mut m, _clock) = sample::following(3.0);
        let drawn = |m: &_| draw(CastawayPassPanel, 118, 21, m).join("\n");
        assert!(!drawn(&m).contains("too weak to read"));
        let n = m.castaway.view.selected.unwrap();
        let last = *m.castaway.passes[&n].last().unwrap();
        let mut answer = (**m.castaway.answer.as_ref().unwrap()).clone();
        let word = crate::signal::castaway::rhythm::Word {
            t: last.t - 20.0,
            // Off the curve, so that no call is drawn over it.
            offset_hz: -last.offset_hz.signum() * 30_000.0,
            level_db: -1.0,
        };
        answer.solution.words.insert(n, vec![word]);
        m.castaway.answer = Some(answer.into());
        assert!(drawn(&m).contains("too weak to read"));
        let theme = crate::Theme::sdr();
        let buf = draw_buffer(CastawayPassPanel, 118, 21, &m);
        let found = (8..117)
            .any(|x| (1..12).any(|y| buf[(x, y)].fg == theme.value && buf[(x, y)].symbol() != " "));
        assert!(found);
    }

    #[test]
    fn it_says_how_late_and_when_that_was_foretold() {
        let (m, _clock) = sample::following(3.0);
        let text = draw(CastawayPassPanel, 118, 21, &m).join("\n");
        let told = text.contains("than foretold") || text.contains("as foretold");
        assert!(told && text.contains("before it rose"), "{text}");
        assert!(text.contains("SV "), "{text}");
        // Three seconds on every call, and it says them.
        let mut m = m;
        let n = m.castaway.view.selected.unwrap();
        for c in std::sync::Arc::make_mut(m.castaway.passes.get_mut(&n).unwrap()) {
            c.t -= 3.0;
        }
        let text = draw(CastawayPassPanel, 118, 21, &m).join("\n");
        assert!(text.contains("s earlier"), "{text}");
        assert!(
            text.contains("than foretold") && text.contains("± "),
            "{text}"
        );
    }

    #[test]
    fn without_a_forecast_it_says_why() {
        // Known since a few minutes: nothing was said of this pass.
        let (mut m, _clock) = sample::after(1.0);
        m.castaway.foretold.clear();
        let up = super::super::night(&crate::ui::View::new(&m, &crate::ui::UiState::default()));
        m.castaway.view.selected = Some(up.overhead.value().unwrap()[0].satellite);
        let text = draw(CastawayPassPanel, 118, 21, &m).join("\n");
        assert!(text.contains("not foretold"), "{text}");
        assert!(!text.contains("foretold before it rose"), "{text}");
    }

    #[test]
    fn with_none_chosen_it_says_so() {
        let (mut m, _clock) = sample::after(0.1);
        m.castaway.view.selected = None;
        let text = draw(CastawayPassPanel, 100, 21, &m).join("\n");
        assert!(text.contains("No satellite to follow yet"), "{text}");
    }
}
