// SPDX-License-Identifier: GPL-3.0-or-later
// Copyright (C) 2026 MusiThang <viktor.laszlo92@protonmail.com>

use ratatui::{
    layout::Rect,
    style::{Color, Modifier, Style},
    text::{Line, Span},
    widgets::Paragraph,
    Frame,
};

use crate::hardware::StageReading;
use crate::state::SdrMetrics;
use crate::ui::chrome::frame;
use crate::ui::panel::{Panel, PanelChrome};
use crate::ui::panels::radio::listen::hero::fit;
use crate::ui::widgets::band_plan::band_at;
use crate::ui::widgets::charts::gain_bar_colored;

pub struct HeaderPanel;

/// A "breathing" RX status dot that cycles small→large→small on a ~0.9 s loop.
/// Pure glyph animation - the badge colours never change. All four glyphs are a
/// single terminal column, so the badge width (and the header gap math) is fixed.
/// Only animates while frames are flowing (RX), which is exactly when the UI
/// is already redrawing, so it costs no extra wakeups. `drawn_at_ms` is when
/// the frame is drawn (`UiState::drawn_at_ms`): the lamp reads the clock the
/// app gave the frame, never the wall clock itself, so the same state draws
/// the same header.
fn rx_pulse_glyph(drawn_at_ms: u128) -> &'static str {
    const FRAMES: [&str; 4] = ["\u{2219}", "\u{2022}", "\u{25CF}", "\u{2022}"]; // ∙ • ● •
    FRAMES[((drawn_at_ms / 220) % FRAMES.len() as u128) as usize]
}

/// A dot-leader span that fills `gap` columns: ` ······ ` (one space at each
/// end, dim dots between), connecting a left field to a right one like an
/// engraved instrument readout. Falls back to plain spaces when too short.
fn leader(gap: usize, color: ratatui::style::Color) -> Span<'static> {
    if gap >= 4 {
        Span::styled(
            format!(" {} ", "·".repeat(gap - 2)),
            Style::default().fg(color),
        )
    } else {
        Span::raw(" ".repeat(gap))
    }
}

/// Returns (filled_str, empty_str). Each string is exactly `n` terminal columns.
/// Uses continuous ⅛-block glyphs for smooth sub-cell resolution.
/// Shared with the command rail so the gain bars read identically there.
pub(crate) fn gain_bar(gain: u32, max_gain: u32, n: usize) -> (String, String) {
    crate::ui::widgets::charts::eighth_block_bar(gain, max_gain, n)
}

/// Power-of-ten exponent (in Hz) of the digit the current tuning step acts on:
/// 1 kHz→3, 10 kHz→4, 100 kHz→5, 1 MHz→6, 10 MHz→7. Coarse-but-non-decade steps
/// (5 kHz, 25 kHz, 500 kHz, 5 MHz) collapse onto their leading digit's place,
/// which is the digit a user reads as "the one I'm moving".
fn step_place_exp(step_hz: u64) -> u32 {
    let mut e = 0u32;
    let mut s = step_hz.max(1);
    while s >= 10 {
        s /= 10;
        e += 1;
    }
    e
}

/// Segmented VFO frequency readout: the MHz value rendered digit-by-digit with a
/// thin gap between every character, and the single digit the current tuning step
/// moves underlined + brightened - so you can see at a glance which place `← →`
/// will change. The decimal point is dimmed. Returns the spans; width varies with
/// The MHz readout string the VFO renders, e.g. `"145.500"`. Shared so the big
/// freq-hero formats the frequency identically and the active-digit index lines
/// up with the same characters.
pub(crate) fn vfo_string(freq_hz: u64) -> String {
    format!("{:.3}", freq_hz as f64 / 1_000_000.0)
}

/// Char index (in [`vfo_string`]) of the digit the current tuning step moves, if
/// that digit is on screen. Shared by the small VFO and the big freq-hero so they
/// underline / colour the *same* digit.
pub(crate) fn active_digit_idx(freq_hz: u64, step_hz: u64) -> Option<usize> {
    let s = vfo_string(freq_hz);
    let dot_pos = s.find('.').unwrap_or(s.len());
    let exp = step_place_exp(step_hz);
    if exp >= 6 {
        let from_right = (exp - 6) as usize; // 0 = ones-MHz digit (just left of '.')
        (from_right < dot_pos).then(|| dot_pos - 1 - from_right)
    } else if (3..=5).contains(&exp) {
        Some(dot_pos + 1 + (5 - exp) as usize) // 5→.1xx, 4→..1x, 3→...1
    } else {
        None
    }
}

/// the number of MHz digits (the caller measures it for layout). Shared with the
/// command rail's freq-hero so the segmented readout + active-digit cue match.
pub(crate) fn vfo_spans(
    freq_hz: u64,
    step_hz: u64,
    digit: ratatui::style::Color,
    dot: ratatui::style::Color,
    active: ratatui::style::Color,
) -> Vec<Span<'static>> {
    let s = vfo_string(freq_hz); // e.g. "145.500"
    let active_idx = active_digit_idx(freq_hz, step_hz);

    let chars: Vec<char> = s.chars().collect();
    let mut spans = Vec::with_capacity(chars.len() * 2);
    for (i, c) in chars.iter().enumerate() {
        if i > 0 {
            spans.push(Span::raw(" "));
        }
        let style = if Some(i) == active_idx {
            Style::default()
                .fg(active)
                .add_modifier(Modifier::BOLD | Modifier::UNDERLINED)
        } else if *c == '.' {
            Style::default().fg(dot)
        } else {
            Style::default().fg(digit).add_modifier(Modifier::BOLD)
        };
        spans.push(Span::styled(c.to_string(), style));
    }
    spans
}

/// Returns the number of space characters needed between the fw-version field
/// and the right-aligned "AMP … USB …" section in the top band.
/// All length arguments are in terminal columns (chars, not bytes).
fn top_band_gap(
    board_name_len: usize,
    badge_len: usize,
    fw_value_len: usize,
    amp_val_len: Option<usize>,
    usb_val_len: usize,
    inner_width: u16,
) -> usize {
    // left side: " " + " DeviceName " + "  " + " BADGE " + "  " + "hackrf fw " + fw_val
    let left = 1 + (2 + board_name_len) + 2 + badge_len + 2 + 10 + fw_value_len;
    // right side: "AMP "(4) + amp_val + "  ·  "(5) + "USB "(4) + usb_val + "  "(2)
    //
    // `None` is a device with no front end boost, which draws neither the label
    // nor the value. Passing 0 instead would leave a four column hole at the
    // right edge, because the label is part of the field.
    let boost = amp_val_len.map_or(0, |n| 4 + n);
    let right = boost + 5 + 4 + usb_val_len + 2;
    (inner_width as usize).saturating_sub(left + right)
}

/// The recording chip, while an IQ recording runs: `● REC 12.4 s · 496 MB`,
/// a second chip in the warning colour, `lost 3.2 ms`, from the first missing
/// sample on, `radio dropped 7` when the radio counted drops of its own, and
/// `short 31 %` when the radio delivers less than its rate without reporting
/// it. Empty otherwise.
///
/// The length is the file's, samples over rate, not the wall clock's: a
/// recording that lost blocks is shorter than the time it ran, and the chip
/// beside it says by how much.
fn record_chips(state: &SdrMetrics, theme: &crate::Theme) -> Vec<Span<'static>> {
    let Some(p) = state.record.current.as_ref().filter(|p| p.ended.is_none()) else {
        return Vec::new();
    };
    let chip = |text: String, bg: Color| {
        Span::styled(
            text,
            Style::default()
                .fg(Color::Rgb(15, 4, 4))
                .bg(bg)
                .add_modifier(Modifier::BOLD),
        )
    };
    let secs = p.pairs as f64 / p.rate_hz.max(1.0);
    let mut spans = vec![
        Span::raw("  "),
        chip(
            format!(
                " \u{25cf} REC {secs:.1} s \u{b7} {:.0} MB ",
                p.bytes as f64 / 1e6
            ),
            theme.status_crit,
        ),
    ];
    if p.lost > 0 {
        spans.push(Span::raw(" "));
        spans.push(chip(
            format!(" lost {:.1} ms ", p.lost as f64 / p.rate_hz.max(1.0) * 1e3),
            theme.status_warn,
        ));
    }
    // Drops the radio counted in itself: in the file as marked stretches.
    if let Some(n) = p.radio_drops.filter(|&n| n > 0) {
        spans.push(Span::raw(" "));
        spans.push(chip(format!(" radio dropped {n} "), theme.status_warn));
    }
    // Samples the radio never delivered and never reported: the file's
    // positions are not its times.
    if let Some(short) = p.short {
        spans.push(Span::raw(" "));
        spans.push(chip(
            format!(" short {:.0} % ", short * 100.0),
            theme.status_warn,
        ));
    }
    spans
}

/// Why nothing is received though it was asked for, in at most `room` columns:
/// the stream ended by itself, or did not start. `None` while it runs, after
/// it was stopped on request, and where there is no room to say anything.
///
/// Said here because a screen without a log has nowhere else for it, and there
/// `Space` looked as if it did nothing.
fn stopped_why(state: &SdrMetrics, room: usize) -> Option<String> {
    if state.radio.hw_streaming || state.observer.active {
        return None;
    }
    // The start is the later of the two: a stream that starts clears both.
    let (why, key) = match (&state.radio.start_failed, &state.radio.stream_ended) {
        (Some(why), _) => (format!("\u{25b2} did not start: {why}"), ""),
        (None, Some(why)) => (
            format!("\u{25b2} stopped by itself: {why}"),
            // Some radios' reasons name the key themselves.
            if why.contains("[Space]") {
                ""
            } else {
                " \u{b7} [Space] tries again"
            },
        ),
        (None, None) => return None,
    };
    let whole = format!("{why}{key}");
    if whole.chars().count() <= room {
        return Some(whole);
    }
    (room >= 12).then(|| fit(&why, room))
}

fn top_band_line(
    state: &SdrMetrics,
    drawn_at_ms: u128,
    theme: &crate::Theme,
    inner_width: u16,
) -> Line<'static> {
    use ratatui::style::Color;

    // --- Status badge ---
    // RX uses a breathing dot; IDLE/OBSERVER are steady. Every variant is 6
    // columns so `top_band_gap` stays valid.
    let (badge_text, badge_bg, badge_fg): (String, Color, Color) = if state.observer.active {
        (
            " ◈ OBSERVER ".to_string(),
            theme.observer,
            Color::Rgb(4, 6, 15),
        )
    } else if state.radio.hw_streaming {
        (
            format!(" {} RX ", rx_pulse_glyph(drawn_at_ms)),
            theme.status_ok,
            Color::Rgb(3, 15, 6),
        )
    } else {
        (
            " ○ IDLE ".to_string(),
            theme.status_warn,
            Color::Rgb(10, 7, 0),
        )
    };
    let badge_len = badge_text.chars().count();

    // --- Firmware version + label ---
    // Mayhem nightly: "n_XXXXXX"; Mayhem release: "vX.Y.Z" → label as "mayhem fw "
    // Standard HackRF firmware ("2024.02.1", "git-...") → label as "hackrf fw "
    // Both labels are exactly 10 chars so top_band_gap stays valid.
    // Firmware field. A device with no firmware of its own names its software
    // stack instead, and **the backend says which** rather than the header
    // working it out: this used to ask whether the gain model was single-knob,
    // which meant a SoapySDR device with one gain control introduced itself as
    // an RTL-SDR the moment there was a third backend. All labels are exactly 10
    // columns so top_band_gap stays valid.
    let (fw_val, fw_label): (std::sync::Arc<str>, &str) = if let Some(stack) = &state.system.stack {
        let v: std::sync::Arc<str> = if state.observer.active {
            std::sync::Arc::from("—")
        } else {
            std::sync::Arc::clone(&stack.value)
        };
        (v, stack.label)
    } else if state.observer.active {
        (std::sync::Arc::from("—"), "hackrf fw ")
    } else {
        let is_mayhem = state.system.fw_version.starts_with("n_")
            || (state.system.fw_version.starts_with('v')
                && state
                    .system
                    .fw_version
                    .chars()
                    .nth(1)
                    .is_some_and(|c| c.is_ascii_digit()));
        let label = if is_mayhem {
            "mayhem fw "
        } else {
            "hackrf fw "
        };
        (state.system.fw_version.clone(), label)
    };
    let fw_color = if state.observer.active {
        theme.label
    } else {
        theme.value
    };
    let fw_len = fw_val.chars().count();

    // --- AMP value (always 3 terminal columns) ---
    let (amp_val, amp_color) = if state.observer.active {
        ("—  ".to_string(), theme.label)
    } else if state.radio.amp_enabled {
        ("ON ".to_string(), theme.value_hi)
    } else {
        ("OFF".to_string(), theme.label)
    };

    // --- USB value (always 9 terminal columns) ---
    let (usb_val, usb_color) = if state.radio.hw_streaming && state.radio.current_throughput_bps > 0
    {
        let mb = state.radio.current_throughput_bps as f64 / 1_000_000.0;
        (format!("{:4.1} MB/s", mb), theme.value)
    } else {
        ("—        ".to_string(), theme.label) // 1 + 8 spaces = 9 chars
    };

    // --- Gap ---
    let board_len = state.system.board_name.chars().count();
    let mut recording = record_chips(state, theme);
    // A filter switched in where the radio is tuned: every level on the deck
    // is read through it.
    if let Some(filter) = state.radio.filter_in {
        recording.extend([
            Span::raw("  "),
            Span::styled(
                format!("{} IN", filter.to_uppercase()),
                Style::default()
                    .fg(theme.status_warn)
                    .add_modifier(Modifier::BOLD),
            ),
        ]);
    }
    // Another program transmitting on this radio: what is received carries
    // its leak.
    if state.radio.other_tx.is_some() {
        recording.extend([
            Span::raw("  "),
            Span::styled(
                "TRANSMITTING TOO",
                Style::default()
                    .fg(theme.status_warn)
                    .add_modifier(Modifier::BOLD),
            ),
        ]);
    }
    let recording_len: usize = recording.iter().map(|s| s.content.chars().count()).sum();
    let gap = top_band_gap(
        board_len,
        badge_len,
        fw_len,
        state.caps.gain.has_boost().then(|| amp_val.chars().count()),
        usb_val.chars().count(),
        inner_width,
    )
    .saturating_sub(recording_len);

    let mut spans = vec![
        Span::raw(" "),
        Span::styled(
            format!(" {} ", state.system.board_name),
            Style::default()
                .fg(theme.value_hi)
                .bg(Color::Rgb(20, 25, 38))
                .add_modifier(Modifier::BOLD),
        ),
        Span::raw("  "),
        Span::styled(
            badge_text,
            Style::default()
                .fg(badge_fg)
                .bg(badge_bg)
                .add_modifier(Modifier::BOLD),
        ),
    ];
    spans.extend(recording);
    spans.extend([
        Span::raw("  "),
        Span::styled(fw_label, Style::default().fg(theme.label)),
        Span::styled(fw_val.to_string(), Style::default().fg(fw_color)),
    ]);
    // Two columns before it, and a stretch of the leader after.
    match stopped_why(state, gap.saturating_sub(6)) {
        Some(why) => {
            let left = gap - 2 - why.chars().count();
            let warn = Style::default().fg(theme.status_warn);
            spans.extend([Span::raw("  "), Span::styled(why, warn)]);
            spans.push(leader(left, theme.border_dim));
        }
        None => spans.push(leader(gap, theme.border_dim)),
    }
    spans.extend([
        // HackRF's RF amp or RTL-SDR's tuner AGC - both 3-char labels, so the
        // "{label} " field stays 4 columns and top_band_gap remains valid.
        //
        // A device with neither gets neither, the same as the rail and the
        // micro gain view: an `AGC OFF` for a stage that is not in the radio
        // sends the reader looking for the key that turns it on.
        Span::styled(
            if state.caps.gain.has_boost() {
                format!("{} ", state.caps.gain.boost_label())
            } else {
                String::new()
            },
            Style::default().fg(theme.label),
        ),
        Span::styled(
            if state.caps.gain.has_boost() {
                amp_val
            } else {
                String::new()
            },
            Style::default().fg(amp_color),
        ),
        Span::raw("  ·  "),
        Span::styled("USB ", Style::default().fg(theme.label)),
        Span::styled(usb_val, Style::default().fg(usb_color)),
        Span::raw("  "),
    ]);
    Line::from(spans)
}

