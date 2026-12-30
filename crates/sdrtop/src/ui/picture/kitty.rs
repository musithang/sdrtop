// SPDX-License-Identifier: GPL-3.0-or-later

//! A [`Picture`] by the Kitty graphics protocol.
//!
//! The picture is sent to the terminal once, under a number, as a PNG of one
//! byte a pixel, and then placed. Unlike sixel it is not part of the text:
//! writing on it does not take it away, and putting it down erases nothing.
//! So it is placed in rectangles that leave out the cells with text on them,
//! and deleted when it is to go.
//!
//! Every command asks for silence (`q=2`): an answer would arrive among the
//! keys.

use std::io::Write as _;

use ratatui::layout::Rect;

use super::Picture;

/// The most a command may carry, in base64, and the bytes that make it. Whole
/// threes, so only the last command's is padded.
const CHUNK: usize = 4096;
const CHUNK_OF: usize = CHUNK / 4 * 3;

/// The shortest and longest repeat deflate can name, and how far back.
const MATCH: std::ops::RangeInclusive<usize> = 3..=258;
const WINDOW: usize = 32768;

/// Add the bytes that give the terminal `picture` under `id`. One already
/// there under that number is replaced, and nothing is shown yet.
pub(super) fn transmit(picture: &Picture, id: u32, out: &mut Vec<u8>) {
    let png = png(picture);
    out.reserve(png.len() / 2 * 3);
    let mut parts = png.chunks(CHUNK_OF).enumerate().peekable();
    while let Some((i, part)) = parts.next() {
        out.extend(b"\x1b_G");
        if i == 0 {
            let _ = write!(out, "a=t,f=100,i={id},");
        }
        let _ = write!(out, "q=2,m={};", u8::from(parts.peek().is_some()));
        base64(part, out);
        out.extend(b"\x1b\\");
    }
}

/// Show the part of picture `id` that lies under `cells`, counted from the
/// picture's first cell, where the cursor stands. `cell` is a cell's size in
/// pixels, `n` tells this placing from the picture's others.
pub(super) fn place(id: u32, n: usize, cells: Rect, cell: (u16, u16), out: &mut Vec<u8>) {
    let of = |cells: u16, pixels: u16| u32::from(cells) * u32::from(pixels);
    let (x, w) = (of(cells.x, cell.0), of(cells.width, cell.0));
    let (y, h) = (of(cells.y, cell.1), of(cells.height, cell.1));
    let (c, r) = (cells.width, cells.height);
    // `C=1`: the cursor stays where it is, so nothing scrolls.
    let _ = write!(
        out,
        "\x1b_Ga=p,i={id},p={n},x={x},y={y},w={w},h={h},c={c},r={r},C=1,q=2\x1b\\"
    );
}

/// Take picture `id` off the screen. The terminal keeps it.
pub(super) fn unplace(id: u32, out: &mut Vec<u8>) {
    let _ = write!(out, "\x1b_Ga=d,d=i,i={id},q=2\x1b\\");
}

/// Take picture `id` off the screen and out of the terminal's memory.
pub(super) fn delete(id: u32, out: &mut Vec<u8>) {
    let _ = write!(out, "\x1b_Ga=d,d=I,i={id},q=2\x1b\\");
}

/// `picture` as a PNG with a palette.
fn png(picture: &Picture) -> Vec<u8> {
    let mut png = b"\x89PNG\r\n\x1a\n".to_vec();
    let mut head = Vec::new();
    head.extend((picture.width as u32).to_be_bytes());
    head.extend((picture.height as u32).to_be_bytes());
    // Eight bits an index into the palette, nothing interlaced.
    head.extend([8, 3, 0, 0, 0]);
    chunk(&mut png, b"IHDR", &head);
    chunk(&mut png, b"PLTE", &picture.colours.concat());
    let last = (picture.colours.len() - 1) as u8;
    let mut lines = Vec::with_capacity((picture.width + 1) * picture.height);
    for line in picture.pixels.chunks_exact(picture.width) {
        // Each line says how it is filtered: not at all.
        lines.push(0);
        lines.extend(line.iter().map(|&p| p.min(last)));
    }
    chunk(&mut png, b"IDAT", &zlib(&lines, picture.width + 1));
    chunk(&mut png, b"IEND", &[]);
    png
}

