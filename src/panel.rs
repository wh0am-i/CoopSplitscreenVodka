// SPDX-License-Identifier: GPL-3.0-or-later

use crate::{
    controllers::{self, KEYBOARD, device_label},
    gameplay::{Probe, StoryState},
    hotkey::ForegroundKey,
    keyboard,
    menu::Menu,
};
use coop_splitscreen_vodka::input_bridge::{ENVIRONMENT_KEY, MenuFrame, PlayerInput, Publisher};
use std::{
    cell::Cell,
    fs::File,
    io::{self, Write},
    path::Path,
    process::{Command, ExitStatus, Stdio},
    ptr::{null, null_mut},
    sync::{Mutex, atomic::{AtomicBool, Ordering}},
    thread,
    time::{Duration, Instant},
};
use windows_sys::{
    Win32::{
        Foundation::{COLORREF, HWND, LPARAM, LRESULT, POINT, RECT, WPARAM},
        Graphics::Gdi::*,
        System::{LibraryLoader::GetModuleHandleW, SystemInformation::GetTickCount64},
        UI::{
            Input::{
                KeyboardAndMouse::{GetAsyncKeyState, VK_F11, VK_UP, VK_DOWN, VK_LEFT, VK_RIGHT, VK_RETURN, VK_ESCAPE},
                XboxController::{
                    XINPUT_GAMEPAD_A, XINPUT_GAMEPAD_B, XINPUT_GAMEPAD_DPAD_DOWN,
                    XINPUT_GAMEPAD_DPAD_LEFT, XINPUT_GAMEPAD_DPAD_RIGHT, XINPUT_GAMEPAD_DPAD_UP,
                    XINPUT_STATE, XInputGetState,
                },
            },
            WindowsAndMessaging::*,
        },
    },
    w,
};

const WIDTH: i32 = 490;
const HEIGHT: i32 = 270;
const MARGIN: i32 = 18;

#[derive(Copy, Clone, PartialEq, Eq)]
struct ClientArea {
    left: i32,
    top: i32,
    width: i32,
    height: i32,
}

#[derive(Copy, Clone, PartialEq, Eq)]
struct Snapshot {
    width: i32,
    height: i32,
    players: [PlayerInput; 4],
    story: StoryState,
}

thread_local! {
    static SNAPSHOT: Cell<Option<Snapshot>> = const { Cell::new(None) };
}

fn log(output: &mut File, message: std::fmt::Arguments<'_>) {
    // One write keeps the diagnostic line together when the host is logging too.
    let line = format!("CoopSplitscreenVodka: {message}\n");
    let _ = output.write_all(line.as_bytes());
}

fn host_client(process: u32) -> Option<ClientArea> {
    let mut owner = 0;
    let mut client = RECT::default();
    let mut origin = POINT::default();
    // SAFETY: Win32 validates the queried window handle. The output pointers
    // refer to writable values in this function.
    unsafe {
        let hwnd = GetForegroundWindow();
        if hwnd.is_null()
            || GetWindowThreadProcessId(hwnd, &mut owner) == 0
            || owner != process
            || IsIconic(hwnd) != 0
            || GetClientRect(hwnd, &mut client) == 0
            || ClientToScreen(hwnd, &mut origin) == 0
        {
            return None;
        }
    }
    let width = client.right - client.left;
    let height = client.bottom - client.top;
    (width > 0 && height > 0).then_some(ClientArea {
        left: origin.x,
        top: origin.y,
        width,
        height,
    })
}

fn sample_pad(slot: u8) -> PlayerInput {
    let neutral = PlayerInput { slot, ..PlayerInput::default() };
    let mut state = XINPUT_STATE::default();
    // SAFETY: assignments validate the XInput slots as 1–4; the output is writable.
    if unsafe { XInputGetState(u32::from(slot - 1), &mut state) } != 0 {
        return neutral;
    }
    let pad = state.Gamepad;
    PlayerInput {
        connected: 1,
        buttons: pad.wButtons,
        left_trigger: pad.bLeftTrigger,
        right_trigger: pad.bRightTrigger,
        left_x: pad.sThumbLX,
        left_y: pad.sThumbLY,
        right_x: pad.sThumbRX,
        right_y: pad.sThumbRY,
        ..neutral
    }
}

