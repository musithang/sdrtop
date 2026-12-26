// SPDX-License-Identifier: GPL-3.0-or-later
// Copyright (C) 2026 MusiThang <viktor.laszlo92@protonmail.com>

//! What the terminal says about pictures: whether it draws sixel, how large a
//! cell is, and the colour behind its text.
//!
//! Asked once, in raw mode, **before the key reader starts**: the answers
//! arrive on the same line the keys do, and the reader would take them.

use std::io::Write;
use std::time::{Duration, Instant};

/// How long an answer is waited for. A terminal here takes milliseconds;
/// one at the far end of a slow line takes its round trip.
const PATIENCE: Duration = Duration::from_millis(500);

/// The background, the size of a cell, then the device attributes. Every terminal answers
/// the last, so its answer says there is no more to wait for, whether or
/// not the others were understood.
const QUESTION: &[u8] = b"\x1b]11;?\x1b\\\x1b[16t\x1b[c";
/// How the answer about the background begins.
const BACKGROUND: &[u8] = b"\x1b]11;rgb";

/// The attribute that stands for sixel.
const SIXEL: &str = "4";

/// Why no pictures can be drawn on this terminal.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Refused {
    /// It did not answer.
    Silent,
    NoSixel,
    /// tmux answers for itself, whatever the terminal around it can do, and
    /// loses a picture when text is written near it.
    Tmux,
    /// Neither the window's size nor the terminal says how large a cell is.
    NoCell,
}

impl Refused {
    /// As the menu says it.
    pub fn why(self) -> &'static str {
        match self {
            Self::Silent => "Not here: the terminal did not say whether it can.",
            Self::NoSixel => "Not here: this terminal has no sixel.",
            Self::Tmux => "Not inside tmux yet.",
            Self::NoCell => "Not here: the terminal does not say how large a cell is.",
        }
    }
}

/// What the terminal said.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Said {
    /// Whether it draws sixel; `None` with no answer.
    sixel: Option<bool>,
    /// A cell's width and height in pixels.
    cell: Option<(u16, u16)>,
    /// The colour behind its text.
    paper: Option<[u8; 3]>,
    tmux: bool,
}

impl Said {
    /// The size of a cell, `window` being what the window's own size gives,
    /// which follows a change of font; or why there can be no pictures.
    pub(super) fn cell(&self, window: Option<(u16, u16)>) -> Result<(u16, u16), Refused> {
        if self.tmux {
            return Err(Refused::Tmux);
        }
        match self.sixel {
            None => Err(Refused::Silent),
            Some(false) => Err(Refused::NoSixel),
            Some(true) => window.or(self.cell).ok_or(Refused::NoCell),
        }
    }

    /// The colour behind the text, where the terminal gave it.
    pub(super) fn paper(&self) -> Option<[u8; 3]> {
        self.paper
    }

    /// A terminal that draws sixel and says nothing of its cells.
    #[cfg(test)]
    pub(crate) fn yes() -> Self {
        Self {
            sixel: Some(true),
            paper: Some([30, 30, 46]),
            ..Self::default()
        }
    }
}

/// Ask the terminal. A key pressed in the milliseconds this takes is lost.
pub fn ask() -> Said {
    let var = |name| std::env::var(name).ok();
    Said {
        tmux: in_tmux(var("TMUX").as_deref(), var("TERM").as_deref()),
        ..question()
    }
}

/// `TMUX` does not travel over ssh, the name of the terminal does. GNU
/// screen shares the second name, and draws no sixel either.
fn in_tmux(tmux: Option<&str>, term: Option<&str>) -> bool {
    tmux.is_some_and(|t| !t.is_empty())
        || term.is_some_and(|t| t.starts_with("tmux") || t.starts_with("screen"))
}

fn question() -> Said {
    // The key reader reads the standard input; where that is no terminal,
    // nobody is there to answer.
    let both = unsafe { libc::isatty(libc::STDIN_FILENO) & libc::isatty(libc::STDOUT_FILENO) };
    let mut out = std::io::stdout();
    if both != 1 || out.write_all(QUESTION).and_then(|()| out.flush()).is_err() {
        return Said::default();
    }
    let until = Instant::now() + PATIENCE;
    let mut heard = Vec::new();
    loop {
        let said = read(&heard);
        let left = until.saturating_duration_since(Instant::now());
        if said.sixel.is_some() || left.is_zero() {
            return said;
        }
        let mut line = libc::pollfd {
            fd: libc::STDIN_FILENO,
            events: libc::POLLIN,
            revents: 0,
        };
        let ms = left.as_millis().clamp(1, 1000) as libc::c_int;
        if unsafe { libc::poll(&mut line, 1, ms) } < 1 {
            continue;
        }
        let mut some = [0u8; 256];
        let n = unsafe { libc::read(libc::STDIN_FILENO, some.as_mut_ptr().cast(), some.len()) };
        if n <= 0 {
            return said;
        }
        heard.extend(&some[..n as usize]);
    }
}

/// The answers in what was heard, among anything else that arrived.
fn read(heard: &[u8]) -> Said {
    let mut said = Said {
        paper: background(heard),
        ..Said::default()
    };
    let mut rest = heard;
    while let Some(at) = rest.windows(2).position(|w| w == b"\x1b[") {
        rest = &rest[at + 2..];
        let Some(end) = rest.iter().position(|b| (0x40..=0x7e).contains(b)) else {
            break;
        };
        let given = std::str::from_utf8(&rest[..end]).unwrap_or_default();
        match rest[end] {
            b'c' => {
                if let Some(list) = given.strip_prefix('?') {
                    // The first number is the kind of terminal, not a skill.
                    said.sixel = Some(list.split(';').skip(1).any(|a| a == SIXEL));
                }
            }
            b't' => {
                let mut n = given.split(';').map(|n| n.parse::<u16>().unwrap_or(0));
                if let (Some(6), Some(high), Some(wide)) = (n.next(), n.next(), n.next()) {
                    said.cell = (high > 0 && wide > 0).then_some((wide, high));
                }
            }
            _ => {}
        }
        rest = &rest[end + 1..];
    }
    said
}

