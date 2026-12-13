// SPDX-License-Identifier: GPL-3.0-or-later

use std::{
    fs::File,
    io::{self, Read},
    os::windows::io::{AsRawHandle, FromRawHandle, OwnedHandle},
};
use windows_sys::Win32::System::{
    Diagnostics::Debug::ReadProcessMemory,
    Threading::{OpenProcess, PROCESS_VM_READ},
};

// Series X 1.0.2.1. The gameplay fields and camera anchor are documented
// by the VODKA v0.7.0 vehicle and first-person FOV implementations.
const BUILD_HASH: &str = "b99f876b74d4a77f03af5f878223b27bd647b5c35a79d5decd9f716504239e93";
const PE_TIMESTAMP: u32 = 1_794_606_036;
const IMAGE_SIZE: u32 = 184_995_840;
const CAMERA_ANCHOR: usize = 0x0507_3c20;
const CAMERA_BYTES: [u8; 9] = [0x48, 0x83, 0xec, 0x28, 0xe8, 0xa7, 0, 0, 0];
const FRONTEND: usize = 0x0984_8c01;
const GAME_PAUSE: usize = 0x0abb_e2e0;
const SYSTEM_PAUSE: usize = 0x0744_6278;
const LOCAL_PLAYER: usize = 0x0ab5_6e38;
const LOG_LIMIT: usize = 1024 * 1024;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum StoryState {
    WaitingForImage,
    UnsupportedImage,
    Unavailable,
    Frontend,
    Paused,
    NoPlayer,
    PlayerPresent,
}

impl StoryState {
    pub(crate) fn label(self) -> &'static str {
        match self {
            Self::WaitingForImage => "Waiting for game image",
            Self::UnsupportedImage => "Unrecognized game image",
            Self::Unavailable => "State unavailable",
            Self::Frontend => "Title menu",
            Self::Paused => "Paused",
            Self::NoPlayer => "Waiting for P1",
            Self::PlayerPresent => "P1 present",
        }
    }
}

#[derive(Default)]
struct Hints {
    known_build: Option<bool>,
    mapped_base: Option<usize>,
}

impl Hints {
    fn observe(&mut self, line: &str) {
        if let Some(build) = line.strip_prefix("build ")
            && let Some((_, hash)) = build.rsplit_once(" (")
            && let Some(hash) = hash.strip_suffix(')')
            && hash.len() == 64 && hash.bytes().all(|unit| unit.is_ascii_hexdigit())
        {
            self.known_build = Some(hash.eq_ignore_ascii_case(BUILD_HASH));
        }
        if let Some(mapping) = line.strip_prefix("mapped at ")
            && let Some((base, _)) = mapping.trim_start().split_once(" (preferred ")
            && let Some(base) = base.strip_prefix("0x")
            && let Ok(base) = usize::from_str_radix(base, 16)
        {
            self.mapped_base = Some(base);
        }
    }
}

fn identify_image(base: usize, mut read: impl FnMut(usize, &mut [u8]) -> bool) -> bool {
    if base < 0x1_0000 || base % 4096 != 0 || base.checked_add(IMAGE_SIZE as usize).is_none() {
        return false;
    }
    let mut dos = [0; 64];
    if !read(base, &mut dos) || &dos[..2] != b"MZ" { return false; }
    let pe = u32::from_le_bytes(dos[60..64].try_into().unwrap()) as usize;
    if !(64..=4096).contains(&pe) { return false; }
    let mut header = [0; 84];
    if !read(base + pe, &mut header) || &header[..6] != b"PE\0\0\x64\x86" {
        return false;
    }
    let stamp = u32::from_le_bytes(header[8..12].try_into().unwrap());
    let size = u32::from_le_bytes(header[80..84].try_into().unwrap());
    if stamp != PE_TIMESTAMP || size != IMAGE_SIZE || &header[24..26] != b"\x0b\x02" {
        return false;
    }
    let mut code = [0; CAMERA_BYTES.len()];
    read(base + CAMERA_ANCHOR, &mut code) && code == CAMERA_BYTES
}

fn read_story(base: usize, mut read: impl FnMut(usize, &mut [u8]) -> bool) -> StoryState {
    let mut frontend = [0];
    let mut pause = [0; 2];
    let mut system_pause = [0];
    let mut local_player = [0; 8];
    if !read(base + FRONTEND, &mut frontend) || !read(base + GAME_PAUSE, &mut pause)
        || !read(base + SYSTEM_PAUSE, &mut system_pause) || !read(base + LOCAL_PLAYER, &mut local_player)
    {
        return StoryState::Unavailable;
    }
    if frontend[0] != 0 { return StoryState::Frontend; }
    if pause != [0; 2] || system_pause[0] != 0 { return StoryState::Paused; }
    if local_player == [0; 8] { StoryState::NoPlayer } else { StoryState::PlayerPresent }
}

