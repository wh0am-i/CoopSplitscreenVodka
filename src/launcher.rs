// SPDX-License-Identifier: GPL-3.0-or-later

mod setup;
mod controllers;
#[cfg(any(windows, test))]
mod menu;

#[cfg(windows)]
mod gameplay;
#[cfg(windows)]
mod hotkey;
#[cfg(windows)]
mod keyboard;
#[cfg(windows)]
mod panel;

use serde_json::Value;
#[cfg(not(windows))]
use std::process::Stdio;
use std::{
    env,
    fs::{self, File},
    io,
    path::{Path, PathBuf},
    process::{Command, ExitCode},
    time::{SystemTime, UNIX_EPOCH},
};

const BUILD_ID: &str = env!("COOP_BUILD_ID");

fn invalid(message: impl Into<String>) -> io::Error {
    io::Error::new(io::ErrorKind::InvalidData, message.into())
}

fn configured_path(paths: &Value, key: &str) -> Option<PathBuf> {
    paths[key].as_str().filter(|path| !path.is_empty()).map(PathBuf::from)
}

fn required_path(paths: &Value, key: &str) -> io::Result<PathBuf> {
    configured_path(paths, key)
        .filter(|path| path.is_absolute())
        .ok_or_else(|| invalid(format!("Set {key} using Play-CoopSplitscreenVodka.bat --setup.")))
}

fn require_file(path: &Path) -> io::Result<()> {
    if path.is_file() {
        Ok(())
    } else {
        Err(invalid(format!("File unavailable: {}", path.display())))
    }
}

struct Launch {
    exe: PathBuf,
    game_exe: PathBuf,
    cache: PathBuf,
    data: PathBuf,
    shaders: Option<PathBuf>,
    bindings: Option<PathBuf>,
    mods: PathBuf,
    input: PathBuf,
    module: PathBuf,
    options: Value,
}

impl Launch {
    fn from_config(config: Value, runtime: &Path) -> io::Result<Self> {
        let paths = &config["paths"];
        let exe = setup::vodka_executable(required_path(paths, "larpExe")?)?;
        let game_dir = required_path(paths, "gameDir")?;
        let game_exe = game_dir.join(setup::GAME_EXE);
        require_file(&game_exe)?;
        let install = exe.parent().expect("validated executable");
        let directory = |key: &str, variable: &str, name: &str| {
            let portable = install.join(name);
            configured_path(paths, key)
                .or_else(|| env::var_os(variable).map(PathBuf::from))
                .filter(|path| path.is_absolute())
                .or_else(|| portable.is_dir().then_some(portable))
                .or_else(|| {
                    let base = env::var_os("LOCALAPPDATA").map(PathBuf::from)?;
                    base.is_absolute().then(|| base.join("larp").join(name))
                })
                .unwrap_or_else(|| runtime.join(name))
        };
        let cache = setup::verify_directory(directory("cacheDir", "LARP_CACHE_DIR", "cache"), true)?;
        let data = setup::verify_directory(directory("dataDir", "LARP_DATA_DIR", "data"), true)?;
        let shaders = configured_path(paths, "shaderReplace")
            .filter(|path| path.is_absolute() && path.is_dir())
            .or_else(|| exe.parent().map(|parent| parent.join("shader-replace")).filter(|path| path.is_dir()));
        let bindings = configured_path(paths, "bindings")
            .filter(|path| path.is_absolute() && path.is_file())
            .or_else(|| {
                let fallback = game_dir.join("bindings.ini");
                fallback.is_file().then_some(fallback)
            });
        let mods = runtime.join("split").join(BUILD_ID);
        let input = runtime.join("host-input");
        let module = mods.join(format!("CoopSplitscreenVodka-{BUILD_ID}.dll"));
        for file in [
            module.clone(), input.join("SDL3.dll"), mods.join("ScriptHookVI.dll"),
            mods.join("shvi").join("plugins").join("CoopSplitscreenStory.asi"),
            mods.join("shvi").join("natives").join("1794606036.json"),
        ] { require_file(&file)?; }
        let options = config.get("launch").cloned().unwrap_or_default();
        console(&options)?;
        Ok(Self { exe, game_exe, cache, data, shaders, bindings, mods, input, module, options })
    }

