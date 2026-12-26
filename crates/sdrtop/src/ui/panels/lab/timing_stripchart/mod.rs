// SPDX-License-Identifier: GPL-3.0-or-later
// Copyright (C) 2026 MusiThang <viktor.laszlo92@protonmail.com>

//! `timing_stripchart` - the centrepiece of the `lab_timing` bench.
//!
//! A real-time strip chart of the per-callback interval deviation from the
//! expected period (`state.timing.cb_deviations_us`, newest last). Positive bars
//! are late deliveries, negative are early; the deadline budget is drawn as a
//! faint guide line and, more usefully, every bar is coloured the instant it
//! crosses the budget, so late callbacks redden in place. Spikes beyond the axis
//! clamp and are tagged in the direction they blew out: `▲` at the top for a late
//! (positive) overrun, `▼` at the bottom for an early (negative) one.
//!
//! Split like `sweep_panel`, because it is the same kind of instrument -
//! coordinates, then the plotted data, then the text around it:
//!
//! - [`scale`]: the axis anchored to the budget, the gutter, the label and band
//!   rows.
//! - [`severity`]: how bad a column is and which way it blew out.
//! - [`chart`]: the strip.
//! - [`stats`]: the inset numbers the plot cannot show.
//! - [`captions`]: the description, the colour key and the window legend.

mod captions;
mod chart;
mod scale;
mod severity;
mod stats;

use ratatui::{
    layout::{Constraint, Direction, Layout, Rect},
    style::Style,
    text::{Line, Span},
    widgets::Paragraph,
    Frame,
};

use crate::ui::panel::{Panel, PanelChrome, Staleness};

pub struct TimingStripchartPanel;

