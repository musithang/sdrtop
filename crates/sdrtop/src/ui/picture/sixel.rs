// SPDX-License-Identifier: GPL-3.0-or-later
// Copyright (C) 2026 MusiThang <viktor.laszlo92@protonmail.com>

//! A [`Picture`] as sixel, the DEC way of sending one to a terminal.
//!
//! The picture goes out in bands six pixels high. In a band every colour has
//! a pass of its own from the left edge: a character per column, whose six
//! low bits say which of the column's pixels are in that colour. `$` goes back
//! to the left edge for the next colour, `-` down to the next band.

use super::Picture;

/// Pixels a character stands for, one over the other.
const BAND: usize = 6;
/// The character of a column with no pixel in the colour being drawn; the
/// six bits are added to it.
const EMPTY: u8 = b'?';
/// The shortest run worth packing: `!4~` is a byte less than `~~~~`.
const SHORTEST_RUN: usize = 4;

/// Add the bytes that draw `picture` to `out`.
pub(super) fn encode(picture: &Picture, out: &mut Vec<u8>) {
    let width = picture.width;
    // A pixel in no colour is left as it is: a picture whose height is no
    // whole number of bands paints nothing under itself.
    out.extend(b"\x1bP0;1q\"1;1;");
    number(width, out);
    out.push(b';');
    number(picture.height, out);
    for (i, rgb) in picture.colours.iter().enumerate() {
        out.push(b'#');
        number(i, out);
        out.extend(b";2");
        for &c in rgb {
            out.push(b';');
            number(per_cent(c), out);
        }
    }

    let last = picture.colours.len() - 1;
    // What each colour has in the band: the columns, from the left, and the
    // six bits of each. In noise a column has a colour or two of the scores
    // there are, so only those are gone through.
    let mut passes: Vec<Vec<(usize, u8)>> = vec![Vec::new(); picture.colours.len()];
    let mut lines: Vec<(&[u8], u8)> = Vec::with_capacity(BAND);
    for (i, band) in picture.pixels.chunks(BAND * width).enumerate() {
        if i > 0 {
            out.push(b'-');
        }
        // Lines the same as the one above are drawn with it.
        lines.clear();
        for (k, line) in band.chunks_exact(width).enumerate() {
            match lines.last_mut() {
                Some((above, bits)) if *above == line => *bits |= 1 << k,
                _ => lines.push((line, 1 << k)),
            }
        }
        for x in 0..width {
            for &(line, bits) in &lines {
                let pass = &mut passes[usize::from(line[x]).min(last)];
                match pass.last_mut() {
                    Some((at, there)) if *at == x => *there |= bits,
                    _ => pass.push((x, bits)),
                }
            }
        }
        let mut first = true;
        for (colour, pass) in passes.iter_mut().enumerate() {
            if pass.is_empty() {
                continue;
            }
            if !first {
                out.push(b'$');
            }
            first = false;
            out.push(b'#');
            number(colour, out);
            let mut at = 0;
            for same in pass.chunk_by(|a, b| a.0 + 1 == b.0 && a.1 == b.1) {
                let (x, bits) = same[0];
                run(EMPTY, x - at, out);
                run(EMPTY + bits, same.len(), out);
                at = x + same.len();
            }
            pass.clear();
        }
    }
    out.extend(b"\x1b\\");
}

/// `sixel`, `times` over.
fn run(sixel: u8, times: usize, out: &mut Vec<u8>) {
    if times < SHORTEST_RUN {
        out.extend(std::iter::repeat_n(sixel, times));
    } else {
        out.push(b'!');
        number(times, out);
        out.push(sixel);
    }
}

/// `n` in decimal, without the formatter: a noisy picture holds tens of
/// thousands of them.
fn number(n: usize, out: &mut Vec<u8>) {
    if n >= 10 {
        number(n / 10, out);
    }
    out.push(b'0' + (n % 10) as u8);
}

/// Sixel gives a colour's parts from 0 to 100.
fn per_cent(c: u8) -> usize {
    (usize::from(c) * 100 + 127) / 255
}

#[cfg(test)]
mod tests {
    use super::*;

    /// What a terminal makes of the bytes, written from the format and not
    /// from the encoder: the colours, and each pixel drawn.
    struct Shown {
        width: usize,
        height: usize,
        /// Per cent, as sixel gives them.
        colours: Vec<Option<[u16; 3]>>,
        /// By (x, y); a pixel drawn twice fails the reading.
        pixels: std::collections::HashMap<(usize, usize), usize>,
        /// Bands gone down to.
        bands: usize,
    }