    fn command(&self) -> io::Result<Command> {
        let install = self.exe.parent().expect("validated executable");
        let game = self.game_exe.parent().expect("validated game executable");
        let mut command = Command::new(&self.exe);
        command.current_dir(install)
            .env("LARP_GAME_DIR", game)
            .env("LARP_CACHE_DIR", &self.cache)
            .env("LARP_DATA_DIR", &self.data)
            .env("LARP_MODS_DIR", &self.mods)
            .env_remove("LARP_NO_MODS")
            .env("LARP_LOG", "info")
            .env("NO_COLOR", "1");
        command.env_remove("LARP_SHADER_REPLACE");
        if let Some(shaders) = &self.shaders { command.env("LARP_SHADER_REPLACE", shaders); }
        command.env_remove("LARP_MNK_BINDINGS");
        if let Some(bindings) = &self.bindings {
            command.env("LARP_MNK_BINDINGS", bindings);
        }
        for (key, folder, markers) in [
            ("LARP_DLSS_PATH", "dlss", &["nvngx_dlss.dll"][..]),
            ("LARP_FSR_PATH", "fsr", &["amd_fidelityfx_loader_dx12.dll"][..]),
            ("LARP_XESS_PATH", "xess", &["libxess.dll", "libxess_fg.dll"][..]),
            ("LARP_STREAMLINE_DIR", "streamline", &["sl.interposer.dll"][..]),
            ("LARP_DLSS_INT8_DIR", "dlss-int8", &["dlssg_sm86.dll"][..]),
        ] {
            command.env_remove(key);
            if let Some(path) = [install.join(folder), game.join("bin").join(folder)]
                .into_iter()
                .find(|dir| markers.iter().any(|marker| dir.join(marker).is_file()))
            {
                command.env(key, path);
            }
        }
        command.env_remove("LARP_MFG_UNLOCKER");
        if enabled(&self.options, "useMfgUnlocker", false)
            && let Some(path) = [
                self.options["mfgUnlocker"].as_str().filter(|path| !path.is_empty()).map(PathBuf::from),
                Some(install.join("mfg").join("MFGUnlocker.dll")),
                Some(game.join("bin").join("mfg").join("MFGUnlocker.dll")),
            ].into_iter().flatten().find(|path| path.is_absolute() && path.is_file())
        {
            command.env("LARP_MFG_UNLOCKER", path);
        }
        apply_options(&mut command, &self.options);
        command.args(["run"]).arg(&self.game_exe).args(["--execute", "--console", console(&self.options)?]);
        for (key, flag) in [("streamBudget", "--stream-budget"), ("cardBudget", "--card-budget")] {
            if let Some(budget) = self.options[key].as_u64() {
                command.arg(flag).arg(budget.to_string());
            }
        }
        command.arg("--");
        if enabled(&self.options, "skipIntro", true) {
            command.arg("-skipToIIS");
        }
        // The input adapter supplies the sole P1 device. Disable the parallel
        // keyboard and HID readers in the host to keep P2 out of that device.
        command
            .env("COOP_SPLITSCREEN_INPUT_MODULE", &self.module)
            .env("LARP_SDL_PATH", &self.input)
            .env("LARP_DUALSENSE", "0")
            .env("LARP_FRAME_GENERATION", "off")
            .env_remove("LARP_INPUT_SCRIPT")
            .env_remove("LARP_XESS_FG")
            .env("LARP_MNK", "0");
        Ok(command)
    }
}

fn console(options: &Value) -> io::Result<&str> {
    match options["console"].as_str().unwrap_or("series-s") {
        value @ ("series-s" | "series-x") => Ok(value),
        _ => Err(invalid("Select Series S or Series X using Play-CoopSplitscreenVodka.bat --setup.")),
    }
}

fn enabled(options: &Value, key: &str, default: bool) -> bool {
    options[key].as_bool().unwrap_or(default)
}

