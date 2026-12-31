// SPDX-License-Identifier: GPL-3.0-or-later
// Copyright (C) 2026 MusiThang <viktor.laszlo92@protonmail.com>

use crate::state::SdrMetrics;
use ratatui::{layout::Rect, Frame};

/// How a panel is fused to a vertically-adjacent neighbour. When the spectrum
/// sits directly above the waterfall they render as one bonded instrument with a
/// single shared frequency ruler: the spectrum drops its bottom border + its own
/// frequency axis (`Below`), and the waterfall's top border becomes that shared
/// ruler (`Above`). `None` is the normal, standalone framing.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Bond {
    None,
    Below,
    Above,
}

/// A panel's half of a bonded instrument: which half it draws as, and which
/// panel is the other half.
///
/// **Declared by both halves, never inferred from names.** The engine bonds a
/// centre column of exactly two panels when the upper one declares
/// `Bond::Below` with the lower as its partner and the lower declares
/// `Bond::Above` with the upper as its partner. Either declaration alone is not
/// enough: a panel that can be the top of one instrument must not bond with
/// whatever happens to be stacked under it. Spectrum over waterfall was the only
/// pair, and the engine used to check for their two names; the NET survey's
/// occupancy over coexistence is the second.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub struct Bonding {
    pub role: Bond,
    pub partner: &'static str,
}

pub use crate::engine::testimony::{FeedSpan, Staleness};

