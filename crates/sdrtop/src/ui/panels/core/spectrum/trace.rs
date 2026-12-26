// SPDX-License-Identifier: GPL-3.0-or-later
// Copyright (C) 2026 MusiThang <viktor.laszlo92@protonmail.com>

//! The trace itself: the canvas the spectrum is drawn on, a braille dot matrix
//! or a picture in pixels, both from the same layers.
//!
//! ratatui's `Canvas` rasterises every shape onto a 2x4 braille dot grid per
//! cell, which is what gives the phosphor dot-matrix instrument look at a
//! density that does not change with terminal size.
//!
//! The layers are drawn back to front, and the order is the whole design:
//! graticule, hold ghost, filled body, live edge, peak hold, reference lines,
//! then the full-height rules (markers, OBW, cursor) last so nothing buries the
//! thing the user placed by hand.

use std::hash::{DefaultHasher, Hash, Hasher};
use std::sync::Arc;

use ratatui::{
    buffer::Buffer, layout::Rect, style::Color, widgets::canvas::Canvas as BrailleCanvas, Frame,
};

use crate::palette::{magnitude_to_color_themed, ColorDepth};
use crate::state::SpectrumStyle;
use crate::ui::picture::{Canvas, Ink, Sheet, STEPS};

use super::scale::dim;
use super::view::SpectrumView;

/// The dB window and the per-dot-row colour bands derived from it.
///
/// Colour depends **only** on vertical position, never on the fluctuating
/// per-bin dB, so the trace can never flicker in colour frame to frame. One
/// band per braille dot-row gives a gap-free fill.
pub(super) struct Vertical {
    pub min: f32,
    pub max: f32,
    pub span: f32,
    steps: usize,
    band_y: Vec<f32>,
    /// The soft glowing body.
    band_dim: Vec<Color>,
    /// The crisp full-brightness top edge.
    band_bright: Vec<Color>,
}

impl Vertical {
    pub fn new(min: f32, max: f32, canvas_height: u16, theme: &crate::Theme) -> Self {
        let steps = (canvas_height as usize * 4).clamp(1, 512);
        Self::of(min, max, steps, steps, ColorDepth::detect(), theme)
    }

    /// For a picture this many pixels high: a band to a line of them, in no
    /// more colours than a picture has room for.
    fn in_pixels(min: f32, max: f32, high: usize, theme: &crate::Theme) -> Self {
        let steps = high.max(1);
        let depth = ColorDepth::TrueColor;
        Self::of(min, max, steps, steps.min(STEPS), depth, theme)
    }

    fn of(
        min: f32,
        max: f32,
        steps: usize,
        shades: usize,
        depth: ColorDepth,
        theme: &crate::Theme,
    ) -> Self {
        let span = (max - min).max(1e-3);
        let frac_of = |s: usize| {
            if steps > 1 {
                s as f32 / (steps - 1) as f32
            } else {
                0.0
            }
        };
        let height_color = |s: usize| {
            let last = (shades - 1).max(1) as f32;
            let frac = (frac_of(s) * last).round() / last;
            magnitude_to_color_themed(min + frac * span, min, max, depth, theme)
        };
        Self {
            min,
            max,
            span,
            steps,
            band_y: (0..steps).map(|s| min + frac_of(s) * span).collect(),
            band_dim: (0..steps).map(|s| dim(height_color(s), 0.45)).collect(),
            band_bright: (0..steps).map(height_color).collect(),
        }
    }

    /// How far *down* the window a level sits, `0.0` at the top edge and `1.0`
    /// at the bottom. The row-from-level conversion every annotation needs, so
    /// a label lands on the same row as the line it names.
    pub fn frac_down_to(&self, level: f32) -> f32 {
        ((self.max - level.clamp(self.min, self.max)) / self.span).clamp(0.0, 1.0)
    }
}

/// Which colour band a level falls in. The one place height becomes colour, so
/// the body, the live edge and the scatter dots can never disagree.
fn band_of(level: f32, min: f32, span: f32, steps: usize) -> usize {
    let frac = ((level - min) / span).clamp(0.0, 1.0);
    ((frac * (steps - 1) as f32) as usize).min(steps - 1)
}

/// One marker's vertical rules: the marker itself and its channel-bandwidth
/// edges, in canvas x. Any of the three may be off-screen.
pub(super) struct MarkerRules {
    pub x: Option<f64>,
    pub bw_lo: Option<f64>,
    pub bw_hi: Option<f64>,
}

