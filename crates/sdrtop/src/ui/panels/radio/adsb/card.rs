// SPDX-License-Identifier: GPL-3.0-or-later
// Copyright (C) 2026 MusiThang <viktor.laszlo92@protonmail.com>

//! AIRCRAFT: the chosen aircraft. Where to look and how high, in large
//! digits, the two numbers to turn your head by; then every field it said,
//! each with the age of the frame that said it, and each it has not said
//! with why not. Nothing here is filled from another field: an airspeed is
//! never shown as a ground speed, a pressure altitude is named as one.

use ratatui::{
    buffer::Buffer,
    layout::Rect,
    style::{Modifier, Style},
    Frame,
};

use super::{km, put};
use crate::engine::view::adsb::FORECAST;
use crate::engine::view::Reading;
use crate::geo::sphere;
use crate::ui::panel::{Panel, PanelChrome, Staleness};
use crate::ui::widgets::bigdigits::{glyph, GLYPH_W};

pub struct AdsbCardPanel;

/// The label column.
const LABEL_W: u16 = 10;

impl Panel for AdsbCardPanel {
    fn name(&self) -> &'static str {
        "adsb_card"
    }

    fn reads_spectrum(&self) -> bool {
        false
    }

    fn min_size(&self) -> (u16, u16) {
        (36, 10)
    }

    fn column_width(&self, body: u16) -> Option<u16> {
        Some(if body < super::CARD_FROM { 0 } else { 48 })
    }

    fn chrome(&self, state: &crate::ui::View<'_>) -> PanelChrome {
        let chrome = PanelChrome::new("Aircraft").stale_when(Staleness::NotStreaming);
        match super::selected(state) {
            Some(p) => chrome.suffix(format!(" {}", p.name())),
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
        if let Some(why) = super::not_listening(state) {
            super::say(f, inner, &why, theme);
            return;
        }
        let buf = f.buffer_mut();
        let quiet = Style::default().fg(theme.label);
        let planes = super::aircraft(state).readings.aircraft;
        let Some(p) = super::chosen(state, &planes) else {
            super::centred(buf, inner, &["No aircraft heard yet."], quiet);
            return;
        };
        let mut y = inner.y;
        let value = Style::default().fg(theme.value);
        let hi = Style::default()
            .fg(theme.value_hi)
            .add_modifier(Modifier::BOLD);

        // The address and how much was heard from it.
        let head = format!(
            "{}  ·  {} frames  ·  last {} ago",
            p.icao,
            p.frames,
            seconds(p.heard_s)
        );
        put(buf, inner, inner.x + 1, y, &head, quiet);
        y += 1;

        // LOOK and UP, large.
        if inner.height >= 12 {
            // A blank line above LOOK only where the fields all fit beneath.
            y += u16::from(inner.height >= 17);
            match p.look.value() {
                Some(l) => {
                    put(buf, inner, inner.x + 1, y, "LOOK", quiet);
                    let up_x = inner.x + 1 + 3 * (GLYPH_W as u16 + 1) + 6;
                    put(buf, inner, up_x, y, "UP", quiet);
                    let bearing =
                        format!("{:03.0}", l.bearing_deg.rem_euclid(360.0).round() % 360.0);
                    big(buf, inner, inner.x + 1, y + 1, &bearing, hi);
                    let compass = format!("° {}", sphere::compass(l.bearing_deg));
                    put(
                        buf,
                        inner,
                        inner.x + 1 + 3 * (GLYPH_W as u16 + 1),
                        y + 1,
                        &compass,
                        hi,
                    );
                    let el = format!("{:.0}", l.elevation_deg.max(0.0));
                    big(buf, inner, up_x, y + 1, &el, hi);
                    let w = el.chars().count() as u16 * (GLYPH_W as u16 + 1);
                    put(buf, inner, up_x + w, y + 1, "°", hi);
                    put(
                        buf,
                        inner,
                        up_x + w + 2,
                        y + 3,
                        &format!("{} away", km(l.distance_km)),
                        value,
                    );
                    y += 4 + u16::from(inner.height >= 15);
                }
                None => {
                    let why = p.look.absent().unwrap_or_default();
                    put(buf, inner, inner.x + 1, y, "LOOK", quiet);
                    put(buf, inner, inner.x + 1 + LABEL_W, y, why, quiet);
                    y += 2;
                }
            }
        }

        // Every field, with its age.
        let rows: Vec<(&str, Field)> = vec![
            (
                "HEIGHT",
                field(&p.height, |h| {
                    (
                        format!("{} ft {}", thousands(h.feet), short(h.source)),
                        h.age_s,
                    )
                }),
            ),
            (
                "CLIMB",
                field(&p.climb, |c| {
                    (
                        match c.feet_per_minute {
                            0 => "level".to_string(),
                            v => format!("{v:+} ft/min"),
                        },
                        c.age_s,
                    )
                }),
            ),
            (
                "SPEED",
                field(&p.ground_speed, |g| {
                    (format!("{:.0} kt over ground", g.knots), g.age_s)
                }),
            ),
            (
                "COURSE",
                field(&p.course, |c| {
                    (
                        format!("{:.0}° {}", c.degrees, sphere::compass(c.degrees)),
                        c.age_s,
                    )
                }),
            ),
            (
                "AIRSPEED",
                field(&p.airspeed, |a| {
                    (format!("{} kt {}", a.knots, a.kind), a.age_s)
                }),
            ),
            (
                "POSITION",
                field(&p.position, |pos| {
                    let t = format!(
                        "{} {}",
                        latitude(pos.latitude_deg),
                        longitude(pos.longitude_deg)
                    );
                    (if pos.fresh { t } else { format!("{t}, dated") }, pos.age_s)
                }),
            ),
            (
                "CLOSEST",
                match p.closest.value() {
                    Some(c) if c.in_s >= 0.0 => {
                        Field::Forecast(format!("{} in {}", km(c.distance_km), clock(c.in_s)))
                    }
                    Some(c) => {
                        Field::Said(format!("{} {} ago", km(c.distance_km), clock(c.in_s)), None)
                    }
                    None => Field::Absent(p.closest.absent().unwrap_or_default().to_string()),
                },
            ),
            (
                "LEVEL",
                match p.levels.last() {
                    Some(l) => Field::Said(format!("contrast {:.2}", l.contrast), Some(l.age_s)),
                    None => Field::Absent("no frame yet".into()),
                },
            ),
        ];
        let age_w: u16 = 7;
        for (label, f) in rows {
            if y >= inner.bottom() {
                break;
            }
            put(buf, inner, inner.x + 1, y, label, quiet);
            let room = inner.width.saturating_sub(LABEL_W + age_w + 2);
            match f {
                Field::Said(text, age) => {
                    put(
                        buf,
                        inner,
                        inner.x + 1 + LABEL_W,
                        y,
                        &fit(&text, room),
                        value,
                    );
                    if let Some(age) = age {
                        let a = format!("{:>w$}", seconds(age), w = usize::from(age_w));
                        put(buf, inner, inner.right() - age_w - 1, y, &a, quiet);
                    }
                }
                Field::Forecast(text) => {
                    put(buf, inner, inner.x + 1 + LABEL_W, y, &text, value);
                    y += 1;
                    put(buf, inner, inner.x + 1 + LABEL_W, y, FORECAST, quiet);
                }
                Field::Absent(why) => {
                    let room = inner.width.saturating_sub(LABEL_W + 2);
                    put(
                        buf,
                        inner,
                        inner.x + 1 + LABEL_W,
                        y,
                        &fit(&why, room),
                        quiet,
                    );
                }
            }
            y += 1;
        }
    }
}

