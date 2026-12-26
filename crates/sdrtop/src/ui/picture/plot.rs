// SPDX-License-Identifier: GPL-3.0-or-later
// Copyright (C) 2026 MusiThang <viktor.laszlo92@protonmail.com>

//! A line plot on the screen: in pixels where the terminal draws them, in
//! braille where it does not, its labels text on both.
//!
//! Whether a plot has changed is read off what it draws. It is drawn once for
//! that, onto no picture, and only then in pixels: no list of what a plot
//! depends on is kept beside it, where the next thing drawn would be left out.
//! A change smaller than a pixel is none.

use std::hash::{DefaultHasher, Hash, Hasher};

use ratatui::buffer::Buffer;
use ratatui::layout::Rect;
use ratatui::style::{Color, Style};
use ratatui::widgets::canvas::Canvas as BrailleCanvas;
use ratatui::Frame;

use super::ink::Units;
use super::{At, Canvas, Ink, Sheet};

/// A label on a plot: where its first letter is, and its colour.
pub type Label = (At, String, Color);

/// The plot's strokes as a number: the same one, the same picture.
struct Print {
    units: Units,
    strokes: DefaultHasher,
}

impl Print {
    fn of(units: Units, paper: [u8; 3], draw: impl Fn(&mut dyn Ink)) -> u64 {
        let mut print = Self {
            units,
            strokes: DefaultHasher::new(),
        };
        paper.hash(&mut print.strokes);
        draw(&mut print);
        print.strokes.finish()
    }

    fn stroke(&mut self, kind: u8, places: &[At], colour: Color) {
        (kind, colour).hash(&mut self.strokes);
        for &at in places {
            self.units.pixel(at).hash(&mut self.strokes);
        }
    }
}

impl Ink for Print {
    fn line(&mut self, from: At, to: At, colour: Color) {
        self.stroke(0, &[from, to], colour);
    }
    fn dot(&mut self, at: At, colour: Color) {
        self.stroke(1, &[at], colour);
    }
    fn mark(&mut self, at: At, colour: Color) {
        self.stroke(2, &[at], colour);
    }
    fn block(&mut self, from: At, to: At, colour: Color) {
        self.stroke(3, &[from, to], colour);
    }
    fn disc(&mut self, at: At, reach: At, colour: Color) {
        self.stroke(4, &[at], colour);
        let (across, up) = self.units.long(reach);
        (across as usize, up as usize).hash(&mut self.strokes);
    }
    fn known(&mut self, id: u64, _draw: &dyn Fn(&mut dyn Ink)) {
        (5u8, id).hash(&mut self.strokes);
    }
}

impl Canvas {
    /// The size of a cell where a plot over `area` would be drawn in pixels.
    /// A plot is mostly background, so the terminal has to have said which.
    pub fn plots(&self, area: Rect, screen: Rect) -> Option<(u16, u16)> {
        self.paper().and_then(|_| self.offers(area, screen))
    }

    /// How many pixels a braille dot over `area` is worth, across and down,
    /// where a plot there is drawn in pixels.
    pub fn grain(&self, area: Rect) -> Option<(f64, f64)> {
        let (wide, high) = self.plots(area, self.screen()?)?;
        Some((f64::from(wide) / 2.0, f64::from(high) / 4.0))
    }

    /// A plot in pixels over `area`, from `x[0]` at its left edge to `x[1]`
    /// at its right one and from `y[0]` at its foot to `y[1]`. `false` where
    /// there is to be none. The labels are the caller's to write, and
    /// [`Self::labelled`] after them where they move with the plot.
    pub fn plot(
        &self,
        buf: &mut Buffer,
        area: Rect,
        x: [f64; 2],
        y: [f64; 2],
        draw: impl Fn(&mut dyn Ink),
    ) -> bool {
        let (Some((wide, high)), Some(paper)) = (self.plots(area, buf.area), self.paper()) else {
            return false;
        };
        let size = (
            usize::from(area.width) * usize::from(wide),
            usize::from(area.height) * usize::from(high),
        );
        let version = Print::of(Units { size, x, y }, paper, &draw);
        self.take(buf, area, version, |wide, tall| {
            let mut sheet = Sheet::new((wide, tall), high, paper, x, y)?;
            draw(&mut sheet);
            Some(sheet.picture())
        })
    }
}

/// A plot over `area` with its `labels`, in pixels or in braille.
pub fn plot(
    f: &mut Frame,
    area: Rect,
    canvas: Option<&Canvas>,
    x: [f64; 2],
    y: [f64; 2],
    labels: &[Label],
    draw: impl Fn(&mut dyn Ink),
) {
    let pictured = canvas.filter(|c| c.plot(f.buffer_mut(), area, x, y, &draw));
    if pictured.is_none() {
        let braille = BrailleCanvas::default()
            .x_bounds(x)
            .y_bounds(y)
            .paint(|ctx| draw(ctx));
        f.render_widget(braille, area);
    }
    write(f.buffer_mut(), area, x, y, labels);
    if let Some(canvas) = pictured {
        canvas.labelled(f.buffer_mut(), area);
    }
}

