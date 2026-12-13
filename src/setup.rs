// SPDX-License-Identifier: GPL-3.0-or-later

use crate::{configured_path, invalid, require_file};
use serde_json::{Value, json};
use std::{
    env,
    fs::{self, OpenOptions},
    io::{self, BufRead, Write},
    path::{Path, PathBuf},
};

const FILENAME: &str = "paths.local.json";
pub(crate) const GAME_EXE: &str = "game_scarlett_master.exe";

pub(crate) fn read_json(path: &Path) -> io::Result<Option<Value>> {
    let text = match fs::read_to_string(path) {
        Ok(text) => text,
        Err(error) if error.kind() == io::ErrorKind::NotFound => return Ok(None),
        Err(error) => return Err(error),
    };
    serde_json::from_str::<Value>(text.trim_start_matches('\u{feff}'))
        .map_err(|error| invalid(format!("{}: {error}", path.display())))
        .and_then(|config| {
            if config.is_object() { Ok(Some(config)) }
            else { Err(invalid(format!("{} must contain a JSON object.", path.display()))) }
        })
}

pub(crate) fn load(runtime: &Path) -> io::Result<Option<Value>> {
    read_json(&runtime.join(FILENAME))
}

fn host_config() -> Option<Value> {
    let appdata = PathBuf::from(env::var_os("APPDATA")?);
    read_json(&appdata.join("app.skuza.vodka").join("launcher-config.json")).ok().flatten()
}

fn same_path(a: &Path, b: &Path) -> bool {
    a == b || match (a.canonicalize(), b.canonicalize()) {
        (Ok(a), Ok(b)) => a == b,
        _ => false,
    }
}

fn matches_install(config: &Value, exe: &Path, game: &Path) -> bool {
    let paths = &config["paths"];
    let host_exe = configured_path(paths, "larpExe").and_then(|p| vodka_executable(p).ok());
    let host_game = configured_path(paths, "gameDir");
    host_exe.is_some_and(|p| same_path(&p, exe))
        && host_game.is_some_and(|p| same_path(&p, game))
}

fn merge_settings(config: Value, host: Option<Value>) -> Value {
    let paths = &config["paths"];
    let exe = configured_path(paths, "larpExe").and_then(|p| vodka_executable(p).ok());
    let game = configured_path(paths, "gameDir");
    let mut resolved = match (exe, game) {
        (Some(exe), Some(game)) => host.filter(|value| matches_install(value, &exe, &game))
            .unwrap_or_else(|| json!({})),
        _ => json!({}),
    };
    for section in ["paths", "launch"] {
        let mut values = resolved[section].as_object().cloned().unwrap_or_default();
        if let Some(local) = config[section].as_object() { values.extend(local.clone()); }
        resolved[section] = Value::Object(values);
    }
    resolved
}

// No inherited paths are written to disk by this function.
pub(crate) fn resolve(config: Value) -> Value {
    merge_settings(config, host_config())
}

pub(crate) fn vodka_executable(path: PathBuf) -> io::Result<PathBuf> {
    let exe = if path.is_dir() { path.join("vodka.exe") } else { path };
    if !exe.file_name().is_some_and(|name| name.eq_ignore_ascii_case("vodka.exe")) {
        return Err(invalid("Choose the VODKA folder or its vodka.exe."));
    }
    require_file(&exe)?;
    Ok(exe)
}

pub(crate) fn verify_directory(path: PathBuf, may_create: bool) -> io::Result<PathBuf> {
    match fs::metadata(&path) {
        Ok(metadata) if metadata.is_dir() => Ok(path),
        Err(error) if may_create && error.kind() == io::ErrorKind::NotFound => Ok(path),
        _ => Err(invalid(format!("Directory unavailable: {}", path.display()))),
    }
}

pub(crate) fn answer(input: &mut impl BufRead, output: &mut impl Write, label: &str, hint: Option<&str>) -> io::Result<String> {
    write!(output, "{label}")?;
    if let Some(hint) = hint { write!(output, " [{hint}]")?; }
    write!(output, ": ")?;
    output.flush()?;
    let mut line = String::new();
    if input.read_line(&mut line)? == 0 {
        return Err(io::Error::new(io::ErrorKind::UnexpectedEof, "Setup cancelled."));
    }
    let line = line.trim();
    Ok(if line.is_empty() { hint.unwrap_or_default() } else { line }.to_owned())
}

