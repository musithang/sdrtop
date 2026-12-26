// SPDX-License-Identifier: GPL-3.0-or-later
// Copyright (C) 2026 MusiThang <viktor.laszlo92@protonmail.com>

//! A braille dot canvas with layers: two dots across and four down a cell,
//! every dot set with a priority and a colour.
//!
//! **One colour a cell, the most important dot's.** A braille cell has one
//! foreground, so when a coastline dot and a grid dot share a cell, the cell
//! is drawn in the colour of whichever was set with the higher priority, and
//! every dot of the cell is lit. The map sets land low, lines above it,
//! stations on top, so what matters wins the cell. On a canvas made with
//! [`Dots::parted`] the lesser dots are not lit there at all, so a line
//! crossing another keeps its own shape.
//!
//! **Or a picture.** A canvas [`Dots::fine`] keeps what it was asked to draw,
//! where it was asked and not at the nearest dot, and [`picture`] draws it in
//! pixels: the lesser first, so what matters is on top, and only where it is.

use ratatui::{buffer::Buffer, layout::Rect, style::Color};

use crate::ui::picture::{At, Canvas, Ink};

/// The bit of a braille cell for the dot at (`dx`, `dy`) inside it.
const BITS: [[u8; 2]; 4] = [[0x01, 0x08], [0x02, 0x10], [0x04, 0x20], [0x40, 0x80]];

#[derive(Clone, Copy, Default)]
struct Cell {
    bits: u8,
    priority: u8,
    color: Option<Color>,
}

/// A place marked on a canvas in pixels. In braille the caller writes a
/// character there.
#[derive(Clone, Copy)]
pub enum Mark {
    Disc,
    /// Less than a disc: a thing of the past.
    Small,
    /// A disc with nothing in it: not where it is but where it was.
    Hollow,
    /// A disc with a ring round it.
    Ringed,
    Diamond,
    /// Toward so many degrees, clockwise from the top.
    Arrow(f64),
}

enum Stroke {
    Dot(At),
    /// Through these, dashed so many dots on and so many off.
    Curve(Vec<At>, Option<(usize, usize)>),
    Mark(At, Mark),
}

pub struct Dots {
    cols: usize,
    rows: usize,
    cells: Vec<Cell>,
    parted: bool,
    /// For pixels: how many a dot is worth, and what is drawn, in order.
    grain: Option<(f64, f64)>,
    strokes: Vec<(u8, Stroke, Color)>,
}

impl Dots {
    /// A canvas of `cols` by `rows` cells: twice as many dots across, four
    /// times as many down.
    pub fn new(cols: usize, rows: usize) -> Self {
        Self {
            cols,
            rows,
            cells: vec![Cell::default(); cols * rows],
            parted: false,
            grain: None,
            strokes: Vec::new(),
        }
    }

    /// To be drawn in pixels where a dot is worth `grain` of them
    /// ([`Canvas::grain`]); with none, in braille.
    pub fn fine(mut self, grain: Option<(f64, f64)>) -> Self {
        self.grain = grain;
        self
    }

    /// A canvas where a cell shows its most important layer alone.
    pub fn parted(cols: usize, rows: usize) -> Self {
        Self {
            parted: true,
            ..Self::new(cols, rows)
        }
    }

    pub fn width(&self) -> usize {
        self.cols * 2
    }

    pub fn height(&self) -> usize {
        self.rows * 4
    }

    /// The dot that the point (`x`, `y`) is in; in pixels, the point.
    pub fn point(&mut self, (x, y): At, priority: u8, color: Color) {
        if self.grain.is_some() {
            self.strokes.push((priority, Stroke::Dot((x, y)), color));
        } else if x.is_finite() && y.is_finite() {
            self.set(x.floor() as i64, y.floor() as i64, priority, color);
        }
    }

    /// In pixels, a mark at a point; in braille nothing.
    pub fn mark(&mut self, at: At, mark: Mark, priority: u8, color: Color) {
        if self.grain.is_some() {
            self.strokes.push((priority, Stroke::Mark(at, mark), color));
        }
    }

    /// Light the dot at (`x`, `y`); outside the canvas, nothing.
    pub fn set(&mut self, x: i64, y: i64, priority: u8, color: Color) {
        if self.grain.is_some() {
            // The middle of the dot.
            let at = (x as f64 + 0.5, y as f64 + 0.5);
            self.strokes.push((priority, Stroke::Dot(at), color));
            return;
        }
        if x < 0 || y < 0 || x as usize >= self.width() || y as usize >= self.height() {
            return;
        }
        let (x, y) = (x as usize, y as usize);
        let cell = &mut self.cells[(y / 4) * self.cols + x / 2];
        if self.parted && cell.bits != 0 && priority != cell.priority {
            if priority < cell.priority {
                return;
            }
            cell.bits = 0;
        }
        cell.bits |= BITS[y % 4][x % 2];
        if cell.color.is_none() || priority >= cell.priority {
            cell.priority = priority;
            cell.color = Some(color);
        }
    }

