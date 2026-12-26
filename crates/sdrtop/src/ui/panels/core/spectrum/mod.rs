// SPDX-License-Identifier: GPL-3.0-or-later
// Copyright (C) 2026 MusiThang <viktor.laszlo92@protonmail.com>

//! The spectrum: the deck's primary instrument.
//!
//! Split by what each part draws rather than by when it runs, because the parts
//! are independent and the order they run in is the only thing that couples
//! them:
//!
//! - [`scale`]: hertz to canvas x to terminal column, the tuning-step ladder,
//!   and the frequency ruler the waterfall borrows when the two are bonded.
//! - [`view`]: which slice of the FFT frame is on screen. Everything downstream
//!   works in *its* coordinates.
//! - [`trace`]: the braille canvas - graticule, hold ghost, body, live edge,
//!   peak hold, reference lines, markers, cursor.
//! - [`labels`]: text drawn over the canvas, all of it collision-aware.
//! - [`axes`]: the frequency ruler, the tuning handle and the dBFS gutter.
//!
//! This module is the orchestration and nothing else: resolve the frame, carve
//! the rows, then call each part once in order.

mod axes;
mod labels;
mod scale;
mod trace;
mod view;

use ratatui::{
    buffer::Buffer,
    layout::{Alignment, Constraint, Direction, Layout, Rect},
    style::{Color, Style},
    text::Line,
    widgets::{Borders, Paragraph},
    Frame,
};

use crate::ui::chrome;
use crate::ui::chrome::frame;
use crate::ui::panel::{Bond, Bonding, FrameTone, Panel, PanelChrome, Staleness, Tag};
use crate::ui::picture::Canvas;

pub(crate) use labels::detect_peaks;
/// Columns of dBFS gutter left of the spectrum's canvas.
pub const GUTTER_W: u16 = 6;

/// The window the spectrum draws now, (left edge, span) in Hz, for a panel
/// standing over the spectrum in the same column to draw the same scale.
pub fn drawn_window(state: &crate::ui::View<'_>) -> Option<(f64, f64)> {
    let fft = state.waterfall.last_fft.as_ref()?;
    let (zoom, focus) = crate::ui::panels::radio::listen::instrument_window(state);
    let w = fft.window_at(zoom, focus)?;
    (w.span_hz > 0.0).then_some((w.left_hz, w.span_hz))
}

/// The column of a `width`-column canvas showing `left`..`left + span` that
/// the spectrum paints `hz` in; None off it.
pub fn hz_to_col(hz: f64, width: u16, left: f64, span: f64) -> Option<u16> {
    let x = scale::freq_to_canvas_x(hz, left, span, 1.0)?;
    Some(scale::canvas_x_to_col(x, 1.0, width))
}

/// The frequency a click on column `col` of such a canvas means.
pub fn col_to_hz(col: u16, width: u16, left: f64, span: f64) -> Option<f64> {
    scale::col_to_freq(col, width, left, span)
}

pub use scale::{fmt_spectrum_step, freq_scale_spans, next_spectrum_step, prev_spectrum_step};

use scale::{col_to_freq, freq_to_canvas_x, obw_bounds};
use trace::{Glass, LabGhosts, Layers, MarkerRules, Rules, Vertical};
use view::SpectrumView;

pub struct SpectrumPanel;

