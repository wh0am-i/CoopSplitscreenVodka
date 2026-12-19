// SPDX-License-Identifier: GPL-3.0-or-later

mod setup;
mod controllers;
mod official;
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
        .ok_or_else(|| invalid(format!("Set {key} in the official VODKA launcher's folder settings.")))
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
    runtime: official::Runtime,
    game_exe: PathBuf,
    cache: PathBuf,
    data: PathBuf,
    shaders: PathBuf,
    bindings: Option<PathBuf>,
    mods: PathBuf,
    input: PathBuf,
    module: PathBuf,
    options: Value,
    theme: Value,
}

impl Launch {
    fn from_config(config: Value, runtime: &Path) -> io::Result<Self> {
        let paths = &config["paths"];
        let exe = setup::vodka_executable(required_path(paths, "larpExe")?)?;
        let engine = official::Runtime::inspect(&exe)?;
        let game_dir = required_path(paths, "gameDir")?;
        let game_exe = game_dir.join(setup::GAME_EXE);
        require_file(&game_exe)?;
        let install = exe.parent().expect("validated executable");
        let cache = setup::verify_directory(required_path(paths, "cacheDir")?, true)?;
        let data = setup::verify_directory(required_path(paths, "dataDir")?, true)?;
        let shaders = configured_path(paths, "shaderReplace").unwrap_or_else(|| install.join("shader-replace"));
        if !shaders.is_absolute() {
            return Err(invalid("The official shader replacements folder must be absolute."));
        }
        let shaders = setup::verify_directory(shaders, false)?;
        let bindings = configured_path(paths, "bindings")
            .filter(|path| path.is_absolute() && path.is_file())
            .or_else(|| {
                [game_dir.join("bindings.ini"), data.join("bindings.ini")].into_iter().find(|p| p.is_file())
            });
        // LARP_MODS_DIR contributes to VODKA's warm-manifest-v2 identity.
        // Version the module name, keep the active directory stable.
        let mods = runtime.join("split").join("active");
        let options = config.get("launch").cloned().unwrap_or_default();
        official::check_mods(paths, &options, &mods)?;
        let input = runtime.join("host-input");
        let module = mods.join(format!("CoopSplitscreenVodka-{BUILD_ID}.dll"));
        for file in [
            module.clone(), input.join("SDL3.dll"), mods.join("ScriptHookVI.dll"),
            mods.join("shvi").join("plugins").join("CoopSplitscreenStory.asi"),
            mods.join("shvi").join("natives").join("1794606036.json"),
        ] { require_file(&file)?; }
        for item in mods.read_dir()? {
            let path = item?.path();
            if path.file_name().and_then(|name| name.to_str()).is_some_and(|name| {
                let lower = name.to_ascii_lowercase();
                lower.starts_with("coopsplitscreenvodka-") && lower.ends_with(".dll")
            }) && path != module {
                return Err(invalid(format!("Another Coop build is in the active directory: {}", path.display())));
            }
        }
        console(&options)?;
        let theme = config.get("theme").cloned().unwrap_or_default();
        Ok(Self { exe, runtime: engine, game_exe, cache, data, shaders, bindings, mods, input, module, options, theme })
    }

