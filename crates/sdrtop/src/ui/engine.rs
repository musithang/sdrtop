// SPDX-License-Identifier: GPL-3.0-or-later
// Copyright (C) 2026 MusiThang <viktor.laszlo92@protonmail.com>

use std::collections::HashSet;

use ratatui::{
    layout::{Constraint, Direction, Layout, Rect},
    Frame,
};

use crate::config::{LayoutConfig, Position};
use crate::ui::chrome;
use crate::ui::menu;
use crate::ui::panel::{Bond, Bonding, Panel};
use crate::ui::registry::PanelRegistry;

pub struct LayoutEngine {
    pub config: LayoutConfig,
    saved_active_preset: String,
    registry: PanelRegistry,
    focused_panel: Option<String>,
    hidden_panels: HashSet<String>,
    /// The sections, built once from the merged presets.
    ///
    /// The menu renders this and the number keys resolve through it, so both
    /// read one table instead of keeping two lists in step.
    ///
    /// Built in [`LayoutEngine::new_with_saved_preset`] and not rebuilt, because the preset table
    /// is fully merged before the engine is constructed (`App::build_ui` folds
    /// the built-ins, the user's preset directory and `config.toml` together
    /// first). `config` is `pub` and so could in principle gain a preset later;
    /// nothing does that outside the tests, and a preset added that way would be
    /// absent from the menu rather than break it.
    menu: menu::model::Menu,
    /// The views this radio is refused, for the menu to list as refused.
    refusals: Vec<menu::tree::Refusal>,
    /// The menu's trees: `menu` hung on the tiles, with `refusals` beside it.
    /// Rebuilt whenever either changes, which is only at startup.
    tree: menu::tree::Tree,
    startup_warnings: Vec<String>,
}

impl LayoutEngine {
    #[cfg(test)]
    pub fn new(config: LayoutConfig, registry: PanelRegistry) -> Self {
        let saved_active_preset = config.active_preset.clone();
        Self::new_with_saved_preset(config, registry, saved_active_preset)
    }

    pub fn new_with_saved_preset(
        config: LayoutConfig,
        registry: PanelRegistry,
        saved_active_preset: String,
    ) -> Self {
        let menu = menu::model::build(&config.presets);
        let tree = menu::tree::build(&menu, &[]);
        Self {
            config,
            saved_active_preset,
            registry,
            focused_panel: None,
            hidden_panels: HashSet::new(),
            menu,
            refusals: Vec::new(),
            tree,
            startup_warnings: Vec::new(),
        }
    }

    /// Take a section out of the menu that the presets alone would list:
    /// Wi-Fi's "being built" item on a radio whose rate can never run the
    /// bench it promises. The startup path decides; the menu is built before
    /// it knows.
    pub fn retire_menu_section(&mut self, id: &str) {
        self.menu.sections.retain(|s| s.id != id);
        self.tree = menu::tree::build(&self.menu, &self.refusals);
    }

    pub fn set_refusals(&mut self, refusals: Vec<menu::tree::Refusal>) {
        self.refusals = refusals;
        self.tree = menu::tree::build(&self.menu, &self.refusals);
    }

    /// The menu's two trees: the sections, and beside them what the radio
    /// was refused.
    pub fn menu_tree(&self) -> &menu::tree::Tree {
        &self.tree
    }

    pub fn set_startup_warnings(&mut self, warnings: Vec<String>) {
        self.startup_warnings = warnings;
    }

    /// Anything odd found while building the menu, for the caller to log once at
    /// startup. Collected rather than logged in `model` so that module needs no
    /// mutex and stays testable as a pure function.
    pub fn menu_warnings(&self) -> &[String] {
        &self.menu.warnings
    }

    pub fn startup_warnings(&self) -> &[String] {
        &self.startup_warnings
    }

    /// The section table the menu draws.
    pub fn menu(&self) -> &menu::model::Menu {
        &self.menu
    }

    /// The focus keys and bindings of every panel the layouts in menu
    /// section `section` show, in layout order, each panel once: what the Keys
    /// pane lists for that section,
    /// read from the registry so it cannot drift from the panels.
    pub fn section_controls(
        &self,
        section: usize,
        state: &crate::ui::View<'_>,
    ) -> Vec<menu::keys::Control> {
        let Some(s) = self.menu.sections.get(section) else {
            return Vec::new();
        };
        let mut out: Vec<menu::keys::Control> = Vec::new();
        let mut seen = HashSet::new();
        for entry in &s.entries {
            let Some(preset) = self.config.presets.get(&entry.preset) else {
                continue;
            };
            for spec in &preset.panels {
                let Some(panel) = self.registry.get(&spec.name) else {
                    continue;
                };
                let Some(key) = panel.focus_key() else {
                    continue;
                };
                if !seen.insert(spec.name.clone()) {
                    continue;
                }
                out.push(menu::keys::Control {
                    key,
                    title: panel.chrome(state).title.replace('_', ""),
                    bindings: panel.focus_bindings(),
                });
            }
        }
        out
    }
}

/// Where the deck is, and what a number key means there.
///
/// Its own impl block so the group reads together: these three are what `[1]` to
/// `[9]` and `[P]` resolve through, and unlike the methods below they answer
/// about the **active** preset rather than about the table.
impl LayoutEngine {
    /// Which section the deck is in: the section of the active preset.
    ///
    /// **Derived, never stored.** A second copy of "where am I" is a copy that
    /// can disagree with the screen, which is the bug this whole design exists to
    /// make impossible. `None` for a preset the menu hides, which today means
    /// `observer`, and for a preset that is not in the config at all.
    pub fn scope(&self) -> Option<&menu::model::Section> {
        let (si, _) = self.menu.locate(&self.config.active_preset)?;
        self.menu.sections.get(si)
    }