/// The background in what was heard: `rgb:1e1e/1e1e/2e2e`, in one to four
/// digits each, or `rgba:` with how solid it is after them.
fn background(heard: &[u8]) -> Option<[u8; 3]> {
    let at = heard
        .windows(BACKGROUND.len())
        .position(|w| w == BACKGROUND)?;
    let rest = &heard[at + BACKGROUND.len()..];
    // Only a whole answer: it ends in a bell or an escape.
    let end = rest.iter().position(|&b| b == 7 || b == 0x1b)?;
    let given = std::str::from_utf8(&rest[..end]).ok()?;
    let mut parts = given.split_once(':')?.1.split('/').map(|part| {
        let most = 16u32.checked_pow(part.len() as u32)?.checked_sub(1)?;
        let value = u32::from_str_radix(part, 16).ok()?;
        (1..=4)
            .contains(&part.len())
            .then(|| ((value * 255 + most / 2) / most) as u8)
    });
    Some([parts.next()??, parts.next()??, parts.next()??])
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_terminal_with_sixel_is_read_with_its_cell() {
        // foot's own answers.
        let said = read(b"\x1b[6;17;7t\x1b[?62;4;22;28;52c");
        assert_eq!(said.sixel, Some(true));
        assert_eq!(said.cell(None), Ok((7, 17)));
    }

    #[test]
    fn the_background_is_read_in_every_length() {
        for (heard, paper) in [
            (&b"\x1b]11;rgb:1e1e/1e1e/2e2e\x1b\\"[..], [30, 30, 46]),
            (b"q\x1b]11;rgb:1e/1e/2e\x07\x1b[?62;4c", [30, 30, 46]),
            (b"\x1b]11;rgba:1e1e/1e1e/2e2e/cccc\x1b\\", [30, 30, 46]),
            (b"\x1b]11;rgb:f/0/8\x07", [255, 0, 136]),
        ] {
            assert_eq!(read(heard).paper(), Some(paper));
        }
    }

    #[test]
    fn half_a_background_is_none() {
        for heard in [
            &b"\x1b[?62;4c"[..],
            b"\x1b]11;rgb:1e1e/1e1e/2e",
            b"\x1b]11;rgb:1e1e/1e1e\x07",
            b"\x1b]11;rgb://\x07",
            b"\x1b]11;rgb:12345/1/1\x07",
            b"\x1b]11;rgb:zz/zz/zz\x07",
        ] {
            assert_eq!(read(heard).paper(), None);
        }
        // And it takes nothing from the other answers.
        let said = read(b"\x1b]11;rgb:1e1e/1e1e/2e2e\x1b\\\x1b[6;17;7t\x1b[?62;4c");
        assert_eq!(said.cell(None), Ok((7, 17)));
    }

    #[test]
    fn the_windows_own_size_goes_before_the_first_answer() {
        let said = read(b"\x1b[6;17;7t\x1b[?62;4c");
        assert_eq!(said.cell(Some((14, 34))), Ok((14, 34)));
    }

    #[test]
    fn a_terminal_without_sixel_says_so() {
        for heard in [&b"\x1b[?6c"[..], b"\x1b[?62;22c", b"\x1b[?1;2c"] {
            assert_eq!(read(heard).cell(Some((7, 17))), Err(Refused::NoSixel));
        }
        // Here the 4 is the kind of terminal.
        assert_eq!(read(b"\x1b[?4;6c").cell(None), Err(Refused::NoSixel));
        // And here a part of another number.
        assert_eq!(read(b"\x1b[?62;42;14c").cell(None), Err(Refused::NoSixel));
    }

    #[test]
    fn silence_and_half_an_answer_are_no_yes() {
        for heard in [&b""[..], b"\x1b", b"\x1b[?62;4", b"\x1b[6;17;7t", b"q4c"] {
            assert_eq!(read(heard).cell(Some((7, 17))), Err(Refused::Silent));
        }
    }

    #[test]
    fn a_cell_nobody_measured_is_not_guessed() {
        assert_eq!(read(b"\x1b[?62;4c").cell(None), Err(Refused::NoCell));
        let none = read(b"\x1b[6;0;0t\x1b[?62;4c");
        assert_eq!(none.cell(None), Err(Refused::NoCell));
    }

    #[test]
    fn keys_among_the_answers_do_not_hide_them() {
        let said = read(b"q\x1b[A\x1b[6;17;7tjj\x1b\x1b[?62;4c\x1b[B");
        assert_eq!(said.cell(None), Ok((7, 17)));
    }

    #[test]
    fn tmux_is_not_believed() {
        assert!(in_tmux(Some("/tmp/tmux-1000/default,1,0"), Some("foot")));
        assert!(in_tmux(None, Some("tmux-256color")));
        assert!(in_tmux(None, Some("screen-256color")));
        assert!(!in_tmux(Some(""), Some("xterm-256color")));
        assert!(!in_tmux(None, None));
        let said = Said {
            tmux: true,
            ..read(b"\x1b[6;17;7t\x1b[?1;2;4c")
        };
        assert_eq!(said.cell(None), Err(Refused::Tmux));
    }
}
