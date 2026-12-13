// SPDX-License-Identifier: GPL-3.0-or-later

use crate::controllers::KEYBOARD;
use coop_splitscreen_vodka::input_bridge::PlayerInput;
use std::{cell::Cell, mem::size_of};
use windows_sys::Win32::{Foundation::HWND, UI::Input::{
    GetRawInputData, HRAWINPUT, RAWINPUT, RAWINPUTDEVICE, RAWINPUTHEADER,
    RID_INPUT, RIDEV_INPUTSINK, RIM_TYPEMOUSE, RegisterRawInputDevices,
    KeyboardAndMouse::{
        GetAsyncKeyState, VIRTUAL_KEY, VK_CONTROL, VK_DOWN, VK_ESCAPE, VK_LBUTTON, VK_LEFT, VK_RBUTTON,
        VK_RETURN, VK_RIGHT, VK_SHIFT, VK_SPACE, VK_TAB, VK_UP,
    },
    XboxController::{
        XINPUT_GAMEPAD_A, XINPUT_GAMEPAD_B, XINPUT_GAMEPAD_LEFT_THUMB, XINPUT_GAMEPAD_RIGHT_THUMB,
        XINPUT_GAMEPAD_BACK, XINPUT_GAMEPAD_START, XINPUT_GAMEPAD_LEFT_SHOULDER,
        XINPUT_GAMEPAD_RIGHT_SHOULDER, XINPUT_GAMEPAD_X, XINPUT_GAMEPAD_Y,
    },
}};

thread_local! {
    static MOUSE: Cell<(i32, i32)> = const { Cell::new((0, 0)) };
}

pub(crate) fn register_mouse(window: HWND) {
    if window.is_null() { return; }
    let device = RAWINPUTDEVICE {
        usUsagePage: 1, usUsage: 2, dwFlags: RIDEV_INPUTSINK, hwndTarget: window,
    };
    // SAFETY: the single mouse registration targets the launcher thread's window.
    unsafe { RegisterRawInputDevices(&device, 1, size_of::<RAWINPUTDEVICE>() as u32); }
}

pub(crate) fn read_mouse(handle: HRAWINPUT) {
    let mut packet = RAWINPUT::default();
    let mut bytes = size_of::<RAWINPUT>() as u32;
    // SAFETY: WM_INPUT provides the handle, and packet has the announced capacity.
    let received = unsafe {
        GetRawInputData(handle, RID_INPUT, (&mut packet as *mut RAWINPUT).cast(),
            &mut bytes, size_of::<RAWINPUTHEADER>() as u32)
    };
    if received != size_of::<RAWINPUT>() as u32 || packet.header.dwType != RIM_TYPEMOUSE { return; }
    // SAFETY: the packet was reported as mouse input.
    let motion = unsafe { packet.data.mouse };
    if motion.usFlags & 1 == 0 {
        let (x, y) = MOUSE.get();
        MOUSE.set((x.saturating_add(motion.lLastX), y.saturating_add(motion.lLastY)));
    }
}

pub(crate) fn take_mouse() -> (i32, i32) { MOUSE.replace((0, 0)) }

fn read_keys(down: impl Fn(VIRTUAL_KEY) -> bool) -> PlayerInput {
    let axis = |negative, positive| {
        (i16::from(down(positive)) - i16::from(down(negative))) * i16::MAX
    };
    let buttons = [
        (VK_SPACE, XINPUT_GAMEPAD_A),
        (VK_RETURN, XINPUT_GAMEPAD_A),
        (b'C'.into(), XINPUT_GAMEPAD_B),
        (b'R'.into(), XINPUT_GAMEPAD_X),
        (b'E'.into(), XINPUT_GAMEPAD_Y),
        (VK_SHIFT, XINPUT_GAMEPAD_LEFT_THUMB),
        (VK_CONTROL, XINPUT_GAMEPAD_RIGHT_THUMB),
        (VK_ESCAPE, XINPUT_GAMEPAD_START),
        (VK_TAB, XINPUT_GAMEPAD_BACK),
        (b'Q'.into(), XINPUT_GAMEPAD_LEFT_SHOULDER),
        (b'F'.into(), XINPUT_GAMEPAD_RIGHT_SHOULDER),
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

pub(crate) fn sample(mouse: (i32, i32)) -> PlayerInput {
    // SAFETY: the caller only samples when the launched VODKA process is foreground.
    // Read only the specific gameplay bindings above.
    let mut player = read_keys(|key| unsafe { GetAsyncKeyState(i32::from(key)) < 0 });
    let axis = |delta: i32| delta.saturating_mul(1800).clamp(-32767, 32767) as i16;
    if player.right_x == 0 { player.right_x = axis(mouse.0); }
    if player.right_y == 0 { player.right_y = axis(mouse.1.saturating_neg()); }
    player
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
