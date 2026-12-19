// SPDX-License-Identifier: GPL-3.0-or-later

use crate::{configured_path, enabled, invalid, require_file, setup};
use serde_json::Value;
use std::{
    env,
    fs::File,
    io::{self, Read},
    path::{Path, PathBuf},
};

// VODKA v0.8.1 owns these overrides. The runtime reads persisted picture
// options directly from the official data directory.
pub(crate) const MANAGED: &[&str] = &[
    "LARP_LOG", "LARP_GAME_DIR", "LARP_CACHE_DIR", "LARP_SHADER_REPLACE", "LARP_DATA_DIR",
    "LARP_DLSS_PATH", "LARP_FSR_PATH", "LARP_XESS_PATH", "LARP_STREAMLINE_DIR", "LARP_MNK_BINDINGS",
    "LARP_OVERLAY_THEME", "LARP_XESS_FG", "LARP_MFG_UNLOCKER", "LARP_DLSS_PRESET", "LARP_DLSS_INT8",
    "LARP_DLSS_INT8_DIR", "LARP_OWNED", "LARP_RT", "LARP_SUBRENDER_WORKERS", "LARP_LAZY_PIPELINES",
    "LARP_PERF_OVERLAY", "LARP_HIDE_PIPELINE_BANNER", "LARP_GAME_LANGUAGE", "LARP_ULTRAWIDE",
    "LARP_MODS_DIR", "LARP_NO_TEARING", "LARP_VSYNC", "LARP_ASYNC_COMPUTE", "LARP_WEATHER_FIX", "LARP_RAIN_FIX", "LARP_DLSS_INT8_FG",
    "LARP_DS_TRIGGERS", "LARP_DS_HAPTICS", "LARP_DS_TRIGGER_STRENGTH", "LARP_DS_LIGHTBAR",
    "LARP_MIP_BIAS", "LARP_KEPT_MIPS_MB", "LARP_DSTORAGE_CACHE_GB", "LARP_RESOLUTION",
    "LARP_DISPLAY_MODE", "LARP_HDR", "LARP_FRAME_RATE", "LARP_UPSCALER", "LARP_UPSCALER_SCALE",
    "LARP_SHARPENING", "LARP_SHARPENER", "LARP_RR", "LARP_FRAME_GENERATION", "LARP_FRAME_GENERATOR",
    "LARP_REFLEX", "LARP_TEXTURE_DETAIL", "LARP_DEPTH_OF_FIELD", "LARP_FIRST_PERSON", "LARP_VIGNETTE",
    "LARP_AIM_VIGNETTE", "LARP_DARK_EDGES", "LARP_HEAT_HAZE", "LARP_DRAW_SCALE",
    "LARP_CROWD_DENSITY", "LARP_TRAFFIC_DENSITY", "LARP_PANEL_SCALE",
];

const CONFIG: &str = "launcher-config.json";
const RELEASES: &str = include_str!("official-releases.tsv");
const LAUNCH_CONTRACT: &str = "windows-play-v1";

pub(crate) struct Profile {
    pub(crate) path: PathBuf,
    pub(crate) config: Value,
}

pub(crate) fn load(local: &Value) -> io::Result<Profile> {
    let roaming = env::var_os("APPDATA").map(PathBuf::from);
    let saved = configured_path(&local["paths"], "officialLauncherDir");
    let path = profile_path(saved.as_deref(), roaming.as_deref())?;
    read_profile(path)
}

pub(crate) fn read_profile(path: PathBuf) -> io::Result<Profile> {
    let config = setup::read_json(&path)?.ok_or_else(|| {
        invalid(format!(
            "Official VODKA settings are unavailable at {}. Save the folders in the official launcher first.",
            path.display()
        ))
    })?;
    Ok(Profile { path, config })
}

pub(crate) fn theme_env(theme: &Value) -> String {
    let mut parts = vec![theme["preset"].as_str().unwrap_or("ember").to_owned()];
    if let Some(colors) = theme["colors"].as_object() {
        parts.extend(colors.iter().filter_map(|(key, value)| {
            value.as_str().map(|value| format!("{key}={value}"))
        }));
    }
    parts.join(";")
}

pub(crate) fn check_mods(paths: &Value, launch: &Value, coop: &Path) -> io::Result<()> {
    if enabled(launch, "disableNativeMods", false)
        || env::var("LARP_NO_MODS").is_ok_and(|value| value.trim() == "1")
    {
        return Err(invalid("CoopSplitscreen requires native mods. Enable them in the official profile and clear any LARP_NO_MODS override."));
    }
    let extra = configured_path(paths, "modsDir")
        .or_else(|| env::var_os("LARP_MODS_DIR").filter(|p| !p.is_empty()).map(PathBuf::from));
    if let Some(extra) = extra {
        if !extra.is_absolute() {
            return Err(invalid("The official extra mods folder must be absolute."));
        }
        if extra.canonicalize()? != coop.canonicalize()? {
            for child in extra.read_dir()? {
                let path = child?.path();
                if path.extension().is_some_and(|ext| ext.eq_ignore_ascii_case("dll") || ext.eq_ignore_ascii_case("asi")) {
                    return Err(invalid("The official profile uses another active native-mod directory. VODKA supports one extra directory. Resolve the mod configuration before starting CoopSplitscreen."));
                }
            }
        }
    }
    Ok(())
}

#[cfg(windows)]
pub(crate) fn installation_lease(exe: &Path) -> io::Result<File> {
    use std::os::windows::fs::OpenOptionsExt;

    let path = exe.with_file_name(".vodka-install.lock");
    File::options().read(true).share_mode(0).open(&path).map_err(|error| {
        invalid(format!("Could not reserve the official VODKA installation at {}. Close any game or wait for its update to finish. {error}", path.display()))
    })
}

