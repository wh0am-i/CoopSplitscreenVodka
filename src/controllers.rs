// SPDX-License-Identifier: GPL-3.0-or-later

use crate::{invalid, setup};
use serde_json::json;
use std::{io::{self, Write}, path::Path};

const FILENAME: &str = "controllers.local.json";
const DEFAULT_SLOTS: [u8; 4] = [1, 2, 0, 0];
pub(crate) const KEYBOARD: u8 = 5;

fn available(slot: u8, selected: &[u8]) -> bool {
    slot == 0 || (slot <= KEYBOARD && !selected.contains(&slot))
}

pub(crate) fn device_label(device: u8) -> String {
    match device {
        0 => "Unassigned".to_owned(),
        KEYBOARD => "Keyboard".to_owned(),
        slot => format!("XInput {slot}"),
    }
}

fn parse_device(text: &str) -> Option<u8> {
    if text.eq_ignore_ascii_case("keyboard") || text.eq_ignore_ascii_case("teclado") {
        Some(KEYBOARD)
    } else {
        text.parse::<u8>().ok().filter(|&slot| slot <= 4)
    }
}

pub(crate) fn load(runtime: &Path) -> io::Result<[u8; 4]> {
    let Some(value) = setup::read_json(&runtime.join(FILENAME))? else { return Ok(DEFAULT_SLOTS); };
    let slots: [u8; 4] = serde_json::from_value(value["slots"].clone())
        .map_err(|error| invalid(format!("Invalid controller assignments: {error}")))?;
    for (i, slot) in slots.iter().copied().enumerate() {
        if !available(slot, &slots[..i]) {
            return Err(invalid("Choose a distinct device for each player with --controllers."));
        }
    }
    Ok(slots)
}

pub(crate) fn configure(runtime: &Path) -> io::Result<()> {
    let defaults = load(runtime).unwrap_or(DEFAULT_SLOTS);
    let mut input = io::stdin().lock();
    let mut output = io::stdout().lock();
    let mut slots = [0; 4];
    for (i, default) in defaults.into_iter().enumerate() {
        let hint = if default == KEYBOARD { "keyboard".to_owned() } else { default.to_string() };
        loop {
            let label = format!("Player {} device (XInput 1–4, keyboard or 0 for unassigned)", i + 1);
            let answer = setup::answer(&mut input, &mut output, &label, Some(&hint))?;
            if let Some(slot) = parse_device(&answer)
                && available(slot, &slots[..i])
            {
                slots[i] = slot;
                break;
            }
            writeln!(output, "Choose an unused device or 0.")?;
        }
    }
    setup::save(&runtime.join(FILENAME), &json!({ "slots": slots }))?;
    writeln!(output, "Assignments saved for the next launch.")?;
    Ok(())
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

    #[test]
    fn keyboard_and_controller_choices_are_explicit() {
        assert_eq!(super::parse_device("teclado"), Some(super::KEYBOARD));
        assert_eq!(super::parse_device("Keyboard"), Some(super::KEYBOARD));
        assert_eq!(super::parse_device("2"), Some(2));
        assert_eq!(super::parse_device("5"), None);
    }
}
