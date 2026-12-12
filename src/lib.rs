// SPDX-License-Identifier: GPL-3.0-or-later

use std::ffi::c_char;

const BUILD_ID: &str = concat!(env!("COOP_BUILD_ID"), "\0");

/// Identifies the module in an isolated loader check and future host diagnostics.
/// The returned string resides in the DLL and is valid until it is unloaded.
#[unsafe(no_mangle)]
pub extern "C" fn coop_splitscreen_vodka_build_id() -> *const c_char {
    BUILD_ID.as_ptr().cast()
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