    /// A line one dot wide through `points`, in dots: joined where they are
    /// apart, and with no doubled corner where it steps, so a slope reads as
    /// a stroke and not as a stair. `dash` is how many dots are lit and how
    /// many skipped, counted along the line; `None` draws it whole.
    pub fn curve(
        &mut self,
        points: impl IntoIterator<Item = (f64, f64)>,
        dash: Option<(usize, usize)>,
        priority: u8,
        color: Color,
    ) {
        if self.grain.is_some() {
            let points = points.into_iter().collect();
            let curve = Stroke::Curve(points, dash);
            self.strokes.push((priority, curve, color));
            return;
        }
        let mut line: Vec<(i64, i64)> = Vec::new();
        let mut last: Option<(f64, f64)> = None;
        for (x, y) in points {
            let (fx, fy) = last.unwrap_or((x, y));
            let steps = (x - fx).abs().max((y - fy).abs()).ceil().max(1.0) as usize;
            for i in 1..=steps {
                let t = i as f64 / steps as f64;
                let at = (
                    (fx + (x - fx) * t).round() as i64,
                    (fy + (y - fy) * t).round() as i64,
                );
                if line.last() == Some(&at) {
                    continue;
                }
                // A corner between two dots that touch diagonally is dropped.
                if let [.., a, b] = line[..] {
                    let corner = (b.0 == a.0 || b.1 == a.1) && (b.0 == at.0 || b.1 == at.1);
                    if corner && (at.0 - a.0).abs() == 1 && (at.1 - a.1).abs() == 1 {
                        line.pop();
                    }
                }
                line.push(at);
            }
            last = Some((x, y));
        }
        let (on, off) = dash.unwrap_or((1, 0));
        for (i, (x, y)) in line.into_iter().enumerate() {
            if i % (on + off) < on {
                self.set(x, y, priority, color);
            }
        }
    }

    /// Whether any dot of cell (`col`, `row`) is lit.
    #[cfg(test)]
    pub fn lit(&self, col: usize, row: usize) -> bool {
        col < self.cols && row < self.rows && self.cells[row * self.cols + col].bits != 0
    }

    /// Draw into `area` from its top left; cells with no dot are left as
    /// they are.
    pub fn render(&self, buf: &mut Buffer, area: Rect) {
        for row in 0..self.rows.min(area.height as usize) {
            for col in 0..self.cols.min(area.width as usize) {
                let c = self.cells[row * self.cols + col];
                let Some(color) = c.color.filter(|_| c.bits != 0) else {
                    continue;
                };
                let ch = char::from_u32(0x2800 + u32::from(c.bits)).unwrap_or(' ');
                buf[(area.x + col as u16, area.y + row as u16)]
                    .set_char(ch)
                    .set_fg(color);
            }
        }
    }
}

/// Whatever was asked of `layers`, each over the one before it, as one
/// picture over `area`, and all of it over what `under` draws, in dots from the
/// top left. `false` where they are to be rendered in braille. The marks'
/// names, and [`Canvas::labelled`] after them, are the caller's.
pub fn picture(
    layers: &[&Dots],
    buf: &mut Buffer,
    area: Rect,
    canvas: Option<&Canvas>,
    under: impl Fn(&mut dyn Ink),
) -> bool {
    let Some(canvas) = canvas.filter(|_| layers.iter().all(|d| d.grain.is_some())) else {
        return false;
    };
    let size = (f64::from(area.width) * 2.0, f64::from(area.height) * 4.0);
    canvas.plot(buf, area, [0.0, size.0], [size.1, 0.0], |ink| {
        under(ink);
        for dots in layers {
            let mut strokes: Vec<_> = dots.strokes.iter().collect();
            strokes.sort_by_key(|(priority, ..)| *priority);
            let grain = dots.grain.unwrap_or((1.0, 1.0));
            for (_, stroke, colour) in strokes {
                match stroke {
                    Stroke::Dot(at) if on(*at, size) => ink.dot(*at, *colour),
                    Stroke::Mark(at, mark) if on(*at, size) => {
                        mark.draw(ink, *at, grain, *colour);
                    }
                    Stroke::Curve(points, dash) => curve(ink, points, *dash, size, *colour),
                    _ => {}
                }
            }
        }
    })
}

fn on(at: At, size: (f64, f64)) -> bool {
    (0.0..=size.0).contains(&at.0) && (0.0..=size.1).contains(&at.1)
}

