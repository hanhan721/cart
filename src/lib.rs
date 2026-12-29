use messages::io_error;
pub use messages::{chinese, choose};
use serde_json::{Value, json};
use std::collections::BTreeMap;
use std::env;
use std::ffi::OsString;
use std::fs;
use std::io::{self, Write};
use std::path::{Path, PathBuf};
use std::process::ExitCode;
use std::sync::atomic::{AtomicU64, Ordering};
use toml_edit::{DocumentMut, InlineTable, Item, RawString, Table, value};

mod doctor;
mod list;
mod messages;
mod project_lock;
mod tools;

#[cfg(windows)]
mod builtin_migration;
#[cfg(windows)]
mod daemon;
#[cfg(windows)]
mod downloads;
#[cfg(windows)]
pub mod gui_service;
#[cfg(windows)]
pub mod project_terminal;
#[cfg(windows)]
mod setup_shell;
#[cfg(windows)]
mod shims;
#[cfg(windows)]
mod tool_exec;
#[cfg(windows)]
mod uninstall;
#[cfg(windows)]
pub mod updates;
#[cfg(windows)]
mod user_env;

pub const CART_VERSION: &str = env!("CARGO_PKG_VERSION");

pub type Result<T> = std::result::Result<T, Box<dyn std::error::Error>>;
use tools::{Inventory, discover, inventory_data};

fn install_root() -> Result<PathBuf> {
    parse_install_root(env::var_os("CART_INSTALL_ROOT"))
}

