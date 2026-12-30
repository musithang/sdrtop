// SPDX-License-Identifier: GPL-3.0-or-later
// Copyright (C) 2026 MusiThang <viktor.laszlo92@protonmail.com>

//! Where the pictures of a frame are left, and how they reach the terminal
//! beside the text.
//!
//! A panel asks for a place with [`Canvas::take`] and draws its pixels there;
//! where that is refused it draws characters. The cells of the place become
//! holes ratatui does not write. Whatever is drawn over them afterwards, the
//! panel's own labels or a menu, is text on the picture.
//!
//! What goes to the terminal goes **before** the frame's text. A frame that
//! sends nothing writes only the text that changed, and the picture stays where
//! it is. How text and pixels share the screen is the protocol's:
//!
//! - **sixel** is part of the text. Writing on it takes it away, so with a
//!   picture every cell of text on it is written again, changed or not.
//! - **Kitty graphics** lie over the cells. The picture is placed round the
//!   cells with text on them, placed anew when those change, and deleted when
//!   nobody asks for it any more.

use std::cell::{Cell, RefCell};
use std::io::{self, Write};
use std::time::{Duration, Instant};

use ratatui::backend::WindowSize;
use ratatui::buffer::{self, Buffer, CellDiffOption};
use ratatui::layout::Rect;

use super::{kitty, Offered, Picture, Refused, Said};
use crate::config::Graphics;

/// The least time from one picture to the next.
const APART: Duration = Duration::from_millis(30);
/// The same over ssh: what the line has not carried yet waits in buffers no
/// one here sees, and a key's answer waits behind it.
const APART_OVER_SSH: Duration = Duration::from_millis(250);

/// A picture on the screen.
struct Shown {
    area: Rect,
    /// What it shows, as its panel numbers it.
    version: u64,
    /// The cells with text on them, row by row.
    covered: Vec<bool>,
    /// Whether text went from over it, which leaves the text there until a
    /// picture is sent again.
    torn: bool,
    /// What its panel wrote on it, where that goes with it.
    labels: Option<Vec<buffer::Cell>>,
    /// The number the terminal keeps it under, by Kitty graphics.
    id: Option<u32>,
}

/// A picture of the frame being drawn. No bytes: the one on the screen stays.
struct Placed {
    area: Rect,
    version: u64,
    bytes: Option<Vec<u8>>,
    /// Whether it stays although there is another to be shown by now.
    late: bool,
    labels: Option<Vec<buffer::Cell>>,
    id: Option<u32>,
}

struct Pictures {
    placed: Vec<Placed>,
    shown: Vec<Shown>,
    screen: Option<WindowSize>,
    /// When a picture that only changed may be sent again.
    next: Option<Instant>,
    /// What this frame's pictures took to draw.
    spent: Duration,
    /// The numbers of pictures the terminal still has and is to delete.
    gone: Vec<u32>,
    /// Where sixel pictures are to be erased: their pixels are in the cells,
    /// and stay there until those are written.
    wipe: Vec<Rect>,
    /// The last number given to a picture.
    last_id: u32,
}

pub struct Canvas {
    said: Said,
    apart: Duration,
    /// The protocol and a cell's size in pixels while pictures are drawn.
    drawing: Cell<Option<(Graphics, (u16, u16))>>,
    pictures: RefCell<Pictures>,
    out: RefCell<Box<dyn Write>>,
}

impl Canvas {
    pub fn new(said: Said) -> Self {
        // In a test the terminal is the one running the tests.
        let out: Box<dyn Write> = if cfg!(test) {
            Box::new(io::sink())
        } else {
            Box::new(io::stdout())
        };
        let ssh = std::env::var_os("SSH_CONNECTION").is_some();
        Self::onto(said, out, if ssh { APART_OVER_SSH } else { APART })
    }

    /// A canvas on a terminal that draws pictures, with nobody looking.
    #[cfg(test)]
    pub(crate) fn drawing(columns_rows: ratatui::layout::Size) -> Self {
        let canvas = Self::onto(Said::yes(), Box::new(io::sink()), Duration::ZERO);
        let pixels = ratatui::layout::Size::new(columns_rows.width * 7, columns_rows.height * 17);
        canvas.begin(
            Graphics::Sixel,
            Some(WindowSize {
                columns_rows,
                pixels,
            }),
        );
        canvas
    }

    /// Where this frame's pictures are.
    #[cfg(test)]
    pub(crate) fn places(&self) -> Vec<Rect> {
        self.pictures
            .borrow()
            .placed
            .iter()
            .map(|p| p.area)
            .collect()
    }

    fn onto(said: Said, out: Box<dyn Write>, apart: Duration) -> Self {
        Self {
            said,
            apart,
            drawing: Cell::new(None),
            pictures: RefCell::new(Pictures {
                placed: Vec::new(),
                shown: Vec::new(),
                screen: None,
                next: None,
                spent: Duration::ZERO,
                gone: Vec::new(),
                wipe: Vec::new(),
                last_id: 0,
            }),
            out: RefCell::new(out),
        }
    }