/// Compact frequency label for the tuning-range end-caps: "1M", "145M", "1.8G",
/// "6G", "24M", "300k". Whole GHz values drop the decimal ("6G", not "6.0G").
fn fmt_freq_compact(hz: u64) -> String {
    if hz >= 1_000_000_000 {
        let g = hz as f64 / 1e9;
        if (g - g.round()).abs() < 0.05 {
            format!("{:.0}G", g)
        } else {
            format!("{:.1}G", g)
        }
    } else if hz >= 1_000_000 {
        format!("{:.0}M", hz as f64 / 1e6)
    } else if hz >= 1_000 {
        format!("{}k", hz / 1_000)
    } else {
        format!("{hz}")
    }
}

/// Logarithmic position (0..1) of `freq` within the tunable range `[min,max]`.
/// Log, because a receiver's span is enormous (MHz…GHz) - a linear bar would
/// Perceptual exponent for the tuning-dial position. A pure-log axis pushes the
/// low end too far right (1 MHz…120 MHz already eats ~55 % of the bar, then the
/// whole GHz range crawls in the remaining 45 %). A pure-linear axis does the
/// opposite - it crushes everything below ~1 GHz into the first columns. `0.4`
/// is the middle ground: it spreads VHF/UHF readably while still moving the
/// needle at a steady pace up into the GHz range.
const DIAL_GAMMA: f64 = 0.4;

/// Position (0..1) of `freq` within the tunable range `[min,max]` on a `γ`-power
/// axis (see [`DIAL_GAMMA`]). Clamped to the range.
fn range_frac(freq: u64, min: u64, max: u64) -> f64 {
    let lo = (min.max(1) as f64).powf(DIAL_GAMMA);
    let hi = (max.max(1) as f64).powf(DIAL_GAMMA);
    if hi <= lo {
        return 0.0;
    }
    let f = (freq as f64)
        .clamp(min as f64, max as f64)
        .max(1.0)
        .powf(DIAL_GAMMA);
    ((f - lo) / (hi - lo)).clamp(0.0, 1.0)
}

/// A plain ruled `├───────┤` rule - fallback for terminals too narrow to fit the
/// live tuning strip.
fn plain_separator(theme: &crate::Theme, outer_width: u16) -> Line<'static> {
    let fill = (outer_width as usize).saturating_sub(2);
    Line::from(vec![
        Span::styled("├", Style::default().fg(theme.border_dim)),
        Span::styled("─".repeat(fill), Style::default().fg(theme.border_default)),
        Span::styled("┤", Style::default().fg(theme.border_dim)),
    ])
}

/// The header's central rule, repurposed from a static "FREQUENCY" label into a
/// live tuning dial: a `γ`-power position bar across the device's whole tunable
/// range, end-capped by the range limits, with a lit `━` rail behind a `◆` needle
/// at the current frequency - and the **band name riding the needle** (e.g.
/// `◆╴2m╶`), so the band you're in sits exactly where the eye lands. `outer_width`
/// is the FULL panel width; rendered at the outer Rect so `├`/`┤` overwrite `│`.
fn band_strip_line(
    state: &crate::ui::View<'_>,
    theme: &crate::Theme,
    outer_width: u16,
) -> Line<'static> {
    if state.ui.is_net_section() {
        return net_band_strip(state, theme, outer_width);
    }
    // Inside NET the rail spans the band being worked, not the radio's whole
    // tuning range. A HackRF reaches 6 GHz, so on its own rail every channel in
    // the 2.4 GHz band lands in the same column and the marker never moves. The
    // rail is there to show where you are; over the wrong range it shows nothing.
    // The compact formatter speaks in decades and cannot say 2483.5: it renders
    // the two edges as "2.4G" and "2.5G", which look like a hundred megahertz
    // apart and put the top of the band above where it ends. Inside NET the
    // labels are megahertz.
    let (fmin, fmax, lo, hi) = if state.ui.is_net_section() {
        use crate::signal::net::band::{HIGH_HZ, LOW_HZ};
        (
            LOW_HZ,
            HIGH_HZ,
            format!("{}", LOW_HZ / 1_000_000),
            format!("{}", HIGH_HZ / 1_000_000),
        )
    } else {
        (
            state.caps.freq_min_hz,
            state.caps.freq_max_hz,
            fmt_freq_compact(state.caps.freq_min_hz),
            fmt_freq_compact(state.caps.freq_max_hz),
        )
    };
    compose_band_strip(
        state.radio.frequency,
        fmin,
        fmax,
        &state.caps.freq_gaps,
        lo,
        hi,
        theme,
        outer_width,
    )
}

/// The NET section's band strip: the 2.4 GHz band, with what the radio sees
/// of it now and which of that the decoders are listening to.
///
/// **What is seen, not only where the needle is.** Elsewhere the strip is a
/// dial, lit up to the tuning. In NET the question is what the receiver is
/// covering, so the window it sees (the tuning, give or take half the span)
/// is the lit stretch; the classic channels being watched are drawn over it
/// in their own ink and the BLE decoder's channel is a dot in its own, the
/// same two inks and the same `●` the coexistence history marks their hits
/// with. In SURVEY the window walks the band as the survey does.
/// What the band line and its strip tell: while the radio streams, the
/// worker's own account of its last block (its centre, span and channels,
/// one moment); before its first block, and stopped, the radio's tuning and
/// no receiver at all, since none is decoding.
fn receiver_view(state: &SdrMetrics) -> (f64, f64, Option<crate::state::ReceiverNow>) {
    match state.net.receiver.filter(|_| state.radio.hw_streaming) {
        Some(r) => (r.centre_hz as f64, r.span_hz as f64, Some(r)),
        None => {
            let span = if state.radio.bb_filter_hz > 0 {
                (state.radio.bb_filter_hz as f64).min(state.radio.config_sample_rate)
            } else {
                state.radio.config_sample_rate
            };
            (state.radio.frequency as f64, span, None)
        }
    }
}

fn net_band_strip(
    state: &crate::ui::View<'_>,
    theme: &crate::Theme,
    outer_width: u16,
) -> Line<'static> {
    use crate::signal::net::band::{HIGH_HZ, LOW_HZ};
    let lo_lbl = format!("{}", LOW_HZ / 1_000_000);
    let hi_lbl = format!("{}", HIGH_HZ / 1_000_000);
    let left_w = 1 + 1 + 1 + lo_lbl.chars().count() + 1;
    let right_w = 1 + hi_lbl.chars().count() + 1 + 1 + 1;
    let track_w = (outer_width as usize).saturating_sub(left_w + right_w);
    if track_w < 8 {
        return plain_separator(theme, outer_width);
    }
    let col = |hz: f64| -> usize {
        ((range_frac(hz.max(0.0) as u64, LOW_HZ, HIGH_HZ) * (track_w - 1) as f64).round() as usize)
            .min(track_w - 1)
    };
    let (tuned, span, receiver) = receiver_view(state);
    let (a, b) = (col(tuned - span / 2.0), col(tuned + span / 2.0));
    // On a Wi-Fi view the window is Wi-Fi's and no Bluetooth decoder runs in
    // it: the window in Wi-Fi's ink, and no Bluetooth mark.
    let wifi = crate::signal::net::is_wifi(&state.ui.section);
    let window_ink = if wifi {
        theme.net_wifi
    } else {
        theme.border_accent
    };
    let watched = receiver.and_then(|r| r.bt).filter(|_| !wifi);
    let bt_cols = match watched {
        Some((lo, hi)) => {
            let edge = |ch: u8| crate::signal::bt::channel::centre_hz(ch).map(|hz| hz as f64);
            match (edge(lo), edge(hi)) {
                (Some(l), Some(h)) => Some((col(l - 400e3), col(h + 400e3))),
                _ => None,
            }
        }
        _ => None,
    };
    let ble_col = receiver
        .and_then(|r| r.ble.or(r.coded))
        .filter(|_| !wifi)
        .and_then(crate::signal::ble::channel::centre_hz)
        .map(|hz| col(hz as f64));

    let bold = |c| {
        Style::default()
            .fg(c)
            .add_modifier(ratatui::style::Modifier::BOLD)
    };
    let mut spans = vec![
        Span::styled("├", Style::default().fg(theme.border_dim)),
        Span::styled("─", Style::default().fg(theme.border_default)),
        Span::raw(" "),
        Span::styled(lo_lbl, Style::default().fg(theme.label)),
        Span::raw(" "),
    ];
    for c in 0..track_w {
        let in_view = (a..=b).contains(&c);
        spans.push(if Some(c) == ble_col {
            Span::styled("\u{25cf}", bold(theme.net_ble))
        } else if in_view && bt_cols.is_some_and(|(l, h)| (l..=h).contains(&c)) {
            Span::styled("\u{2501}", bold(theme.net_bt))
        } else if in_view {
            Span::styled("\u{2501}", bold(window_ink))
        } else {
            Span::styled("\u{2508}", Style::default().fg(theme.border_dim))
        });
    }
    spans.extend([
        Span::raw(" "),
        Span::styled(hi_lbl, Style::default().fg(theme.label)),
        Span::raw(" "),
        Span::styled("─", Style::default().fg(theme.border_default)),
        Span::styled("┤", Style::default().fg(theme.border_dim)),
    ]);
    Line::from(spans)
}

/// The NET section's bottom band: what the receiver is doing, in place of the
/// gain staging and tuning the normal header shows.
///
/// In this section the tuning and the gain are the least
/// interesting things on the screen, and they have a panel of their own; what
/// the user needs continuously is the mode, because `SURVEY` and `LOCK` mean
/// different things about every number below them - then which decoder is
/// running and on what channel, whether the feed has been interrupted, and how
/// much of the worker's time the decoding costs.
fn net_band_line(
    state: &crate::ui::View<'_>,
    theme: &crate::Theme,
    inner_width: u16,
) -> Line<'static> {
    let value = Style::default().fg(theme.value);
    let health = &state.net.health;
    let (tuned, _, receiver) = receiver_view(state);
    let mut fields = match receiver {
        Some(r) => channel_fields(state, &r, theme),
        None => Vec::new(),
    };
    fields.push(BandField::new(format!("{:.3} MHz", tuned / 1e6), value, 2));
    fields.push(BandField::new(
        format!("{:.3} Msps", state.radio.config_sample_rate / 1e6),
        value,
        1,
    ));
    // Stopped, the worker is not decoding: its load and its feed's gaps
    // were true while it ran and are not now.
    let streaming = state.radio.hw_streaming;
    if let Some(load) = health.decode_load.filter(|_| streaming) {
        // Past one the worker is falling behind the stream and the feed will
        // start refusing blocks: that is a fault, not a figure to note.
        let style = if load > 1.0 {
            Style::default().fg(theme.status_crit)
        } else {
            value
        };
        fields.push(BandField::new(
            format!("decode {}", load_text(load)),
            style,
            3,
        ));
    }
    // Before the first block there is no feed to have been interrupted, and
    // "gaps 0" would claim a look that has not happened.
    if streaming && health.last_block.is_some() {
        let style = if health.gaps > 0 {
            Style::default().fg(theme.status_warn)
        } else {
            value
        };
        fields.push(BandField::new(format!("gaps {}", health.gaps), style, 4));
    }
    // A clipping ADC makes every number after it doubtful, so it comes first
    // and is the last to give way: the reading every SAT readout shows, on
    // its scale, and only from the level that scale calls worth a look. Once
    // the reading falls back, a clip is remembered the way the rail does it.
    let sat = state.signal.adc_saturation_pct;
    let clip = if sat >= crate::state::SAT_WARN_PCT {
        Some(BandField::new(
            format!("SAT {sat:.1} %"),
            Style::default().fg(crate::ui::widgets::micro_common::sat_color(sat, theme)),
            u8::MAX,
        ))
    } else {
        let now = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map(|d| d.as_secs())
            .unwrap_or(0);
        crate::ui::widgets::micro_common::last_clip(state.signal.last_clip_at, now, theme)
            .map(|span| BandField::spans(vec![span], u8::MAX))
    };
    if let Some(clip) = clip {
        fields.insert(0, clip);
    }
    let section = crate::ui::menu::model::section_title(&state.ui.section);
    compose_net_band(&section, state.net.mode, &fields, theme, inner_width)
}

