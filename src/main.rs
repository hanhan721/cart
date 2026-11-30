use messages::{chinese, choose, io_error};
use serde_json::{Value, json};
use std::collections::BTreeMap;
use std::env;
use std::fs;
use std::io::{self, Write};
use std::path::{Path, PathBuf};
use std::process::ExitCode;
use std::sync::atomic::{AtomicU64, Ordering};
use toml_edit::{DocumentMut, InlineTable, Item, Table, value};

mod messages;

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
    let root = PathBuf::from(env::var_os("CART_INSTALL_ROOT").ok_or(choose(
        "Set CART_INSTALL_ROOT to your JDK installation root",
        "请设置 CART_INSTALL_ROOT，指向存放 JDK 的工具目录。",
    ))?);
    if !root.is_absolute() {
        return Err(choose(
            "CART_INSTALL_ROOT must be an absolute path",
            "CART_INSTALL_ROOT 必须是绝对路径。",
        )
        .into());
    }
    Ok(root)
}

fn discover(root: &Path) -> Result<Inventory> {
    let mut installed = Inventory::new();
    let java = root.join("java");
    let entries = fs::read_dir(&java).map_err(|error| {
        if chinese() {
            format!(
                "无法扫描 JDK 目录“{}”。{}。",
                java.display(),
                io_error(&error)
            )
        } else {
            error.to_string()
        }
    })?;
    for entry in entries {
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
            Err(error) => return Err(read_error(&path.join("release"), error).into()),
        };
        let Some(version) = release.lines().find_map(|line| {
            line.strip_prefix("JAVA_VERSION=\"")
                .and_then(|v| v.strip_suffix('"'))
        }) else {
            continue;
        };
        if version_parts(version).is_some() && installed.insert(version.into(), path).is_some() {
            return Err(if chinese() {
                format!("检测到多套 OpenJDK 报告了相同的版本 {version}。")
            } else {
                format!("Multiple OpenJDK installations report version {version}")
            }
            .into());
        }
    }
    Ok(installed)
}

fn select(installed: &Inventory, request: &str) -> Result<String> {
    let major = request
        .strip_prefix("java@")
        .and_then(version_parts)
        .filter(|parts| parts.len() == 1)
        .ok_or(version_usage())?[0];
    installed
        .keys()
        .filter_map(|version| Some((version_parts(version)?, version)))
        .filter(|(parts, _)| parts[0] == major)
        .max_by(|(left, _), (right, _)| left.cmp(right))
        .map(|(_, version)| version.clone())
        .ok_or_else(|| {
            if chinese() {
                format!("未安装 OpenJDK {major}。运行 `cart list` 查看已安装的版本。")
            } else {
                format!("OpenJDK {major} is not installed")
            }
            .into()
        })
}

fn version_usage() -> &'static str {
    choose(
        "Expected java@<major>, for example java@21",
        "请使用 `java@主版本号` 格式，例如 `java@21`。",
    )
}

