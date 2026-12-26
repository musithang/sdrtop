// SPDX-License-Identifier: GPL-3.0-or-later
// Copyright (C) 2026 MusiThang <viktor.laszlo92@protonmail.com>

//! What a plot is drawn with, whether it comes out in dots of characters or
//! in pixels.
//!
//! A plot says what it draws in its own units through [`Ink`], once.
//! ratatui's canvas takes it to braille dots, a [`Sheet`] to the pixels of a
//! [`Picture`], so the two cannot come to show different things.

use ratatui::style::Color;
use ratatui::widgets::canvas::{Context, Line, Points};

use super::{rgb, Picture, MAX_COLOURS};

/// A point in the plot's own units.
pub type At = (f64, f64);

pub trait Ink {
    fn line(&mut self, from: At, to: At, colour: Color);
    fn dot(&mut self, at: At, colour: Color);

    /// A point to be read by itself, larger than a dot where there is room.
    fn mark(&mut self, at: At, colour: Color) {
        self.dot(at, colour);
    }

    /// Everything between two corners. In characters, which are too coarse
    /// for its sides, a line up its middle.
    fn block(&mut self, from: At, to: At, colour: Color) {
        let x = (from.0 + to.0) / 2.0;
        self.line((x, from.1), (x, to.1), colour);
    }

    /// Everything within `reach` of `at`, given across and up. In characters
    /// the point alone.
    fn disc(&mut self, at: At, _reach: At, colour: Color) {
        self.dot(at, colour);
    }

    /// What `draw` draws, the same whenever `id` is: a part with a great many
    /// strokes is known by its number and not looked through.
    fn known(&mut self, id: u64, draw: &dyn Fn(&mut dyn Ink));

    /// What follows covers whole characters of what went before. Pixels
    /// cover each other as they are.
    fn layer(&mut self) {}
}

impl Ink for Context<'_> {
    fn line(&mut self, from: At, to: At, colour: Color) {
        self.draw(&Line {
            x1: from.0,
            y1: from.1,
            x2: to.0,
            y2: to.1,
            color: colour,
        });
    }

    fn dot(&mut self, at: At, colour: Color) {
        self.draw(&Points {
            coords: &[at],
            color: colour,
        });
    }

    fn known(&mut self, _id: u64, draw: &dyn Fn(&mut dyn Ink)) {
        draw(self);
    }

    fn layer(&mut self) {
        Context::layer(self);
    }
}

/// A plot's units on so many pixels.
#[derive(Clone, Copy)]
pub(super) struct Units {
    /// Pixels across and down.
    pub size: (usize, usize),
    pub x: [f64; 2],
    pub y: [f64; 2],
}

impl Units {
    fn across(&self, x: f64) -> Option<usize> {
        place(x, self.x, self.size.0)
    }

    /// A length across and one up, in pixels.
    pub fn long(&self, of: At) -> (f64, f64) {
        let pixels = |v: f64, over: [f64; 2], all: usize| {
            (v / (over[1] - over[0])).abs() * (all.max(1) - 1) as f64
        };
        (
            pixels(of.0, self.x, self.size.0),
            pixels(of.1, self.y, self.size.1),
        )
    }

    /// Counted from the top left.
    pub fn pixel(&self, at: At) -> Option<(usize, usize)> {
        let up = place(at.1, self.y, self.size.1)?;
        Some((self.across(at.0)?, self.size.1 - 1 - up))
    }
}

/// A picture with units: `x` from its left edge to its right one, `y` from
/// its foot up.
pub struct Sheet {
    picture: Picture,
    /// The colours in use, as they were asked for. The first is the paper.
    known: Vec<Color>,
    units: Units,
    /// How many pixels wide a line is: a hair on a small cell, still seen on
    /// a large one.
    thick: usize,
    /// How far a mark reaches from its middle.
    reach: usize,
}

impl Sheet {
    /// An empty sheet of `paper`, `size` pixels, on cells `cell` pixels high.
    pub fn new(
        size: (usize, usize),
        cell: u16,
        paper: [u8; 3],
        x: [f64; 2],
        y: [f64; 2],
    ) -> Option<Self> {
        Some(Self {
            picture: Picture::new(size.0, size.1, vec![paper])?,
            known: vec![Color::Reset],
            units: Units { size, x, y },
            thick: usize::from(cell / 16).max(1),
            reach: usize::from(cell / 5).max(1),
        })
    }