fn parse_install_root(value: Option<OsString>) -> Result<PathBuf> {
    let root = PathBuf::from(value.ok_or(choose(
        "Set CART_INSTALL_ROOT to your tool installation root",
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

type Project = BTreeMap<String, Option<String>>;
type ProjectSelection = BTreeMap<String, (Option<String>, PathBuf)>;

fn project_versions(doc: &DocumentMut) -> Result<Project> {
    let Some(tools) = doc.get("tools") else {
        return Ok(Project::new());
    };
    let tools = tools
        .as_table_like()
        .ok_or(choose("tools must be a table", "tools 必须是 TOML 表。"))?;
    let mut versions = Project::new();
    for (name, item) in tools.iter() {
        let Some(tool) = tools::tool_name(name) else {
            continue;
        };
        let settings = item.as_table_like();
        // Older versions accepted scalar entries for tools other than Java.
        if settings.is_none() && tool != "java" {
            continue;
        }
        let version = settings
            .filter(|table| {
                tool != "java"
                    || table
                        .get("distribution")
                        .is_none_or(|item| item.as_str() == Some("openjdk"))
            })
            .and_then(|table| table.get("version"))
            .and_then(Item::as_str)
            .filter(|version| tools::version_parts(version).is_some())
            .map(str::to_owned);
        if versions.insert(tool.clone(), version).is_some() {
            versions.insert(tool, None);
        }
    }
    Ok(versions)
}

fn read_project(path: &Path) -> Result<Project> {
    let text = fs::read_to_string(path)?;
    project_versions(&parse_project(path, &text)?)
}

fn project_selection(directory: &Path, only: Option<&str>) -> Result<ProjectSelection> {
    project_selection_with(directory, only, read_project)
}

fn project_selection_with(
    directory: &Path,
    only: Option<&str>,
    mut read: impl FnMut(&Path) -> Result<Project>,
) -> Result<ProjectSelection> {
    let mut selection = ProjectSelection::new();
    for directory in directory.ancestors() {
        let path = directory.join("cart.toml");
        let versions = match read(&path) {
            Ok(versions) => versions,
            Err(error)
                if error
                    .downcast_ref::<io::Error>()
                    .is_some_and(|error| error.kind() == io::ErrorKind::NotFound) =>
            {
                continue;
            }
            Err(error) if chinese() => {
                return Err(match error.downcast::<io::Error>() {
                    Ok(error) => read_error(&path, *error).into(),
                    Err(error) => error,
                });
            }
            Err(error) => return Err(format!("{}: {error}", path.display()).into()),
        };
        for (tool, version) in versions {
            if only.is_none_or(|name| tool == name) {
                selection
                    .entry(tool)
                    .or_insert_with(|| (version, path.clone()));
            }
        }
        if only.is_some() && !selection.is_empty() {
            break;
        }
    }
    Ok(selection)
}

fn project_version<'a>(tool: &str, version: Option<&'a str>, file: &Path) -> Result<&'a str> {
    version.ok_or_else(|| {
        if chinese() {
            format!("“{}”中工具“{tool}”的版本配置无效。", file.display())
        } else {
            format!(
                "{}: invalid version configuration for {tool}",
                file.display()
            )
        }
        .into()
    })
}

fn update_project(path: &Path, tool: &str, version: &str) -> Result<()> {
    let _lock = project_lock::acquire(path)?;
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
    let mut fields = vec![("version", version)];
    if tool == "java" {
        fields.insert(0, ("distribution", "openjdk"));
    }
    let existing = tools
        .iter()
        .find(|(key, _)| key.eq_ignore_ascii_case(tool))
        .map(|(key, _)| key.to_owned());
    if let Some(existing) = existing {
        let settings = tools
            .get_mut(&existing)
            .and_then(Item::as_table_like_mut)
            .ok_or(choose(
                "The selected entry in tools must be a table",
                "选中的工具配置必须是 TOML 表。",
            ))?;
        for (key, text) in fields {
            let mut replacement = value(text);
            if let Some(previous) = settings.get(key).and_then(Item::as_value) {
                *replacement.as_value_mut().unwrap().decor_mut() = previous.decor().clone();
            }
            settings.insert(key, replacement);
        }
    } else {
        let mut settings = InlineTable::new();
        for (key, text) in fields {
            settings.insert(key, text.into());
        }
        tools.insert(tool, value(settings));
    }
    write_document(path, &doc, &contents)
}

fn write_document(path: &Path, doc: &DocumentMut, original: &str) -> Result<()> {
    write_toml_text(path, &doc.to_string(), original)
}

fn write_toml_text(path: &Path, text: &str, original: &str) -> Result<()> {
    replace_toml_text(path, text, original, |temporary| {
        fs::rename(temporary, path)
    })
}

fn replace_toml_text(
    path: &Path,
    text: &str,
    original: &str,
    replace: impl FnOnce(&Path) -> io::Result<()>,
) -> Result<()> {
    let write_error = |error: io::Error| {
        if chinese() {
            format!("无法更新“{}”。{}。", path.display(), io_error(&error))
        } else {
            error.to_string()
        }
    };
    let mut updated = text.to_owned();
    if original.contains("\r\n") {
        updated = updated.replace("\r\n", "\n").replace('\n', "\r\n");
    }
    if original.starts_with('\u{feff}') {
        updated.insert(0, '\u{feff}');
    }
    Ok(replace_file(path, updated.as_bytes(), replace).map_err(write_error)?)
}

fn replace_file(
    path: &Path,
    data: &[u8],
    replace: impl FnOnce(&Path) -> io::Result<()>,
) -> io::Result<()> {
    static NEXT_TEMP: AtomicU64 = AtomicU64::new(0);
    let suffix = NEXT_TEMP.fetch_add(1, Ordering::Relaxed);
    let mut name = path
        .file_name()
        .expect("target has a filename")
        .to_os_string();
    name.push(format!(".{}.{suffix}.tmp", std::process::id()));
    let temporary = path.with_file_name(name);
    let mut file = fs::OpenOptions::new()
        .write(true)
        .create_new(true)
        .open(&temporary)?;
    let written = file.write_all(data);
    drop(file);
    let result = written.and_then(|()| replace(&temporary));
    if result.is_err() {
        let _ = fs::remove_file(&temporary);
    }
    result
}

fn print_json(data: Value) -> Result<()> {
    serde_json::to_writer(io::stdout().lock(), &data)?;
    Ok(())
}

fn use_tool(request: &str, global: bool, allow_env: bool) -> Result<(String, Inventory)> {
    let (tool, request) = tools::request(request)?;
    let root = install_root()?;
    #[cfg(windows)]
    let managed = downloads::supports(&tool)
        && (!tools::PROMOTED_TOOLS.contains(&tool.as_str())
            || !tools::load_rules(&root)?.legacy_builtins.contains(&tool));
    #[cfg(windows)]
    let mut installed = if root.try_exists()? {
        discover(&root)?
    } else {
        tools::rules(&root)?.into_keys().map(|name| (name, BTreeMap::new())).collect()
    };
    #[cfg(windows)]
    let matched = if managed {
        let versions = tools::versions(&installed, &tool)?;
        if downloads::is_series(request) {
            let prefix = tools::version_parts(request).expect("validated version");
            tools::latest_installed(
                versions.iter().filter(|(_, install)| install.exe.is_file()),
                &prefix,
            )
            .or_else(|| tools::latest_installed(versions, &prefix))
        } else {
            versions.get_key_value(request).map(|(key, installation)| (key.as_str(), installation))
        }
    } else {
        tools::select_match(&installed, &tool, request)?
    };
    #[cfg(windows)]
    let (version, installation) = match matched {
        Some(selected) => selected,
        None if !managed => return Err(tools::missing_version(&tool, request).into()),
        None => {
            let version = downloads::offer_install(&root, &tool, request)?;
            installed = discover(&root)?;
            let (version, installation) = tools::versions(&installed, &tool)?
                .get_key_value(&version)
                .ok_or_else(|| tools::missing_version(&tool, &version))?;
            (version.as_str(), installation)
        }
    };
    #[cfg(not(windows))]
    let installed = discover(&root)?;
    #[cfg(not(windows))]
    let (version, installation) = tools::select(&installed, &tool, request)?;
    installation.check_exe()?;
    if global {
        #[cfg(windows)]
        {
            let preview = user_env::preview(&tool, installation)?;
            if !allow_env && !preview.warnings.is_empty() {
                let changes = preview.warnings.join("\n");
                if !downloads::interactive() {
                    return Err(choose(
                        "Overwriting existing variables requires --allow-env-overwrite",
                        "覆盖已有变量需要 --allow-env-overwrite。",
                    )
                    .into());
                }
                if !downloads::confirm(&format!(
                    "{changes}\n{}",
                    choose("Overwrite existing variables?", "是否覆盖已有变量？")
                ))? {
                    return Err(choose("Cancelled", "已取消。").into());
                }
            }
            user_env::set(&tool, installation, &preview)?;
            let message = if chinese() {
                format!(
                    "已为当前 Windows 用户启用 {tool}@{version}。请重新打开终端以加载更新后的环境。"
                )
            } else {
                format!(
                    "Using {tool}@{version} for the current Windows user. Reopen your terminal to load the updated environment."
                )
            };
            return Ok((message, installed));
        }
        #[cfg(not(windows))]
        return Err(choose(
            "Global tool selection is only available on Windows",
            "全局工具版本选择仅支持 Windows。",
        )
        .into());
    }
    update_project(&env::current_dir()?.join("cart.toml"), &tool, version)?;
    let message = if tool == "java" {
        selected_message(version)
    } else if chinese() {
        format!("已将当前项目的工具版本设为 {tool}@{version}。")
    } else {
        format!("Using {tool}@{version}")
    };
    Ok((message, installed))
}

fn remove_project_tool(path: &Path, tool: &str) -> Result<bool> {
    remove_project_tool_with(path, tool, false)
}

fn remove_project_tool_with(path: &Path, tool: &str, validate: bool) -> Result<bool> {
    let _lock = project_lock::acquire(path)?;
    let contents = match fs::read_to_string(path) {
        Ok(contents) => contents,
        Err(error) if error.kind() == io::ErrorKind::NotFound => return Ok(false),
        Err(error) => return Err(read_error(path, error).into()),
    };
    let mut doc = parse_project(path, &contents)?;
    if validate {
        project_versions(&doc)?;
    }
    let key = {
        let Some(tools) = doc.get("tools").and_then(Item::as_table_like) else {
            return Ok(false);
        };
        let Some((key, _)) = tools
            .iter()
            .find(|(key, _)| key.eq_ignore_ascii_case(tool))
        else {
            return Ok(false);
        };
        key.to_owned()
    };
    let removed = match doc.get_mut("tools") {
        Some(Item::Table(table)) => table.remove(&key).is_some(),
        Some(Item::Value(value)) => value
            .as_inline_table_mut()
            .map(|table| table.remove(&key).is_some())
            .unwrap_or(false),
        _ => false,
    };
    if !removed {
        return Ok(false);
    }
    let empty = match doc.get("tools") {
        Some(Item::Table(table)) => table.is_empty(),
        Some(Item::Value(value)) => value
            .as_inline_table()
            .map(InlineTable::is_empty)
            .unwrap_or(false),
        _ => false,
    };
    if empty {
        // Keep any comment above [tools] even after the table itself is removed.
        let heading = match doc.get("tools") {
            Some(Item::Table(table)) => table
                .decor()
                .prefix()
                .and_then(RawString::as_str)
                .unwrap_or_default()
                .to_owned(),
            Some(Item::Value(value)) => value
                .as_inline_table()
                .and_then(|table| table.decor().prefix())
                .and_then(RawString::as_str)
                .unwrap_or_default()
                .to_owned(),
            _ => String::new(),
        };
        doc.remove("tools");
        if !heading.is_empty() {
            let document_prefix = doc
                .as_table_mut()
                .decor()
                .prefix()
                .and_then(RawString::as_str)
                .unwrap_or_default()
                .to_owned();
            let mut prefix = heading;
            prefix.push_str(&document_prefix);
            doc.as_table_mut().decor_mut().set_prefix(prefix);
        }
    }
    write_document(path, &doc, &contents)?;
    Ok(true)
}

fn unuse_tool(tool: &str, global: bool) -> Result<String> {
    let tool = tools::tool_name(tool).ok_or_else(unuse_usage)?;
    if global {
        #[cfg(windows)]
        {
            install_root()?;
            let removed = user_env::unset(&tool, None)?;
            return Ok(if removed {
                if chinese() {
                    format!(
                        "已撤销当前 Windows 用户对 {tool} 的全局选择。请重新打开终端以加载更新后的环境。"
                    )
                } else {
                    format!(
                        "Stopped using {tool} for the current Windows user. Reopen your terminal to load the updated environment."
                    )
                }
            } else if chinese() {
                format!("当前用户未全局选择 {tool}。")
            } else {
                format!("{tool} is not selected for the current Windows user.")
            });
        }
        #[cfg(not(windows))]
        return Err(choose(
            "Global tool selection is only available on Windows",
            "全局工具版本选择仅支持 Windows。",
        )
        .into());
    }
    let removed = remove_project_tool(&env::current_dir()?.join("cart.toml"), &tool)?;
    Ok(if removed {
        if chinese() {
            format!("已停止在当前项目使用 {tool}。")
        } else {
            format!("Stopped using {tool} in this project")
        }
    } else if chinese() {
        format!("当前目录未选择 {tool}。")
    } else {
        format!("{tool} is not selected in this directory")
    })
}

fn unuse_usage() -> &'static str {
    choose(
        "Usage: cart unuse [-g] <tool>",
        "用法：cart unuse [-g] 工具",
    )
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
        Some(inventory_data(&discover(&install_root()?)?))
    };
    let executable = env::current_exe()?;
    // The daemon loader is saved on disk and checked byte-for-byte by Settings.
    // Keep its contents independent of the language selected when it was generated.
    let use_chinese = !use_daemon && chinese();
    let mut payload = json!({
        "exe": executable, "installed": installed, "daemon": use_daemon,
        "chinese": use_chinese, "messages": shell_messages(use_chinese),
    });
    if use_daemon {
        payload["zhMessages"] = shell_messages(true);
    }
    // Embed data as hex so project paths cannot become PowerShell syntax.
    let payload = json_hex(&payload)?;
    let host_error = if use_daemon {
        "Cart requires PowerShell 7.2 or later. Cart 自动切换需要 PowerShell 7.2 或更新版本。"
    } else {
        choose(
            "cart requires PowerShell 7.2 or later",
            "Cart 自动切换需要 PowerShell 7.2 或更新版本。",
        )
    };
    let host_error_bytes = host_error
        .as_bytes()
        .iter()
        .map(u8::to_string)
        .collect::<Vec<_>>()
        .join(",");
    print!(
        "{}",
        include_str!("init.ps1")
            .replace("CART_INIT_COMPLETION", include_str!("completion.ps1"))
            .replace("CART_INIT_PAYLOAD", &payload)
            .replace("CART_INIT_HOST_ERROR", &host_error_bytes)
    );
    Ok(())
}

