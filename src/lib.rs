// SPDX-License-Identifier: GPL-3.0-or-later

use std::ffi::c_char;

#[cfg(windows)]
pub mod input_bridge;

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
    use input_bridge::{ENVIRONMENT_KEY, InputFrame, Reader};
    use std::sync::OnceLock;

    if out.is_null() || bytes != size_of::<InputFrame>() as u32 { return 0; }
    static INPUT: OnceLock<Option<Reader>> = OnceLock::new();
    let reader = INPUT.get_or_init(|| {
        let name = std::env::var(ENVIRONMENT_KEY).ok()?;
        Reader::open(&name).ok()
    });
    let frame = reader.as_ref().and_then(Reader::read);
    // SAFETY: the caller supplies an aligned, writable buffer of the ABI size.
    unsafe { out.write(frame.unwrap_or_default()); }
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