/// The full-height vertical rules drawn over the trace.
pub(super) struct Rules {
    pub markers: Vec<MarkerRules>,
    /// Occupied-bandwidth band edges, `lab_signal` only.
    pub obw: (Option<f64>, Option<f64>),
    pub cursor: Option<f64>,
}

/// The lab "instrument mode" ghosts: a captured baseline trace and a set
/// reference level. Both are `None` outside a `lab_*` preset.
pub(super) struct LabGhosts {
    pub trace: Option<Arc<Vec<f32>>>,
    pub ref_dbfs: Option<f64>,
}

/// Colours the paint closure needs. Resolved up front because the closure
/// cannot borrow the theme.
struct Palette {
    grid: Color,
    hold: Color,
    peak_hold: Color,
    noise_floor: Color,
    cal: Color,
    ref_line: Color,
    marker: Color,
    channel_bw: Color,
    obw: Color,
    cursor: Color,
}

impl Palette {
    fn new(theme: &crate::Theme) -> Self {
        Self {
            // A faint reference grid, like a spectrum-analyser screen.
            grid: theme.stale,
            // A soft dimmed phosphor, so the frozen snapshot reads as "past"
            // without competing with the live trace.
            hold: dim(theme.border_focused, 0.50),
            peak_hold: theme.peak_hold,
            noise_floor: theme.noise_floor,
            cal: theme.observer,
            ref_line: theme.value_hi,
            marker: theme.status_warn,
            channel_bw: theme.border_accent,
            obw: dim(theme.border_accent, 0.55),
            cursor: theme.value_hi,
        }
    }
}

/// Everything drawn over the trace, gathered so the orchestrator hands the
/// canvas one description of what goes on it rather than a parameter list.
pub(super) struct Layers {
    pub rules: Rules,
    pub ghosts: LabGhosts,
    pub style: SpectrumStyle,
    pub noise_floor: f32,
    pub glass: Glass,
}

fn series_segments(
    values: &[f32],
    tail_width: f64,
) -> impl Iterator<Item = (f64, f32, f64, f32)> + '_ {
    let joined = values
        .windows(2)
        .enumerate()
        .map(|(i, pair)| (i as f64, pair[0], (i + 1) as f64, pair[1]));
    // Extend the last FFT sample across its final interval
    let tail = values.last().filter(|_| tail_width > 0.0).map(|&last| {
        (
            (values.len() - 1) as f64,
            last,
            (values.len() - 1) as f64 + tail_width,
            last,
        )
    });
    joined.chain(tail)
}

/// Everything the trace is drawn from.
struct Trace<'a> {
    view: &'a SpectrumView,
    vert: &'a Vertical,
    layers: &'a Layers,
    pal: Palette,
}

/// Paint the trace and everything drawn on the canvas itself: a picture where
/// the terminal draws them, or else braille. Says whether it is a picture,
/// which then has the glass in it too.
pub(super) fn draw(
    f: &mut Frame,
    area: Rect,
    view: &SpectrumView,
    vert: &Vertical,
    layers: Layers,
    canvas: Option<&Canvas>,
    theme: &crate::Theme,
) -> bool {
    let trace = Trace {
        view,
        vert,
        layers: &layers,
        pal: Palette::new(theme),
    };
    if canvas.is_some_and(|c| trace.pictured(f.buffer_mut(), area, c, theme)) {
        return true;
    }
    f.render_widget(
        BrailleCanvas::default()
            .x_bounds([0.0, view.n().max(0.0)])
            .y_bounds([vert.min as f64, vert.max as f64])
            .paint(|ctx| trace.ink(ctx, vert)),
        area,
    );
    false
}

/// What lies behind the trace on a Listen screen, in canvas x and dB.
#[derive(Clone, Copy, Default)]
pub(super) struct Glass {
    /// The passband's two edges.
    pub pane: Option<(f64, f64)>,
    /// The level the squelch opens at.
    pub squelch: Option<f32>,
    /// The ends of the band.
    pub band: [Option<f64>; 2],
}