/// A live-state tag the engine appends to a panel's title after the name.
///
/// Semantic rather than textual on purpose: the panel says *what is true*, the
/// engine decides how it is spelled and coloured, so tags stay consistent across
/// the deck and no panel file names a colour.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Tag {
    /// `[FRZ]` - the readings are a held snapshot, not live.
    Frozen,
    /// `[HOLD]` - the trace is frozen against a captured frame.
    Hold,
    /// `[PAUSED]` - the panel has stopped taking new data because the user said
    /// so.
    ///
    /// Carries two consequences beyond its own spelling, both in
    /// [`chrome::frame`](crate::ui::chrome::frame), and both because a paused
    /// panel is *not advancing* exactly as a stale one is not:
    ///
    /// 1. It cools the frame the way staleness does.
    /// 2. It **suppresses `[STALE]`**. A paused panel is not stale, it is held -
    ///    and printing both would be two answers to one question. The plate says
    ///    which of the two it is; the border only says that it is one of them.
    Paused,
    /// `[×N]` - frames averaged into each history row. Absent at 1.
    Stride(usize),
    /// `[FILTERED]` - a list narrowed to one thing the user picked; the rows
    /// say which, and the tag says the list is not everything.
    Filtered,
    /// `[MASKED]` - text on this panel is shown as its kind and length, not
    /// as what it says: a presentation the user chose, said on every panel
    /// it changes.
    Masked,
    /// `[CONNECT]` - a list narrowed to one kind of row, named. A tag of its
    /// own rather than [`Tag::Filtered`], because the two narrow together and
    /// one tag for both would hide which is on.
    Kind(&'static str),
    /// `[LE CODED]` - what a list's receiver listens for, where no one PHY
    /// says it (LE Coded's packets come at either of two schemes).
    Listening(&'static str),
    /// `[+N NEW]` - arrivals a paused list is not showing, so its pause says
    /// what it is costing.
    Behind(u64),
    /// `[LE 1M]` / `[LE 2M]` - the PHY the BLE decoder is listening for, so
    /// every row is read against it.
    Phy(crate::signal::ble::Phy),
    /// `[↑N]` - how far back through the history the view is scrolled. Absent at 0.
    Scroll(usize),
    /// `[20 s ◂ now]` / `[2.0 s ◂ -8.0 s]` - the stretch of time a plot
    /// shows and where it ends, in milliseconds: a zoomed or scrubbed plot
    /// says which piece of the past it is, so a gap in it is not read as a
    /// quiet now.
    TimeWindow { span_ms: u64, back_ms: u64 },
    /// `[SURVEY]` - the numbers on this panel were gathered by sampling the
    /// band, not by watching all of it.
    ///
    /// **A duty-cycle-sampled census and a complete capture are different
    /// claims**, and presenting one as the other is what rule 4 exists to
    /// prevent. The mode is part of the reading rather than a setting, so every
    /// panel in the section that carries a number carries this too, and a
    /// structural test says so.
    Survey,
    /// `[LOCK]` - parked on one channel: complete inside it, blind outside it.
    Lock,
    /// `[MUTED]` - the sound is muted: what is drawn is still what is heard
    /// on the channel, only the speakers are quiet.
    Muted,
    /// `[NR]` - the noise reduction is on: what is heard is the voice with
    /// the noise under it brought down, not the channel as it came.
    Denoised,
    /// `[NO SINK]` - nothing takes the sound: no speakers, no client.
    NoSink,
    /// `[↓PKTS]` - what orders a table, and which way.
    ///
    /// The sort key is shown in the chrome so the panel says how it is ordered
    /// rather than the user having to remember. A table whose order is only
    /// visible in a marker halfway across the header is one people read wrong
    /// from the other side of the room.
    Sorted(&'static str, bool),
    /// `[FEED LOSS]` - the sample feed dropped blocks inside the span this
    /// panel's numbers cover, so its counts are lower bounds.
    ///
    /// **Never pushed by a panel.** A panel declares its [`FeedSpan`] and the
    /// engine adds this tag when the last loss falls inside it, the way it adds
    /// `[STALE]`: a caveat a panel had to remember to print is one the next
    /// panel would forget.
    FeedLoss,
    /// `[RELATIVE]`, `[TRACEABLE]`, `[REFERENCED]` or `[RELATIVE: REF
    /// EXPIRED]` - what the frequency offsets on this panel are worth, from
    /// the reference the RF bench establishes (`state::RadioState::
    /// offset_basis`). The same words its FREQUENCY REFERENCE card uses, so
    /// one reference reads one way wherever it is shown (rule 5).
    ///
    /// **Never pushed by a panel**, for [`Tag::FeedLoss`]'s reason: a panel
    /// declares that it shows offsets ([`PanelChrome::shows_offsets`]) and
    /// the engine says what they are worth.
    Offsets(crate::state::OffsetBasis),
    /// `[OUI]` - how addresses on this panel are shown, when it is not the
    /// full address (`state::AddressDisplay`). Engine-owned like
    /// [`Tag::Offsets`]: the panel declares that it prints addresses
    /// ([`PanelChrome::shows_addresses`]), and a switch that changes every
    /// panel at once is said on every panel at once.
    Addresses(crate::state::AddressDisplay),
}

/// The chrome tag every NET panel carries for the mode its numbers were
/// gathered in.
///
/// A panel says *which claim its numbers are*, and the engine spells and
/// colours it, which is the rule for every tag. The mode is part of the
/// reading, so this is not optional for a panel there, and
/// `every_net_panel_says_how_its_numbers_were_gathered` is what makes that
/// true rather than customary. The mode is the engine's; this spelling of it
/// is the screen's.
impl From<crate::state::NetMode> for Tag {
    fn from(mode: crate::state::NetMode) -> Self {
        match mode {
            crate::state::NetMode::Survey => Tag::Survey,
            crate::state::NetMode::Lock => Tag::Lock,
        }
    }
}

/// The *shape* of a panel's frame. Its colour is [`FrameTone`]; the two are
/// separate because the same shape appears in several palettes and pairing them
/// into one enum multiplied out into special cases.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum FrameStyle {
    /// Rounded single border with a `␣Name␣` nameplate: the instrument box every
    /// lab and micro panel sits in.
    Instrument,
    /// Square border with reinforced `┏┓┗┛` corners and a `╴NAME╶` tick-tab
    /// nameplate: the schematic-deck cockpit chrome that surrounds the
    /// instruments.
    Deck,
    /// No frame at all. The panel gets the whole rect and draws edge to edge:
    /// the lab banner and marker bars, which are single lines of readout.
    Borderless,
    /// The panel draws its own frame and receives the outer `Rect` untouched.
    ///
    /// No registered panel declares this any more: since R4h every one of them
    /// says what it is and the engine frames it. It survives as the trait
    /// default, so a panel that forgets `chrome()` renders instead of crashing.
    ///
    /// Nothing checks for that any more. The lint that used to name a panel
    /// falling back here is gone, and no test replaced it, so this is a
    /// convention now rather than a rule.
    ///
    /// The spectrum and the waterfall still have a self-drawn path, but the
    /// layout engine calls it directly rather than through the registry, and only
    /// when the two are **bonded**: there the spectrum drops its bottom edge and
    /// the waterfall's top border *becomes* the shared frequency ruler, which is
    /// content no generic frame can draw. Even then the plate and the border
    /// colour come from the panel's own [`PanelChrome`]; only the border *set* is
    /// its own.
    SelfFramed,
}

/// Which palette slot a frame is drawn in when it is not focused or stale.
///
/// Semantic slots rather than colours, so a panel says what its border means and
/// the engine decides how that looks in each of the six themes.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum FrameTone {
    /// The ordinary instrument border.
    Default,
    /// Lit: the primary instruments, which lead the eye on every preset. The
    /// spectrum and the waterfall, and nothing else - an accent every panel wore
    /// would be no accent at all.
    Accent,
    /// Receded: supporting chrome that should not compete with the instruments.
    Dim,
    /// Lit as though focused, for a panel that is carrying the user's attention
    /// without being focusable itself (the footer during an input prompt).
    Focused,
    /// Something needs an answer: the footer while a value is being typed.
    Warn,
    /// Observer mode, where the radio belongs to another process.
    Observer,
    /// A warning received and still in force.
    Alarm,
}

