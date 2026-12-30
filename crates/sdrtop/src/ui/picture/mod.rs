// SPDX-License-Identifier: GPL-3.0-or-later
// Copyright (C) 2026 MusiThang <viktor.laszlo92@protonmail.com>

//! Pictures drawn in pixels, for the terminals that can show them.
//!
//! A [`Picture`] says what is to be seen and nothing about how a terminal is
//! told: [`sixel`] and [`kitty`] turn one into the bytes that draw it, each by
//! its protocol. [`ask()`] finds out which the terminal can, and [`Canvas`]
//! puts pictures and text on one screen.

mod ask;
mod canvas;
mod heat;
mod ink;
mod kitty;
mod plot;
mod sixel;

pub use ask::{ask, Offered, Refused, Said};
pub use canvas::Canvas;
pub use heat::{picture_of, rgb, Rows, Scale, STEPS};
pub use ink::{faded, ground, At, Ink, Sheet};
pub use plot::{even, plot, Label};

/// The most colours a picture may have: what a pixel's index can name, and
/// what the terminals that draw sixel keep.
const MAX_COLOURS: usize = 256;

/// A picture in pixels, each one an index into the picture's own colours.
pub struct Picture {
    width: usize,
    height: usize,
    colours: Vec<[u8; 3]>,
    pixels: Vec<u8>,
}

impl Picture {
    /// A picture all in its first colour. `None` where there is nothing to
    /// draw, or more colours than a pixel can name.
    pub fn new(width: usize, height: usize, colours: Vec<[u8; 3]>) -> Option<Self> {
        if width == 0 || height == 0 || colours.is_empty() || colours.len() > MAX_COLOURS {
            return None;
        }
        Some(Self {
            width,
            height,
            colours,
            pixels: vec![0; width * height],
        })
    }

    /// The pixels of line `y`, counted from the top. `None` below the picture.
    /// An index past the picture's colours is drawn in the last of them.
    pub fn line_mut(&mut self, y: usize) -> Option<&mut [u8]> {
        self.pixels.chunks_exact_mut(self.width).nth(y)
    }

    #[cfg(test)]
    pub(crate) fn index_at(&self, x: usize, y: usize) -> u8 {
        self.pixels[y * self.width + x]
    }

    /// The bytes that draw it where the cursor stands, added to `out`.
    pub fn sixel(&self, out: &mut Vec<u8>) {
        sixel::encode(self, out);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_picture_of_nothing_is_refused() {
        let one = vec![[0, 0, 0]];
        assert!(Picture::new(0, 6, one.clone()).is_none());
        assert!(Picture::new(6, 0, one).is_none());
        assert!(Picture::new(6, 6, vec![]).is_none());
    }

    #[test]
    fn a_picture_takes_as_many_colours_as_a_pixel_can_name() {
        assert!(Picture::new(1, 1, vec![[0, 0, 0]; 256]).is_some());
        assert!(Picture::new(1, 1, vec![[0, 0, 0]; 257]).is_none());
    }

    #[test]
    fn a_line_is_as_wide_as_the_picture_and_there_is_none_below_it() {
        let mut p = Picture::new(5, 2, vec![[0, 0, 0]]).unwrap();
        assert_eq!(p.line_mut(1).unwrap().len(), 5);
        assert!(p.line_mut(2).is_none());
    }
}