fn chunk(png: &mut Vec<u8>, kind: &[u8; 4], data: &[u8]) {
    png.extend((data.len() as u32).to_be_bytes());
    let from = png.len();
    png.extend(kind);
    png.extend(data);
    let crc = crc32(&png[from..]);
    png.extend(crc.to_be_bytes());
}

/// CRC-32 as PNG has it, eight bytes at a time.
fn crc32(data: &[u8]) -> u32 {
    /// What a byte does to the sum from each of eight places back.
    static TABLES: [[u32; 256]; 8] = {
        let mut t = [[0; 256]; 8];
        let mut n = 0;
        while n < 256 {
            let mut c = n as u32;
            let mut k = 0;
            while k < 8 {
                c = if c & 1 == 1 {
                    0xedb8_8320 ^ (c >> 1)
                } else {
                    c >> 1
                };
                k += 1;
            }
            t[0][n] = c;
            n += 1;
        }
        let mut i = 1;
        while i < 8 {
            let mut n = 0;
            while n < 256 {
                let c = t[i - 1][n];
                t[i][n] = t[0][(c & 0xff) as usize] ^ (c >> 8);
                n += 1;
            }
            i += 1;
        }
        t
    };
    let (eights, rest) = data.as_chunks::<8>();
    let c = eights.iter().fold(!0u32, |c, eight| {
        let n = u64::from_le_bytes(*eight) ^ u64::from(c);
        (0..8).fold(0, |sum, i| {
            sum ^ TABLES[7 - i][usize::from((n >> (8 * i)) as u8)]
        })
    });
    !rest
        .iter()
        .fold(c, |c, &b| TABLES[0][usize::from(c as u8 ^ b)] ^ (c >> 8))
}

/// Adler-32: `a` is the sum of the bytes and `b` the sum of every `a` on the
/// way, so a byte counts in `b` as often as there are bytes from it to the
/// end. Each of 32 columns is summed on its own and they are put together
/// after: additions only, which the compiler does side by side.
fn adler32(data: &[u8]) -> u32 {
    let (mut a, mut b) = (1u32, 0u32);
    // As many bytes as cannot overflow before the remainder is taken.
    for some in data.chunks(5552) {
        let (blocks, rest) = some.as_chunks::<32>();
        // Of each column: its sum, and the sum of that sum after every block.
        let (mut sums, mut after) = ([0u32; 32], [0u32; 32]);
        for block in blocks {
            for ((sum, after), &byte) in sums.iter_mut().zip(&mut after).zip(block) {
                *sum += u32::from(byte);
                *after += *sum;
            }
        }
        b += (some.len() - rest.len()) as u32 * a;
        // `after` counts a byte once a block to the end, 32 bytes each; the
        // `i` columns before its own in the first of them come off.
        for (i, (sum, after)) in (0..).zip(sums.iter().zip(&after)) {
            a += sum;
            b += 32 * after - i * sum;
        }
        for &byte in rest {
            a += u32::from(byte);
            b += a;
        }
        a %= 65521;
        b %= 65521;
    }
    b << 16 | a
}

/// How many bytes from `at` on are those from `back` bytes before, no more
/// than a repeat can name.
fn same(data: &[u8], at: usize, back: usize) -> usize {
    if back > at || back > WINDOW {
        return 0;
    }
    let most = (data.len() - at).min(*MATCH.end());
    let (here, there) = (&data[at..at + most], &data[at - back..][..most]);
    let mut n = 0;
    let eights = here.as_chunks::<8>().0.iter().zip(there.as_chunks::<8>().0);
    for (a, b) in eights {
        let differ = u64::from_le_bytes(*a) ^ u64::from_le_bytes(*b);
        if differ != 0 {
            return n + (differ.trailing_zeros() / 8) as usize;
        }
        n += 8;
    }
    let ends = here[n..].iter().zip(&there[n..]);
    n + ends.take_while(|(a, b)| a == b).count()
}

