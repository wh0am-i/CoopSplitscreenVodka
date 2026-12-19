// SPDX-License-Identifier: GPL-3.0-or-later

use std::ffi::c_char;

#[cfg(windows)]
pub mod input_bridge;
#[cfg(windows)]
mod routed_pad;
#[cfg(windows)]
pub mod profiles;

const BUILD_ID: &str = concat!(env!("COOP_BUILD_ID"), "\0");

/// Identifies the module in an isolated loader check and future host diagnostics.
/// The returned string resides in the DLL and is valid until it is unloaded.
#[unsafe(no_mangle)]
pub extern "C" fn coop_splitscreen_vodka_build_id() -> *const c_char {
    BUILD_ID.as_ptr().cast()
}

/// Read the latest input frame. Returns 1 for a fresh frame or 0 for
/// unavailable input. The destination is zeroed on an unavailable frame.
///
/// # Safety
/// `out` must be aligned and writable for one input frame if `bytes` matches
/// the ABI size and `out` is non-null.
#[cfg(windows)]
#[unsafe(no_mangle)]
pub unsafe extern "C" fn coop_splitscreen_vodka_read_inputs_v1(
    out: *mut input_bridge::InputFrame,
    bytes: u32,
) -> i32 {
    use input_bridge::InputFrame;

    if out.is_null() || bytes != size_of::<InputFrame>() as u32 { return 0; }
    let frame = mapped_inputs();
    // SAFETY: the caller supplies an aligned, writable buffer of the ABI size.
    unsafe { out.write(frame.unwrap_or_default()); }
    i32::from(frame.is_some())
}

#[cfg(windows)]
fn mapped_inputs() -> Option<input_bridge::InputFrame> {
    session_reader()?.read()
}

#[cfg(windows)]
fn connect_inputs() -> std::io::Result<(input_bridge::Reader, input_bridge::Reply)> {
    use input_bridge::{ENVIRONMENT_KEY, Publisher, Reader, Reply};
    use std::{env, io, os::windows::process::CommandExt, process::{self, Command, Stdio}};

    if let Ok(name) = env::var(ENVIRONMENT_KEY) {
        return Ok((Reader::open(&name)?, Reply::open(&name)?));
    }
    if env::var("COOP_SPLITSCREEN_OFFICIAL").as_deref() != Ok("1") {
        return Err(io::ErrorKind::NotFound.into());
    }
    // Keep the mapping alive with both views while ownership of the writer
    // passes to the child. The official launcher owns the VODKA process.
    let publisher = Publisher::create()?;
    let name = publisher.name();
    let session = (Reader::open(name)?, Reply::open(name)?);
    let exe = env::current_exe()?;
    let dir = exe.parent().ok_or(io::ErrorKind::InvalidInput)?.join("mods").join("CoopSplitscreen");
    let child = Command::new(dir.join("coop-splitscreen-vodka-launcher.exe"))
        .arg("--official-input").arg(process::id().to_string())
        .env(ENVIRONMENT_KEY, name)
        .creation_flags(windows_sys::Win32::System::Threading::CREATE_NO_WINDOW)
        .stdin(Stdio::null()).stdout(Stdio::null()).stderr(Stdio::null()).spawn()?;
    eprintln!("CoopSplitscreenVodka {}: official input worker {}", env!("COOP_BUILD_ID"), child.id());
    Ok(session)
}

#[cfg(windows)]
fn session() -> Option<&'static (input_bridge::Reader, input_bridge::Reply)> {
    static SESSION: std::sync::OnceLock<Option<(input_bridge::Reader, input_bridge::Reply)>> = std::sync::OnceLock::new();
    SESSION.get_or_init(|| connect_inputs()
        .inspect_err(|e| eprintln!("CoopSplitscreenVodka: input startup failed: {e}")).ok()).as_ref()
}

#[cfg(windows)]
fn session_reader() -> Option<&'static input_bridge::Reader> {
    Some(&session()?.0)
}

#[cfg(windows)]
fn session_reply() -> Option<&'static input_bridge::Reply> {
    Some(&session()?.1)
}

#[cfg(windows)]
#[unsafe(no_mangle)]
pub extern "C" fn coop_splitscreen_vodka_report_story_v1(token: u16, state: u16) {
    if let Some(reply) = session_reply() {
        reply.publish(token, state);
    }
}

#[cfg(windows)]
#[unsafe(no_mangle)]
pub extern "C" fn coop_splitscreen_vodka_toggle_menu_v1() {
    if let Some(reply) = session_reply() { reply.toggle_menu(); }
}

/// # Safety
/// A non-null output of the specified size must be aligned and writable.
#[cfg(windows)]
#[unsafe(no_mangle)]
pub unsafe extern "C" fn coop_splitscreen_vodka_read_menu_v1(
    out: *mut input_bridge::MenuFrame, bytes: u32,
) -> i32 {
    use input_bridge::MenuFrame;
    if out.is_null() || bytes != size_of::<MenuFrame>() as u32 { return 0; }
    let frame = session_reader().and_then(input_bridge::Reader::menu);
    unsafe { out.write(frame.unwrap_or(MenuFrame::CLOSED)); }
    i32::from(frame.is_some())
}

/// # Safety
/// The caller must provide a writable, aligned profile of the specified size.
#[cfg(windows)]
#[unsafe(no_mangle)]
pub unsafe extern "C" fn coop_splitscreen_vodka_open_profile_v1(
    slot: u16, out: *mut profiles::P2Profile, bytes: u32,
) -> i32 {
    if out.is_null() || bytes != size_of::<profiles::P2Profile>() as u32 { return 0; }
    let Ok(state) = profiles::begin(slot) else { return 0; };
    unsafe { out.write(state); }
    1
}

/// # Safety
/// The caller must provide a readable, aligned profile of the specified size.
#[cfg(windows)]
#[unsafe(no_mangle)]
pub unsafe extern "C" fn coop_splitscreen_vodka_save_profile_v1(
    input: *const profiles::P2Profile, bytes: u32, close: i32,
) -> i32 {
    if input.is_null() || bytes != size_of::<profiles::P2Profile>() as u32 { return 0; }
    let state = unsafe { input.read() };
    if let Some(reply) = session_reply() {
        reply.publish_loadout(state.money, state.ammo.get(state.selected as usize).copied().unwrap_or(0));
    }
    i32::from(profiles::persist(state, close != 0).is_ok())
}

#[cfg(windows)]
#[unsafe(no_mangle)]
pub extern "C" fn coop_splitscreen_vodka_abandon_profile_v1() { profiles::abandon(); }

#[cfg(test)]
mod tests {
    #[test]
    fn exported_build_id_is_nul_terminated() {
        let ptr = super::coop_splitscreen_vodka_build_id();
        // SAFETY: the export returns a pointer to a static NUL-terminated string.
        let id = unsafe { std::ffi::CStr::from_ptr(ptr) };
        assert_eq!(id.to_str().unwrap(), env!("COOP_BUILD_ID"));
    }
}