/// A decode load as the band shows it: a percentage while it is one a reader
/// can take in, a multiple of real time once it is not.
///
/// The first live run read `decode 180742%` - true, and useless at a glance.
/// Past ten times real time the digits of a percentage are all a reader sees;
/// `1807×` says the same thing in the size a header field has room for, and
/// keeps the magnitude that tells a steady overload from a stall.
fn load_text(load: f64) -> String {
    if load < 10.0 {
        format!("{:.0}%", load * 100.0)
    } else {
        format!("{load:.0}\u{d7}")
    }
}

/// The channels, in the numbering of whatever is being received on them.
///
/// A radio parked on 2402 MHz for BLE is on BLE channel 37; calling it by the
/// nearest Wi-Fi number, as the band line once did, names a channel nobody is
/// listening to. So a running decoder names its own channel, each as its own
/// field: BLE's single one with whether it is an advertising or a data channel
/// (which is why a list can be quiet), and the span of classic channels being
/// watched. Each wears the mark and ink the coexistence history gives that
/// decoder's hits, `●` and `■`, as the band strip above does. Only with no
/// decoder running does the band fall back to Wi-Fi's numbering, the one
/// everyone reads 2.4 GHz in. Between channels of every scheme there is no
/// channel, and nothing is said rather than the nearest one rounded to.
fn channel_fields(
    state: &crate::ui::View<'_>,
    r: &crate::state::ReceiverNow,
    theme: &crate::Theme,
) -> Vec<BandField> {
    let value = Style::default().fg(theme.value);
    let label = Style::default().fg(theme.label);
    // A Wi-Fi view runs no Bluetooth receiver, so it names its Wi-Fi channel
    // in Wi-Fi's ink and nothing else, whatever a Bluetooth view left behind.
    if crate::signal::net::is_wifi(&state.ui.section) {
        let field = match crate::signal::net::band::wifi_channel(r.centre_hz) {
            Some(ch) => vec![
                Span::styled("\u{25cf}", Style::default().fg(theme.net_wifi)),
                Span::styled(format!(" WIFI ch{ch}"), value),
            ],
            None => vec![
                Span::styled("\u{25cf}", Style::default().fg(theme.net_wifi)),
                Span::styled(" WIFI off-centre", label),
            ],
        };
        return vec![BandField::spans(field, 5)];
    }
    let mut out = Vec::new();
    // The LE Coded receiver is BLE too, in BLE's ink, but named apart: the
    // same channel number is a different receiver on a different PHY.
    for (name, channel) in [("BLE", r.ble), ("CODED", r.coded)] {
        let Some(ch) = channel else { continue };
        let kind = if crate::signal::ble::channel::advertising_channel_index(ch).is_some() {
            "adv"
        } else {
            "data"
        };
        out.push(BandField::spans(
            vec![
                Span::styled("\u{25cf}", Style::default().fg(theme.net_ble)),
                Span::styled(format!(" {name} {ch} "), value),
                Span::styled(kind, label),
            ],
            5,
        ));
    }
    if let Some((lo, hi)) = r.bt {
        let span = if lo == hi {
            format!(" BT {lo}")
        } else {
            format!(" BT {lo}\u{2013}{hi}")
        };
        out.push(BandField::spans(
            vec![
                Span::styled("\u{25a0}", Style::default().fg(theme.net_bt)),
                Span::styled(span, value),
            ],
            5,
        ));
    }
    if out.is_empty() {
        if let Some(ch) = crate::signal::net::band::wifi_channel(r.centre_hz) {
            out.push(BandField::new(format!("Wi-Fi ch {ch}"), value, 5));
        }
    }
    out
}

/// One field of the NET band: its text, its style, and how long it holds its
/// place as the line narrows - higher holds longer.
struct BandField {
    spans: Vec<Span<'static>>,
    keep: u8,
}

impl BandField {
    fn new(text: String, style: Style, keep: u8) -> Self {
        Self::spans(vec![Span::styled(text, style)], keep)
    }

    /// A field in more than one ink, kept or dropped whole.
    fn spans(spans: Vec<Span<'static>>, keep: u8) -> Self {
        Self { spans, keep }
    }

    fn width(&self) -> usize {
        self.spans.iter().map(|s| s.content.chars().count()).sum()
    }

    #[cfg(test)]
    fn text(&self) -> String {
        self.spans.iter().map(|s| s.content.as_ref()).collect()
    }
}

/// Pure core of [`net_band_line`], taking the fields already built so the
/// widths can be tested without a `SdrMetrics`.
///
/// **Fields give way least-important first, not simply from the right.** They
/// are drawn in reading order, but when the line is short the ones that
/// matter least go first: the sample rate, then the frequency (both are on
/// the radio's own panel), then the decode load, then the gap count. The
/// channel goes last, and `NET` and the mode never go, because a header that
/// has stopped saying which mode is running is worse than no header.
fn compose_net_band(
    section: &str,
    mode: crate::state::NetMode,
    fields: &[BandField],
    theme: &crate::Theme,
    inner_width: u16,
) -> Line<'static> {
    use ratatui::style::Modifier;

    const SEP: &str = " \u{b7} ";
    let sep_w = SEP.chars().count();
    // The section's title (" Band", " Classic") + sep + mode.
    let mut width = 1 + section.chars().count() + sep_w + mode.label().len();

    let mut by_importance: Vec<usize> = (0..fields.len()).collect();
    by_importance.sort_by_key(|&i| std::cmp::Reverse(fields[i].keep));
    let mut kept = vec![false; fields.len()];
    for i in by_importance {
        let next = width + sep_w + fields[i].width();
        if next <= inner_width as usize {
            width = next;
            kept[i] = true;
        }
    }

    let mut spans = vec![
        Span::styled(
            format!(" {section}"),
            Style::default().fg(theme.border_accent),
        ),
        Span::styled(SEP, Style::default().fg(theme.label)),
        Span::styled(
            mode.label().to_string(),
            Style::default()
                .fg(theme.value_hi)
                .add_modifier(Modifier::BOLD),
        ),
    ];
    for (field, _) in fields.iter().zip(&kept).filter(|(_, k)| **k) {
        spans.push(Span::styled(SEP, Style::default().fg(theme.label)));
        spans.extend(field.spans.iter().cloned());
    }
    Line::from(spans)
}

/// Pure core of [`band_strip_line`] - takes the tuned frequency and tunable range
/// directly so it can be unit-tested without a full `SdrMetrics`.
#[allow(clippy::too_many_arguments)]
fn compose_band_strip(
    freq: u64,
    fmin: u64,
    fmax: u64,
    gaps: &[std::ops::RangeInclusive<u64>],
    lo_lbl: String,
    hi_lbl: String,
    theme: &crate::Theme,
    outer_width: u16,
) -> Line<'static> {
    let frac = range_frac(freq, fmin, fmax);

    // Fixed chrome around the track:  ├ ─ ␠ LO ␠ <track> ␠ HI ␠ ─ ┤
    let left_w = 1 + 1 + 1 + lo_lbl.chars().count() + 1;
    let right_w = 1 + hi_lbl.chars().count() + 1 + 1 + 1;
    let track_w = (outer_width as usize).saturating_sub(left_w + right_w);

    if track_w < 8 {
        return plain_separator(theme, outer_width);
    }

    let marker_col = ((frac * (track_w - 1) as f64).round() as usize).min(track_w - 1);

    let dim = theme.border_dim;
    let track = theme.border_default;

    let mut spans = vec![
        Span::styled("├", Style::default().fg(dim)),
        Span::styled("─", Style::default().fg(track)),
        Span::raw(" "),
        Span::styled(lo_lbl, Style::default().fg(theme.label)),
        Span::raw(" "),
    ];
    let rail = rail_spans(track_w, marker_col, band_at(freq), theme);
    let column = |hz: u64| (range_frac(hz, fmin, fmax) * (track_w - 1) as f64).round() as usize;
    let gap_cols: Vec<(std::ops::Range<usize>, String)> = gaps
        .iter()
        .map(|gap| {
            let cols = column(*gap.start())..(column(*gap.end()) + 1).min(track_w);
            (cols, gap_label(gap))
        })
        .collect();
    spans.extend(cut_gaps(rail, &gap_cols, Style::default().fg(theme.label)));
    spans.extend([
        Span::raw(" "),
        Span::styled(hi_lbl, Style::default().fg(theme.label)),
        Span::raw(" "),
        Span::styled("─", Style::default().fg(track)),
        Span::styled("┤", Style::default().fg(dim)),
    ]);
    Line::from(spans)
}

/// What a gap between bands is called on the dial: the band edges either side
/// of it, the unit said once where both share it (`31–60M`).
fn gap_label(gap: &std::ops::RangeInclusive<u64>) -> String {
    let below = fmt_freq_compact(gap.start().saturating_sub(1));
    let above = fmt_freq_compact(gap.end().saturating_add(1));
    let unit = |s: &str| s.chars().last().filter(|c| c.is_alphabetic());
    match (unit(&below), unit(&above)) {
        (Some(a), Some(b)) if a == b => {
            format!("{}\u{2013}{above}", &below[..below.len() - a.len_utf8()])
        }
        _ => format!("{below}\u{2013}{above}"),
    }
}

/// The rail with a radio's gaps between bands cut out of it: the rule ends
/// in a cap at each band's edge (`╡` `╞`), the columns between are left
/// blank, and the gap is named between the caps where the name fits. So the
/// dial shows two bands with a range the radio does not tune between them,
/// rather than one range, or a rule that looks broken. The needle and the
/// band callout are never cut, only the rule.
fn cut_gaps(
    rail: Vec<Span<'static>>,
    gaps: &[(std::ops::Range<usize>, String)],
    label: Style,
) -> Vec<Span<'static>> {
    if gaps.is_empty() {
        return rail;
    }
    let mut cells: Vec<(char, Style)> = rail
        .iter()
        .flat_map(|span| span.content.chars().map(move |ch| (ch, span.style)))
        .collect();
    let is_rule = |ch: char| matches!(ch, '━' | '┈');
    for (cols, name) in gaps {
        let cols = cols.start.min(cells.len())..cols.end.min(cells.len());
        if cols.is_empty() {
            continue;
        }
        let (first, last) = (cols.start, cols.end - 1);
        for col in cols.clone() {
            let (ch, style) = cells[col];
            if !is_rule(ch) {
                continue;
            }
            cells[col] = match col {
                c if c == first && first < last => ('╡', style),
                c if c == last && first < last => ('╞', style),
                _ => (' ', Style::default()),
            };
        }
        // The name, with a space either side, centred between the caps, and
        // only over columns the cut left blank.
        let inside = first + 1..last;
        let text: Vec<char> = format!(" {name} ").chars().collect();
        if inside.len() >= text.len() && inside.clone().all(|c| cells[c].0 == ' ') {
            let at = inside.start + (inside.len() - text.len()) / 2;
            for (i, ch) in text.into_iter().enumerate() {
                cells[at + i] = (ch, if ch == ' ' { Style::default() } else { label });
            }
        }
    }
    let mut out: Vec<Span<'static>> = Vec::with_capacity(rail.len() + 4 * gaps.len());
    for (ch, style) in cells {
        match out.last_mut() {
            Some(last) if last.style == style => last.content.to_mut().push(ch),
            _ => out.push(Span::styled(ch.to_string(), style)),
        }
    }
    out
}

/// The lit-rail dial itself, exactly `track_w` columns: a bright heavy `━` rule up
/// to the `◆` needle, then a faint dashed `┈` rule, with the band-name callout
/// `╴NAME╶` placed against the needle (to its right if it fits, else its left).
/// Position is double-encoded - brightness *and* line weight - so it reads at a
/// glance, and the band label sits right at the needle.
fn rail_spans(
    track_w: usize,
    marker_col: usize,
    band: Option<&'static str>,
    theme: &crate::Theme,
) -> Vec<Span<'static>> {
    let heavy = Style::default().fg(theme.border_accent);
    let faint = Style::default().fg(theme.border_dim);
    let mark = Style::default()
        .fg(theme.value_hi)
        .add_modifier(Modifier::BOLD);
    let cap = Style::default().fg(theme.border_accent);
    let name = Style::default()
        .fg(theme.value_hi)
        .add_modifier(Modifier::BOLD);

    let callout: Vec<Span<'static>> = match band {
        Some(b) => vec![
            Span::styled("╴", cap),
            Span::styled(b, name),
            Span::styled("╶", cap),
        ],
        None => Vec::new(),
    };
    let cw: usize = callout.iter().map(|s| s.width()).sum();

    let heavy_run = |n: usize| Span::styled("━".repeat(n), heavy);
    let faint_run = |n: usize| Span::styled("┈".repeat(n), faint);
    let needle = || Span::styled("◆", mark);

    let mut spans = Vec::with_capacity(6);
    if cw > 0 && marker_col + 1 + cw <= track_w {
        // Callout to the RIGHT of the needle.
        spans.push(heavy_run(marker_col));
        spans.push(needle());
        spans.extend(callout);
        spans.push(faint_run(track_w - marker_col - 1 - cw));
    } else if cw > 0 && marker_col >= cw {
        // No room on the right - tuck the callout to the LEFT of the needle.
        spans.push(heavy_run(marker_col - cw));
        spans.extend(callout);
        spans.push(needle());
        spans.push(faint_run(track_w - marker_col - 1));
    } else {
        // Between bands (or no room): just the lit rail + needle.
        spans.push(heavy_run(marker_col));
        spans.push(needle());
        spans.push(faint_run(track_w - marker_col - 1));
    }
    spans
}