/// The curve's pieces that are on the canvas, broken by its dash.
fn curve(
    ink: &mut dyn Ink,
    points: &[At],
    dash: Option<(usize, usize)>,
    size: (f64, f64),
    colour: Color,
) {
    if let [only] = points {
        if on(*only, size) {
            ink.dot(*only, colour);
        }
    }
    let mut gone = 0.0;
    for w in points.windows(2) {
        let (a, b) = (w[0], w[1]);
        let long = (b.0 - a.0).abs().max((b.1 - a.1).abs());
        // The part of the way on the canvas, and off it nothing to dash.
        if let Some((from, to)) = clip(a, b, size) {
            let at = |t: f64| (a.0 + (b.0 - a.0) * t, a.1 + (b.1 - a.1) * t);
            match dash.filter(|_| long > 0.0) {
                None => ink.line(at(from), at(to), colour),
                Some((lit, off)) => {
                    let (lit, all) = (lit as f64, (lit + off) as f64);
                    let mut start = ((gone + from * long) / all).floor() * all;
                    while start < gone + to * long {
                        let part = |v: f64| ((v - gone) / long).clamp(from, to);
                        let (p, q) = (part(start), part(start + lit));
                        if q > p {
                            ink.line(at(p), at(q), colour);
                        }
                        start += all;
                    }
                }
            }
        }
        gone += long;
    }
}

/// Which part of the way from `a` to `b` is on a canvas of `size`.
fn clip(a: At, b: At, size: (f64, f64)) -> Option<(f64, f64)> {
    let (mut from, mut to) = (0.0f64, 1.0f64);
    for (p, d, most) in [(a.0, b.0 - a.0, size.0), (a.1, b.1 - a.1, size.1)] {
        if !p.is_finite() || !d.is_finite() {
            return None;
        }
        if d == 0.0 {
            if !(0.0..=most).contains(&p) {
                return None;
            }
            continue;
        }
        let (s, t) = (-p / d, (most - p) / d);
        from = from.max(s.min(t));
        to = to.min(s.max(t));
    }
    (from <= to).then_some((from, to))
}