impl Trace<'_> {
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
        let glass = &self.layers.glass;
        let version = self.version(paper, theme);
        canvas.take(buf, area, version, |wide, high| {
            let (min, max) = (self.vert.min, self.vert.max);
            let x = [0.0, self.view.n().max(1.0)];
            let y = [min as f64, max as f64];
            let mut sheet = Sheet::new((wide, high), cell, paper, x, y)?;
            let edge = theme.border_default;
            for x in glass.band.into_iter().flatten() {
                sheet.dashes((x, y[1]), (x, y[0]), edge);
            }
            if let Some((a, b)) = glass.pane {
                sheet.pane(a, b, theme.passband());
                for x in [a, b] {
                    sheet.line((x, y[0]), (x, y[1]), edge);
                }
                if let Some(level) = glass.squelch {
                    let level = level.clamp(min, max) as f64;
                    sheet.dashes((a, level), (b, level), theme.value_hi);
                }
            }
            self.ink(&mut sheet, &Vertical::in_pixels(min, max, high, theme));
            Some(sheet.picture())
        })
    }

    /// A number for what the picture shows: the same number, the same picture.
    fn version(&self, paper: [u8; 3], theme: &crate::Theme) -> u64 {
        let glass = &self.layers.glass;
        let mut h = DefaultHasher::new();
        let mut level = |v: f32| v.to_bits().hash(&mut h);
        let held = self.view.held.as_deref();
        let baseline = self.layers.ghosts.trace.as_deref();
        for series in [
            Some(&*self.view.bins),
            Some(&*self.view.peaks),
            held,
            baseline,
        ] {
            // How long one is keeps it apart from the next.
            level(series.map_or(-1.0, |s| s.len() as f32));
            series.into_iter().flatten().for_each(|&v| level(v));
        }
        for v in [self.vert.min, self.vert.max, self.layers.noise_floor] {
            level(v);
        }
        let rules = &self.layers.rules;
        let places = rules
            .markers
            .iter()
            .flat_map(|m| [m.x, m.bw_lo, m.bw_hi])
            .chain([rules.obw.0, rules.obw.1, rules.cursor])
            .chain([self.layers.ghosts.ref_dbfs])
            .chain([glass.pane.map(|p| p.0), glass.pane.map(|p| p.1)])
            .chain(glass.band)
            .chain([glass.squelch.map(f64::from), Some(self.view.n())])
            .chain([Some(self.view.bin_end(0))]);
        for place in places {
            place.map(f64::to_bits).hash(&mut h);
        }
        self.layers.style.label().hash(&mut h);
        paper.hash(&mut h);
        // Every colour comes from the theme.
        let colours = [theme.passband(), theme.border_default, theme.value_hi];
        colours.hash(&mut h);
        [self.pal.grid, self.pal.hold, self.pal.peak_hold].hash(&mut h);
        [self.pal.noise_floor, self.pal.cal, self.pal.marker].hash(&mut h);
        [self.vert.band_bright[0], self.pal.obw].hash(&mut h);
        h.finish()
    }

    /// The layers, back to front, in the colours and the steps of `vert`.
    fn ink(&self, ink: &mut impl Ink, vert: &Vertical) {
        let Self {
            view, layers, pal, ..
        } = self;
        let (bins, peaks) = (&view.bins, &view.peaks);
        let style = layers.style;
        let n = view.n();
        let tail_width = view.bin_end(0);
        let (y_min, y_max) = (vert.min as f64, vert.max as f64);
        let (v_min, v_max) = (vert.min, vert.max);
        let bright_at = |level: f32| vert.band_bright[band_of(level, v_min, vert.span, vert.steps)];

        fn series(
            ink: &mut impl Ink,
            values: &[f32],
            tail_width: f64,
            (min, max): (f32, f32),
            colour: impl Fn(f32) -> Color,
        ) {
            for (x0, y0, x1, y1) in series_segments(values, tail_width) {
                let (y0, y1) = (y0.clamp(min, max), y1.clamp(min, max));
                let colour = colour((y0 + y1) * 0.5);
                ink.line((x0, y0 as f64), (x1, y1 as f64), colour);
            }
        }
        fn rule(ink: &mut impl Ink, x: Option<f64>, (min, max): (f64, f64), colour: Color) {
            if let Some(x) = x {
                ink.line((x, min), (x, max), colour);
            }
        }
        fn level_line(ink: &mut impl Ink, y: f64, n: f64, colour: Color) {
            ink.line((0.0, y), (n, y), colour);
        }
        let window = (v_min, v_max);
        let height = (y_min, y_max);

        // 0. Graticule - the dB and frequency reference grid, drawn first
        //    so only the parts above the signal show through.
        for i in 0..=4 {
            let share = i as f64 / 4.0;
            level_line(ink, y_min + (y_max - y_min) * share, n, pal.grid);
            rule(ink, Some(n.max(0.0) * share), height, pal.grid);
        }
        // 1. Hold ghost - the entire frozen spectrum as a soft outline.
        if let Some(held) = &view.held {
            series(ink, held, tail_width, window, |_| pal.hold);
        }
        // 2. Filled body - solid horizontal runs per band, continuous so
        //    no isolated dots blink on and off as bins jitter. Braille
        //    dims it into a glow under its crisp edge; Fill keeps it at
        //    full brightness as a heavy body; Scatter has none.
        if style != SpectrumStyle::Scatter {
            for s in 0..vert.steps {
                let yb = vert.band_y[s];
                let color = if style == SpectrumStyle::Fill {
                    vert.band_bright[s]
                } else {
                    vert.band_dim[s]
                };
                let mut i = 0usize;
                while i < bins.len() {
                    if bins[i] >= yb {
                        let start = i;
                        while i < bins.len() && bins[i] >= yb {
                            i += 1;
                        }
                        let (from, to) = (start as f64, view.bin_end(i - 1));
                        ink.line((from, yb as f64), (to, yb as f64), color);
                    } else {
                        i += 1;
                    }
                }
            }
        }
        // 3. Live edge - the crisp trace connecting bin tops, coloured by
        //    height. Only Braille draws it: Fill's bright body is its own
        //    edge, Scatter has no line.
        if style == SpectrumStyle::Braille {
            series(ink, bins, tail_width, window, bright_at);
        }
        // 3b. Scatter - an airy dot per bin at its top, no fill or line.
        if style == SpectrumStyle::Scatter {
            for (i, level) in bins.iter().enumerate() {
                let level = level.clamp(v_min, v_max);
                ink.dot((i as f64, level as f64), bright_at(level));
            }
        }
        // 4. Peak hold - one connected gold line tracing the decaying max
        //    envelope. A line stays calm where scattered points blink.
        series(ink, peaks, tail_width, window, |_| pal.peak_hold);
        // 5. Noise floor reference line.
        let floor = layers.noise_floor.clamp(v_min, v_max);
        level_line(ink, floor as f64, n, pal.noise_floor);
        // 5b. CAL reference-trace ghost - the captured baseline, drawn only
        //     when it matches the current bin count, i.e. at the zoom it
        //     was captured at.
        if let Some(baseline) = &layers.ghosts.trace {
            if baseline.len() == bins.len() {
                series(ink, baseline, tail_width, window, |_| pal.cal);
            }
        }
        // 5c. REF level - a horizontal line at the set dBFS.
        if let Some(level) = layers.ghosts.ref_dbfs {
            level_line(ink, level, n, pal.ref_line);
        }
        // 6. Markers and their channel-bandwidth edges.
        for marker in &layers.rules.markers {
            rule(ink, marker.x, height, pal.marker);
            rule(ink, marker.bw_lo, height, pal.channel_bw);
            rule(ink, marker.bw_hi, height, pal.channel_bw);
        }
        // 6b. OBW band edges (lab_signal only).
        rule(ink, layers.rules.obw.0, height, pal.obw);
        rule(ink, layers.rules.obw.1, height, pal.obw);
        // 7. Tuning cursor - full height, always on top.
        rule(ink, layers.rules.cursor, height, pal.cursor);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn series_keep_connected_samples_and_extend_only_the_final_interval() {
        assert_eq!(
            series_segments(&[-80.0, -20.0], 1.0).collect::<Vec<_>>(),
            vec![(0.0, -80.0, 1.0, -20.0), (1.0, -20.0, 2.0, -20.0)]
        );
        assert_eq!(
            series_segments(&[-80.0, -20.0], 0.0).collect::<Vec<_>>(),
            vec![(0.0, -80.0, 1.0, -20.0)]
        );
        assert_eq!(series_segments(&[], 1.0).count(), 0);
        assert_eq!(
            series_segments(&[-20.0], 1.0).collect::<Vec<_>>(),
            vec![(0.0, -20.0, 1.0, -20.0)]
        );
    }

    fn render_style(
        style: SpectrumStyle,
        bins: Vec<f32>,
        held: Option<Arc<Vec<f32>>>,
    ) -> ratatui::buffer::Buffer {
        let mut terminal =
            ratatui::Terminal::new(ratatui::backend::TestBackend::new(40, 10)).unwrap();
        let theme = crate::theme::Theme::sdr();
        let bins = Arc::new(bins);
        let view = SpectrumView::new(
            &bins,
            &Arc::new(Vec::new()),
            held,
            100_000_000,
            32_000_000.0,
            1,
            crate::state::BinAxis::FftBins,
        )
        .unwrap();
        terminal
            .draw(|f| {
                draw(
                    f,
                    f.area(),
                    &view,
                    &Vertical::new(-100.0, 0.0, 10, &theme),
                    Layers {
                        rules: Rules {
                            markers: vec![],
                            obw: (None, None),
                            cursor: None,
                        },
                        ghosts: LabGhosts {
                            trace: None,
                            ref_dbfs: None,
                        },
                        style,
                        noise_floor: -100.0,
                        glass: Glass::default(),
                    },
                    None,
                    &theme,
                );
            })
            .unwrap();
        terminal.backend().buffer().clone()
    }

    #[test]
    fn final_fft_interval_is_filled_without_turning_scatter_into_a_line() {
        // -13 dBFS is 5.07 dots below the top of this 40x10 canvas: row 1 by
        // any rounding. (-20 sat at 7.8 dots, 0.2 from the row boundary, so
        // which row it landed in was the canvas's rounding, not the trace.)
        for bins in [vec![-100.0, -13.0], vec![-13.0]] {
            let braille = render_style(SpectrumStyle::Braille, bins.clone(), None);
            let fill = render_style(SpectrumStyle::Fill, bins.clone(), None);
            let scatter = render_style(SpectrumStyle::Scatter, bins.clone(), None);
            let background = render_style(SpectrumStyle::Scatter, vec![-100.0; bins.len()], None);
            // Column 35 lies inside the final FFT interval at both bin counts
            assert_ne!(&braille[(35, 4)], &background[(35, 4)]);
            assert_ne!(&fill[(35, 4)], &background[(35, 4)]);
            assert_eq!(&scatter[(35, 4)], &background[(35, 4)]);
            assert_ne!(&braille[(35, 1)], &background[(35, 1)]);
        }
    }

    #[test]
    fn held_trace_reaches_the_end_of_its_last_interval() {
        let background = render_style(SpectrumStyle::Scatter, vec![-100.0; 2], None);
        let held = render_style(
            SpectrumStyle::Scatter,
            vec![-100.0; 2],
            // Row 1 by any rounding; see the test above.
            Some(Arc::new(vec![-13.0; 2])),
        );
        assert_ne!(&held[(35, 1)], &background[(35, 1)]);
    }

    #[test]
    fn band_of_is_monotone_and_never_indexes_past_the_palette() {
        let t = crate::theme::Theme::sdr();
        let v = Vertical::new(-100.0, 0.0, 20, &t);
        let mut last = 0;
        for s in 0..v.steps {
            let got = band_of(v.band_y[s], v.min, v.span, v.steps);
            assert!(got < v.steps, "band {s} indexed past the palette");
            assert!(got >= last, "band {s} went backwards");
            // `band_y[s]` does not always map back to exactly `s`: the round trip
            // through f32 lands a hair under the boundary and truncates to `s-1`.
            // That is why the filled body indexes `band_bright[s]` directly rather
            // than going through here - one is a band's own colour, the other is
            // "the colour for this level", and they are allowed to differ by one
            // step without either being wrong.
            assert!(s - got <= 1, "band {s} drifted to {got}");
            last = got;
        }
    }

    #[test]
    fn colour_tracks_height_and_nothing_else() {
        let t = crate::theme::Theme::sdr();
        let v = Vertical::new(-100.0, 0.0, 20, &t);
        let at = |lv| v.band_bright[band_of(lv, v.min, v.span, v.steps)];
        // The same level always gets the same colour, whatever else is on screen:
        // this is what stops the trace flickering frame to frame.
        assert_eq!(at(-50.0), at(-50.0));
        assert_ne!(at(-100.0), at(0.0), "the gradient does vary with height");
        // Out-of-window levels clamp to the ends rather than indexing past them.
        assert_eq!(at(-500.0), at(-100.0));
        assert_eq!(at(500.0), at(0.0));
    }

    #[test]
    fn a_flat_window_still_produces_a_usable_gradient() {
        let t = crate::theme::Theme::sdr();
        // y_min == y_max would divide by zero without the span floor.
        let v = Vertical::new(-50.0, -50.0, 10, &t);
        assert!(v.span > 0.0);
        assert_eq!(band_of(-50.0, v.min, v.span, v.steps), 0);
        // A zero-height canvas still has one band, not none.
        let flat = Vertical::new(-100.0, 0.0, 0, &t);
        assert_eq!(flat.steps, 1);
        assert_eq!(band_of(-30.0, flat.min, flat.span, flat.steps), 0);
    }
}