/// Frequency · sample-rate on the left, gain bars right-aligned. Left block
/// (freq + SR): 31 chars. Right block: 42 chars - either HackRF's LNA + VGA, or a
/// single-tuner stage (RTL-SDR) with the second-stage region blanked to the same
/// width so the gap math and right-alignment hold for both.
fn bottom_band_line(state: &SdrMetrics, theme: &crate::Theme, inner_width: u16) -> Line<'static> {
    let active = state.radio.hw_streaming && !state.observer.active;
    let gm = &state.caps.gain;

    let sr_str = crate::ui::widgets::timing_fmt::fmt_msps(state.radio.config_sample_rate);
    let (bandwidth_label, bandwidth_unit) = if state.caps.sample_rate_is_span {
        ("SPAN ", " MHz")
    } else {
        ("SR ", " Msps")
    };

    let freq_color = if state.observer.active {
        theme.label
    } else {
        theme.border_accent
    };
    let val_color = if active { theme.value } else { theme.label };
    let dim = theme.border_dim;

    // ⅛-block gain bar that matches the command rail: a meaning gradient while
    // streaming (LNA green→yellow, VGA cyan→orange), flat dim when idle.
    let gain_bar_spans = |gain: u32, max: u32, lo: Color, hi: Color| -> Vec<Span<'static>> {
        if active {
            gain_bar_colored(gain, max, 8, lo, hi, dim)
        } else {
            let (f, e) = gain_bar(gain, max, 8);
            vec![
                Span::styled(f, Style::default().fg(theme.label)),
                Span::styled(e, Style::default().fg(dim)),
            ]
        }
    };

    // A stage's bar and value in fourteen columns: the bar over its range and
    // `NN dB`, or over its positions and `at/of` where its dB was not measured
    // at this frequency, or an empty bar and a dash where the chain's total is
    // not a gain.
    // The bar spans the stage's own range, `min_db` to `max_db`: from zero
    // on an amplifier, from its deepest setting on an attenuator, whose gains
    // are negative and read as such (`-12dB`, in the same five columns).
    let stage_cell = |reading: Option<StageReading>,
                      min_db: f64,
                      max_db: u32,
                      lo: Color,
                      hi: Color|
     -> Vec<Span<'static>> {
        let floor = min_db.min(0.0);
        let (value, max) = match reading {
            Some(StageReading::Db(db)) => (
                (db - floor).max(0.0).round() as u32,
                (f64::from(max_db) - floor).round() as u32,
            ),
            Some(StageReading::Position { at, of }) => (at, of.max(1)),
            // The AGC's setting where the radio reports it, on the same bar.
            Some(StageReading::Auto(Some(db))) => (
                (db - floor).max(0.0).round() as u32,
                (f64::from(max_db) - floor).round() as u32,
            ),
            Some(StageReading::Auto(None)) | None => (0, 1),
        };
        let mut spans = gain_bar_spans(value, max, lo, hi);
        spans.push(Span::raw(" "));
        match reading {
            Some(StageReading::Db(db)) if db.round() < 0.0 => spans.extend([
                Span::styled(format!("{db:3.0}"), Style::default().fg(val_color)),
                Span::styled("dB", Style::default().fg(theme.label)),
            ]),
            Some(StageReading::Db(db)) => spans.extend([
                Span::styled(
                    format!("{:2.0}", db.max(0.0)),
                    Style::default().fg(val_color),
                ),
                Span::styled(" dB", Style::default().fg(theme.label)),
            ]),
            Some(StageReading::Auto(Some(db))) => spans.extend([
                Span::styled("AGC ", Style::default().fg(theme.label)),
                Span::styled(
                    format!("{:2.0}", db.max(0.0)),
                    Style::default().fg(val_color),
                ),
                Span::styled(" dB", Style::default().fg(theme.label)),
            ]),
            Some(position) => spans.push(Span::styled(
                position.compact(),
                Style::default().fg(val_color),
            )),
            None => spans.push(Span::styled(
                " \u{2014}   ",
                Style::default().fg(theme.label),
            )),
        }
        spans
    };

    // Left block: segmented VFO readout + unit + sample-rate. Its width varies
    // with the number of MHz digits and the active-digit underline, so it is
    // measured (below) rather than assumed, and the trailing gap fills the rest.
    let mut left_spans = vec![Span::raw("  ")];
    left_spans.extend(vfo_spans(
        state.radio.frequency,
        state.spectrum.step_hz,
        freq_color,
        theme.label,
        theme.value_hi,
    ));
    left_spans.extend([
        Span::raw(" "),
        Span::styled("MHz", Style::default().fg(theme.label)),
        Span::raw("    "),
        Span::styled(bandwidth_label, Style::default().fg(theme.label)),
        Span::styled(sr_str, Style::default().fg(val_color)),
        Span::styled(bandwidth_unit, Style::default().fg(theme.label)),
    ]);
    let left_w: usize = left_spans.iter().map(|s| s.width()).sum();

    if state.caps.sample_rate_is_span {
        let gap = (inner_width as usize).saturating_sub(left_w);
        left_spans.push(leader(gap, theme.border_dim));
        return Line::from(left_spans);
    }

    // A knob on a vendor curve: the curve and its step, every stage at its
    // register position, and the chain in dB where it holds. Its width is
    // measured rather than the fixed 42 below, because two-digit positions
    // make it a few columns wider, and the gap gives them up.
    // Under the AGC on such a radio the same line says so: `AGC` where the
    // curve would be, `auto` for each stage the tuner sets.
    let agc = (0..gm.stages().len()).any(|i| state.agc_sets(i));
    let chain_form = match state.curve_reading() {
        Some(c) => Some((format!("{} ", c.short), c.step_text(), c.total_db)),
        // The total follows the AGC, from what the radio reports it set.
        None if agc && !gm.curves().is_empty() => Some((
            "AGC".to_string(),
            String::new(),
            state.chain_total_under_agc(),
        )),
        None => None,
    };
    if let Some((head, step, total_db)) = chain_form {
        let label = Style::default().fg(theme.label);
        let value = Style::default().fg(val_color);
        let mut right = vec![
            Span::styled(head, label),
            Span::styled(step, value),
            Span::styled(" \u{25b8} ", label),
        ];
        for (i, spec) in gm.stages().iter().enumerate() {
            if i > 0 {
                right.push(Span::styled(" \u{00b7} ", label));
            }
            right.push(Span::styled(format!("{} ", spec.name), label));
            if state.agc_sets(i) {
                // What the radio reports its AGC set, where it does.
                match state.radio.auto_db.get(i).copied().flatten() {
                    Some(db) => right.extend([
                        Span::styled("AGC ", label),
                        Span::styled(format!("{db:.0}"), value),
                        Span::styled(" dB", label),
                    ]),
                    None => right.push(Span::styled("auto", value)),
                }
            } else {
                let at = spec.position_of(state.radio.stage_gain(i)).unwrap_or(0);
                right.push(Span::styled(at.to_string(), value));
            }
        }
        right.push(Span::raw("   "));
        match total_db {
            Some(db) => right.extend([
                Span::styled(format!("{:.0}", db.max(0.0)), value),
                Span::styled(" dB", label),
            ]),
            None => right.push(Span::styled("\u{2014}", label)),
        }
        right.push(Span::raw("  "));
        let right_w: usize = right.iter().map(|s| s.width()).sum();
        let gap = (inner_width as usize).saturating_sub(left_w + right_w);
        let mut spans = left_spans;
        spans.push(leader(gap, theme.border_dim));
        spans.extend(right);
        return Line::from(spans);
    }

    // right: primary "LNA/TUN "(4) + bar(8) + " "(1) + val(2) + " dB"(3) + "    "(4)  = 22
    //      + second stage "VGA "(4) + bar(8) + " "(1) + val(2) + " dB"(3) + "  "(2)   = 20  (blank on RTL)
    let right = 22 + 20;
    let gap = (inner_width as usize).saturating_sub(left_w + right);

    // Primary stage: HackRF LNA / RTL-SDR tuner - green → yellow gradient.
    // Where the device has a second stage the primary is the front stage, and
    // it reads as a position where its dB was not measured; a single knob is
    // the whole chain, a dB total only where every stage is one.
    let primary = if gm.has_second_stage() {
        state.stage_reading(0)
    } else if state.agc_sets(0) {
        // The tuner is setting it: not the last figure the key left behind,
        // but what the radio reports its AGC chose, where it reports one.
        Some(StageReading::Auto(
            state.radio.auto_db.first().copied().flatten(),
        ))
    } else {
        state
            .chain_db_holds()
            .then_some(StageReading::Db(state.shown_gain_db()))
    };
    let p_label = format!("{:<4}", gm.primary_label_short());

    let mut spans = left_spans;
    spans.push(leader(gap, theme.border_dim));
    spans.push(Span::styled(p_label, Style::default().fg(theme.label)));
    // The front stage's own floor where it has a key of its own; a single
    // knob's gauge is the whole chain, from nothing.
    // A stage whose dB depends on the band spans that band's figures.
    let (primary_min, primary_max) = match (gm.has_second_stage(), gm.stages().first()) {
        (true, Some(first)) => {
            let (lo, hi) = first.db_range_at(state.radio.frequency);
            (lo, hi.max(0.0).round() as u32)
        }
        _ => (0.0, gm.primary_max_db()),
    };
    spans.extend(stage_cell(
        primary,
        primary_min,
        primary_max,
        theme.status_ok,
        theme.value_hi,
    ));
    spans.push(Span::raw("    "));

    if let (true, Some(second)) = (gm.has_second_stage(), gm.stages().get(1)) {
        // The second stage, by the name and the range the device gave it,
        // in the same four columns whatever it is called.
        let name: String = second.name.chars().take(3).collect();
        spans.push(Span::styled(
            format!("{name:<3} "),
            Style::default().fg(theme.label),
        ));
        let (second_min, second_max) = second.db_range_at(state.radio.frequency);
        spans.extend(stage_cell(
            state.stage_reading(1),
            second_min,
            second_max.max(1.0).round() as u32,
            theme.border_accent,
            theme.status_warn,
        ));
        spans.push(Span::raw("  "));
    } else {
        // Single-tuner device: blank the 20-col second-stage region to keep width.
        spans.push(Span::raw(" ".repeat(20)));
    }

    Line::from(spans)
}

impl Panel for HeaderPanel {
    fn name(&self) -> &'static str {
        "header"
    }

    fn reads_spectrum(&self) -> bool {
        false
    }
    fn supports_acquisition(&self, _acquisition: crate::hardware::AcquisitionKind) -> bool {
        true
    }
    fn min_size(&self) -> (u16, u16) {
        (60, 5)
    }

    fn chrome(&self, _state: &crate::ui::View<'_>) -> PanelChrome {
        PanelChrome::deck("Radio")
    }

    fn render(
        &self,
        f: &mut Frame,
        inner: Rect,
        state: &crate::ui::View<'_>,
        theme: &crate::Theme,
        _focused: bool,
    ) {
        // inner.height == 3 when the panel is 5 rows tall. Row positions:
        //   inner.y     → top band
        //   inner.y + 1 → the band strip, drawn at the *outer* width so its ├ and ┤
        //                 end caps land on the side borders and tie into the frame
        //   inner.y + 2 → bottom band
        if inner.height < 3 {
            return;
        }
        let outer = frame::outer_of(inner);
        let top_area = Rect {
            x: inner.x,
            y: inner.y,
            width: inner.width,
            height: 1,
        };
        let sep_area = Rect {
            x: outer.x,
            y: inner.y + 1,
            width: outer.width,
            height: 1,
        };
        let bot_area = Rect {
            x: inner.x,
            y: inner.y + 2,
            width: inner.width,
            height: 1,
        };

        f.render_widget(
            Paragraph::new(top_band_line(
                state,
                state.ui.drawn_at_ms,
                theme,
                inner.width,
            )),
            top_area,
        );
        f.render_widget(
            Paragraph::new(band_strip_line(state, theme, outer.width)),
            sep_area,
        );
        let bottom = if state.ui.is_net_section() {
            net_band_line(state, theme, inner.width)
        } else {
            bottom_band_line(state, theme, inner.width)
        };
        f.render_widget(Paragraph::new(bottom), bot_area);
    }
}

/// A two-row header for the Command Rail layout: just the device-status band and
/// the γ-power tuning dial - the frequency readout and gain bars move into the
/// rail, so the header stays out of the way ("where am I in the range" context
/// only). Reuses the full header's `top_band_line` + `band_strip_line`, so the
/// two stay visually identical. Height 4 (2 inner rows).
pub struct SlimHeaderPanel;