    pub fn picture(self) -> Picture {
        self.picture
    }

    /// Everything between two places across, from top to foot.
    pub fn pane(&mut self, from: f64, to: f64, colour: Color) {
        let (Some(a), Some(b)) = (self.units.across(from), self.units.across(to)) else {
            return;
        };
        let index = self.index(colour);
        let wide = self.picture.width;
        for line in self.picture.pixels.chunks_exact_mut(wide) {
            line[a.min(b)..=a.max(b)].fill(index);
        }
    }

    /// A line along the sheet's sides, broken.
    pub fn dashes(&mut self, from: At, to: At, colour: Color) {
        let (Some(a), Some(b)) = (self.units.pixel(from), self.units.pixel(to)) else {
            return;
        };
        let index = self.index(colour);
        let dash = 4 * self.thick;
        for (i, (x, y)) in steps(a, b).enumerate() {
            if (i / dash).is_multiple_of(2) {
                self.stamp(x, y, self.thick, index);
            }
        }
    }

    /// A disc reaching so many pixels across and up.
    fn round(&mut self, at: At, reach: (f64, f64), colour: Color) {
        let Some((x, y)) = self.units.pixel(at) else {
            return;
        };
        let index = self.index(colour);
        let (wide, high) = self.units.size;
        let down = reach.1.round() as usize;
        for line in y.saturating_sub(down)..=(y + down).min(high - 1) {
            // Half a pixel more, or it has corners.
            let off = line.abs_diff(y) as f64 / (reach.1 + 0.5);
            let half = ((1.0 - off * off).max(0.0).sqrt() * (reach.0 + 0.5)) as usize;
            let ends = x.saturating_sub(half)..=(x + half).min(wide - 1);
            self.picture.pixels[line * wide..][ends].fill(index);
        }
    }

    /// The colour's number, a new one while there is room for it. After that
    /// it is the last one there was room for.
    fn index(&mut self, colour: Color) -> u8 {
        let at = self.known.iter().rposition(|&c| c == colour);
        let at = at.unwrap_or_else(|| {
            if self.known.len() < MAX_COLOURS {
                self.known.push(colour);
                // Only a terminal's own colours have no parts to give.
                self.picture.colours.push(rgb(colour).unwrap_or([160; 3]));
            }
            self.known.len() - 1
        });
        at as u8
    }

    /// A square of `side` pixels, its middle at (`x`, `y`), kept on the sheet.
    fn stamp(&mut self, x: usize, y: usize, side: usize, index: u8) {
        let (wide, high) = (self.picture.width, self.picture.height);
        let from = |at: usize, all: usize| (at.saturating_sub(side / 2)).min(all - side.min(all));
        let (x, y) = (from(x, wide), from(y, high));
        for line in y..(y + side).min(high) {
            let start = line * wide + x;
            self.picture.pixels[start..start + side.min(wide)].fill(index);
        }
    }
}

impl Ink for Sheet {
    fn line(&mut self, from: At, to: At, colour: Color) {
        let (Some(a), Some(b)) = (self.units.pixel(from), self.units.pixel(to)) else {
            return;
        };
        let index = self.index(colour);
        if a.1 == b.1 && self.thick == 1 {
            let start = a.1 * self.picture.width;
            self.picture.pixels[start + a.0.min(b.0)..=start + a.0.max(b.0)].fill(index);
            return;
        }
        for (x, y) in steps(a, b) {
            self.stamp(x, y, self.thick, index);
        }
    }

    /// Twice as wide as a line, or it would not be seen for the lines.
    fn dot(&mut self, at: At, colour: Color) {
        if let Some((x, y)) = self.units.pixel(at) {
            let index = self.index(colour);
            self.stamp(x, y, 2 * self.thick, index);
        }
    }

    /// A disc.
    fn mark(&mut self, at: At, colour: Color) {
        let reach = self.reach as f64;
        self.round(at, (reach, reach), colour);
    }

    fn disc(&mut self, at: At, reach: At, colour: Color) {
        self.round(at, self.units.long(reach), colour);
    }

    fn known(&mut self, _id: u64, draw: &dyn Fn(&mut dyn Ink)) {
        draw(self);
    }