impl Panel for SpectrumPanel {
    fn name(&self) -> &'static str {
        "spectrum"
    }
    fn supports_acquisition(&self, _acquisition: crate::hardware::AcquisitionKind) -> bool {
        true
    }
    fn min_size(&self) -> (u16, u16) {
        (40, 10)
    }
    fn focus_key(&self) -> Option<char> {
        Some('e')
    }
    fn focus_bindings(&self) -> &'static [(&'static str, &'static str)] {
        &[
            ("← →", "Tune frequency"),
            ("[ ]", "Step size"),
            ("↑ ↓", "Zoom y-axis"),
            ("J K", "Cursor"),
            ("M", "Place/remove marker"),
            ("B", "Cycle channel BW on nearest marker"),
            ("H", "Hold/unhold frame"),
            ("D", "Draw style"),
        ]
    }

    fn chrome(&self, state: &crate::ui::View<'_>) -> PanelChrome {
        PanelChrome::deck("SP_ECTRUM")
            .stale_when(Staleness::FftAge)
            .tone(FrameTone::Accent)
            .tag_if(state.spectrum.hold.is_some(), Tag::Hold)
    }

    /// The upper half of the spectrum-over-waterfall instrument.
    /// The plot and its frequency ruler mean the frequency each column
    /// draws.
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
            _ => chrome::deck_block_borders(Color::Reset, bond_borders(bond)).inner(area),
        };
        let rows = Rows::split(inner, focused, bond != Bond::Below);
        let canvas = rows.canvas;
        let ruler = rows.frequency.unwrap_or(canvas);
        let inside_rows =
            (canvas.y..canvas.bottom()).contains(&row) || (ruler.y..ruler.bottom()).contains(&row);
        if !inside_rows || !(canvas.x..canvas.right()).contains(&column) {
            return None;
        }
        let fft = state.waterfall.last_fft.as_ref()?;
        let (zoom, focus) = crate::ui::panels::radio::listen::instrument_window(state);
        let view = SpectrumView::from_frame(fft, None, zoom, focus)?;
        col_to_freq(column - canvas.x, canvas.width, view.left_hz, view.bw)
            .map(crate::ui::panel::Target::Frequency)
    }

    fn takes_mouse(&self) -> bool {
        true
    }

    fn bonding(&self) -> Option<Bonding> {
        Some(Bonding {
            role: Bond::Below,
            partner: "waterfall",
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

    /// Engine-framed: `area` is the inner rect. The axes are tinted to match the
    /// border, so the colour is asked for by the same rule the frame was drawn
    /// with rather than re-derived here.
    fn render(
        &self,
        f: &mut Frame,
        area: Rect,
        state: &crate::ui::View<'_>,
        theme: &crate::Theme,
        focused: bool,
    ) {
        let border = frame::frame_color(&self.chrome(state), state, focused, theme);
        contents(f, area, state, theme, focused, Bond::None, border);
    }
}

/// The **bonded** case, reached through [`Panel::render_bonded`] when the engine
/// stacks this panel over its declared partner.
///
/// `Bond::Below` drops the bottom border and the panel's own frequency-axis row -
/// the waterfall's top border becomes the shared ruler. Only the border *set* is
/// drawn here; the nameplate and the colour still come from the panel's own
/// [`PanelChrome`], so the bonded and standalone plates cannot drift apart.
fn render(
    f: &mut Frame,
    area: Rect,
    state: &crate::ui::View<'_>,
    theme: &crate::Theme,
    focused: bool,
    bond: Bond,
) {
    debug_assert_ne!(
        bond,
        Bond::None,
        "unbonded spectrum goes through the registry"
    );
    let chrome = SpectrumPanel.chrome(state);
    let stale = chrome.staleness.resolve(state);
    let border = frame::frame_color(&chrome, state, focused, theme);

    let block = chrome::deck_block_borders(border, bond_borders(bond)).title(Line::from(
        frame::title_spans(&chrome, SpectrumPanel.focus_key(), stale, theme),
    ));

    let inner = block.inner(area);
    f.render_widget(block, area);
    corner_accents(f, area, bond, border);
    contents(f, inner, state, theme, focused, bond, border);
}

/// The instrument itself, drawn into whatever inner rect the caller carved.
fn contents(
    f: &mut Frame,
    inner: Rect,
    state: &crate::ui::View<'_>,
    theme: &crate::Theme,
    focused: bool,
    bond: Bond,
    border: Color,
) {
    let Some(fft) = state.waterfall.last_fft.as_ref() else {
        f.render_widget(
            Paragraph::new("Waiting for RX\u{2026}")
                .alignment(Alignment::Center)
                .style(Style::default().fg(theme.label)),
            inner,
        );
        return;
    };

    // The one frequency zoom, whatever this panel is bonded to.
    //
    // `hz_zoom` lives on `WaterfallState` for historical reasons but is the whole
    // instrument's zoom: `+`/`-` in *spectrum* focus drive it (see
    // `input/core::spectrum`), and bonded below the waterfall both plots narrow to
    // the same centre slice.
    //
    // It used to be applied only when bonded, which made two things wrong at once:
    // `+` and `-` were dead keys in the standalone `spectrum` preset, and a zoom
    // set on the Command Rail vanished when you pressed `[2]` to look at the same
    // signal larger.
    // On the Listen screen the window centres on the listening frequency.
    let (zoom, focus) = crate::ui::panels::radio::listen::instrument_window(state);
    let Some(view) = SpectrumView::from_frame(fft, state.spectrum.hold.clone(), zoom, focus) else {
        return;
    };

    draw_instrument(f, inner, state, theme, focused, bond, &view, fft, border);
}

/// On a band's Listen screen, the band and the columns of its edges that
/// fall inside the window: a clamped edge would draw the band's end at the
/// window's.
fn band_edge_cols(
    canvas: Rect,
    view: &SpectrumView,
    state: &crate::ui::View<'_>,
) -> Option<(
    &'static crate::signal::listen::bands::Band,
    [Option<u16>; 2],
)> {
    let band = state.ui.listen_band.filter(|_| state.ui.listen_screen)?;
    let (lo, hi) = band.edges()?;
    let n = view.n();
    let col = |hz: f64| {
        if hz <= view.left_hz || hz >= view.right_hz() {
            return None;
        }
        let x = freq_to_canvas_x(hz, view.left_hz, view.bw, n)?;
        Some(canvas.x + scale::canvas_x_to_col(x, n, canvas.width))
    };
    Some((band, [col(lo), col(hi)]))
}

/// The same as [`band_edges`] and [`passband`] draw, for a picture to have in
/// it: across in canvas x and not in columns.
fn glass(view: &SpectrumView, state: &crate::ui::View<'_>, floor_dbfs: f32) -> Glass {
    let at = |hz: f64| freq_to_canvas_x(hz, view.left_hz, view.bw, view.n());
    let inside = |hz: f64| hz > view.left_hz && hz < view.right_hz();
    let band = state.ui.listen_band.filter(|_| state.ui.listen_screen);
    let band = band.and_then(|b| b.edges());
    let edge = |hz: Option<f64>| hz.filter(|&hz| inside(hz)).and_then(at);
    let (pane, squelch) = match state.listen.tuning.filter(|_| state.ui.listen_screen) {
        Some(t) => {
            let (low, high) = t.mode.passband_hz(t.bandwidth_hz);
            let end = |hz: f64| at((t.hz as f64 + hz).clamp(view.left_hz, view.right_hz()));
            let squelch = match state.listen.squelch {
                crate::signal::listen::SquelchKind::Snr { open_db } => {
                    Some(floor_dbfs + open_db as f32)
                }
                _ => None,
            };
            (end(low).zip(end(high)), squelch)
        }
        None => (None, None),
    };
    Glass {
        pane,
        squelch,
        band: [edge(band.map(|b| b.0)), edge(band.map(|b| b.1))],
    }
}

/// Where the band begins and ends: a dotted rule down each edge in the
/// window. Drawn before the passband, which wins where the two meet.
fn band_edges(
    f: &mut Frame,
    canvas: Rect,
    view: &SpectrumView,
    state: &crate::ui::View<'_>,
    theme: &crate::Theme,
) {
    let Some((_, cols)) = band_edge_cols(canvas, view, state) else {
        return;
    };
    let rule = Style::default().fg(theme.border_default);
    let buf = f.buffer_mut();
    for x in cols.into_iter().flatten() {
        for y in canvas.top()..canvas.bottom() {
            buf[(x, y)].set_char('┆').set_style(rule);
        }
    }
}

/// The band's name beside an edge, outside the band, a row under the band
/// plan's labels; drawn after the passband, so a name is never cut by it.
fn band_name(
    f: &mut Frame,
    canvas: Rect,
    view: &SpectrumView,
    state: &crate::ui::View<'_>,
    theme: &crate::Theme,
) {
    let Some((band, [low, high])) = band_edge_cols(canvas, view, state) else {
        return;
    };
    if canvas.height < 3 {
        return;
    }
    let width = band.title.chars().count() as u16;
    let at = match (low, high) {
        (Some(a), _) if a >= canvas.x + width => Some(a - width),
        (_, Some(b)) if b + 1 + width <= canvas.right() => Some(b + 1),
        _ => None,
    };
    let Some(x) = at else {
        return;
    };
    let name = Style::default().fg(theme.label);
    let buf = f.buffer_mut();
    for (x, ch) in (x..).zip(band.title.chars()) {
        buf[(x, canvas.y + 1)].set_char(ch).set_style(name);
    }
}

/// On the Listen screen, the pane of glass over the passband: a lighter
/// field the width of the channel, its two edges, and the squelch as a
/// dashed line inside it, drawn at the floor of the spectrum plus the margin
/// it opens at and labelled with that margin over the channel's noise.
///
/// A picture has all but the label in it already. There the text on the glass
/// gets the glass behind it.
#[allow(clippy::too_many_arguments)]
fn passband(
    f: &mut Frame,
    canvas: Rect,
    view: &SpectrumView,
    vert: &Vertical,
    state: &crate::ui::View<'_>,
    floor_dbfs: f32,
    pictured: bool,
    theme: &crate::Theme,
) {
    let Some(t) = state.listen.tuning.filter(|_| state.ui.listen_screen) else {
        return;
    };
    let n = view.n();
    let col = |hz: f64| {
        let x = freq_to_canvas_x(
            hz.clamp(view.left_hz, view.right_hz()),
            view.left_hz,
            view.bw,
            n,
        )?;
        Some(canvas.x + scale::canvas_x_to_col(x, n, canvas.width))
    };
    // A sideband's glass lies on its own side of the carrier.
    let (low, high) = t.mode.passband_hz(t.bandwidth_hz);
    let (Some(a), Some(b)) = (col(t.hz as f64 + low), col(t.hz as f64 + high)) else {
        return;
    };
    let glass = theme.passband();
    let edge = Style::default().fg(theme.border_default);
    let buf = f.buffer_mut();
    let rows = canvas.top()..canvas.bottom();
    for y in rows.filter(|_| !pictured) {
        for x in a..=b.min(canvas.right().saturating_sub(1)) {
            buf[(x, y)].set_bg(glass);
        }
        buf[(a, y)].set_char('▏').set_style(edge.bg(glass));
        if b < canvas.right() {
            buf[(b, y)].set_char('▕').set_style(edge.bg(glass));
        }
    }
    if let crate::signal::listen::SquelchKind::Snr { open_db } = state.listen.squelch {
        let level = floor_dbfs + open_db as f32;
        let frac = ((vert.max - level) / (vert.max - vert.min)).clamp(0.0, 1.0);
        let y = canvas.y + (frac * canvas.height.saturating_sub(1) as f32).round() as u16;
        let dash = Style::default().fg(theme.value_hi).bg(glass);
        for x in a + 1..b.min(canvas.right()) {
            if !pictured && buf[(x, y)].symbol() == " " {
                buf[(x, y)].set_char('╌').set_style(dash);
            }
        }
        let text = format!("SQL +{open_db:.0} dB");
        for (x, ch) in (b + 2..).zip(text.chars()) {
            if x < canvas.right() {
                buf[(x, y)].set_char(ch).set_fg(theme.value_hi);
            }
        }
    }
}

/// The glass behind the text written on it, where the glass is in a picture:
/// a cell with text on it is cut out of that.
fn glass_under_text(
    buf: &mut Buffer,
    canvas: Rect,
    view: &SpectrumView,
    glass: &Glass,
    ink: Color,
) {
    let Some((a, b)) = glass.pane else {
        return;
    };
    let col = |x: f64| canvas.x + scale::canvas_x_to_col(x, view.n(), canvas.width);
    for y in canvas.top()..canvas.bottom() {
        for x in col(a) + 1..col(b) {
            if !Canvas::seen_through(&buf[(x, y)]) {
                buf[(x, y)].set_bg(ink);
            }
        }
    }
}

/// Border set for the spectrum given its bond. `Bond::Below` drops the bottom
/// border (the waterfall's top border below becomes the shared ruler); otherwise
/// the panel is fully framed.
fn bond_borders(bond: Bond) -> Borders {
    if bond == Bond::Below {
        Borders::TOP | Borders::LEFT | Borders::RIGHT
    } else {
        Borders::ALL
    }
}

/// Bonded below, there is no bottom border to anchor `┗┛` against, so only the
/// top corners are reinforced.
fn corner_accents(f: &mut Frame, area: Rect, bond: Bond, border: Color) {
    if bond == Bond::Below {
        chrome::corner_accents_top(f, area, border);
    } else {
        chrome::corner_accents(f, area, border);
    }
}

/// The rows the instrument is carved into, given the panel's inner rect.
struct Rows {
    canvas: Rect,
    /// The frequency ruler, unless the bonded waterfall is carrying it.
    frequency: Option<Rect>,
    /// The tuning handle, in focus mode only.
    tuning: Option<Rect>,
    /// The dBFS gutter, the full height of the canvas.
    gutter: Rect,
}

impl Rows {
    /// Six columns of dBFS gutter, then the canvas with its optional rows below.
    fn split(inner: Rect, focused: bool, show_freq: bool) -> Self {
        let cols = Layout::default()
            .direction(Direction::Horizontal)
            .constraints([Constraint::Length(GUTTER_W), Constraint::Min(1)])
            .split(inner);

        let mut constraints = vec![Constraint::Min(4)];
        if show_freq {
            constraints.push(Constraint::Length(1));
        }
        if focused {
            constraints.push(Constraint::Length(1));
        }

        let rows = Layout::default()
            .direction(Direction::Vertical)
            .constraints(constraints.clone())
            .split(cols[1]);
        let gutter_rows = Layout::default()
            .direction(Direction::Vertical)
            .constraints(constraints)
            .split(cols[0]);

        Self {
            canvas: rows[0],
            frequency: show_freq.then(|| rows[1]),
            tuning: focused.then(|| rows[if show_freq { 2 } else { 1 }]),
            gutter: gutter_rows[0],
        }
    }
}

#[allow(clippy::too_many_arguments)]
fn draw_instrument(
    f: &mut Frame,
    inner: Rect,
    state: &crate::ui::View<'_>,
    theme: &crate::Theme,
    focused: bool,
    bond: Bond,
    view: &SpectrumView,
    fft: &crate::state::FftFrame,
    border: Color,
) {
    // Bonded below, the shared ruler covers the frequency scale, so that row is
    // reclaimed for the plot.
    let rows = Rows::split(inner, focused, bond != Bond::Below);
    let vert = Vertical::new(
        state.spectrum.y_min,
        state.spectrum.y_max,
        rows.canvas.height,
        theme,
    );
    let n = view.n();

    // Signal-characterization overlays belong to the lab_signal instrument only.
    let signal_overlay = state.ui.active_preset == "lab_signal";
    let obw = if signal_overlay && fft.occupied_bw_hz > 0 {
        let (lo, hi) = obw_bounds(fft.center_freq_hz, fft.occupied_bw_hz);
        (
            freq_to_canvas_x(lo, view.left_hz, view.bw, n),
            freq_to_canvas_x(hi, view.left_hz, view.bw, n),
        )
    } else {
        (None, None)
    };

    let cursor_x = state
        .spectrum
        .cursor_freq
        .and_then(|cf| freq_to_canvas_x(cf as f64, view.left_hz, view.bw, n));

    let markers = state
        .spectrum
        .markers
        .iter()
        .filter_map(|mk| {
            let at = |hz: f64| freq_to_canvas_x(hz, view.left_hz, view.bw, n);
            let (bw_lo, bw_hi) = match mk.channel_bw_hz {
                Some(ch) => {
                    let half = ch as f64 / 2.0;
                    (at(mk.freq_hz as f64 - half), at(mk.freq_hz as f64 + half))
                }
                None => (None, None),
            };
            let x = at(mk.freq_hz as f64);
            (x.is_some() || bw_lo.is_some() || bw_hi.is_some()).then_some(MarkerRules {
                x,
                bw_lo,
                bw_hi,
            })
        })
        .collect();

    // Lab "instrument mode" ghosts: a captured baseline and a set reference
    // level, drawn only in the measurement labs.
    let ghosts = if state.ui.is_lab_mode() {
        LabGhosts {
            trace: state.lab.ref_trace.clone(),
            ref_dbfs: state
                .lab
                .ref_dbfs
                .map(|r| r.clamp(vert.min, vert.max) as f64),
        }
    } else {
        LabGhosts {
            trace: None,
            ref_dbfs: None,
        }
    };

    let glass = glass(view, state, fft.noise_floor);
    let pictured = trace::draw(
        f,
        rows.canvas,
        view,
        &vert,
        Layers {
            rules: Rules {
                markers,
                obw,
                cursor: cursor_x,
            },
            ghosts,
            style: state.spectrum.style,
            noise_floor: fft.noise_floor,
            glass,
        },
        state.canvas(),
        theme,
    );

    if !pictured {
        band_edges(f, rows.canvas, view, state, theme);
    }
    passband(
        f,
        rows.canvas,
        view,
        &vert,
        state,
        fft.noise_floor,
        pictured,
        theme,
    );
    band_name(f, rows.canvas, view, state, theme);
    labels::band_plan(f, rows.canvas, view, theme);
    labels::peak_flags(f, rows.canvas, view, &vert, fft.noise_floor, theme);
    labels::marker_labels(f, rows.canvas, view, state, theme);
    if signal_overlay {
        labels::signal_annotations(
            f,
            rows.canvas,
            view,
            state,
            obw,
            fft.occupied_bw_hz,
            &vert,
            fft.noise_floor,
            theme,
        );
    }

    if pictured {
        glass_under_text(f.buffer_mut(), rows.canvas, view, &glass, theme.passband());
        if let Some(canvas) = state.canvas() {
            canvas.labelled(f.buffer_mut(), rows.canvas);
        }
    }

    if let Some(area) = rows.frequency {
        axes::frequency(f, area, rows.canvas.width, view, border, theme);
    }
    if let Some(area) = rows.tuning {
        let cursor = state
            .spectrum
            .cursor_freq
            .and_then(|cf| view.level_at(cf).map(|pwr| (cf as f64 / 1_000_000.0, pwr)));
        axes::tuning(
            f,
            area,
            state.radio.frequency,
            state.spectrum.step_hz,
            cursor,
            state.caps.level_unit.label(),
            theme,
        );
    }
    axes::db_gutter(f, rows.gutter, vert.min, vert.max, border, theme);
}

#[cfg(test)]
mod tests {
    /// On a band's Listen screen the spectrum marks where the band begins,
    /// with its name inside; with no band, no such rule.
    #[test]
    fn a_band_draws_its_edges_on_the_spectrum() {
        let mut m = crate::ui::panels::radio::listen::sample::listening();
        m.listen.tuning.as_mut().unwrap().hz = 87_600_000;
        let draw = |band: Option<&str>| {
            let ui = crate::ui::UiState {
                listen_screen: true,
                listen_band: band.and_then(crate::signal::listen::bands::band),
                ..Default::default()
            };
            let view = crate::ui::View::new(&m, &ui);
            crate::ui::fixture::draw_view(SpectrumPanel, 120, 16, &view)
        };
        let rows = draw(Some("fm_broadcast"));
        let all = rows.join("\n");
        assert!(all.contains("FM broadcast┆"), "{all}");
        let edge = |r: &String| r.chars().position(|c| c == '┆');
        let cols: Vec<_> = rows.iter().filter_map(edge).collect();
        assert!(cols.len() > 8, "{all}");
        assert!(
            cols.iter().all(|&c| c == cols[0]),
            "the rule wanders: {all}"
        );
        let plain = draw(None).join("\n");
        assert!(!plain.contains('┆'), "{plain}");
    }

    /// Where the terminal draws pictures the trace is one, the passband and
    /// the band's ends in it, with the labels as text on them.
    #[test]
    fn where_the_terminal_draws_pictures_the_trace_is_one() {
        let mut m = crate::ui::panels::radio::listen::sample::listening();
        let tuning = m.listen.tuning.as_mut().unwrap();
        tuning.hz = 87_600_000;
        let ui = crate::ui::UiState {
            listen_screen: true,
            listen_band: crate::signal::listen::bands::band("fm_broadcast"),
            ..Default::default()
        };
        let (buf, places) = crate::ui::fixture::on_canvas_with(SpectrumPanel, 120, 16, &m, &ui);
        assert_eq!(places, [Rect::new(1 + GUTTER_W, 1, 118 - GUTTER_W, 13)]);
        let on_it = |s: &str| places[0].positions().any(|at| buf[at].symbol() == s);
        for drawn in ["┆", "▏", "▕", "╌"] {
            assert!(!on_it(drawn), "{drawn} is in the picture");
        }
        let braille = |s: &str| s.chars().any(|c| ('\u{2800}'..='\u{28ff}').contains(&c));
        assert!(places[0].positions().all(|at| !braille(buf[at].symbol())));
        let row: String = (0..120).map(|x| buf[(x, 2)].symbol()).collect();
        assert!(row.contains("FM") && row.contains("broadcast"), "{row}");
    }

    /// A label on the glass keeps the glass behind it.
    #[test]
    fn text_on_the_passband_has_the_glass_behind_it() {
        let mut m = crate::ui::panels::radio::listen::sample::listening();
        m.waterfall.last_fft.as_mut().unwrap().noise_floor = -150.0;
        let ui = crate::ui::UiState {
            listen_screen: true,
            ..Default::default()
        };
        let (buf, places) = crate::ui::fixture::on_canvas_with(SpectrumPanel, 120, 16, &m, &ui);
        let glass = crate::Theme::sdr().passband();
        let lit = places[0].positions().filter(|&at| buf[at].bg == glass);
        let lit: Vec<_> = lit.collect();
        assert!(!lit.is_empty(), "no label on the glass");
        assert!(lit.iter().all(|&at| !Canvas::seen_through(&buf[at])));
    }

    use super::*;
    use std::sync::Arc;

    #[test]
    fn bond_below_drops_bottom_border() {
        // Bonded-below: no bottom border (the waterfall's top rule takes over);
        // every other edge stays.
        let b = bond_borders(Bond::Below);
        assert!(!b.contains(Borders::BOTTOM));
        assert!(b.contains(Borders::TOP | Borders::LEFT | Borders::RIGHT));
        // Standalone / above: fully framed.
        assert_eq!(bond_borders(Bond::None), Borders::ALL);
        assert_eq!(bond_borders(Bond::Above), Borders::ALL);
    }

    #[test]
    fn the_rows_shift_as_the_optional_ones_appear() {
        let inner = Rect {
            x: 0,
            y: 0,
            width: 100,
            height: 20,
        };
        // Bonded below and unfocused: the canvas gets every row.
        let bare = Rows::split(inner, false, false);
        assert_eq!(bare.canvas.height, 20);
        assert!(bare.frequency.is_none() && bare.tuning.is_none());
        // The ruler takes one row off the plot.
        let ruled = Rows::split(inner, false, true);
        assert_eq!(ruled.canvas.height, 19);
        assert_eq!(ruled.frequency.unwrap().y, 19);
        // Focused without a ruler: the tuning handle takes that row instead.
        let tuned = Rows::split(inner, true, false);
        assert_eq!(tuned.canvas.height, 19);
        assert_eq!(tuned.tuning.unwrap().y, 19);
        // Both: ruler first, handle under it.
        let full = Rows::split(inner, true, true);
        assert_eq!(full.canvas.height, 18);
        assert_eq!(full.frequency.unwrap().y, 18);
        assert_eq!(full.tuning.unwrap().y, 19);
        // The gutter always matches the canvas, or the dB labels drift off the trace.
        assert_eq!(full.gutter.height, full.canvas.height);
        assert_eq!(full.gutter.width, 6);
    }

    #[test]
    fn direct_trace_coordinates_map_through_the_spectrum_view() {
        let frequencies = [100_u64, 200, 300];
        let (axis_start_hz, span_hz) = crate::signal::power::trace_window(&frequencies).unwrap();
        let bins = Arc::new(vec![-90.0, -60.0, -80.0]);
        let frame = crate::state::FftFrame {
            bins_dbfs: Arc::clone(&bins),
            peak_hold: Arc::clone(&bins),
            noise_floor: -90.0,
            center_freq_hz: 200,
            axis_start_hz,
            sample_rate: span_hz,
            timestamp: std::time::Instant::now(),
            peak_to_nf_db: 30.0,
            occupied_bw_hz: 0,
            enbw_hz: 100.0,
            bin_axis: crate::state::BinAxis::MeasuredPoints,
        };
        let view = SpectrumView::from_frame(&frame, None, 1, None).unwrap();

        for (index, frequency) in frequencies.into_iter().enumerate() {
            assert_eq!(view.freq_of_bin(index), frequency as f64);
        }
    }
}

#[cfg(test)]
mod zoom_tests {
    use super::*;
    use crate::state::SdrMetrics;
    use crate::ui::fixture::draw;

    fn tuned() -> SdrMetrics {
        SdrMetrics::fixture().streaming().with_carrier(0.0, 40.0)
    }

    #[test]
    fn level_axis_and_noise_floor_keep_the_iq_readout() {
        let mut state = tuned();
        let ui = crate::ui::UiState {
            active_preset: "lab_signal".into(),
            ..crate::ui::UiState::default()
        };
        for (min, max) in [(-120.0, 0.0), (-110.0, -10.0)] {
            state.spectrum.y_min = min;
            state.spectrum.y_max = max;
            let rows = crate::ui::fixture::draw_view(
                SpectrumPanel,
                100,
                20,
                &crate::ui::View::new(&state, &ui),
            );
            let gutter: String = rows
                .iter()
                .skip(1)
                .take(18)
                .flat_map(|row| row.chars().skip(1).take(6))
                .collect();
            assert!(gutter.contains(&format!("{min:.0}")), "{gutter}");
            assert!(gutter.contains(&format!("{max:.0}")), "{gutter}");
            assert!(rows.join("\n").contains("noise floor -100 dBFS"));
        }
    }

    /// The frequency axis has to narrow with the zoom even when the spectrum is
    /// standalone.
    ///
    /// It used to apply `hz_zoom` only when bonded below the waterfall, which made
    /// `+` and `-` dead keys in the `spectrum` preset and dropped a zoom set on the
    /// Command Rail the moment you pressed `[2]` to look at the same signal larger.
    #[test]
    fn the_standalone_spectrum_honours_the_shared_zoom() {
        let mut m = tuned();
        let wide = draw(SpectrumPanel, 100, 20, &m).join("\n");
        assert!(wide.contains("95.00M"), "unzoomed span missing:\n{wide}");
        assert!(wide.contains("105.00M"), "unzoomed span missing:\n{wide}");

        m.waterfall.hz_zoom = 4;
        let narrow = draw(SpectrumPanel, 100, 20, &m).join("\n");
        assert!(
            !narrow.contains("95.00M"),
            "the zoomed plot still spans the whole capture:\n{narrow}"
        );
        assert!(
            narrow.contains("100.00M"),
            "the zoom should stay centred on the tuning:\n{narrow}"
        );
    }

    /// Zooming in narrows monotonically, and zoom 1 is the whole span.
    #[test]
    fn each_zoom_step_shows_less_of_the_band() {
        let mut m = tuned();
        let mut previous: Option<String> = None;
        for zoom in [1u32, 2, 4, 8] {
            m.waterfall.hz_zoom = zoom;
            let out = draw(SpectrumPanel, 100, 20, &m).join("\n");
            if let Some(prev) = &previous {
                assert_ne!(
                    &out, prev,
                    "zoom ×{zoom} drew the same span as the step before"
                );
            }
            assert!(
                out.contains("100.00M"),
                "zoom ×{zoom} lost the tuned centre:\n{out}"
            );
            previous = Some(out);
        }
    }
}