fn shell_messages(chinese: bool) -> Value {
    let choose = |en: &'static str, zh: &'static str| if chinese { zh } else { en };
    json!({
        "noData": choose("cart returned no data (exit code {0})", "Cart 未返回数据，退出代码为 {0}。"),
        "pipeClosed": choose("cart daemon closed the pipe", "与 Cart 后台的连接已断开。"),
        "pipeOwner": choose("Cart daemon pipe is not owned by the current Windows account", "Cart 后台管道的所有者与当前 Windows 账户不一致。"),
        "startFailed": choose("Could not start cart daemon (WMI code {0})", "无法启动 Cart 后台进程（WMI 错误代码 {0}）。"),
        "root": choose("Set CART_INSTALL_ROOT to an absolute tool installation root", "请将 CART_INSTALL_ROOT 设置为工具目录的绝对路径。"),
        "unavailable": choose("cart daemon is unavailable; run cart refresh", "Cart 后台当前不可用。请运行 `cart refresh` 重试。"),
        "timeout": choose("daemon request timed out; run cart refresh", "等待 Cart 后台响应超时。请运行 `cart refresh` 重试。"),
        "largeRequest": choose("cart daemon request is too large", "Cart 后台的请求超出大小限制。"),
        "responseSize": choose("Invalid cart daemon response size", "Cart 后台的响应大小无效。"),
        "response": choose("Invalid cart daemon response", "Cart 后台的响应格式无效。"),
        "daemonError": choose("cart daemon: {0}", "Cart 后台：{0}"),
        "result": choose("Invalid cart daemon result", "Cart 后台的返回结果无效。"),
        "project": choose("Invalid cart daemon project result", "Cart 后台返回的项目配置格式无效。"),
        "inventory": choose("Invalid cart daemon inventory result", "Cart 后台返回的工具清单格式无效。"),
        "missingTool": choose("{0}@{1} is unavailable. Check cart list and run cart refresh.", "{0}@{1} 不可用。请用 cart list 检查已安装的版本，再运行 cart refresh。"),
        "invalidTool": choose("Invalid version configuration for {0}", "工具“{0}”的版本配置无效。"),
        "missingExe": choose("Executable is missing: {0}", "找不到可执行文件“{0}”。"),
        "filesystem": choose("Run cart use from a filesystem directory", "请先切换到文件系统中的目录，再运行 `cart use`。"),
        "installFilesystem": choose("Run cart install from a filesystem directory", "请先切换到文件系统中的目录，再运行 `cart install`。"),
        "installEnvironment": choose("Tool environment in this PowerShell session", "已应用到当前 PowerShell 会话的工具环境"),
        "reopen": choose("Open a new PowerShell session to activate the updated Cart.", "请打开新的 PowerShell 会话以激活更新后的 Cart。"),
        "operationFailed": choose("Could not apply the Cart tool environment (system error {0}).", "无法应用 Cart 的工具环境（系统错误代码 {0}）。"),
    })
}

