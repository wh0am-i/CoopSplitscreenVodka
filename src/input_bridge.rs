// SPDX-License-Identifier: GPL-3.0-or-later

use std::{
    io,
    os::windows::io::{AsRawHandle, FromRawHandle, OwnedHandle},
    ptr::{NonNull, null},
    sync::atomic::{AtomicU32, AtomicU64, Ordering::SeqCst},
    time::{SystemTime, UNIX_EPOCH},
};
use windows_sys::Win32::{
    Foundation::{ERROR_ALREADY_EXISTS, GetLastError, INVALID_HANDLE_VALUE},
    System::{
        Memory::{
            CreateFileMappingW, FILE_MAP_READ, FILE_MAP_WRITE, MEMORY_MAPPED_VIEW_ADDRESS,
            MapViewOfFile, OpenFileMappingW, PAGE_READWRITE, UnmapViewOfFile,
        },
        SystemInformation::GetTickCount64,
    },
};

pub const ENVIRONMENT_KEY: &str = "COOP_SPLITSCREEN_VODKA_INPUT";
const NAME_PREFIX: &str = "Local\\CoopSplitscreenVodka.Input.v4.";
const MAGIC: u32 = u32::from_le_bytes(*b"CSV4");
const STALE_AFTER_MS: u64 = 750;
// V1, players[0].reserved only. The prototype command stays on players[1].
pub const TEST_P2_ON_STORY: u16 = 0x5032;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
#[repr(C)]
pub struct PlayerInput {
    pub slot: u8,
    pub connected: u8,
    pub left_trigger: u8,
    pub right_trigger: u8,
    pub buttons: u16,
    pub left_x: i16,
    pub left_y: i16,
    pub right_x: i16,
    pub right_y: i16,
    pub reserved: u16,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
#[repr(C)]
pub struct InputFrame {
    pub sequence: u32,
    pub focused: u32,
    pub players: [PlayerInput; 4],
}

const _: () = assert!(size_of::<InputFrame>() == 72);

const MENU_LINES: usize = 7;
const MENU_LINE_BYTES: usize = 80;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[repr(C)]
pub struct MenuFrame {
    pub revision: u32,
    pub selected: u32,
    pub lines: [[u8; MENU_LINE_BYTES]; MENU_LINES],
}

impl MenuFrame {
    pub const CLOSED: Self = Self { revision: 0, selected: 0, lines: [[0; MENU_LINE_BYTES]; MENU_LINES] };

    pub fn open(row: usize, lines: [&str; MENU_LINES]) -> Self {
        let mut frame = Self { selected: row as u32 + 1, ..Self::CLOSED };
        for (text, target) in lines.into_iter().zip(&mut frame.lines) {
            let mut size = text.len().min(MENU_LINE_BYTES - 1);
            while !text.is_char_boundary(size) { size -= 1; }
            target[..size].copy_from_slice(&text.as_bytes()[..size]);
        }
        frame
    }
}

const _: () = assert!(size_of::<MenuFrame>() == 568);

#[repr(C)]
struct Page {
    magic: AtomicU32,
    sequence: AtomicU32,
    focused: AtomicU32,
    heartbeat: AtomicU64,
    players: [[AtomicU32; 4]; 4],
    result: AtomicU32,
    route_ready: AtomicU32,
    menu_key: AtomicU32,
    menu_sequence: AtomicU32,
    menu_selected: AtomicU32,
    menu_lines: [[AtomicU32; MENU_LINE_BYTES / 4]; MENU_LINES],
    p2_loadout: AtomicU64,
}

fn pack(input: PlayerInput) -> [u32; 4] {
    let axes = |x: i16, y: i16| u32::from(x as u16) | (u32::from(y as u16) << 16);
    [
        u32::from_le_bytes([input.slot, input.connected, input.left_trigger, input.right_trigger]),
        u32::from(input.buttons) | (u32::from(input.reserved) << 16),
        axes(input.left_x, input.left_y),
        axes(input.right_x, input.right_y),
    ]
}

fn unpack([flags, buttons, left, right]: [u32; 4]) -> PlayerInput {
    let [slot, connected, left_trigger, right_trigger] = flags.to_le_bytes();
    PlayerInput {
        slot, connected, left_trigger, right_trigger, buttons: buttons as u16,
        left_x: left as i16, left_y: (left >> 16) as i16,
        right_x: right as i16, right_y: (right >> 16) as i16, reserved: (buttons >> 16) as u16,
    }
}

struct View {
    page: NonNull<Page>,
    _mapping: OwnedHandle,
}

// SAFETY: the mapping stays live until this owner drops it. Both process
// views access every shared field through naturally aligned atomics.
unsafe impl Send for View {}
unsafe impl Sync for View {}

impl View {
    fn map(mapping: OwnedHandle, access: u32) -> io::Result<Self> {
        // SAFETY: a live section handle and a view covering the shared page.
        let view = unsafe { MapViewOfFile(mapping.as_raw_handle(), access, 0, 0, size_of::<Page>()) };
        let page = NonNull::new(view.Value.cast()).ok_or_else(io::Error::last_os_error)?;
        Ok(Self { page, _mapping: mapping })
    }