    /// Before a frame is drawn: what pictures are `wanted` as, and the
    /// window's size. Says what they can be drawn as here, and why not as
    /// wanted, pictures wanted or not.
    pub fn begin(
        &self,
        wanted: Graphics,
        window: Option<WindowSize>,
    ) -> (Offered, Option<Refused>) {
        let p = &mut *self.pictures.borrow_mut();
        p.placed.clear();
        p.spent = Duration::ZERO;
        let pixels = window.and_then(cell_of);
        let cell = self.said.cell(wanted, pixels);
        let drawing = cell
            .ok()
            .filter(|_| wanted != Graphics::Off)
            .map(|cell| (wanted, cell));
        let before = self.drawing.replace(drawing);
        // Sixel no more. After a resize there is nothing left to erase.
        let sixel = |d: Option<(Graphics, _)>| d.is_some_and(|d| d.0 == Graphics::Sixel);
        if sixel(before) && !sixel(drawing) && p.screen == window {
            p.wipe.extend(p.shown.iter().map(|s| s.area));
        }
        // A resize clears the screen, the pictures with it, and pictures
        // drawn another way are all sent anew.
        if drawing.is_none() || before.map(|d| d.0) != Some(wanted) || p.screen != window {
            p.gone.extend(p.shown.drain(..).filter_map(|s| s.id));
        }
        p.screen = window;
        (self.said.offered(pixels), cell.err())
    }

    /// The colour behind the terminal's text, for a picture that is mostly
    /// that. `None` where the terminal did not say: such a picture would have
    /// a box around it.
    pub fn paper(&self) -> Option<[u8; 3]> {
        self.said.paper()
    }

    /// The screen as the frame began on it.
    pub(super) fn screen(&self) -> Option<Rect> {
        let cells = self.pictures.borrow().screen?.columns_rows;
        Some(Rect::new(0, 0, cells.width, cells.height))
    }

    /// Whether the picture is seen through this cell, nothing having been
    /// written on it.
    pub fn seen_through(cell: &buffer::Cell) -> bool {
        *cell == hole()
    }

    /// The size of a cell in pixels where a picture over `area` of a screen
    /// of `screen` would be drawn, `None` where characters are.
    pub fn offers(&self, area: Rect, screen: Rect) -> Option<(u16, u16)> {
        // On the screen's last row some terminals scroll it to make room for
        // what comes after the picture.
        let fits = !area.is_empty()
            && area.intersection(screen) == area
            && area.bottom() < screen.bottom();
        self.drawing.get().map(|d| d.1).filter(|_| fits)
    }

    /// Take `area` for a picture. `version` stands for what is to be seen: the
    /// same number, the same picture. `draw` is given the size in pixels, and
    /// is not called while the picture on the screen still serves.
    ///
    /// `false` where there is to be no picture: the panel draws characters.
    pub fn take(
        &self,
        buf: &mut Buffer,
        area: Rect,
        version: u64,
        draw: impl FnOnce(usize, usize) -> Option<Picture>,
    ) -> bool {
        let Some((wide, high)) = self.offers(area, buf.area) else {
            return false;
        };
        let by_kitty = self.drawing.get().is_some_and(|d| d.0 == Graphics::Kitty);
        let p = &mut *self.pictures.borrow_mut();
        let began = Instant::now();
        let there = p.shown.iter().find(|s| s.area == area);
        let kept = there.filter(|s| !s.torn).map(|s| s.version).filter(|&v| {
            let resting = p.next.is_some_and(|next| began < next);
            v == version || resting
        });
        // A place keeps its number from one picture to the next, so that the
        // new one takes the old one's room in the terminal.
        let had = there.and_then(|s| s.id);
        let id = by_kitty.then(|| {
            had.unwrap_or_else(|| {
                p.last_id += 1;
                p.last_id
            })
        });
        let bytes = if kept.is_some() {
            None
        } else {
            let size = |cells: u16, pixels: u16| usize::from(cells) * usize::from(pixels);
            let Some(picture) = draw(size(area.width, wide), size(area.height, high)) else {
                return false;
            };
            let mut bytes = Vec::new();
            match id {
                Some(id) => kitty::transmit(&picture, id, &mut bytes),
                None => picture.sixel(&mut bytes),
            }
            p.spent += began.elapsed();
            Some(bytes)
        };
        for at in area.positions() {
            buf[at] = hole();
        }
        p.placed.push(Placed {
            area,
            version: kept.unwrap_or(version),
            bytes,
            late: kept.is_some_and(|v| v != version),
            labels: None,
            id,
        });
        true
    }

    /// The panel has written its labels on the picture in `area`. Labels that
    /// move with what the picture shows wait for it: while an older one is
    /// kept, the ones that came with that are put back.
    pub fn labelled(&self, buf: &mut Buffer, area: Rect) {
        let p = &mut *self.pictures.borrow_mut();
        let Some(placed) = p.placed.iter_mut().find(|x| x.area == area) else {
            return;
        };
        let shown = p.shown.iter().find(|s| s.area == area);
        if let Some(then) = shown
            .and_then(|s| s.labels.as_ref())
            .filter(|_| placed.late)
        {
            for (at, cell) in area.positions().zip(then) {
                buf[at] = cell.clone();
            }
        }
        placed.labels = Some(area.positions().map(|at| buf[at].clone()).collect());
    }

