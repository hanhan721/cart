use crate::messages::{chinese, choose, io_error};
use crate::{
    Inventory, Result, discover, display_error, install_root, read_error, read_project, select,
    version_usage,
};
use std::env;
use std::ffi::{OsStr, OsString};
use std::io;
use std::path::{Path, PathBuf};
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
        "Usage: cart exec [java@<major>] -- <program> [args...]",
        "用法：cart exec [java@主版本号] -- <程序> [参数...]",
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

    let jdk = match request {
        Some(request) => {
            let request = request.to_str().ok_or_else(version_usage)?;
            let installed = installed_jdks()?;
            let version = select(&installed, request).map_err(|error| {
                if chinese() {
                    error
                } else {
                    format!("{error}. Run `cart list` to see installed versions").into()
                }
            })?;
            Some(installed[&version].clone())
        }
        None => project_jdk(&env::current_dir()?)?,
    };
    run_child(program, program_args, jdk.as_deref())
}

fn shim(args: &[OsString]) -> Result<i32> {
    let jdk = project_jdk(&env::current_dir()?)?.ok_or_else(|| choose(concat!(
        "No Java version is configured for this directory.\n",
        "Run `cart list` to see installed versions, then select one, for example `cart use java@25`.\n",
        "For a one-time run, for example: `cart exec java@25 -- java --version`."
    ), concat!(
        "当前目录及其父目录均未配置 Java 版本。\n",
        "运行 `cart list` 查看已安装的版本，再用 `cart use java@25` 为当前目录选择 Java 25。\n",
        "如需临时运行一次，可用 `cart exec java@25 -- java --version`。"
    )))?;
    run_child(OsStr::new("java.exe"), args, Some(&jdk))
}

fn project_jdk(directory: &Path) -> Result<Option<PathBuf>> {
    for directory in directory.ancestors() {
        let file = directory.join("cart.toml");
        let version = match read_project(&file) {
            Ok(Some(version)) => version,
            Ok(None) => continue,
            Err(error)
                if error
                    .downcast_ref::<io::Error>()
                    .is_some_and(|error| error.kind() == io::ErrorKind::NotFound) =>
            {
                continue;
            }
            Err(error) if chinese() => {
                return Err(match error.downcast::<io::Error>() {
                    Ok(error) => read_error(&file, *error).into(),
                    Err(error) => error,
                });
            }
            Err(error) => return Err(format!("{}: {error}", file.display()).into()),
        };
        return installed_jdks()?.remove(&version).map(Some).ok_or_else(|| {
            if chinese() { format!(
                "“{}”指定的 OpenJDK {version} 未安装。请将该版本放入 CART_INSTALL_ROOT 下的 java 目录，或用 `cart use java@主版本号` 选择已安装的版本。", file.display()
            ) } else { format!(
                "OpenJDK {version} configured in {} is not installed. Install it under CART_INSTALL_ROOT or run `cart list` and select an installed version with `cart use java@<major>`",
                file.display()
            ) }
            .into()
        });
    }
    Ok(None)
}

fn installed_jdks() -> Result<Inventory> {
    let root = install_root()?;
    discover(&root).map_err(|error| {
        if chinese() {
            display_error(error.as_ref()).into()
        } else {
            format!("{}: {error}", root.join("java").display()).into()
        }
    })
}

fn run_child(program: &OsStr, args: &[OsString], jdk: Option<&Path>) -> Result<i32> {
    let selected_java = jdk
        .filter(|_| {
            program.eq_ignore_ascii_case("java") || program.eq_ignore_ascii_case("java.exe")
        })
        .map(|home| home.join("bin/java.exe"));
    let program = selected_java.as_deref().map_or(program, Path::as_os_str);
    let mut command = Command::new(program);
    command.args(args);
    if let Some(home) = jdk {
        let inherited_path = env::var_os("PATH");
        let entries = std::iter::once(home.join("bin"))
            .chain(inherited_path.iter().flat_map(env::split_paths));
        command.env("JAVA_HOME", home).env("JDK_HOME", home).env(
            "PATH",
            env::join_paths(entries).map_err(|error| {
                if chinese() {
                    "无法构造子进程的 PATH。请检查 JDK 路径和当前 PATH。".to_owned()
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