    fn page(&self) -> &Page {
        // SAFETY: the pointer belongs to our mapped view and Page contains only atomics.
        unsafe { self.page.as_ref() }
    }
}

impl Drop for View {
    fn drop(&mut self) {
        // SAFETY: this owner unmaps its own view exactly once.
        unsafe { UnmapViewOfFile(MEMORY_MAPPED_VIEW_ADDRESS { Value: self.page.as_ptr().cast() }); }
    }
}

fn clock() -> u64 {
    // SAFETY: reads the monotonic system uptime shared by both processes.
    unsafe { GetTickCount64() }
}

pub struct Publisher {
    name: String,
    view: View,
    menu: MenuFrame,
}

impl Publisher {
    pub fn attach(name: String, owner: u32) -> io::Result<Self> {
        if !name.starts_with(&format!("{NAME_PREFIX}{owner}-")) {
            return Err(io::ErrorKind::InvalidInput.into());
        }
        let view = View::open(&name, FILE_MAP_READ | FILE_MAP_WRITE)?;
        Ok(Self { name, view, menu: MenuFrame::CLOSED })
    }

    pub fn create() -> io::Result<Self> {
        let now = SystemTime::now().duration_since(UNIX_EPOCH).map_err(io::Error::other)?;
        let name = format!("{NAME_PREFIX}{}-{}", std::process::id(), now.as_nanos());
        let wide: Vec<_> = name.encode_utf16().chain([0]).collect();
        // SAFETY: no file backing, the byte size is nonzero, and wide is terminated.
        let handle = unsafe {
            CreateFileMappingW(INVALID_HANDLE_VALUE, null(), PAGE_READWRITE, 0, size_of::<Page>() as u32, wide.as_ptr())
        };
        if handle.is_null() { return Err(io::Error::last_os_error()); }
        // SAFETY: query the create result before any other Windows call.
        let existed = unsafe { GetLastError() } == ERROR_ALREADY_EXISTS;
        // SAFETY: a valid handle returned by CreateFileMappingW, now owned here.
        let mapping = unsafe { OwnedHandle::from_raw_handle(handle) };
        if existed {
            return Err(io::ErrorKind::AlreadyExists.into());
        }
        let view = View::map(mapping, FILE_MAP_WRITE)?;
        view.page().magic.store(MAGIC, SeqCst);
        Ok(Self { name, view, menu: MenuFrame::CLOSED })
    }

    pub fn name(&self) -> &str { &self.name }

    pub fn result(&self) -> (u16, u16) {
        let word = self.view.page().result.load(SeqCst);
        (word as u16, (word >> 16) as u16)
    }

    pub fn route_ready(&self) -> bool { self.view.page().route_ready.load(SeqCst) != 0 }

    pub fn menu_key(&self) -> u32 { self.view.page().menu_key.load(SeqCst) }

    pub fn p2_loadout(&self) -> (u32, u32) {
        let value = self.view.page().p2_loadout.load(SeqCst);
        (value as u32, (value >> 32) as u32)
    }

