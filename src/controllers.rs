// SPDX-License-Identifier: GPL-3.0-or-later

use crate::{invalid, setup};
use serde_json::json;
use std::{io, path::Path};

const FILENAME: &str = "controllers.local.json";
pub(crate) const DEFAULT_SLOTS: [u8; 4] = [0; 4];
pub(crate) const KEYBOARD: u8 = 5;

fn available(slot: u8, selected: &[u8]) -> bool {
    slot == 0 || (slot <= KEYBOARD && !selected.contains(&slot))
}

pub(crate) fn device_label(device: u8) -> String {
    match device {
        0 => "Unassigned".to_owned(),
        KEYBOARD => "Keyboard / mouse".to_owned(),
        slot => format!("XInput {slot}"),
    }
}

pub(crate) fn load(runtime: &Path) -> io::Result<[u8; 4]> {
    let Some(value) = setup::read_json(&runtime.join(FILENAME))? else { return Ok(DEFAULT_SLOTS); };
    let slots: [u8; 4] = serde_json::from_value(value["slots"].clone())
        .map_err(|error| invalid(format!("Invalid controller assignments: {error}")))?;
    for (i, slot) in slots.iter().copied().enumerate() {
        if !available(slot, &slots[..i]) {
            return Err(invalid("Choose a distinct device for each player in the F8 menu."));
        }
    }
    Ok(slots)
}

#[cfg(windows)]
pub(crate) fn save(runtime: &Path, slots: [u8; 4]) -> io::Result<()> {
    for (i, slot) in slots.iter().copied().enumerate() {
        if !available(slot, &slots[..i]) { return Err(invalid("Duplicate or invalid device.")); }
    }
    setup::save(&runtime.join(FILENAME), &json!({ "slots": slots }))
}

#[cfg(test)]
mod tests {
    #[test]
    fn a_physical_slot_can_only_belong_to_one_player() {
        assert!(super::available(0, &[0, 2]));
        assert!(super::available(1, &[0, 2]));
        assert!(!super::available(2, &[0, 2]));
        assert!(!super::available(super::KEYBOARD, &[super::KEYBOARD, 2]));
        assert!(!super::available(6, &[]));
    }

}
