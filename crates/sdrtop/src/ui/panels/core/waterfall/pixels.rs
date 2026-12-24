// SPDX-License-Identifier: GPL-3.0-or-later
// Copyright (C) 2026 MusiThang <viktor.laszlo92@protonmail.com>

//! The waterfall grid as a picture: the same rows, read through the same
//! [`Columns`] and coloured by the same scale as the half-blocks of
//! [`super::cells`], with a column to a pixel and four rows to a cell.

use std::collections::VecDeque;
use std::hash::{DefaultHasher, Hash, Hasher};

use ratatui::style::Color;

use super::cells::{band_max, Columns};
use crate::palette::{magnitude_to_color_palette, ColorDepth};
use crate::state::{WaterfallPalette, WaterfallRow};
use crate::ui::picture::Picture;

/// Steps the colour scale is cut to. More of them make a larger picture to
/// send, and are not told apart.
const STEPS: usize = 64;
/// The colours after the scale's own.
const CURSOR: u8 = STEPS as u8;
const EDGE: u8 = CURSOR + 1;

/// Rows of history in a cell of a picture.
const ROWS_A_CELL: usize = 4;

/// How the history's rows are laid over the grid's height: how tall a cell
/// is and how tall a row, in one unit, whatever it is.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) struct Rows {
    cell: usize,
    row: usize,
}

impl Rows {
    /// Half-blocks: two rows to a cell.
    pub const HALVES: Self = Self { cell: 2, row: 1 };

    /// A picture's, in pixels, under a cell this high. A row is a whole
    /// number of them, so every row is as thick as the next.
    pub fn pixels(cell: u16) -> Self {
        let cell = usize::from(cell).max(1);
        Self {
            cell,
            row: (cell / ROWS_A_CELL).max(1),
        }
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
pub(super) struct Scale<'a> {
    pub db_min: f32,
    pub db_max: f32,
    pub palette: WaterfallPalette,
    pub theme: &'a crate::Theme,
}

impl Scale<'_> {
    /// The step a level is drawn in; the lowest where nothing was measured,
    /// as the characters have it.
    fn step(&self, db: f32) -> u8 {
        let t = ((db - self.db_min) / (self.db_max - self.db_min)).clamp(0.0, 1.0);
        (t * (STEPS - 1) as f32).round() as u8
    }

    /// The picture's colours: the scale, the cursor's, the passband's edges'.
    fn colours(&self) -> Vec<[u8; 3]> {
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
        let mut colours: Vec<_> = (0..STEPS).map(of).collect();
        let hottest = colours[STEPS - 1];
        colours.push(rgb(self.theme.value_hi).unwrap_or(hottest));
        colours.push(rgb(self.theme.border_focused).unwrap_or(hottest));
        colours
    }
}

/// `None` for a colour only the terminal knows.
fn rgb(colour: Color) -> Option<[u8; 3]> {
    match colour {
        Color::Rgb(r, g, b) => Some([r, g, b]),
        _ => None,
    }
}

/// Lines from the top of the picture to its foot, each at a share of the
/// width, 0 to 1.
#[derive(Default)]
pub(super) struct Marks {
    pub cursor: Option<f64>,
    /// The edges of the passband listened through.
    pub edges: Vec<f64>,
}

