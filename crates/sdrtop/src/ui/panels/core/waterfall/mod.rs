// SPDX-License-Identifier: GPL-3.0-or-later
// Copyright (C) 2026 MusiThang <viktor.laszlo92@protonmail.com>

//! The waterfall: signal history scrolling down under the spectrum.
//!
//! Split the same way the spectrum is, by what each part draws:
//!
//! - [`cells`]: the half-block grid, and `Columns`, the bin-to-column mapping
//!   the frequency zoom works through.
//! - [`pixels`]: the same grid as a picture, where the terminal draws them.
//! - [`bond`]: what replaces the nameplate when the panel is fused to the
//!   spectrum above it, including the shared frequency ruler.
//! - [`overlays`]: band names and elapsed-time ticks drawn over the grid.
//! - [`axes`]: the dBFS colour gutter and the focus-mode readout row.
//!
//! This module is the orchestration: resolve the state, carve the areas, call
//! each part once.

mod axes;
mod bond;
mod cells;
mod overlays;
mod pixels;

use ratatui::{
    layout::{Alignment, Constraint, Direction, Layout, Rect},
    style::{Color, Style},
    text::Line,
    widgets::Paragraph,
    Frame,
};

use crate::palette::ColorDepth;
use crate::state::SdrMetrics;
use crate::ui::chrome;
use crate::ui::chrome::frame;
use crate::ui::panel::{Bond, Bonding, FrameTone, Panel, PanelChrome, Staleness, Tag};
use crate::ui::picture::Canvas;

use axes::DB_COL;
use bond::Window;
use cells::Columns;
use pixels::Rows;

// ── Waterfall row-stride steps ────────────────────────────────────────────────

pub const WF_STRIDES: &[usize] = &[1, 2, 4, 8, 16, 32, 64];

pub fn prev_wf_stride(current: usize) -> usize {
    WF_STRIDES
        .iter()
        .rev()
        .find(|&&s| s < current)
        .copied()
        .unwrap_or(1)
}

pub fn next_wf_stride(current: usize) -> usize {
    WF_STRIDES
        .iter()
        .find(|&&s| s > current)
        .copied()
        .unwrap_or(64)
}

// ── Waterfall frequency zoom levels ──────────────────────────────────────────

pub const WF_ZOOM_LEVELS: &[u32] = &[1, 2, 4, 8, 16, 32];

pub fn prev_wf_zoom(current: u32) -> u32 {
    WF_ZOOM_LEVELS
        .iter()
        .rev()
        .find(|&&z| z < current)
        .copied()
        .unwrap_or(1)
}

pub fn next_wf_zoom(current: u32) -> u32 {
    WF_ZOOM_LEVELS
        .iter()
        .find(|&&z| z > current)
        .copied()
        .unwrap_or(32)
}

/// The live state the nameplate and the bonded status cap both report.
pub(super) struct Status {
    pub paused: bool,
    pub stale: bool,
    /// Frames averaged into each history row.
    pub stride: usize,
    /// How far back through the history the view is scrolled, in character rows.
    pub scroll: usize,
}

pub struct WaterfallPanel;

impl WaterfallPanel {
    pub fn new() -> Self {
        Self
    }
}