impl FrameTone {
    pub fn color(self, theme: &crate::Theme) -> ratatui::style::Color {
        match self {
            FrameTone::Default => theme.border_default,
            FrameTone::Accent => theme.border_accent,
            FrameTone::Dim => theme.border_dim,
            FrameTone::Focused => theme.border_focused,
            FrameTone::Warn => theme.status_warn,
            FrameTone::Alarm => theme.status_crit,
            FrameTone::Observer => theme.observer,
        }
    }
}

/// Everything the engine needs to frame a panel. A panel describes itself; it
/// never draws its own border, title or `[STALE]` tag.
///
/// Build one with [`PanelChrome::new`] and the chaining setters:
///
/// ```ignore
/// PanelChrome::new("RF _Diagnostics")
///     .stale_when(Staleness::NotStreaming)
///     .tag_if(state.lab.rf_freeze.is_some(), Tag::Frozen)
/// ```
#[derive(Clone, Debug)]
pub struct PanelChrome {
    /// Display name. A single `_` marks the focus-key letter for the inline
    /// highlight (`"Sig_nal Metrics"` draws `Sig` `n` `al Metrics` with the `n`
    /// lit). Leave the marker out and the engine appends the key in brackets
    /// instead (`"Signal Characterization"` with key `x` draws
    /// `Signal Characterization [X]`), which is the form for keys that are not a
    /// letter of the name. Empty means an untitled box.
    pub title: &'static str,
    /// What makes this panel's readings go stale.
    pub staleness: Staleness,
    /// Border shape.
    pub frame: FrameStyle,
    /// Border palette slot when the frame is neither focused nor stale.
    pub tone: FrameTone,
    /// Live-state tags, drawn after the name in declaration order.
    pub tags: Vec<Tag>,
    /// Trailing detail drawn after the name and tags in the plain label colour,
    /// e.g. the sweep panel's band and dwell. Appended **verbatim**, so a panel
    /// that wants a separating space writes one.
    pub suffix: Option<String>,
    /// How far back into the sample feed this panel's numbers reach, when they
    /// come from it at all. `None` for anything the feed does not count.
    pub feed: Option<FeedSpan>,
    /// Whether this panel shows a transmitter's frequency offset, which
    /// earns it the engine's [`Tag::Offsets`].
    pub offsets: bool,
    /// Whether this panel prints device addresses, which earns it the
    /// engine's [`Tag::Addresses`] whenever they are not shown in full.
    pub addresses: bool,
    /// Whether this panel prints classic LAPs, which only the masked mode
    /// changes (`NetState::show_lap`), so it earns [`Tag::Addresses`] then
    /// and only then: in `oui` a LAP is shown as it is, and a tag saying
    /// otherwise would be wrong.
    pub laps: bool,
}