fn profile_path(installation: Option<&Path>, roaming: Option<&Path>) -> io::Result<PathBuf> {
    if let Some(dir) = installation {
        if !dir.is_absolute() {
            return Err(invalid("The official launcher folder must be absolute."));
        }
        require_file(&dir.join("vodka-launcher.exe"))?;
        let path = dir.join(CONFIG);
        if path.try_exists()? || dir.join("vodka-portable.txt").is_file() {
            return Ok(path);
        }
    }
    roaming
        .filter(|base| base.is_absolute())
        .map(|base| base.join("app.skuza.vodka").join(CONFIG))
        .ok_or_else(|| invalid("APPDATA is unavailable. Select the official launcher folder using --setup."))
}

pub(crate) struct Runtime {
    pub(crate) version: &'static str,
    pub(crate) source_commit: &'static str,
    pub(crate) build: String,
}

impl Runtime {
    pub(crate) fn inspect(path: &Path) -> io::Result<Self> {
        let mut file = File::open(path)?;
        let mut magic = [0; 2];
        file.read_exact(&mut magic)?;
        if &magic != b"MZ" {
            return Err(invalid("The official runtime is not a Windows executable."));
        }
        const MAX_IMAGE: u64 = 256 * 1024 * 1024;
        let mut image = Vec::new();
        file.take(MAX_IMAGE + 1).read_to_end(&mut image)?;
        if image.len() as u64 > MAX_IMAGE {
            return Err(invalid("The official runtime exceeds the supported image size."));
        }
        read_build(&image)
    }
}

fn read_build(image: &[u8]) -> io::Result<Runtime> {
    const MARKER: &[u8] = b"VODKA-BUILD-ID:";
    let mut found = None;
    for (offset, _) in image.windows(MARKER.len()).enumerate().filter(|(_, b)| *b == MARKER) {
        let tail = &image[offset + MARKER.len()..];
        let Some(end) = tail.iter().take(81).position(|&byte| byte == b';') else { continue };
        let bytes = &tail[..end];
        if bytes.is_empty() || !bytes.iter().all(|b| b.is_ascii_alphanumeric() || *b == b'-') {
            continue;
        }
        let build = std::str::from_utf8(bytes).expect("validated ASCII");
        if found.is_some_and(|other| other != build) {
            return Err(invalid("The VODKA executable has conflicting build identities."));
        }
        found = Some(build);
    }
    let build = found.ok_or_else(|| invalid("The VODKA executable has no readable build identity."))?;
    let (commit, stamp) = build.split_once('-').unwrap_or((build, ""));
    let mut approved = release_catalog().filter(|(_, full_commit, contract)| {
        *contract == LAUNCH_CONTRACT
            && full_commit.get(..12) == Some(commit)
            && stamp.len() == 14
            && stamp.bytes().all(|b| b.is_ascii_digit())
    });
    let (version, source_commit, _) = approved.next().ok_or_else(|| invalid(format!(
        "Official VODKA build {build} has no verified CoopSplitscreen launch contract. Check for an updated CoopSplitscreen launcher."
    )))?;
    if approved.next().is_some() {
        return Err(invalid("Multiple approved VODKA releases match this build marker."));
    }
    Ok(Runtime { version, source_commit, build: build.to_owned() })
}

fn release_catalog() -> impl Iterator<Item = (&'static str, &'static str, &'static str)> {
    RELEASES.lines().filter_map(|line| {
        let line = line.trim();
        if line.is_empty() || line.starts_with('#') {
            return None;
        }
        let (version, fields) = line.split_once('\t')?;
        let (commit, contract) = fields.split_once('\t')?;
        (commit.len() == 40 && commit.bytes().all(|byte| byte.is_ascii_hexdigit()))
            .then_some((version, commit, contract))
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn resolves_the_official_roaming_profile_without_a_local_runtime_path() {
        let base = env::current_dir().unwrap();
        assert_eq!(profile_path(None, Some(&base)).unwrap(), base.join("app.skuza.vodka").join(CONFIG));
        assert!(profile_path(Some(Path::new("relative")), Some(&base)).is_err());
    }

    #[test]
    fn reports_release_provenance_and_rejects_old_and_unknown_runtimes() {
        let current = b"prefixVODKA-BUILD-ID:da4549a76632-20261219050901;suffix";
        let runtime = read_build(current).unwrap();
        assert_eq!(runtime.version, "0.8.1");
        assert_eq!(runtime.build, "da4549a76632-20261219050901");
        assert_eq!(runtime.source_commit, "da4549a766325faecbd58d7c0b830b1614d2b44b");
        assert!(read_build(b"VODKA-BUILD-ID:3a9ae0c75d36-cachefix;").is_err());
        assert!(read_build(b"VODKA-BUILD-ID:123456789abc-20270101140045;").is_err());
        assert!(read_build(&[current.as_slice(), b"VODKA-BUILD-ID:other;"].concat()).is_err());
    }

    #[test]
    fn the_release_catalog_has_one_valid_row_per_version_and_build_prefix() {
        let mut versions = std::collections::BTreeSet::new();
        let mut prefixes = std::collections::BTreeSet::new();
        let rows = RELEASES.lines().filter(|line| !line.trim().is_empty() && !line.trim().starts_with('#'));
        assert_eq!(release_catalog().count(), rows.count());
        for (version, commit, contract) in release_catalog() {
            assert_eq!(contract, LAUNCH_CONTRACT);
            assert_eq!(version.split('.').count(), 3);
            assert!(version.split('.').all(|part| !part.is_empty() && part.bytes().all(|b| b.is_ascii_digit())));
            assert!(versions.insert(version));
            assert!(prefixes.insert(&commit[..12]));
        }
        assert!(!versions.is_empty());
    }
}