enum Field {
    /// What it said, and how long ago.
    Said(String, Option<f64>),
    /// A forecast, its label on the line under it.
    Forecast(String),
    /// Why there is nothing.
    Absent(String),
}

fn field<T>(r: &Reading<T>, said: impl Fn(&T) -> (String, f64)) -> Field {
    match r.value() {
        Some(v) => {
            let (text, age) = said(v);
            Field::Said(text, Some(age))
        }
        None => Field::Absent(r.absent().unwrap_or_default().to_string()),
    }
}

/// Large digits, three rows.
fn big(buf: &mut Buffer, area: Rect, x: u16, y: u16, text: &str, style: Style) {
    for (i, c) in text.chars().enumerate() {
        let g = glyph(c);
        let gx = x + i as u16 * (GLYPH_W as u16 + 1);
        for (row, line) in g.iter().enumerate() {
            put(buf, area, gx, y + row as u16, line, style);
        }
    }
}

fn short(source: &str) -> &str {
    match source {
        "barometric" => "pressure",
        "geometric" => "GNSS",
        other => other,
    }
}

/// `36 000`.
fn thousands(feet: i32) -> String {
    let s = feet.unsigned_abs().to_string();
    let mut out = String::new();
    for (i, c) in s.chars().enumerate() {
        if i > 0 && (s.len() - i).is_multiple_of(3) {
            out.push(' ');
        }
        out.push(c);
    }
    if feet < 0 {
        format!("-{out}")
    } else {
        out
    }
}

