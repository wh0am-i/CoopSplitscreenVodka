// SPDX-License-Identifier: GPL-3.0-or-later

use crate::hotkey::ForegroundKey;
use std::{
    cell::Cell,
    fs::File,
    io::{self, Write},
    process::{Command, ExitStatus, Stdio},
    ptr::{null, null_mut},
    sync::atomic::{AtomicBool, Ordering},
    thread,
    time::{Duration, Instant},
};
use windows_sys::{
    Win32::{
        Foundation::{COLORREF, HWND, LPARAM, LRESULT, POINT, RECT, WPARAM},
        Graphics::Gdi::*,
        System::LibraryLoader::GetModuleHandleW,
        UI::{
            Input::{
                KeyboardAndMouse::{GetAsyncKeyState, VK_F11},
                XboxController::{XINPUT_STATE, XInputGetState},
            },
            WindowsAndMessaging::*,
        },
    },
    w,
};

const WIDTH: i32 = 360;
const HEIGHT: i32 = 156;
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
    controllers: u8,
}

thread_local! {
    static SNAPSHOT: Cell<Snapshot> = const { Cell::new(Snapshot { width: 0, height: 0, controllers: 0 }) };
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
            || !GetWindow(hwnd, GW_OWNER).is_null()
            || IsIconic(hwnd) != 0
            || GetClientRect(hwnd, &mut client) == 0
            || ClientToScreen(hwnd, &mut origin) == 0
        {
            return None;
        }
    }
    let width = client.right - client.left;
    let height = client.bottom - client.top;
    (width >= WIDTH + 2 * MARGIN && height >= HEIGHT + 2 * MARGIN).then_some(ClientArea {
        left: origin.x,
        top: origin.y,
        width,
        height,
    })
}

fn controllers() -> u8 {
    (0..4).fold(0, |mask, slot| {
        let mut state = XINPUT_STATE::default();
        // SAFETY: the index is within XInput's four slots and state is writable.
        let connected = unsafe { XInputGetState(slot, &mut state) } == 0;
        mask | (u8::from(connected) << slot)
    })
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
        let snapshot = SNAPSHOT.get();
        let slots = (0..4)
            .filter(|slot| snapshot.controllers & (1 << slot) != 0)
            .map(|slot| (slot + 1).to_string())
            .collect::<Vec<_>>()
            .join(", ");
        let body = rgb(201, 216, 227);
        label(dc, 47, concat!("Build  ", env!("COOP_BUILD_ID")), body);
        label(dc, 67, &format!("Window client  {} × {}", snapshot.width, snapshot.height), body);
        label(dc, 87, &format!("XInput controllers  {}", if slots.is_empty() { "none" } else { &slots }), body);
        label(dc, 121, "F11  Close diagnostics", rgb(109, 219, 204));
        if !original.is_null() {
            SelectObject(dc, original);
        }
        EndPaint(hwnd, &paint);
    }
}

unsafe extern "system" fn panel_proc(hwnd: HWND, message: u32, wparam: WPARAM, lparam: LPARAM) -> LRESULT {
    match message {
        WM_ERASEBKGND => 1,
        WM_PAINT => {
            paint(hwnd);
            0
        }
        // SAFETY: the system supplied this window message and its parameters.
        _ => unsafe { DefWindowProcW(hwnd, message, wparam, lparam) },
    }
}

pub(crate) fn run_game(mut command: Command, mut output: File) -> io::Result<ExitStatus> {
    let mut child = command
        .stdin(Stdio::null())
        .stdout(output.try_clone()?)
        .stderr(output.try_clone()?)
        .spawn()?;
    let process = child.id();
    let running = AtomicBool::new(true);
    thread::scope(|scope| {
        if let Err(error) = thread::Builder::new().name("coop-diagnostics".into()).spawn_scoped(
            scope,
            || run(process, &running, &mut output),
        ) {
            eprintln!("CoopSplitscreenVodka: diagnostics worker could not start: {error}");
        }
        let status = child.wait();
        running.store(false, Ordering::Relaxed);
        status
    })
}

fn run(process: u32, running: &AtomicBool, output: &mut File) {
    let (window, module) = match create_window() {
        Ok(window) => window,
        Err(error) => {
            log(output, format_args!("diagnostics window could not start: {error}"));
            return;
        }
    };
    log(output, format_args!("diagnostics ready (F11), build {}", env!("COOP_BUILD_ID")));
    panel_loop(window, process, running, output);
    // SAFETY: both resources belong to this thread and module.
    unsafe {
        DestroyWindow(window);
        UnregisterClassW(w!("CoopSplitscreenVodka.Diagnostics"), module);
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

fn panel_loop(window: HWND, process: u32, running: &AtomicBool, output: &mut File) {
    let mut hotkey = ForegroundKey::default();
    let mut enabled = false;
    let mut shown = None;
    let mut next_sample = Instant::now();
    let mut message = MSG::default();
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
        // SAFETY: F11 is queried only while the VODKA child owns the foreground.
        let key = target.map(|_| unsafe { GetAsyncKeyState(i32::from(VK_F11)) < 0 });
        if hotkey.pressed(key) {
            enabled = !enabled;
            next_sample = Instant::now();
            log(output, format_args!("diagnostics {}", if enabled { "opened" } else { "closed" }));
        }
        if let Some(area) = target.filter(|_| enabled) {
            let now = Instant::now();
            let previous = SNAPSHOT.get();
            let snapshot = Snapshot {
                width: area.width,
                height: area.height,
                controllers: if now >= next_sample {
                    next_sample = now + Duration::from_millis(500);
                    controllers()
                } else {
                    previous.controllers
                },
            };
            SNAPSHOT.set(snapshot);
            // SAFETY: own window. Placement never activates it or captures input.
            unsafe {
                if shown != Some(area) {
                    let x = area.left + area.width - WIDTH - MARGIN;
                    let y = area.top + MARGIN;
                    if SetWindowPos(window, HWND_TOPMOST, x, y, WIDTH, HEIGHT, SWP_NOACTIVATE | SWP_SHOWWINDOW) != 0 {
                        shown = Some(area);
                    }
                }
                if previous != snapshot {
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