    /// After everything is drawn and before ratatui writes the text: send the
    /// frame's pictures, or what became of them. Says whether anything went,
    /// and then [`Self::end`] is due once the text is out.
    pub fn send(&self, buf: &mut Buffer) -> io::Result<bool> {
        let p = &mut *self.pictures.borrow_mut();
        let began = Instant::now();
        let before = std::mem::take(&mut p.shown);
        let mut beside = Vec::new();
        let mut a_picture = false;
        // A Kitty picture stays until it is deleted: those whose place
        // nobody took this frame, and those of before a clearing.
        let left = before.iter().filter_map(|s| s.id);
        let left = left.filter(|id| !p.placed.iter().any(|x| x.id == Some(*id)));
        for id in std::mem::take(&mut p.gone).into_iter().chain(left) {
            kitty::delete(id, &mut beside);
        }
        // The window may have shrunk since the frame began.
        let mut wipe = std::mem::take(&mut p.wipe);
        for area in &mut wipe {
            *area = area.intersection(buf.area);
        }
        for area in &wipe {
            // In the default colours, as a picture's cells are.
            beside.extend(b"\x1b[0m");
            for y in area.top()..area.bottom() {
                write!(beside, "\x1b[{};{}H\x1b[{}X", y + 1, area.x + 1, area.width)?;
            }
        }
        for Placed {
            area,
            version,
            bytes,
            labels,
            id,
            ..
        } in p.placed.drain(..)
        {
            let covered: Vec<bool> = area.positions().map(|at| buf[at] != hole()).collect();
            let was = before.iter().find(|s| s.area == area);
            a_picture |= bytes.is_some();
            // Text written into a hole is still marked as one not to write.
            // With a sixel picture it is written again, changed or not.
            let again = if id.is_none() && bytes.is_some() {
                CellDiffOption::AlwaysUpdate
            } else {
                CellDiffOption::None
            };
            for (at, _) in area.positions().zip(&covered).filter(|(_, &c)| c) {
                buf[at].set_diff_option(again);
            }
            let mut torn = false;
            if let Some(id) = id {
                let anew = bytes.is_some() || was.is_none_or(|s| s.covered != covered);
                if let Some(bytes) = bytes {
                    beside.extend(bytes);
                }
                if let (true, Some((_, cell))) = (anew, self.drawing.get()) {
                    // There may be fewer parts than before. By the protocol a
                    // new picture has none yet, and this is then for nothing.
                    kitty::unplace(id, &mut beside);
                    for (n, part) in open(&covered, area.width).into_iter().enumerate() {
                        let (x, y) = (area.x + part.x, area.y + part.y);
                        write!(beside, "\x1b[{};{}H", y + 1, x + 1)?;
                        // From 1: 0 is no number to the protocol.
                        kitty::place(id, n + 1, part, cell, &mut beside);
                    }
                }
            } else {
                torn = bytes.is_none()
                    && was.is_some_and(|s| {
                        let gone = |(was, is): (&bool, &bool)| *was && !*is;
                        s.covered.iter().zip(&covered).any(gone)
                    });
                if let Some(bytes) = bytes {
                    write!(beside, "\x1b[{};{}H", area.y + 1, area.x + 1)?;
                    beside.extend(bytes);
                }
            }
            p.shown.push(Shown {
                area,
                version,
                covered,
                torn,
                labels,
                id,
            });
        }
        // The erasing took the text there too: it is written again.
        for at in wipe.iter().flat_map(|area| area.positions()) {
            if buf[at] != hole() {
                buf[at].set_diff_option(CellDiffOption::AlwaysUpdate);
            }
        }
        if beside.is_empty() {
            return Ok(false);
        }
        let mut out = self.out.borrow_mut();
        // One update for the picture and the text on it, where the terminal
        // knows how: no frame is seen with one but not the other.
        out.write_all(b"\x1b[?2026h")?;
        out.write_all(&beside)?;
        out.flush()?;
        if a_picture {
            let now = Instant::now();
            p.next = Some(now + rest(self.apart, p.spent + (now - began)));
        }
        Ok(true)
    }

    /// The text that goes with the pictures is out.
    pub fn end(&self) -> io::Result<()> {
        let mut out = self.out.borrow_mut();
        out.write_all(b"\x1b[?2026l")?;
        out.flush()
    }

    /// Before the terminal is given back: what it keeps of ours is deleted.
    pub fn close(&self) -> io::Result<()> {
        let p = &mut *self.pictures.borrow_mut();
        let mut bytes = Vec::new();
        let shown = p.shown.drain(..).filter_map(|s| s.id);
        for id in std::mem::take(&mut p.gone).into_iter().chain(shown) {
            kitty::delete(id, &mut bytes);
        }
        let mut out = self.out.borrow_mut();
        out.write_all(&bytes)?;
        out.flush()
    }
}