fn help() -> &'static str {
    choose(
        r"Usage
  cart --help
  cart -h
  cart --version
  cart -V
  cart version
  cart update --check
  cart list [-g] [tool] [--details]
  cart list [tool] --plain
  cart list java[@major] --remote
  cart list <go|node|python|maven|gradle|pnpm|bun>[@series] --remote
  cart install
  cart install <tool>@<version> [--exact] [--reinstall]
  cart import <tool>@<full.version> <ZIP|pnpm EXE> [--sha256 <digest> | --sha512 <digest>] [--reinstall]
  cart uninstall <tool>@<version> [--yes]
  cart use [-g] <tool>@<version>
  cart use -g <tool>@<version> --allow-env-overwrite
  cart unuse [-g] <tool>
  cart doctor [<tool>@<version>]
  cart init pwsh [--daemon]
  cart refresh
  cart exec [<tool>@<version>] -- <program> [args...]
  cart open terminal

Examples
  cart list                               # Show selections and installed versions
  cart list java@21 --remote              # Show available Java 21 releases
  cart install                            # Install tools from local cart.toml
  cart install java@21                    # Install the latest Java 21 release
  cart uninstall java@17.0.12             # Remove an installed Java version
  cart use java@21                        # Select Java 21 for this project
  cart exec java@21 -- java --version     # Run once with installed Java 21",
        r"用法
  cart --help
  cart -h
  cart --version
  cart -V
  cart version
  cart update --check
  cart list [-g] [工具] [--details]
  cart list [工具] --plain
  cart list java[@主版本] --remote
  cart list <go|node|python|maven|gradle|pnpm|bun>[@系列] --remote
  cart install
  cart install 工具@版本 [--exact] [--reinstall]
  cart import 工具@完整版本 ZIP或pnpm EXE路径 [--sha256 摘要 | --sha512 摘要] [--reinstall]
  cart uninstall 工具@版本 [--yes]
  cart use [-g] 工具@版本
  cart use -g 工具@版本 --allow-env-overwrite
  cart unuse [-g] 工具
  cart doctor [工具@版本]
  cart init pwsh [--daemon]
  cart refresh
  cart exec [工具@版本] -- <程序> [参数...]
  cart open terminal

示例
  cart list                               # 查看当前位置的选择和已安装版本
  cart list java@21 --remote              # 查看可安装的 Java 21 版本
  cart install                            # 按当前目录的 cart.toml 安装工具
  cart install java@21                    # 安装最新的 Java 21 版本
  cart uninstall java@17.0.12             # 卸载本机已安装的 Java 版本
  cart use java@21                        # 为当前项目选择 Java 21
  cart exec java@21 -- java --version     # 用已安装的 Java 21 临时运行一次",
    )
}