    /// The preset a number key selects right now, or `None` when this scope has
    /// no such slot.
    ///
    /// A digit past the end of a section names nothing. It deliberately does not
    /// wrap: a key that quietly means "the last one" is a key you cannot trust,
    /// and the menu would then be showing something other than what the keys do.
    pub fn preset_in_scope(&self, slot: u8) -> Option<&str> {
        let section = self.scope()?;
        section
            .entries
            .iter()
            .find(|e| e.slot == Some(slot))
            .map(|e| e.preset.as_str())
    }

    /// The next layout in this section, wrapping at its end. What `[P]` uses once
    /// it stops walking every preset in the config alphabetically.
    pub fn next_in_scope(&self) -> Option<String> {
        let (si, ei) = self.menu.locate(&self.config.active_preset)?;
        let entries = &self.menu.sections[si].entries;
        Some(entries[(ei + 1) % entries.len()].preset.clone())
    }
}

impl LayoutEngine {
    pub fn set_panel_hidden(&mut self, name: &str, hidden: bool) {
        if hidden {
            self.hidden_panels.insert(name.to_string());
        } else {
            self.hidden_panels.remove(name);
        }
    }

    pub fn active_preset(&self) -> &str {
        &self.config.active_preset
    }

    /// Whether the layout on screen asks for the mouse.
    pub fn wants_mouse(&self) -> bool {
        self.config.active_wants_mouse()
    }

