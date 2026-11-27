use std::collections::HashMap;
use std::env;
use std::fs;
use std::path::{Path, PathBuf};
use std::process::ExitCode;

fn normalize(path: &Path) -> PathBuf {
    let mut normalized = PathBuf::new();
    for part in path.components() {
        use std::path::Component::*;
        match part {
            CurDir => {}
            ParentDir => { normalized.pop(); }
            _ => normalized.push(part.as_os_str()),
        }
    }
    normalized
}

fn key(path: &Path) -> String {
    path.to_string_lossy().to_lowercase()
}

fn resolve(cwd: &Path, map_file: &Path) -> Result<Option<PathBuf>, String> {
    let data = fs::read_to_string(map_file).map_err(|err| err.to_string())?;
    let mut mappings = HashMap::new();
    for line in data.trim_start_matches('\u{feff}').lines().map(str::trim) {
        if line.is_empty() || line.starts_with('#') {
            continue;
        }
        let (project, jdk) = line.split_once('|').ok_or("invalid map entry")?;
        let (project, jdk) = (Path::new(project.trim()), Path::new(jdk.trim()));
        if project.as_os_str().is_empty() || !jdk.is_absolute() || jdk.to_string_lossy().contains('|') {
            return Err("invalid map entry".into());
        }
        let project = map_file.parent().unwrap().join(project);
        mappings.insert(key(&normalize(&project)), normalize(jdk));
    }
    for dir in normalize(cwd).ancestors() {
        if let Some(jdk) = mappings.remove(&key(dir)) {
            return Ok(Some(jdk));
        }
    }
    Ok(None)
}

fn json_string(path: &Path) -> String {
    let mut json = String::from("\"");
    for ch in path.to_string_lossy().chars() {
        match ch {
            '"' | '\\' => {
                json.push('\\');
                json.push(ch);
            }
            ch if ch.is_ascii_control() => {
                use std::fmt::Write;
                write!(json, "\\u{:04x}", ch as u32).unwrap();
            }
            _ => json.push(ch),
        }
    }
    json.push('"');
    json
}

fn run(args: &[String]) -> Result<(), String> {
    if args == ["noop"] {
        println!("null");
        return Ok(());
    }
    let [cmd, cwd_flag, cwd, map_flag, map] = args else {
        return Err("usage: cart env --cwd <absolute path> --map <absolute path>".into());
    };
    let (cwd, map) = (Path::new(cwd), Path::new(map));
    if cmd != "env" || cwd_flag != "--cwd" || map_flag != "--map" ||
        !cwd.is_absolute() || !map.is_absolute() {
        return Err("usage: cart env --cwd <absolute path> --map <absolute path>".into());
    }
    match resolve(cwd, &normalize(map))? {
        Some(jdk) => println!("{}", json_string(&jdk)),
        None => println!("null"),
    }
    Ok(())
}

fn main() -> ExitCode {
    match run(&env::args().skip(1).collect::<Vec<_>>()) {
        Ok(()) => ExitCode::SUCCESS,
        Err(err) => {
            eprintln!("{err}");
            ExitCode::FAILURE
        }
    }
}
