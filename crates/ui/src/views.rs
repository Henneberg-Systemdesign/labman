// SPDX-License-Identifier: MIT
// Copyright (c) 2026 Henneberg - Systemdesign

/// Left, top, width and height in a drawing.
pub type Area = [i32; 4];

/// What can be seen of the drawing of an instrument.
pub struct Views {
    pub front: Area,
    /// Left when the instrument is collapsed.
    pub display: Area,
}

impl Views {
    /// For the attribute `view_box` of the `svg` element.
    pub fn view_box(&self, collapsed: bool) -> String {
        let area = if collapsed { self.display } else { self.front };
        area.map(|n| n.to_string()).join(" ")
    }

    /// For the attribute `style` of the `svg` element. Tells the application
    /// which part of the front is visible, so that the display keeps its size.
    pub fn style(&self, collapsed: bool) -> String {
        let part = |i: usize| {
            if collapsed {
                f64::from(self.display[i]) / f64::from(self.front[i])
            } else {
                1.0
            }
        };
        format!(
            "--part-width: {:.4}; --part-height: {:.4}",
            part(2),
            part(3)
        )
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn collapsed_shows_only_the_display() {
        let views = Views {
            front: [-2, 0, 400, 800],
            display: [50, 60, 300, 200],
        };
        assert_eq!(views.view_box(false), "-2 0 400 800");
        assert_eq!(views.view_box(true), "50 60 300 200");
        assert_eq!(
            views.style(false),
            "--part-width: 1.0000; --part-height: 1.0000"
        );
        assert_eq!(
            views.style(true),
            "--part-width: 0.7500; --part-height: 0.2500"
        );
    }
}