impl Panel for WaterfallPanel {
    fn name(&self) -> &'static str {
        "waterfall"
    }
    fn supports_acquisition(&self, _acquisition: crate::hardware::AcquisitionKind) -> bool {
        true
    }
    fn min_size(&self) -> (u16, u16) {
        (40, 5)
    }
    fn focus_key(&self) -> Option<char> {
        Some('l')
    }
    fn focus_bindings(&self) -> &'static [(&'static str, &'static str)] {
        &[
            ("↑ ↓", "Zoom colour scale"),
            ("+ -", "Frequency zoom"),
            ("J K", "Scroll history"),
            ("[ ]", "Row stride (speed)"),
            ("M", "Place/remove cursor"),
            ("← →", "Move cursor"),
            ("W", "Pause / resume"),
            ("P", "Colour palette"),
        ]
    }

    fn chrome(&self, state: &crate::ui::View<'_>) -> PanelChrome {
        let wf = &state.waterfall;
        let buf = &wf.buffer;
        PanelChrome::deck("WATERFA_LL")
            .stale_when(Staleness::FftAge)
            .tone(FrameTone::Accent)
            // `Paused` suppresses `[STALE]` and cools the frame itself, so the
            // plate reads `[PAUSED]` rather than answering the same question
            // twice. That rule lives in `chrome::frame`, not here.
            .tag_if(buf.paused, Tag::Paused)
            .tag_if(buf.row_stride > 1, Tag::Stride(buf.row_stride))
            .tag_if(wf.scroll_offset > 0, Tag::Scroll(wf.scroll_offset))
    }

    /// The grid means the frequency each column draws: the one a cursor at
    /// that frequency is drawn in.
    fn hit(
        &self,
        area: Rect,
        bond: Bond,
        column: u16,
        row: u16,
        state: &crate::ui::View<'_>,
        focused: bool,
    ) -> Option<crate::ui::panel::Target> {
        let inner = match bond {
            Bond::None => area,
            _ => chrome::deck_block(Color::Reset).inner(area),
        };
        let plot = Grid::of(inner, focused).plot;
        let at = ratatui::layout::Position { x: column, y: row };
        if !plot.contains(at) {
            return None;
        }
        let instrument = crate::ui::panels::radio::listen::instrument_window(state);
        // The window is the newest frame's, however many rows a cell holds.
        let window = top_columns(&state.waterfall, plot, instrument, Rows::HALVES)?.window;
        let frac = ((column - plot.x) as f64 + 0.5) / plot.width as f64;
        Some(crate::ui::panel::Target::Frequency(
            window.left_hz + frac * window.span_hz,
        ))
    }

    fn takes_mouse(&self) -> bool {
        true
    }

    /// The lower half of the spectrum-over-waterfall instrument.
    fn bonding(&self) -> Option<Bonding> {
        Some(Bonding {
            role: Bond::Above,
            partner: "spectrum",
        })
    }

    fn render_bonded(
        &self,
        f: &mut Frame,
        area: Rect,
        state: &crate::ui::View<'_>,
        theme: &crate::Theme,
        focused: bool,
        bond: Bond,
    ) {
        render(f, area, state, theme, focused, bond);
    }

    /// Engine-framed: `area` is the inner rect.
    fn render(
        &self,
        f: &mut Frame,
        area: Rect,
        state: &crate::ui::View<'_>,
        theme: &crate::Theme,
        focused: bool,
    ) {
        let border = frame::frame_color(&self.chrome(state), state, focused, theme);
        let instrument = crate::ui::panels::radio::listen::instrument_window(state);
        contents(
            f,
            area,
            state,
            theme,
            focused,
            Bond::None,
            area,
            border,
            instrument,
            state.canvas(),
        );
    }
}

/// The **bonded** case, reached through [`Panel::render_bonded`] when the engine
/// stacks this panel under its declared partner.
///
/// `Bond::Above` drops the nameplate - its identity and live tags move to the
/// shared ruler's end-cap tabs - and overlays that ruler on the top border so the
/// two panels read as one instrument.
fn render(
    f: &mut Frame,
    area: Rect,
    state: &crate::ui::View<'_>,
    theme: &crate::Theme,
    focused: bool,
    bond: Bond,
) {
    debug_assert_eq!(
        bond,
        Bond::Above,
        "unbonded waterfall goes through the registry"
    );
    let chrome = WaterfallPanel.chrome(state);
    let border = frame::frame_color(&chrome, state, focused, theme);

    // Bonded, the top border is the shared ruler, so the nameplate is suppressed
    // and drawn back on as a cap once the plot area is known.
    let block = chrome::deck_block(border).title(Line::from(""));
    let inner = block.inner(area);
    f.render_widget(block, area);
    chrome::corner_accents(f, area, border);
    let instrument = crate::ui::panels::radio::listen::instrument_window(state);
    contents(
        f,
        inner,
        state,
        theme,
        focused,
        bond,
        area,
        border,
        instrument,
        state.canvas(),
    );
}