fn run(args: &[String]) -> Result<()> {
    if matches!(
        args.first().map(String::as_str),
        Some("list" | "use" | "unuse" | "doctor" | "install" | "uninstall")
    ) && !args.iter().any(|v| v == "--plain" || v == "--remote")
        && let Ok(root) = install_root()
        && let Ok(set) = tools::load_rules(&root)
    {
        for (_, message) in set.errors {
            eprintln!("{message}");
        }
    }
    match args
        .iter()
        .map(String::as_str)
        .collect::<Vec<_>>()
        .as_slice()
    {
        [] | ["--help" | "-h"] => {
            println!("{}", help());
            Ok(())
        }
        ["--version" | "-V" | "version"] => {
            println!("cart {CART_VERSION}");
            Ok(())
        }
        #[cfg(windows)]
        ["update", "--check"] => updates::manual_cli(),
        #[cfg(not(windows))]
        ["update", "--check"] => Err(choose("Cart update checks require Windows", "Cart 更新检查需要 Windows").into()),
        #[cfg(windows)]
        ["list", target, "--remote"] => downloads::list(target),
        ["list", options @ ..] => list::run(options),
        #[cfg(windows)]
        ["install"] => downloads::install_project(),
        #[cfg(windows)]
        ["install", target, options @ ..] => downloads::install(target, options),
        #[cfg(windows)]
        ["uninstall", target] => uninstall::run(target, false),
        #[cfg(windows)]
        ["uninstall", target, "--yes"] | ["uninstall", "--yes", target] => {
            uninstall::run(target, true)
        }
        #[cfg(windows)]
        ["uninstall", ..] => Err(uninstall::usage().into()),
        ["use", "-g", request, "--allow-env-overwrite"]
        | ["use", "-g", "--allow-env-overwrite", request]
        | ["use", request, "-g", "--allow-env-overwrite"]
        | ["use", "--allow-env-overwrite", "-g", request]
        | ["use", "--allow-env-overwrite", request, "-g"]
        | ["use", request, "--allow-env-overwrite", "-g"] => {
            let (message, _) = use_tool(request, true, true)?;
            println!("{message}");
            Ok(())
        }
        ["use", request] | ["use", "-g", request] | ["use", request, "-g"] => {
            let (message, _) = use_tool(request, args.len() == 3, false)?;
            println!("{message}");
            Ok(())
        }
        ["--use-tool", request] => {
            let (message, installed) = use_tool(request, false, false)?;
            // Keep native stdout ASCII so PowerShell can recover UTF-8 paths on any code page.
            println!("{}", json_hex(&json!({"message": message, "installed": inventory_data(&installed)}))?);
            Ok(())
        }
        ["--unuse-tool", tool] => {
            let message = unuse_tool(tool, false)?;
            // Keep native stdout ASCII so PowerShell can recover UTF-8 paths on any code page.
            println!("{}", json_hex(&json!({"message": message}))?);
            Ok(())
        }
        ["unuse", tool] | ["unuse", "-g", tool] | ["unuse", tool, "-g"] => {
            let message = unuse_tool(tool, args.len() == 3)?;
            println!("{message}");
            Ok(())
        }
        ["doctor"] => doctor::run(None),
        ["doctor", target] => doctor::run(Some(target)),
        #[cfg(windows)]
        ["open", "terminal"] => project_terminal::open(&env::current_dir()?),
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
        #[cfg(windows)]
        ["refresh"] => shims::refresh(),
        #[cfg(windows)]
        ["--upgrade-shims"] => shims::maintain(false),
        #[cfg(windows)]
        ["--remove-shims"] => shims::maintain(true),
        #[cfg(not(windows))]
        ["refresh"] => Err(choose("Activate cart in PowerShell before running cart refresh", "请先在 PowerShell 中激活 Cart，再运行 `cart refresh`。").into()),
        ["--inventory"] => print_json(inventory_data(&discover(&install_root()?)?)),
        #[cfg(windows)]
        ["--complete-catalog", tool] => {
            let catalog = downloads::gui_catalog::cached_official_releases(&install_root()?, tool);
            let versions: Vec<_> = catalog
                .packages
                .iter()
                .map(|package| package.version())
                .collect();
            print_json(json!({"versions": versions}))
        }
        ["--read-project", file] => print_json(json!({"tools": read_project(Path::new(file))?})),
        _ => Err(choose(
            "Invalid command or arguments. Run `cart --help` for usage.",
            "命令或参数无效。请运行 `cart --help` 查看用法。",
        )
        .into()),
    }
}

