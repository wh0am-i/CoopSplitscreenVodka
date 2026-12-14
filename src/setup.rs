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

fn select_installation(
    input: &mut impl BufRead,
    output: &mut impl Write,
    previous: Option<&Value>,
) -> io::Result<Value> {
    let default = previous.and_then(|value| configured_path(&value["paths"], "officialLauncherDir"));
    let hint = default.as_deref().and_then(Path::to_str).unwrap_or("");
    let line = answer(input, output, "Official VODKA launcher folder (blank for the roaming profile)", Some(hint))?;
    let line = line.strip_prefix('"').and_then(|tail| tail.strip_suffix('"')).unwrap_or(&line);
    let mut config = previous.cloned().unwrap_or_else(|| json!({}));
    if !config["paths"].is_object() {
        config["paths"] = json!({});
    }
    let paths = config["paths"].as_object_mut().expect("paths is an object");
    if line.is_empty() {
        paths.remove("officialLauncherDir");
    } else {
        let dir = PathBuf::from(line);
        if !dir.is_absolute() {
            return Err(invalid("Enter the absolute folder containing the official VODKA launcher."));
        }
        require_file(&dir.join("vodka-launcher.exe"))?;
        paths.insert("officialLauncherDir".into(), json!(dir));
    }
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
    println!("CoopSplitscreenVodka uses the official launcher settings for game, runtime, cache and data paths.");
    let config = select_installation(&mut io::stdin().lock(), &mut io::stdout().lock(), previous.as_ref())?;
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
    fn selecting_the_roaming_profile_leaves_legacy_settings_unmodified() {
        let old = json!({
            "paths": {"larpExe": "old/vodka.exe", "cacheDir": "old/cache"},
            "launch": {"resolution": "1280x720"}
        });
        let current = select_installation(&mut &b"\n"[..], &mut Vec::new(), Some(&old)).unwrap();
        assert_eq!(old, current);
    }
}