/// `data` as a zlib stream: one block in deflate's fixed codes, which looks
/// back one byte and one `line`. That is where a picture repeats itself,
/// along a line and from the line above.
fn zlib(data: &[u8], line: usize) -> Vec<u8> {
    let mut bits = Bits {
        out: Vec::with_capacity(data.len() / 4),
        held: 0,
        count: 0,
    };
    bits.out.extend([0x78, 0x01]);
    // The last block, in the fixed codes.
    bits.put(1, 1);
    bits.put(1, 2);
    let mut at = 0;
    while at < data.len() {
        let along = same(data, at, 1);
        // One as long as can be is not beaten from the line above.
        let above = if along == *MATCH.end() {
            0
        } else {
            same(data, at, line)
        };
        let (length, back) = if above > along {
            (above, line)
        } else {
            (along, 1)
        };
        if MATCH.contains(&length) {
            bits.repeat(length, back);
            at += length;
        } else {
            bits.symbol(u32::from(data[at]));
            at += 1;
        }
    }
    bits.symbol(256);
    let mut out = bits.end();
    out.extend(adler32(data).to_be_bytes());
    out
}

/// The fixed codes of the bytes, the end of a block and the lengths, each
/// turned round, since a code goes in from its high end, and with its size.
static CODES: [(u16, u8); 288] = {
    let mut codes = [(0, 0); 288];
    let mut s = 0;
    while s < 288 {
        let (code, bits): (u16, u8) = match s {
            0..=143 => (0x30 + s as u16, 8),
            144..=255 => (0x190 + s as u16 - 144, 9),
            256..=279 => (s as u16 - 256, 7),
            _ => (0xc0 + s as u16 - 280, 8),
        };
        codes[s] = (code.reverse_bits() >> (16 - bits), bits);
        s += 1;
    }
    codes
};

/// Deflate's bits, filling each byte from its low end.
struct Bits {
    out: Vec<u8>,
    held: u64,
    count: u32,
}

impl Bits {
    /// Up to 32 bits. Fewer than 32 are held between calls, so they fit.
    fn put(&mut self, value: u32, bits: u32) {
        self.held |= u64::from(value) << self.count;
        self.count += bits;
        if self.count >= 32 {
            self.out.extend((self.held as u32).to_le_bytes());
            self.held >>= 32;
            self.count -= 32;
        }
    }

    /// A byte, the end of the block, or the number of a length.
    fn symbol(&mut self, s: u32) {
        let (code, bits) = CODES[s as usize];
        self.put(u32::from(code), u32::from(bits));
    }

    /// `length` bytes again, from `back` bytes ago.
    fn repeat(&mut self, length: usize, back: usize) {
        // The shortest length and distance of each code. The bits that follow
        // a code say how far past it: none for the first few, then one more
        // for every four lengths or two distances.
        const LENGTHS: [u16; 29] = [
            3, 4, 5, 6, 7, 8, 9, 10, 11, 13, 15, 17, 19, 23, 27, 31, 35, 43, 51, 59, 67, 83, 99,
            115, 131, 163, 195, 227, 258,
        ];
        const BACKS: [u16; 30] = [
            1, 2, 3, 4, 5, 7, 9, 13, 17, 25, 33, 49, 65, 97, 129, 193, 257, 385, 513, 769, 1025,
            1537, 2049, 3073, 4097, 6145, 8193, 12289, 16385, 24577,
        ];
        let i = LENGTHS.partition_point(|&l| usize::from(l) <= length) - 1;
        self.symbol(257 + i as u32);
        // The last code is 258 alone.
        let more = if (8..28).contains(&i) { i / 4 - 1 } else { 0 };
        self.put((length - usize::from(LENGTHS[i])) as u32, more as u32);
        let i = BACKS.partition_point(|&b| usize::from(b) <= back) - 1;
        // Its code is its number in five bits, from the high end.
        self.put(u32::from((i as u8).reverse_bits() >> 3), 5);
        let more = (i / 2).saturating_sub(1);
        self.put((back - usize::from(BACKS[i])) as u32, more as u32);
    }

