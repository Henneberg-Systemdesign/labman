// SPDX-License-Identifier: MIT
// Copyright (c) 2026 Henneberg - Systemdesign

//! The picture on the screen of the oscilloscope.

use std::sync::Arc;

use base64::{Engine, prelude::BASE64_STANDARD};

const WIDTH: usize = 640;
/// Screen dumps may have additional lines with a logo above that.
const HEIGHT: usize = 480;

/// What the vertical controls refer to.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Active {
    /// 1 or 2
    Channel(usize),
    Math,
}

#[derive(Debug, Clone, PartialEq)]
pub struct Screen {
    /// URL that contains the picture.
    pub url: Arc<str>,
    /// Remains the last one while the screen does not show it.
    pub active: Active,
    /// The short menu for `active` is shown, not some other menu that was
    /// opened with the keys of the oscilloscope.
    pub short_menu: bool,
}

impl Default for Screen {
    fn default() -> Self {
        Self {
            url: "".into(),
            active: Active::Channel(1),
            short_menu: false,
        }
    }
}

/// A screen dump, which must be a bitmap of 8 bits per pixel with run-length
/// encoding.
pub(crate) struct Dump {
    /// Bitmap with what is really on the screen.
    bitmap: Vec<u8>,
    pub active: Option<Active>,
}

impl Dump {
    pub fn parse(mut data: Vec<u8>) -> Option<Self> {
        let u32_at = |offset: usize| {
            let bytes = data.get(offset..offset + 4)?;
            Some(u32::from_le_bytes(bytes.try_into().ok()?) as usize)
        };
        let pixels = u32_at(10)?;
        let palette = 14 + u32_at(14)?;
        let (width, height) = (u32_at(18)?, u32_at(22)?);
        // One plane with 8 bits, and compression.
        let format = (u32_at(26)?, u32_at(30)?);
        if !data.starts_with(b"BM") || width != WIDTH || height < HEIGHT || format != (0x80001, 1) {
            return None;
        }
        let color = |index: u8| {
            let offset = palette + 4 * usize::from(index);
            let bgr = data.get(offset..offset + 3)?;
            Some((bgr[2], bgr[1], bgr[0]))
        };

        // The name of the channel is written above its short menu, in its
        // color. Menus for something else have their name further to the left.
        let mut active = None;
        // Lines are stored from the bottom, so the logo would come last.
        let end = runs(data.get(pixels..)?, |x, line, index| {
            let y = (HEIGHT - 1).wrapping_sub(line);
            if (620..WIDTH).contains(&x) && (10..52).contains(&y) {
                active = match color(index) {
                    Some((255, 255, 0)) => Some(Active::Channel(1)),
                    Some((0, 255, 255)) => Some(Active::Channel(2)),
                    Some((255, 0, 0)) => Some(Active::Math),
                    _ => active,
                };
            }
        })?;

        data.truncate(pixels + end);
        data.extend([0, 1]);
        let size = data.len();
        for (offset, value) in [(2, size), (22, HEIGHT), (34, size - pixels)] {
            data[offset..offset + 4].copy_from_slice(&(value as u32).to_le_bytes());
        }
        Some(Self {
            bitmap: data,
            active,
        })
    }

    pub fn url(&self) -> Arc<str> {
        let mut url = String::from("data:image/bmp;base64,");
        BASE64_STANDARD.encode_string(&self.bitmap, &mut url);
        url.into()
    }
}

/// Calls `pixel` with x, number of the line and value. Returns where the data
/// of the first [`HEIGHT`] lines ends.
fn runs(data: &[u8], mut pixel: impl FnMut(usize, usize, u8)) -> Option<usize> {
    let (mut x, mut line, mut at) = (0, 0, 0);
    while line < HEIGHT {
        let (count, value) = (*data.get(at)?, *data.get(at + 1)?);
        match (count, value) {
            (0, 0) => (x, line) = (0, line + 1),
            (0, 1) => return Some(at),
            // Skips pixels, which is of no use for a picture without holes.
            (0, 2) => return None,
            (0, count) => {
                let count = usize::from(count);
                for (i, value) in data.get(at + 2..at + 2 + count)?.iter().enumerate() {
                    pixel(x + i, line, *value);
                }
                x += count;
                at += count.next_multiple_of(2);
            }
            (count, value) => {
                let count = usize::from(count);
                (x..x + count).for_each(|x| pixel(x, line, value));
                x += count;
            }
        }
        at += 2;
    }
    Some(at)
}
