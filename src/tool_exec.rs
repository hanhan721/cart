use crate::messages::{chinese, choose, io_error};
use crate::tools::{self, Installation};
use crate::{Result, discover, install_root, project_selection, project_version, shims, user_env};
use std::collections::BTreeMap;
use std::env;
use std::ffi::{OsStr, OsString};
use std::path::Path;
use std::process::Command;

const SHIM_CHAIN: &str = "CART_SHIM_CHAIN";

pub fn dispatch(args: &[OsString]) -> Option<Result<i32>> {
    let executable = match env::current_exe() {
        Ok(path) => path,
        Err(error) => return Some(Err(error.into())),
    };
    match shims::tool_for(&executable) {
        Ok(Some(tool)) => return Some(shim(&tool, &executable, args)),
        Ok(None) => {}
        Err(error) => return Some(Err(error)),
    }
    match args {
        [command, rest @ ..] if command == "exec" => Some(exec(rest)),
        _ => None,
    }
}

fn exec(args: &[OsString]) -> Result<i32> {
    let usage = choose(
        "Usage: cart exec [<tool>@<version>] -- <program> [args...]",
        "用法：cart exec [工具@版本] -- <程序> [参数...]",
    );
    let (request, program, program_args) = match args {
        [separator, program, rest @ ..] if separator == "--" => (None, program, rest),
        [request, separator, program, rest @ ..] if separator == "--" => {
            (Some(request), program, rest)
        }
        _ => return Err(usage.into()),
    };
    if program.is_empty() {
        return Err(usage.into());
    }

    if let Some(request) = request {
        let (tool, version) = tools::request(request.to_str().ok_or_else(tools::version_usage)?)?;
        let installed = discover(&install_root()?)?;
        let (_, installation) = tools::select(&installed, &tool, version)?;
        installation.check_exe()?;
        return run_child(program, program_args, &[installation], None);
    }
    with_project_installations(&env::current_dir()?, |active| {
        run_child(program, program_args, active, None)
    })
}

pub(crate) fn with_project_installations<T>(
    directory: &Path,
    use_installations: impl FnOnce(&[&Installation]) -> Result<T>,
) -> Result<T> {
    let project = project_selection(directory, None)?;
    if project.is_empty() {
        return use_installations(&[]);
    }
    let installed = discover(&install_root()?)?;
    let mut active = Vec::new();
    for (tool, (version, file)) in &project {
        let version = project_version(tool, version.as_deref(), file)?;
        active.push(configured_installation(&installed, tool, version, file)?);
    }
    use_installations(&active)
}

fn shim(tool: &str, executable: &Path, args: &[OsString]) -> Result<i32> {
    if !shims::is_setup_shim(tool)
        && !tools::rules(&install_root()?)?
            .get(tool)
            .is_some_and(|rule| {
                rule.shim
                    && rule
                        .exe
                        .file_name()
                        .unwrap()
                        .eq_ignore_ascii_case(executable.file_name().unwrap())
            })
    {
        return Err(choose(
            "Stale Cart launcher. Run cart refresh.",
            "启动器已失效，请运行 cart refresh。",
        )
        .into());
    }
    let chain = env::var(SHIM_CHAIN).unwrap_or_default();
    if chain.split(',').any(|entry| entry == tool) {
        return Err(if chinese() {
            format!("工具“{tool}”再次调用了 Cart 启动器。请检查工具安装路径。")
        } else {
            format!("Tool {tool} called its Cart shim again. Check the tool installation path.")
        }
        .into());
    }
    let project = project_selection(&env::current_dir()?, Some(tool))?;
    let installed;
    let global;
    let installation = if let Some((version, file)) = project.get(tool) {
        let version = project_version(tool, version.as_deref(), file)?;
        installed = tools::discover_tool(&install_root()?, tool)?;
        configured_installation(&installed, tool, version, file)?
    } else {
        global = user_env::global_installation(tool)?.ok_or_else(|| selection_hint(tool, executable))?;
        &global
    };
    let chain = if chain.is_empty() {
        tool.to_owned()
    } else {
        format!("{chain},{tool}")
    };
    run_child(
        installation.exe.as_os_str(),
        args,
        &[installation],
        Some(&chain),
    )
}