    fn end(mut self) -> Vec<u8> {
        let left = self.count.div_ceil(8) as usize;
        self.out.extend(&self.held.to_le_bytes()[..left]);
        self.out
    }
}

fn base64(data: &[u8], out: &mut Vec<u8>) {
    const OF: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
    out.reserve(data.len().div_ceil(3) * 4);
    let four = |a: u8, b: u8, c: u8| {
        let n = u32::from_be_bytes([0, a, b, c]);
        [18, 12, 6, 0].map(|at| OF[(n >> at & 63) as usize])
    };
    let (threes, rest) = data.as_chunks::<3>();
    for &[a, b, c] in threes {
        out.extend(four(a, b, c));
    }
    // What is left over is padded to four.
    match *rest {
        [a] => {
            let [p, q, ..] = four(a, 0, 0);
            out.extend([p, q, b'=', b'=']);
        }
        [a, b] => {
            let [p, q, r, _] = four(a, b, 0);
            out.extend([p, q, r, b'=']);
        }
        _ => {}
    }
}

/// What a terminal makes of the bytes, written from the formats and not from
/// the encoder.
#[cfg(test)]
pub(super) mod read {
    /// A command: its keys and its payload. `bytes` begins at its `ESC _ G`.
    pub(crate) fn command(bytes: &str) -> (std::collections::HashMap<&str, &str>, &str, &str) {
        let body = bytes.strip_prefix("\x1b_G").expect("a command");
        let (body, rest) = body.split_once("\x1b\\").expect("its end");
        let (keys, payload) = body.split_once(';').unwrap_or((body, ""));
        let keys = keys
            .split(',')
            .map(|k| k.split_once('=').expect("a value"))
            .collect();
        (keys, payload, rest)
    }

    pub(crate) fn base64(text: &str) -> Vec<u8> {
        assert_eq!(text.len() % 4, 0);
        let (mut out, mut held, mut bits) = (Vec::new(), 0u32, 0);
        for c in text.bytes().take_while(|&c| c != b'=') {
            let six = match c {
                b'A'..=b'Z' => c - b'A',
                b'a'..=b'z' => c - b'a' + 26,
                b'0'..=b'9' => c - b'0' + 52,
                b'+' => 62,
                b'/' => 63,
                _ => panic!("{c} is no base64"),
            };
            held = held << 6 | u32::from(six);
            bits += 6;
            if bits >= 8 {
                bits -= 8;
                out.push((held >> bits) as u8);
            }
        }
        out
    }