    fn block(&mut self, from: At, to: At, colour: Color) {
        let (Some(a), Some(b)) = (self.units.pixel(from), self.units.pixel(to)) else {
            return;
        };
        let index = self.index(colour);
        for line in a.1.min(b.1)..=a.1.max(b.1) {
            let start = line * self.picture.width;
            self.picture.pixels[start + a.0.min(b.0)..=start + a.0.max(b.0)].fill(index);
        }
    }
}

/// `colour` thinned with the paper, for the body under a bright top. A
/// terminal's own colour has no parts to mix and stays as it is.
pub fn faded(colour: Color, paper: [u8; 3]) -> Color {
    let Some(ink) = rgb(colour) else {
        return colour;
    };
    let [r, g, b] =
        [0, 1, 2].map(|i| ((u16::from(ink[i]) * 2 + u16::from(paper[i]) * 3) / 5) as u8);
    Color::Rgb(r, g, b)
}

/// The ground under `heights`, one to each step across from 0, thinned down to
/// `foot` with its top drawn on it. For pixels, a height to each.
pub fn ground(
    ink: &mut dyn Ink,
    heights: &[f32],
    foot: f32,
    paper: [u8; 3],
    colour: impl Fn(usize) -> Color,
) {
    let at = |i: usize| (i as f64, f64::from(heights[i]));
    for i in 0..heights.len() {
        let foot = (i as f64, f64::from(foot));
        ink.block(foot, at(i), faded(colour(i), paper));
    }
    for i in 0..heights.len() {
        ink.line(at(i.saturating_sub(1)), at(i), colour(i));
    }
}

/// The pixel of `all` that `v` falls on, the ends of `over` being the first
/// and the last. What is outside is put at the end it is past; `None` for no
/// number at all.
fn place(v: f64, over: [f64; 2], all: usize) -> Option<usize> {
    let share = (v - over[0]) / (over[1] - over[0]);
    (!share.is_nan()).then(|| (share.clamp(0.0, 1.0) * (all - 1) as f64).round() as usize)
}

/// The pixels from one to another, each touching the next.
fn steps(a: (usize, usize), b: (usize, usize)) -> impl Iterator<Item = (usize, usize)> {
    let n = a.0.abs_diff(b.0).max(a.1.abs_diff(b.1)).max(1);
    let between = move |from: usize, to: usize, i: usize| {
        (from as f64 + (to as f64 - from as f64) * i as f64 / n as f64).round() as usize
    };
    (0..=n).map(move |i| (between(a.0, b.0, i), between(a.1, b.1, i)))
}

#[cfg(test)]
mod tests {
    use super::*;

    const RED: Color = Color::Rgb(255, 0, 0);
    const BLUE: Color = Color::Rgb(0, 0, 255);

    fn sheet(wide: usize, high: usize, cell: u16) -> Sheet {
        Sheet::new((wide, high), cell, [1, 2, 3], [0.0, 10.0], [-100.0, 0.0]).unwrap()
    }

    /// The sheet as rows of digits, the top one first.
    fn seen(s: Sheet) -> Vec<String> {
        let p = s.picture();
        (0..p.height)
            .map(|y| (0..p.width).map(|x| p.index_at(x, y).to_string()).collect())
            .collect()
    }

    #[test]
    fn a_line_goes_from_corner_to_corner() {
        let mut s = sheet(4, 4, 17);
        s.line((0.0, -100.0), (10.0, 0.0), RED);
        assert_eq!(seen(s), ["0001", "0010", "0100", "1000"]);
    }

    #[test]
    fn a_line_has_no_holes_however_steep() {
        for to in [(1.0, 0.0), (10.0, -80.0), (7.0, -3.0)] {
            let mut s = sheet(40, 60, 17);
            s.line((0.0, -100.0), to, RED);
            let rows = seen(s);
            let lit = |x: usize, y: usize| rows[y].as_bytes()[x] == b'1';
            let end = s_pixel(to);
            let mut at = (0, 59);
            while at != end {
                let next = [(at.0 + 1, at.1 - 1), (at.0, at.1 - 1), (at.0 + 1, at.1)];
                at = *next.iter().find(|&&(x, y)| x < 40 && lit(x, y)).unwrap();
            }
        }
        fn s_pixel(to: At) -> (usize, usize) {
            sheet(40, 60, 17).units.pixel(to).unwrap()
        }
    }