pub fn cli_main() -> ExitCode {
    let args: Vec<_> = env::args_os().skip(1).collect();
    #[cfg(windows)]
    if let [command] = args.as_slice()
        && command == "--gui-install-worker-v1"
    {
        return downloads::gui_task::worker_main();
    }
    #[cfg(windows)]
    if let Some(result) = tool_exec::dispatch(&args) {
        match result {
            Ok(code) => std::process::exit(code),
            Err(error) => {
                eprintln!("cart: {}", display_error(error.as_ref()));
                return ExitCode::FAILURE;
            }
        }
    }
    #[cfg(windows)]
    if let [command] = args.as_slice()
        && command == updates::WORKER
    {
        updates::worker();
        return ExitCode::SUCCESS;
    }
    #[cfg(windows)]
    let (allow_notice, args) = match args.as_slice() {
        [flag, args @ ..] if flag == updates::SUPPRESS => (false, args),
        _ => (true, args.as_slice()),
    };
    #[cfg(windows)]
    if let [command, rest @ ..] = args
        && command == "import"
    {
        return match downloads::import(rest) {
            Ok(()) => {
                if allow_notice {
                    updates::automatic_cli(args);
                }
                ExitCode::SUCCESS
            }
            Err(error) => {
                eprintln!("cart: {}", display_error(error.as_ref()));
                ExitCode::FAILURE
            }
        };
    }
    let command: Vec<_> = args
        .iter()
        .map(|arg| arg.to_string_lossy().into_owned())
        .collect();
    match run(&command) {
        Ok(()) => {
            #[cfg(windows)]
            if allow_notice {
                updates::automatic_cli(args);
            }
            ExitCode::SUCCESS
        }
        Err(error) => {
            if matches!(
                command.first().map(String::as_str),
                Some("--inventory" | "--complete-catalog" | "--read-project")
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
    fn updates_java_preserving_comments_and_other_tools() {
        let directory = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
            .join("target")
            .join(format!("test-project-{}", std::process::id()));
        fs::create_dir_all(&directory).unwrap();
        let path = directory.join("cart.toml");
        fs::write(&path, "# Project tools\n[tools]\njava = { distribution = \"openjdk\", version = \"21.0.1\" } # pinned\nnode = { version = \"22\" }\n").unwrap();
        update_project(&path, "java", "21.0.2").unwrap();
        let text = fs::read_to_string(&path).unwrap();
        assert!(
            text.contains("# Project tools")
                && text.contains("# pinned")
                && text.contains("node = { version = \"22\" }")
        );
        assert_eq!(
            project_versions(&text.parse().unwrap()).unwrap()["java"].as_deref(),
            Some("21.0.2")
        );
    }

    #[test]
    fn removes_project_tool_preserving_other_tools_comments_and_crlf() {
        let directory = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
            .join("target")
            .join(format!("test-unuse-{}", std::process::id()));
        fs::create_dir_all(&directory).unwrap();
        let path = directory.join("cart.toml");
        fs::write(
            &path,
            "# Project tools\r\n[tools]\r\nJava = { distribution = \"openjdk\", version = \"21.0.1\" }\r\nnode = { version = \"22\" }\r\n",
        )
        .unwrap();
        assert!(remove_project_tool(&path, "java").unwrap());
        let text = fs::read_to_string(&path).unwrap();
        assert!(
            text.contains("# Project tools\r\n")
                && text.contains("node = { version = \"22\" }")
                && !text.to_lowercase().contains("java")
        );
        // Removing the last tool also removes the empty [tools] table but
        // keeps the comment above it.
        assert!(remove_project_tool(&path, "node").unwrap());
        let text = fs::read_to_string(&path).unwrap();
        assert!(
            text.contains("# Project tools\r\n")
                && !text.contains("[tools]")
                && !text.contains("node")
        );
        // A tool that is not selected and a missing file are both no-ops.
        assert!(!remove_project_tool(&path, "go").unwrap());
        assert!(!remove_project_tool(&directory.join("missing.toml"), "java").unwrap());
    }
}