    fn read(bytes: &[u8]) -> Shown {
        let body = bytes.strip_prefix(b"\x1bP0;1q").expect("the opening");
        let body = body.strip_suffix(b"\x1b\\").expect("the end");
        let mut shown = Shown {
            width: 0,
            height: 0,
            colours: vec![None; 256],
            pixels: Default::default(),
            bands: 1,
        };
        let (mut at, mut x, mut colour) = (0, 0, 0);
        let numbers = |at: &mut usize| {
            let from = *at;
            while body
                .get(*at)
                .is_some_and(|b| b.is_ascii_digit() || *b == b';')
            {
                *at += 1;
            }
            std::str::from_utf8(&body[from..*at])
                .unwrap()
                .split(';')
                .map(|n| n.parse::<usize>().expect("a number"))
                .collect::<Vec<_>>()
        };
        while at < body.len() {
            let c = body[at];
            at += 1;
            let mut times = 1;
            let mut six = c;
            match c {
                b'"' => {
                    let n = numbers(&mut at);
                    assert_eq!(n[..2], [1, 1], "square pixels");
                    (shown.width, shown.height) = (n[2], n[3]);
                    continue;
                }
                b'#' => {
                    let n = numbers(&mut at);
                    if n.len() == 5 {
                        assert_eq!(n[1], 2, "red, green and blue");
                        shown.colours[n[0]] = Some([n[2] as u16, n[3] as u16, n[4] as u16]);
                    } else {
                        assert_eq!(n.len(), 1);
                        colour = n[0];
                    }
                    continue;
                }
                b'$' => {
                    x = 0;
                    continue;
                }
                b'-' => {
                    x = 0;
                    shown.bands += 1;
                    continue;
                }
                b'!' => {
                    times = numbers(&mut at)[0];
                    six = body[at];
                    at += 1;
                }
                _ => {}
            }
            assert!((b'?'..=b'~').contains(&six), "{six} is no sixel");
            for _ in 0..times {
                for k in 0..6 {
                    if (six - b'?') >> k & 1 == 1 {
                        let y = (shown.bands - 1) * 6 + k;
                        let twice = shown.pixels.insert((x, y), colour);
                        assert!(twice.is_none(), "({x}, {y}) is drawn twice");
                    }
                }
                x += 1;
            }
        }
        shown
    }

    fn sent(p: &Picture) -> Vec<u8> {
        let mut out = Vec::new();
        p.sixel(&mut out);
        out
    }

    /// Greys, so a colour is known by its number.
    fn greys(n: usize) -> Vec<[u8; 3]> {
        (0..n).map(|i| [i as u8; 3]).collect()
    }

    fn noise(width: usize, height: usize, colours: usize) -> Picture {
        let mut p = Picture::new(width, height, greys(colours)).unwrap();
        let mut seed = 0x2545_f491_4f6c_dd1d_u64;
        for pixel in &mut p.pixels {
            seed ^= seed << 13;
            seed ^= seed >> 7;
            seed ^= seed << 17;
            *pixel = ((seed >> 32) as usize % colours) as u8;
        }
        p
    }

    fn assert_shows(p: &Picture) {
        let shown = read(&sent(p));
        assert_eq!((shown.width, shown.height), (p.width, p.height));
        assert_eq!(
            shown.pixels.len(),
            p.width * p.height,
            "every pixel is drawn, and none outside the picture"
        );
        for (&(x, y), &colour) in &shown.pixels {
            assert_eq!(colour, p.pixels[y * p.width + x] as usize, "at ({x}, {y})");
        }
        assert_eq!(shown.bands, p.height.div_ceil(6));
    }

    #[test]
    fn what_is_sent_reads_back_as_the_same_picture() {
        assert_shows(&noise(97, 60, 64));
        assert_shows(&noise(31, 12, 256));
        assert_shows(&noise(1, 1, 1));
    }

    #[test]
    fn a_height_that_is_no_whole_number_of_bands_draws_nothing_below_itself() {
        for height in 1..=13 {
            assert_shows(&noise(9, height, 5));
        }
    }

    #[test]
    fn long_runs_of_every_length_come_back_as_long() {
        let mut p = Picture::new(1500, 6, greys(3)).unwrap();
        let mut x = 0;
        for (i, run) in [1, 2, 3, 4, 5, 9, 10, 99, 100, 1000]
            .into_iter()
            .enumerate()
        {
            for y in 0..6 {
                p.line_mut(y).unwrap()[x..x + run].fill((i % 3) as u8);
            }
            x += run;
        }
        assert_shows(&p);
    }

    #[test]
    fn one_colour_is_packed_to_a_run_a_band() {
        let p = Picture::new(1260, 12, vec![[255, 0, 0]]).unwrap();
        assert_eq!(
            String::from_utf8(sent(&p)).unwrap(),
            "\x1bP0;1q\"1;1;1260;12#0;2;100;0;0#0!1260~-#0!1260~\x1b\\"
        );
    }

    #[test]
    fn no_new_band_is_begun_after_the_last() {
        // One opened there is painted by some terminals: a strip under the
        // picture in a colour nobody asked for.
        for height in [6, 7, 12] {
            let bytes = sent(&noise(8, height, 4));
            assert!(!bytes.ends_with(b"-\x1b\\"));
            assert!(!bytes.ends_with(b"$\x1b\\"));
        }
    }

    #[test]
    fn a_colour_is_given_in_per_cent_to_the_nearest() {
        let p = Picture::new(1, 1, vec![[0, 128, 255], [1, 2, 254]]).unwrap();
        let shown = read(&sent(&p));
        assert_eq!(shown.colours[0], Some([0, 50, 100]));
        assert_eq!(shown.colours[1], Some([0, 1, 100]));
        assert_eq!(shown.colours[2], None);
    }

    #[test]
    fn an_index_past_the_colours_is_drawn_in_the_last() {
        let mut p = Picture::new(2, 1, greys(3)).unwrap();
        p.line_mut(0).unwrap().copy_from_slice(&[1, 200]);
        let shown = read(&sent(&p));
        assert_eq!(shown.pixels[&(0, 0)], 1);
        assert_eq!(shown.pixels[&(1, 0)], 2);
    }

    #[test]
    fn pictures_are_added_after_what_is_there() {
        let mut out = b"before".to_vec();
        noise(3, 3, 2).sixel(&mut out);
        assert!(out.starts_with(b"before\x1bP"));
    }
}