    fn command(&self) -> io::Result<Command> {
        let install = self.exe.parent().expect("validated executable");
        let game = self.game_exe.parent().expect("validated game executable");
        let mut command = Command::new(&self.exe);
        for key in official::MANAGED {
            command.env_remove(key);
        }
        command.current_dir(install)
            .env("LARP_GAME_DIR", game)
            .env("LARP_CACHE_DIR", &self.cache)
            .env("LARP_DATA_DIR", &self.data)
            .env("LARP_MODS_DIR", &self.mods)
            .env("LARP_SHADER_REPLACE", &self.shaders)
            .env("LARP_LOG", "info")
            .env("NO_COLOR", "1");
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
            let path = [install.join(folder), game.join("bin").join(folder)]
                .into_iter()
                .find(|dir| markers.iter().any(|marker| dir.join(marker).is_file()))
                .or_else(|| matches!(folder, "dlss" | "fsr" | "xess" | "dlss-int8").then(|| install.join(folder)));
            if let Some(path) = path.filter(|_| folder != "dlss-int8" || self.options["dlssInt8"].as_str().is_some_and(|v| v != "off")) {
                command.env(key, path);
            }
        }
        if enabled(&self.options, "useMfgUnlocker", true)
            && command.get_envs().any(|(key, value)| key == "LARP_STREAMLINE_DIR" && value.is_some())
            && let Some(path) = [
                self.options["mfgUnlocker"].as_str().filter(|path| !path.is_empty()).map(PathBuf::from),
                Some(install.join("mfg").join("MFGUnlocker.dll")),
                Some(game.join("bin").join("mfg").join("MFGUnlocker.dll")),
            ].into_iter().flatten().find(|path| path.is_absolute() && path.is_file())
        {
            command.env("LARP_MFG_UNLOCKER", path);
        }
        command.env("LARP_OVERLAY_THEME", official::theme_env(&self.theme));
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
        // Keep the title's single input route exclusive to the selected device.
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
        _ => Err(invalid("Select Series S or Series X in the official VODKA launcher.")),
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
        ("rainFix", "LARP_RAIN_FIX", false, "1"),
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
    command.env("LARP_RT", "hardware");
    let workers = options["subrenderWorkers"].as_u64().unwrap_or(8);
    if workers != 0 { command.env("LARP_SUBRENDER_WORKERS", workers.to_string()); }
    if enabled(options, "gpuCrashDiagnostics", false) {
        command.env("LARP_D3D12_DRED", "1");
    }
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
    #[cfg(windows)]
    if let [flag, owner] = args.as_slice() && flag == "--official-input" {
        let pid = owner.to_str().and_then(|s| s.parse::<u32>().ok()).filter(|pid| *pid != 0)
            .ok_or_else(|| invalid("Missing VODKA process id"))?;
        let exe = env::current_exe()?;
        let runtime = exe.parent().expect("input worker directory");
        panel::official_input(pid, runtime)?;
        return Ok(ExitCode::SUCCESS);
    }
    let (mode, diagnostic) = parse_args(&args)?;
    let executable = env::current_exe()?;
    let runtime = executable.parent().expect("launcher executable directory");
    let config = setup::load(runtime);
    if matches!(mode, Mode::Setup) {
        if let Err(error) = &config { eprintln!("Previous setup could not be read: {error}"); }
        setup::configure(runtime, config.ok().flatten())?;
        return Ok(ExitCode::SUCCESS);
    }
    let profile = official::load(&config?.unwrap_or_default())?;
    #[cfg(windows)]
    let _official_lease = if matches!(mode, Mode::Play) {
        let exe = setup::vodka_executable(required_path(&profile.config["paths"], "larpExe")?)?;
        Some(official::installation_lease(&exe)?)
    } else {
        None
    };
    let launch = Launch::from_config(profile.config, runtime)?;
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
    let identity = format!("VODKA {} ({})", launch.runtime.version, launch.runtime.build);
    println!("{identity}");
    println!("VODKA source commit: {}", launch.runtime.source_commit);
    println!("VODKA executable: {}", launch.exe.display());
    println!("Official VODKA settings: {}", profile.path.display());
    println!("Game folder: {}", launch.game_exe.parent().expect("validated game executable").display());
    if matches!(mode, Mode::Check) {
        println!("Module: {}", launch.module.display());
        println!("Input adapter: {}", launch.input.join("SDL3.dll").display());
        println!("ScriptHook log: {}", launch.mods.join("shvi").join("shvi.log").display());
        println!("Cache: {}", launch.cache.display());
        let pipelines = launch.cache.join("pipelines");
        println!("Compiled pipeline index: {}", if pipelines.join("created-pipelines.bin")
            .metadata().is_ok_and(|file| file.len() > 0) { "present" } else { "missing or empty" });
        println!("Data: {}", launch.data.display());
        println!("Shader replacements: {}", launch.shaders.display());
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
    let mut output = File::create_new(&log)?;
    use io::Write;
    writeln!(
        output,
        "{identity}\nVODKA source commit: {}\nVODKA executable: {}\nOfficial VODKA settings: {}",
        launch.runtime.source_commit,
        launch.exe.display(),
        profile.path.display(),
    )?;
    writeln!(output, "Coop {BUILD_ID} cache={} data={} shaders={}", launch.cache.display(), launch.data.display(), launch.shaders.display())?;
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
        apply_options(&mut command, &json!({"resolution": "1920x1080", "asyncCompute": false,
            "rainFix": true, "subrenderWorkers": 0}));
        let setting = |name| {
            command.get_envs().find(|(key, _)| *key == name)
                .and_then(|(_, value)| value).and_then(|value| value.to_str())
        };
        assert_eq!(setting("LARP_RESOLUTION"), Some("1920x1080"));
        assert_eq!(setting("LARP_RAIN_FIX"), Some("1"));
        assert_eq!(setting("LARP_WEATHER_FIX"), None);
        assert_eq!(setting("LARP_SUBRENDER_WORKERS"), None);
        assert_eq!(setting("LARP_ASYNC_COMPUTE"), Some("0"));
        assert_eq!(setting("LARP_VSYNC"), None);
    }
}
