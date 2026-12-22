// SPDX-License-Identifier: MIT
// Copyright (c) 2026 Henneberg - Systemdesign

//! The picture on the screen, from the screenshots of the remote front panel.
//!
//! A screenshot is what has changed since the one before: a rectangle of
//! pixels, coded as runs, and after that possibly the colors of the lights.

use std::sync::Arc;

use base64::{Engine, prelude::BASE64_STANDARD};

pub const WIDTH: usize = 1280;
pub const HEIGHT: usize = 800;

/// Red, green and blue. Black is off for lights.
pub type Color = [u8; 3];

/// What is shown, for the front.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct Screen {
    /// URL that contains the picture. Empty until there is one.
    pub url: Arc<str>,
    /// For each of [`crate::layout::LIGHTS`].
    pub lights: Vec<Color>,
    pub access: Access,
}

/// Whether the application may operate the oscilloscope.
#[derive(Debug, Clone, PartialEq, Default)]
pub enum Access {
    #[default]
    Connecting,
    Granted,
    /// Somebody else uses the remote front panel, from this address.
    Busy(String),
    /// The web interface cannot be used, for this reason.
    Unavailable(String),
}

/// The whole screen, put together from screenshots.
pub struct Picture {
    /// `0x00RRGGBB`
    pixels: Vec<u32>,
}

impl Default for Picture {
    fn default() -> Self {
        Self {
            pixels: vec![0; WIDTH * HEIGHT],
        }
    }
}

/// What a screenshot changed.
#[derive(Debug, PartialEq)]
pub struct Change {
    pub pixels: bool,
    /// If the screenshot has them, as many as asked for.
    pub lights: Option<Vec<Color>>,
}

impl Picture {
    /// Returns `None` if the screenshot is not valid.
    pub fn apply(&mut self, data: &[u8], lights: usize) -> Option<Change> {
        // Nothing has changed.
        if data.len() < 8 {
            return Some(Change {
                pixels: false,
                lights: None,
            });
        }
        let u16_at = |at: usize| usize::from(u16::from_le_bytes([data[at], data[at + 1]]));
        let (left, top, width, height) = (u16_at(0), u16_at(2), u16_at(4), u16_at(6));
        if width == 0 || height == 0 || left + width > WIDTH || top + height > HEIGHT {
            return None;
        }
        let mut runs = Runs { data, at: 8 };
        // Alpha in the top byte, 0 for pixels that stay as they are.
        let mut area = vec![0_u32; width * height];
        let mut palette = vec![0_u32];
        for y in 0..height {
            let mut x = 0;
            while x < width {
                let (kind, value) = runs.next()?;
                let row = y * width;
                match kind {
                    // Copies from the line above.
                    0 if y > 0 => {
                        let count = value as usize;
                        let range = x..(x + count).min(width);
                        for x in range {
                            area[row + x] = area[row - width + x];
                        }
                        x += count;
                    }
                    // Repeats the pixel before.
                    1 if x > 0 => {
                        let count = value as usize;
                        let pixel = area[row + x - 1];
                        for x in x..(x + count).min(width) {
                            area[row + x] = pixel;
                        }
                        x += count;
                    }
                    2 => {
                        area[row + x] = *palette.get(value as usize)?;
                        x += 1;
                    }
                    3 => {
                        area[row + x] = value;
                        palette.push(value);
                        x += 1;
                    }
                    _ => return None,
                }
            }
        }
        let mut changed = false;
        for (index, pixel) in area.into_iter().enumerate() {
            if pixel >> 24 != 0 {
                let target = &mut self.pixels[(top + index / width) * WIDTH + left + index % width];
                changed |= *target != pixel & 0xff_ffff;
                *target = pixel & 0xff_ffff;
            }
        }
        let rest = &data[runs.at..];
        let lights = (lights > 0 && rest.len() >= 4 * lights).then(|| {
            rest.chunks(4)
                .take(lights)
                .map(|bgr| [bgr[2], bgr[1], bgr[0]])
                .collect()
        });
        Some(Change {
            pixels: changed,
            lights,
        })
    }

    pub fn pixel(&self, x: usize, y: usize) -> Color {
        let [_, r, g, b] = self.pixels[y * WIDTH + x].to_be_bytes();
        [r, g, b]
    }

