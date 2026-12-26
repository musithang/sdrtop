// SPDX-License-Identifier: GPL-3.0-or-later
// Copyright (C) 2026 MusiThang <viktor.laszlo92@protonmail.com>

//! The canvas, braille or a picture in pixels: filled body, top edge, cursor
//! glow - in that order, so each layer sits over the one before it.

use std::hash::{DefaultHasher, Hash, Hasher};

use ratatui::{
    buffer::Buffer, layout::Rect, style::Color, widgets::canvas::Canvas as BrailleCanvas, Frame,
};

use super::scale::Gradient;
use crate::ui::picture::{Canvas, Ink, Sheet};

/// What is drawn: the sweep across the plot, and the cursor's place on it.
pub(super) struct Trace<'a> {
    pub body: &'a [f32],
    pub cursor: Option<(f64, Color)>,
    pub y_min: f32,
    pub y_max: f32,
}

impl Trace<'_> {
    fn x(&self) -> [f64; 2] {
        [0.0, (self.body.len() as f64 - 1.0).max(0.0)]
    }

    fn y(&self) -> [f64; 2] {
        [self.y_min as f64, self.y_max as f64]
    }

    pub(super) fn draw(
        &self,
        f: &mut Frame,
        area: Rect,
        canvas: Option<&Canvas>,
        theme: &crate::Theme,
    ) {
        if canvas.is_some_and(|c| self.pictured(f.buffer_mut(), area, c, theme)) {
            return;
        }
        let gradient = Gradient::new(area.height as usize, self.y_min, self.y_max, theme);
        f.render_widget(
            BrailleCanvas::default()
                .x_bounds(self.x())
                .y_bounds(self.y())
                .paint(|ctx| self.ink(ctx, &gradient)),
            area,
        );
    }

    fn pictured(
        &self,
        buf: &mut Buffer,
        area: Rect,
        canvas: &Canvas,
        theme: &crate::Theme,
    ) -> bool {
        let (Some((_, cell)), Some(paper)) = (canvas.offers(area, buf.area), canvas.paper()) else {
            return false;
        };
        let mut version = DefaultHasher::new();
        for v in self.body.iter().chain([&self.y_min, &self.y_max]) {
            v.to_bits().hash(&mut version);
        }
        let cursor = self.cursor.map(|(x, colour)| (x.to_bits(), colour));
        (cursor, paper).hash(&mut version);
        Gradient::in_pixels(2, self.y_min, self.y_max, theme)
            .edge_at(self.y_max)
            .hash(&mut version);
        canvas.take(buf, area, version.finish(), |wide, high| {
            let mut sheet = Sheet::new((wide, high), cell, paper, self.x(), self.y())?;
            let gradient = Gradient::in_pixels(high, self.y_min, self.y_max, theme);
            self.ink(&mut sheet, &gradient);
            Some(sheet.picture())
        })
    }

    fn ink(&self, ink: &mut impl Ink, gradient: &Gradient) {
        let body = self.body;
        // 1. Filled body. One horizontal run per band step, so a plateau
        // costs one line rather than one per column.
        for step in 0..gradient.steps() {
            let level = gradient.level(step);
            let color = gradient.body(step);
            let mut i = 0usize;
            while i < body.len() {
                if body[i] >= level {
                    let start = i;
                    while i < body.len() && body[i] >= level {
                        i += 1;
                    }
                    let (from, to) = (start as f64, (i - 1) as f64);
                    ink.line((from, level as f64), (to, level as f64), color);
                } else {
                    i += 1;
                }
            }
        }
        // 2. Crisp top edge, coloured by the mean height of the segment.
        for i in 1..body.len() {
            let (y0, y1) = (body[i - 1], body[i]);
            let (from, to) = (((i - 1) as f64, y0 as f64), (i as f64, y1 as f64));
            ink.line(from, to, gradient.edge_at((y0 + y1) * 0.5));
        }
        // 3. Cursor glow: a full-height column, drawn last so it is not
        // buried under the fill.
        if let Some((x, color)) = self.cursor {
            ink.line((x, self.y_min as f64), (x, self.y_max as f64), color);
        }
    }
}