    pub fn publish_menu(&mut self, frame: MenuFrame) {
        if self.menu == frame { return; }
        self.menu = frame;
        let page = self.view.page();
        page.menu_sequence.fetch_add(1, SeqCst);
        page.menu_selected.store(frame.selected, SeqCst);
        for (words, line) in page.menu_lines.iter().zip(frame.lines) {
            for (word, bytes) in words.iter().zip(line.chunks_exact(4)) {
                word.store(u32::from_le_bytes(bytes.try_into().unwrap()), SeqCst);
            }
        }
        page.menu_sequence.fetch_add(1, SeqCst);
    }

    pub fn publish(&mut self, focused: bool, players: [PlayerInput; 4]) -> InputFrame {
        let page = self.view.page();
        page.sequence.fetch_add(1, SeqCst);
        page.focused.store(u32::from(focused), SeqCst);
        let players = players.map(|player| {
            if focused && player.connected != 0 {
                player
            } else {
                PlayerInput { slot: player.slot, reserved: player.reserved, ..PlayerInput::default() }
            }
        });
        for (shared, player) in page.players.iter().zip(players) {
            for (word, value) in shared.iter().zip(pack(player)) {
                word.store(value, SeqCst);
            }
        }
        page.heartbeat.store(clock(), SeqCst);
        let sequence = page.sequence.fetch_add(1, SeqCst).wrapping_add(1);
        InputFrame { sequence, focused: u32::from(focused), players }
    }
}

pub struct Reader(View);

impl View {
    fn open(name: &str, access: u32) -> io::Result<Self> {
        let suffix = name.strip_prefix(NAME_PREFIX).unwrap_or_default();
        if suffix.is_empty() || !suffix.bytes().all(|byte| byte.is_ascii_digit() || byte == b'-') {
            return Err(io::ErrorKind::InvalidInput.into());
        }
        let wide: Vec<_> = name.encode_utf16().chain([0]).collect();
        // SAFETY: the name is terminated and the requested access is for this mapping.
        let handle = unsafe { OpenFileMappingW(access, 0, wide.as_ptr()) };
        if handle.is_null() { return Err(io::Error::last_os_error()); }
        // SAFETY: transfer the valid handle returned by OpenFileMappingW.
        let view = View::map(unsafe { OwnedHandle::from_raw_handle(handle) }, access)?;
        if view.page().magic.load(SeqCst) != MAGIC {
            return Err(io::ErrorKind::InvalidData.into());
        }
        Ok(view)
    }
}

impl Reader {
    pub fn open(name: &str) -> io::Result<Self> {
        View::open(name, FILE_MAP_READ).map(Self)
    }

    pub fn read(&self) -> Option<InputFrame> {
        self.read_at(clock())
    }

    pub fn menu(&self) -> Option<MenuFrame> {
        let page = self.0.page();
        for _ in 0..3 {
            let revision = page.menu_sequence.load(SeqCst);
            if revision & 1 != 0 { continue; }
            let selected = page.menu_selected.load(SeqCst);
            let mut frame = MenuFrame { revision, selected, ..MenuFrame::CLOSED };
            if selected != 0 {
                for (line, words) in frame.lines.iter_mut().zip(&page.menu_lines) {
                    for (bytes, word) in line.chunks_exact_mut(4).zip(words) {
                        bytes.copy_from_slice(&word.load(SeqCst).to_le_bytes());
                    }
                }
            }
            if revision == page.menu_sequence.load(SeqCst) {
                let heartbeat = page.heartbeat.load(SeqCst);
                return (heartbeat != 0 && clock().saturating_sub(heartbeat) <= STALE_AFTER_MS)
                    .then_some(frame);
            }
        }
        None
    }

    fn read_at(&self, now: u64) -> Option<InputFrame> {
        let page = self.0.page();
        for _ in 0..3 {
            let sequence = page.sequence.load(SeqCst);
            if sequence & 1 != 0 { continue; }
            let focused = page.focused.load(SeqCst);
            let players = page.players.each_ref().map(|slot| unpack(slot.each_ref().map(|word| word.load(SeqCst))));
            let heartbeat = page.heartbeat.load(SeqCst);
            if sequence == page.sequence.load(SeqCst) {
                return (heartbeat != 0 && now.saturating_sub(heartbeat) <= STALE_AFTER_MS)
                    .then_some(InputFrame { sequence, focused, players });
            }
        }
        None
    }
}

pub struct Reply(View);

impl Reply {
    pub fn open(name: &str) -> io::Result<Self> {
        View::open(name, FILE_MAP_READ | FILE_MAP_WRITE).map(Self)
    }

