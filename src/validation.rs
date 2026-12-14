// SPDX-License-Identifier: GPL-3.0-or-later

use crate::{Launch, invalid};
use std::{
    env, fs,
    io,
    mem::{MaybeUninit, size_of},
    os::windows::{
        fs::MetadataExt,
        io::{AsRawHandle, FromRawHandle, OwnedHandle},
    },
    path::{Path, PathBuf},
    process::Command,
    ptr::null_mut,
};
use windows_sys::Win32::{
    Security::{
        GetSidSubAuthority, GetSidSubAuthorityCount, GetTokenInformation, TOKEN_MANDATORY_LABEL,
        TOKEN_MANDATORY_POLICY, TOKEN_MANDATORY_POLICY_NO_WRITE_UP, TOKEN_QUERY, TokenIntegrityLevel,
        TokenMandatoryPolicy,
    },
    System::Threading::{GetCurrentProcess, OpenProcessToken},
};

pub(crate) struct Fixture {
    root: PathBuf,
    engine: PathBuf,
    scratch: PathBuf,
}

impl Fixture {
    pub(crate) fn open(runtime: &Path) -> io::Result<Self> {
        verify_token()?;
        validate_path(runtime)?;
        if !runtime.file_name().is_some_and(|name| name.eq_ignore_ascii_case("runtime")) {
            return Err(invalid("Expected a separate runtime directory in the validation fixture."));
        }
        let root = fs::canonicalize(runtime.parent().ok_or_else(|| invalid("Missing validation root."))?)?;
        let engine = root.join("engine");
        let scratch = root.join("fixture");
        let fixture = Self { root, engine, scratch };
        validate_path(&fixture.profile())?;
        for name in ["appdata", "localappdata", "profile", "tmp", "data", "cache"] {
            let directory = fixture.scratch.join(name);
            validate_path(&directory)?;
            if !directory.is_dir() {
                return Err(invalid("Validation requires existing scratch directories."));
            }
        }
        Ok(fixture)
    }

    pub(crate) fn profile(&self) -> PathBuf {
        self.engine.join("launcher-config.json")
    }

    pub(crate) fn verify(&self, launch: &Launch) -> io::Result<&Path> {
        for path in [
            &launch.exe, &launch.cache, &launch.data, &launch.shaders, &launch.mods,
            &launch.input, &launch.module, &launch.game_exe,
        ] {
            validate_path(path)?;
        }
        if fs::canonicalize(&launch.exe)? != self.engine.join("vodka.exe")
            || fs::canonicalize(&launch.shaders)? != self.engine.join("shader-replace")
            || fs::canonicalize(&launch.cache)? != self.scratch.join("cache")
            || fs::canonicalize(&launch.data)? != self.scratch.join("data")
        {
            return Err(invalid("Validation requires the isolated engine, shader pack, cache and data directories."));
        }
        let game = fs::canonicalize(&launch.game_exe)?;
        if game.starts_with(&self.root) || game.parent().is_some_and(|dir| self.root.starts_with(dir)) {
            return Err(invalid("Validation must reference the shared game assets outside the fixture."));
        }
        Ok(&self.scratch)
    }
}

fn validate_path(path: &Path) -> io::Result<()> {
    const REPARSE_POINT: u32 = 0x400;
    for parent in path.ancestors() {
        if fs::symlink_metadata(parent)?.file_attributes() & REPARSE_POINT != 0 {
            return Err(invalid("Validation paths cannot contain reparse points."));
        }
    }
    Ok(())
}

pub(crate) fn game_environment(command: &mut Command, scratch: &Path) -> io::Result<()> {
    let windows = env::var_os("SystemRoot").map(PathBuf::from)
        .filter(|path| path.is_absolute())
        .ok_or_else(|| invalid("SystemRoot must be available for native validation."))?;
    let path = env::join_paths([windows.join("System32"), windows.clone()])
        .map_err(|error| invalid(error.to_string()))?;
    command.env_clear();
    command.env("SystemRoot", &windows).env("WINDIR", &windows).env("PATH", path);
    for name in ["OS", "NUMBER_OF_PROCESSORS", "PROCESSOR_ARCHITECTURE", "PROCESSOR_IDENTIFIER"] {
        if let Some(value) = env::var_os(name) {
            command.env(name, value);
        }
    }
    for (name, directory) in [
        ("APPDATA", "appdata"),
        ("LOCALAPPDATA", "localappdata"),
        ("USERPROFILE", "profile"),
        ("TEMP", "tmp"),
        ("TMP", "tmp"),
    ] {
        command.env(name, scratch.join(directory));
    }
    command.env("LARP_WARM_MANIFEST", "on");
    Ok(())
}

fn verify_token() -> io::Result<()> {
    let mut token = null_mut();
    // SAFETY: TOKEN_QUERY asks for a read-only handle to this process token.
    if unsafe { OpenProcessToken(GetCurrentProcess(), TOKEN_QUERY, &mut token) } == 0 {
        return Err(io::Error::last_os_error());
    }
    // SAFETY: a successful call returns a newly owned handle.
    let token = unsafe { OwnedHandle::from_raw_handle(token) };
    let mut policy = MaybeUninit::<TOKEN_MANDATORY_POLICY>::uninit();
    let mut written = 0;
    // SAFETY: token is live and the destination fits the queried policy.
    if unsafe {
        GetTokenInformation(
            token.as_raw_handle(), TokenMandatoryPolicy, policy.as_mut_ptr().cast(),
            size_of::<TOKEN_MANDATORY_POLICY>() as u32, &mut written,
        )
    } == 0 {
        return Err(io::Error::last_os_error());
    }
    // SAFETY: GetTokenInformation initialized the policy on success.
    let policy = unsafe { policy.assume_init() };

    // The label and SID returned by the kernel fit in this aligned buffer.
    let mut label = MaybeUninit::<[usize; 16]>::uninit();
    // SAFETY: the destination has the declared size and alignment.
    if unsafe {
        GetTokenInformation(
            token.as_raw_handle(), TokenIntegrityLevel, label.as_mut_ptr().cast(),
            size_of::<[usize; 16]>() as u32, &mut written,
        )
    } == 0 {
        return Err(io::Error::last_os_error());
    }
    // SAFETY: the kernel supplied a TOKEN_MANDATORY_LABEL and valid SID
    // within the live output buffer.
    let level = unsafe {
        let sid = (*label.as_ptr().cast::<TOKEN_MANDATORY_LABEL>()).Label.Sid;
        let index = (*GetSidSubAuthorityCount(sid))
            .checked_sub(1)
            .ok_or_else(|| invalid("The process token has no integrity level."))?;
        *GetSidSubAuthority(sid, u32::from(index))
    };
    if level != 0x1000 || policy.Policy & TOKEN_MANDATORY_POLICY_NO_WRITE_UP == 0 {
        return Err(invalid("Validation requires a low-integrity launcher with write-up prohibited."));
    }
    Ok(())
}