fn poll_pad(slot: u8, running: &AtomicBool, pads: &Mutex<[PlayerInput; 4]>) {
    while running.load(Ordering::Relaxed) {
        let pad = sample_pad(slot);
        pads.lock().unwrap()[usize::from(slot - 1)] = pad;
        thread::sleep(Duration::from_millis(if pad.connected != 0 { 8 } else { 300 }));
    }
}

fn rgb(red: u8, green: u8, blue: u8) -> COLORREF {
    u32::from(red) | (u32::from(green) << 8) | (u32::from(blue) << 16)
}

fn fill(dc: HDC, rect: RECT, color: COLORREF) {
    // SAFETY: the DC is live for this paint, the rectangle is readable, and
    // the brush is deleted only after the fill that uses it.
    unsafe {
        let brush = CreateSolidBrush(color);
        if !brush.is_null() {
            FillRect(dc, &rect, brush);
            DeleteObject(brush);
        }
    }
}

fn label(dc: HDC, top: i32, message: &str, color: COLORREF) {
    let text: Vec<u16> = message.encode_utf16().collect();
    // SAFETY: the DC is live and the UTF-16 buffer has the count provided.
    unsafe {
        SetTextColor(dc, color);
        TextOutW(dc, 20, top, text.as_ptr(), text.len() as i32);
    }
}

fn paint(hwnd: HWND) {
    let mut paint = PAINTSTRUCT::default();
    // SAFETY: the window procedure owns this paint operation and the DC
    // stays valid until EndPaint, which receives the same PAINTSTRUCT.
    unsafe {
        let dc = BeginPaint(hwnd, &mut paint);
        if dc.is_null() {
            return;
        }
        fill(dc, RECT { right: WIDTH, bottom: HEIGHT, ..RECT::default() }, rgb(20, 25, 34));
        fill(dc, RECT { right: 4, bottom: HEIGHT, ..RECT::default() }, rgb(74, 208, 188));
        SetBkMode(dc, TRANSPARENT as i32);
        let original = SelectObject(dc, GetStockObject(DEFAULT_GUI_FONT));
        let mut font = LOGFONTW { lfHeight: -23, lfWeight: 600, ..LOGFONTW::default() };
        for (out, unit) in font.lfFaceName.iter_mut().zip("Segoe UI".encode_utf16()) {
            *out = unit;
        }
        let title_font = CreateFontIndirectW(&font);
        let body_font = if title_font.is_null() { null_mut() } else { SelectObject(dc, title_font) };
        label(dc, 13, "CoopSplitscreenVodka", rgb(234, 244, 250));
        if !body_font.is_null() {
            SelectObject(dc, body_font);
        }
        if !title_font.is_null() {
            DeleteObject(title_font);
        }
        let body = rgb(201, 216, 227);
        if let Some(snapshot) = SNAPSHOT.get() {
            label(dc, 47, concat!("Build  ", env!("COOP_BUILD_ID")), body);
            label(dc, 67, &format!("Window client  {} × {}", snapshot.width, snapshot.height), body);
            label(dc, 87, &format!("Story state  {}", snapshot.story.label()), body);
            for (i, player) in snapshot.players.iter().enumerate() {
                let entry = match (player.slot, player.connected) {
                    (0, _) => device_label(0),
                    (slot, 0) => format!("{}   Disconnected", device_label(slot)),
                    (slot, _) => format!(
                        "{}   Move {:+6}, {:+6}   Buttons {:04X}",
                        device_label(slot), player.left_x, player.left_y, player.buttons,
                    ),
                };
                label(dc, 113 + i as i32 * 22, &format!("P{}   {entry}", i + 1), body);
            }
            label(dc, 214, "F11  Close diagnostics | F8  Co-op menu", rgb(109, 219, 204));
        }
        if !original.is_null() {
            SelectObject(dc, original);
        }
        EndPaint(hwnd, &paint);
    }
}

unsafe extern "system" fn panel_proc(hwnd: HWND, message: u32, wparam: WPARAM, lparam: LPARAM) -> LRESULT {
    match message {
        WM_INPUT => {
            keyboard::read_mouse(lparam as _);
            unsafe { DefWindowProcW(hwnd, message, wparam, lparam) }
        }
        WM_ERASEBKGND => 1,
        WM_PAINT => {
            paint(hwnd);
            0
        }
        // SAFETY: the system supplied this window message and its parameters.
        _ => unsafe { DefWindowProcW(hwnd, message, wparam, lparam) },
    }
}