/// The grid and its axes, drawn into whatever inner rect the caller carved.
///
/// `outer` is the whole panel, which the bonded seam needs to reach the top and
/// bottom borders it writes the ruler and the status cap onto.
#[allow(clippy::too_many_arguments)]
fn contents(
    f: &mut Frame,
    inner: Rect,
    state: &SdrMetrics,
    theme: &crate::Theme,
    focused: bool,
    bond: Bond,
    outer: Rect,
    border: Color,
    instrument: (usize, Option<f64>),
    canvas: Option<&Canvas>,
) {
    let bonded = bond == Bond::Above;
    let wf = &state.waterfall;
    let buf = &wf.buffer;

    if buf.rows.is_empty() {
        f.render_widget(
            Paragraph::new("Waiting for RX\u{2026}")
                .alignment(Alignment::Center)
                .style(Style::default().fg(theme.label)),
            inner,
        );
        return;
    }

    let Grid {
        content,
        indicator,
        plot,
    } = Grid::of(inner, focused);
    if plot.width == 0 {
        return;
    }
    // In pixels where the terminal draws them, in half-blocks elsewhere.
    let screen = f.area();
    let cell = canvas.and_then(|c| c.offers(plot, screen));
    let layout = cell.map_or(Rows::HALVES, |(_, high)| Rows::pixels(high));

    let stale = Staleness::FftAge.resolve(state);
    // Clamp the reported scroll to what the buffer can actually give, so the
    // bonded status cap never promises history that is not there.
    let status = Status {
        paused: buf.paused,
        stale,
        stride: buf.row_stride,
        scroll: skip_data(wf, plot, layout) / 2,
    };

    let cols = plot.width as usize;
    let skip_data = skip_data(wf, plot, layout);

    let columns_for_row =
        |row: &crate::state::WaterfallRow| columns_for_row(wf, row, cols, instrument);
    let columns = top_columns(wf, plot, instrument, layout);
    let window = columns
        .as_ref()
        .map(|columns| Window {
            left_hz: columns.window.left_hz,
            bw: columns.window.span_hz,
        })
        .unwrap_or(Window {
            left_hz: 0.0,
            bw: 1.0,
        });

    if bonded {
        bond::seam(f, outer, plot, window, &status, border, theme);
    }

    let share = |hz: f64| {
        let frac = (hz - window.left_hz) / window.bw;
        (0.0..=1.0).contains(&frac).then_some(frac)
    };
    let cursor = wf.cursor_freq.and_then(|cf| share(cf as f64));
    let cursor_col = cursor.map(|frac| ((frac * cols as f64) as usize).min(cols - 1));

    // On the Listen screen the colours run from the band's noise to its
    // strongest station, whatever the radio's gain put them at: there is
    // one band to look at, and the fixed scale spent most of its colours on
    // levels nothing on it reached.
    let (db_min, db_max) = instrument
        .1
        .and_then(|_| {
            cells::fitted_range(
                &buf.rows,
                columns_for_row,
                skip_data,
                layout.over(plot.height),
                cols,
            )
        })
        .unwrap_or((wf.db_min, wf.db_max));

    // On the Listen screen the passband's edges carry down the waterfall,
    // so a station drifting out of it shows.
    let edges = instrument.1.and(state.listen.tuning).map(|t| {
        let (low, high) = t.mode.passband_hz(t.bandwidth_hz);
        [share(t.hz as f64 + low), share(t.hz as f64 + high)]
    });

    let pictured = canvas.zip(cell).is_some_and(|(canvas, _)| {
        // As far down as there is history: what is under it is no floor
        // anybody measured.
        let filled = layout.cells(buf.rows.len() - skip_data);
        let area = Rect {
            height: plot.height.min(filled.min(u16::MAX as usize) as u16),
            ..plot
        };
        let scale = pixels::Scale {
            db_min,
            db_max,
            palette: wf.palette,
            theme,
        };
        let marks = pixels::Marks {
            cursor,
            edges: edges.iter().flatten().flatten().copied().collect(),
        };
        let version = pixels::version(
            layout.over(area.height),
            &buf.rows,
            (window.left_hz, window.bw),
            skip_data,
            &scale,
            &marks,
        );
        canvas.take(f.buffer_mut(), area, version, |wide, high| {
            let columns =
                |row: &crate::state::WaterfallRow, n| self::columns_for_row(wf, row, n, instrument);
            pixels::paint(
                (wide, high),
                layout,
                &buf.rows,
                columns,
                skip_data,
                &scale,
                &marks,
            )
        })
    });
    if !pictured {
        cells::draw(
            f,
            plot,
            &buf.rows,
            columns_for_row,
            cursor_col,
            skip_data,
            db_min,
            db_max,
            wf.palette,
            theme,
        );
        let col = |frac: f64| plot.x + ((frac * cols as f64) as u16).min(plot.width - 1);
        let buf = f.buffer_mut();
        for (at, ch) in edges.iter().flatten().zip(['▏', '▕']) {
            if let Some(x) = at.map(col) {
                for y in plot.top()..plot.bottom() {
                    buf[(x, y)].set_char(ch).set_fg(theme.border_focused);
                }
            }
        }
    }

    // Bonded, the spectrum above already carries the band plan; twice is noise.
    if !bonded {
        overlays::band_plan(f, plot, window.left_hz, window.bw, theme);
    }
    overlays::time_axis(f, plot, &buf.rows, skip_data, layout, theme);

    axes::db_legend(
        f,
        Rect {
            width: DB_COL,
            ..content
        },
        db_min,
        db_max,
        wf.palette,
        // A picture has all its colours on any terminal.
        if pictured {
            ColorDepth::TrueColor
        } else {
            ColorDepth::detect()
        },
        theme,
    );
    if let Some(area) = indicator {
        axes::indicator(
            f,
            area,
            state,
            &buf.rows,
            columns.as_ref(),
            skip_data,
            cursor_col,
            status.stride,
            theme,
        );
    }
}

