// SPDX-License-Identifier: GPL-3.0-or-later

use crate::controllers::{KEYBOARD, device_label};

pub(crate) const ROWS: usize = 4;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Notice { Ready, AddRequested, RemoveRequested, Unsupported, ConnectP1, OtherPad, RemoveFirst }

impl Notice {
    pub(crate) fn label(self) -> &'static str {
        match self {
            Self::Ready => "Select devices and add P2 in free roam.",
            Self::AddRequested => "Add requested; check game / ScriptHook log.",
            Self::RemoveRequested => "Remove requested; verify P2 disappeared.",
            Self::Unsupported => "Prototype: P1 XInput + P2 keyboard only.",
            Self::ConnectP1 => "Connect the selected P1 controller.",
            Self::OtherPad => "Disconnect other XInput pads for isolation.",
            Self::RemoveFirst => "Remove P2 before changing devices.",
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct Menu {
    pub open: bool,
    pub row: usize,
    pub slots: [u8; 4],
    pub command: u16,
    pub notice: Notice,
    requested_active: bool,
}

impl Menu {
    pub(crate) fn new(mut slots: [u8; 4]) -> Self {
        // The current native story prototype implements P1/P2 only.
        slots[2..].fill(0);
        if slots[0] == 0 { slots[0] = if slots[1] == 1 { 2 } else { 1 }; }
        if slots[1] == 0 { slots[1] = if slots[0] == KEYBOARD { 1 } else { KEYBOARD }; }
        Self { open: false, row: 0, slots, command: 0, notice: Notice::Ready, requested_active: false }
    }

    pub(crate) fn move_row(&mut self, delta: i32) {
        self.row = (self.row as i32 + delta).rem_euclid(ROWS as i32) as usize;
    }

    pub(crate) fn change_device(&mut self, delta: i32) {
        if self.row > 1 { return; }
        if self.requested_active { self.notice = Notice::RemoveFirst; return; }
        let other = self.slots[1 - self.row];
        let mut candidate = self.slots[self.row];
        for _ in 0..=KEYBOARD {
            candidate = (i32::from(candidate) + delta).rem_euclid(i32::from(KEYBOARD) + 1) as u8;
            if (candidate == 0 && self.row == 1) || (candidate != 0 && candidate != other) {
                self.slots[self.row] = candidate;
                self.notice = Notice::Ready;
                return;
            }
        }
    }

    fn request(&mut self, add: bool) {
        // A nonzero sequence in bits 1..15, desired state in bit 0.
        let serial = (self.command >> 1) % 32767 + 1;
        self.command = (serial << 1) | u16::from(add);
        self.requested_active = add;
        self.notice = if add { Notice::AddRequested } else { Notice::RemoveRequested };
    }

    pub(crate) fn activate(&mut self, connected: [bool; 4]) {
        match self.row {
            0 | 1 => self.change_device(1),
            2 => {
                if !(1..=4).contains(&self.slots[0]) || self.slots[1] != KEYBOARD {
                    self.notice = Notice::Unsupported;
                } else if !connected[usize::from(self.slots[0] - 1)] {
                    self.notice = Notice::ConnectP1;
                } else if connected.iter().filter(|&&present| present).count() != 1 {
                    self.notice = Notice::OtherPad;
                } else {
                    self.request(true);
                    self.open = false;
                }
            }
            3 => { self.request(false); self.open = false; }
            _ => {}
        }
    }

    pub(crate) fn entries(self) -> [String; ROWS] {
        [format!("Player 1 device  < {} >", device_label(self.slots[0])),
         format!("Player 2 device  < {} >", device_label(self.slots[1])),
         "Add P2 / horizontal split-screen".into(), "Remove P2 / restore single view".into()]
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn menu_never_assigns_the_same_nonzero_device_twice() {
        let mut menu = Menu::new([1, KEYBOARD, 0, 0]);
        for row in 0..2 {
            menu.row = row;
            for _ in 0..20 {
                menu.change_device(1);
                assert!(menu.slots[1] == 0 || menu.slots[0] != menu.slots[1]);
                assert_ne!(menu.slots[0], 0);
            }
        }
    }

    #[test]
    fn spawn_requires_isolated_supported_devices_and_retries_are_distinct() {
        let mut menu = Menu::new([1, KEYBOARD, 0, 0]);
        menu.row = 2;
        menu.activate([false; 4]);
        assert_eq!(menu.notice, Notice::ConnectP1);
        assert_eq!(menu.command, 0);
        menu.activate([true, true, false, false]);
        assert_eq!(menu.notice, Notice::OtherPad);
        menu.activate([true, false, false, false]);
        let first = menu.command;
        assert_eq!(first & 1, 1);
        menu.activate([true, false, false, false]);
        assert_ne!(menu.command, first);
        menu.row = 0;
        menu.change_device(1);
        assert_eq!(menu.notice, Notice::RemoveFirst);
        menu.row = 3;
        menu.activate([false; 4]);
        assert_eq!(menu.command & 1, 0);
        assert_ne!(menu.command, 0);
        menu.slots = [KEYBOARD, 1, 0, 0];
        menu.row = 2;
        menu.activate([true, false, false, false]);
        assert_eq!(menu.notice, Notice::Unsupported);
    }
}
