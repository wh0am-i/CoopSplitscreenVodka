// SPDX-License-Identifier: GPL-3.0-or-later

use crate::{invalid, setup};
use serde_json::json;
use std::{io::{self, Write}, path::Path};

const FILENAME: &str = "controllers.local.json";
const DEFAULT_SLOTS: [u8; 4] = [1, 2, 0, 0];

fn available(slot: u8, selected: &[u8]) -> bool {
    slot == 0 || (slot <= 4 && !selected.contains(&slot))
}

pub(crate) fn load(runtime: &Path) -> io::Result<[u8; 4]> {
    let Some(value) = setup::read_json(&runtime.join(FILENAME))? else { return Ok(DEFAULT_SLOTS); };
    let slots: [u8; 4] = serde_json::from_value(value["slots"].clone())
        .map_err(|error| invalid(format!("Invalid controller assignments: {error}")))?;
    for (i, slot) in slots.iter().copied().enumerate() {
        if !available(slot, &slots[..i]) {
            return Err(invalid("Choose distinct XInput slots (1–4), or 0 for unassigned."));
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
        loop {
            let label = format!("Player {} XInput slot (1–4 or 0 for unassigned)", i + 1);
            let answer = setup::answer(&mut input, &mut output, &label, Some(&default.to_string()))?;
            if let Ok(slot) = answer.parse::<u8>()
                && available(slot, &slots[..i])
            {
                slots[i] = slot;
                break;
            }
            writeln!(output, "Choose an unused XInput slot or 0.")?;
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
        assert!(!super::available(5, &[]));
    }
}