/// Where the grid goes in the panel's inner rect.
struct Grid {
    /// The grid with its dB gutter.
    content: Rect,
    /// The readout row, in focus mode.
    indicator: Option<Rect>,
    /// The grid itself, after the gutter: at the same x as the spectrum's
    /// plot.
    plot: Rect,
}

impl Grid {
    /// In focus mode one row goes to the readout, as on the spectrum.
    fn of(inner: Rect, focused: bool) -> Grid {
        let (content, indicator) = if focused && inner.height > 2 {
            let split = Layout::default()
                .direction(Direction::Vertical)
                .constraints([Constraint::Min(1), Constraint::Length(1)])
                .split(inner);
            (split[0], Some(split[1]))
        } else {
            (inner, None)
        };
        let plot = Rect {
            x: content.x + DB_COL,
            y: content.y,
            width: content.width.saturating_sub(DB_COL),
            height: content.height,
        };
        Grid {
            content,
            indicator,
            plot,
        }
    }
}

/// The data rows scrolled past at the top of `plot`: two to a step of the
/// scroll, whatever a cell holds.
fn skip_data(wf: &crate::state::WaterfallState, plot: Rect, layout: Rows) -> usize {
    let data_rows = layout.over(plot.height);
    let max_scroll = wf.buffer.rows.len().saturating_sub(data_rows) / 2;
    wf.scroll_offset.min(max_scroll) * 2
}

/// The columns of the row the grid starts at, which the ruler and the
/// cursor are drawn by.
fn top_columns(
    wf: &crate::state::WaterfallState,
    plot: Rect,
    window: (usize, Option<f64>),
    layout: Rows,
) -> Option<Columns> {
    wf.buffer
        .rows
        .get(skip_data(wf, plot, layout))
        .and_then(|row| columns_for_row(wf, row, plot.width as usize, window))
}