    /// A zlib stream of one block in the fixed codes.
    pub(crate) fn inflate(data: &[u8]) -> Vec<u8> {
        assert_eq!(u16::from_be_bytes([data[0], data[1]]) % 31, 0);
        let mut at = 16;
        let mut bit = || {
            let b = data[at / 8] >> (at % 8) & 1;
            at += 1;
            u32::from(b)
        };
        let mut low = |n: u32| (0..n).fold(0, |v, i| v | bit() << i);
        assert_eq!((low(1), low(2)), (1, 1), "the last block, fixed codes");
        let mut out: Vec<u8> = Vec::new();
        loop {
            let mut code = 0;
            let mut length = 0;
            let symbol = loop {
                code = code << 1 | low(1);
                length += 1;
                match (length, code) {
                    (7, 0..=23) => break 256 + code,
                    (8, 0x30..=0xbf) => break code - 0x30,
                    (8, 0xc0..=0xc7) => break 280 + code - 0xc0,
                    (9, 0x190..=0x1ff) => break 144 + code - 0x190,
                    _ => assert!(length < 9, "no such code"),
                }
            };
            match symbol {
                0..=255 => out.push(symbol as u8),
                256 => break,
                _ => {
                    let i = symbol - 257;
                    let (mut length, more) = match i {
                        0..=7 => (3 + i, 0),
                        28 => (258, 0),
                        _ => {
                            let more = i / 4 - 1;
                            (3 + ((4 + i % 4) << more), more)
                        }
                    };
                    length += low(more);
                    let i = (0..5).fold(0, |v, _| v << 1 | low(1));
                    let (mut back, more) = match i {
                        0..=3 => (1 + i, 0),
                        _ => {
                            let more = i / 2 - 1;
                            (1 + ((2 + i % 2) << more), more)
                        }
                    };
                    back += low(more);
                    for _ in 0..length {
                        out.push(out[out.len() - back as usize]);
                    }
                }
            }
        }
        let sum = u32::from_be_bytes(data[data.len() - 4..].try_into().unwrap());
        assert_eq!(sum, super::adler32(&out));
        out
    }

