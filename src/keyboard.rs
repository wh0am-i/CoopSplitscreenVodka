// SPDX-License-Identifier: GPL-3.0-or-later

use crate::controllers::KEYBOARD;
use coop_splitscreen_vodka::input_bridge::PlayerInput;
use windows_sys::Win32::UI::Input::{
    KeyboardAndMouse::{
        GetAsyncKeyState, VIRTUAL_KEY, VK_CONTROL, VK_DOWN, VK_LBUTTON, VK_LEFT, VK_RBUTTON,
        VK_RIGHT, VK_SHIFT, VK_SPACE, VK_UP,
    },
    XboxController::{
        XINPUT_GAMEPAD_A, XINPUT_GAMEPAD_B, XINPUT_GAMEPAD_LEFT_THUMB, XINPUT_GAMEPAD_RIGHT_THUMB,
        XINPUT_GAMEPAD_X, XINPUT_GAMEPAD_Y,
    },
};

fn read_keys(down: impl Fn(VIRTUAL_KEY) -> bool) -> PlayerInput {
    let axis = |negative, positive| {
        (i16::from(down(positive)) - i16::from(down(negative))) * i16::MAX
    };
    let buttons = [
        (VK_SPACE, XINPUT_GAMEPAD_A),
        (b'C'.into(), XINPUT_GAMEPAD_B),
        (b'R'.into(), XINPUT_GAMEPAD_X),
        (b'E'.into(), XINPUT_GAMEPAD_Y),
        (VK_SHIFT, XINPUT_GAMEPAD_LEFT_THUMB),
        (VK_CONTROL, XINPUT_GAMEPAD_RIGHT_THUMB),
    ]
    .into_iter()
    .filter_map(|(key, button)| down(key).then_some(button))
    .fold(0, |all, button| all | button);
    PlayerInput {
        slot: KEYBOARD,
        connected: 1,
        left_x: axis(b'A'.into(), b'D'.into()),
        left_y: axis(b'S'.into(), b'W'.into()),
        right_x: axis(VK_LEFT, VK_RIGHT),
        right_y: axis(VK_DOWN, VK_UP),
        left_trigger: u8::from(down(VK_RBUTTON)) * u8::MAX,
        right_trigger: u8::from(down(VK_LBUTTON)) * u8::MAX,
        buttons,
        ..PlayerInput::default()
    }
}

pub(crate) fn sample() -> PlayerInput {
    // SAFETY: the caller only samples when the launched VODKA process is foreground.
    // Read only the specific gameplay bindings above.
    read_keys(|key| unsafe { GetAsyncKeyState(i32::from(key)) < 0 })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn keyboard_separates_movement_look_and_actions() {
        let keys = [u16::from(b'A'), u16::from(b'D'), u16::from(b'W'), VK_RIGHT, VK_SPACE, VK_RBUTTON];
        let state = read_keys(|key| keys.contains(&key));
        assert_eq!(state.slot, KEYBOARD);
        assert_eq!((state.left_x, state.left_y), (0, i16::MAX));
        assert_eq!((state.right_x, state.right_y), (i16::MAX, 0));
        assert_eq!(state.left_trigger, u8::MAX);
        assert_eq!(state.buttons, XINPUT_GAMEPAD_A);
    }
}