/// The columns of `row` over `cols` columns, under the instrument's window
/// (a zoom, and the frequency it centres on, if any).
///
/// The window is the spectrum's, from the newest frame; a row measured on
/// another axis (the radio has moved since, or its rate changed) reads the
/// bins under each column's own hertz, so what it caught stays where it
/// was on the air.
fn columns_for_row(
    wf: &crate::state::WaterfallState,
    row: &crate::state::WaterfallRow,
    cols: usize,
    (zoom, focus): (usize, Option<f64>),
) -> Option<Columns> {
    let row_bins = row.1.len();
    let Some(frame) = wf.last_fft.as_ref() else {
        let axis = crate::state::BinAxis::FftBins;
        return Some(Columns::new(
            axis.window(0, 1.0, row_bins, zoom)?,
            cols,
            axis,
        ));
    };
    let own = || {
        Some(Columns::new(
            frame.window_for_bins_at(row_bins, zoom, focus)?,
            cols,
            frame.bin_axis,
        ))
    };
    let Some(axis) = row.2 else {
        return own();
    };
    let frame_bins = frame.bins_dbfs.len();
    let same = row_bins == frame_bins
        && axis.start_hz == frame.axis_start_hz
        && axis.span_hz == frame.sample_rate;
    if same || frame.bin_axis != crate::state::BinAxis::FftBins || row_bins == 0 {
        return own();
    }
    let window = frame.window_for_bins_at(frame_bins, zoom, focus)?;
    Some(Columns::remapped(
        window,
        cols,
        axis.start_hz,
        axis.span_hz / row_bins as f64,
        row_bins,
    ))
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::Arc;

    #[test]
    fn paused_history_keeps_its_own_bin_window_after_fft_size_changes() {
        let mut state = crate::state::SdrMetrics::fixture().with_carrier(0.0, 70.0);
        state.waterfall.hz_zoom = 4;
        state.waterfall.buffer.paused = true;
        let old_row = Arc::clone(&state.waterfall.buffer.rows.front().unwrap().1);
        let frame = state.waterfall.last_fft.as_mut().unwrap();
        frame.bins_dbfs = Arc::new(vec![-90.0; 1024]);
        assert!(!state.waterfall.buffer.push(&frame.bins_dbfs));

        let old = (std::time::Instant::now(), old_row, None);
        let columns = columns_for_row(
            &state.waterfall,
            &old,
            64,
            (state.waterfall.hz_zoom as usize, None),
        )
        .unwrap();
        assert_eq!(columns.window.first_bin, 96);
        assert_eq!(columns.window.bin_count, 64);
        assert_eq!(columns.range(0), (96, 97));
        assert_eq!(columns.range(63), (159, 160));
        assert!(columns_for_row(
            &state.waterfall,
            &(std::time::Instant::now(), Arc::new(Vec::new()), None),
            64,
            (state.waterfall.hz_zoom as usize, None)
        )
        .is_none());
    }

    /// The column a row draws bin `hot` in, on the drawn window.
    fn column_of(
        wf: &crate::state::WaterfallState,
        row: &crate::state::WaterfallRow,
        hot: usize,
    ) -> usize {
        let columns = columns_for_row(wf, row, 128, (1, None)).unwrap();
        (0..128)
            .find(|&c| {
                let (lo, hi) = columns.range(c);
                (lo..hi).contains(&hot)
            })
            .expect("the bin is on screen")
    }

    /// A carrier that stayed put while the radio moved stays in its column
    /// down the history: the older row is drawn on its own axis.
    #[test]
    fn a_row_from_before_a_retune_is_drawn_where_it_was_measured() {
        let state = crate::state::SdrMetrics::fixture().with_carrier(0.0, 70.0);
        let wf = state.waterfall;
        let frame = wf.last_fft.clone().unwrap();
        let n = frame.bins_dbfs.len();
        let bin_hz = frame.sample_rate / n as f64;
        let now = crate::state::RowAxis {
            start_hz: frame.axis_start_hz,
            span_hz: frame.sample_rate,
        };
        // Before the retune the radio sat 32 bins higher, so the carrier at
        // bin 100 now was at bin 68 then.
        let before = crate::state::RowAxis {
            start_hz: frame.axis_start_hz + 32.0 * bin_hz,
            ..now
        };
        let row = |axis| {
            (
                std::time::Instant::now(),
                Arc::new(vec![-120.0f32; n]),
                Some(axis),
            )
        };
        assert_eq!(
            column_of(&wf, &row(now), 100),
            column_of(&wf, &row(before), 68)
        );
    }

    /// The same after a new sample rate: an older row at twice the span puts
    /// the carrier where it was in hertz, not where its bin index falls.
    #[test]
    fn a_row_from_before_a_rate_change_is_drawn_where_it_was_measured() {
        let state = crate::state::SdrMetrics::fixture().with_carrier(0.0, 70.0);
        let wf = state.waterfall;
        let frame = wf.last_fft.clone().unwrap();
        let n = frame.bins_dbfs.len();
        let now = crate::state::RowAxis {
            start_hz: frame.axis_start_hz,
            span_hz: frame.sample_rate,
        };
        let centre = frame.axis_start_hz + frame.sample_rate / 2.0;
        let wide = crate::state::RowAxis {
            start_hz: centre - frame.sample_rate,
            span_hz: frame.sample_rate * 2.0,
        };
        let row = |axis| {
            (
                std::time::Instant::now(),
                Arc::new(vec![-120.0f32; n]),
                Some(axis),
            )
        };
        // A quarter of the way up the narrow span is three eighths of the wide.
        assert_eq!(
            column_of(&wf, &row(now), n / 4),
            column_of(&wf, &row(wide), 3 * n / 8)
        );
    }

    #[test]
    fn mixed_size_history_rows_draw_their_own_centre_slices() {
        use ratatui::{backend::TestBackend, Terminal};
        let state = crate::state::SdrMetrics::fixture().with_carrier(0.0, 70.0);
        let mut wf = state.waterfall;
        wf.hz_zoom = 4;
        let mut top = vec![-120.0; 256];
        let mut bottom = vec![-120.0; 1024];
        top[96] = -20.0;
        bottom[384] = -20.0;
        wf.buffer.rows.clear();
        wf.buffer
            .rows
            .push_back((std::time::Instant::now(), Arc::new(top), None));
        wf.buffer
            .rows
            .push_back((std::time::Instant::now(), Arc::new(bottom), None));
        let mut terminal = Terminal::new(TestBackend::new(64, 1)).unwrap();
        let theme = crate::theme::Theme::sdr();
        terminal
            .draw(|f| {
                cells::draw(
                    f,
                    Rect::new(0, 0, 64, 1),
                    &wf.buffer.rows,
                    |r| columns_for_row(&wf, r, 64, (wf.hz_zoom as usize, None)),
                    None,
                    0,
                    wf.db_min,
                    wf.db_max,
                    wf.palette,
                    &theme,
                )
            })
            .unwrap();
        let buffer = terminal.backend().buffer();
        assert_eq!(buffer[(0, 0)].fg, buffer[(0, 0)].bg);
        assert_ne!(buffer[(0, 0)].fg, buffer[(1, 0)].fg);
        assert_ne!(buffer[(0, 0)].bg, buffer[(1, 0)].bg);
    }

    #[test]
    fn measured_waterfall_window_keeps_an_odd_span_endpoint() {
        let mut state = crate::state::SdrMetrics::fixture().with_carrier(0.0, 70.0);
        let frame = state.waterfall.last_fft.as_mut().unwrap();
        frame.bin_axis = crate::state::BinAxis::MeasuredPoints;
        frame.axis_start_hz = 100_000.0;
        frame.sample_rate = 3.0;
        frame.bins_dbfs = Arc::new(vec![-90.0; 4]);

        let row = (std::time::Instant::now(), Arc::new(vec![-90.0; 4]), None);
        let columns = columns_for_row(
            &state.waterfall,
            &row,
            4,
            (state.waterfall.hz_zoom as usize, None),
        )
        .unwrap();
        assert_eq!(columns.window.left_hz, 100_000.0);
        assert_eq!(columns.window.left_hz + columns.window.span_hz, 100_003.0);
    }

    /// On the Listen screen the legend, and so the colours, run over what the
    /// band holds rather than the fixed scale; elsewhere the fixed scale stays.
    #[test]
    fn on_the_listen_screen_the_colours_fit_the_band() {
        let m = crate::ui::panels::radio::listen::sample::listening();
        let gutter = |listen_screen| {
            let ui = crate::ui::UiState {
                listen_screen,
                ..Default::default()
            };
            let view = crate::ui::View::new(&m, &ui);
            crate::ui::fixture::draw_view(WaterfallPanel, 100, 20, &view)
                .iter()
                .skip(1)
                .take(18)
                .flat_map(|row| {
                    row.chars()
                        .skip(1)
                        .take(DB_COL as usize)
                        .collect::<Vec<_>>()
                })
                .collect::<String>()
        };
        assert!(gutter(false).contains("-120"), "{}", gutter(false));
        assert!(!gutter(true).contains("-120"), "{}", gutter(true));
    }

    /// A streaming radio with `rows` rows of history.
    fn with_history(rows: usize) -> SdrMetrics {
        let mut m = SdrMetrics::fixture().streaming().with_carrier(0.0, 40.0);
        let row = m.waterfall.buffer.rows[0].clone();
        m.waterfall.buffer.rows = std::iter::repeat_n(row, rows).collect();
        m
    }

    /// The panel on a screen a row higher than itself, and where its picture
    /// is, if it asked for one.
    fn on_canvas(m: &SdrMetrics) -> (Vec<String>, Vec<Rect>) {
        let screen = ratatui::layout::Size::new(80, 13);
        let canvas = Canvas::drawing(screen);
        let ui = crate::ui::UiState::default();
        let view = crate::ui::View::new(m, &ui).with_canvas(&canvas);
        let mut registry = crate::ui::PanelRegistry::new();
        registry.register(WaterfallPanel);
        let backend = ratatui::backend::TestBackend::new(screen.width, screen.height);
        let mut terminal = ratatui::Terminal::new(backend).unwrap();
        let mut places = Vec::new();
        terminal
            .draw(|f| {
                let area = Rect::new(0, 0, 80, 12);
                let theme = crate::Theme::sdr();
                registry.render_panel("waterfall", f, area, &view, &theme, false);
                places = canvas.places();
                canvas.send(f.buffer_mut()).unwrap();
            })
            .unwrap();
        let buf = terminal.backend().buffer();
        let rows = (0..screen.height)
            .map(|y| (0..screen.width).map(|x| buf[(x, y)].symbol()).collect())
            .collect();
        (rows, places)
    }

    #[test]
    fn where_the_terminal_draws_pictures_the_grid_is_one() {
        let (rows, places) = on_canvas(&with_history(200));
        let plot = Rect::new(1 + DB_COL, 1, 78 - DB_COL, 10);
        assert_eq!(places, [plot]);
        // The gutter is still text, and the grid is none.
        for row in &rows[1..11] {
            let grid: String = row.chars().skip(plot.x as usize).collect();
            assert!(!grid.contains('\u{2580}'), "{row}");
            assert_eq!(row.chars().nth(1), Some('\u{2580}'), "{row}");
        }
        assert!(rows.iter().any(|r| r.contains("\u{2574}0s")), "{rows:#?}");
    }

    #[test]
    fn a_picture_reaches_as_far_down_as_there_is_history() {
        // Four pixels to a row, seventeen to a cell.
        for (rows, cells) in [(1, 1), (4, 1), (5, 2), (17, 4), (43, 10), (200, 10)] {
            let (_, places) = on_canvas(&with_history(rows));
            assert_eq!(places[0].height, cells, "{rows} rows");
        }
    }

    #[test]
    fn a_picture_can_be_scrolled_to_the_last_row_and_no_further() {
        let mut m = with_history(100);
        m.waterfall.scroll_offset = 1000;
        let plot = Rect::new(7, 1, 72, 10);
        // 43 rows fill ten cells of pixels, 20 fill them in halves.
        assert_eq!(skip_data(&m.waterfall, plot, Rows::pixels(17)), 56);
        assert_eq!(skip_data(&m.waterfall, plot, Rows::HALVES), 80);
    }

    #[test]
    fn the_legend_uses_both_level_bounds() {
        let mut state = SdrMetrics::fixture().streaming().with_carrier(0.0, 40.0);
        for (min, max, labels) in [
            (-120.0, 0.0, ["+0", "-60", "-120"]),
            (-110.0, -10.0, ["-10", "-60", "-110"]),
        ] {
            state.waterfall.db_min = min;
            state.waterfall.db_max = max;
            let rows = crate::ui::fixture::draw(WaterfallPanel, 100, 20, &state);
            let gutter: String = rows
                .iter()
                .skip(1)
                .take(18)
                .flat_map(|row| row.chars().skip(1).take(DB_COL as usize))
                .collect();
            for label in labels {
                assert!(gutter.contains(label), "{label} missing from {gutter}");
            }
        }
    }

    #[test]
    fn the_ladders_walk_and_stop_at_their_ends() {
        assert_eq!(next_wf_stride(1), 2);
        assert_eq!(prev_wf_stride(2), 1);
        assert_eq!(prev_wf_stride(1), 1, "already at the bottom");
        assert_eq!(next_wf_stride(64), 64, "already at the top");
        assert_eq!(next_wf_zoom(1), 2);
        assert_eq!(prev_wf_zoom(1), 1);
        assert_eq!(next_wf_zoom(32), 32);
        // Off-ladder values snap to the neighbour in that direction.
        assert_eq!(next_wf_stride(5), 8);
        assert_eq!(prev_wf_stride(5), 4);
    }
}