    pub fn publish(&self, token: u16, status: u16) {
        self.0.page().result.store(u32::from(token) | (u32::from(status) << 16), SeqCst);
    }

    pub fn set_route_ready(&self, ready: bool) {
        self.0.page().route_ready.store(u32::from(ready), SeqCst);
    }

    pub fn toggle_menu(&self) { self.0.page().menu_key.fetch_add(1, SeqCst); }

    pub fn publish_loadout(&self, money: u32, ammo: u32) {
        self.0.page().p2_loadout.store(u64::from(money) | (u64::from(ammo) << 32), SeqCst);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn command_survives_bridge_even_when_gameplay_input_is_neutral() {
        let mut writer = Publisher::create().unwrap();
        let reader = Reader::open(writer.name()).unwrap();
        let reply = Reply::open(writer.name()).unwrap();
        let mut players = [PlayerInput::default(); 4];
        players[1] = PlayerInput { slot: 5, reserved: 3, ..PlayerInput::default() };
        writer.publish(true, players);
        assert_eq!(reader.read().unwrap().players[1].reserved, 3);
        writer.publish(false, players);
        let frame = reader.read().unwrap();
        assert_eq!(frame.focused, 0);
        assert_eq!(frame.players[1].reserved, 3);
        reply.publish(3, 4);
        assert_eq!(writer.result(), (3, 4));
        assert_eq!(frame.players[1].buttons, 0);
    }

    #[test]
    fn mapping_keeps_players_separate_and_neutralizes_on_focus_loss() {
        let mut writer = Publisher::create().unwrap();
        let reader = Reader::open(writer.name()).unwrap();
        assert!(reader.read().is_none());
        let first = PlayerInput { slot: 1, connected: 1, buttons: 0x1000, left_y: -32768, ..Default::default() };
        let second = PlayerInput { slot: 4, connected: 1, right_y: 32767, left_trigger: 255, ..Default::default() };
        let pad_inputs = [first, second, PlayerInput::default(), PlayerInput::default()];
        let frame = writer.publish(true, pad_inputs);
        assert_eq!(reader.read(), Some(frame));
        assert_eq!(frame.players[..2], [first, second]);
        assert_eq!(reader.read_at(clock() + STALE_AFTER_MS + 250), None);
        writer.publish(false, pad_inputs);
        let neutral = reader.read().unwrap();
        assert_eq!(neutral.focused, 0);
        assert_eq!(neutral.players[1], PlayerInput { slot: 4, ..Default::default() });
    }

    #[test]
    #[ignore = "requires the compiled DLL path in COOP_TEST_MODULE"]
    fn native_module_reads_input_from_another_process() {
        use std::time::Duration;
        use windows_sys::Win32::System::LibraryLoader::{GetProcAddress, LoadLibraryW};

        let players = [
            PlayerInput { slot: 3, connected: 1, left_x: 1234, buttons: 0x1000, ..Default::default() },
            PlayerInput { slot: 1, connected: 1, right_trigger: 255, buttons: 0x2000, ..Default::default() },
            PlayerInput::default(), PlayerInput::default(),
        ];
        if let Ok(name) = std::env::var(ENVIRONMENT_KEY) {
            assert!(!name.is_empty());
            use std::os::windows::ffi::OsStrExt;
            let path = std::env::var_os("COOP_TEST_MODULE").expect("compiled DLL test path");
            let wide: Vec<_> = path.encode_wide().chain([0]).collect();
            // SAFETY: the harness passes the DLL it just built, as a terminated path.
            let module = unsafe { LoadLibraryW(wide.as_ptr()) };
            assert!(!module.is_null(), "{}", io::Error::last_os_error());
            let address = unsafe { GetProcAddress(module, c"coop_splitscreen_vodka_read_inputs_v1".as_ptr().cast()) };
            let address = address.expect("input ABI export");
            type Read = unsafe extern "C" fn(*mut InputFrame, u32) -> i32;
            // SAFETY: this is the versioned export with the same signature as this crate.
            let read: Read = unsafe { std::mem::transmute(address) };
            let mut frame = InputFrame::default();
            let result = unsafe { read(&mut frame, size_of::<InputFrame>() as u32) };
            assert_eq!(result, 1);
            assert_eq!(frame.players, players);
            let lookup = |name: &std::ffi::CStr| {
                unsafe { GetProcAddress(module, name.as_ptr().cast()) }.expect("adapter export")
            };
            // SAFETY: the harness loaded this build's DLL and uses its declared signatures.
            unsafe {
                let init: extern "C" fn(u32) -> bool = std::mem::transmute(lookup(c"SDL_Init"));
                let update: extern "C" fn() = std::mem::transmute(lookup(c"SDL_UpdateGamepads"));
                let open: extern "C" fn(u32) -> *mut core::ffi::c_void =
                    std::mem::transmute(lookup(c"SDL_OpenGamepad"));
                let axis: extern "C" fn(*mut core::ffi::c_void, i32) -> i16 =
                    std::mem::transmute(lookup(c"SDL_GetGamepadAxis"));
                let button: extern "C" fn(*mut core::ffi::c_void, i32) -> bool =
                    std::mem::transmute(lookup(c"SDL_GetGamepadButton"));
                let report: extern "C" fn(u16, u16) =
                    std::mem::transmute(lookup(c"coop_splitscreen_vodka_report_story_v1"));
                let read_menu: extern "C" fn(*mut MenuFrame, u32) -> i32 =
                    std::mem::transmute(lookup(c"coop_splitscreen_vodka_read_menu_v1"));
                let toggle_menu: extern "C" fn() =
                    std::mem::transmute(lookup(c"coop_splitscreen_vodka_toggle_menu_v1"));
                assert!(init(0x2000));
                update();
                let pad = open(1);
                assert!(!pad.is_null());
                assert!(open(2).is_null());
                assert_eq!(axis(pad, 0), 1234);
                assert_eq!(axis(pad, 5), 0);
                assert!(button(pad, 0));
                assert!(!button(pad, 1));
                report(5, 4);
                let mut menu = MenuFrame::CLOSED;
                assert_eq!(read_menu(&mut menu, size_of::<MenuFrame>() as u32), 1);
                assert_eq!(menu.selected, 2);
                assert_eq!(&menu.lines[1][..9], b"P2 device");
                toggle_menu();
                for (request, expected) in [(1, TEST_P2_ON_STORY), (2, 0)] {
                    report(request, 1);
                    let deadline = std::time::Instant::now() + Duration::from_secs(5);
                    loop {
                        if read(&mut frame, size_of::<InputFrame>() as u32) != 0
                            && frame.players[0].reserved == expected { break; }
                        assert!(std::time::Instant::now() < deadline, "route switch timed out");
                        std::thread::sleep(Duration::from_millis(5));
                    }
                    update();
                    let p2 = expected != 0;
                    assert_eq!(axis(pad, 0), if p2 { 0 } else { 1234 });
                    assert_eq!(axis(pad, 5), if p2 { i16::MAX } else { 0 });
                    assert_eq!(button(pad, 0), !p2);
                    assert_eq!(button(pad, 1), p2);
                }
                report(5, 4);
            }
            return;
        }

        let mut publisher = Publisher::create().unwrap();
        publisher.publish(true, players);
        publisher.publish_menu(MenuFrame::open(1, ["P1 device", "P2 device", "Add", "", "", "Single view", ""]));
        let mut child = std::process::Command::new(std::env::current_exe().unwrap())
            .args(["--ignored", "--exact", "input_bridge::tests::native_module_reads_input_from_another_process"])
            .env(ENVIRONMENT_KEY, publisher.name())
            .spawn().unwrap();
        while child.try_wait().unwrap().is_none() {
            let mut players = players;
            if publisher.result() == (1, 1) { players[0].reserved = TEST_P2_ON_STORY; }
            publisher.publish(true, players);
            std::thread::sleep(Duration::from_millis(20));
        }
        assert!(child.wait().unwrap().success());
        assert!(publisher.route_ready());
        assert_eq!(publisher.result(), (5, 4));
        assert_eq!(publisher.menu_key(), 1);
    }
}
