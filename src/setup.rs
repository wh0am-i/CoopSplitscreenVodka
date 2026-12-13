// SPDX-License-Identifier: GPL-3.0-or-later

use crate::{configured_path, console, invalid, require_file};
use serde_json::{Map, Value, json};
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
            if config.is_object() {
                Ok(Some(config))
            } else {
                Err(invalid(format!("{} must contain a JSON object.", path.display())))
            }
        })
}

pub(crate) fn load(runtime: &Path) -> io::Result<Option<Value>> {
    read_json(&runtime.join(FILENAME))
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

fn prompt_path(
    input: &mut impl BufRead,
    output: &mut impl Write,
    label: &str,
    default: Option<PathBuf>,
    optional: bool,
    validate: impl Fn(PathBuf) -> io::Result<PathBuf>,
) -> io::Result<Option<PathBuf>> {
    let hint = default.as_ref().and_then(|path| path.to_str());
    loop {
        let line = answer(input, output, label, hint)?;
        if optional && (line.is_empty() || line == "-") { return Ok(None); }
        let path = PathBuf::from(line.strip_prefix('"').and_then(|tail| tail.strip_suffix('"')).unwrap_or(&line));
        if !path.is_absolute() {
            writeln!(output, "Enter an absolute path.")?;
            continue;
        }
        match validate(path) {
            Ok(path) => return Ok(Some(path)),
            Err(error) => writeln!(output, "{error}")?,
        }
    }
}

fn collect(
    runtime: &Path,
    base: Value,
    input: &mut impl BufRead,
    output: &mut impl Write,
) -> io::Result<Value> {
    let defaults = &base["paths"];
    let install = prompt_path(input, output, "VODKA folder or vodka.exe", configured_path(defaults, "larpExe"), false, vodka_executable)?
        .expect("required path");
    let game = prompt_path(input, output, "Game folder", configured_path(defaults, "gameDir"), false, |path| {
        require_file(&path.join(GAME_EXE))?;
        Ok(path)
    })?;
    let cache = prompt_path(input, output, "Cache folder", configured_path(defaults, "cacheDir").or_else(|| Some(runtime.join("cache"))), false, |path| verify_directory(path, true))?;
    let data = prompt_path(input, output, "Data and saves folder", configured_path(defaults, "dataDir").or_else(|| Some(runtime.join("data"))), false, |path| verify_directory(path, true))?;
    let shaders = prompt_path(
        input,
        output,
        "Shader replacements folder",
        configured_path(defaults, "shaderReplace").or_else(|| install.parent().map(|parent| parent.join("shader-replace"))),
        false,
        |path| verify_directory(path, false),
    )?;
    let bindings = prompt_path(input, output, "Bindings file (optional, - for automatic)", configured_path(defaults, "bindings"), true, |path| {
        require_file(&path)?;
        Ok(path)
    })?;
    let mut launch = base["launch"].as_object().cloned().unwrap_or_else(Map::new);
    let default_console = console(&base["launch"]).unwrap_or("series-s");
    loop {
        let value = answer(input, output, "Console preset (series-s or series-x)", Some(default_console))?;
        if matches!(value.as_str(), "series-s" | "series-x") {
            launch.insert("console".into(), Value::String(value));
            break;
        }
        writeln!(output, "Choose series-s or series-x.")?;
    }
    Ok(json!({
        "paths": { "larpExe": install, "gameDir": game, "cacheDir": cache, "dataDir": data, "shaderReplace": shaders, "bindings": bindings },
        "launch": launch
    }))
}

pub(crate) fn save(destination: &Path, config: &Value) -> io::Result<()> {
    let temp = destination.with_extension(format!("json.{}.tmp", std::process::id()));
    let mut file = OpenOptions::new().write(true).create_new(true).open(&temp)?;
    let result = serde_json::to_writer_pretty(&mut file, config)
        .map_err(io::Error::from)
        .and_then(|()| file.sync_all());
    drop(file);
    let result = result.and_then(|()| fs::rename(&temp, destination));
    if result.is_err() { let _ = fs::remove_file(&temp); }
    result
}

pub(crate) fn configure(runtime: &Path, previous: Option<Value>) -> io::Result<()> {
    let base = previous.or_else(|| {
        let appdata = PathBuf::from(env::var_os("APPDATA")?);
        read_json(&appdata.join("app.skuza.vodka").join("launcher-config.json")).ok().flatten()
    });
    println!("CoopSplitscreenVodka setup. Press Enter to accept a suggested path.");
    let config = collect(runtime, base.unwrap_or_default(), &mut io::stdin().lock(), &mut io::stdout().lock())?;
    save(&runtime.join(FILENAME), &config)?;
    println!("Setup saved. Run Play-CoopSplitscreenVodka.bat again to play.");
    Ok(())
}

#[cfg(test)]
mod tests {
    #[test]
    fn a_prompt_only_accepts_defaults_after_a_line_is_read() {
        let mut output = Vec::new();
        assert_eq!(super::answer(&mut &b"\r\n"[..], &mut output, "Label", Some("default")).unwrap(), "default");
        let error = super::answer(&mut &b""[..], &mut output, "Label", Some("default")).unwrap_err();
        assert_eq!(error.kind(), std::io::ErrorKind::UnexpectedEof);
    }
}