    /// The band the layout on screen opens on, when it names one the engine
    /// knows.
    pub fn band(&self) -> Option<&'static crate::signal::listen::bands::Band> {
        self.config
            .active_band()
            .and_then(crate::signal::listen::bands::band)
    }

    /// The panel under `column`, `row` on a screen of `size`, and what that
    /// cell means to it: found in the placement [`Self::draw`] draws from,
    /// and asked of the panel in the rect it draws in.
    pub fn hit(
        &self,
        size: Rect,
        column: u16,
        row: u16,
        state: &crate::ui::View<'_>,
    ) -> Option<(String, crate::ui::panel::Target)> {
        let at = ratatui::layout::Position { x: column, y: row };
        let focused = self.focused_panel.as_deref();
        let placed = self.place(size, state);
        if let Some((upper, lower, halves)) = placed.bonded {
            for (panel, area, bond) in [
                (upper, halves[0], Bond::Below),
                (lower, halves[1], Bond::Above),
            ] {
                if area.contains(at) {
                    let focus = focused == Some(panel.name());
                    return panel
                        .hit(area, bond, column, row, state, focus)
                        .map(|t| (panel.name().to_string(), t));
                }
            }
        }
        let (spec, area) = placed.stacked.iter().find(|(_, r)| r.contains(at))?;
        let focus = focused == Some(spec.name.as_str());
        self.registry
            .hit_panel(&spec.name, *area, column, row, state, focus)
            .map(|t| (spec.name.clone(), t))
    }

    pub fn saved_active_preset(&self) -> &str {
        &self.saved_active_preset
    }

    /// Names of every panel the registry knows.
    ///
    /// Nothing draws this. It exists so `builder.rs` can check the built-in
    /// presets against the registry: presets are data and the registry is code,
    /// and a panel renamed on one side leaves the other quietly asking for a name
    /// that resolves to nothing.
    #[cfg(test)]
    pub fn registered_panel_names(&self) -> impl Iterator<Item = &'static str> + '_ {
        self.registry.panels_iter().map(|p| p.name())
    }

    /// Every registered panel, for the structural tests that ask each of them
    /// the same question. Nothing outside a test has a reason to walk the deck.
    #[cfg(test)]
    pub fn registered_panels(&self) -> impl Iterator<Item = &Box<dyn crate::ui::panel::Panel>> {
        self.registry.panels_iter()
    }

    /// Names of all defined presets (built-in + user). Used by the footer to
    /// show only the lab presets that actually exist.
    pub fn preset_names(&self) -> Vec<String> {
        self.config.presets.keys().cloned().collect()
    }

    pub fn set_preset(&mut self, name: &str) {
        if self.config.presets.contains_key(name) {
            self.config.active_preset = name.to_string();
            self.saved_active_preset = name.to_string();
        }
    }

    /// Whether a preset with this name is defined. Used by the number-key
    /// handlers to distinguish "switch" from "not yet available" (the `[6]`–`[9]`
    /// and `[0]` slots light up automatically as their presets get defined).
    pub fn has_preset(&self, name: &str) -> bool {
        self.config.presets.contains_key(name)
    }

    pub fn focus(&mut self, name: &str) {
        self.focused_panel = Some(name.to_string());
    }

    pub fn clear_focus(&mut self) {
        self.focused_panel = None;
    }

    #[cfg(test)]
    pub fn is_focused(&self, name: &str) -> bool {
        self.focused_panel.as_deref() == Some(name)
    }

    pub fn focused_panel_name(&self) -> Option<&str> {
        self.focused_panel.as_deref()
    }

    /// Whether this panel is actually on screen: named by the active preset
    /// **and** not hidden.
    ///
    /// The hidden check used to be missing, so the answer was really "does the
    /// preset name it". Nothing was wrong today - `footer` is the only panel ever
    /// hidden and nothing asks about it - but `App::draw` gates the demodulator on
    /// `is_panel_visible("fm_demod")`, so the first panel hidden other than the
    /// footer would have kept its worker running behind a panel that is not drawn.
    /// Whether a panel the active layout shows reads the spectrum: the FFT
    /// worker's gate.
    pub fn shows_spectrum_reader(&self) -> bool {
        self.config
            .active_panels()
            .iter()
            .filter(|s| !self.hidden_panels.contains(&s.name))
            .filter_map(|s| self.registry.get(&s.name))
            .any(|p| p.reads_spectrum())
    }

    /// The registry, for tests that draw a panel through it.
    #[cfg(test)]
    pub fn registry(&self) -> &PanelRegistry {
        &self.registry
    }

    /// Whether the layout on screen lists panel `name`, shown or hidden.
    pub fn lists_panel(&self, name: &str) -> bool {
        self.config.active_panels().iter().any(|s| s.name == name)
    }

    pub fn is_panel_visible(&self, name: &str) -> bool {
        !self.hidden_panels.contains(name)
            && self.config.active_panels().iter().any(|s| s.name == name)
    }

    pub fn get_panel_bindings(&self, name: &str) -> &'static [(&'static str, &'static str)] {
        self.registry
            .get(name)
            .map(|p| p.focus_bindings())
            .unwrap_or(&[])
    }

    pub fn draw(&self, f: &mut Frame, state: &crate::ui::View<'_>, theme: &crate::Theme) {
        let focused = self.focused_panel.as_deref();
        let placed = self.place(f.area(), state);
        for (spec, area) in &placed.stacked {
            let is_focused = focused == Some(spec.name.as_str());
            self.registry
                .render_panel(&spec.name, f, *area, state, theme, is_focused);
        }
        // Bond: a centre column of two panels that declare each other as the
        // halves of one instrument renders as that instrument - the upper
        // half drops its bottom border and its own axis, the lower half's top
        // border becomes the shared ruler, and a `├`/`┤` junction overlay
        // ties the seam into the continuous side borders. See `Bonding`.
        if let Some((upper, lower, halves)) = placed.bonded {
            let (up_focus, low_focus) =
                (focused == Some(upper.name()), focused == Some(lower.name()));
            upper.render_bonded(f, halves[0], state, theme, up_focus, Bond::Below);
            lower.render_bonded(f, halves[1], state, theme, low_focus, Bond::Above);
            // The seam's junctions in the lower half's declared tone, the
            // colour its side borders are drawn in when nothing outranks it.
            let seam = if up_focus || low_focus {
                theme.border_focused
            } else {
                lower.chrome(state).tone.color(theme)
            };
            chrome::junction_caps(f, halves[1], seam);
        }
    }

    /// The rect panel `name` is drawn in on a screen of `size`, by the same
    /// placement [`Self::draw`] draws from: `None` when the active layout
    /// does not show it there. For a panel whose state depends on its size,
    /// written before the frame is drawn (the Frames river's capture is as
    /// long as its lanes).
    pub fn area_of(&self, name: &str, size: Rect, state: &crate::ui::View<'_>) -> Option<Rect> {
        let placed = self.place(size, state);
        if let Some((upper, lower, halves)) = placed.bonded {
            if upper.name() == name {
                return Some(halves[0]);
            }
            if lower.name() == name {
                return Some(halves[1]);
            }
        }
        placed
            .stacked
            .iter()
            .find(|(s, _)| s.name == name)
            .map(|(_, r)| *r)
    }

    /// Where every panel of the active layout goes on a screen of `size`.
    fn place(&self, size: Rect, state: &crate::ui::View<'_>) -> Placement<'_> {
        self.place_specs(self.config.active_panels(), size, state)
    }

    /// Where each panel of layout `preset` would go on a screen of `size`,
    /// named as its frame names it: the menu's map of a view, drawn from the
    /// placement the deck itself would use rather than from a picture of it.
    /// Empty for a preset the table does not hold.
    pub fn placement_of(
        &self,
        preset: &str,
        size: Rect,
        state: &crate::ui::View<'_>,
    ) -> Vec<(String, Rect)> {
        let Some(config) = self.config.presets.get(preset) else {
            return Vec::new();
        };
        let name = |panel: &str| {
            let title = self
                .registry
                .get(panel)
                .map(|p| p.chrome(state).title.replace('_', ""))
                .unwrap_or_default();
            if title.is_empty() {
                panel.replace('_', " ")
            } else {
                title
            }
        };
        let placed = self.place_specs(&config.panels, size, state);
        let mut out: Vec<(String, Rect)> = placed
            .stacked
            .iter()
            .map(|(spec, r)| (name(&spec.name), *r))
            .collect();
        if let Some((upper, lower, halves)) = placed.bonded {
            out.push((name(upper.name()), halves[0]));
            out.push((name(lower.name()), halves[1]));
        }
        out
    }

    fn place_specs<'a>(
        &'a self,
        specs: &'a [crate::config::PanelSpec],
        size: Rect,
        state: &crate::ui::View<'_>,
    ) -> Placement<'a> {
        let visible = |name: &str| {
            !self.hidden_panels.contains(name)
                && self.registry.get(name).is_none_or(|p| p.shown_on(size))
        };
        let mut placed = Placement {
            stacked: Vec::new(),
            bonded: None,
        };

        let top_specs: Vec<_> = specs
            .iter()
            .filter(|s| s.position == Position::Top && visible(&s.name))
            .collect();
        let bottom_specs: Vec<_> = specs
            .iter()
            .filter(|s| s.position == Position::Bottom && visible(&s.name))
            .collect();
        let body_specs: Vec<_> = specs
            .iter()
            .filter(|s| {
                matches!(
                    s.position,
                    Position::Left | Position::Right | Position::Body
                ) && visible(&s.name)
            })
            .collect();

        let panel_h = |s: &&crate::config::PanelSpec| -> u16 {
            s.height.unwrap_or_else(|| {
                // Call footer height directly to avoid dyn-dispatch ambiguity
                if s.name == "footer" {
                    return crate::ui::panels::core::footer::compute_footer_height(
                        size.width, state,
                    );
                }
                self.registry
                    .get(&s.name)
                    .map(|p| p.preferred_height(size.width, state))
                    .unwrap_or(3)
            })
        };

        // A top or bottom panel that stands beside the one before it takes no row of
        // its own; one that gives its place up is not drawn at all.
        let beside_of = |specs: &[&crate::config::PanelSpec]| -> Vec<Option<u16>> {
            specs
                .iter()
                .enumerate()
                .map(|(i, s)| {
                    (i > 0)
                        .then(|| self.registry.get(&s.name))
                        .flatten()
                        .and_then(|p| p.beside_width(size.width))
                })
                .collect()
        };
        let (beside, below_beside) = (beside_of(&top_specs), beside_of(&bottom_specs));
        // Compute heights once - reused for both total-height sum and per-panel Rect.
        let top_heights: Vec<u16> = top_specs
            .iter()
            .zip(&beside)
            .map(|(s, b)| if b.is_some() { 0 } else { panel_h(s) })
            .collect();
        let bottom_heights: Vec<u16> = bottom_specs
            .iter()
            .zip(&below_beside)
            .map(|(s, b)| if b.is_some() { 0 } else { panel_h(s) })
            .collect();
        let top_h: u16 = top_heights.iter().sum();
        let bot_h: u16 = bottom_heights.iter().sum();

        let outer = Layout::default()
            .direction(Direction::Vertical)
            .constraints([
                Constraint::Length(top_h),
                Constraint::Min(0),
                Constraint::Length(bot_h),
            ])
            .split(size);

        // Top panels, then bottom panels, each stacked downward. On a screen
        // shorter than their heights together a band is squeezed, and a
        // panel keeps only the rows left of it inside the band and the
        // screen: one drawn past the last row would write outside the
        // frame's buffer. A panel with no row left is not drawn.
        for (band, specs, heights, beside) in [
            (outer[0], &top_specs, &top_heights, &beside),
            (outer[2], &bottom_specs, &bottom_heights, &below_beside),
        ] {
            let mut y = band.y;
            let mut row: Option<(usize, u16)> = None;
            for ((spec, &h), b) in specs.iter().zip(heights.iter()).zip(beside.iter()) {
                if let Some(w) = *b {
                    // Beside the row before: that panel gives up the
                    // columns at its right.
                    let Some((i, row_y)) = row.filter(|_| w > 0) else {
                        continue;
                    };
                    let (_, left) = &mut placed.stacked[i];
                    let w = w.min(left.width);
                    left.width -= w;
                    let area = Rect {
                        x: left.x + left.width,
                        y: row_y,
                        width: w,
                        height: left.height,
                    };
                    if area.height > 0 && area.width > 0 {
                        placed.stacked.push((*spec, area));
                    }
                    continue;
                }
                row = None;
                let area = Rect {
                    x: band.x,
                    y,
                    width: band.width,
                    height: h,
                }
                .intersection(band)
                .intersection(size);
                if area.height > 0 && area.width > 0 {
                    row = Some((placed.stacked.len(), area.y));
                    placed.stacked.push((*spec, area));
                }
                y = y.saturating_add(h);
            }
        }

        // Body - split into left / center / right columns
        if body_specs.is_empty() {
            return placed;
        }
        let left_specs: Vec<_> = body_specs
            .iter()
            .copied()
            .filter(|s| s.position == Position::Left)
            .collect();
        let right_specs: Vec<_> = body_specs
            .iter()
            .copied()
            .filter(|s| s.position == Position::Right)
            .collect();
        let center_specs: Vec<_> = body_specs
            .iter()
            .copied()
            .filter(|s| s.position == Position::Body)
            .collect();

        // Column width is determined by the FIRST panel in each column:
        // its own say where it has one (a card that gives way on a
        // narrow screen), else the preset's share.
        let body = outer[1].width;
        let side = |specs: &[&crate::config::PanelSpec]| {
            let first = specs.first();
            let own = first
                .and_then(|s| self.registry.get(&s.name))
                .and_then(|p| p.column_width(body));
            match own {
                Some(w) => Constraint::Length(w),
                None => Constraint::Percentage(first.and_then(|s| s.width_pct).unwrap_or(0)),
            }
        };
        let (left_c, right_c) = (side(&left_specs), side(&right_specs));
        let given_up = |c: Constraint| c == Constraint::Length(0);

        let columns = Layout::default()
            .direction(Direction::Horizontal)
            .constraints([left_c, Constraint::Min(0), right_c])
            .split(outer[1]);

        if !given_up(left_c) {
            placed
                .stacked
                .extend(column(&left_specs, columns[0], &self.registry));
        }
        // A bonded pair at the foot of the column, under panels that each
        // ask for their own height (the Listen dial over its spectrum): those
        // stack on top, the instrument takes the rest.
        let split = center_specs.len().saturating_sub(2);
        let (lead, pair) = center_specs.split_at(split);
        // Each asked once, of the whole column: asking again of the strip
        // they were given would get a different answer from a panel whose
        // height follows its column's.
        let lead_h: Option<Vec<u16>> = lead
            .iter()
            .map(|s| {
                self.registry
                    .get(&s.name)
                    .and_then(|p| p.column_height(columns[1].height))
            })
            .collect();
        if let (Some((upper, lower)), Some(lead_h)) = (self.bonded_pair(pair), lead_h) {
            let mut constraints: Vec<Constraint> =
                lead_h.iter().map(|&h| Constraint::Length(h)).collect();
            constraints.push(Constraint::Min(0));
            let parts = Layout::default()
                .direction(Direction::Vertical)
                .constraints(constraints)
                .split(columns[1]);
            placed
                .stacked
                .extend(lead.iter().copied().zip(parts.iter().copied()));
            let halves = Layout::default()
                .direction(Direction::Vertical)
                .constraints([Constraint::Min(0), Constraint::Min(0)])
                .split(parts[lead.len()]);
            placed.bonded = Some((upper, lower, [halves[0], halves[1]]));
        } else {
            placed
                .stacked
                .extend(column(&center_specs, columns[1], &self.registry));
        }
        if !given_up(right_c) {
            placed
                .stacked
                .extend(column(&right_specs, columns[2], &self.registry));
        }
        placed
    }
}