/// The labels in the cells their places fall in, as ratatui's canvas puts
/// them; one outside the plot is left out.
fn write(buf: &mut Buffer, area: Rect, x: [f64; 2], y: [f64; 2], labels: &[Label]) {
    if area.is_empty() {
        return;
    }
    let share = |v: f64, over: [f64; 2]| (v - over[0]) / (over[1] - over[0]);
    for ((at_x, at_y), text, colour) in labels {
        let (across, down) = (share(*at_x, x), share(*at_y, [y[1], y[0]]));
        if !(0.0..=1.0).contains(&across) || !(0.0..=1.0).contains(&down) {
            continue;
        }
        let col = area.x + (across * f64::from(area.width - 1)) as u16;
        let row = area.y + (down * f64::from(area.height - 1)) as u16;
        let room = usize::from(area.right() - col);
        buf.set_stringn(col, row, text, room, Style::default().fg(*colour));
    }
}

/// `x` and `y` with the one that has room to spare widened about its middle,
/// so that a unit is as long across as it is up on cells of `cell` pixels.
pub fn even(x: [f64; 2], y: [f64; 2], area: Rect, cell: (u16, u16)) -> ([f64; 2], [f64; 2]) {
    let long = |cells: u16, pixels: u16| f64::from(cells) * f64::from(pixels);
    let (wide, high) = (long(area.width, cell.0), long(area.height, cell.1));
    if wide <= 0.0 || high <= 0.0 {
        return (x, y);
    }
    let unit = ((x[1] - x[0]) / wide).max((y[1] - y[0]) / high);
    let about = |v: [f64; 2], pixels: f64| {
        let (middle, half) = ((v[0] + v[1]) / 2.0, unit * pixels / 2.0);
        [middle - half, middle + half]
    };
    (about(x, wide), about(y, high))
}

#[cfg(test)]
mod tests {
    use super::*;

    const PLACE: Rect = Rect::new(1, 1, 10, 4);
    const RED: Color = Color::Rgb(255, 0, 0);

    fn buffer() -> Buffer {
        Buffer::empty(Rect::new(0, 0, 20, 8))
    }

    #[test]
    fn a_plot_is_another_when_it_moves_by_a_pixel_and_not_before() {
        let units = Units {
            size: (71, 10),
            x: [0.0, 70.0],
            y: [0.0, 1.0],
        };
        let of = |x: f64, colour| Print::of(units, [0; 3], |ink| ink.dot((x, 0.5), colour));
        assert_eq!(of(35.0, RED), of(35.1, RED), "a tenth of a pixel");
        assert_ne!(of(35.0, RED), of(36.0, RED));
        assert_ne!(of(35.0, RED), of(35.0, Color::Blue));
        let line = |ink: &mut dyn Ink| ink.line((35.0, 0.5), (35.0, 0.5), RED);
        assert_ne!(of(35.0, RED), Print::of(units, [0; 3], line));
        assert_ne!(
            of(35.0, RED),
            Print::of(units, [9; 3], |ink| ink.dot((35.0, 0.5), RED)),
            "on another background"
        );
    }

    #[test]
    fn a_unit_is_as_long_across_as_up() {
        for cell in [(7, 17), (10, 20), (9, 17), (20, 20)] {
            let (x, y) = even([-1.0, 1.0], [0.0, 1.0], PLACE, cell);
            let across = (x[1] - x[0]) / f64::from(PLACE.width * cell.0);
            let up = (y[1] - y[0]) / f64::from(PLACE.height * cell.1);
            assert!((across - up).abs() < 1e-12, "{cell:?}");
            // Nothing of what was asked for is lost, and its middle stays.
            assert!(x[0] <= -1.0 && x[1] >= 1.0 && y[0] <= 0.0 && y[1] >= 1.0);
            assert!((x[0] + x[1]).abs() < 1e-12 && (y[0] + y[1] - 1.0).abs() < 1e-12);
        }
    }

    #[test]
    fn labels_go_where_ratatui_puts_them() {
        let labels: Vec<Label> = [(0.0, 1.0), (3.3, 0.7), (9.9, 0.0), (5.0, 1.2)]
            .into_iter()
            .map(|at| (at, "abc".to_string(), RED))
            .collect();
        let (x, y) = ([0.0, 10.0], [0.0, 1.0]);
        let mut ours = buffer();
        write(&mut ours, PLACE, x, y, &labels);
        let mut theirs = buffer();
        let canvas = BrailleCanvas::default().x_bounds(x).y_bounds(y);
        let canvas = canvas.paint(|ctx| {
            for (at, text, colour) in &labels {
                let text = ratatui::text::Span::styled(text.clone(), *colour);
                ctx.print(at.0, at.1, text);
            }
        });
        ratatui::widgets::Widget::render(canvas, PLACE, &mut theirs);
        assert_eq!(ours, theirs);
    }
}
