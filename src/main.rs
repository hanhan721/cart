use serde_json::{Value, json};
use std::collections::BTreeMap;
use std::env;
use std::fs;
use std::io::{self, Write};
use std::path::{Path, PathBuf};
use std::process::ExitCode;
use std::sync::atomic::{AtomicU64, Ordering};
use toml_edit::{DocumentMut, InlineTable, Item, Table, value};

#[cfg(windows)]
mod daemon;
#[cfg(windows)]
mod java_exec;

type Result<T> = std::result::Result<T, Box<dyn std::error::Error>>;
type Inventory = BTreeMap<String, PathBuf>;

fn version_parts(version: &str) -> Option<Vec<u32>> {
    let parts: Vec<_> = version
        .split('.')
        .map(str::parse::<u32>)
        .collect::<std::result::Result<_, _>>()
        .ok()?;
    if parts.len() > 4
        || parts[0] == 0
        || version
            != parts
                .iter()
                .map(u32::to_string)
                .collect::<Vec<_>>()
                .join(".")
    {
        return None;
    }
    Some(parts)
}

fn install_root() -> Result<PathBuf> {
    let root = PathBuf::from(
        env::var_os("CART_INSTALL_ROOT")
            .ok_or("Set CART_INSTALL_ROOT to your JDK installation root")?,
    );
    if !root.is_absolute() {
        return Err("CART_INSTALL_ROOT must be an absolute path".into());
    }
    Ok(root)
}

fn discover(root: &Path) -> Result<Inventory> {
    let mut installed = Inventory::new();
    for entry in fs::read_dir(root.join("java"))? {
        let entry = entry?;
        if !entry.file_name().to_string_lossy().starts_with("openjdk-")
            || !entry.file_type()?.is_dir()
        {
            continue;
        }
        let path = entry.path();
        if !path.join("bin/java.exe").is_file() {
            continue;
        }
        let release = match fs::read_to_string(path.join("release")) {
            Ok(release) => release,
            Err(error) if error.kind() == io::ErrorKind::NotFound => continue,
            Err(error) => return Err(error.into()),
        };
        let Some(version) = release.lines().find_map(|line| {
            line.strip_prefix("JAVA_VERSION=\"")
                .and_then(|v| v.strip_suffix('"'))
        }) else {
            continue;
        };
        if version_parts(version).is_some() && installed.insert(version.into(), path).is_some() {
            return Err(format!("Multiple OpenJDK installations report version {version}").into());
        }
    }
    Ok(installed)
}

fn select(installed: &Inventory, request: &str) -> Result<String> {
    let major = request
        .strip_prefix("java@")
        .and_then(version_parts)
        .filter(|parts| parts.len() == 1)
        .ok_or("Expected java@<major>, for example java@21")?[0];
    installed
        .keys()
        .filter_map(|version| Some((version_parts(version)?, version)))
        .filter(|(parts, _)| parts[0] == major)
        .max_by(|(left, _), (right, _)| left.cmp(right))
        .map(|(_, version)| version.clone())
        .ok_or_else(|| format!("OpenJDK {major} is not installed").into())
}

fn java_version(doc: &DocumentMut) -> Result<Option<&str>> {
    let Some(tools) = doc.get("tools") else {
        return Ok(None);
    };
    let tools = tools.as_table_like().ok_or("tools must be a table")?;
    let Some(java) = tools.get("java") else {
        return Ok(None);
    };
    let java = java.as_table_like().ok_or("tools.java must be a table")?;
    if java.get("distribution").and_then(Item::as_str) != Some("openjdk") {
        return Err("tools.java.distribution must be openjdk".into());
    }
    let version = java
        .get("version")
        .and_then(Item::as_str)
        .ok_or("tools.java.version must be a version string")?;
    if version_parts(version).is_none() {
        return Err("tools.java.version must be a numeric version string".into());
    }
    Ok(Some(version))
}

fn update_project(path: &Path, version: &str) -> Result<()> {
    let contents = match fs::read_to_string(path) {
        Ok(contents) => contents,
        Err(error) if error.kind() == io::ErrorKind::NotFound => String::new(),
        Err(error) => return Err(error.into()),
    };
    let mut doc = contents
        .trim_start_matches('\u{feff}')
        .parse::<DocumentMut>()?;
    let tools = doc
        .entry("tools")
        .or_insert(Item::Table(Table::new()))
        .as_table_like_mut()
        .ok_or("tools must be a table")?;
    if let Some(java) = tools.get_mut("java") {
        let java = java
            .as_table_like_mut()
            .ok_or("tools.java must be a table")?;
        for (key, text) in [("distribution", "openjdk"), ("version", version)] {
            let mut replacement = value(text);
            if let Some(previous) = java.get(key).and_then(Item::as_value) {
                *replacement.as_value_mut().unwrap().decor_mut() = previous.decor().clone();
            }
            java.insert(key, replacement);
        }
    } else {
        let mut java = InlineTable::new();
        java.insert("distribution", "openjdk".into());
        java.insert("version", version.into());
        tools.insert("java", value(java));
    }
    static NEXT_TEMP: AtomicU64 = AtomicU64::new(0);
    let suffix = NEXT_TEMP.fetch_add(1, Ordering::Relaxed);
    let temporary = path.with_extension(format!("toml.{}.{suffix}.tmp", std::process::id()));
    let mut file = fs::OpenOptions::new()
        .write(true)
        .create_new(true)
        .open(&temporary)?;
    let mut updated = doc.to_string();
    if contents.contains("\r\n") {
        updated = updated.replace("\r\n", "\n").replace('\n', "\r\n");
    }
    if contents.starts_with('\u{feff}') {
        updated.insert(0, '\u{feff}');
    }
    let written = file.write_all(updated.as_bytes());
    drop(file);
    let result = written.and_then(|()| fs::rename(&temporary, path));
    if result.is_err() {
        let _ = fs::remove_file(&temporary);
    }
    Ok(result?)
}