impl PanelChrome {
    /// A titled instrument box that never goes stale. Add the rest by chaining.
    pub fn new(title: &'static str) -> Self {
        Self {
            title,
            staleness: Staleness::Never,
            frame: FrameStyle::Instrument,
            tone: FrameTone::Default,
            tags: Vec::new(),
            suffix: None,
            feed: None,
            offsets: false,
            addresses: false,
            laps: false,
        }
    }

    /// A `╴NAME╶` deck frame in the dim palette: the cockpit chrome around the
    /// instruments. The one-call shorthand, since every deck panel wants both.
    pub fn deck(title: &'static str) -> Self {
        Self::new(title)
            .frame(FrameStyle::Deck)
            .tone(FrameTone::Dim)
    }

    /// An instrument box with no nameplate, for panels that head their own
    /// content (the micro field views, the sweep strip).
    pub fn untitled() -> Self {
        Self::new("")
    }

    /// "This panel frames itself" - the trait default, and the escape hatch for
    /// the chrome that is not a plain box.
    pub fn self_framed() -> Self {
        Self {
            frame: FrameStyle::SelfFramed,
            ..Self::new("")
        }
    }

    pub fn stale_when(mut self, staleness: Staleness) -> Self {
        self.staleness = staleness;
        self
    }

    pub fn frame(mut self, frame: FrameStyle) -> Self {
        self.frame = frame;
        self
    }

    pub fn tone(mut self, tone: FrameTone) -> Self {
        self.tone = tone;
        self
    }

    /// Append a tag when `cond` holds. The conditional form is the common one,
    /// since tags exist to report live state.
    pub fn tag_if(mut self, cond: bool, tag: Tag) -> Self {
        if cond {
            self.tags.push(tag);
        }
        self
    }

    pub fn suffix(mut self, suffix: impl Into<String>) -> Self {
        self.suffix = Some(suffix.into());
        self
    }

    /// Declare that this panel's numbers are counted from the sample feed over
    /// `span`. The engine decides from that whether to add [`Tag::FeedLoss`].
    pub fn counts_from_feed(mut self, span: FeedSpan) -> Self {
        self.feed = Some(span);
        self
    }

    /// Declare that this panel shows a transmitter's frequency offset, so the
    /// engine tags it with what that offset is worth ([`Tag::Offsets`]).
    pub fn shows_offsets(mut self) -> Self {
        self.offsets = true;
        self
    }

    /// Declare that this panel prints classic LAPs, so the engine can say
    /// when they are masked ([`Tag::Addresses`]).
    pub fn shows_laps(mut self) -> Self {
        self.laps = true;
        self
    }

    /// Declare that this panel prints device addresses, so the engine can say
    /// when they are not shown in full ([`Tag::Addresses`]).
    pub fn shows_addresses(mut self) -> Self {
        self.addresses = true;
        self
    }

    /// What the engine says about this panel's readings, from the grounds the
    /// panel declared: the one verdict the frame and every other client read.
    pub fn testimony(&self, state: &SdrMetrics) -> crate::engine::testimony::Testimony {
        crate::engine::testimony::Testimony::resolve(state, self.staleness, self.feed, None)
    }

