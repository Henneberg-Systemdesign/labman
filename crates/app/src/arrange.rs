// SPDX-License-Identifier: MIT
// Copyright (c) 2026 Henneberg - Systemdesign

//! Order and size of the instruments on the bench, and which of them only show
//! their display. Changed with the mouse and the key C.

use std::collections::{HashMap, HashSet};

use dioxus::prelude::*;
use labman_core::{Candidate, DeviceEntry};
use serde::Deserialize;
use tokio::sync::watch;

/// Where everything seen so far belongs. Also has what is unplugged, so that
/// it returns to its place.
pub struct Order<T = Candidate>(Vec<T>);

// Derived, it would require `T: Default`.
impl<T> Default for Order<T> {
    fn default() -> Self {
        Self(Vec::new())
    }
}

impl<T: PartialEq + Clone> Order<T> {
    /// Append what is not known yet.
    pub fn add<'a>(&mut self, items: impl IntoIterator<Item = &'a T>)
    where
        T: 'a,
    {
        for item in items {
            if !self.0.contains(item) {
                self.0.push(item.clone());
            }
        }
    }

    pub fn position(&self, item: &T) -> Option<usize> {
        self.0.iter().position(|i| i == item)
    }

    /// Put `moved` in the place of `target`. Those in between, including
    /// `target`, close the gap.
    fn take_place(&mut self, moved: &T, target: &T) {
        if let (Some(from), Some(to)) = (self.position(moved), self.position(target)) {
            let item = self.0.remove(from);
            self.0.insert(to, item);
        }
    }
}

/// Size of an instrument, in steps from the normal one.
#[derive(Clone, Copy, Default)]
pub struct Size(i32);

impl Size {
    const LIMIT: i32 = 10;

    fn resize(&mut self, steps: i32) {
        self.0 = self
            .0
            .saturating_add(steps)
            .clamp(-Self::LIMIT, Self::LIMIT);
    }

    /// Factor to the normal size.
    pub fn scale(self) -> f64 {
        1.1_f64.powi(self.0)
    }
}

/// Like [`Order`], this remembers what is unplugged.
pub type Sizes = HashMap<Candidate, Size>;

/// Instruments that only show their display. Remembers what is unplugged, too.
/// Clones belong together. Also changed by scripts, which run in another thread.
#[derive(Clone, Default)]
pub struct Collapsed(watch::Sender<HashSet<Candidate>>);

impl Collapsed {
    pub fn set(&self, candidate: &Candidate, collapsed: bool) {
        self.0.send_if_modified(|all| {
            if collapsed {
                all.insert(candidate.clone())
            } else {
                all.remove(candidate)
            }
        });
    }

    fn toggle(&self, candidate: &Candidate) {
        let collapsed = self.0.borrow().contains(candidate);
        self.set(candidate, !collapsed);
    }

    pub fn subscribe(&self) -> watch::Receiver<HashSet<Candidate>> {
        self.0.subscribe()
    }
}

/// Sent by the script, with device ids.
#[derive(Deserialize)]
#[serde(rename_all = "lowercase")]
enum Action {
    Drop(u64, u64),
    Resize(u64, i32),
    /// Or expand, if it is collapsed.
    Collapse(u64),
}

/// Follow the user dragging, resizing and collapsing instruments, which must
/// have the class `instrument` and their device id as `data-id`.
pub async fn arrange(
    devices: Signal<Vec<DeviceEntry>>,
    mut order: Signal<Order>,
    mut sizes: Signal<Sizes>,
    collapsed: Collapsed,
) {
    let mut actions = document::eval(include_str!("arrange.js"));
    loop {
        let action = actions.recv::<Action>().await;
        let devices = devices.peek();
        // Nothing if it was unplugged in the meantime.
        let find = |id| devices.iter().find(|d| d.id == id).map(|d| &d.candidate);
        match action {
            Ok(Action::Drop(moved, target)) => {
                if let (Some(moved), Some(target)) = (find(moved), find(target)) {
                    order.write().take_place(moved, target);
                }
            }
            Ok(Action::Resize(id, steps)) => {
                if let Some(candidate) = find(id) {
                    let mut sizes = sizes.write();
                    sizes.entry(candidate.clone()).or_default().resize(steps);
                }
            }
            Ok(Action::Collapse(id)) => {
                if let Some(candidate) = find(id) {
                    collapsed.toggle(candidate);
                }
            }
            Err(e) => {
                tracing::warn!("instruments cannot be rearranged: {e}");
                break;
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn order(items: &str) -> Order<char> {
        Order(items.chars().collect())
    }

    fn moved(moved: char, target: char) -> String {
        let mut order = order("abcd");
        order.take_place(&moved, &target);
        order.0.iter().collect()
    }

    #[test]
    fn moved_takes_place_of_target() {
        assert_eq!(moved('a', 'c'), "bcad");
        assert_eq!(moved('d', 'b'), "adbc");
        assert_eq!(moved('b', 'c'), "acbd");
        assert_eq!(moved('c', 'b'), "acbd");
        assert_eq!(moved('a', 'd'), "bcda");
    }

    #[test]
    fn unknown_or_same_changes_nothing() {
        assert_eq!(moved('a', 'a'), "abcd");
        assert_eq!(moved('x', 'a'), "abcd");
        assert_eq!(moved('a', 'x'), "abcd");
    }

    #[test]
    fn size_is_limited_and_returns_to_normal() {
        let mut size = Size::default();
        assert_eq!(size.scale(), 1.0);
        size.resize(100);
        assert!((2.5..2.7).contains(&size.scale()));
        size.resize(-Size::LIMIT);
        assert_eq!(size.scale(), 1.0);
        size.resize(-100);
        assert!((0.3..0.4).contains(&size.scale()));
    }

    #[test]
    fn known_items_keep_their_place() {
        let mut order = order("ba");
        order.add(&['a', 'c', 'b']);
        assert_eq!(order.0, ['b', 'a', 'c']);
    }
}
