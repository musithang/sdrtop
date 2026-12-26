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
//! The picture goes out **before** the frame's text, and with it every cell of
//! text on it is written again, changed or not. A frame that sends no picture
//! writes only the text that changed, and the picture stays where it is.

use std::cell::{Cell, RefCell};
use std::io::{self, Write};
use std::time::{Duration, Instant};

use ratatui::backend::WindowSize;
use ratatui::buffer::{self, Buffer, CellDiffOption};
use ratatui::layout::Rect;

use super::{Picture, Refused, Said};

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
}

/// A picture of the frame being drawn. No bytes: the one on the screen stays.
struct Placed {
    area: Rect,
    version: u64,
    bytes: Option<Vec<u8>>,
    /// Whether it stays although there is another to be shown by now.
    late: bool,
    labels: Option<Vec<buffer::Cell>>,
}

struct Pictures {
    placed: Vec<Placed>,
    shown: Vec<Shown>,
    screen: Option<WindowSize>,
    /// When a picture that only changed may be sent again.
    next: Option<Instant>,
    /// What this frame's pictures took to draw.
    spent: Duration,
}

pub struct Canvas {
    said: Said,
    apart: Duration,
    /// A cell's size in pixels while pictures are drawn.
    cell: Cell<Option<(u16, u16)>>,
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
            true,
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
            cell: Cell::new(None),
            pictures: RefCell::new(Pictures {
                placed: Vec::new(),
                shown: Vec::new(),
                screen: None,
                next: None,
                spent: Duration::ZERO,
            }),
            out: RefCell::new(out),
        }
    }

    /// Before a frame is drawn: whether pictures are `wanted`, and the
    /// window's size. Says why there can be none, wanted or not.
    pub fn begin(&self, wanted: bool, window: Option<WindowSize>) -> Option<Refused> {
        let p = &mut *self.pictures.borrow_mut();
        p.placed.clear();
        p.spent = Duration::ZERO;
        let cell = self.said.cell(window.and_then(cell_of));
        self.cell.set(cell.ok().filter(|_| wanted));
        // A resize clears the screen, the pictures with it.
        if self.cell.get().is_none() || p.screen != window {
            p.shown.clear();
        }
        p.screen = window;
        cell.err()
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
        self.cell.get().filter(|_| fits)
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
        let p = &mut *self.pictures.borrow_mut();
        let began = Instant::now();
        let kept = p.shown.iter().find(|s| s.area == area && !s.torn);
        let kept = kept.map(|s| s.version).filter(|&v| {
            let resting = p.next.is_some_and(|next| began < next);
            v == version || resting
        });
        let bytes = if kept.is_some() {
            None
        } else {
            let size = |cells: u16, pixels: u16| usize::from(cells) * usize::from(pixels);
            let Some(picture) = draw(size(area.width, wide), size(area.height, high)) else {
                return false;
            };
            let mut bytes = Vec::new();
            picture.sixel(&mut bytes);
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
    /// frame's pictures. Says whether any went, and then [`Self::end`] is due
    /// once the text is out.
    pub fn send(&self, buf: &mut Buffer) -> io::Result<bool> {
        let p = &mut *self.pictures.borrow_mut();
        let sending = p.placed.iter().any(|x| x.bytes.is_some());
        let began = Instant::now();
        let mut out = self.out.borrow_mut();
        if sending {
            // One update for the picture and the text on it, where the
            // terminal knows how: no frame is seen with one but not the other.
            out.write_all(b"\x1b[?2026h")?;
        }
        let before = std::mem::take(&mut p.shown);
        for Placed {
            area,
            version,
            bytes,
            labels,
            ..
        } in p.placed.drain(..)
        {
            let covered: Vec<bool> = area.positions().map(|at| buf[at] != hole()).collect();
            for (at, _) in area.positions().zip(&covered).filter(|(_, &c)| c) {
                buf[at].set_diff_option(if bytes.is_some() {
                    CellDiffOption::AlwaysUpdate
                } else {
                    CellDiffOption::None
                });
            }
            let torn = bytes.is_none()
                && before.iter().filter(|s| s.area == area).any(|s| {
                    let gone = |(was, is): (&bool, &bool)| *was && !*is;
                    s.covered.iter().zip(&covered).any(gone)
                });
            if let Some(bytes) = bytes {
                write!(out, "\x1b[{};{}H", area.y + 1, area.x + 1)?;
                out.write_all(&bytes)?;
            }
            p.shown.push(Shown {
                area,
                version,
                covered,
                torn,
                labels,
            });
        }
        if sending {
            out.flush()?;
            let now = Instant::now();
            p.next = Some(now + rest(self.apart, p.spent + (now - began)));
        }
        Ok(sending)
    }

    /// The text that goes with the pictures is out.
    pub fn end(&self) -> io::Result<()> {
        let mut out = self.out.borrow_mut();
        out.write_all(b"\x1b[?2026l")?;
        out.flush()
    }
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
    use std::rc::Rc;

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
    /// text is. Text on a picture cuts its own cell out of it.
    struct Glass {
        cells: Vec<Vec<char>>,
        at: (usize, usize),
    }

    impl Glass {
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
                } else if let Some(csi) = rest.strip_prefix("\x1b[") {
                    let end = csi.find(|c: char| c.is_ascii_alphabetic()).unwrap();
                    if &csi[end..=end] == "H" {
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
            self.cells[y].iter().collect()
        }
    }

    struct Desk {
        canvas: Canvas,
        terminal: Terminal<CrosstermBackend<Line>>,
        line: Line,
        glass: Glass,
        on: bool,
        /// Pictures drawn so far.
        drawn: Cell<usize>,
    }

    impl Desk {
        fn new(apart: Duration) -> Self {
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
                glass: Glass {
                    cells: vec![vec![' '; WIDE as usize]; HIGH as usize],
                    at: (0, 0),
                },
                on: true,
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
            canvas.begin(self.on, Some(Self::window()));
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

    #[test]
    fn a_picture_fills_its_place_with_its_labels_on_it() {
        let mut d = Desk::new(Duration::ZERO);
        d.frame(Some((PLACE, 1)), label("12s", 9, 2));
        assert_eq!(&d.glass.row(1)[2..12], "##########");
        assert_eq!(&d.glass.row(2)[2..12], "#######12s");
        assert_eq!(&d.glass.row(4)[2..12], "##########");
        assert!(!d.glass.row(0).contains('#') && !d.glass.row(5).contains('#'));
    }

    #[test]
    fn a_label_that_did_not_change_is_still_there_after_the_next_picture() {
        let mut d = Desk::new(Duration::ZERO);
        for version in 1..4 {
            let sent = d.frame(Some((PLACE, version)), label("12s", 9, 2));
            assert_eq!(&d.glass.row(2)[2..12], "#######12s", "{version}");
            let sent = String::from_utf8(sent).unwrap();
            assert!(sent.starts_with("\x1b[?2026h"), "{sent:?}");
            assert!(sent.ends_with("\x1b[?2026l"), "{sent:?}");
        }
        assert_eq!(d.drawn.get(), 3);
    }

    #[test]
    fn a_picture_that_did_not_change_is_not_sent_again() {
        let mut d = Desk::new(Duration::ZERO);
        d.frame(Some((PLACE, 1)), none);
        let sent = d.frame(Some((PLACE, 1)), none);
        assert_eq!(d.drawn.get(), 1);
        assert!(!sent.contains(&b'P'), "{sent:?}");
        assert_eq!(&d.glass.row(3)[2..12], "##########");
    }

    #[test]
    fn a_changed_picture_waits_its_turn_and_its_labels_do_not() {
        let mut d = Desk::new(Duration::from_secs(3600));
        d.frame(Some((PLACE, 1)), label("1s", 9, 2));
        d.frame(Some((PLACE, 2)), label("2s", 9, 2));
        assert_eq!(d.drawn.get(), 1);
        assert_eq!(&d.glass.row(2)[2..12], "#######2s#");
    }

    /// A label that moves with the picture moves when the picture does, and
    /// not before, which would leave it in two places.
    #[test]
    fn labels_that_go_with_a_picture_wait_for_it() {
        let d = Desk::new(Duration::from_secs(3600));
        let frame = |version: u64, x: u16, text: &str| {
            let mut buf = Buffer::empty(Rect::new(0, 0, WIDE, HIGH));
            d.canvas.begin(true, Some(Desk::window()));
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
        d.canvas.begin(true, Some(Desk::window()));
        d.canvas
            .take(&mut buf, PLACE, 4, |w, h| Picture::new(w, h, vec![[9; 3]]));
        buf.set_string(7, 2, "E", ratatui::style::Style::default());
        d.canvas.labelled(&mut buf, PLACE);
        assert_eq!(buf[(7, 2)].symbol(), "E");
        assert_eq!(buf[(4, 2)].symbol(), " ");
    }

    #[test]
    fn a_menu_lies_over_the_picture_and_leaves_nothing_behind() {
        let menu = |f: &mut ratatui::Frame| {
            let area = Rect::new(4, 0, 12, 3);
            f.render_widget(Clear, area);
            f.render_widget(Paragraph::new("menu  menu"), area);
        };
        // However long the next picture would otherwise wait.
        let mut d = Desk::new(Duration::from_secs(3600));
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
        assert_eq!(d.drawn.get(), 2);
    }

    #[test]
    fn a_picture_nobody_asks_for_any_more_is_gone() {
        let mut d = Desk::new(Duration::ZERO);
        d.frame(Some((PLACE, 1)), none);
        d.frame(None, none);
        assert!((0..8).all(|y| !d.glass.row(y).contains('#')));
    }

    #[test]
    fn a_picture_that_moved_leaves_nothing_where_it_was() {
        let mut d = Desk::new(Duration::from_secs(3600));
        d.frame(Some((PLACE, 1)), none);
        d.frame(Some((Rect::new(6, 3, 10, 4), 1)), none);
        assert!(!d.glass.row(1).contains('#') && !d.glass.row(2).contains('#'));
        assert_eq!(&d.glass.row(4)[..17], "      ########## ");
    }

    #[test]
    fn switched_off_the_characters_are_back_and_nothing_is_sent_beside_them() {
        let mut d = Desk::new(Duration::ZERO);
        d.frame(Some((PLACE, 1)), none);
        d.on = false;
        let sent = d.frame(Some((PLACE, 1)), none);
        assert_eq!(&d.glass.row(1)[2..12], "chars     ");
        assert!((0..8).all(|y| !d.glass.row(y).contains('#')));
        assert!(!sent.windows(5).any(|w| w == b"?2026"));
        // And on again it is drawn anew.
        d.on = true;
        d.frame(Some((PLACE, 1)), none);
        assert_eq!(&d.glass.row(1)[2..12], "##########");
    }

    #[test]
    fn a_place_off_the_screen_or_on_its_last_row_gets_characters() {
        let d = Desk::new(Duration::ZERO);
        for area in [
            Rect::new(0, 4, 5, 4),
            Rect::new(18, 0, 5, 2),
            Rect::new(0, 0, 0, 3),
        ] {
            let canvas = &d.canvas;
            canvas.begin(true, Some(Desk::window()));
            let mut buf = Buffer::empty(Rect::new(0, 0, WIDE, HIGH));
            assert!(!canvas.take(&mut buf, area, 1, |_, _| panic!("drawn")));
        }
    }

    #[test]
    fn after_a_resize_the_picture_is_sent_again() {
        let d = Desk::new(Duration::from_secs(3600));
        let mut buf = Buffer::empty(Rect::new(0, 0, WIDE, HIGH));
        let mut sizes = Vec::new();
        for (cell, times) in [(7, 1), (7, 1), (9, 2)] {
            d.canvas.begin(
                true,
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