    /// A PNG's size, palette and pixels.
    pub(crate) fn png(png: &[u8]) -> (usize, usize, Vec<[u8; 3]>, Vec<u8>) {
        let mut rest = png.strip_prefix(b"\x89PNG\r\n\x1a\n").expect("a PNG");
        let mut found = Vec::new();
        while !rest.is_empty() {
            let n = u32::from_be_bytes(rest[..4].try_into().unwrap()) as usize;
            let (body, crc) = (&rest[4..8 + n], &rest[8 + n..12 + n]);
            assert_eq!(crc, super::crc32(body).to_be_bytes());
            found.push((&body[..4], &body[4..]));
            rest = &rest[12 + n..];
        }
        let kinds: Vec<_> = found.iter().map(|f| f.0).collect();
        assert_eq!(kinds, [b"IHDR", b"PLTE", b"IDAT", b"IEND"]);
        let head = found[0].1;
        let wide = u32::from_be_bytes(head[..4].try_into().unwrap()) as usize;
        let high = u32::from_be_bytes(head[4..8].try_into().unwrap()) as usize;
        assert_eq!(head[8..], [8, 3, 0, 0, 0]);
        let palette = found[1]
            .1
            .chunks(3)
            .map(|c| c.try_into().unwrap())
            .collect();
        let lines = inflate(found[2].1);
        assert_eq!(lines.len(), (wide + 1) * high);
        let mut pixels = Vec::new();
        for line in lines.chunks(wide + 1) {
            assert_eq!(line[0], 0, "no filter");
            pixels.extend(&line[1..]);
        }
        (wide, high, palette, pixels)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn sent(p: &Picture) -> String {
        let mut out = Vec::new();
        transmit(p, 7, &mut out);
        String::from_utf8(out).unwrap()
    }

    /// The pieces put together, each checked against the protocol.
    fn received(p: &Picture) -> (usize, usize, Vec<[u8; 3]>, Vec<u8>) {
        let sent = sent(p);
        let (mut rest, mut data, mut more) = (sent.as_str(), String::new(), "1");
        let mut first = true;
        while !rest.is_empty() {
            let (keys, payload, after) = read::command(rest);
            assert_eq!(more, "1", "nothing follows the last piece");
            assert_eq!(keys["q"], "2", "or the answer is read as keys");
            if first {
                assert_eq!((keys["a"], keys["f"], keys["i"]), ("t", "100", "7"));
            } else {
                assert_eq!(keys.len(), 2);
            }
            more = keys["m"];
            assert!(payload.len() <= CHUNK);
            assert!(more == "0" || payload.len().is_multiple_of(4));
            data.push_str(payload);
            (rest, first) = (after, false);
        }
        assert_eq!(more, "0");
        read::png(&read::base64(&data))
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

    fn assert_arrives(p: &Picture) {
        let (wide, high, palette, pixels) = received(p);
        assert_eq!((wide, high), (p.width, p.height));
        assert_eq!(palette, p.colours);
        assert!(pixels == p.pixels, "{wide} x {high}");
    }

    #[test]
    fn what_is_sent_reads_back_as_the_same_picture() {
        assert_arrives(&noise(97, 60, 64));
        // The codes of nine bits, and more pieces than one.
        assert_arrives(&noise(211, 97, 256));
        assert_arrives(&noise(1, 1, 1));
    }

    #[test]
    fn repeats_of_every_length_and_distance_come_back() {
        // The last is longer than deflate looks back.
        for width in [1, 2, 3, 4, 17, 258, 259, 1000, 5000, 32_778] {
            assert_arrives(&Picture::new(width, 9, greys(2)).unwrap());
            // Lines that repeat and do not repeat along themselves.
            let mut p = noise(width, 9, 200);
            let first = p.pixels[..width].to_vec();
            for y in 1..9 {
                p.line_mut(y).unwrap().copy_from_slice(&first);
            }
            assert_arrives(&p);
        }
        for run in 1..=300 {
            let mut p = noise(600, 1, 200);
            p.line_mut(0).unwrap()[1..1 + run].fill(3);
            assert_arrives(&p);
        }
    }

    #[test]
    fn what_repeats_is_packed() {
        let flat = Picture::new(1260, 600, greys(2)).unwrap();
        assert!(sent(&flat).len() < 8_000, "{}", sent(&flat).len());
        // A waterfall's rows: noise along the line, four lines the same.
        let mut fall = noise(1260, 600, 64);
        for y in 0..600 {
            let above = fall.pixels[(y / 4 * 4) * 1260..][..1260].to_vec();
            fall.line_mut(y).unwrap().copy_from_slice(&above);
        }
        assert!(sent(&fall).len() < 1260 * 600 / 2, "{}", sent(&fall).len());
    }

    #[test]
    fn an_index_past_the_colours_is_drawn_in_the_last() {
        let mut p = Picture::new(2, 1, greys(3)).unwrap();
        p.line_mut(0).unwrap().copy_from_slice(&[1, 200]);
        assert_eq!(received(&p).3, [1, 2]);
    }

    #[test]
    fn the_sums_are_the_ones_others_get() {
        assert_eq!(crc32(b"IEND"), 0xae42_6082);
        assert_eq!(crc32(b"123456789"), 0xcbf4_3926);
        let fox = b"The quick brown fox jumps over the lazy dog";
        assert_eq!(crc32(fox), 0x414f_a339);
        assert_eq!(adler32(b"Wikipedia"), 0x11e6_0398);
        assert_eq!(adler32(fox), 0x5bdc_0fda);
        // Against the sum taken plainly: bytes that all differ, so a column in
        // the wrong place shows, and the largest, so an overflow does.
        let varied: Vec<u8> = (0..20_000u32).map(|i| (i * 7 + i / 251) as u8).collect();
        for data in [&varied[..31], &varied[..33], &varied, &[255; 100_000]] {
            let (a, b) = data.iter().fold((1u32, 0u32), |(a, b), &x| {
                let a = (a + u32::from(x)) % 65521;
                (a, (b + a) % 65521)
            });
            assert_eq!(adler32(data), b << 16 | a, "{}", data.len());
        }
    }

    #[test]
    fn a_placing_names_its_part_of_the_picture_in_pixels() {
        let mut out = Vec::new();
        place(3, 2, Rect::new(4, 1, 5, 2), (7, 17), &mut out);
        assert_eq!(
            String::from_utf8(out).unwrap(),
            "\x1b_Ga=p,i=3,p=2,x=28,y=17,w=35,h=34,c=5,r=2,C=1,q=2\x1b\\"
        );
    }
}