fn display_error(error: &(dyn std::error::Error + 'static)) -> String {
    if let Some(error) = error.downcast_ref::<io::Error>() {
        io_error(error)
    } else {
        error.to_string()
    }
}

fn read_error(path: &Path, error: io::Error) -> String {
    if chinese() {
        format!("无法读取“{}”。{}。", path.display(), io_error(&error))
    } else {
        error.to_string()
    }
}

fn parse_project(path: &Path, text: &str) -> Result<DocumentMut> {
    let text = text.trim_start_matches('\u{feff}');
    text.parse::<DocumentMut>().map_err(|error| {
        if !chinese() {
            return error.into();
        }
        let location = error
            .span()
            .and_then(|span| text.get(..span.start))
            .map(|before| {
                let line = before.bytes().filter(|byte| *byte == b'\n').count() + 1;
                let column = before
                    .rsplit('\n')
                    .next()
                    .unwrap_or_default()
                    .chars()
                    .count()
                    + 1;
                format!("第 {line} 行、第 {column} 列附近的")
            })
            .unwrap_or_default();
        format!("无法解析“{}”。请检查{location} TOML 语法。", path.display()).into()
    })
}

fn selected_message(version: &str) -> String {
    if chinese() {
        format!("已将当前项目的 Java 版本设为 OpenJDK {version}。")
    } else {
        format!("Using openjdk-{version}")
    }
}

fn java_version(doc: &DocumentMut) -> Result<Option<&str>> {
    let Some(tools) = doc.get("tools") else {
        return Ok(None);
    };
    let tools = tools
        .as_table_like()
        .ok_or(choose("tools must be a table", "`tools` 必须是 TOML 表。"))?;
    let Some(java) = tools.get("java") else {
        return Ok(None);
    };
    let java = java.as_table_like().ok_or(choose(
        "tools.java must be a table",
        "`tools.java` 必须是 TOML 表。",
    ))?;
    if java.get("distribution").and_then(Item::as_str) != Some("openjdk") {
        return Err(choose(
            "tools.java.distribution must be openjdk",
            "`tools.java.distribution` 必须是 `openjdk`。",
        )
        .into());
    }
    let version = java.get("version").and_then(Item::as_str).ok_or(choose(
        "tools.java.version must be a version string",
        "`tools.java.version` 必须是版本字符串。",
    ))?;
    if version_parts(version).is_none() {
        return Err(choose(
            "tools.java.version must be a numeric version string",
            "`tools.java.version` 只能包含数字和点。",
        )
        .into());
    }
    Ok(Some(version))
}

fn update_project(path: &Path, version: &str) -> Result<()> {
    let contents = match fs::read_to_string(path) {
        Ok(contents) => contents,
        Err(error) if error.kind() == io::ErrorKind::NotFound => String::new(),
        Err(error) => return Err(read_error(path, error).into()),
    };
    let mut doc = parse_project(path, &contents)?;
    let tools = doc
        .entry("tools")
        .or_insert(Item::Table(Table::new()))
        .as_table_like_mut()
        .ok_or(choose("tools must be a table", "`tools` 必须是 TOML 表。"))?;
    if let Some(java) = tools.get_mut("java") {
        let java = java.as_table_like_mut().ok_or(choose(
            "tools.java must be a table",
            "`tools.java` 必须是 TOML 表。",
        ))?;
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
    let write_error = |error: io::Error| {
        if chinese() {
            format!("无法更新“{}”。{}。", path.display(), io_error(&error))
        } else {
            error.to_string()
        }
    };
    let mut file = fs::OpenOptions::new()
        .write(true)
        .create_new(true)
        .open(&temporary)
        .map_err(write_error)?;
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
    Ok(result.map_err(write_error)?)
}

fn print_json(data: Value) -> Result<()> {
    serde_json::to_writer(io::stdout().lock(), &data)?;
    Ok(())
}

fn read_project(path: &Path) -> Result<Option<String>> {
    let text = fs::read_to_string(path)?;
    let doc = parse_project(path, &text)?;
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
    let payload = json_hex(&json!({
        "exe": executable, "installed": installed, "daemon": use_daemon,
        "chinese": chinese(), "messages": shell_messages(),
    }))?;
    let host_error = choose(
        "cart requires PowerShell 7.2 or later",
        "Cart 自动切换需要 PowerShell 7.2 或更新版本。",
    );
    let host_error_bytes = host_error
        .as_bytes()
        .iter()
        .map(u8::to_string)
        .collect::<Vec<_>>()
        .join(",");
    print!(
        "{}",
        include_str!("init.ps1")
            .replace("CART_INIT_PAYLOAD", &payload)
            .replace("CART_INIT_HOST_ERROR", &host_error_bytes)
    );
    Ok(())
}

fn shell_messages() -> Value {
    json!({
        "noData": choose("cart returned no data (exit code {0})", "Cart 未返回数据，退出代码为 {0}。"),
        "pipeClosed": choose("cart daemon closed the pipe", "与 Cart 后台的连接已断开。"),
        "startFailed": choose("Could not start cart daemon (WMI code {0})", "无法启动 Cart 后台进程（WMI 错误代码 {0}）。"),
        "root": choose("Set CART_INSTALL_ROOT to an absolute JDK installation root", "请将 CART_INSTALL_ROOT 设置为工具目录的绝对路径。"),
        "unavailable": choose("cart daemon is unavailable; run cart refresh", "Cart 后台当前不可用。请运行 `cart refresh` 重试。"),
        "timeout": choose("daemon request timed out; run cart refresh", "等待 Cart 后台响应超时。请运行 `cart refresh` 重试。"),
        "largeRequest": choose("cart daemon request is too large", "Cart 后台的请求超出大小限制。"),
        "responseSize": choose("Invalid cart daemon response size", "Cart 后台的响应大小无效。"),
        "response": choose("Invalid cart daemon response", "Cart 后台的响应格式无效。"),
        "daemonError": choose("cart daemon: {0}", "Cart 后台：{0}"),
        "result": choose("Invalid cart daemon result", "Cart 后台的返回结果无效。"),
        "project": choose("Invalid cart daemon project result", "Cart 后台返回的项目配置格式无效。"),
        "inventory": choose("Invalid cart daemon inventory result", "Cart 后台返回的 JDK 清单格式无效。"),
        "missingJdk": choose("OpenJDK {0} is unavailable. Check cart list and run cart refresh.", "OpenJDK {0} 不可用。请用 `cart list` 检查已安装的版本，再运行 `cart refresh` 重新加载。"),
        "filesystem": choose("Run cart use from a filesystem directory", "请先切换到文件系统中的目录，再运行 `cart use`。"),
        "operationFailed": "无法应用 Cart 的 Java 环境（系统错误代码 {0}）。",
    })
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
            println!("{}", selected_message(&version));
            Ok(())
        }
        ["--use-java", request] => {
            let (version, installed) = use_java(request)?;
            // Keep native stdout ASCII so PowerShell can recover UTF-8 paths on any code page.
            println!(
                "{}",
                json_hex(&json!({"version": version, "message": selected_message(&version), "installed": installed}))?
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
        ["--stop-installed-daemon", path, locale] if Path::new(path).is_absolute() => {
            messages::set_locale(locale);
            daemon::stop_installed(Path::new(path))
        }
        ["refresh"] => Err(choose("Activate cart in PowerShell before running cart refresh", "请先在 PowerShell 中激活 Cart，再运行 `cart refresh`。").into()),
        ["--inventory"] => print_json(json!(discover(&install_root()?)?)),
        ["--read-project", file] => print_json(json!({"java": read_project(Path::new(file))?})),
        _ => Err(choose(concat!(
            "Usage: cart list | cart use java@<major> | cart init pwsh [--daemon] | cart refresh",
            " | cart exec [java@<major>] -- <program> [args...]"
        ), concat!(
            "用法：cart list | cart use java@主版本号 | cart init pwsh [--daemon] | cart refresh",
            " | cart exec [java@主版本号] -- <程序> [参数...]"
        ))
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
                eprintln!("cart: {}", display_error(error.as_ref()));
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
                let _ = print_json(json!({"error": display_error(error.as_ref())}));
            } else {
                eprintln!("cart: {}", display_error(error.as_ref()));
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
