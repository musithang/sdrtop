// SPDX-License-Identifier: GPL-3.0-or-later
// Copyright (C) 2026 MusiThang <viktor.laszlo92@protonmail.com>

//! The waterfall grid as a picture: the same rows, read through the same
//! [`Columns`] and coloured by the same scale as the half-blocks of
//! [`super::cells`], with a column to a pixel and four rows to a cell.

use std::collections::VecDeque;
use std::hash::{DefaultHasher, Hash, Hasher};

use super::cells::{band_max, Columns};
use crate::state::WaterfallRow;
use crate::ui::picture::{rgb, Picture, Rows, Scale, STEPS};

/// The colours after the scale's own.
const CURSOR: u8 = STEPS as u8;
const EDGE: u8 = CURSOR + 1;

/// The picture's colours: the scale, the cursor's, the passband's edges'.
fn colours(scale: &Scale<'_>) -> Vec<[u8; 3]> {
    let mut colours = scale.colours();
    let hottest = colours[STEPS - 1];
    colours.push(rgb(scale.theme.value_hi).unwrap_or(hottest));
    colours.push(rgb(scale.theme.border_focused).unwrap_or(hottest));
    colours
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
    let mut picture = Picture::new(wide, high, colours(scale))?;
    // A hair on a small cell, still seen on a large one.
    let thick = (layout.cell() / 16).max(1);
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
        .take(high.div_ceil(layout.row()))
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
        for y in i * layout.row()..((i + 1) * layout.row()).min(high) {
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
    colours(scale).hash(&mut h);
    h.finish()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::state::{BinAxis, WaterfallPalette};
    use std::sync::Arc;
    use std::time::Instant;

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
    fn a_signal_narrower_than_a_cell_is_drawn_as_narrow_as_it_is() {
        let theme = theme();
        let mut row = vec![-120.0f32; 700];
        row[350] = 0.0;
        row[353] = 0.0;
        let p = paint(
            (700, 34),
            Rows::pixels(17),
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
            Rows::pixels(17),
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
            Rows::pixels(17),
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