/// The cells of a picture's place with no text on them, as rectangles counted
/// from its first cell: the runs along a row, each joined with the same run of
/// the rows under it.
fn open(covered: &[bool], width: u16) -> Vec<Rect> {
    let mut parts: Vec<Rect> = Vec::new();
    for (y, row) in (0..).zip(covered.chunks(usize::from(width))) {
        let mut x = 0;
        for run in row.chunk_by(|a, b| a == b) {
            let wide = run.len() as u16;
            if !run[0] {
                let above = |r: &&mut Rect| r.x == x && r.width == wide && r.bottom() == y;
                match parts.iter_mut().find(above) {
                    Some(part) => part.height += 1,
                    None => parts.push(Rect::new(x, y, wide, 1)),
                }
            }
            x += wide;
        }
    }
    parts
}

/// How long after a picture the next one waits: from one to the next no
/// less than `apart`, and at least half as long as the last one took to draw
/// and send. A third of the time is then left for the keys and for the frames
/// that fell due meanwhile, however slow the line.
fn rest(apart: Duration, spent: Duration) -> Duration {
    apart.saturating_sub(spent).max(spent / 2)
}

/// A cell the picture shows through. Text drawn on it, a blank in a colour
/// too, makes it another cell.
fn hole() -> buffer::Cell {
    let mut cell = buffer::Cell::EMPTY;
    cell.set_diff_option(CellDiffOption::Skip);
    cell
}

/// A cell's size from the window's, `None` where the pixels are not given.
fn cell_of(window: WindowSize) -> Option<(u16, u16)> {
    let of = |pixels: u16, cells: u16| pixels.checked_div(cells).filter(|&n| n > 0);
    Some((
        of(window.pixels.width, window.columns_rows.width)?,
        of(window.pixels.height, window.columns_rows.height)?,
    ))
}

#[cfg(test)]
mod tests {
    use super::*;
    use ratatui::backend::CrosstermBackend;
    use ratatui::layout::Size;
    use ratatui::widgets::{Clear, Paragraph};
    use ratatui::{Terminal, TerminalOptions, Viewport};
    use std::collections::{BTreeMap, HashMap};
    use std::rc::Rc;

    const BOTH: [Graphics; 2] = [Graphics::Sixel, Graphics::Kitty];

    const WIDE: u16 = 20;
    const HIGH: u16 = 8;
    const PLACE: Rect = Rect::new(2, 1, 10, 4);

    /// The line to the terminal, which the text and the pictures share.
    #[derive(Clone, Default)]
    struct Line(Rc<RefCell<Vec<u8>>>);

    impl Write for Line {
        fn write(&mut self, bytes: &[u8]) -> io::Result<usize> {
            self.0.borrow_mut().extend(bytes);
            Ok(bytes.len())
        }
        fn flush(&mut self) -> io::Result<()> {
            Ok(())
        }
    }

    /// A terminal of cells: `#` where a picture is seen, the letter where
    /// text is. Text on a sixel picture cuts its own cell out of it; a Kitty
    /// picture is a layer over the text, hiding what it is placed on.
    struct Glass {
        cells: Vec<Vec<char>>,
        at: (usize, usize),
        /// The Kitty pictures it keeps, by number, with their sizes.
        kept: HashMap<u32, (usize, usize)>,
        /// Where they lie, by picture and placing.
        placed: BTreeMap<(u32, u32), Rect>,
        /// A picture still arriving: its number and what has come.
        arriving: Option<(u32, String)>,
    }

    impl Glass {
        fn new() -> Self {
            Self {
                cells: vec![vec![' '; WIDE as usize]; HIGH as usize],
                at: (0, 0),
                kept: HashMap::new(),
                placed: BTreeMap::new(),
                arriving: None,
            }
        }