fn latitude(deg: f64) -> String {
    format!("{:.3}° {}", deg.abs(), if deg < 0.0 { 'S' } else { 'N' })
}

fn longitude(deg: f64) -> String {
    format!("{:.3}° {}", deg.abs(), if deg < 0.0 { 'W' } else { 'E' })
}

/// An age: tenths under ten seconds, whole seconds under two minutes, then
/// minutes.
fn seconds(s: f64) -> String {
    if s < 10.0 {
        format!("{s:.1} s")
    } else if s < 120.0 {
        format!("{s:.0} s")
    } else {
        format!("{:.0} min", s / 60.0)
    }
}

fn clock(seconds: f64) -> String {
    let s = seconds.abs().round() as u64;
    format!("{}:{:02}", s / 60, s % 60)
}

fn fit(text: &str, width: u16) -> String {
    let width = usize::from(width);
    if text.chars().count() <= width {
        return text.to_string();
    }
    let mut out: String = text.chars().take(width.saturating_sub(1)).collect();
    out.push('…');
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::ui::panels::radio::adsb::sample;

    fn draw(m: &crate::state::SdrMetrics, w: u16, h: u16) -> Vec<String> {
        crate::ui::fixture::draw(AdsbCardPanel, w, h, m)
    }

    fn line<'a>(lines: &'a [String], label: &str) -> &'a str {
        lines
            .iter()
            .find(|l| l.contains(label))
            .unwrap_or_else(|| panic!("no {label}:\n{}", lines.join("\n")))
    }

    /// The chosen aircraft: where to look, large, and every field with its
    /// age.
    #[test]
    fn the_card_says_where_to_look_and_every_field() {
        let _clock = sample::at_noon();
        let lines = draw(&sample::busy(), 48, 17);
        let all = lines.join("\n");
        assert!(lines[0].contains("Aircraft WZZ2417"), "{all}");
        assert!(all.contains("LOOK") && all.contains("UP"), "{all}");
        assert!(all.contains("° SW"), "{all}");
        assert!(
            line(&lines, "HEIGHT").contains("36 000 ft pressure"),
            "{all}"
        );
        assert!(
            line(&lines, "SPEED").contains("447 kt over ground"),
            "{all}"
        );
        assert!(line(&lines, "COURSE").contains("62° NE"), "{all}");
        assert!(line(&lines, "CLOSEST").contains("2.5 km in 0:51"), "{all}");
        assert!(all.contains(FORECAST), "{all}");
    }

    /// A field never said says why, never a value from another field.
    #[test]
    fn an_unsaid_field_says_why() {
        let _clock = sample::at_noon();
        let lines = draw(&sample::busy(), 48, 17);
        let airspeed = line(&lines, "AIRSPEED");
        assert!(!airspeed.contains("447"), "{airspeed}");
    }

    #[test]
    fn heights_are_grouped_in_thousands() {
        assert_eq!(thousands(36_000), "36 000");
        assert_eq!(thousands(-1_200), "-1 200");
        assert_eq!(thousands(800), "800");
    }
}
