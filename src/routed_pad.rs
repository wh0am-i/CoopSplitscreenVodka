// SPDX-License-Identifier: GPL-3.0-or-later

//! Narrow adapter for the VODKA 0.7.0 SDL gamepad backend. The launcher
//! directs that backend here so it sees one virtual pad fed only by P1.
use crate::{input_bridge::{ENVIRONMENT_KEY, PlayerInput, Reply}, mapped_inputs};
use std::{cell::Cell, ffi::{c_char, c_void}, ptr, sync::{OnceLock, atomic::{AtomicU64, Ordering}}};

const PAD: u32 = 1;
thread_local! {
    static CURRENT: Cell<PlayerInput> = const { Cell::new(PlayerInput {
        slot: 0, connected: 0, left_trigger: 0, right_trigger: 0, buttons: 0,
        left_x: 0, left_y: 0, right_x: 0, right_y: 0, reserved: 0,
    }) };
    static SEQUENCE: Cell<u32> = const { Cell::new(0) };
}

static TRIGGER_READS: [AtomicU64; 2] = [const { AtomicU64::new(0) }; 2];

#[unsafe(no_mangle)]
extern "C" fn coop_splitscreen_vodka_read_sdl_trigger_v1(index: u32) -> u64 {
    TRIGGER_READS.get(index as usize).map_or(0, |sample| sample.load(Ordering::Relaxed))
}

fn handle() -> *mut c_void { ptr::dangling_mut() }

fn report_route(ready: bool) -> bool {
    static ROUTE: OnceLock<Option<Reply>> = OnceLock::new();
    let reply = ROUTE.get_or_init(|| Reply::open(&std::env::var(ENVIRONMENT_KEY).ok()?).ok());
    if let Some(reply) = reply {
        reply.set_route_ready(ready);
    }
    reply.is_some()
}

fn axis(pad: PlayerInput, number: i32) -> i16 {
    let trigger = |value| (i32::from(value) * i32::from(i16::MAX) / 255) as i16;
    match number {
        0 => pad.left_x,
        1 => pad.left_y.saturating_neg(),
        2 => pad.right_x,
        3 => pad.right_y.saturating_neg(),
        4 => trigger(pad.left_trigger),
        5 => trigger(pad.right_trigger),
        _ => 0,
    }
}

fn button(pad: PlayerInput, number: i32) -> bool {
    let mask = match number {
        0 => 0x1000, 1 => 0x2000, 2 => 0x4000, 3 => 0x8000,
        4 => 0x0020, 6 => 0x0010, 7 => 0x0040, 8 => 0x0080,
        9 => 0x0100, 10 => 0x0200,
        11 => 0x0001, 12 => 0x0002, 13 => 0x0004, 14 => 0x0008,
        _ => 0,
    };
    pad.buttons & mask != 0
}

#[unsafe(no_mangle)]
extern "C" fn SDL_GetVersion() -> i32 { 3_004_000 }
#[unsafe(no_mangle)]
extern "C" fn SDL_SetMainReady() {}
#[unsafe(no_mangle)]
extern "C" fn SDL_SetHint(_: *const c_char, _: *const c_char) -> bool { true }
#[unsafe(no_mangle)]
extern "C" fn SDL_Init(flags: u32) -> bool { flags == 0x2000 && report_route(true) }
#[unsafe(no_mangle)]
extern "C" fn SDL_Quit() {
    report_route(false);
    CURRENT.set(PlayerInput::default());
}
#[unsafe(no_mangle)]
extern "C" fn SDL_GetError() -> *const c_char { c"CoopSplitscreenVodka virtual gamepad".as_ptr() }
#[unsafe(no_mangle)]
unsafe extern "C" fn SDL_free(list: *mut c_void) {
    if !list.is_null() {
        // SAFETY: the host frees the array returned by SDL_GetGamepads once.
        drop(unsafe { Box::from_raw(list.cast::<[u32; 2]>()) });
    }
}
#[unsafe(no_mangle)]
extern "C" fn SDL_SetJoystickEventsEnabled(_: bool) {}
#[unsafe(no_mangle)]
extern "C" fn SDL_SetGamepadEventsEnabled(_: bool) {}
#[unsafe(no_mangle)]
extern "C" fn SDL_UpdateGamepads() {
    let frame = mapped_inputs();
    SEQUENCE.set(frame.map_or(0, |frame| frame.sequence));
    CURRENT.set(frame.filter(|frame| frame.focused != 0)
        .map_or_else(PlayerInput::default, |frame| frame.players[0]));
}
#[unsafe(no_mangle)]
unsafe extern "C" fn SDL_GetGamepads(count: *mut i32) -> *mut u32 {
    if !count.is_null() {
        // SAFETY: the host supplies a writable count or passes null.
        unsafe { count.write(1); }
    }
    Box::into_raw(Box::new([PAD, 0])).cast()
}
#[unsafe(no_mangle)]
extern "C" fn SDL_OpenGamepad(id: u32) -> *mut c_void {
    if id == PAD { handle() } else { ptr::null_mut() }
}
#[unsafe(no_mangle)]
extern "C" fn SDL_CloseGamepad(_: *mut c_void) {}
#[unsafe(no_mangle)]
extern "C" fn SDL_GamepadConnected(pad: *mut c_void) -> bool { pad == handle() }
#[unsafe(no_mangle)]
extern "C" fn SDL_GetGamepadName(pad: *mut c_void) -> *const c_char {
    if pad == handle() { c"CoopSplitscreenVodka P1".as_ptr() } else { ptr::null() }
}
#[unsafe(no_mangle)]
extern "C" fn SDL_GetGamepadButton(pad: *mut c_void, number: i32) -> bool {
    pad == handle() && button(CURRENT.get(), number)
}
#[unsafe(no_mangle)]
extern "C" fn SDL_GetGamepadAxis(pad: *mut c_void, number: i32) -> i16 {
    if pad != handle() { return 0; }
    let state = CURRENT.get();
    if let 4 | 5 = number {
        static DIAGNOSTIC: OnceLock<bool> = OnceLock::new();
        if *DIAGNOSTIC.get_or_init(|| std::env::var_os("COOP_SPLITSCREEN_DIAGNOSTIC").is_some()) {
            let trigger = if number == 4 { state.left_trigger } else { state.right_trigger };
            let sample = (u64::from(SEQUENCE.get()) << 32) | 0x100 | u64::from(trigger);
            TRIGGER_READS[(number - 4) as usize].store(sample, Ordering::Relaxed);
        }
    }
    axis(state, number)
}
#[unsafe(no_mangle)]
extern "C" fn SDL_RumbleGamepad(_: *mut c_void, _: u16, _: u16, _: u32) -> bool { false }