impl Mark {
    fn draw(self, ink: &mut dyn Ink, at: At, grain: (f64, f64), colour: Color) {
        // Sizes are for a cell 17 pixels high and grow with it.
        let size = grain.1 * 4.0 / 17.0;
        let off = |x: f64, y: f64| (x * size / grain.0, y * size / grain.1);
        let to = |x: f64, y: f64| {
            let (x, y) = off(x, y);
            (at.0 + x, at.1 + y)
        };
        // The background's colour, for a hole in a mark.
        let nothing = Color::Reset;
        match self {
            Mark::Disc => ink.disc(at, off(3.0, 3.0), colour),
            Mark::Small => ink.disc(at, off(1.5, 1.5), colour),
            Mark::Hollow => {
                ink.disc(at, off(4.0, 4.0), colour);
                ink.disc(at, off(2.0, 2.0), nothing);
            }
            Mark::Ringed => {
                ink.disc(at, off(7.0, 7.0), colour);
                ink.disc(at, off(5.0, 5.0), nothing);
                ink.disc(at, off(3.0, 3.0), colour);
            }
            Mark::Diamond => {
                for x in -10..=10 {
                    let x = f64::from(x) / 2.0;
                    let y = 5.0 - x.abs();
                    ink.line(to(x, -y), to(x, y), colour);
                }
            }
            Mark::Arrow(degrees) => {
                let (s, c) = degrees.to_radians().sin_cos();
                // So far ahead and so far to the right.
                let turned =
                    |ahead: f64, right: f64| to(ahead * s + right * c, right * s - ahead * c);
                for k in -8..=8 {
                    let right = f64::from(k) / 2.0;
                    ink.line(
                        turned(7.0, 0.0),
                        turned(-3.0 - right.abs() / 2.0, right),
                        colour,
                    );
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Everything drawn, as a list.
    #[derive(Default)]
    struct Seen(Vec<(char, At, At)>);

    impl Ink for Seen {
        fn line(&mut self, from: At, to: At, _: Color) {
            self.0.push(('l', from, to));
        }
        fn dot(&mut self, at: At, _: Color) {
            self.0.push(('d', at, at));
        }
        fn known(&mut self, _: u64, draw: &dyn Fn(&mut dyn Ink)) {
            draw(self);
        }
    }

    fn drawn(points: &[At], dash: Option<(usize, usize)>) -> Vec<(char, At, At)> {
        let mut seen = Seen::default();
        curve(&mut seen, points, dash, (20.0, 8.0), Color::Red);
        seen.0
    }

    #[test]
    fn in_pixels_a_curve_ends_at_the_edge_and_is_not_drawn_along_it() {
        assert_eq!(
            drawn(&[(10.0, 4.0), (30.0, 4.0)], None),
            [('l', (10.0, 4.0), (20.0, 4.0))]
        );
        assert_eq!(drawn(&[(25.0, 1.0), (30.0, 7.0)], None), []);
        assert_eq!(drawn(&[(-5.0, 9.0), (30.0, 9.0)], None), []);
        assert_eq!(drawn(&[(1.0, 1.0), (f64::NAN, 7.0)], None), []);
    }

    /// The dash goes on over a corner, and over what is off the canvas.
    #[test]
    fn in_pixels_a_dash_keeps_its_rhythm() {
        assert_eq!(
            drawn(&[(0.0, 0.0), (3.0, 0.0), (8.0, 0.0)], Some((2, 2))),
            [('l', (0.0, 0.0), (2.0, 0.0)), ('l', (4.0, 0.0), (6.0, 0.0)),]
        );
        assert_eq!(
            drawn(&[(-3.0, 0.0), (3.0, 0.0)], Some((2, 2))),
            [('l', (1.0, 0.0), (3.0, 0.0))]
        );
    }

    /// Everything of an arrow is behind its tip, whatever a dot is worth.
    #[test]
    fn an_arrow_points_the_way_it_is_told() {
        for (degrees, tip) in [(0.0, (0.0, -7.0)), (90.0, (7.0, 0.0)), (180.0, (0.0, 7.0))] {
            let grain = (3.5, 4.25);
            let mut seen = Seen::default();
            Mark::Arrow(degrees).draw(&mut seen, (50.0, 50.0), grain, Color::Red);
            for (_, from, _) in seen.0 {
                let off = ((from.0 - 50.0) * grain.0, (from.1 - 50.0) * grain.1);
                assert!((off.0 - tip.0).abs() < 1e-9 && (off.1 - tip.1).abs() < 1e-9);
            }
        }
    }

    #[test]
    fn dots_land_in_their_braille_bits() {
        let mut d = Dots::new(2, 1);
        d.set(0, 0, 1, Color::Red);
        d.set(1, 3, 1, Color::Red);
        d.set(3, 1, 1, Color::Blue);
        let mut buf = Buffer::empty(Rect::new(0, 0, 2, 1));
        d.render(&mut buf, Rect::new(0, 0, 2, 1));
        assert_eq!(buf[(0, 0)].symbol(), "\u{2881}");
        assert_eq!(buf[(1, 0)].symbol(), "\u{2810}");
        assert_eq!(buf[(1, 0)].fg, Color::Blue);
    }

    #[test]
    fn the_higher_priority_dot_colours_the_cell() {
        let mut d = Dots::new(1, 1);
        d.set(0, 0, 5, Color::Yellow);
        d.set(1, 1, 1, Color::Gray);
        let mut buf = Buffer::empty(Rect::new(0, 0, 1, 1));
        d.render(&mut buf, Rect::new(0, 0, 1, 1));
        assert_eq!(buf[(0, 0)].fg, Color::Yellow);
        assert_eq!(buf[(0, 0)].symbol(), "\u{2811}");
    }

    #[test]
    fn a_parted_cell_shows_its_top_layer_alone() {
        let mut d = Dots::parted(1, 1);
        d.set(0, 0, 1, Color::Gray);
        d.set(1, 1, 5, Color::Yellow);
        d.set(0, 3, 1, Color::Gray);
        let mut buf = Buffer::empty(Rect::new(0, 0, 1, 1));
        d.render(&mut buf, Rect::new(0, 0, 1, 1));
        assert_eq!(buf[(0, 0)].symbol(), "\u{2810}");
    }

    /// A shallow slope given as far-apart points: one dot in every column,
    /// none missing and none doubled.
    #[test]
    fn a_curve_is_whole_and_one_dot_wide() {
        let mut d = Dots::new(10, 3);
        d.curve([(0.0, 0.0), (9.0, 4.0), (19.0, 11.0)], None, 1, Color::Red);
        let lit: u32 = d.cells.iter().map(|c| c.bits.count_ones()).sum();
        assert_eq!(lit, 20);
    }

    #[test]
    fn a_dashed_curve_keeps_its_rhythm() {
        let mut d = Dots::new(5, 1);
        d.curve(
            [(0.0, 0.0), (1.0, 0.0), (9.0, 0.0)],
            Some((2, 3)),
            1,
            Color::Red,
        );
        let lit: Vec<usize> = (0..5).filter(|&c| d.lit(c, 0)).collect();
        assert_eq!(lit, [0, 2, 3]);
    }

    #[test]
    fn outside_the_canvas_is_ignored() {
        let mut d = Dots::new(1, 1);
        d.set(-1, 0, 1, Color::Red);
        d.set(2, 0, 1, Color::Red);
        d.set(0, 4, 1, Color::Red);
        assert!(!d.lit(0, 0));
    }
}