impl Panel for SlimHeaderPanel {
    fn name(&self) -> &'static str {
        "header_slim"
    }

    /// The tuning, the band dial and the converter's clips: nothing the FFT
    /// makes. Said, so a view of its own feeds (FT8, the pager) does not keep
    /// the spectrum running behind it.
    fn reads_spectrum(&self) -> bool {
        false
    }
    fn supports_acquisition(&self, _acquisition: crate::hardware::AcquisitionKind) -> bool {
        true
    }
    fn min_size(&self) -> (u16, u16) {
        (60, 4)
    }
    fn preferred_height(&self, _w: u16, _s: &crate::ui::View<'_>) -> u16 {
        4
    }

    fn chrome(&self, _state: &crate::ui::View<'_>) -> PanelChrome {
        PanelChrome::deck("Radio")
    }

    fn render(
        &self,
        f: &mut Frame,
        inner: Rect,
        state: &crate::ui::View<'_>,
        theme: &crate::Theme,
        _focused: bool,
    ) {
        // inner.height == 2 when the panel is 4 rows tall:
        //   inner.y     → device-status band
        //   inner.y + 1 → tuning dial, at outer width so its ├/┤ overwrite the │
        if inner.height < 2 {
            return;
        }
        let outer = frame::outer_of(inner);
        let top_area = Rect {
            x: inner.x,
            y: inner.y,
            width: inner.width,
            height: 1,
        };
        let dial_area = Rect {
            x: outer.x,
            y: inner.y + 1,
            width: outer.width,
            height: 1,
        };

        f.render_widget(
            Paragraph::new(top_band_line(
                state,
                state.ui.drawn_at_ms,
                theme,
                inner.width,
            )),
            top_area,
        );
        // The ham voice screen names itself and keeps the time on the
        // dial's row: the beacons and the bands' openings go by it.
        if state.ui.ham_band.is_some() {
            f.render_widget(
                Paragraph::new(ham_line(state, theme, inner.width)),
                Rect::new(inner.x, inner.y + 1, inner.width, 1),
            );
            return;
        }
        f.render_widget(
            Paragraph::new(band_strip_line(state, theme, outer.width)),
            dial_area,
        );
        // The shortwave screen's clock, where CLOCK has given way: the
        // schedule and the stations keep UTC.
        let cols = state.ui.screen_cols;
        if state.ui.shortwave_band.is_some()
            && state.ui.drawn_at_ms > 0
            && cols > 0
            && cols < crate::ui::panels::radio::shortwave::CLOCK_FROM
        {
            let s = (state.ui.drawn_at_ms / 1000) as u64 % 86_400;
            let words = format!(" {:02}:{:02} UTC ", s / 3600, s % 3600 / 60);
            let w = words.chars().count() as u16;
            let x = inner.right().saturating_sub(w + 1);
            f.render_widget(
                Paragraph::new(Span::styled(words, Style::default().fg(theme.value))),
                Rect::new(x, inner.y + 1, w, 1),
            );
        }
    }
}

/// The screen width from which the ham screen's clock says the seconds,
/// the local time and the sun's altitude.
const HAM_CLOCK_FROM: u16 = 140;