fn apply_options(command: &mut Command, options: &Value) {
    for (setting, key) in [
        ("resolution", "LARP_RESOLUTION"),
        ("gameLanguage", "LARP_GAME_LANGUAGE"),
        ("dlssPreset", "LARP_DLSS_PRESET"),
        ("dlssInt8", "LARP_DLSS_INT8"),
        ("dsTriggerStrength", "LARP_DS_TRIGGER_STRENGTH"),
        ("dsLightbar", "LARP_DS_LIGHTBAR"),
    ] {
        command.env_remove(key);
        if let Some(value) = options[setting].as_str().filter(|value| {
            !value.is_empty() && !matches!(*value, "default" | "auto" | "dynamic") && (setting != "dlssInt8" || *value != "off")
        }) {
            command.env(key, value);
        }
    }
    for (setting, key) in [
        ("keptMipsMb", "LARP_KEPT_MIPS_MB"),
        ("dstorageCacheGb", "LARP_DSTORAGE_CACHE_GB"),
        ("mipBias", "LARP_MIP_BIAS"),
    ] {
        command.env_remove(key);
        if let Some(value) = options[setting].as_number() {
            command.env(key, value.to_string());
        }
    }
    for (setting, key) in [
        ("lazyPipelines", "LARP_LAZY_PIPELINES"),
        ("perfOverlay", "LARP_PERF_OVERLAY"),
        ("ultrawide", "LARP_ULTRAWIDE"),
    ] {
        command.env(key, if enabled(options, setting, false) { "1" } else { "0" });
    }
    for (setting, key, default, override_value) in [
        ("vsync", "LARP_VSYNC", false, "1"),
        ("allowTearing", "LARP_NO_TEARING", true, "1"),
        ("asyncCompute", "LARP_ASYNC_COMPUTE", true, "0"),
        ("weatherFix", "LARP_WEATHER_FIX", false, "1"),
        ("hidePipelineBanner", "LARP_HIDE_PIPELINE_BANNER", false, "1"),
    ] {
        command.env_remove(key);
        if enabled(options, setting, default) != default {
            command.env(key, override_value);
        }
    }
    for (setting, key) in [("dsTriggers", "LARP_DS_TRIGGERS"), ("dsHaptics", "LARP_DS_HAPTICS")] {
        command.env_remove(key);
        if !enabled(options, setting, true) {
            command.env(key, "0");
        }
    }
    match options["dsInput"].as_str() {
        Some("native") => { command.env("LARP_DUALSENSE", "native").env("LARP_DS_SDL", "0"); }
        Some("sdl") => { command.env("LARP_DUALSENSE", "auto").env("LARP_DS_SDL", "1"); }
        _ => {}
    }
    command.env("LARP_RT", "hardware").env(
        "LARP_SUBRENDER_WORKERS", options["subrenderWorkers"].as_u64().unwrap_or(8).to_string(),
    );
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Mode {
    Play,
    Check,
    Setup,
}

const DIAGNOSTICS: &[&str] = &[
    "routed", "actor", "duplicate", "same", "same-reset", "turn", "offset", "offset-split",
];

fn parse_args(args: &[std::ffi::OsString]) -> io::Result<(Mode, Option<&str>)> {
    match args {
        [] => Ok((Mode::Play, None)),
        [flag] if flag == "--split" => Ok((Mode::Play, None)),
        [flag] if flag == "--check" => Ok((Mode::Check, None)),
        [flag] if flag == "--setup" => Ok((Mode::Setup, None)),
        [flag, check] if flag == "--split" && check == "--check" => Ok((Mode::Check, None)),
        [flag, name, rest @ ..] if flag == "--diagnostic" => {
            let name = name.to_str().filter(|name| DIAGNOSTICS.contains(name))
                .ok_or_else(|| invalid(format!("Diagnostic modes: {}", DIAGNOSTICS.join(", "))))?;
            match rest {
                [] => Ok((Mode::Play, Some(name))),
                [check] if check == "--check" => Ok((Mode::Check, Some(name))),
                _ => Err(invalid("Use --diagnostic <mode> [--check].")),
            }
        }
        _ => Err(invalid("Usage: Play-CoopSplitscreenVodka.bat [--check | --setup | --diagnostic <mode> [--check]]")),
    }
}

fn run() -> io::Result<ExitCode> {
    let args: Vec<_> = env::args_os().skip(1).collect();
    let (mode, diagnostic) = parse_args(&args)?;
    let executable = env::current_exe()?;
    let runtime = executable.parent().expect("launcher executable directory");
    let config = setup::load(runtime);
    if matches!(mode, Mode::Setup) {
        if let Err(error) = &config { eprintln!("Previous setup could not be read: {error}"); }
        setup::configure(runtime, config.ok().flatten())?;
        return Ok(ExitCode::SUCCESS);
    }
    let config = match config? {
        Some(config) => config,
        None if matches!(mode, Mode::Play) => setup::configure(runtime, None)?,
        None => return Err(invalid("Run Play-CoopSplitscreenVodka.bat --setup first.")),
    };
    let launch = Launch::from_config(setup::resolve(config), runtime)?;
    let slots = controllers::load(runtime).unwrap_or_else(|error| {
        eprintln!("Ignoring invalid local controller settings: {error}");
        controllers::DEFAULT_SLOTS
    });
    let mut command = launch.command()?;
    command.env_remove("COOP_SPLITSCREEN_DIAGNOSTIC");
    if let Some(name) = diagnostic {
        command.env("COOP_SPLITSCREEN_DIAGNOSTIC", name);
        println!("Diagnostic mode: {name} (F7 toggles the selected experiment)");
    }
    println!("CoopSplitscreenVodka {BUILD_ID}");
    println!("VODKA folder: {}", launch.exe.parent().expect("validated executable").display());
    println!("Game folder: {}", launch.game_exe.parent().expect("validated game executable").display());
    if matches!(mode, Mode::Check) {
        println!("Module: {}", launch.module.display());
        println!("Input adapter: {}", launch.input.join("SDL3.dll").display());
        println!("ScriptHook log: {}", launch.mods.join("shvi").join("shvi.log").display());
        println!("Cache: {}", launch.cache.display());
        println!("Data: {}", launch.data.display());
        if let Some(shaders) = &launch.shaders { println!("Shader replacements: {}", shaders.display()); }
        if let Some(bindings) = &launch.bindings { println!("Bindings: {}", bindings.display()); }
        println!("Arguments: {:?}", command.get_args().collect::<Vec<_>>());
        println!("Launch configuration verified.");
        return Ok(ExitCode::SUCCESS);
    }
    println!("F8: in-game co-op menu. F11: windowed diagnostics.");
    let logs = runtime.join("logs");
    fs::create_dir_all(&logs)?;
    let time = SystemTime::now().duration_since(UNIX_EPOCH).map_err(|error| invalid(error.to_string()))?;
    let log = logs.join(format!("vodka-{BUILD_ID}-{}-{}.log", time.as_millis(), std::process::id()));
    let output = File::create_new(&log)?;
    println!("Log: {}", log.display());
    #[cfg(windows)]
    let status = panel::run_game(command, output, &log, slots, runtime, &launch.data)?;
    #[cfg(not(windows))]
    let status = {
        let mut command = command;
        command.stdin(Stdio::null()).stdout(output.try_clone()?).stderr(output).status()?
    };
    if !status.success() {
        eprintln!("VODKA exited with {status}. See {}", log.display());
    }
    Ok(if status.success() { ExitCode::SUCCESS } else { ExitCode::FAILURE })
}

fn main() -> ExitCode {
    match run() {
        Ok(code) => code,
        Err(error) => {
            eprintln!("CoopSplitscreenVodka: {error}");
            ExitCode::FAILURE
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn diagnostic_modes_are_explicit_and_support_preflight() {
        let parse = |args: &[&str]| {
            let args: Vec<_> = args.iter().map(std::ffi::OsString::from).collect();
            parse_args(&args).map(|(mode, name)| (mode, name.map(str::to_owned)))
        };
        assert_eq!(parse(&[]).unwrap(), (Mode::Play, None));
        assert_eq!(parse(&["--split", "--check"]).unwrap(), (Mode::Check, None));
        for name in DIAGNOSTICS {
            assert_eq!(parse(&["--diagnostic", name, "--check"]).unwrap(),
                (Mode::Check, Some((*name).to_owned())));
        }
        assert!(parse(&["--diagnostic", "typo"]).is_err());
        assert!(parse(&["--diagnostic", "actor", "extra"]).is_err());
    }

    #[test]
    fn console_is_limited_to_vodka_presets() {
        assert_eq!(console(&json!({})).unwrap(), "series-s");
        assert_eq!(console(&json!({"console": "series-x"})).unwrap(), "series-x");
        assert!(console(&json!({"console": "other"})).is_err());
    }

    #[test]
    fn command_keeps_a_saved_resolution_and_optional_overrides() {
        let mut command = Command::new("vodka.exe");
        apply_options(&mut command, &json!({"resolution": "1664x936", "asyncCompute": false}));
        let setting = |name| {
            command.get_envs().find(|(key, _)| *key == name)
                .and_then(|(_, value)| value).and_then(|value| value.to_str())
        };
        assert_eq!(setting("LARP_RESOLUTION"), Some("1664x936"));
        assert_eq!(setting("LARP_ASYNC_COMPUTE"), Some("0"));
        assert_eq!(setting("LARP_VSYNC"), None);
    }
}
