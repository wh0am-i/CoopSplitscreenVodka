// SPDX-License-Identifier: GPL-3.0-or-later

use crate::controllers::{KEYBOARD, device_label};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Status {
    Waiting, Idle, Adding, Preparing, Split, Removing,
    NeedStory, DeviceLost, SpawnFailed, CameraFailed, LeftStory, Paused, Recovering, ProfileFailed,
    ViewUnavailable,
}

impl Status {
    fn from_wire(code: u16) -> Self {
        match code {
            1 => Self::Idle, 2 => Self::Adding, 3 => Self::Preparing,
            4 => Self::Split, 5 => Self::Removing, 6 => Self::NeedStory,
            7 => Self::DeviceLost, 8 => Self::SpawnFailed, 9 => Self::CameraFailed,
            10 => Self::LeftStory, 11 => Self::Paused, 12 => Self::Recovering, 13 => Self::ProfileFailed,
            14 => Self::ViewUnavailable,
            _ => Self::Waiting,
        }
    }

    fn busy(self) -> bool {
        matches!(self, Self::Adding | Self::Removing)
    }

    fn label(self) -> &'static str {
        match self {
            Self::Waiting => "Waiting for Story Mode integration.",
            Self::Idle => "Single view",
            Self::Adding => "Creating P2…",
            Self::Preparing => "P2 created. Preparing both views…",
            Self::Split => "P2 active · horizontal split-screen",
            Self::Removing => "Restoring the P1 view…",
            Self::NeedStory => "Enter free roam in Story Mode to add P2.",
            Self::DeviceLost => "Player device disconnected or unavailable.",
            Self::SpawnFailed => "The game could not create P2.",
            Self::CameraFailed => "The game or renderer did not confirm the P2 view.",
            Self::LeftStory => "P2 removed after leaving active gameplay.",
            Self::Paused => "P2 retained · split-screen suspended during pause",
            Self::Recovering => "P2 retained · restoring both views…",
            Self::ProfileFailed => "P2 profile unavailable for this save slot.",
            Self::ViewUnavailable => "P2 active · viewport integration unavailable.",
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Notice { Route, Device, Busy }

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct Menu {
    pub open: bool,
    pub row: usize,
    pub slots: [u8; 4],
    pub command: u16,
    pub connected: [bool; 4],
    pub routed: bool,
    pub story_slot: u16,
    pub appearance: u16,
    pub prototype: bool,
    pub testing_p2: bool,
    token: u16,
    status: Status,
    notice: Option<Notice>,
}

impl Menu {
    pub(crate) fn new(mut slots: [u8; 4]) -> Self {
        slots[2..].fill(0);
        Self {
            open: false, row: 0, slots, command: 0, connected: [false; 4], routed: false,
            story_slot: 0, appearance: 0,
            prototype: false, testing_p2: false,
            token: 0, status: Status::Waiting, notice: None,
        }
    }

    pub(crate) fn assign_defaults(&mut self) {
        if self.slots[0] == 0 {
            self.slots[0] = (1..=4).find(|&slot| self.is_connected(slot) && slot != self.slots[1])
                .unwrap_or(if self.slots[1] == KEYBOARD { 1 } else { KEYBOARD });
        }
        if self.slots[1] == 0 {
            self.slots[1] = if self.slots[0] == KEYBOARD { 1 } else { KEYBOARD };
        }
    }

    pub(crate) fn observe(&mut self, (token, state): (u16, u16)) {
        let state = Status::from_wire(state);
        if token != self.token || state != self.status {
            self.token = token;
            self.status = state;
            self.notice = None;
        }
    }

    pub(crate) fn label(self) -> &'static str {
        match self.notice {
            Some(Notice::Route) => "The VODKA input adapter is unavailable.",
            Some(Notice::Device) => "Connect or select a separate device for each player.",
            Some(Notice::Busy) if self.testing_p2 => "Return control to P1 before changing devices.",
            Some(Notice::Busy) => "Remove P2 before reassigning devices.",
            None if self.awaiting_reply() => "Waiting for the game to answer…",
            None => self.status.label(),
        }
    }

    pub(crate) fn has_p2(self) -> bool {
        matches!(self.status, Status::Preparing | Status::Split | Status::Removing |
            Status::Paused | Status::Recovering | Status::ViewUnavailable)
    }

    fn awaiting_reply(self) -> bool { self.command != self.token }

    pub(crate) fn move_row(&mut self, delta: i32) {
        self.row = (self.row as i32 + delta).rem_euclid(if self.prototype { 5 } else { 3 }) as usize;
        self.notice = None;
    }

    pub(crate) fn change(&mut self, delta: i32, saves: &[u16]) {
        if self.awaiting_reply() || self.status.busy() || self.has_p2() || self.testing_p2 {
            self.notice = Some(Notice::Busy);
            return;
        }
        if self.row == 2 {
            self.prototype = !self.prototype;
            self.notice = None;
            return;
        }
        if self.row == 3 {
            let current = saves.iter().position(|slot| slot + 1 == self.story_slot)
                .map_or(0, |index| index + 1);
            let next = (current as i32 + delta).rem_euclid(saves.len() as i32 + 1) as usize;
            self.story_slot = next.checked_sub(1).map_or(0, |index| saves[index] + 1);
            self.notice = None;
            return;
        }
        if self.row == 4 {
            self.appearance = (i32::from(self.appearance) + delta).rem_euclid(3) as u16;
            self.notice = None;
            return;
        }
        let other = self.slots[1 - self.row];
        let mut candidate = self.slots[self.row];
        for _ in 0..KEYBOARD {
            candidate = (i32::from(candidate) - 1 + delta).rem_euclid(i32::from(KEYBOARD)) as u8 + 1;
            if candidate != other {
                self.slots[self.row] = candidate;
                self.notice = None;
                return;
            }
        }
    }

    fn is_connected(self, slot: u8) -> bool {
        slot == KEYBOARD || ((1..=4).contains(&slot) && self.connected[usize::from(slot - 1)])
    }

    pub(crate) fn check_route(&mut self) {
        if self.testing_p2 && (!self.routed || !self.is_connected(self.slots[1])) {
            self.testing_p2 = false;
            self.notice = Some(if self.routed { Notice::Device } else { Notice::Route });
        }
    }

    pub(crate) fn activate(&mut self, saves: &[u16]) {
        if self.row != 2 { self.change(1, saves); return; }
        if self.testing_p2 {
            self.testing_p2 = false;
            self.notice = None;
            return;
        }
        if self.awaiting_reply() || self.status.busy() || self.status == Status::Waiting { return; }
        let add = !self.has_p2();
        if add && !self.routed { self.notice = Some(Notice::Route); return; }
        if add && !self.slots[..2].iter().all(|&slot| self.is_connected(slot)) {
            self.notice = Some(Notice::Device);
            return;
        }
        if !self.prototype && add {
            self.testing_p2 = true;
            self.notice = None;
            return;
        }
        let serial = (self.command >> 1) % 32767 + 1;
        self.command = (serial << 1) | u16::from(add);
        self.notice = None;
    }

    pub(crate) fn entries(self) -> [String; 5] {
        let device = |index: usize| {
            let slot = self.slots[index];
            let connection = if self.is_connected(slot) { "Connected" } else { "Disconnected" };
            format!("P{} device   ‹ {} ›   {}", index + 1, device_label(slot), connection)
        };
        if !self.prototype && !self.has_p2() {
            let action = if self.testing_p2 { "Return Story controls to P1" }
                else { "‹ Test P2 on Story player ›" };
            return [device(0), device(1), action.into(), "One native player, one view".into(),
                if self.testing_p2 { "P2 device controls the protagonist" }
                else { "Left / Right selects the split prototype" }.into()];
        }
        [
            device(0), device(1),
            if self.has_p2() { "Remove player 2" } else { "‹ Split prototype (NPC) ›" }.into(),
            self.story_slot.checked_sub(1).map_or_else(
                || "P2 save slot   ‹ Temporary ›".into(),
                |slot| format!("P2 save slot   ‹ SARC{slot:04} ›"),
            ),
            format!("P2 appearance   ‹ {} ›", ["Saved look", "Abel", "Danny"][usize::from(self.appearance)]),
        ]
    }

    pub(crate) fn connected_devices(self) -> String {
        let pads = (1..=4).filter(|&slot| self.is_connected(slot));
        let names: Vec<_> = pads.chain([KEYBOARD]).map(device_label).collect();
        format!("Available: {}", names.join(" · "))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn native_input_test_never_requests_an_actor_or_changes_saved_assignments() {
        let mut menu = Menu::new([1, KEYBOARD, 0, 0]);
        menu.observe((0, 1));
        menu.routed = true;
        menu.connected[0] = true;
        menu.move_row(-1);
        assert_eq!(menu.row, 2);
        menu.activate(&[]);
        assert!(menu.testing_p2);
        menu.change(1, &[]);
        assert!(!menu.prototype);
        assert_eq!(menu.command, 0);
        menu.routed = false;
        menu.check_route();
        assert!(!menu.testing_p2);
        assert_eq!(menu.slots, [1, KEYBOARD, 0, 0]);
    }

    #[test]
    fn two_controllers_are_distinct_and_activation_waits_for_native_status() {
        let mut menu = Menu::new([1, KEYBOARD, 0, 0]);
        menu.observe((0, 1));
        menu.row = 1;
        menu.change(1, &[]);
        assert_eq!(menu.slots[..2], [1, 2]);
        menu.routed = true;
        menu.row = 2;
        menu.change(1, &[]);
        assert!(menu.prototype);
        menu.activate(&[]);
        assert_eq!(menu.command, 0);
        menu.connected = [true, true, false, false];
        menu.activate(&[]);
        let add = menu.command;
        assert_eq!(add & 1, 1);
        menu.activate(&[]);
        assert_eq!(menu.command, add);
        assert!(!menu.has_p2());
        menu.observe((add, 8));
        assert!(!menu.has_p2());
        menu.activate(&[]);
        menu.observe((menu.command, 4));
        assert!(menu.has_p2());
        menu.activate(&[]);
        assert_eq!(menu.command & 1, 0);
        assert!(menu.has_p2());
        menu.observe((menu.command, 1));
        assert!(!menu.has_p2());
    }

    #[test]
    fn p2_can_be_removed_while_the_split_view_is_unavailable() {
        for status in [12, 14] {
            let mut menu = Menu::new([1, KEYBOARD, 0, 0]);
            menu.command = 3;
            menu.observe((3, status));
            assert!(menu.has_p2());
            menu.row = 2;
            assert_eq!(menu.entries()[2], "Remove player 2");
            menu.activate(&[]);
            assert_eq!(menu.command, 4);
        }
    }
}