/// The ham voice screen's line: `Ham voice › 20 m USB` at the left, and at
/// the right the time, UTC and local, and the sun where the listener is.
fn ham_line(state: &crate::ui::View<'_>, theme: &crate::Theme, width: u16) -> Line<'static> {
    let clock = crate::engine::view::Clock {
        now: std::time::Instant::now(),
        unix_ms: state.ui.drawn_at_ms as u64,
    };
    let c = crate::engine::view::ham::ham(state, clock).readings.clock;
    let band = state.ui.ham_band.map_or("", |b| b.title);
    let sideband = match state.listen.tuning.map(|t| t.mode) {
        Some(crate::signal::listen::ListenMode::Lsb) => " LSB",
        Some(crate::signal::listen::ListenMode::Usb) => " USB",
        _ => "",
    };
    let left = format!(" Ham voice  › {band}{sideband}");
    let s = c.utc_unix_s % 86_400;
    let (h, m, sec) = (s / 3600, s % 3600 / 60, s % 60);
    let day = c.day.value().map(|&d| if d { "day" } else { "night" });
    let mut parts = Vec::new();
    if state.ui.screen_cols >= HAM_CLOCK_FROM {
        parts.push(format!("{h:02}:{m:02}:{sec:02} UTC"));
        if let Some(&off) = c.local_offset_s.value() {
            let l = (c.utc_unix_s as i64 + i64::from(off)).rem_euclid(86_400);
            parts.push(format!("{:02}:{:02} local", l / 3600, l % 3600 / 60));
        }
        if let Some(alt) = c.sun_alt_deg.value() {
            parts.push(format!("sun {alt:.0}°"));
        }
    } else {
        parts.push(format!("{h:02}:{m:02} UTC"));
    }
    parts.extend(day.map(str::to_string));
    let right = format!("{} ", parts.join(" · "));
    let gap = (width as usize).saturating_sub(left.chars().count() + right.chars().count());
    Line::from(vec![
        Span::styled(left, Style::default().fg(theme.value_hi)),
        Span::raw(" ".repeat(gap)),
        Span::styled(right, Style::default().fg(theme.value)),
    ])
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A screen without a log says in its header why nothing is received.
    #[test]
    fn a_stream_that_ended_by_itself_says_why_in_the_header() {
        let line = |m: &SdrMetrics, w: u16| -> String {
            let line = top_band_line(m, 0, &crate::Theme::sdr(), w);
            line.spans.iter().map(|s| s.content.as_ref()).collect()
        };
        let mut m = SdrMetrics::fixture();
        let idle = line(&m, 190);
        assert!(!idle.contains('\u{25b2}'), "stopped on request: {idle}");
        m.radio.stream_ended = Some("the cable was pulled".into());
        let t = line(&m, 190);
        let words = "\u{25b2} stopped by itself: the cable was pulled \u{b7} [Space] tries again";
        assert!(t.contains(words), "{t}");
        m.radio.stream_ended = Some("it left; plug it in and press [Space]".into());
        assert_eq!(line(&m, 190).matches("[Space]").count(), 1);
        m.radio.start_failed = Some("could not start streaming".into());
        let t = line(&m, 190);
        assert!(t.contains("\u{25b2} did not start: could not start"), "{t}");
        assert!(!t.contains("by itself"), "{t}");
        // It takes the leader's room and no more, however narrow.
        for w in 60..=190 {
            let calm = line(&SdrMetrics::fixture(), w).chars().count();
            assert_eq!(line(&m, w).chars().count(), calm, "{w} wide");
        }
        m = m.streaming();
        assert!(!line(&m, 190).contains('\u{25b2}'));
    }

    /// The ham voice screen's header names the band and its sideband and
    /// keeps the time: UTC to the second, the local time, the sun's height
    /// and whether it is day, wide; the minutes and day or night, narrow.
    #[test]
    fn the_header_carries_utc_and_day() {
        let m = crate::ui::panels::radio::ham::sample::twenty();
        let at = |w: u16| {
            let ui = crate::ui::panels::radio::ham::sample::ui(w, 41);
            crate::ui::fixture::draw_view(SlimHeaderPanel, w, 4, &crate::ui::View::new(&m, &ui))
        };
        let wide = at(191);
        assert!(wide[2].contains("Ham voice  › 20 m USB"), "{}", wide[2]);
        assert!(wide[2].contains("13:40:20 UTC ·"), "{}", wide[2]);
        assert!(wide[2].contains(" local · sun "), "{}", wide[2]);
        assert!(
            wide[2]
                .trim_end_matches('│')
                .trim_end()
                .ends_with("° · day"),
            "{}",
            wide[2]
        );
        let narrow = at(130);
        assert!(narrow[2].contains("13:40 UTC · day"), "{}", narrow[2]);
        assert!(!narrow[2].contains("local"), "{}", narrow[2]);
    }

    /// **The RX lamp breathes by the frame's clock, never the wall clock**:
    /// the same state at the same clock draws the same header however long
    /// apart the two draws are, and a frame one phase (220 ms) later draws the
    /// lamp's next glyph. A test that drew the header twice once failed when
    /// the wall clock crossed a phase between its two draws.
    #[test]
    fn the_rx_lamp_breathes_by_the_frames_clock() {
        let m = SdrMetrics::fixture().streaming();
        let at = |ms: u128| {
            let ui = crate::ui::UiState {
                drawn_at_ms: ms,
                ..crate::ui::UiState::default()
            };
            crate::ui::fixture::draw_view(HeaderPanel, 120, 8, &crate::ui::View::new(&m, &ui))
                .join("\n")
        };
        assert_eq!(at(0), at(0));
        assert_eq!(at(0), at(219));
        assert_ne!(at(0), at(220));
    }
    use crate::theme::Theme;

    #[test]
    fn gain_bar_zero_gain_all_empty() {
        let (filled, empty) = gain_bar(0, 40, 8);
        assert_eq!(filled, "");
        assert_eq!(empty, " ".repeat(8));
    }

    #[test]
    fn gain_bar_full_gain_all_filled() {
        let (filled, empty) = gain_bar(40, 40, 8);
        assert_eq!(filled, "█".repeat(8));
        assert_eq!(empty, "");
    }

    #[test]
    fn step_place_exp_maps_steps_to_digit_place() {
        // decade steps land exactly on their digit
        assert_eq!(step_place_exp(1_000), 3); // 1 kHz
        assert_eq!(step_place_exp(10_000), 4); // 10 kHz
        assert_eq!(step_place_exp(100_000), 5); // 100 kHz
        assert_eq!(step_place_exp(1_000_000), 6); // 1 MHz
        assert_eq!(step_place_exp(10_000_000), 7); // 10 MHz
                                                   // non-decade steps collapse onto their leading digit's place
        assert_eq!(step_place_exp(5_000), 3);
        assert_eq!(step_place_exp(25_000), 4);
        assert_eq!(step_place_exp(500_000), 5);
        assert_eq!(step_place_exp(5_000_000), 6);
    }

    #[test]
    fn vfo_underlines_the_active_digit() {
        let t = Theme::sdr();
        // 145.500 MHz, 10 kHz step → the 10-kHz digit is the first decimal-2 ('0'
        // in ".50"). Exactly one span carries UNDERLINED.
        let spans = vfo_spans(145_500_000, 10_000, t.border_accent, t.label, t.value_hi);
        let underlined: Vec<&str> = spans
            .iter()
            .filter(|s| s.style.add_modifier.contains(Modifier::UNDERLINED))
            .map(|s| s.content.as_ref())
            .collect();
        assert_eq!(underlined.len(), 1, "exactly one active digit");
        // "145.500": frac index 1 (5→exp5,4→exp4) → the '0' after the '5'
        assert_eq!(underlined[0], "0");
        // active digit is brightened, not the plain accent
        let act = spans
            .iter()
            .find(|s| s.style.add_modifier.contains(Modifier::UNDERLINED))
            .unwrap();
        assert_eq!(act.style.fg, Some(t.value_hi));
    }

    #[test]
    fn vfo_step_above_screen_underlines_nothing() {
        let t = Theme::sdr();
        // 5 MHz, 10 MHz step → tens-of-MHz digit, which doesn't exist → no underline
        let spans = vfo_spans(5_000_000, 10_000_000, t.border_accent, t.label, t.value_hi);
        let any = spans
            .iter()
            .any(|s| s.style.add_modifier.contains(Modifier::UNDERLINED));
        assert!(!any, "active digit off-screen → nothing underlined");
    }

    #[test]
    fn gain_bar_half_gain() {
        let (filled, empty) = gain_bar(20, 40, 8);
        assert_eq!(filled.chars().count(), 4);
        assert_eq!(empty.chars().count(), 4);
    }

    #[test]
    fn gain_bar_total_always_equals_width() {
        for gain in [0u32, 1, 16, 20, 40] {
            let (f, e) = gain_bar(gain, 40, 8);
            assert_eq!(
                f.chars().count() + e.chars().count(),
                8,
                "gain={gain}: filled({}) + empty({}) != 8",
                f.chars().count(),
                e.chars().count()
            );
        }
    }

    #[test]
    fn top_band_gap_rx_state() {
        // HackRF One (len=10), badge " ● RX " (len=6), fw "2024.02.1" (len=9), inner=78
        // amp_val "ON " (3), usb_val "10.0 MB/s" (9)
        assert_eq!(top_band_gap(10, 6, 9, Some(3), 9, 78), 9);
    }

    #[test]
    fn top_band_gap_idle_state() {
        // badge " ○ IDLE " is 2 chars wider than RX → gap shrinks by 2
        assert_eq!(top_band_gap(10, 8, 9, Some(3), 9, 78), 7);
    }

    #[test]
    fn top_band_gap_observer_state() {
        // badge " ◈ OBSERVER " (len=12), fw "—" (len=1)
        assert_eq!(top_band_gap(10, 12, 1, Some(3), 9, 78), 11);
    }

    /// A device with no boost draws neither the label nor the value, so the gap
    /// has to grow by the whole four column field. Passing zero instead leaves a
    /// hole at the right edge, which is what the live run showed.
    #[test]
    fn the_gap_absorbs_a_boost_field_that_is_not_drawn() {
        let with = top_band_gap(10, 6, 9, Some(3), 9, 78);
        let without = top_band_gap(10, 6, 9, None, 9, 78);
        assert_eq!(without, with + 4 + 3, "the label and its value");
    }

    #[test]
    fn fmt_freq_compact_units() {
        assert_eq!(fmt_freq_compact(1_000_000), "1M");
        assert_eq!(fmt_freq_compact(145_000_000), "145M");
        assert_eq!(fmt_freq_compact(24_000_000), "24M");
        assert_eq!(fmt_freq_compact(6_000_000_000), "6G"); // whole GHz drops decimal
        assert_eq!(fmt_freq_compact(1_766_000_000), "1.8G");
        assert_eq!(fmt_freq_compact(300_000), "300k");
    }

    #[test]
    fn range_frac_endpoints_monotonic_and_clamp() {
        let (lo, hi) = (1_000_000u64, 6_000_000_000u64);
        assert!((range_frac(lo, lo, hi) - 0.0).abs() < 1e-9, "min → 0");
        assert!((range_frac(hi, lo, hi) - 1.0).abs() < 1e-9, "max → 1");
        // The whole point of the γ-power axis: the low end no longer eats half the
        // bar. 120 MHz sat at ~0.55 on a log axis; here it must be well under a
        // quarter, and the GHz range gets the room instead.
        assert!(
            range_frac(120_000_000, lo, hi) < 0.25,
            "120 MHz should sit in the lower quarter, got {}",
            range_frac(120_000_000, lo, hi)
        );
        assert!(
            range_frac(1_000_000_000, lo, hi) > 0.40,
            "1 GHz should be past the low band, got {}",
            range_frac(1_000_000_000, lo, hi)
        );
        // Strictly increasing with frequency.
        assert!(range_frac(100_000_000, lo, hi) < range_frac(1_000_000_000, lo, hi));
        assert!(range_frac(1_000_000_000, lo, hi) < range_frac(3_000_000_000, lo, hi));
        // out-of-range clamps to the ends
        assert_eq!(range_frac(500_000, lo, hi), 0.0);
        assert_eq!(range_frac(9_000_000_000, lo, hi), 1.0);
    }

    #[test]
    fn rail_spans_always_track_width() {
        // The rail must be exactly track_w columns for every marker position and
        // both with/without a band callout, so the outer width math holds.
        let t = Theme::sdr();
        for track_w in [8usize, 20, 40, 67] {
            for marker in [0usize, 1, track_w / 2, track_w - 2, track_w - 1] {
                for band in [None, Some("2m"), Some("ISM433")] {
                    let w: usize = rail_spans(track_w, marker, band, &t)
                        .iter()
                        .map(|s| s.width())
                        .sum();
                    assert_eq!(
                        w, track_w,
                        "track_w={track_w} marker={marker} band={band:?}"
                    );
                }
            }
        }
    }

    /// **An attenuator reads as the negative gain it is.** The HF+'s ATT at
    /// -12 dB is drawn as `-12dB` with its bar over -48..0, never floored to
    /// `0 dB`, which is what the header once showed for 48 dB of attenuation.
    #[test]
    fn an_attenuator_reads_negative_in_the_header() {
        let mut m = crate::state::SdrMetrics::fixture().streaming();
        m.caps = std::sync::Arc::new(crate::hardware::native::airspyhf::caps(&[768_000], 2048));
        m.radio.config_sample_rate = 768_000.0;
        m.radio.frequency = 7_100_000;
        m.radio.gains = vec![-12.0, 6.0];
        let out = crate::ui::fixture::draw(HeaderPanel, 140, 8, &m).join("\n");
        assert!(out.contains("ATT"), "{out}");
        assert!(out.contains("-12dB"), "{out}");
        assert!(out.contains("SR 0.768 Msps"), "the rate, not 0.8: {out}");
        assert!(out.contains(" 6 dB"), "the LNA: {out}");
        m.radio.gains = vec![-48.0, 0.0];
        let deepest = crate::ui::fixture::draw(HeaderPanel, 140, 8, &m).join("\n");
        assert!(deepest.contains("-48dB"), "{deepest}");
        assert!(!deepest.contains("ATT        0 dB"), "{deepest}");
    }

    /// **A stage's dB is shown only where it was measured.** The R2's LNA
    /// table holds from 88 to 170 MHz: tuned to 943.4 MHz the header gives
    /// its position, `14/14`, and no dB; tuned to 92.8 MHz, its 36 dB. The
    /// mixer, the second key, was measured everywhere and reads in dB at both.
    #[test]
    fn the_header_gives_a_position_where_a_stage_was_not_measured() {
        let mut m = crate::state::SdrMetrics::fixture()
            .streaming()
            .band_measured_chain();
        let far = crate::ui::fixture::draw(HeaderPanel, 140, 8, &m).join("\n");
        assert!(far.contains("14/14"), "{far}");
        assert!(!far.contains("36 dB"), "{far}");
        assert!(far.contains("12 dB"), "the mixer still reads in dB:\n{far}");

        m.radio.frequency = 92_800_000;
        let near = crate::ui::fixture::draw(HeaderPanel, 140, 8, &m).join("\n");
        assert!(near.contains("36 dB"), "{near}");
        assert!(!near.contains("14/14"), "{near}");
    }

    /// **On a curve the header names the curve and every stage**: the step,
    /// each stage's register position, and the chain in dB where it holds;
    /// a dash for the total outside the LNA's band, and a chain off the curve
    /// marked as near its step, not on it.
    #[test]
    fn the_header_names_the_curve_and_every_stage_on_it() {
        let mut m = crate::state::SdrMetrics::fixture()
            .streaming()
            .band_measured_chain()
            .on_curve(0, 10);
        m.radio.frequency = 92_800_000;
        let near = crate::ui::fixture::draw(HeaderPanel, 160, 8, &m).join("\n");
        assert!(
            near.contains("LIN 10/21 \u{25b8} LNA 6 \u{00b7} MIX 1 \u{00b7} VGA 10   51 dB"),
            "{near}"
        );
        m.radio.frequency = 943_400_000;
        let far = crate::ui::fixture::draw(HeaderPanel, 160, 8, &m).join("\n");
        assert!(far.contains("VGA 10   \u{2014}"), "{far}");
        assert!(!far.contains("51 dB"), "{far}");
        m.radio.gains = vec![36.02, 16.24, 49.96];
        let off = crate::ui::fixture::draw(HeaderPanel, 160, 8, &m).join("\n");
        assert!(
            off.contains("LIN \u{2248}21/21 \u{25b8} LNA 14 \u{00b7} MIX 15 \u{00b7} VGA 15"),
            "{off}"
        );
    }

    /// **Under the AGC the header says the tuner is setting it**: on the R2
    /// `AGC` where the curve would be and `auto` for the LNA and mixer, the
    /// VGA's own position, no total; on an RTL-SDR `AGC` where its last
    /// manual tuner gain used to stay.
    #[test]
    fn the_header_says_what_the_agc_is_setting() {
        let mut m = crate::state::SdrMetrics::fixture()
            .streaming()
            .band_measured_chain()
            .on_curve(0, 10);
        m.radio.frequency = 92_800_000;
        m.radio.amp_enabled = true;
        let r2 = crate::ui::fixture::draw(HeaderPanel, 160, 8, &m).join("\n");
        assert!(
            r2.contains("AGC \u{25b8} LNA auto \u{00b7} MIX auto \u{00b7} VGA 10   \u{2014}"),
            "{r2}"
        );
        let mut rtl = crate::state::SdrMetrics::fixture().streaming().rtlsdr();
        rtl.radio.set_stage_gain(0, 29.0);
        rtl.radio.amp_enabled = true;
        let out = crate::ui::fixture::draw(HeaderPanel, 160, 8, &rtl).join("\n");
        assert!(out.contains("AGC") && !out.contains("29 dB"), "{out}");
    }

    /// **A filter switched in where the radio is tuned is named on top**,
    /// since every level on the deck is read through it.
    #[test]
    fn the_header_names_a_filter_in() {
        let mut m = crate::state::SdrMetrics::fixture().streaming();
        let plain = crate::ui::fixture::draw(HeaderPanel, 160, 8, &m).join("\n");
        assert!(!plain.contains("NOTCH"), "{plain}");
        m.radio.filter_in = Some("DAB notch");
        let out = crate::ui::fixture::draw(HeaderPanel, 160, 8, &m).join("\n");
        assert!(out.contains("DAB NOTCH IN"), "{out}");
    }

    /// **Where the radio reports what its AGC set, the header says it**: the
    /// RSP1B's IF as `IF AGC 28 dB` and the chain's total following it;
    /// before the first report, `auto` and a dash.
    #[test]
    fn the_header_shows_the_agc_as_the_radio_reports_it() {
        let mut m = crate::state::SdrMetrics::fixture().streaming();
        let mut caps = (*m.caps).clone();
        caps.gain = crate::hardware::native::sdrplay::model::gain_model();
        m.caps = std::sync::Arc::new(caps);
        m.radio.frequency = 150_000_000;
        m.radio.gains = vec![3.0, 14.12];
        m.radio.gain_curve = Some(1);
        m.radio.amp_enabled = true;
        let before = crate::ui::fixture::draw(HeaderPanel, 160, 8, &m).join("\n");
        assert!(
            before.contains("AGC \u{25b8} LNA 3 \u{00b7} IF auto   \u{2014}"),
            "{before}"
        );
        m.radio.auto_db = vec![None, Some(27.98)];
        let out = crate::ui::fixture::draw(HeaderPanel, 160, 8, &m).join("\n");
        assert!(
            out.contains("AGC \u{25b8} LNA 3 \u{00b7} IF AGC 28 dB   77 dB"),
            "{out}"
        );
    }

    /// A gain below 0 dB reads as itself: the R2's 5 GHz band starts at
    /// -10 dB, and a header that said 0 there hid ten settings' worth.
    #[test]
    fn a_gain_below_zero_reads_as_itself() {
        let mut m = crate::state::SdrMetrics::fixture().streaming();
        let mut caps = (*m.caps).clone();
        caps.gain = crate::hardware::native::pluto::device::caps().gain;
        m.caps = std::sync::Arc::new(caps);
        m.radio.frequency = 5_000_500_000;
        m.radio.gains = vec![0.0];
        let out = crate::ui::fixture::draw(HeaderPanel, 160, 8, &m).join("\n");
        assert!(out.contains("-10dB"), "{out}");
    }

    /// Another program transmitting on the radio is said on the top line.
    #[test]
    fn another_programs_transmission_is_said_on_the_top_line() {
        let mut m = crate::state::SdrMetrics::fixture().streaming();
        let quiet = crate::ui::fixture::draw(HeaderPanel, 160, 8, &m).join("\n");
        assert!(!quiet.contains("TRANSMITTING"), "{quiet}");
        m.radio.other_tx = Some("1 DDS tone set".into());
        let out = crate::ui::fixture::draw(HeaderPanel, 160, 8, &m).join("\n");
        assert!(out.contains("TRANSMITTING TOO"), "{out}");
    }

    /// A single knob under the radio's AGC shows what the radio reports the
    /// AGC chose, and only that: without a report it says nothing more.
    #[test]
    fn a_single_knob_under_the_agc_shows_the_radios_report() {
        let mut m = crate::state::SdrMetrics::fixture().streaming();
        let mut caps = (*m.caps).clone();
        caps.gain = crate::hardware::native::pluto::device::caps().gain;
        m.caps = std::sync::Arc::new(caps);
        m.radio.frequency = 433_500_000;
        m.radio.gains = vec![20.0];
        m.radio.amp_enabled = true;
        let before = crate::ui::fixture::draw(HeaderPanel, 160, 8, &m).join("\n");
        assert!(!before.contains("AGC 37"), "{before}");
        m.radio.auto_db = vec![Some(37.2)];
        let out = crate::ui::fixture::draw(HeaderPanel, 160, 8, &m).join("\n");
        assert!(out.contains("AGC 37 dB"), "{out}");
    }

    /// A radio with a gap between its bands shows the gap on the dial where
    /// the gap's frequencies would fall: the rule capped at each band's edge,
    /// the gap named between the caps where the name fits and blank where it
    /// does not; the needle, the labels and the strip's width are as on any
    /// radio.
    #[test]
    fn the_dial_caps_and_names_a_gap_between_bands() {
        let t = Theme::sdr();
        let gaps = [std::ops::RangeInclusive::new(31_000_001, 59_999_999)];
        let line = compose_band_strip(
            7_074_000,
            9_000,
            260_000_000,
            &gaps,
            "9k".into(),
            "260M".into(),
            &t,
            120,
        );
        let text: String = line.spans.iter().map(|s| s.content.as_ref()).collect();
        assert_eq!(text.chars().count(), 120);
        assert!(text.contains('◆'), "{text}");
        // The track starts after "├─ 9k " (6 columns) and ends before " 260M ─┤".
        let track: Vec<char> = text.chars().skip(6).take(120 - 6 - 8).collect();
        let col = |hz: u64| {
            (range_frac(hz, 9_000, 260_000_000) * (track.len() - 1) as f64).round() as usize
        };
        let (start, end) = (col(31_000_001), col(59_999_999));
        assert_eq!(track[start], '╡', "the HF band's edge is capped: {text}");
        assert_eq!(track[end], '╞', "the VHF band's edge is capped: {text}");
        let inside: String = track[start + 1..end].iter().collect();
        assert_eq!(inside.trim(), "31\u{2013}60M", "the gap is named: {text}");
        assert!(!inside.contains(['━', '┈']), "no rule in the gap: {text}");
        assert!(
            matches!(track[col(20_000_000)], '━' | '┈'),
            "inside the HF band: {text}"
        );
        assert!(
            matches!(track[col(150_000_000)], '━' | '┈'),
            "inside the VHF band: {text}"
        );
        // Too narrow for the name: the caps alone, the gap blank between them.
        let narrow = compose_band_strip(
            7_074_000,
            9_000,
            260_000_000,
            &gaps,
            "9k".into(),
            "260M".into(),
            &t,
            48,
        );
        let narrow: String = narrow.spans.iter().map(|s| s.content.as_ref()).collect();
        assert_eq!(narrow.chars().count(), 48);
        assert!(narrow.contains('╡') && narrow.contains('╞'), "{narrow}");
        assert!(!narrow.contains("31\u{2013}"), "{narrow}");
        let without = compose_band_strip(
            7_074_000,
            9_000,
            260_000_000,
            &[],
            "9k".into(),
            "260M".into(),
            &t,
            120,
        );
        let plain: String = without.spans.iter().map(|s| s.content.as_ref()).collect();
        assert!(!plain.contains("  "), "no gap, no blank: {plain}");
    }

    /// The gap's name is the band edges either side of it, the unit once
    /// where both share it.
    #[test]
    fn a_gap_is_named_by_the_band_edges_beside_it() {
        let hf_plus = std::ops::RangeInclusive::new(31_000_001, 59_999_999);
        assert_eq!(gap_label(&hf_plus), "31\u{2013}60M");
        let across = std::ops::RangeInclusive::new(900_001, 1_999_999);
        assert_eq!(gap_label(&across), "900k\u{2013}2M");
    }

    #[test]
    fn band_strip_total_width_matches_outer() {
        // The composed strip must be exactly `outer_width` columns so the ├/┤ caps
        // land on the border and nothing is truncated or padded. Exercised across
        // an in-band frequency (named tab) and an out-of-band one (% tab).
        let t = Theme::sdr();
        for outer in [60u16, 78, 120, 200] {
            for (lbl, line) in [
                (
                    "named",
                    compose_band_strip(
                        145_500_000,
                        1_000_000,
                        6_000_000_000,
                        &[],
                        "1M".into(),
                        "6G".into(),
                        &t,
                        outer,
                    ),
                ),
                (
                    "percent",
                    compose_band_strip(
                        200_000_000,
                        1_000_000,
                        6_000_000_000,
                        &[],
                        "1M".into(),
                        "6G".into(),
                        &t,
                        outer,
                    ),
                ),
            ] {
                let w: usize = line.spans.iter().map(|s| s.width()).sum();
                assert_eq!(w, outer as usize, "{lbl} strip width at outer={outer}");
                assert_eq!(line.spans.first().unwrap().content.as_ref(), "├");
                assert_eq!(line.spans.last().unwrap().content.as_ref(), "┤");
            }
        }
    }
    /// The header names the backend, and it names the right one.
    ///
    /// It used to work this out from the gain model: a device with one gain
    /// control was an RTL-SDR. That held while there were two backends and broke
    /// the moment a HackRF reached through SoapySDR reported a single overall
    /// gain, at which point the header introduced it as `rtl-sdr librtlsdr`.
    #[test]
    fn the_header_names_the_backend_the_device_came_from() {
        let chain = crate::ui::fixture::draw(
            HeaderPanel,
            120,
            8,
            &crate::state::SdrMetrics::fixture()
                .streaming()
                .named_chain(),
        )
        .join("\n");
        assert!(chain.contains("soapysdr"), "{chain}");
        assert!(!chain.contains("librtlsdr"), "not an RTL-SDR:\n{chain}");

        // And a HackRF still shows its own firmware.
        let hackrf = crate::ui::fixture::draw(
            HeaderPanel,
            120,
            8,
            &crate::state::SdrMetrics::fixture().streaming(),
        )
        .join("\n");
        assert!(!hackrf.contains("soapysdr"), "{hackrf}");
    }

    /// And it does not offer a front end boost the radio does not have. This is
    /// the fourth surface that had to learn the same thing, after the rail, the
    /// micro gain view and the Keys pane.
    #[test]
    fn the_header_omits_a_boost_the_device_does_not_have() {
        let chain = crate::ui::fixture::draw(
            HeaderPanel,
            120,
            8,
            &crate::state::SdrMetrics::fixture()
                .streaming()
                .named_chain_no_boost(),
        )
        .join("\n");
        assert!(!chain.contains("AGC"), "{chain}");
        assert!(!chain.contains("AMP"), "{chain}");
        assert!(
            chain.contains("USB"),
            "the rest of the band survives:\n{chain}"
        );
    }

    /// A `SdrMetrics` sitting in the NET section on Wi-Fi channel 6.
    fn net_fixture() -> SdrMetrics {
        let mut m = SdrMetrics::fixture();
        m.show_view(crate::signal::net::SECTION, "net");
        m.radio.frequency = 2_437_000_000;
        m.radio.config_sample_rate = 20_000_000.0;
        m
    }

    /// `m` as the worker leaves it while streaming: its account of a block
    /// at the radio's tuning, naming the channels the state names.
    fn live(m: &SdrMetrics) -> SdrMetrics {
        let mut m = m.clone();
        m.radio.hw_streaming = true;
        let span = if m.radio.bb_filter_hz > 0 {
            (m.radio.bb_filter_hz as f64).min(m.radio.config_sample_rate)
        } else {
            m.radio.config_sample_rate
        };
        let w = &m.net.bt_channels_watched;
        let bt = w.iter().min().copied().zip(w.iter().max().copied());
        m.net.receiver = Some(crate::state::ReceiverNow {
            centre_hz: m.radio.frequency,
            span_hz: span as u64,
            ble: m.net.ble_channel,
            coded: m.net.coded_channel,
            bt,
        });
        m
    }

    fn net_band_text(m: &SdrMetrics, width: u16) -> (String, Vec<Span<'static>>) {
        let theme = crate::Theme::sdr();
        let line = net_band_line(&crate::ui::View::of(m), &theme, width);
        let text = line.spans.iter().map(|s| s.content.as_ref()).collect();
        (text, line.spans)
    }

    /// **The ADC's saturation, when it matters, first on the band line**: the
    /// same reading and scale every other SAT readout uses, amber from 1 %,
    /// red from 5 %, and nothing below 1 %, where there is nothing to say.
    #[test]
    fn the_net_band_says_when_the_adc_clips() {
        let theme = crate::Theme::sdr();
        let mut m = net_fixture();
        m.signal.adc_saturation_pct = 0.5;
        assert!(!net_band_text(&m, 191).0.contains("SAT"));

        m.signal.adc_saturation_pct = 4.4;
        let (text, spans) = net_band_text(&m, 191);
        assert!(text.contains(" · SAT 4.4 % · "), "{text}");
        let sat = spans.iter().find(|s| s.content.contains("SAT")).unwrap();
        assert_eq!(sat.style.fg, Some(theme.status_warn));

        m.signal.adc_saturation_pct = 6.0;
        let (_, spans) = net_band_text(&m, 191);
        let sat = spans.iter().find(|s| s.content.contains("SAT")).unwrap();
        assert_eq!(sat.style.fg, Some(theme.status_crit));
    }

    /// **A clip that has passed is remembered the way the rail remembers it**:
    /// the same `last clip` line, loud while fresh, then grey, then gone. The
    /// live reading takes its place while the ADC is still over the line.
    #[test]
    fn the_net_band_remembers_a_clip_like_the_rail() {
        let theme = crate::Theme::sdr();
        let now = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap()
            .as_secs();
        let mut m = net_fixture();
        m.signal.adc_saturation_pct = 0.2;

        m.signal.last_clip_at = Some(now - 2);
        let (text, spans) = net_band_text(&m, 191);
        assert!(text.contains("\u{26a0} last clip "), "{text}");
        let clip = spans
            .iter()
            .find(|s| s.content.contains("last clip"))
            .unwrap();
        assert_eq!(clip.style.fg, Some(theme.status_crit));

        m.signal.last_clip_at = Some(now - 20);
        let (_, spans) = net_band_text(&m, 191);
        let clip = spans
            .iter()
            .find(|s| s.content.contains("last clip"))
            .unwrap();
        assert_eq!(clip.style.fg, Some(theme.stale));

        m.signal.last_clip_at = Some(now - 120);
        assert!(!net_band_text(&m, 191).0.contains("clip"));

        // Still over the line: the reading itself, not the memory of it.
        m.signal.last_clip_at = Some(now);
        m.signal.adc_saturation_pct = 6.0;
        let (text, _) = net_band_text(&m, 191);
        assert!(
            text.contains("SAT 6.0 %") && !text.contains("last clip"),
            "{text}"
        );

        // The memory gives way last too: the narrowest band line that holds
        // one field beside " Overview · SURVEY" keeps the clip, not the channel.
        m.signal.adc_saturation_pct = 0.2;
        let (text, _) = net_band_text(&m, 35);
        assert!(text.contains("last clip"), "{text}");
    }

    /// Narrow, everything else gives way before it: a clipping ADC makes
    /// every number after it doubtful.
    #[test]
    fn saturation_is_the_last_field_to_give_way() {
        let mut m = net_fixture();
        m.signal.adc_saturation_pct = 4.4;
        let (text, _) = net_band_text(&m, 30);
        assert!(text.contains("SAT 4.4 %"), "{text}");
        assert!(!text.contains("MHz"), "{text}");
    }

    /// The band line names the section it is in: the band's own, or either
    /// Bluetooth's, as the menu titles them.
    #[test]
    fn the_net_band_names_its_section() {
        let theme = crate::Theme::sdr();
        for (section, title) in [
            ("net", " Overview ·"),
            ("le", " Low Energy ·"),
            ("classic", " Classic ·"),
        ] {
            let m = net_fixture();
            let ui = crate::ui::UiState {
                section: section.to_string(),
                ..crate::ui::UiState::default()
            };
            let text: String = net_band_line(&crate::ui::View::new(&m, &ui), &theme, 191)
                .spans
                .iter()
                .map(|s| s.content.as_ref())
                .collect();
            assert!(text.starts_with(title), "{section}: {text}");
        }
    }

    /// In NET the strip lights what the radio sees: the window around the
    /// tuning, the watched classic channels in their ink within it, and the
    /// BLE decoder's channel as a dot, the whole strip exactly the frame wide.
    #[test]
    fn the_net_strip_lights_the_window_and_marks_the_decoders() {
        let theme = crate::Theme::sdr();
        let mut m = net_fixture();
        m.radio.frequency = 2_410_000_000;
        m.radio.config_sample_rate = 8_000_000.0;
        // No baseband filter narrowing it: the span is the rate.
        m.radio.bb_filter_hz = 0;
        m.net.ble_channel = Some(3);
        m.net.bt_channels_watched = (5..=11).collect();
        let line = net_band_strip(&crate::ui::View::of(&live(&m)), &theme, 191);
        let text: String = line.spans.iter().map(|s| s.content.as_ref()).collect();
        assert_eq!(text.chars().count(), 191, "{text}");
        let lit = |c: ratatui::style::Color| {
            line.spans
                .iter()
                .filter(|s| s.content == "\u{2501}" && s.style.fg == Some(c))
                .count()
        };
        // Eight megahertz of an 83.5 MHz band on a ~174-column track.
        let window = lit(theme.border_accent) + lit(theme.net_bt) + 1;
        assert!((15..=19).contains(&window), "{window}: {text}");
        assert!(lit(theme.net_bt) >= 12, "{text}");
        let dots: Vec<_> = line
            .spans
            .iter()
            .filter(|s| s.content == "\u{25cf}")
            .collect();
        assert_eq!(dots.len(), 1, "{text}");
        assert_eq!(dots[0].style.fg, Some(theme.net_ble));
        // The dot sits inside the lit window, not somewhere on the dashes.
        let at = text.chars().position(|c| c == '\u{25cf}').unwrap();
        let first = text.chars().position(|c| c == '\u{2501}').unwrap();
        assert!(at > first && at < first + window, "{text}");
    }

    /// **The band line tells one moment.** The radio has moved on to
    /// 2457.5 MHz while the worker's last block was at 2441.5: the line and
    /// the strip name the block's frequency with the block's channels,
    /// never the new tuning beside the old channels.
    #[test]
    fn the_net_band_tells_one_moment() {
        let theme = crate::Theme::sdr();
        let mut m = net_fixture();
        m.show_section("classic");
        m.radio.hw_streaming = true;
        m.radio.frequency = 2_457_500_000;
        m.net.receiver = Some(crate::state::ReceiverNow {
            centre_hz: 2_441_500_000,
            span_hz: 20_000_000,
            ble: Some(18),
            coded: None,
            bt: Some((36, 43)),
        });
        let (text, _) = net_band_text(&m, 191);
        assert!(text.contains("2441.500 MHz"), "{text}");
        assert!(!text.contains("2457.500"), "{text}");
        assert!(
            text.contains("BLE 18") && text.contains("BT 36\u{2013}43"),
            "{text}"
        );
        let strip = |m: &SdrMetrics| -> String {
            net_band_strip(&crate::ui::View::of(m), &theme, 191)
                .spans
                .iter()
                .map(|s| s.content.to_string())
                .collect()
        };
        let mut there = m.clone();
        there.radio.frequency = 2_441_500_000;
        assert_eq!(
            strip(&m),
            strip(&there),
            "the strip follows the block, not the radio"
        );
    }

    /// **Stopped, the line names no receiver**: no channel decoded, no load
    /// and no gaps as if they were live, only the tuning and the rate; the
    /// strip lights the window and marks no decoder.
    #[test]
    fn stopped_the_net_band_names_no_receiver() {
        let theme = crate::Theme::sdr();
        let mut m = net_fixture();
        m.show_section("classic");
        m.radio.hw_streaming = false;
        m.radio.frequency = 2_426_000_000;
        m.net.receiver = Some(crate::state::ReceiverNow {
            centre_hz: 2_441_500_000,
            span_hz: 20_000_000,
            ble: Some(18),
            coded: None,
            bt: Some((36, 43)),
        });
        m.net.health.last_block = Some(std::time::Instant::now());
        m.net.health.gaps = 2654;
        m.net.health.decode_load = Some(4.48);
        let (text, _) = net_band_text(&m, 191);
        assert!(text.contains("2426.000 MHz"), "{text}");
        for gone in ["BLE", "BT ", "decode", "gaps"] {
            assert!(!text.contains(gone), "{gone}: {text}");
        }
        let line = net_band_strip(&crate::ui::View::of(&m), &theme, 191);
        assert!(!line.spans.iter().any(|s| s.content == "\u{25cf}"));
        assert!(!line.spans.iter().any(|s| s.style.fg == Some(theme.net_bt)));
    }

    /// A Wi-Fi view on channel 6.
    fn wifi_fixture() -> SdrMetrics {
        let mut m = net_fixture();
        m.show_view("wifi_channel", "wifi_survey");
        m
    }

    /// **On a Wi-Fi view the band names the Wi-Fi channel, in Wi-Fi's ink**,
    /// and no Bluetooth channel: none is decoded there, even if a stale one
    /// is still in the state.
    #[test]
    fn a_wifi_view_names_its_wifi_channel() {
        let theme = crate::Theme::sdr();
        let mut m = wifi_fixture();
        m.net.ble_channel = Some(38);
        m.net.bt_channels_watched = vec![35, 36];
        let (text, spans) = net_band_text(&live(&m), 191);
        assert!(text.contains("\u{25cf} WIFI ch6"), "{text}");
        assert!(!text.contains("BLE") && !text.contains("BT "), "{text}");
        let dot = spans.iter().find(|s| s.content == "\u{25cf}").unwrap();
        assert_eq!(dot.style.fg, Some(theme.net_wifi));
    }

    /// Between channels it names none, and says so.
    #[test]
    fn a_wifi_view_off_a_centre_says_so() {
        let mut m = wifi_fixture();
        m.radio.frequency = 2_439_500_000;
        let (text, _) = net_band_text(&live(&m), 191);
        assert!(text.contains("WIFI off-centre"), "{text}");
        assert!(!text.contains("ch6"), "{text}");
    }

    /// On a Wi-Fi view the strip's window is lit in Wi-Fi's ink, with no
    /// Bluetooth mark in it.
    #[test]
    fn the_wifi_strip_lights_the_window_in_wifi_ink() {
        let theme = crate::Theme::sdr();
        let mut m = wifi_fixture();
        m.radio.bb_filter_hz = 0;
        m.net.ble_channel = Some(38);
        m.net.bt_channels_watched = vec![35, 36];
        let line = net_band_strip(&crate::ui::View::of(&m), &theme, 191);
        let lit = |c: ratatui::style::Color| {
            line.spans
                .iter()
                .filter(|s| s.content == "\u{2501}" && s.style.fg == Some(c))
                .count()
        };
        assert!(lit(theme.net_wifi) >= 30, "a 20 MHz window");
        assert_eq!(lit(theme.border_accent) + lit(theme.net_bt), 0);
        assert!(!line.spans.iter().any(|s| s.content == "\u{25cf}"));
    }

    /// The mode is the first thing the header says and it is never ambiguous:
    /// exactly one of the two words is on screen, whichever mode is running.
    #[test]
    fn exactly_one_mode_word_is_on_screen() {
        for (mode, want, other) in [
            (crate::state::NetMode::Survey, "SURVEY", "LOCK"),
            (crate::state::NetMode::Lock, "LOCK", "SURVEY"),
        ] {
            let mut m = net_fixture();
            m.net.mode = mode;
            let out = crate::ui::fixture::draw(HeaderPanel, 100, 5, &m).join("\n");
            assert!(out.contains(want), "{want} missing from:\n{out}");
            assert!(!out.contains(other), "{other} present too:\n{out}");
        }
    }

    /// Outside the section the header is the one it has always been: no mode
    /// word, and the gain staging still there.
    #[test]
    fn the_variant_is_confined_to_its_own_section() {
        let m = SdrMetrics::fixture();
        let out = crate::ui::fixture::draw(HeaderPanel, 100, 5, &m).join("\n");
        assert!(!out.contains("SURVEY") && !out.contains("LOCK"), "{out}");
        assert!(!out.contains(" Band · "), "{out}");
    }

    #[test]
    fn the_channel_is_named_beside_the_frequency() {
        let out = crate::ui::fixture::draw(HeaderPanel, 100, 5, &live(&net_fixture())).join("\n");
        assert!(out.contains("ch 6"), "{out}");
        assert!(out.contains("2437.000 MHz"), "{out}");
        assert!(out.contains("20.000 Msps"), "{out}");

        // Between channels there is no channel, and the header says nothing
        // rather than rounding to the nearest one.
        let mut m = net_fixture();
        m.radio.frequency = 2_439_500_000;
        let out = crate::ui::fixture::draw(HeaderPanel, 100, 5, &live(&m)).join("\n");
        assert!(!out.contains("ch "), "{out}");
        assert!(out.contains("2439.500 MHz"), "{out}");
    }

    /// At every width what is left is what matters most. The rate goes first,
    /// then the frequency, and the mode survives to the last column.
    #[test]
    fn the_band_gives_way_least_important_first() {
        let theme = crate::Theme::sdr();
        let v = Style::default();
        let fields = [
            BandField::new("Wi-Fi ch 6".to_string(), v, 5),
            BandField::new("2437.000 MHz".to_string(), v, 2),
            BandField::new("20.000 Msps".to_string(), v, 1),
            BandField::new("decode 12%".to_string(), v, 3),
            BandField::new("gaps 0".to_string(), v, 4),
        ];
        let render = |w: u16| -> String {
            compose_net_band("NET", crate::state::NetMode::Lock, &fields, &theme, w)
                .spans
                .iter()
                .map(|s| s.content.as_ref())
                .collect::<String>()
        };

        let wide = render(120);
        for f in &fields {
            assert!(wide.contains(&f.text()), "{} missing: {wide}", f.text());
        }
        // Reading order is kept whatever survives.
        assert!(wide.find("MHz") < wide.find("Msps"));
        assert!(wide.find("decode") < wide.find("gaps"));

        let middle = render(50);
        assert!(
            middle.contains("Wi-Fi ch 6") && middle.contains("gaps 0"),
            "{middle}"
        );
        assert!(
            !middle.contains("Msps"),
            "the rate should go first: {middle}"
        );

        let narrow = render(12);
        assert!(narrow.contains("LOCK"), "the mode must survive: {narrow}");
        assert!(!narrow.contains("ch 6"), "{narrow}");

        for w in [12u16, 30, 50, 120] {
            assert!(
                render(w).chars().count() <= w as usize,
                "width {w} overflowed: {:?}",
                render(w)
            );
        }
    }

    /// A radio parked on a BLE channel with the BLE decoder running is on BLE
    /// channel 37, not on whatever Wi-Fi number 2402 MHz is nearest to.
    #[test]
    fn a_running_decoder_names_its_own_channel() {
        let mut m = net_fixture();
        m.radio.frequency = 2_402_000_000;
        m.net.ble_channel = Some(37);
        let out = crate::ui::fixture::draw(HeaderPanel, 120, 5, &live(&m)).join("\n");
        assert!(out.contains("\u{25cf} BLE 37 adv"), "{out}");
        assert!(!out.contains("Wi-Fi"), "{out}");
        // A data channel says so: advertising never comes there.
        m.net.ble_channel = Some(3);
        let out = crate::ui::fixture::draw(HeaderPanel, 120, 5, &live(&m)).join("\n");
        assert!(out.contains("BLE 3 data"), "{out}");
        m.net.ble_channel = Some(37);

        // Classic Bluetooth watches a span of channels, and says which.
        m.net.ble_channel = None;
        m.net.bt_channels_watched = vec![38, 39, 40, 41];
        let out = crate::ui::fixture::draw(HeaderPanel, 120, 5, &live(&m)).join("\n");
        assert!(out.contains("\u{25a0} BT 38\u{2013}41"), "{out}");

        // Both at once, when both are running.
        m.net.ble_channel = Some(37);
        let out = crate::ui::fixture::draw(HeaderPanel, 120, 5, &live(&m)).join("\n");
        assert!(
            out.contains("\u{25cf} BLE 37 adv \u{b7} \u{25a0} BT 38\u{2013}41"),
            "{out}"
        );
    }

    /// The LE Coded receiver names its channel as BLE's does, in BLE's ink,
    /// and says which receiver it is: the same channel number on the LE 1M
    /// view is a different receiver listening for a different PHY.
    #[test]
    fn the_coded_receiver_names_its_own_channel() {
        let mut m = net_fixture();
        m.radio.frequency = 2_402_000_000;
        m.net.coded_channel = Some(37);
        let out = crate::ui::fixture::draw(HeaderPanel, 120, 5, &live(&m)).join("\n");
        assert!(out.contains("\u{25cf} CODED 37 adv"), "{out}");
        assert!(!out.contains("BLE 37"), "{out}");
        assert!(!out.contains("Wi-Fi"), "{out}");
    }

    /// Before the feed has delivered a block there is nothing to have been
    /// interrupted, and before a load has been measured there is no load: both
    /// are absent, never zero.
    #[test]
    fn gaps_and_load_appear_only_once_there_is_something_to_report() {
        let mut m = net_fixture();
        let out = crate::ui::fixture::draw(HeaderPanel, 140, 5, &live(&m)).join("\n");
        assert!(!out.contains("gaps"), "{out}");
        assert!(!out.contains("decode"), "{out}");

        m.net.health.last_block = Some(std::time::Instant::now());
        m.net.health.gaps = 3;
        m.net.health.decode_load = Some(0.42);
        let out = crate::ui::fixture::draw(HeaderPanel, 140, 5, &live(&m)).join("\n");
        assert!(out.contains("gaps 3"), "{out}");
        assert!(out.contains("decode 42%"), "{out}");
    }

    /// A percentage while it reads as one, a multiple of real time after.
    #[test]
    fn a_heavy_load_is_shown_as_a_multiple_of_real_time() {
        assert_eq!(load_text(0.42), "42%");
        assert_eq!(load_text(8.4), "840%");
        assert_eq!(load_text(1807.42), "1807\u{d7}");
    }

    /// The rail spans the band being worked, not the radio's whole range. On a
    /// HackRF the two differ by a factor of seventy, and on the wrong one the
    /// marker never moves.
    #[test]
    fn the_rail_spans_the_band_and_not_the_whole_radio() {
        let m = net_fixture();
        let net = crate::ui::fixture::draw(HeaderPanel, 100, 5, &m).join("\n");
        assert!(net.contains("2400") && net.contains("2483"), "{net}");
        assert!(
            !net.contains(" 6G "),
            "the full tuning range leaked in:\n{net}"
        );

        let plain = m.clone();
        let plain_ui = crate::ui::UiState {
            section: "lab".to_string(),
            ..crate::ui::UiState::default()
        };
        let out = crate::ui::fixture::draw_view(
            HeaderPanel,
            100,
            5,
            &crate::ui::View::new(&plain, &plain_ui),
        )
        .join("\n");
        assert!(out.contains(" 6G "), "{out}");
        assert!(!out.contains("2400"), "{out}");
    }

    /// While recording, the header says so with the file's own length and
    /// size, and from the first missing sample, how much is missing. Nothing
    /// once it has ended: the log says why.
    #[test]
    fn a_recording_shows_its_length_and_what_it_lost_in_the_header() {
        let mut m = SdrMetrics::fixture().streaming();
        let mut p = crate::state::RecordProgress {
            path: std::path::PathBuf::from("iq.sigmf-data"),
            rate_hz: 20e6,
            pairs: 248_000_000,
            bytes: 496_000_000,
            lost: 0,
            short: None,
            radio_drops: None,
            ended: None,
        };
        m.record.current = Some(p.clone());
        let out = crate::ui::fixture::draw(HeaderPanel, 120, 5, &m).join("\n");
        assert!(out.contains("\u{25cf} REC 12.4 s \u{b7} 496 MB"), "{out}");
        assert!(!out.contains("lost"), "{out}");
        assert!(
            out.contains("USB"),
            "the right-hand fields still fit: {out}"
        );

        p.lost = 64_000;
        m.record.current = Some(p.clone());
        let out = crate::ui::fixture::draw(HeaderPanel, 120, 5, &m).join("\n");
        assert!(out.contains("lost 3.2 ms"), "{out}");
        assert!(!out.contains("short"), "{out}");

        p.radio_drops = Some(7);
        m.record.current = Some(p.clone());
        let out = crate::ui::fixture::draw(HeaderPanel, 140, 5, &m).join("\n");
        assert!(out.contains("radio dropped 7"), "{out}");
        p.radio_drops = Some(0);

        p.short = Some(0.31);
        m.record.current = Some(p.clone());
        let out = crate::ui::fixture::draw(HeaderPanel, 140, 5, &m).join("\n");
        assert!(out.contains("short 31 %"), "{out}");

        p.ended = Some("stopped by the user".to_string());
        m.record.current = Some(p);
        let out = crate::ui::fixture::draw(HeaderPanel, 120, 5, &m).join("\n");
        assert!(!out.contains("REC"), "{out}");
    }

    /// **A banded stage reads its band's dB in the header**, the same state
    /// 43 dB at 150 MHz and 24 dB at 14 MHz, and its position where no band
    /// was measured.
    #[test]
    fn the_header_reads_a_banded_stage_in_its_bands_db() {
        let mut m = crate::state::SdrMetrics::fixture()
            .streaming()
            .banded_chain();
        let vhf = crate::ui::fixture::draw(HeaderPanel, 140, 8, &m).join("\n");
        assert!(vhf.contains("43 dB"), "{vhf}");
        // The gauge spans the band's figures: 43 of its 68 dB is five of the
        // eight cells, where a span of the settings (0..9) would fill them.
        let row = vhf.lines().find(|l| l.contains("LNA ")).unwrap();
        let cell = &row[row.find("LNA ").unwrap()..row.find("43 dB").unwrap()];
        let full = cell.chars().filter(|&c| c == '\u{2588}').count();
        assert_eq!(full, 5, "{row}");
        assert!(vhf.contains("20 dB"), "the IF:\n{vhf}");
        m.radio.frequency = 14_000_000;
        let hf = crate::ui::fixture::draw(HeaderPanel, 140, 8, &m).join("\n");
        assert!(hf.contains("24 dB"), "{hf}");
        m.radio.frequency = 1_200_000_000;
        let out = crate::ui::fixture::draw(HeaderPanel, 140, 8, &m).join("\n");
        assert!(out.contains("4/9"), "{out}");
    }
}