pub(crate) fn run_game(
    mut command: Command,
    output: File,
    log_path: &Path,
    slots: [u8; 4],
    runtime: &Path,
    data: &Path,
) -> io::Result<ExitStatus> {
    let diagnostic = command.get_envs().any(|(key, value)| key == "COOP_SPLITSCREEN_DIAGNOSTIC" && value.is_some());
    let publisher = Publisher::create()?;
    let mut child = command
        .env(ENVIRONMENT_KEY, publisher.name())
        .stdin(Stdio::null())
        .stdout(output.try_clone()?)
        .stderr(output.try_clone()?)
        .spawn()?;
    let process = child.id();
    let probe = File::open(log_path).and_then(|file| Probe::connect(process, file))
        .inspect_err(|error| eprintln!("CoopSplitscreenVodka: could not observe Story state: {error}")).ok();
    with_inputs(process, output, slots, publisher, probe, runtime, data, diagnostic, || child.wait())
}

pub(crate) fn official_input(process: u32, runtime: &Path) -> io::Result<()> {
    use std::os::windows::io::{AsRawHandle, FromRawHandle, OwnedHandle};
    use windows_sys::Win32::{Foundation::WAIT_OBJECT_0, System::Threading::{
        INFINITE, OpenProcess, PROCESS_SYNCHRONIZE, WaitForSingleObject,
    }};
    let name = std::env::var(ENVIRONMENT_KEY).map_err(|_| io::ErrorKind::InvalidInput)?;
    let publisher = Publisher::attach(name, process)?;
    // SAFETY: the worker only needs to wait for the original host to exit.
    let process_handle = unsafe { OpenProcess(PROCESS_SYNCHRONIZE, 0, process) };
    if process_handle.is_null() { return Err(io::Error::last_os_error()); }
    // SAFETY: OpenProcess returned a new handle owned by this worker.
    let host = unsafe { OwnedHandle::from_raw_handle(process_handle) };
    let mut output = File::create(runtime.join("input.log"))?;
    log(&mut output, format_args!("official launcher host={process} build={}", env!("COOP_BUILD_ID")));
    let slots = controllers::load(runtime).unwrap_or(controllers::DEFAULT_SLOTS);
    let data = std::env::var_os("LARP_DATA_DIR").map(std::path::PathBuf::from)
        .filter(|p| p.is_absolute()).unwrap_or_else(|| runtime.join("no-profile"));
    with_inputs(process, output, slots, publisher, None, runtime, &data, false, || {
        // SAFETY: host stays alive throughout the wait and has SYNCHRONIZE access.
        if unsafe { WaitForSingleObject(host.as_raw_handle(), INFINITE) } == WAIT_OBJECT_0 {
            Ok(())
        } else {
            Err(io::Error::last_os_error())
        }
    })
}

fn with_inputs<T>(
    process: u32, mut output: File, slots: [u8; 4], mut publisher: Publisher,
    probe: Option<Probe>, runtime: &Path, data: &Path, diagnostic: bool,
    wait: impl FnOnce() -> io::Result<T>,
) -> io::Result<T> {
    let running = AtomicBool::new(true);
    let pads = Mutex::new(std::array::from_fn(|i| PlayerInput {
        slot: i as u8 + 1, ..Default::default()
    }));
    thread::scope(|scope| {
        // An empty XInput slot can block. Give each slot its own poller so
        // unplugged pads never delay keyboard input or another player's pad.
        for slot in 1..=4 {
            let (running, pads) = (&running, &pads);
            if let Err(error) = thread::Builder::new().name(format!("coop-pad-{slot}"))
                .spawn_scoped(scope, move || poll_pad(slot, running, pads)) {
                eprintln!("CoopSplitscreenVodka: XInput {slot} worker could not start: {error}");
            }
        }
        if let Err(error) = thread::Builder::new().name("coop-diagnostics".into()).spawn_scoped(
            scope,
            || {
                run(process, &running, &mut output, slots, &mut publisher, probe, runtime, data, &pads, diagnostic);
            },
        ) {
            eprintln!("CoopSplitscreenVodka: diagnostics worker could not start: {error}");
        }
        let status = wait();
        running.store(false, Ordering::Relaxed);
        status
    })
}

