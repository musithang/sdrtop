// SPDX-License-Identifier: GPL-3.0-or-later
// Copyright (C) 2026 MusiThang <viktor.laszlo92@protonmail.com>

//! What every picture of levels over time shares: the colour scale cut to
//! steps, and how rows of history are laid over cells.

use ratatui::style::Color;

use super::Picture;
use crate::palette::{magnitude_to_color_palette, ColorDepth};
use crate::state::WaterfallPalette;

/// Steps the colour scale is cut to. More of them make a larger picture to
/// send, and are not told apart.
pub const STEPS: usize = 64;

/// Rows of history in a cell of a picture.
const ROWS_A_CELL: usize = 4;

/// How the history's rows are laid over the grid's height: how tall a cell
/// is and how tall a row, in one unit, whatever it is.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Rows {
    cell: usize,
    row: usize,
}

impl Rows {
    /// Half-blocks: two rows to a cell.
    pub const HALVES: Self = Self { cell: 2, row: 1 };
    /// Whole characters: a row to a cell.
    pub const WHOLE: Self = Self { cell: 1, row: 1 };

    /// A picture's, in pixels, under a cell this high. A row is a whole
    /// number of them, so every row is as thick as the next.
    pub fn pixels(cell: u16) -> Self {
        let cell = usize::from(cell).max(1);
        Self {
            cell,
            row: (cell / ROWS_A_CELL).max(1),
        }
    }

    /// How tall a cell is.
    pub fn cell(self) -> usize {
        self.cell
    }

    /// How tall a row is.
    pub fn row(self) -> usize {
        self.row
    }

    /// The rows it takes to fill `cells`.
    pub fn over(self, cells: u16) -> usize {
        (usize::from(cells) * self.cell).div_ceil(self.row)
    }

    /// The row at the top of a cell, counted from the grid's top.
    pub fn at(self, cell: usize) -> usize {
        cell * self.cell / self.row
    }

    /// The cells `rows` reach into.
    pub fn cells(self, rows: usize) -> usize {
        (rows * self.row).div_ceil(self.cell)
    }
}

/// What the colours stand for.
pub struct Scale<'a> {
    pub db_min: f32,
    pub db_max: f32,
    pub palette: WaterfallPalette,
    pub theme: &'a crate::Theme,
}

impl Scale<'_> {
    /// The step a level is drawn in; the lowest where nothing was measured,
    /// as the characters have it.
    pub fn step(&self, db: f32) -> u8 {
        let t = ((db - self.db_min) / (self.db_max - self.db_min)).clamp(0.0, 1.0);
        (t * (STEPS - 1) as f32).round() as u8
    }

    /// The colour of each step.
    pub fn colours(&self) -> Vec<[u8; 3]> {
        let of = |step: usize| {
            let t = step as f32 / (STEPS - 1) as f32;
            let db = self.db_min + (self.db_max - self.db_min) * t;
            // A picture brings its own colours, however few the text has.
            let depth = ColorDepth::TrueColor;
            rgb(magnitude_to_color_palette(
                db,
                self.db_min,
                self.db_max,
                depth,
                self.theme,
                self.palette,
            ))
            .unwrap_or([255; 3])
        };
        (0..STEPS).map(of).collect()
    }
}

/// A picture of `rows`, the newest first and from the top, each as many
/// indexes into `colours` as the picture is wide.
pub fn picture_of(
    (wide, high): (usize, usize),
    layout: Rows,
    colours: Vec<[u8; 3]>,
    rows: impl Iterator<Item = Vec<u8>>,
) -> Option<Picture> {
    let mut picture = Picture::new(wide, high, colours)?;
    for (i, row) in rows.take(high.div_ceil(layout.row)).enumerate() {
        for y in i * layout.row..((i + 1) * layout.row).min(high) {
            picture.line_mut(y)?.copy_from_slice(&row);
        }
    }
    Some(picture)
}

/// `None` for a colour only the terminal knows.
pub fn rgb(colour: Color) -> Option<[u8; 3]> {
    match colour {
        Color::Rgb(r, g, b) => Some([r, g, b]),
        _ => None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_cell_holds_two_rows_in_characters_and_four_in_pixels() {
        assert_eq!(Rows::HALVES.over(20), 40);
        assert_eq!(Rows::HALVES.at(7), 14);
        assert_eq!(Rows::HALVES.cells(3), 2);
        assert_eq!(Rows::WHOLE.over(20), 20);
        let foot = Rows::pixels(17);
        assert_eq!(foot, Rows { cell: 17, row: 4 });
        assert_eq!(foot.over(20), 85);
        assert_eq!(foot.at(1), 4);
        assert_eq!(foot.at(4), 17);
        assert_eq!(foot.cells(85), 20);
        assert_eq!(foot.cells(4), 1);
        assert_eq!(foot.cells(5), 2);
        // A cell too small to be cut in four still has rows.
        assert_eq!(Rows::pixels(3), Rows { cell: 3, row: 1 });
    }

    #[test]
    fn a_pixel_has_the_colour_the_characters_give_its_level() {
        let theme = crate::Theme::sdr();
        for palette in [WaterfallPalette::Classic, WaterfallPalette::Classic.next()] {
            let scale = Scale {
                db_min: -120.0,
                db_max: 0.0,
                palette,
                theme: &theme,
            };
            let colours = scale.colours();
            for db in (-130..=10).map(|n| n as f32).chain([f32::NEG_INFINITY]) {
                let drawn = colours[usize::from(scale.step(db))];
                let Color::Rgb(r, g, b) = magnitude_to_color_palette(
                    db,
                    -120.0,
                    0.0,
                    ColorDepth::TrueColor,
                    &theme,
                    palette,
                ) else {
                    panic!("no RGB");
                };
                for (a, b) in drawn.into_iter().zip([r, g, b]) {
                    // Half a step of the scale, at its steepest.
                    assert!(a.abs_diff(b) <= 14, "{db} dB: {a} and {b}");
                }
            }
        }
    }
}