impl Panel for TimingStripchartPanel {
    fn name(&self) -> &'static str {
        "timing_stripchart"
    }
    fn min_size(&self) -> (u16, u16) {
        (48, 12)
    }

    fn chrome(&self, state: &crate::ui::View<'_>) -> PanelChrome {
        PanelChrome::new(match state.caps.delivery {
            // A pull backend has no callbacks; the plot is of read gaps.
            crate::hardware::DeliveryModel::Push => "Callback Interval",
            crate::hardware::DeliveryModel::Pull => "Read Interval",
            crate::hardware::DeliveryModel::Relayed => "Delivery Interval",
        })
        .stale_when(Staleness::NotStreaming)
        .suffix(" \u{00b7} Real-Time Strip Chart")
    }

    fn render(
        &self,
        f: &mut Frame,
        inner: Rect,
        state: &crate::ui::View<'_>,
        theme: &crate::Theme,
        _focused: bool,
    ) {
        if inner.width == 0 || inner.height == 0 {
            return;
        }
        let stale = !state.radio.hw_streaming;
        let t = &state.timing;

        let rows = Layout::default()
            .direction(Direction::Vertical)
            .constraints([
                Constraint::Length(1), // description
                Constraint::Length(1), // stats line
                Constraint::Length(1), // blank
                Constraint::Min(3),    // chart
                Constraint::Length(1), // colour key
                Constraint::Length(1), // window legend
            ])
            .split(inner);

        f.render_widget(
            Paragraph::new(Line::from(vec![
                Span::raw(" "),
                Span::styled(
                    captions::description(inner.width as usize, state.caps.delivery),
                    Style::default().fg(theme.label),
                ),
            ])),
            rows[0],
        );
        f.render_widget(
            Paragraph::new(stats::line(t, state.caps.delivery, stale, theme)),
            rows[1],
        );
        let reference = super::timing_stripchart::scale::Reference::of(
            state.caps.delivery,
            &t.cb_deviations_us,
            t.deadline_budget_us,
            t.cb_period_expected,
        );
        let canvas = state.canvas();
        chart::draw(f, rows[3], t, &reference, stale, canvas, theme);
        f.render_widget(
            Paragraph::new(captions::key_row(&reference, state.caps.delivery, theme)),
            rows[4],
        );
        f.render_widget(
            Paragraph::new(captions::window_row(
                rows[3].width,
                t,
                state.caps.delivery,
                stale,
                theme,
            )),
            rows[5],
        );
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::state::SdrMetrics;
    use crate::ui::fixture::draw;

    const W: u16 = 80;
    const H: u16 = 18;

    fn live() -> SdrMetrics {
        SdrMetrics::fixture().streaming().with_timing(0.4)
    }

    /// The three "nothing to plot" states each say why, rather than drawing an
    /// empty grid the reader has to interpret.
    #[test]
    fn an_empty_chart_says_why() {
        let idle = draw(TimingStripchartPanel, W, H, &SdrMetrics::fixture()).join("\n");
        assert!(idle.contains("IDLE"), "{idle}");
        assert!(idle.contains("RX stopped"), "{idle}");

        let mut waiting = live();
        waiting.timing.cb_deviations_us.clear();
        let out = draw(TimingStripchartPanel, W, H, &waiting).join("\n");
        assert!(out.contains("waiting for callbacks"), "{out}");
    }

    /// The axis is anchored to the budget, so its labels are a function of the
    /// budget rather than of whatever the worst sample happened to be.
    #[test]
    fn the_axis_is_anchored_to_the_budget_not_the_peak() {
        let calm = live();
        let full = scale::full_scale_us(calm.timing.deadline_budget_us);
        let calm_out = draw(TimingStripchartPanel, W, H, &calm).join("\n");
        assert!(
            calm_out.contains(&scale::fmt_axis(full)),
            "top label {} missing:\n{calm_out}",
            scale::fmt_axis(full)
        );

        // A huge spike must not move the axis.
        let mut spiky = live();
        spiky.timing.cb_deviations_us[5] = 500_000;
        let spiky_out = draw(TimingStripchartPanel, W, H, &spiky).join("\n");
        assert!(
            spiky_out.contains(&scale::fmt_axis(full)),
            "the axis moved under a spike:\n{spiky_out}"
        );
    }

    /// A spike past the axis is tagged in the direction it left, so a clamped bar
    /// is not mistaken for one that merely reached the top.
    #[test]
    fn spikes_past_the_axis_are_tagged_in_their_direction() {
        // The chart plots the *last* two samples per column, so a spike has to
        // be near the end of the series to be on screen at all.
        let mut late = live();
        let n = late.timing.cb_deviations_us.len();
        late.timing.cb_deviations_us[n - 4] = 400_000;
        let out = draw(TimingStripchartPanel, W, H, &late).join("\n");
        assert!(out.contains('\u{25B2}'), "no late-spike tag:\n{out}");

        let mut early = live();
        early.timing.cb_deviations_us[n - 4] = -400_000;
        let out = draw(TimingStripchartPanel, W, H, &early).join("\n");
        assert!(out.contains('\u{25BC}'), "no early-spike tag:\n{out}");
    }

    /// In pixels the strip is a picture beside its scale, and a spike off the
    /// scale still has its tag where it had it.
    #[test]
    fn in_pixels_a_spike_keeps_its_tag() {
        let mut m = live();
        let n = m.timing.cb_deviations_us.len();
        m.timing.cb_deviations_us[n - 4] = 400_000;
        m.timing.cb_deviations_us[n - 9] = -400_000;
        let text = draw(TimingStripchartPanel, W, H, &m);
        let (buf, places) = crate::ui::fixture::on_canvas(TimingStripchartPanel, W, H, &m);
        assert_eq!(places.len(), 1);
        let mut tags = 0;
        for (y, line) in text.iter().enumerate() {
            for (x, c) in line.chars().enumerate() {
                let at = ratatui::layout::Position::new(x as u16, y as u16);
                let tag = matches!(c, '\u{25B2}' | '\u{25BC}');
                tags += usize::from(tag);
                if tag || !places[0].contains(at) {
                    assert_eq!(buf[at].symbol(), c.to_string(), "at {at:?}");
                } else {
                    assert_eq!(buf[at].symbol(), " ", "at {at:?}");
                }
            }
        }
        assert_eq!(tags, 2, "{}", text.join("\n"));
    }

    /// The legend names the budget the guide line marks, so the two cannot say
    /// different numbers.
    #[test]
    fn the_legend_names_the_budget_the_guide_marks() {
        let m = live();
        let out = draw(TimingStripchartPanel, W, H, &m).join("\n");
        assert!(
            out.contains(&format!(
                "{} \u{00b5}s deadline",
                m.timing.deadline_budget_us
            )),
            "{out}"
        );
    }

    /// The description is never clipped: at every width the panel can be given,
    /// the sentence it picked ends where it means to.
    #[test]
    fn the_description_is_never_cut_off() {
        let m = live();
        let (min_w, _) = TimingStripchartPanel.min_size();
        for w in [min_w, 56, 60, 80, 100, 113, 140, 200] {
            let out = draw(TimingStripchartPanel, w, H, &m);
            // Row 1 is the description; strip the frame the engine drew round it.
            let desc = out[1].trim_matches(|c| c == '\u{2502}').trim();
            assert!(
                !desc.is_empty(),
                "width {w}: no description at all:\n{}",
                out.join("\n")
            );
            assert_eq!(
                desc,
                super::captions::description(w as usize - 2, crate::hardware::DeliveryModel::Push),
                "width {w}: drew a form the width does not select"
            );
        }
    }

    #[test]
    fn it_fits_every_size_the_layout_can_hand_it() {
        let m = live();
        let (min_w, min_h) = TimingStripchartPanel.min_size();
        for (w, h) in [(min_w, min_h), (60, 14), (W, H), (140, 30)] {
            let out = draw(TimingStripchartPanel, w, h, &m);
            assert_eq!(out.len(), h as usize, "{w}x{h}: wrong row count");
            assert!(
                out.iter().all(|l| l.chars().count() <= w as usize),
                "{w}x{h}: a row overran the panel"
            );
        }
    }

    /// The strip chart's inset line and legend must not talk about a budget on a
    /// pull backend. Alongside the banner, the footer and the numbers column,
    /// this was the fourth place on one screen saying "over budget" about a link
    /// that was losing nothing.
    #[test]
    fn the_strip_chart_drops_the_budget_language_for_a_pull_backend() {
        let pull = SdrMetrics::fixture()
            .streaming()
            .with_timing(4.7)
            .pulling(0.65);
        let out = draw(TimingStripchartPanel, 96, 20, &pull).join("\n");
        assert!(
            !out.contains("over budget"),
            "a pull loop was measured against a deadline:\n{out}"
        );
        assert!(out.contains("65 %"), "no occupancy figure:\n{out}");
        assert!(
            out.contains("scaled to the read gaps"),
            "legend does not say what the axis is:\n{out}"
        );
        // The geometry, not only the words. The axis used to be anchored to the
        // deadline budget on both models, which put every read gap off scale and
        // tagged every column, so the plot came out a solid block of red on a
        // link the same screen graded Excellent.
        assert!(
            !out.contains("\u{25B2}") && !out.contains("\u{25BC}"),
            "a pull loop's own rhythm was tagged as spikes:\n{out}"
        );

        // The push device keeps every word of it.
        let push = SdrMetrics::fixture().streaming().with_timing(4.7);
        let out = draw(TimingStripchartPanel, 96, 20, &push).join("\n");
        assert!(out.contains("over budget"), "{out}");
        assert!(out.contains("deadline"), "{out}");
    }

    /// A relayed stream is plotted as a pull's is, scaled to its gaps and
    /// with no budget, and named for what it is: deliveries from a service,
    /// with how long the service held them.
    #[test]
    fn the_strip_chart_plots_a_relayed_stream_as_deliveries() {
        let m = SdrMetrics::fixture()
            .streaming()
            .with_timing(4.7)
            .relayed(31_200, 0);
        let out = draw(TimingStripchartPanel, 96, 20, &m).join("\n");
        assert!(out.contains("Delivery Interval"), "{out}");
        assert!(!out.contains("over budget"), "{out}");
        assert!(out.contains("held \u{2264} 31.200 ms"), "{out}");
        assert!(out.contains("scaled to the delivery gaps"), "{out}");
        assert!(out.contains("one point per delivery"), "{out}");
        assert!(
            !out.contains("\u{25B2}") && !out.contains("\u{25BC}"),
            "{out}"
        );
    }
}