        /// A Kitty graphics command, and what follows it.
        fn command<'a>(&mut self, bytes: &'a str) -> &'a str {
            let (keys, payload, rest) = kitty::read::command(bytes);
            assert_eq!(keys["q"], "2");
            let number = |k: &str| keys[k].parse::<u32>().unwrap();
            match keys.get("a").copied() {
                Some("t") => {
                    self.arriving = Some((number("i"), String::new()));
                }
                Some("p") => {
                    let (wide, high) = self.kept[&number("i")];
                    let (c, r) = (number("c") as u16, number("r") as u16);
                    let (x, y) = (number("x"), number("y"));
                    let (w, h) = (number("w"), number("h"));
                    assert_eq!((w, h), (u32::from(c) * 7, u32::from(r) * 17));
                    assert_eq!((x % 7, y % 17), (0, 0));
                    assert!((x + w) as usize <= wide && (y + h) as usize <= high);
                    let area = Rect::new(self.at.0 as u16, self.at.1 as u16, c, r);
                    assert_ne!(number("p"), 0, "no number to the protocol");
                    self.placed.insert((number("i"), number("p")), area);
                }
                Some("d") => {
                    let id = number("i");
                    self.placed.retain(|&(i, _), _| i != id);
                    if keys["d"] == "I" {
                        self.kept.remove(&id);
                    } else {
                        assert_eq!(keys["d"], "i");
                    }
                }
                Some(other) => panic!("a={other}"),
                None => {}
            }
            if let Some(m) = keys.get("m") {
                let (id, data) = self.arriving.as_mut().expect("a picture begun");
                data.push_str(payload);
                if *m == "0" {
                    let (wide, high, ..) = kitty::read::png(&kitty::read::base64(data));
                    let id = *id;
                    self.placed.retain(|&(i, _), _| i != id);
                    self.kept.insert(id, (wide, high));
                    self.arriving = None;
                }
            }
            rest
        }

        fn take(&mut self, bytes: &[u8]) {
            let text = String::from_utf8(bytes.to_vec()).unwrap();
            let mut rest = text.as_str();
            while let Some(c) = rest.chars().next() {
                if let Some(sixel) = rest.strip_prefix("\x1bP0;1q\"1;1;") {
                    let (head, _) = sixel.split_once('#').unwrap();
                    let (w, h) = head.split_once(';').unwrap();
                    let size: (usize, usize) = (w.parse().unwrap(), h.parse().unwrap());
                    for y in 0..size.1 / 17 {
                        self.cells[self.at.1 + y][self.at.0..][..size.0 / 7].fill('#');
                    }
                    rest = sixel.split_once("\x1b\\").unwrap().1;
                } else if rest.starts_with("\x1b_G") {
                    rest = self.command(rest);
                } else if let Some(csi) = rest.strip_prefix("\x1b[") {
                    let end = csi.find(|c: char| c.is_ascii_alphabetic()).unwrap();
                    if &csi[end..=end] == "X" {
                        // Erased cells lose what they showed, sixel too.
                        let n = csi[..end].parse::<usize>().unwrap();
                        self.cells[self.at.1][self.at.0..][..n].fill(' ');
                    } else if &csi[end..=end] == "H" {
                        let (y, x) = csi[..end].split_once(';').unwrap();
                        self.at = (
                            x.parse::<usize>().unwrap() - 1,
                            y.parse::<usize>().unwrap() - 1,
                        );
                    }
                    rest = &csi[end + 1..];
                } else {
                    self.cells[self.at.1][self.at.0] = c;
                    self.at.0 += 1;
                    rest = &rest[c.len_utf8()..];
                }
            }
        }

        fn row(&self, y: usize) -> String {
            let mut row = self.cells[y].clone();
            for area in self.placed.values() {
                if (area.top()..area.bottom()).contains(&(y as u16)) {
                    row[usize::from(area.x)..usize::from(area.right())].fill('#');
                }
            }
            row.into_iter().collect()
        }
    }

    struct Desk {
        canvas: Canvas,
        terminal: Terminal<CrosstermBackend<Line>>,
        line: Line,
        glass: Glass,
        by: Graphics,
        /// Pictures drawn so far.
        drawn: Cell<usize>,
    }

    impl Desk {
        fn new(by: Graphics, apart: Duration) -> Self {
            let line = Line::default();
            Self {
                canvas: Canvas::onto(Said::yes(), Box::new(line.clone()), apart),
                terminal: Terminal::with_options(
                    CrosstermBackend::new(line.clone()),
                    TerminalOptions {
                        viewport: Viewport::Fixed(Rect::new(0, 0, WIDE, HIGH)),
                    },
                )
                .unwrap(),
                line,
                glass: Glass::new(),
                by,
                drawn: Cell::new(0),
            }
        }

        fn window() -> WindowSize {
            WindowSize {
                columns_rows: Size::new(WIDE, HIGH),
                pixels: Size::new(WIDE * 7, HIGH * 17),
            }
        }

        /// A frame with a picture of `version` in `place`, `text` over
        /// everything, and what it sent.
        fn frame(
            &mut self,
            place: Option<(Rect, u64)>,
            text: impl FnOnce(&mut ratatui::Frame),
        ) -> Vec<u8> {
            let (canvas, drawn) = (&self.canvas, &self.drawn);
            if canvas.apart.is_zero() {
                // No wait asked for: not the one the drawing earned either.
                canvas.pictures.borrow_mut().next = None;
            }
            canvas.begin(self.by, Some(Self::window()));
            let mut sent = false;
            self.terminal
                .draw(|f| {
                    if let Some((area, version)) = place {
                        let taken = canvas.take(f.buffer_mut(), area, version, |w, h| {
                            drawn.set(drawn.get() + 1);
                            Picture::new(w, h, vec![[9, 9, 9]])
                        });
                        if !taken {
                            f.render_widget(Paragraph::new("chars"), area);
                        }
                    }
                    text(f);
                    sent = canvas.send(f.buffer_mut()).unwrap();
                })
                .unwrap();
            if sent {
                canvas.end().unwrap();
            }
            let bytes = std::mem::take(&mut *self.line.0.borrow_mut());
            self.glass.take(&bytes);
            bytes
        }
    }

    fn label(text: &'static str, x: u16, y: u16) -> impl Fn(&mut ratatui::Frame) {
        move |f| f.render_widget(Paragraph::new(text), Rect::new(x, y, text.len() as u16, 1))
    }

    fn none(_: &mut ratatui::Frame) {}

    fn has(sent: &[u8], what: &str) -> bool {
        sent.windows(what.len()).any(|w| w == what.as_bytes())
    }

    fn has_picture(sent: &[u8]) -> bool {
        has(sent, "\x1bP") || has(sent, "a=t")
    }

    #[test]
    fn a_picture_fills_its_place_with_its_labels_on_it() {
        for by in BOTH {
            let mut d = Desk::new(by, Duration::ZERO);
            d.frame(Some((PLACE, 1)), label("12s", 9, 2));
            assert_eq!(&d.glass.row(1)[2..12], "##########");
            assert_eq!(&d.glass.row(2)[2..12], "#######12s");
            assert_eq!(&d.glass.row(4)[2..12], "##########");
            assert!(!d.glass.row(0).contains('#') && !d.glass.row(5).contains('#'));
        }
    }

    #[test]
    fn a_label_that_did_not_change_is_still_there_after_the_next_picture() {
        for by in BOTH {
            let mut d = Desk::new(by, Duration::ZERO);
            for version in 1..4 {
                let sent = d.frame(Some((PLACE, version)), label("12s", 9, 2));
                assert_eq!(&d.glass.row(2)[2..12], "#######12s", "{version}");
                let sent = String::from_utf8(sent).unwrap();
                assert!(sent.starts_with("\x1b[?2026h"), "{sent:?}");
                assert!(sent.ends_with("\x1b[?2026l"), "{sent:?}");
            }
            assert_eq!(d.drawn.get(), 3);
        }
    }

    #[test]
    fn a_picture_that_did_not_change_is_not_sent_again() {
        for by in BOTH {
            let mut d = Desk::new(by, Duration::ZERO);
            d.frame(Some((PLACE, 1)), none);
            let sent = d.frame(Some((PLACE, 1)), none);
            assert_eq!(d.drawn.get(), 1);
            assert!(!has_picture(&sent) && !has(&sent, "a=p"), "{sent:?}");
            assert_eq!(&d.glass.row(3)[2..12], "##########");
        }
    }

    #[test]
    fn a_changed_picture_waits_its_turn_and_its_labels_do_not() {
        for by in BOTH {
            let mut d = Desk::new(by, Duration::from_secs(3600));
            d.frame(Some((PLACE, 1)), label("1s", 9, 2));
            d.frame(Some((PLACE, 2)), label("2s", 9, 2));
            assert_eq!(d.drawn.get(), 1);
            assert_eq!(&d.glass.row(2)[2..12], "#######2s#");
        }
    }

    /// A label that moves with the picture moves when the picture does, and
    /// not before, which would leave it in two places.
    #[test]
    fn labels_that_go_with_a_picture_wait_for_it() {
        let d = Desk::new(Graphics::Sixel, Duration::from_secs(3600));
        let frame = |version: u64, x: u16, text: &str| {
            let mut buf = Buffer::empty(Rect::new(0, 0, WIDE, HIGH));
            d.canvas.begin(Graphics::Sixel, Some(Desk::window()));
            d.canvas.take(&mut buf, PLACE, version, |w, h| {
                Picture::new(w, h, vec![[9, 9, 9]])
            });
            buf.set_string(x, 2, text, ratatui::style::Style::default());
            d.canvas.labelled(&mut buf, PLACE);
            d.canvas.send(&mut buf).unwrap();
            let row = PLACE.x..PLACE.right();
            row.map(|x| buf[(x, 2)].symbol().to_string())
                .collect::<String>()
        };
        assert_eq!(frame(1, 4, "A"), "  A       ");
        assert_eq!(frame(2, 5, "B"), "  A       ", "ahead of its picture");
        assert_eq!(frame(3, 6, "C"), "  A       ", "ahead of its picture");
        // The picture it goes with is there: what else changed is shown.
        assert_eq!(frame(1, 4, "D"), "  D       ");
        d.canvas.pictures.borrow_mut().next = None;
        let mut buf = Buffer::empty(Rect::new(0, 0, WIDE, HIGH));
        d.canvas.begin(Graphics::Sixel, Some(Desk::window()));
        d.canvas
            .take(&mut buf, PLACE, 4, |w, h| Picture::new(w, h, vec![[9; 3]]));
        buf.set_string(7, 2, "E", ratatui::style::Style::default());
        d.canvas.labelled(&mut buf, PLACE);
        assert_eq!(buf[(7, 2)].symbol(), "E");
        assert_eq!(buf[(4, 2)].symbol(), " ");
    }

    #[test]
    fn a_menu_lies_over_the_picture_and_leaves_nothing_behind() {
        for by in BOTH {
            let menu = |f: &mut ratatui::Frame| {
                let area = Rect::new(4, 0, 12, 3);
                f.render_widget(Clear, area);
                f.render_widget(Paragraph::new("menu  menu"), area);
            };
            // However long the next picture would otherwise wait.
            let mut d = Desk::new(by, Duration::from_secs(3600));
            d.frame(Some((PLACE, 1)), none);
            for _ in 0..2 {
                d.frame(Some((PLACE, 1)), menu);
                assert_eq!(&d.glass.row(0)[4..14], "menu  menu");
                assert_eq!(&d.glass.row(1)[2..12], "##        ");
                assert_eq!(&d.glass.row(3)[2..12], "##########");
            }
            // The frame that finds the text gone, and the one that mends it.
            d.frame(Some((PLACE, 1)), none);
            d.frame(Some((PLACE, 1)), none);
            for y in 1..5 {
                assert_eq!(&d.glass.row(y)[2..12], "##########", "{y}");
            }
            assert!(
                d.glass.placed.len() <= 1,
                "no part is left of those round it"
            );
            // Sixel is mended by sending it again, Kitty by placing it again.
            let times = if by == Graphics::Sixel { 2 } else { 1 };
            assert_eq!(d.drawn.get(), times);
        }
    }

    #[test]
    fn a_picture_nobody_asks_for_any_more_is_gone() {
        for by in BOTH {
            let mut d = Desk::new(by, Duration::ZERO);
            d.frame(Some((PLACE, 1)), none);
            d.frame(None, none);
            assert!((0..8).all(|y| !d.glass.row(y).contains('#')));
        }
    }

    #[test]
    fn a_picture_that_moved_leaves_nothing_where_it_was() {
        for by in BOTH {
            let mut d = Desk::new(by, Duration::from_secs(3600));
            d.frame(Some((PLACE, 1)), none);
            d.frame(Some((Rect::new(6, 3, 10, 4), 1)), none);
            assert!(!d.glass.row(1).contains('#') && !d.glass.row(2).contains('#'));
            assert_eq!(&d.glass.row(4)[..17], "      ########## ");
        }
    }

    #[test]
    fn switched_off_the_characters_are_back_and_nothing_is_sent_beside_them() {
        for by in BOTH {
            let mut d = Desk::new(by, Duration::ZERO);
            d.frame(Some((PLACE, 1)), none);
            d.by = Graphics::Off;
            let sent = d.frame(Some((PLACE, 1)), none);
            assert_eq!(&d.glass.row(1)[2..12], "chars     ");
            assert!((0..8).all(|y| !d.glass.row(y).contains('#')));
            // A Kitty picture does not go by being written over.
            assert_eq!(has(&sent, "a=d,d=I"), by == Graphics::Kitty);
            assert!(!has_picture(&sent) && d.glass.kept.is_empty());
            let sent = d.frame(Some((PLACE, 1)), none);
            assert!(!has(&sent, "?2026"), "nothing more to say");
            // And on again it is drawn anew.
            d.by = by;
            d.frame(Some((PLACE, 1)), none);
            assert_eq!(&d.glass.row(1)[2..12], "##########");
        }
    }

    #[test]
    fn leaving_sixel_erases_its_pixels() {
        for next in [Graphics::Kitty, Graphics::Off] {
            let mut d = Desk::new(Graphics::Sixel, Duration::ZERO);
            d.frame(Some((PLACE, 1)), |_| {});
            d.by = next;
            d.frame(Some((PLACE, 1)), |_| {});
            let left = d.glass.cells.iter().flatten().filter(|&&c| c == '#');
            assert_eq!(left.count(), 0, "under {next:?}");
        }
    }

    #[test]
    fn a_place_off_the_screen_or_on_its_last_row_gets_characters() {
        let d = Desk::new(Graphics::Sixel, Duration::ZERO);
        for area in [
            Rect::new(0, 4, 5, 4),
            Rect::new(18, 0, 5, 2),
            Rect::new(0, 0, 0, 3),
        ] {
            let canvas = &d.canvas;
            canvas.begin(Graphics::Sixel, Some(Desk::window()));
            let mut buf = Buffer::empty(Rect::new(0, 0, WIDE, HIGH));
            assert!(!canvas.take(&mut buf, area, 1, |_, _| panic!("drawn")));
        }
    }

    #[test]
    fn after_a_resize_the_picture_is_sent_again() {
        let d = Desk::new(Graphics::Sixel, Duration::from_secs(3600));
        let mut buf = Buffer::empty(Rect::new(0, 0, WIDE, HIGH));
        let mut sizes = Vec::new();
        for (cell, times) in [(7, 1), (7, 1), (9, 2)] {
            d.canvas.begin(
                Graphics::Sixel,
                Some(WindowSize {
                    columns_rows: Size::new(WIDE, HIGH),
                    pixels: Size::new(WIDE * cell, HIGH * 17),
                }),
            );
            d.canvas.take(&mut buf, PLACE, 1, |w, h| {
                sizes.push((w, h));
                Picture::new(w, h, vec![[9, 9, 9]])
            });
            d.canvas.send(&mut buf).unwrap();
            assert_eq!(sizes.len(), times);
        }
        assert_eq!(sizes, [(70, 68), (90, 68)]);
    }

    #[test]
    fn after_a_resize_the_old_kitty_picture_is_let_go() {
        let mut d = Desk::new(Graphics::Kitty, Duration::from_secs(3600));
        for (cell, id) in [(7, 1), (7, 1), (9, 2)] {
            let mut window = Desk::window();
            window.pixels.width = WIDE * cell;
            d.canvas.begin(Graphics::Kitty, Some(window));
            let mut buf = Buffer::empty(Rect::new(0, 0, WIDE, HIGH));
            let draw = |w, h| Picture::new(w, h, vec![[9; 3]]);
            assert!(d.canvas.take(&mut buf, PLACE, 1, draw));
            d.canvas.send(&mut buf).unwrap();
            let sent = d.line.0.take();
            if cell == 7 {
                d.glass.take(&sent);
                assert!(d.glass.kept.len() == 1 && d.glass.kept.contains_key(&id));
            } else {
                assert!(has(&sent, "a=d,d=I,i=1,") && has(&sent, "a=t,f=100,i=2,"));
                assert!(has(&sent, "w=90,h=68,c=10,r=4"));
            }
        }
    }

    #[test]
    fn a_window_that_shrinks_as_sixel_is_left_is_erased_where_it_still_is() {
        for next in [Graphics::Kitty, Graphics::Off] {
            let mut d = Desk::new(Graphics::Sixel, Duration::ZERO);
            d.frame(Some((PLACE, 1)), none);
            // The size is read, and then the window is smaller.
            d.canvas.begin(next, Some(Desk::window()));
            let mut buf = Buffer::empty(Rect::new(0, 0, 8, 4));
            d.canvas.send(&mut buf).unwrap();
            let sent = d.line.0.take();
            assert!(has(&sent, "\x1b[2;3H\x1b[6X") && !has(&sent, "\x1b[5;3H"));
        }
    }

    #[test]
    fn a_new_kitty_picture_takes_the_old_ones_room() {
        let mut d = Desk::new(Graphics::Kitty, Duration::ZERO);
        for version in 1..5 {
            d.frame(Some((PLACE, version)), none);
            assert_eq!((d.glass.kept.len(), d.glass.placed.len()), (1, 1));
        }
        // Another place, another number, and the old one is let go.
        d.frame(Some((Rect::new(6, 3, 10, 4), 1)), none);
        assert_eq!((d.glass.kept.len(), d.glass.placed.len()), (1, 1));
    }

    #[test]
    fn two_kitty_pictures_in_a_frame_are_two_to_the_terminal() {
        let mut d = Desk::new(Graphics::Kitty, Duration::ZERO);
        d.canvas.begin(Graphics::Kitty, Some(Desk::window()));
        let mut buf = Buffer::empty(Rect::new(0, 0, WIDE, HIGH));
        for y in [0, 3] {
            let area = Rect::new(2, y, 10, 2);
            let draw = |w, h| Picture::new(w, h, vec![[9; 3]]);
            assert!(d.canvas.take(&mut buf, area, 1, draw));
        }
        d.canvas.send(&mut buf).unwrap();
        d.glass.take(&d.line.0.take());
        assert_eq!((d.glass.kept.len(), d.glass.placed.len()), (2, 2));
    }

    #[test]
    fn another_protocol_sends_the_picture_anew_and_leaves_none_behind() {
        let mut d = Desk::new(Graphics::Kitty, Duration::from_secs(3600));
        d.frame(Some((PLACE, 1)), none);
        d.by = Graphics::Sixel;
        let sent = d.frame(Some((PLACE, 1)), none);
        assert!(has(&sent, "\x1bP") && d.glass.kept.is_empty());
        d.by = Graphics::Kitty;
        let sent = d.frame(Some((PLACE, 1)), none);
        assert!(has(&sent, "a=t") && d.glass.kept.len() == 1);
    }

    #[test]
    fn closing_leaves_the_terminal_with_no_picture_of_ours() {
        let mut d = Desk::new(Graphics::Kitty, Duration::ZERO);
        d.frame(Some((PLACE, 1)), none);
        d.canvas.close().unwrap();
        let bytes = std::mem::take(&mut *d.line.0.borrow_mut());
        d.glass.take(&bytes);
        assert!(d.glass.kept.is_empty() && d.glass.placed.is_empty());
    }

    #[test]
    fn a_picture_slow_to_send_is_followed_by_a_longer_rest() {
        let ms = Duration::from_millis;
        assert_eq!(rest(ms(30), ms(5)), ms(25));
        assert_eq!(rest(ms(30), ms(20)), ms(10));
        assert_eq!(rest(ms(30), ms(100)), ms(50));
    }

    #[test]
    fn a_window_that_gives_no_pixels_gives_no_cell() {
        let mut w = Desk::window();
        assert_eq!(cell_of(w), Some((7, 17)));
        w.pixels = Size::new(0, 0);
        assert_eq!(cell_of(w), None);
        w.columns_rows = Size::new(0, 0);
        assert_eq!(cell_of(w), None);
    }
}