    /// As PNG in a data URL.
    pub fn url(&self) -> Arc<str> {
        let rgb: Vec<u8> = self
            .pixels
            .iter()
            .flat_map(|pixel| {
                let [_, r, g, b] = pixel.to_be_bytes();
                [r, g, b]
            })
            .collect();
        let mut png = Vec::new();
        let mut encoder = png::Encoder::new(&mut png, WIDTH as u32, HEIGHT as u32);
        encoder.set_color(png::ColorType::Rgb);
        encoder.set_compression(png::Compression::Fast);
        let written = encoder
            .write_header()
            .and_then(|mut writer| writer.write_image_data(&rgb));
        if let Err(e) = written {
            tracing::warn!("RTB2004: the screen cannot be shown: {e}");
            return "".into();
        }
        let mut url = String::from("data:image/png;base64,");
        BASE64_STANDARD.encode_string(&png, &mut url);
        url.into()
    }
}

/// Reads the codes of a screenshot: the lowest two bits are the kind, the next
/// two say how the value follows.
struct Runs<'a> {
    data: &'a [u8],
    at: usize,
}

impl Runs<'_> {
    fn next(&mut self) -> Option<(u8, u32)> {
        let first = *self.data.get(self.at)?;
        let bytes = match (first >> 2) & 3 {
            0 => {
                self.at += 1;
                return Some((first & 3, u32::from(first >> 4)));
            }
            1 => 1,
            2 => 2,
            _ => 4,
        };
        let value = self.data.get(self.at + 1..self.at + 1 + bytes)?;
        self.at += 1 + bytes;
        let value = value
            .iter()
            .rev()
            .fold(0, |value, byte| (value << 8) | u32::from(*byte));
        Some((first & 3, value))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Screenshots of a real oscilloscope: the whole screen, and two changes.
    const FRAMES: [&[u8]; 3] = [
        include_bytes!("../tests/data/frame0.bin"),
        include_bytes!("../tests/data/frame1.bin"),
        include_bytes!("../tests/data/frame2.bin"),
    ];

    #[test]
    fn whole_screen_and_changes() {
        let mut picture = Picture::default();
        let first = picture.apply(FRAMES[0], 18).unwrap();
        assert!(first.pixels);
        let lights = first.lights.unwrap();
        assert_eq!(lights.len(), 18);
        // RUN/STOP is green, CH1 yellow, TRIGGERED off.
        assert_eq!(lights[1], [0, 255, 0]);
        assert_eq!(lights[5], [254, 254, 0]);
        assert_eq!(lights[0], [0, 0, 0]);
        // The label of channel 1 at the bottom left is yellow, the grid black.
        assert_eq!(picture.pixel(10, 775), [255, 243, 0]);
        assert_eq!(picture.pixel(700, 300), [0, 0, 0]);
        for frame in &FRAMES[1..] {
            let change = picture.apply(frame, 18).unwrap();
            assert_eq!(change.lights, None);
        }
        assert!(picture.url().starts_with("data:image/png;base64,iVBOR"));
    }

    #[test]
    fn nothing_changed() {
        let unchanged = Change {
            pixels: false,
            lights: None,
        };
        assert_eq!(Picture::default().apply(&[], 18), Some(unchanged));
    }

    #[test]
    fn small_pictures() {
        let mut picture = Picture::default();
        // 3 by 2 at 10, 20: a new color, repeated twice, then the line above.
        let data = [
            10,
            0,
            20,
            0,
            3,
            0,
            2,
            0, //
            3 | 3 << 2,
            0x56,
            0x34,
            0x12,
            0xff,       //
            1 | 2 << 4, //
            3 << 4,
        ];
        let change = picture.apply(&data, 0).unwrap();
        assert!(change.pixels);
        for (x, y) in [(10, 20), (12, 20), (11, 21), (12, 21)] {
            assert_eq!(picture.pixel(x, y), [0x12, 0x34, 0x56], "{x} {y}");
        }
        assert_eq!(picture.pixel(13, 20), [0, 0, 0]);
        // From the palette, with the value in the next byte.
        let data = [
            0,
            0,
            0,
            0,
            2,
            0,
            1,
            0,
            3 | 3 << 2,
            0,
            0,
            0xff,
            0xff,
            2 | 1 << 2,
            1,
        ];
        picture.apply(&data, 0).unwrap();
        assert_eq!(picture.pixel(1, 0), [0xff, 0, 0]);
    }

    #[test]
    fn invalid_ones_are_rejected() {
        let mut picture = Picture::default();
        // Outside the screen, and empty.
        assert_eq!(picture.apply(&[0, 5, 0, 0, 1, 0, 1, 0, 3], 0), None);
        assert_eq!(picture.apply(&[0, 0, 0, 0, 0, 0, 1, 0], 0), None);
        // Copying from a line above the first, ending early.
        assert_eq!(picture.apply(&[0, 0, 0, 0, 1, 0, 1, 0, 1 << 4], 0), None);
        assert_eq!(
            picture.apply(&[0, 0, 0, 0, 2, 0, 1, 0, 1 << 4 | 3], 0),
            None
        );
    }
}