pub(crate) struct Probe {
    process: OwnedHandle,
    log: File,
    unread_line: Vec<u8>,
    remaining: usize,
    hints: Hints,
    image: Option<usize>,
    rejected: bool,
}

impl Probe {
    pub(crate) fn connect(pid: u32, log: File) -> io::Result<Self> {
        // SAFETY: pid identifies the live child we spawned. Only request read access.
        let process = unsafe { OpenProcess(PROCESS_VM_READ, 0, pid) };
        if process.is_null() { return Err(io::Error::last_os_error()); }
        // SAFETY: the valid handle is now owned by this probe.
        let process = unsafe { OwnedHandle::from_raw_handle(process) };
        Ok(Self {
            process, log, unread_line: Vec::new(), remaining: LOG_LIMIT,
            hints: Hints::default(), image: None, rejected: false,
        })
    }

    fn update_hints(&mut self) -> io::Result<()> {
        let mut buffer = [0; 8192];
        let limit = self.remaining.min(buffer.len());
        let read = self.log.read(&mut buffer[..limit])?;
        self.remaining -= read;
        self.unread_line.extend_from_slice(&buffer[..read]);
        if let Some(end) = self.unread_line.iter().rposition(|&byte| byte == b'\n') {
            for line in self.unread_line[..end].split(|&byte| byte == b'\n') {
                if let Ok(line) = std::str::from_utf8(line) {
                    self.hints.observe(line.trim_end());
                }
            }
            self.unread_line.drain(..=end);
        } else if self.unread_line.len() > 8192 {
            self.unread_line.clear();
        }
        Ok(())
    }

    fn read(&self, address: usize, bytes: &mut [u8]) -> bool {
        let mut count = 0;
        // SAFETY: the destination is writable. Windows checks the address in
        // the selected child; this process never dereferences it directly.
        let ok = unsafe {
            ReadProcessMemory(self.process.as_raw_handle(), address as *const _, bytes.as_mut_ptr().cast(), bytes.len(), &mut count)
        };
        ok != 0 && count == bytes.len()
    }

    pub(crate) fn sample(&mut self) -> StoryState {
        if let Some(base) = self.image {
            return read_story(base, |address, bytes| self.read(address, bytes));
        }
        if self.rejected { return StoryState::UnsupportedImage; }
        if self.update_hints().is_err() { return StoryState::Unavailable; }
        match (self.hints.known_build, self.hints.mapped_base) {
            (Some(false), _) => self.rejected = true,
            (Some(true), Some(base)) => {
                if identify_image(base, |address, bytes| self.read(address, bytes)) {
                    self.image = Some(base);
                    return read_story(base, |address, bytes| self.read(address, bytes));
                }
                self.rejected = true;
            }
            _ => {}
        }
        if self.rejected { StoryState::UnsupportedImage }
        else if self.remaining == 0 { StoryState::Unavailable }
        else { StoryState::WaitingForImage }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn consumes_the_stock_vodka_mapping_and_build_records() {
        let mut hints = Hints::default();
        hints.observe("mapped at      0x140000000 (preferred 0x140000000)");
        hints.observe(&format!("build          Series X 1.0.2.1 ({BUILD_HASH})"));
        assert_eq!(hints.mapped_base, Some(0x1_4000_0000));
        assert_eq!(hints.known_build, Some(true));
    }

    #[test]
    fn mapped_image_requires_the_pe_and_camera_anchor_to_match() {
        let base = 0x1_4000_0000;
        let mut dos = [0; 64];
        dos[..2].copy_from_slice(b"MZ");
        dos[60..].copy_from_slice(&128u32.to_le_bytes());
        let mut pe = [0; 84];
        pe[..6].copy_from_slice(b"PE\0\0\x64\x86");
        pe[8..12].copy_from_slice(&PE_TIMESTAMP.to_le_bytes());
        pe[24..26].copy_from_slice(b"\x0b\x02");
        pe[80..84].copy_from_slice(&IMAGE_SIZE.to_le_bytes());
        let read = |address, buf: &mut [u8]| {
            let source: &[u8] = match address - base {
                0 => &dos,
                128 => &pe,
                CAMERA_ANCHOR => &CAMERA_BYTES,
                _ => return false,
            };
            buf.copy_from_slice(source);
            true
        };
        assert!(identify_image(base, read));
        assert!(!identify_image(base, |address, buf| address != base + CAMERA_ANCHOR && read(address, buf)));
    }

    #[test]
    fn a_live_player_in_the_pause_menu_is_still_paused() {
        let base = 0x1_4000_0000;
        let fake = |address, bytes: &mut [u8]| {
            if [base + LOCAL_PLAYER, base + GAME_PAUSE].contains(&address) { bytes[0] = 1; }
            true
        };
        assert_eq!(read_story(base, fake), StoryState::Paused);
        assert_eq!(read_story(base, |_, _| false), StoryState::Unavailable);
    }
}