fn print_json(data: Value) -> Result<()> {
    serde_json::to_writer(io::stdout().lock(), &data)?;
    Ok(())
}

fn read_project(path: &Path) -> Result<Option<String>> {
    let text = fs::read_to_string(path)?;
    let doc = text.trim_start_matches('\u{feff}').parse::<DocumentMut>()?;
    Ok(java_version(&doc)?.map(str::to_owned))
}

fn use_java(request: &str) -> Result<(String, Inventory)> {
    let installed = discover(&install_root()?)?;
    let version = select(&installed, request)?;
    update_project(&env::current_dir()?.join("cart.toml"), &version)?;
    Ok((version, installed))
}

fn json_hex(data: &Value) -> Result<String> {
    Ok(serde_json::to_vec(data)?
        .iter()
        .map(|byte| format!("{byte:02x}"))
        .collect())
}

fn init(use_daemon: bool) -> Result<()> {
    let installed = if use_daemon {
        None
    } else {
        Some(discover(&install_root()?)?)
    };
    let executable = env::current_exe()?;
    // Embed data as hex so project paths cannot become PowerShell syntax.
    let payload =
        json_hex(&json!({"exe": executable, "installed": installed, "daemon": use_daemon}))?;
    print!(
        "{}",
        include_str!("init.ps1").replace("CART_INIT_PAYLOAD", &payload)
    );
    Ok(())
}

fn run(args: &[String]) -> Result<()> {
    match args
        .iter()
        .map(String::as_str)
        .collect::<Vec<_>>()
        .as_slice()
    {
        ["list"] => {
            let installed = discover(&install_root()?)?;
            let mut versions: Vec<_> = installed.keys().collect();
            versions.sort_by_key(|version| version_parts(version));
            for version in versions {
                println!("openjdk-{version}\t{}", installed[version].display());
            }
            Ok(())
        }
        ["use", request] => {
            let (version, _) = use_java(request)?;
            println!("Using openjdk-{version}");
            Ok(())
        }
        ["--use-java", request] => {
            let (version, installed) = use_java(request)?;
            // Keep native stdout ASCII so PowerShell can recover UTF-8 paths on any code page.
            println!(
                "{}",
                json_hex(&json!({"version": version, "installed": installed}))?
            );
            Ok(())
        }
        ["init", "pwsh"] => init(false),
        ["init", "pwsh", "--daemon"] => init(true),
        #[cfg(windows)]
        ["--serve"] => daemon::serve(),
        #[cfg(windows)]
        ["--launch"] => daemon::launch(),
        #[cfg(windows)]
        ["--stop-installed-daemon"] => daemon::stop_installed(&env::current_exe()?),
        #[cfg(windows)]
        ["--stop-installed-daemon", path] if Path::new(path).is_absolute() => {
            daemon::stop_installed(Path::new(path))
        }
        ["refresh"] => Err("Activate cart in PowerShell before running cart refresh".into()),
        ["--inventory"] => print_json(json!(discover(&install_root()?)?)),
        ["--read-project", file] => print_json(json!({"java": read_project(Path::new(file))?})),
        _ => Err(concat!(
            "Usage: cart list | cart use java@<major> | cart init pwsh [--daemon] | cart refresh",
            " | cart exec [java@<major>] -- <program> [args...]"
        )
        .into()),
    }
}

fn main() -> ExitCode {
    let args: Vec<_> = env::args_os().skip(1).collect();
    #[cfg(windows)]
    if let Some(result) = java_exec::dispatch(&args) {
        match result {
            Ok(code) => std::process::exit(code),
            Err(error) => {
                eprintln!("cart: {error}");
                return ExitCode::FAILURE;
            }
        }
    }
    let args: Vec<_> = args
        .iter()
        .map(|arg| arg.to_string_lossy().into_owned())
        .collect();
    match run(&args) {
        Ok(()) => ExitCode::SUCCESS,
        Err(error) => {
            if matches!(
                args.first().map(String::as_str),
                Some("--inventory" | "--read-project")
            ) {
                let _ = print_json(json!({"error": error.to_string()}));
            } else {
                eprintln!("cart: {error}");
            }
            ExitCode::FAILURE
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn selects_highest_numeric_patch_for_requested_major() {
        let inventory = ["21.0.2", "21.0.10", "25.0.1"]
            .into_iter()
            .map(|v| (v.to_owned(), PathBuf::from(v)))
            .collect();
        assert_eq!(select(&inventory, "java@21").unwrap(), "21.0.10");
        assert!(select(&inventory, "java@17").is_err());
    }

    #[test]
    fn updates_java_preserving_comments_and_other_tools() {
        let directory = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
            .join("target")
            .join(format!("test-project-{}", std::process::id()));
        fs::create_dir_all(&directory).unwrap();
        let path = directory.join("cart.toml");
        fs::write(&path, "# Project tools\n[tools]\njava = { distribution = \"openjdk\", version = \"21.0.1\" } # pinned\nnode = { version = \"22\" }\n").unwrap();
        update_project(&path, "21.0.2").unwrap();
        let text = fs::read_to_string(&path).unwrap();
        assert!(
            text.contains("# Project tools")
                && text.contains("# pinned")
                && text.contains("node = { version = \"22\" }")
        );
        assert_eq!(
            java_version(&text.parse().unwrap()).unwrap(),
            Some("21.0.2")
        );
    }
}
