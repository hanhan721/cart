use crate::messages::{chinese, choose, io_error};
use crate::tools::{self, Installation};
use crate::{Result, discover, install_root, project_selection, project_version};
use std::collections::BTreeMap;
use std::env;
use std::ffi::{OsStr, OsString};
use std::path::Path;
use std::process::Command;

pub fn dispatch(args: &[OsString]) -> Option<Result<i32>> {
    let executable = match env::current_exe() {
        Ok(path) => path,
        Err(error) => return Some(Err(error.into())),
    };
    if executable
        .file_name()
        .is_some_and(|name| name.eq_ignore_ascii_case("java.exe"))
    {
        return Some(shim(args));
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
        return run_child(program, program_args, &[installation]);
    }
    let project = project_selection(&env::current_dir()?, None)?;
    if project.is_empty() {
        return run_child(program, program_args, &[]);
    }
    let installed = discover(&install_root()?)?;
    let mut active = Vec::new();
    for (tool, (version, file)) in &project {
        let version = project_version(tool, version.as_deref(), file)?;
        active.push(configured_installation(&installed, tool, version, file)?);
    }
    run_child(program, program_args, &active)
}

fn shim(args: &[OsString]) -> Result<i32> {
    let project = project_selection(&env::current_dir()?, Some("java"))?;
    let (version, file) = project.get("java").ok_or_else(|| choose(concat!(
        "No Java version is configured for this directory.\n",
        "Run `cart list` to see installed versions, then select one, for example `cart use java@25`.\n",
        "For a one-time run, for example: `cart exec java@25 -- java --version`."
    ), concat!(
        "当前目录及其父目录均未配置 Java 版本。\n",
        "运行 `cart list` 查看已安装的版本，再用 `cart use java@25` 为当前目录选择 Java 25。\n",
        "如需临时运行一次，可用 `cart exec java@25 -- java --version`。"
    )))?;
    let version = project_version("java", version.as_deref(), file)?;
    let installed = discover(&install_root()?)?;
    let installation = configured_installation(&installed, "java", version, file)?;
    run_child(installation.exe.as_os_str(), args, &[installation])
}

fn configured_installation<'a>(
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

fn run_child(program: &OsStr, args: &[OsString], active: &[&Installation]) -> Result<i32> {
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
    if !active.is_empty() {
        let mut paths: Vec<&Path> = Vec::new();
        let mut variables = BTreeMap::new();
        for install in active {
            let bin = install
                .exe
                .parent()
                .expect("absolute executable path has a parent");
            if !paths
                .iter()
                .any(|path| path.as_os_str().eq_ignore_ascii_case(bin.as_os_str()))
            {
                paths.push(bin);
            }
            for name in &install.home_env {
                variables
                    .entry(name.to_uppercase())
                    .or_insert((&name[..], &install.home));
            }
        }
        let inherited_path = env::var_os("PATH");
        let entries = paths
            .into_iter()
            .map(Path::to_path_buf)
            .chain(inherited_path.iter().flat_map(env::split_paths));
        command.envs(variables.into_values()).env(
            "PATH",
            env::join_paths(entries).map_err(|error| {
                if chinese() {
                    "无法构造子进程的 PATH。请检查工具路径和当前 PATH。".to_owned()
                } else {
                    error.to_string()
                }
            })?,
        );
    }
    let status = command.status().map_err(|error| {
        let program = Path::new(program).display();
        if chinese() {
            format!("无法启动“{program}”。{}。", io_error(&error))
        } else {
            format!("Could not start {program}: {error}")
        }
    })?;
    Ok(status.code().unwrap_or(1))
}