/// Where each panel of the active layout goes: every one by its spec, but
/// a bonded centre pair, which draws as one instrument.
struct Placement<'a> {
    stacked: Vec<(&'a crate::config::PanelSpec, Rect)>,
    bonded: Option<(&'a dyn Panel, &'a dyn Panel, [Rect; 2])>,
}

impl LayoutEngine {
    /// The two panels of `centre` when they declare each other as the upper and
    /// lower halves of one instrument, and `None` for any other column.
    fn bonded_pair(
        &self,
        centre: &[&crate::config::PanelSpec],
    ) -> Option<(&dyn Panel, &dyn Panel)> {
        let [upper, lower] = centre else {
            return None;
        };
        let (upper, lower) = (
            self.registry.get(&upper.name)?,
            self.registry.get(&lower.name)?,
        );
        let wants = |p: &dyn Panel, role, partner| p.bonding() == Some(Bonding { role, partner });
        (wants(upper, Bond::Below, lower.name()) && wants(lower, Bond::Above, upper.name()))
            .then_some((upper, lower))
    }
}

/// A column's panels stacked down `area`: a panel that asks for its own
/// height in the column (`Panel::column_height`) gets it, the others share
/// what is left.
fn column<'a>(
    specs: &[&'a crate::config::PanelSpec],
    area: Rect,
    registry: &PanelRegistry,
) -> Vec<(&'a crate::config::PanelSpec, Rect)> {
    if specs.is_empty() {
        return Vec::new();
    }
    let constraints: Vec<Constraint> = specs
        .iter()
        .map(|s| {
            registry
                .get(&s.name)
                .and_then(|p| p.column_height(area.height))
                .map_or(Constraint::Min(0), Constraint::Length)
        })
        .collect();
    let areas = Layout::default()
        .direction(Direction::Vertical)
        .constraints(constraints)
        .split(area);
    specs.iter().copied().zip(areas.iter().copied()).collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::config::{PanelSpec, PresetConfig};
    use crate::state::SdrMetrics;
    use crate::ui::panel::Panel;
    use std::collections::HashMap;

    /// A panel that exists only to be registered, so the engine's bookkeeping can
    /// be exercised without a frame, a theme or a metrics snapshot.
    struct Stub(&'static str, &'static [(&'static str, &'static str)]);
    impl Panel for Stub {
        fn name(&self) -> &'static str {
            self.0
        }
        fn min_size(&self) -> (u16, u16) {
            (1, 1)
        }
        fn focus_bindings(&self) -> &'static [(&'static str, &'static str)] {
            self.1
        }
        fn render(
            &self,
            _: &mut Frame,
            _: Rect,
            _: &crate::ui::View<'_>,
            _: &crate::Theme,
            _: bool,
        ) {
        }
    }

    fn spec(name: &str) -> PanelSpec {
        PanelSpec {
            name: name.into(),
            position: Position::Body,
            height: None,
            width_pct: None,
        }
    }

    /// Two presets, `alpha` and `beta`, so ordering questions have an answer that
    /// does not depend on which built-ins happen to exist.
    fn engine() -> LayoutEngine {
        let mut presets = HashMap::new();
        presets.insert(
            "alpha".to_string(),
            PresetConfig {
                panels: vec![spec("one"), spec("two")],
                ..Default::default()
            },
        );
        presets.insert(
            "beta".to_string(),
            PresetConfig {
                panels: vec![spec("two")],
                ..Default::default()
            },
        );
        let mut cfg = LayoutConfig {
            active_preset: "alpha".into(),
            presets,
        };
        cfg.active_preset = "alpha".into();

        let mut registry = PanelRegistry::new();
        registry.register(Stub("one", &[("A", "do a thing")]));
        registry.register(Stub("two", &[]));
        LayoutEngine::new(cfg, registry)
    }

    /// A stand-in that writes, into whatever it is given, whether it was drawn
    /// as a bonded half or on its own, and declares whatever bonding it is told.
    struct Half(&'static str, Option<crate::ui::panel::Bonding>);
    impl Panel for Half {
        fn name(&self) -> &'static str {
            self.0
        }
        fn min_size(&self) -> (u16, u16) {
            (1, 1)
        }
        fn bonding(&self) -> Option<crate::ui::panel::Bonding> {
            self.1
        }
        fn render(
            &self,
            f: &mut Frame,
            area: Rect,
            _: &crate::ui::View<'_>,
            _: &crate::Theme,
            _: bool,
        ) {
            let text = format!("{}:plain", self.0);
            f.render_widget(ratatui::widgets::Paragraph::new(text), area);
        }
        fn render_bonded(
            &self,
            f: &mut Frame,
            area: Rect,
            _: &crate::ui::View<'_>,
            _: &crate::Theme,
            _: bool,
            bond: Bond,
        ) {
            // Indented: the engine draws the seam's junction over the first
            // and last cell of the lower half's top row.
            let text = format!(" {}:bonded:{bond:?}", self.0);
            f.render_widget(ratatui::widgets::Paragraph::new(text), area);
        }
    }

    /// A panel with a height of its own in a column, which says where it
    /// was drawn.
    struct Sized(&'static str);
    impl Panel for Sized {
        fn name(&self) -> &'static str {
            self.0
        }
        fn min_size(&self) -> (u16, u16) {
            (1, 1)
        }
        /// A sixth of its column: asked again of its own strip, it would
        /// say less.
        fn column_height(&self, column: u16) -> Option<u16> {
            Some((column / 6).max(1))
        }
        fn render(
            &self,
            f: &mut Frame,
            area: Rect,
            _: &crate::ui::View<'_>,
            _: &crate::Theme,
            _: bool,
        ) {
            let text = format!("{}:plain:{}", self.0, area.height);
            f.render_widget(ratatui::widgets::Paragraph::new(text), area);
        }
    }

    fn draw_preset(preset: &str) -> String {
        use crate::ui::panel::Bonding;
        let below = |partner| {
            Some(Bonding {
                role: Bond::Below,
                partner,
            })
        };
        let above = |partner| {
            Some(Bonding {
                role: Bond::Above,
                partner,
            })
        };
        let mut presets = HashMap::new();
        for (name, panels) in [
            ("pair", vec![spec("top"), spec("bottom")]),
            ("one_sided", vec![spec("top"), spec("silent")]),
            ("wrong_partner", vec![spec("top"), spec("stranger")]),
            (
                "sized_lead",
                vec![spec("lead"), spec("top"), spec("bottom")],
            ),
            (
                "unsized_lead",
                vec![spec("silent"), spec("top"), spec("bottom")],
            ),
        ] {
            presets.insert(
                name.to_string(),
                PresetConfig {
                    panels,
                    ..Default::default()
                },
            );
        }
        let cfg = LayoutConfig {
            active_preset: preset.into(),
            presets,
        };
        let mut registry = PanelRegistry::new();
        registry.register(Half("top", below("bottom")));
        registry.register(Half("bottom", above("top")));
        registry.register(Half("silent", None));
        registry.register(Half("stranger", above("someone_else")));
        registry.register(Sized("lead"));
        let engine = LayoutEngine::new(cfg, registry);
        let backend = ratatui::backend::TestBackend::new(60, 20);
        let mut term = ratatui::Terminal::new(backend).unwrap();
        term.draw(|f| {
            engine.draw(
                f,
                &crate::ui::View::of(&SdrMetrics::fixture()),
                &crate::Theme::sdr(),
            )
        })
        .unwrap();
        let buf = term.backend().buffer();
        (0..20)
            .map(|y| (0..60).map(|x| buf[(x, y)].symbol()).collect::<String>())
            .collect::<Vec<_>>()
            .join("\n")
    }

    /// **Bonding is declared by both halves and nothing else.** Two panels
    /// that name each other bond, whatever they are called; a panel stacked
    /// on one that says nothing, or on one that names a different partner,
    /// stands alone. The spectrum and waterfall pair bonds by this rule too,
    /// with no name of theirs anywhere in the engine.
    #[test]
    fn two_panels_bond_only_when_each_declares_the_other() {
        let pair = draw_preset("pair");
        assert!(pair.contains("top:bonded:Below"), "{pair}");
        assert!(pair.contains("bottom:bonded:Above"), "{pair}");

        let one_sided = draw_preset("one_sided");
        assert!(one_sided.contains("top:plain"), "{one_sided}");
        assert!(one_sided.contains("silent:plain"), "{one_sided}");

        // Under a panel with a height of its own (the Listen dial over its
        // spectrum), the pair still bonds and the panel keeps its height;
        // under one that shares the column, the three stack.
        let lead = draw_preset("sized_lead");
        // 60x20: the body column is 20 rows, a sixth of it 3.
        assert!(lead.contains("lead:plain:3"), "{lead}");
        assert!(lead.contains("top:bonded:Below"), "{lead}");
        assert!(lead.contains("bottom:bonded:Above"), "{lead}");
        let shared = draw_preset("unsized_lead");
        assert!(shared.contains("top:plain"), "{shared}");

        let wrong = draw_preset("wrong_partner");
        assert!(wrong.contains("top:plain"), "{wrong}");
        assert!(wrong.contains("stranger:plain"), "{wrong}");

        let engine_src = include_str!("engine.rs");
        let code = &engine_src[..engine_src.find("#[cfg(test)]").unwrap()];
        for name in ["\"spectrum\"", "\"waterfall\""] {
            assert!(!code.contains(name), "the engine names {name} again");
        }
    }

    /// A preset name that resolves to nothing must not become the active layout.
    ///
    /// `active_panels()` returns an empty slice for an unknown name, so accepting
    /// one would draw a blank screen with no error anywhere - the failure mode is
    /// silence, which is why the guard is checked rather than trusted.
    #[test]
    fn set_preset_refuses_a_name_that_is_not_defined() {
        let mut e = engine();
        e.set_preset("beta");
        assert_eq!(e.active_preset(), "beta");
        e.set_preset("nope");
        assert_eq!(
            e.active_preset(),
            "beta",
            "unknown name must not take effect"
        );
        assert!(!e.has_preset("nope"));
        assert!(e.has_preset("alpha"));
    }

    /// `[P]` walks every preset and comes back round.
    ///
    /// The order is the sorted name order, not the HashMap's, which is the only
    /// thing that makes the cycle stable between launches.
    /// A preset inserted after the engine was built is in the config but not in
    /// the menu, and `[P]` therefore does not reach it.
    ///
    /// This pins the limitation the `menu` field documents rather than papering
    /// over it. The real merge happens before construction (`App::build_ui` folds
    /// the built-ins, the preset directory and `config.toml` together first), so
    /// nothing outside these tests inserts here. It replaces a test that asserted
    /// such a preset *did* join the cycle, which was true while `[P]` walked the
    /// whole config alphabetically and stopped being true when it started walking
    /// the current section.
    #[test]
    fn a_preset_added_after_construction_is_not_in_the_menu() {
        let mut e = engine();
        e.config.presets.insert(
            "aardvark".to_string(),
            PresetConfig {
                panels: vec![spec("one")],
                section: Some("lab".into()),
                slot: Some(9),
                ..Default::default()
            },
        );
        assert_eq!(e.preset_names().len(), 3, "the config has it");
        assert!(e.menu().locate("aardvark").is_none(), "the menu does not");
    }

    #[test]
    fn focus_is_a_round_trip() {
        let mut e = engine();
        assert_eq!(e.focused_panel_name(), None);
        e.focus("one");
        assert!(e.is_focused("one"));
        assert!(!e.is_focused("two"));
        assert_eq!(e.focused_panel_name(), Some("one"));
        e.clear_focus();
        assert_eq!(e.focused_panel_name(), None);
        assert!(!e.is_focused("one"));
    }

    /// Visible means *on screen*: named by the active preset and not hidden.
    ///
    /// `App::draw` gates the demodulator worker on this, so a panel that is hidden
    /// but still reported visible would leave a worker running for a panel nobody
    /// can see.
    #[test]
    fn a_hidden_panel_is_not_visible() {
        let mut e = engine();
        assert!(e.is_panel_visible("one"));
        e.set_panel_hidden("one", true);
        assert!(!e.is_panel_visible("one"));
        e.set_panel_hidden("one", false);
        assert!(e.is_panel_visible("one"));
    }

    /// Not in the active preset is also not visible, hidden flag or no.
    #[test]
    fn a_panel_the_preset_does_not_name_is_not_visible() {
        let mut e = engine();
        e.set_preset("beta"); // names only "two"
        assert!(!e.is_panel_visible("one"));
        assert!(e.is_panel_visible("two"));
    }

    /// The footer renders whatever `focus_bindings()` returns, so an unknown name
    /// has to give back an empty slice rather than panic: the name comes from the
    /// focus state, which outlives a preset switch.
    #[test]
    fn bindings_for_an_unregistered_panel_are_empty() {
        let e = engine();
        assert_eq!(e.get_panel_bindings("one").len(), 1);
        assert!(e.get_panel_bindings("ghost").is_empty());
    }

    // ── Scope ────────────────────────────────────────────────────────────────
    //
    // These run on the real built-in presets rather than the stub engine above,
    // because the thing under test is precisely how those presets are filed.

    fn real_engine(active: &str) -> LayoutEngine {
        let mut cfg = LayoutConfig::default_config();
        cfg.active_preset = active.to_string();
        LayoutEngine::new(cfg, PanelRegistry::new())
    }

    /// The scope is the section of whatever preset is active. Nothing stores it,
    /// so it cannot disagree with what is on screen.
    #[test]
    fn the_scope_follows_the_active_preset() {
        let mut e = real_engine("lab_timing");
        assert_eq!(e.scope().map(|s| s.id.as_str()), Some("lab"));
        e.set_preset("spectrum");
        assert_eq!(e.scope().map(|s| s.id.as_str()), Some("command_rail"));
        e.set_preset("micro_gain");
        assert_eq!(e.scope().map(|s| s.id.as_str()), Some("micro"));
    }

    /// A number key means "the nth view of the section I am in", so the same
    /// digit resolves to a different preset in a different scope. This is the
    /// whole feature in one assertion.
    #[test]
    fn the_same_digit_means_different_things_in_different_scopes() {
        let mut e = real_engine("lab_iq");
        assert_eq!(e.preset_in_scope(2), Some("lab_rf"));
        e.set_preset("command_rail");
        assert_eq!(e.preset_in_scope(2), Some("spectrum"));
        e.set_preset("micro_main");
        assert_eq!(e.preset_in_scope(2), Some("micro_signal"));
    }

    /// The Sweep section has two entries, so 3 to 9 name nothing there. A key
    /// that names nothing must be silent rather than wrap: a digit that quietly
    /// means "the last one" is a digit you cannot trust.
    #[test]
    fn a_digit_past_the_end_of_a_section_names_nothing() {
        let e = real_engine("lab_sweep");
        assert_eq!(e.preset_in_scope(1), Some("lab_sweep"));
        assert_eq!(e.preset_in_scope(2), Some("micro_sweep"));
        assert_eq!(e.preset_in_scope(3), None);
        assert_eq!(e.preset_in_scope(9), None);
    }

    /// `[P]` stops crossing section boundaries: it walks the current section and
    /// wraps at its end.
    #[test]
    fn cycle_in_scope_wraps_inside_the_section() {
        let mut e = real_engine("lab_timing");
        assert_eq!(e.next_in_scope().as_deref(), Some("lab_signal"));
        e.set_preset("lab_signal");
        assert_eq!(e.next_in_scope().as_deref(), Some("lab_iq"), "wraps");
    }

    /// Walking a section returns to where it started, having visited every
    /// entry. A cycle that skipped one would leave a layout unreachable by `[P]`.
    #[test]
    fn cycling_a_section_visits_every_entry_once() {
        let mut e = real_engine("command_rail");
        let mut seen = vec![e.active_preset().to_string()];
        for _ in 0..4 {
            let next = e.next_in_scope().expect("a next");
            e.set_preset(&next);
            seen.push(next);
        }
        assert_eq!(
            seen,
            [
                "command_rail",
                "spectrum",
                "waterfall",
                "spectrum_waterfall",
                "main",
            ]
        );
        assert_eq!(e.next_in_scope().as_deref(), Some("command_rail"), "wraps");
    }

    /// Observer mode is hidden from the menu, so it has no scope. Asking must
    /// give `None`, never a panic: `App::new` falls back to this preset whenever
    /// the device is busy, so it is a real path rather than a hypothetical.
    #[test]
    fn a_hidden_preset_has_no_scope() {
        let e = real_engine("observer");
        assert!(e.scope().is_none());
        assert_eq!(e.preset_in_scope(1), None);
        assert_eq!(e.next_in_scope(), None);
    }

    /// And so does a preset name that is not in the config at all, which is what
    /// a config naming a layout the user has since deleted looks like.
    #[test]
    fn an_unknown_preset_has_no_scope() {
        let e = real_engine("deleted_by_a_user");
        assert!(e.scope().is_none());
        assert_eq!(e.preset_in_scope(1), None);
        assert_eq!(e.next_in_scope(), None);
    }

    /// The menu's map of a view is the deck's own placement of that view,
    /// whichever view is active, named as the frames name the panels.
    #[test]
    fn a_views_placement_is_the_decks_own() {
        let (mut engine, _) =
            crate::app::App::build_ui("command_rail", &HashMap::new(), None, true);
        let m = SdrMetrics::fixture();
        let size = Rect::new(0, 0, 191, 41);
        let placed = engine.placement_of("lab_iq", size, &crate::ui::View::of(&m));
        assert!(placed.len() >= 5, "{placed:?}");
        assert!(placed.iter().all(|(_, r)| r.intersection(size) == *r));
        assert!(
            placed.iter().any(|(n, _)| n.contains("Constellation")),
            "{placed:?}"
        );
        engine.set_preset("lab_iq");
        let constellation = engine
            .area_of("iq_constellation", size, &crate::ui::View::of(&m))
            .unwrap();
        assert!(placed.iter().any(|(_, r)| *r == constellation));
        assert!(engine
            .placement_of("no_such_view", size, &crate::ui::View::of(&m))
            .is_empty());
    }

    /// The built-ins file themselves cleanly, so a default install logs nothing
    /// at startup. A warning here would mean two built-in presets fight over a
    /// number key.
    #[test]
    fn the_builtin_presets_produce_no_warnings() {
        let e = real_engine("command_rail");
        assert!(e.menu_warnings().is_empty(), "{:?}", e.menu_warnings());
    }

    /// The startup menu opens on the layout the config restored, which is what
    /// makes `Enter` resume without a key of its own.
    ///
    /// `(1, 2)` is the Lab section, third entry: the sections run command_rail,
    /// lab, sweep, micro, and Lab runs IQ, RF, Timing, Signal.
    #[test]
    fn the_startup_cursor_lands_on_the_restored_preset() {
        let e = real_engine("lab_timing");
        assert_eq!(e.menu().locate(e.active_preset()), Some((1, 2)));
    }

    /// A config naming a layout the menu hides, or one that no longer exists,
    /// must still open the menu rather than panic. `App::new` falls back to
    /// `observer` whenever the device is busy, so this is a real path.
    #[test]
    fn a_hidden_or_unknown_preset_starts_the_cursor_at_the_top() {
        for name in ["observer", "deleted_by_a_user"] {
            let e = real_engine(name);
            assert_eq!(e.menu().locate(e.active_preset()), None, "{name}");
        }
    }

    /// A top panel that says how wide it stands beside the top panel before
    /// it shares that panel's row, at the right; one that gives its width up
    /// is not drawn and costs the stack no row.
    #[test]
    fn a_top_panel_can_stand_beside_the_one_before() {
        struct Beside(u16);
        impl Panel for Beside {
            fn name(&self) -> &'static str {
                "beside"
            }
            fn min_size(&self) -> (u16, u16) {
                (1, 1)
            }
            fn beside_width(&self, _screen: u16) -> Option<u16> {
                Some(self.0)
            }
            fn render(
                &self,
                _: &mut Frame,
                _: Rect,
                _: &crate::ui::View<'_>,
                _: &crate::Theme,
                _: bool,
            ) {
            }
        }
        let top = |name: &str, height| PanelSpec {
            name: name.into(),
            position: Position::Top,
            height,
            width_pct: None,
        };
        let placed = |w: u16| {
            let mut presets = HashMap::new();
            presets.insert(
                "p".to_string(),
                PresetConfig {
                    panels: vec![
                        top("one", Some(9)),
                        top("beside", None),
                        top("two", Some(4)),
                    ],
                    ..Default::default()
                },
            );
            let mut registry = PanelRegistry::new();
            registry.register(Stub("one", &[]));
            registry.register(Stub("two", &[]));
            registry.register(Beside(w));
            let engine = LayoutEngine::new(
                LayoutConfig {
                    active_preset: "p".into(),
                    presets,
                },
                registry,
            );
            let m = SdrMetrics::fixture();
            let size = Rect::new(0, 0, 100, 30);
            let at = |n: &str| engine.area_of(n, size, &crate::ui::View::of(&m));
            (at("one"), at("beside"), at("two"))
        };
        let (one, beside, two) = placed(40);
        assert_eq!(one, Some(Rect::new(0, 0, 60, 9)));
        assert_eq!(beside, Some(Rect::new(60, 0, 40, 9)));
        assert_eq!(two, Some(Rect::new(0, 9, 100, 4)));
        let (one, beside, two) = placed(0);
        assert_eq!(one, Some(Rect::new(0, 0, 100, 9)));
        assert_eq!(beside, None);
        assert_eq!(two, Some(Rect::new(0, 9, 100, 4)));
    }
    /// A panel that is not shown on a screen of the size is laid out as if
    /// the preset did not list it: the column it would have led goes to the
    /// body.
    #[test]
    fn a_panel_not_shown_on_a_small_screen_gives_its_column_up() {
        struct Wide;
        impl Panel for Wide {
            fn name(&self) -> &'static str {
                "wide"
            }
            fn min_size(&self) -> (u16, u16) {
                (1, 1)
            }
            fn shown_on(&self, screen: Rect) -> bool {
                screen.width >= 120
            }
            fn column_width(&self, _body: u16) -> Option<u16> {
                Some(30)
            }
            fn render(
                &self,
                _: &mut Frame,
                _: Rect,
                _: &crate::ui::View<'_>,
                _: &crate::Theme,
                _: bool,
            ) {
            }
        }
        let spec = |name: &str, position| PanelSpec {
            name: name.into(),
            position,
            height: None,
            width_pct: None,
        };
        let mut presets = HashMap::new();
        presets.insert(
            "p".to_string(),
            PresetConfig {
                panels: vec![spec("body", Position::Body), spec("wide", Position::Right)],
                ..Default::default()
            },
        );
        let mut registry = PanelRegistry::new();
        registry.register(Stub("body", &[]));
        registry.register(Wide);
        let engine = LayoutEngine::new(
            LayoutConfig {
                active_preset: "p".into(),
                presets,
            },
            registry,
        );
        let m = SdrMetrics::fixture();
        let at =
            |n: &str, w: u16| engine.area_of(n, Rect::new(0, 0, w, 30), &crate::ui::View::of(&m));
        assert_eq!(at("wide", 150), Some(Rect::new(120, 0, 30, 30)));
        assert_eq!(at("body", 150), Some(Rect::new(0, 0, 120, 30)));
        assert_eq!(at("wide", 100), None);
        assert_eq!(at("body", 100), Some(Rect::new(0, 0, 100, 30)));
    }
}