fn prompt_folder(input: &mut impl BufRead, output: &mut impl Write, label: &str,
    default: Option<PathBuf>, validate: impl Fn(&Path) -> io::Result<()>) -> io::Result<PathBuf> {
    let hint = default.as_ref().and_then(|path| path.to_str());
    loop {
        let line = answer(input, output, label, hint)?;
        let path = PathBuf::from(line.strip_prefix('"').and_then(|tail| tail.strip_suffix('"')).unwrap_or(&line));
        if !path.is_absolute() || !path.is_dir() {
            writeln!(output, "Enter an existing absolute folder path.")?;
            continue;
        }
        match validate(&path) {
            Ok(()) => return Ok(path),
            Err(error) => writeln!(output, "{error}")?,
        }
    }
}

fn collect(previous: Option<&Value>, defaults: &Value,
    input: &mut impl BufRead, output: &mut impl Write) -> io::Result<Value> {
    let paths = &defaults["paths"];
    let vodka_default = configured_path(paths, "larpExe").map(|path| {
        if path.file_name().is_some_and(|name| name.eq_ignore_ascii_case("vodka.exe")) {
            path.parent().map(Path::to_path_buf).unwrap_or(path)
        } else { path }
    });
    let vodka = prompt_folder(input, output, "VODKA folder", vodka_default,
        |path| require_file(&path.join("vodka.exe")))?;
    let game = prompt_folder(input, output, "Game folder", configured_path(paths, "gameDir"),
        |path| require_file(&path.join(GAME_EXE)))?;
    let exe = vodka.join("vodka.exe");
    // Preserve legacy overrides only if the installation did not change.
    let mut config = previous.filter(|old| matches_install(old, &exe, &game))
        .cloned().unwrap_or_else(|| json!({"paths": {}}));
    config["paths"]["larpExe"] = json!(exe);
    config["paths"]["gameDir"] = json!(game);
    Ok(config)
}

pub(crate) fn save(destination: &Path, config: &Value) -> io::Result<()> {
    let temp = destination.with_extension(format!("json.{}.tmp", std::process::id()));
    let mut file = OpenOptions::new().write(true).create_new(true).open(&temp)?;
    let result = serde_json::to_writer_pretty(&mut file, config)
        .map_err(io::Error::from).and_then(|()| file.sync_all());
    drop(file);
    let result = result.and_then(|()| fs::rename(&temp, destination));
    if result.is_err() { let _ = fs::remove_file(&temp); }
    result
}

pub(crate) fn configure(runtime: &Path, previous: Option<Value>) -> io::Result<Value> {
    let defaults = previous.clone().or_else(host_config).unwrap_or_default();
    println!("CoopSplitscreenVodka setup. Press Enter to accept a suggested folder.");
    let config = collect(previous.as_ref(), &defaults, &mut io::stdin().lock(), &mut io::stdout().lock())?;
    save(&runtime.join(FILENAME), &config)?;
    println!("Setup saved.");
    Ok(config)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_prompt_only_accepts_defaults_after_a_line_is_read() {
        let mut output = Vec::new();
        assert_eq!(answer(&mut &b"\r\n"[..], &mut output, "Label", Some("default")).unwrap(), "default");
        assert_eq!(answer(&mut &b""[..], &mut output, "Label", Some("default")).unwrap_err().kind(), io::ErrorKind::UnexpectedEof);
    }

    #[test]
    fn two_folders_only_and_matching_host_cache_is_inherited() {
        let root = env::temp_dir().join(format!("coop-setup-{}-{}", std::process::id(),
            std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).unwrap().as_nanos()));
        let vodka = root.join("vodka");
        let game = root.join("game");
        fs::create_dir_all(&vodka).unwrap();
        fs::create_dir_all(&game).unwrap();
        fs::write(vodka.join("vodka.exe"), b"").unwrap();
        fs::write(game.join(GAME_EXE), b"").unwrap();
        let input = format!("{}\n{}\n", vodka.display(), game.display());
        let mut output = Vec::new();
        let config = collect(None, &Value::Null, &mut input.as_bytes(), &mut output).unwrap();
        assert_eq!(config["paths"].as_object().unwrap().len(), 2);
        assert_eq!(String::from_utf8(output).unwrap(), "VODKA folder: Game folder: ");
        let mut host = config.clone();
        host["paths"]["cacheDir"] = json!(root.join("cache"));
        assert_eq!(merge_settings(config.clone(), Some(host.clone()))["paths"]["cacheDir"], host["paths"]["cacheDir"]);
        let mut unrelated = host.clone();
        unrelated["paths"]["gameDir"] = json!(root.join("other"));
        assert!(merge_settings(config.clone(), Some(unrelated))["paths"]["cacheDir"].is_null());
        let result = collect(Some(&host), &host, &mut &b"\n\n"[..], &mut Vec::new()).unwrap();
        assert_eq!(result, host);
        save(&root.join(FILENAME), &config).unwrap();
        assert_eq!(load(&root).unwrap(), Some(config));
        fs::remove_dir_all(root).unwrap();
    }
}