/// The picture, `wide` by `high` pixels. `columns_for_row` maps a row's bins
/// to as many columns as it is wide.
pub(super) fn paint(
    (wide, high): (usize, usize),
    layout: Rows,
    rows: &VecDeque<WaterfallRow>,
    columns_for_row: impl Fn(&WaterfallRow, usize) -> Option<Columns>,
    skip_data: usize,
    scale: &Scale<'_>,
    marks: &Marks,
) -> Option<Picture> {
    let mut picture = Picture::new(wide, high, scale.colours())?;
    // A hair on a small cell, still seen on a large one.
    let thick = (layout.cell / 16).max(1);
    let line = |at: f64| {
        let x = ((at * wide as f64) as usize).min(wide - 1);
        x..(x + thick).min(wide)
    };
    let mut pixels = vec![0u8; wide];
    // The bins under each pixel. Row after row they are the same, until one
    // measured elsewhere, so they are worked out only then.
    let mut under: Option<(Columns, Vec<(usize, usize)>)> = None;
    for (i, row) in rows
        .iter()
        .skip(skip_data)
        .take(high.div_ceil(layout.row))
        .enumerate()
    {
        match columns_for_row(row, wide) {
            Some(columns) => {
                if under.as_ref().is_none_or(|(known, _)| *known != columns) {
                    let ranges = (0..wide).map(|x| columns.range(x)).collect();
                    under = Some((columns, ranges));
                }
                let ranges = under.iter().flat_map(|(_, ranges)| ranges);
                for (pixel, &(lo, hi)) in pixels.iter_mut().zip(ranges) {
                    *pixel = scale.step(band_max(&row.1, lo, hi));
                }
            }
            None => pixels.fill(0),
        }
        for &at in &marks.edges {
            pixels[line(at)].fill(EDGE);
        }
        if let Some(at) = marks.cursor {
            pixels[line(at)].fill(CURSOR);
        }
        for y in i * layout.row..((i + 1) * layout.row).min(high) {
            picture.line_mut(y)?.copy_from_slice(&pixels);
        }
    }
    Some(picture)
}