fn selection_hint(tool: &str, executable: &Path) -> String {
    if tool == "java" {
        return choose(concat!(
        "No Java version is configured for this directory.\n",
        "Run `cart list` to see installed versions, then select one, for example `cart use java@25`.\n",
        "For a one-time run, for example: `cart exec java@25 -- java --version`."
    ), concat!(
        "当前目录及其父目录均未配置 Java 版本。\n",
        "运行 `cart list` 查看已安装的版本，再用 `cart use java@25` 为当前目录选择 Java 25。\n",
        "如需临时运行一次，可用 `cart exec java@25 -- java --version`。"
        )).to_owned();
    }
    let installed = install_root()
        .and_then(|root| tools::discover_tool(&root, tool))
        .ok();
    let latest = installed
        .as_ref()
        .and_then(|inventory| inventory.get(tool))
        .into_iter()
        .flatten()
        .filter(|(_, entry)| entry.exe.is_file())
        .max_by_key(|(version, _)| tools::version_parts(version));
    let (version, program, version_args) = match latest {
        Some((version, entry)) => (
            version.as_str(),
            entry.exe.as_path(),
            entry.version_args.clone(),
        ),
        None => (
            choose("<version>", "<版本>"),
            executable,
            vec![if tool == "go" { "version" } else { "--version" }.into()],
        ),
    };
    let program = program.file_stem().unwrap().to_string_lossy();
    let command = std::iter::once(program.as_ref())
        .chain(version_args.iter().map(String::as_str))
        .map(hint_argument)
        .collect::<Vec<_>>()
        .join(" ");
    let display = match tool {
        "go" => "Go",
        "node" => "Node.js",
        "python" => "Python",
        _ => tool,
    };
    if chinese() {
        format!(
            "当前目录及其父目录均未配置 {display} 版本。\n\
             运行 `cart list {tool}` 查看已安装的版本，再用 `cart use {tool}@{version}` 为当前目录选择版本。\n\
             如需临时运行一次，可用 `cart exec {tool}@{version} -- {command}`。"
        )
    } else {
        format!(
            "No {display} version is configured for this directory or its parents.\n\
             Run `cart list {tool}` to see installed versions, then select one with `cart use {tool}@{version}`.\n\
             For a one-time run, use `cart exec {tool}@{version} -- {command}`."
        )
    }
}

fn hint_argument(arg: &str) -> String {
    if !arg.is_empty()
        && arg
            .chars()
            .all(|c| c.is_alphanumeric() || "._+-\\/=:".contains(c))
    {
        arg.to_owned()
    } else {
        format!("{arg:?}")
    }
}

pub(crate) fn configured_installation<'a>(
    installed: &'a tools::Inventory,
    tool: &str,
    version: &str,
    file: &Path,
) -> Result<&'a Installation> {
    let installation = tools::exact(installed, tool, version)
        .map_err(|error| format!("{}: {error}", file.display()))?;
    installation.check_exe()?;
    Ok(installation)
}

fn run_child(
    program: &OsStr,
    args: &[OsString],
    active: &[&Installation],
    shim_chain: Option<&str>,
) -> Result<i32> {
    let program = active
        .iter()
        .find(|install| {
            [install.exe.file_name(), install.exe.file_stem()]
                .into_iter()
                .flatten()
                .any(|name| program.eq_ignore_ascii_case(name))
        })
        .map_or(program, |install| install.exe.as_os_str());
    let mut command = Command::new(program);
    command.args(args);
    let inherited_path = env::var_os("PATH");
    command.envs(environment(active, inherited_path.as_deref())?.into_values());
    if let Some(chain) = shim_chain {
        command.env(SHIM_CHAIN, chain);
    }
    let status = command.status().map_err(|error| launch_error(program, &error))?;
    Ok(status.code().unwrap_or(1))
}

pub(crate) fn environment(
    active: &[&Installation],
    inherited_path: Option<&OsStr>,
) -> Result<BTreeMap<String, (String, OsString)>> {
    let mut variables = BTreeMap::new();
    if active.is_empty() {
        return Ok(variables);
    }
    let mut paths: Vec<&Path> = Vec::new();
    for install in active {
        let bin = install.exe.parent().expect("absolute executable path has a parent");
        if !paths
            .iter()
            .any(|path| path.as_os_str().eq_ignore_ascii_case(bin.as_os_str()))
        {
            paths.push(bin);
        }
        for name in &install.home_env {
            variables.entry(name.to_uppercase()).or_insert_with(|| {
                (name.clone(), install.home.as_os_str().to_owned())
            });
        }
    }
    let entries = paths
        .into_iter()
        .map(Path::to_path_buf)
        .chain(inherited_path.into_iter().flat_map(env::split_paths));
    let path = env::join_paths(entries).map_err(|error| {
        if chinese() {
            "无法构造子进程的 PATH。请检查工具路径和当前 PATH。".to_owned()
        } else {
            error.to_string()
        }
    })?;
    variables.insert("PATH".into(), ("PATH".into(), path));
    Ok(variables)
}

pub(crate) fn launch_error(program: &OsStr, error: &std::io::Error) -> String {
    let program = Path::new(program).display();
    if chinese() {
        format!("无法启动“{program}”。{}。", io_error(error))
    } else {
        format!("Could not start {program}: {error}")
    }
}