    #[test]
    fn what_is_off_the_sheet_is_drawn_at_its_edge() {
        let mut s = sheet(4, 3, 17);
        s.line((-5.0, 40.0), (99.0, 40.0), RED);
        s.dot((f64::NAN, 0.0), BLUE);
        assert_eq!(seen(s), ["1111", "0000", "0000"]);
    }

    #[test]
    fn a_large_cell_gets_thicker_lines() {
        for (cell, thick) in [(10, 1), (17, 1), (34, 2), (51, 3)] {
            let mut s = sheet(20, 20, cell);
            s.line((5.0, -100.0), (5.0, 0.0), RED);
            assert_eq!(seen(s)[10].matches('1').count(), thick, "{cell} px");
        }
    }

    #[test]
    fn a_dot_is_whole_in_every_corner() {
        for at in [(0.0, 0.0), (10.0, 0.0), (0.0, -100.0), (10.0, -100.0)] {
            let mut s = sheet(9, 9, 17);
            s.dot(at, RED);
            assert_eq!(seen(s).concat().matches('1').count(), 4, "{at:?}");
        }
    }

    #[test]
    fn a_pane_is_under_what_is_drawn_after_it() {
        let mut s = sheet(6, 2, 17);
        s.pane(2.0, 6.0, BLUE);
        s.line((0.0, 0.0), (10.0, 0.0), RED);
        assert_eq!(seen(s), ["222222", "011100"]);
    }

    #[test]
    fn a_mark_is_a_disc_and_cut_at_the_edge() {
        let mut s = sheet(11, 11, 17);
        s.mark((5.0, -50.0), RED);
        let rows = seen(s);
        let wide: Vec<usize> = rows.iter().map(|r| r.matches('1').count()).collect();
        assert_eq!(wide, [0, 0, 3, 5, 7, 7, 7, 5, 3, 0, 0]);
        let mut s = sheet(11, 11, 17);
        s.mark((0.0, 0.0), RED);
        assert_eq!(seen(s)[0], "11110000000");
    }

    #[test]
    fn the_ground_is_thin_under_a_bright_top() {
        let mut s = Sheet::new((3, 3), 17, [0; 3], [0.0, 2.0], [0.0, 2.0]).unwrap();
        ground(&mut s, &[0.0, 1.0, 2.0], 0.0, [0; 3], |_| RED);
        // 1 is the body, 2 its top.
        assert_eq!(seen(s), ["002", "021", "211"]);
        assert_eq!(faded(RED, [0; 3]), Color::Rgb(102, 0, 0));
        assert_eq!(faded(Color::Red, [0; 3]), Color::Red);
    }

    #[test]
    fn a_block_is_filled_from_corner_to_corner() {
        let mut s = sheet(6, 3, 17);
        s.block((2.0, -100.0), (6.0, -50.0), RED);
        assert_eq!(seen(s), ["000000", "011100", "011100"]);
    }

    /// A picture has room for so many colours; the rest is not lost.
    /// As high as wide, though the way to dots and back loses a hair.
    #[test]
    fn a_disc_is_round() {
        let mut s = Sheet::new((41, 41), 17, [0; 3], [0.0, 7.0], [0.0, 7.0]).expect("a sheet");
        let (across, up) = s.units.long((1.0, 1.0));
        s.disc((3.5, 3.5), (2.999 / across, 2.999 / up), RED);
        let red = |x: usize, y: usize| s.picture.pixels[y * 41 + x] != 0;
        for k in 0..41 {
            for j in 0..41 {
                assert_eq!(red(k, j), red(j, k), "{k},{j}");
            }
        }
        assert!(red(20, 17) && !red(20, 16));
    }

    #[test]
    fn there_is_no_running_out_of_colours() {
        let mut s = sheet(300, 1, 17);
        for i in 0..300u16 {
            let colour = Color::Rgb((i % 256) as u8, (i / 256) as u8, 9);
            let x = f64::from(i) * 10.0 / 299.0;
            s.line((x, 0.0), (x, 0.0), colour);
        }
        let p = s.picture();
        assert_eq!(p.colours.len(), 256);
        assert_eq!(p.index_at(299, 0), 255);
    }
}