    /// Add the tags the engine owns - the ones a panel declares the grounds for
    /// but never pushes itself. Called once, where the frame is drawn.
    pub fn with_engine_tags(mut self, state: &SdrMetrics) -> Self {
        if self.testimony(state).feed_loss {
            self.tags.push(Tag::FeedLoss);
        }
        if self.offsets {
            let basis = state.radio.offset_basis(std::time::Instant::now());
            self.tags.push(Tag::Offsets(basis));
        }
        let display = state.net.address_display;
        let masked = display == crate::state::AddressDisplay::Masked;
        if (self.addresses && display != crate::state::AddressDisplay::Full)
            || (self.laps && masked)
        {
            self.tags.push(Tag::Addresses(display));
        }
        self
    }
}

/// What a cell of a panel means to the mouse.
///
/// A panel says what its cells are, and only that: the input layer turns a
/// click, a wheel or a drag on a target into the command a key would send,
/// so whatever the mouse does, a key does too.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Target {
    /// A frequency on a plot's axis, Hz: the one the column under the
    /// pointer draws.
    Frequency(f64),
    /// A digit of a frequency readout, by its place in Hz (a power of ten):
    /// the wheel over it moves that digit alone.
    Digit(u64),
    /// A mode chip: clicking it listens in that mode.
    Mode(crate::signal::listen::settings::Demodulation),
    /// The band watch's FOLLOW or LOCK chip.
    Follow(crate::signal::watch::FollowMode),
    /// A channel of the watched band, by its index from 0: clicking listens
    /// there and locks.
    WatchChannel(usize),
    /// The code heard on the channel listened to: clicking keeps to that
    /// group, as a handheld set to the code does.
    WatchCode,
    /// A shortwave band's tile, by its id: clicking watches that band.
    Band(&'static str),
    /// A station of the shortwave band, kHz: clicking listens there.
    Station(u32),
    /// A width chip, Hz: clicking listens that wide.
    Width(u32),
    /// The AM or SYNC chip: clicking detects so.
    Sync(bool),
    /// An airport near the station, by its ident: clicking watches it.
    Airport(&'static str),
    /// A frequency of the airport's desk, by its index from 0: clicking
    /// listens there and locks, a right click skips it.
    Lane(usize),
    /// An over kept this session, by its id: clicking plays it back.
    Over(u64),
    /// An alert of NOAA Weather Radio, by its id: clicking plays the message
    /// kept after it.
    Alert(u64),
    /// An aircraft, by its ICAO address: clicking chooses it.
    Aircraft(u32),
    /// A moment of the listened frequency's last two minutes, seconds
    /// back: clicking plays from there to now.
    Earlier(f64),
}

pub trait Panel: Send + Sync {
    fn name(&self) -> &'static str;
    #[cfg_attr(
        not(test),
        expect(
            dead_code,
            reason = "the layout tests size every panel by it; the engine does not consult it"
        )
    )]
    fn min_size(&self) -> (u16, u16);

    fn supports_acquisition(&self, acquisition: crate::hardware::AcquisitionKind) -> bool {
        acquisition == crate::hardware::AcquisitionKind::IqSamples
    }

    /// Draw the panel's contents into `area`.
    ///
    /// `area` is the **inner** rect the engine has already carved out, guaranteed
    /// non-empty. Only a panel that fell back to the default
    /// [`FrameStyle::SelfFramed`] gets the outer rect instead, and none should.
    fn render(
        &self,
        f: &mut Frame,
        area: Rect,
        state: &crate::ui::View<'_>,
        theme: &crate::Theme,
        focused: bool,
    );

    /// How the engine should frame this panel: name, focus-key highlight,
    /// staleness rule, border language and live tags.
    ///
    /// Takes the metrics snapshot so tags and the suffix can be live. The
    /// default frames nothing and hands the panel its outer rect.
    fn chrome(&self, _state: &crate::ui::View<'_>) -> PanelChrome {
        PanelChrome::self_framed()
    }

    /// Which half of a bonded instrument this panel can be, if any. See
    /// [`Bonding`]. `None`, the default, is a panel that always stands alone.
    fn bonding(&self) -> Option<Bonding> {
        None
    }

    /// Draw as one half of a bonded pair. `area` is the **outer** rect: a bonded
    /// half draws its own reduced border set, because the seam between the two
    /// halves is the one frame the engine cannot draw from a single chrome.
    /// Called only for a panel whose [`Self::bonding`] is `Some` and whose
    /// partner is stacked with it, with `bond` equal to its declared role.
    fn render_bonded(
        &self,
        _f: &mut Frame,
        _area: Rect,
        _state: &crate::ui::View<'_>,
        _theme: &crate::Theme,
        _focused: bool,
        _bond: Bond,
    ) {
    }

    /// What the cell at `column`, `row` means, or `None` where it means
    /// nothing. `area` and `bond` are what [`Self::render`] (`Bond::None`,
    /// the inner rect) or [`Self::render_bonded`] (the outer rect) was given,
    /// so a panel answers from the same geometry it draws with.
    #[allow(clippy::too_many_arguments)]
    fn hit(
        &self,
        _area: Rect,
        _bond: Bond,
        _column: u16,
        _row: u16,
        _state: &crate::ui::View<'_>,
        _focused: bool,
    ) -> Option<Target> {
        None
    }

    /// Whether [`Self::hit`] answers anywhere: a layout that captures the
    /// mouse must show at least one panel that does.
    #[cfg_attr(
        not(test),
        expect(
            dead_code,
            reason = "the layout tests hold mouse layouts to it; the engine asks hit itself"
        )
    )]
    fn takes_mouse(&self) -> bool {
        false
    }

    /// Single character that activates panel-focus mode for this panel.
    /// Returns `None` for panels that don't support focus mode.
    fn focus_key(&self) -> Option<char> {
        None
    }

    /// Keybindings shown in the footer when this panel is focused.
    /// Each entry: (key_label, description). Empty by default.
    /// Do NOT include Esc or Tab - the footer appends those automatically.
    fn focus_bindings(&self) -> &'static [(&'static str, &'static str)] {
        &[]
    }

    /// Whether it reads the spectrum or anything measured from it (the FFT
    /// frame, `signal.*`'s carrier, power, S-meter, modulation and adjacent
    /// channels). True unless a panel says otherwise, so one nobody thought
    /// about keeps its spectrum: when no panel on screen reads it, the FFT
    /// worker is fed nothing. A panel that says false is held to it by a
    /// test that draws it with a spectrum and without.
    fn reads_spectrum(&self) -> bool {
        true
    }

    /// The rows this panel takes in a stacked column of `column` rows, when
    /// it needs a height of its own rather than an even share: a plot whose
    /// lanes are whole rows, more of them when there is room. `None`, the
    /// default, shares what the others leave.
    fn column_height(&self, _column: u16) -> Option<u16> {
        None
    }

    /// The columns this panel's side column takes in a body `body` columns
    /// wide, when the panel decides rather than the preset's share; `Some(0)`
    /// gives the column up, and the body takes its room. Read off the first
    /// panel of a left or right column. `None`, the default, keeps the
    /// preset's share.
    fn column_width(&self, _body: u16) -> Option<u16> {
        None
    }

    /// The columns this top or bottom panel takes beside the one before it, at
    /// the right of that panel's row, on a screen `screen` columns wide;
    /// `Some(0)` gives the place up, and the panel is not drawn. `None`, the
    /// default, stands on a row of its own.
    fn beside_width(&self, _screen: u16) -> Option<u16> {
        None
    }

    /// Whether the panel is drawn at all on a screen of `screen`'s size; a
    /// panel that gives way on a small screen says false, and the layout
    /// goes on as if it were not listed. True by default.
    fn shown_on(&self, _screen: Rect) -> bool {
        true
    }

    /// Preferred rendered height in rows, given the available terminal width and current state.
    /// Used by the layout engine for top/bottom panels. Default: 3 (1 content + 2 borders).
    fn preferred_height(&self, _available_width: u16, _state: &crate::ui::View<'_>) -> u16 {
        3
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The NET mode is part of every reading in the section, and the tag that
    /// says so is the screen's way of spelling the mode.
    #[test]
    fn a_net_mode_becomes_its_tag() {
        use crate::state::NetMode;
        assert_eq!(Tag::from(NetMode::Survey), Tag::Survey);
        assert_eq!(Tag::from(NetMode::Lock), Tag::Lock);
    }

    struct DummyPanel;

    impl Panel for DummyPanel {
        fn name(&self) -> &'static str {
            "dummy"
        }
        fn min_size(&self) -> (u16, u16) {
            (10, 3)
        }
        fn render(
            &self,
            _f: &mut Frame,
            _area: Rect,
            _state: &crate::ui::View<'_>,
            _theme: &crate::Theme,
            _focused: bool,
        ) {
        }
    }

    #[test]
    fn panel_name_and_min_size() {
        let p = DummyPanel;
        assert_eq!(p.name(), "dummy");
        assert_eq!(p.min_size(), (10, 3));
    }

    #[test]
    fn chrome_builder_defaults_and_chaining() {
        let plain = PanelChrome::new("Level Diagram");
        assert_eq!(plain.staleness, Staleness::Never);
        assert_eq!(plain.frame, FrameStyle::Instrument);
        assert!(plain.tags.is_empty() && plain.suffix.is_none());

        let built = PanelChrome::new("RF _Diagnostics")
            .stale_when(Staleness::NotStreaming)
            .tag_if(true, Tag::Frozen)
            .tag_if(false, Tag::Frozen)
            .suffix(" · held");
        assert_eq!(
            built.tags,
            vec![Tag::Frozen],
            "only the true condition adds a tag"
        );
        assert_eq!(built.suffix.as_deref(), Some(" · held"));
    }

    /// The engine adds the tag; a panel only declares the span. A panel that
    /// declares nothing is never tagged, however lossy the feed.
    #[test]
    fn the_engine_adds_the_feed_loss_tag_from_the_declaration() {
        let mut m = SdrMetrics::fixture();
        m.net.health.last_loss = Some(std::time::Instant::now());

        let declared = PanelChrome::new("Census")
            .counts_from_feed(FeedSpan::Session)
            .with_engine_tags(&m);
        assert!(declared.tags.contains(&Tag::FeedLoss));

        let silent = PanelChrome::new("Capability").with_engine_tags(&m);
        assert!(!silent.tags.contains(&Tag::FeedLoss));

        m.net.health.last_loss = None;
        let clean = PanelChrome::new("Census")
            .counts_from_feed(FeedSpan::Session)
            .with_engine_tags(&m);
        assert!(
            !clean.tags.contains(&Tag::FeedLoss),
            "a clean feed caveats nothing"
        );
    }

    /// The engine says what the offsets are worth; a panel only declares that
    /// it shows some. A panel that shows none is never tagged, reference or
    /// not.
    #[test]
    fn the_engine_adds_the_offset_tag_from_the_declaration() {
        use crate::state::{OffsetBasis, Provenance};
        let mut m = SdrMetrics::fixture();
        let tag = |m: &SdrMetrics| {
            PanelChrome::new("Census")
                .shows_offsets()
                .with_engine_tags(m)
                .tags
                .into_iter()
                .find(|t| matches!(t, Tag::Offsets(_)))
        };
        assert_eq!(
            tag(&m),
            Some(Tag::Offsets(OffsetBasis {
                provenance: Provenance::Unreferenced,
                expired: false
            }))
        );

        m.radio.reference = Some(crate::state::FrequencyReference {
            ppm: 1.0,
            sigma_ppm: 0.1,
            provenance: Provenance::Traceable,
            source: "WWV 10 MHz".to_string(),
            at: std::time::Instant::now(),
            efficiency: None,
            trusted: None,
        });
        assert_eq!(
            tag(&m),
            Some(Tag::Offsets(OffsetBasis {
                provenance: Provenance::Traceable,
                expired: false
            }))
        );

        let silent = PanelChrome::new("Capability").with_engine_tags(&m);
        assert!(!silent.tags.iter().any(|t| matches!(t, Tag::Offsets(_))));
    }
}