fn run(
    process: u32,
    running: &AtomicBool,
    output: &mut File,
    slots: [u8; 4],
    publisher: &mut Publisher,
    probe: Option<Probe>,
    runtime: &Path,
    data: &Path,
    pads: &Mutex<[PlayerInput; 4]>,
    diagnostic: bool,
) {
    let panel = create_window();
    match &panel {
        Ok(_) => log(output, format_args!("diagnostics ready (F11), build {}", env!("COOP_BUILD_ID"))),
        Err(error) => log(output, format_args!("diagnostics window could not start: {error}")),
    }
    log(output, format_args!("input bridge ready; devices {}", slots.map(device_label).join(", ")));
    let window = panel.as_ref().map_or(null_mut(), |(window, _)| *window);
    keyboard::register_mouse(window);
    panel_loop(window, process, running, output, slots, publisher, probe, runtime, data, pads, diagnostic);
    publisher.publish_menu(MenuFrame::CLOSED);
    publisher.publish(false, slots.map(|slot| PlayerInput { slot, ..Default::default() }));
    if let Ok((window, module)) = panel {
        // SAFETY: both resources belong to this thread and module.
        unsafe {
            DestroyWindow(window);
            UnregisterClassW(w!("CoopSplitscreenVodka.Diagnostics"), module);
        }
    }
}

