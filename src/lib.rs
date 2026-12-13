// SPDX-License-Identifier: GPL-3.0-or-later

use std::ffi::c_char;

#[cfg(windows)]
pub mod input_bridge;
#[cfg(windows)]
mod routed_pad;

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
fn session_reader() -> Option<&'static input_bridge::Reader> {
    use input_bridge::{ENVIRONMENT_KEY, Reader};
    static INPUT: std::sync::OnceLock<Option<Reader>> = std::sync::OnceLock::new();
    INPUT.get_or_init(|| Reader::open(&std::env::var(ENVIRONMENT_KEY).ok()?).ok())
        .as_ref()
}

#[cfg(windows)]
fn session_reply() -> Option<&'static input_bridge::Reply> {
    use input_bridge::{ENVIRONMENT_KEY, Reply};
    static REPLY: std::sync::OnceLock<Option<Reply>> = std::sync::OnceLock::new();
    REPLY.get_or_init(|| Reply::open(&std::env::var(ENVIRONMENT_KEY).ok()?).ok()).as_ref()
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