/// A number for what [`paint`] would draw of the next `drawn` rows: the same
/// number, the same picture.
pub(super) fn version(
    drawn: usize,
    rows: &VecDeque<WaterfallRow>,
    window: (f64, f64),
    skip_data: usize,
    scale: &Scale<'_>,
    marks: &Marks,
) -> u64 {
    let mut h = DefaultHasher::new();
    let mut seen = rows.iter().skip(skip_data).take(drawn);
    // Rows only come in at the front and go at the back, so the first and
    // how many there are say which they are.
    seen.next().map(|r| r.0).hash(&mut h);
    seen.count().hash(&mut h);
    let shares = marks.cursor.iter().chain(&marks.edges);
    for n in [window.0, window.1].iter().chain(shares) {
        n.to_bits().hash(&mut h);
    }
    marks.cursor.is_some().hash(&mut h);
    [scale.db_min, scale.db_max].map(f32::to_bits).hash(&mut h);
    scale.colours().hash(&mut h);
    h.finish()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::state::BinAxis;
    use std::sync::Arc;
    use std::time::Instant;

    const LAYOUT: Rows = Rows { cell: 17, row: 4 };

    fn theme() -> crate::Theme {
        crate::Theme::sdr()
    }

    fn scale(theme: &crate::Theme) -> Scale<'_> {
        Scale {
            db_min: -120.0,
            db_max: 0.0,
            palette: WaterfallPalette::Classic,
            theme,
        }
    }

    fn history(rows: Vec<Vec<f32>>) -> VecDeque<WaterfallRow> {
        rows.into_iter()
            .map(|r| (Instant::now(), Arc::new(r), None))
            .collect()
    }

    fn whole(row: &WaterfallRow, cols: usize) -> Option<Columns> {
        let axis = BinAxis::FftBins;
        Some(Columns::new(
            axis.window(0, 1.0, row.1.len(), 1)?,
            cols,
            axis,
        ))
    }

    #[test]
    fn a_cell_holds_two_rows_in_characters_and_four_in_pixels() {
        assert_eq!(Rows::HALVES.over(20), 40);
        assert_eq!(Rows::HALVES.at(7), 14);
        assert_eq!(Rows::HALVES.cells(3), 2);
        let foot = Rows::pixels(17);
        assert_eq!(foot, LAYOUT);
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
        let theme = theme();
        for palette in [WaterfallPalette::Classic, WaterfallPalette::Classic.next()] {
            let scale = Scale {
                palette,
                ..scale(&theme)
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

    #[test]
    fn a_signal_narrower_than_a_cell_is_drawn_as_narrow_as_it_is() {
        let theme = theme();
        let mut row = vec![-120.0f32; 700];
        row[350] = 0.0;
        row[353] = 0.0;
        let p = paint(
            (700, 34),
            LAYOUT,
            &history(vec![row; 9]),
            whole,
            0,
            &scale(&theme),
            &Marks::default(),
        )
        .unwrap();
        for y in [0, 33] {
            let hot: Vec<_> = (0..700).filter(|&x| p.index_at(x, y) != 0).collect();
            assert_eq!(hot, [350, 353]);
        }
    }

    #[test]
    fn rows_lie_from_the_newest_down_each_as_thick() {
        let theme = theme();
        let levels = [-120.0f32, -60.0, 0.0];
        let rows = history(levels.iter().map(|&db| vec![db; 8]).collect());
        let p = paint(
            (8, 17),
            LAYOUT,
            &rows,
            whole,
            1,
            &scale(&theme),
            &Marks::default(),
        )
        .unwrap();
        let column: Vec<_> = (0..17).map(|y| p.index_at(3, y)).collect();
        assert_eq!(column[..4], [32; 4], "the second row, one scrolled past");
        assert_eq!(column[4..8], [63; 4]);
        assert_eq!(column[8..], [0; 9], "no history, the floor");
    }

    #[test]
    fn the_cursor_and_the_edges_are_lines_a_pixel_wide() {
        let theme = theme();
        let marks = Marks {
            cursor: Some(0.5),
            edges: vec![0.25, 1.0],
        };
        let p = paint(
            (100, 17),
            LAYOUT,
            &history(vec![vec![-120.0; 100]; 5]),
            whole,
            0,
            &scale(&theme),
            &marks,
        )
        .unwrap();
        for y in [0, 16] {
            let drawn: Vec<_> = (0..100)
                .map(|x| (x, p.index_at(x, y)))
                .filter(|&(_, c)| c != 0)
                .collect();
            assert_eq!(drawn, [(25, EDGE), (50, CURSOR), (99, EDGE)]);
        }
    }

    #[test]
    fn whatever_changes_the_picture_changes_its_number() {
        let theme = theme();
        let mut rows = history(vec![vec![-90.0; 8]; 6]);
        let of = |rows: &VecDeque<WaterfallRow>, skip, window, scale: &Scale<'_>, marks: &Marks| {
            version(5, rows, window, skip, scale, marks)
        };
        let still = Marks::default();
        let first = of(&rows, 0, (1e6, 2e6), &scale(&theme), &still);
        assert_eq!(first, of(&rows, 0, (1e6, 2e6), &scale(&theme), &still));
        let mut seen = vec![first];
        seen.push(of(&rows, 1, (1e6, 2e6), &scale(&theme), &still));
        seen.push(of(&rows, 4, (1e6, 2e6), &scale(&theme), &still));
        seen.push(of(&rows, 0, (1e6, 1e6), &scale(&theme), &still));
        seen.push(of(&rows, 0, (2e6, 2e6), &scale(&theme), &still));
        let narrower = Scale {
            db_max: -10.0,
            ..scale(&theme)
        };
        seen.push(of(&rows, 0, (1e6, 2e6), &narrower, &still));
        let amber = Scale {
            palette: WaterfallPalette::Classic.next(),
            ..scale(&theme)
        };
        seen.push(of(&rows, 0, (1e6, 2e6), &amber, &still));
        for (cursor, edges) in [(Some(0.5), vec![]), (None, vec![0.5])] {
            let marks = Marks { cursor, edges };
            seen.push(of(&rows, 0, (1e6, 2e6), &scale(&theme), &marks));
        }
        std::thread::sleep(std::time::Duration::from_millis(1));
        rows.push_front((Instant::now(), Arc::new(vec![-90.0; 8]), None));
        seen.push(of(&rows, 0, (1e6, 2e6), &scale(&theme), &still));
        let all = seen.len();
        seen.sort_unstable();
        seen.dedup();
        assert_eq!(seen.len(), all);
    }
}