fn create_window() -> io::Result<(HWND, windows_sys::Win32::Foundation::HINSTANCE)> {
    // SAFETY: a null name selects this launcher executable.
    let module = unsafe { GetModuleHandleW(null()) };
    let class = w!("CoopSplitscreenVodka.Diagnostics");
    let wc = WNDCLASSW {
        lpfnWndProc: Some(panel_proc),
        hInstance: module,
        lpszClassName: class,
        ..WNDCLASSW::default()
    };
    // SAFETY: the module is the launcher executable. Class and title
    // are static strings; this thread owns the window and pumps its messages.
    unsafe {
        if RegisterClassW(&wc) == 0 {
            return Err(io::Error::last_os_error());
        }
        let hwnd = CreateWindowExW(
            WS_EX_TOOLWINDOW | WS_EX_NOACTIVATE | WS_EX_LAYERED | WS_EX_TRANSPARENT,
            class, w!("CoopSplitscreenVodka Diagnostics"), WS_POPUP,
            0, 0, WIDTH, HEIGHT, null_mut(), null_mut(), module, null(),
        );
        if hwnd.is_null() || SetLayeredWindowAttributes(hwnd, 0, 255, LWA_ALPHA) == 0 {
            let error = io::Error::last_os_error();
            if !hwnd.is_null() { DestroyWindow(hwnd); }
            UnregisterClassW(class, module);
            return Err(error);
        }
        Ok((hwnd, module))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn diagnostic_window_starts_hidden_and_does_not_activate() {
        let (window, module) = create_window().expect("register and create diagnostic window");
        // SAFETY: the test owns the window and tears it down on this thread.
        let (hidden, no_activate) = unsafe {
            let hidden = IsWindowVisible(window) == 0;
            let styles = GetWindowLongPtrW(window, GWL_EXSTYLE) as u32;
            let no_activate = styles & WS_EX_NOACTIVATE != 0;
            DestroyWindow(window);
            UnregisterClassW(w!("CoopSplitscreenVodka.Diagnostics"), module);
            (hidden, no_activate)
        };
        assert!(hidden);
        assert!(no_activate);
    }
}

fn panel_loop(
    window: HWND,
    process: u32,
    running: &AtomicBool,
    output: &mut File,
    slots: [u8; 4],
    publisher: &mut Publisher,
    mut probe: Option<Probe>,
    runtime: &Path,
    data: &Path,
    pads: &Mutex<[PlayerInput; 4]>,
    diagnostic: bool,
) {
    let mut hotkey = ForegroundKey::default();
    let mut menu = Menu::new(slots);
    let mut keys: [ForegroundKey; 6] = std::array::from_fn(|_| ForegroundKey::default());
    let mut last_menu_key = 0u32;
    let mut saves: Vec<u16> = Vec::new();
    let mut suppress_until_release = false;
    let mut enabled = false;
    let mut shown = None;
    let mut next_probe = Instant::now();
    let mut story = StoryState::Unavailable;
    let mut message = MSG::default();
    let mut last_trigger_state = None;
    let mut next_input_report = Instant::now();
    while running.load(Ordering::Relaxed) {
        // SAFETY: the window and messages belong to this thread.
        unsafe {
            while PeekMessageW(&mut message, null_mut(), 0, 0, PM_REMOVE) != 0 {
                if message.message == WM_QUIT {
                    return;
                }
                DispatchMessageW(&message);
            }
        }
        let target = host_client(process);
        let now = Instant::now();
        if now >= next_probe && let Some(probe) = &mut probe {
            next_probe = now + Duration::from_millis(250);
            let state = probe.sample();
            if story != state {
                story = state;
                log(output, format_args!("story state: {}", story.label()));
            }
        }
        let mouse = keyboard::take_mouse();
        let pads = *pads.lock().unwrap();
        let was_testing = menu.testing_p2;
        menu.connected = pads.map(|pad| pad.connected != 0);
        if target.is_some() { menu.assign_defaults(); }
        menu.routed = publisher.route_ready();
        menu.observe(publisher.result());
        menu.check_route();
        let pad_buttons = pads.iter().fold(0, |held, pad| held | pad.buttons);
        let nav = [
            (VK_UP, XINPUT_GAMEPAD_DPAD_UP), (VK_DOWN, XINPUT_GAMEPAD_DPAD_DOWN),
            (VK_LEFT, XINPUT_GAMEPAD_DPAD_LEFT), (VK_RIGHT, XINPUT_GAMEPAD_DPAD_RIGHT),
            (VK_RETURN, XINPUT_GAMEPAD_A), (VK_ESCAPE, XINPUT_GAMEPAD_B),
        ].map(|(vk, button)| target.map(|_| {
            (unsafe { GetAsyncKeyState(i32::from(vk)) < 0 }) || pad_buttons & button != 0
        }));
        let pressed: [bool; 6] = std::array::from_fn(|i| keys[i].pressed(nav[i]));
        let menu_key = publisher.menu_key();
        let menu_was_open = menu.open;
        if menu_key.wrapping_sub(last_menu_key) & 1 != 0 {
            menu.open = !menu.open;
            if menu.open && !menu.has_p2() {
                saves = coop_splitscreen_vodka::profiles::story_slots(data)
                    .into_iter().map(|slot| slot.number).collect();
                if !saves.iter().any(|slot| slot + 1 == menu.story_slot) {
                    menu.story_slot = if saves.len() == 1 { saves[0] + 1 } else { 0 };
                }
            }
        } else if menu.open {
            let previous = menu.slots;
            let previous_command = menu.command;
            if pressed[5] { menu.open = false; }
            else {
                if pressed[0] { menu.move_row(-1); }
                if pressed[1] { menu.move_row(1); }
                if !diagnostic || menu.row < 2 {
                    if pressed[2] { menu.change(-1, &saves); }
                    if pressed[3] { menu.change(1, &saves); }
                }
                if pressed[4] && (!diagnostic || menu.row < 2) { menu.activate(&saves); }
            }
            if previous != menu.slots || previous_command != menu.command {
                if let Err(error) = controllers::save(runtime, menu.slots) {
                    log(output, format_args!("could not save devices locally: {error}"));
                }
            }
        }
        last_menu_key = menu_key;
        if menu_was_open != menu.open {
            log(output, format_args!("in-game menu {}", if menu.open { "opened" } else { "closed" }));
        }
        if was_testing != menu.testing_p2 {
            log(output, format_args!("Story input device: P{} (one local player)", if menu.testing_p2 { 2 } else { 1 }));
        }
        let mut players = menu.slots.map(|slot| {
            match slot {
                KEYBOARD if target.is_some() => keyboard::sample(mouse),
                1..=4 if target.is_some() => pads[usize::from(slot - 1)],
                _ => PlayerInput { slot, ..Default::default() },
            }
        });
        let raw = [players[0], players[1]];
        if was_testing != menu.testing_p2 || (menu_was_open && !menu.open) {
            suppress_until_release = true;
        } else if nav.iter().all(|key| *key == Some(false)) {
            let selected = raw[usize::from(menu.testing_p2)];
            if selected.buttons == 0 && selected.left_trigger <= 30 && selected.right_trigger <= 30 {
                suppress_until_release = false;
            }
        }
        let blocked = menu.open || menu_was_open || suppress_until_release;
        if blocked {
            players = players.map(|input| PlayerInput {
                slot: input.slot, connected: input.connected, ..Default::default()
            });
        }
        if menu.testing_p2 {
            players[0].reserved = coop_splitscreen_vodka::input_bridge::TEST_P2_ON_STORY;
        }
        players[1].reserved = menu.command;
        players[2].reserved = menu.story_slot;
        players[3].reserved = menu.appearance;
        let frame = publisher.publish(target.is_some(), players);
        if diagnostic || menu.testing_p2 {
            let held = raw.map(|p| (p.slot, p.connected, p.left_trigger > 30, p.right_trigger > 30));
            let state = (held, blocked, target.is_some(), publisher.route_ready());
            if last_trigger_state != Some(state) || now >= next_input_report {
                last_trigger_state = Some(state);
                next_input_report = now + Duration::from_secs(1);
                // SAFETY: monotonic system uptime also used by the native probe.
                let ms = unsafe { GetTickCount64() };
                let [p1, p2, ..] = frame.players;
                log(output, format_args!(
                    "coop-diag host ms={ms} seq={} focus={} menu_blocked={blocked} sdl_ready={} \
                     p1_slot={} raw_lt_rt={}/{} published_lt_rt={}/{} \
                     p2_slot={} raw_lt_rt={}/{} published_lt_rt={}/{}",
                    frame.sequence, frame.focused, state.3, p1.slot, raw[0].left_trigger, raw[0].right_trigger,
                    p1.left_trigger, p1.right_trigger, p2.slot, raw[1].left_trigger, raw[1].right_trigger,
                    p2.left_trigger, p2.right_trigger));
            }
        }
        let snapshot = if menu.open {
            let [p1, p2, action, save, appearance] = menu.entries();
            if diagnostic {
                MenuFrame::open(menu.row, [&p1, &p2, "F7 outside F8 toggles the experiment",
                    "", "", "Diagnostic session", "Only input assignments apply here"])
            } else {
                let details = if menu.has_p2() {
                let (money, ammo) = publisher.p2_loadout();
                format!("P2 wallet ${money} · {ammo} rounds")
                } else { menu.connected_devices() };
                MenuFrame::open(menu.row, [&p1, &p2, &action, &save, &appearance, menu.label(), &details])
            }
        } else { MenuFrame::CLOSED };
        publisher.publish_menu(snapshot);
        // SAFETY: F11 is queried only while the VODKA child owns the foreground.
        let key = target.filter(|_| !window.is_null()).map(|_| unsafe { GetAsyncKeyState(i32::from(VK_F11)) < 0 });
        if hotkey.pressed(key) {
            enabled = !enabled;
            log(output, format_args!("diagnostics {}", if enabled { "opened" } else { "closed" }));
        }
        if let Some(area) = target.filter(|area| enabled && area.width >= WIDTH + 2 * MARGIN && area.height >= HEIGHT + 2 * MARGIN) {
            let snapshot = Snapshot {
                width: area.width,
                height: area.height,
                players: frame.players,
                story,
            };
            let previous = SNAPSHOT.replace(Some(snapshot));
            // SAFETY: own window. Placement never activates it or captures input.
            unsafe {
                if shown != Some(area) {
                    let x = area.left + area.width - WIDTH - MARGIN;
                    let y = area.top + MARGIN;
                    if SetWindowPos(window, HWND_TOPMOST, x, y, WIDTH, HEIGHT, SWP_NOACTIVATE | SWP_SHOWWINDOW) != 0 {
                        shown = Some(area);
                    }
                }
                if previous != Some(snapshot) {
                    InvalidateRect(window, null(), 0);
                }
            }
        } else if shown.take().is_some() {
            // SAFETY: own window, hidden while another app has focus.
            unsafe { ShowWindow(window, SW_HIDE); }
        }
        thread::sleep(Duration::from_millis(if target.is_some() { 16 } else { 60 }));
    }
}
