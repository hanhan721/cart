use crate::{Result, choose, setup_shell, tool_exec};
use std::cmp::Ordering;
use std::env;
use std::ffi::{OsStr, OsString};
use std::fs;
use std::io;
use std::os::windows::ffi::OsStrExt;
use std::os::windows::process::CommandExt;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::ptr::null;
use windows_sys::Win32::Foundation::CloseHandle;
use windows_sys::Win32::Globalization::{CSTR_EQUAL, CSTR_LESS_THAN, CompareStringOrdinal};
use windows_sys::Win32::System::Threading::{
    CREATE_NEW_CONSOLE, CREATE_NO_WINDOW, CREATE_UNICODE_ENVIRONMENT, CreateProcessW,
    PROCESS_INFORMATION, STARTUPINFOW,
};

// Keep the project's environment as the baseline for this terminal session.
const PWSH_ARGS: [&str; 2] = ["-NoLogo", "-NoProfile"];

/// Open an independent terminal session in `directory` with its configured tools.
pub fn open(directory: &Path) -> Result<()> {
    open_with(directory, None)
}

pub(crate) fn executable() -> Option<PathBuf> {
    windows_terminal(env::var_os("PATH").as_deref())
        .or_else(|| setup_shell::candidates().into_iter().next())
}

pub(crate) fn open_with(directory: &Path, manual: Option<&Path>) -> Result<()> {
    let directory = std::path::absolute(directory)?;
    if !fs::metadata(&directory)?.is_dir() {
        return Err(choose("Select a project directory.", "请选择项目目录。").into());
    }

    let inherited_path = env::var_os("PATH");
    let environment = tool_exec::with_project_installations(&directory, |active| {
        Ok(tool_exec::environment(active, inherited_path.as_deref())?
            .into_values()
            .collect::<Vec<_>>())
    })?;
    if let Some(exe) = manual {
        if exe
            .file_name()
            .is_some_and(|n| n.eq_ignore_ascii_case("wt.exe"))
        {
            terminal_command(exe, None, &directory, &environment)
                .spawn()
                .map_err(|error| tool_exec::launch_error(exe.as_os_str(), &error))?;
        } else {
            open_console(exe, &directory, &environment)
                .map_err(|error| tool_exec::launch_error(exe.as_os_str(), &error))?;
        }
        return Ok(());
    }
    let pwsh = setup_shell::candidates()
        .into_iter()
        .filter_map(setup_shell::probe)
        .find(setup_shell::PowerShell::supported)
        .map(|shell| shell.executable);

    if let Some(wt) = windows_terminal(inherited_path.as_deref())
        // Terminal expands %variables% in the command line before starting PowerShell.
        && pwsh.as_deref().is_none_or(wt_supports_executable)
    {
        match terminal_command(&wt, pwsh.as_deref(), &directory, &environment).spawn() {
            Ok(_) => return Ok(()),
            Err(error) if error.kind() == io::ErrorKind::NotFound => {}
            Err(error) => return Err(tool_exec::launch_error(wt.as_os_str(), &error).into()),
        }
    }

    let pwsh = pwsh.ok_or(choose(
        "Windows Terminal and PowerShell 7.2 or later were not found. Install one to open a project terminal.",
        "未找到 Windows Terminal 或 PowerShell 7.2 及更新版本。请安装其中之一以打开项目终端。",
    ))?;
    open_console(&pwsh, &directory, &environment)
        .map_err(|error| tool_exec::launch_error(pwsh.as_os_str(), &error).into())
}

fn windows_terminal(path: Option<&OsStr>) -> Option<PathBuf> {
    path.into_iter()
        .flat_map(env::split_paths)
        .chain(
            env::var_os("LOCALAPPDATA")
                .map(|local| PathBuf::from(local).join("Microsoft/WindowsApps")),
        )
        .filter(|entry| entry.is_absolute())
        .map(|entry| entry.join("wt.exe"))
        .find(|path| path.is_file())
}

fn wt_supports_executable(executable: &Path) -> bool {
    executable.to_str().is_some_and(|path| !path.contains('%'))
}

fn terminal_command(
    wt: &Path,
    pwsh: Option<&Path>,
    directory: &Path,
    environment: &[(String, OsString)],
) -> Command {
    // Terminal forwards the invoking process's CWD and environment to an existing window.
    // Using a relative -d avoids passing project directory data through its command parser.
    let mut command = Command::new(wt);
    command
        .args(["-w", "0", "new-tab", "-d", ".", "--inheritEnvironment"])
        .current_dir(directory)
        .envs(environment.iter().map(|(name, value)| (name, value)))
        .creation_flags(CREATE_NO_WINDOW)
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null());
    if let Some(pwsh) = pwsh {
        // Terminal interprets semicolons inside arguments as action separators unless escaped.
        let executable = pwsh.to_str().expect("checked executable path for Terminal");
        command.arg(executable.replace(';', "\\;")).args(PWSH_ARGS);
    }
    command
}

fn open_console(
    executable: &Path,
    directory: &Path,
    environment: &[(String, OsString)],
) -> io::Result<()> {
    let program = wide_z(executable.as_os_str());
    let directory = wide_z(directory.as_os_str());
    let mut command = OsString::from("\"");
    command.push(executable);
    command.push("\"");
    if executable
        .file_name()
        .is_some_and(|n| n.eq_ignore_ascii_case("pwsh.exe"))
    {
        for arg in PWSH_ARGS {
            command.push(" ");
            command.push(arg);
        }
    }
    let mut command = wide_z(&command);
    let environment = environment_block(env::vars_os(), environment);
    let startup = STARTUPINFOW {
        cb: size_of::<STARTUPINFOW>() as u32,
        ..unsafe { std::mem::zeroed() }
    };
    let mut process: PROCESS_INFORMATION = unsafe { std::mem::zeroed() };
    // Leave STARTF_USESTDHANDLES unset so the shell gets the new console's standard handles.
    unsafe {
        if CreateProcessW(
            program.as_ptr(),
            command.as_mut_ptr(),
            null(),
            null(),
            0,
            CREATE_NEW_CONSOLE | CREATE_UNICODE_ENVIRONMENT,
            environment.as_ptr().cast(),
            directory.as_ptr(),
            &startup,
            &mut process,
        ) == 0
        {
            return Err(io::Error::last_os_error());
        }
        CloseHandle(process.hThread);
        CloseHandle(process.hProcess);
    }
    Ok(())
}

fn wide_z(value: &OsStr) -> Vec<u16> {
    value.encode_wide().chain([0]).collect()
}

fn environment_block(
    inherited: impl IntoIterator<Item = (OsString, OsString)>,
    environment: &[(String, OsString)],
) -> Vec<u16> {
    let mut variables = Vec::new();
    // Sort case-insensitively as required for an explicit Windows environment block.
    // Add the project overrides first so deduplication keeps them over inherited values.
    for (name, value) in environment
        .iter()
        .map(|(name, value)| (OsString::from(name), value.clone()))
        .chain(inherited)
    {
        variables.push((name.encode_wide().collect::<Vec<_>>(), value));
    }
    variables.sort_by(|(left, _), (right, _)| compare_names(left, right));
    variables.dedup_by(|(left, _), (right, _)| compare_names(left, right) == Ordering::Equal);
    let mut block = Vec::new();
    for (name, value) in variables {
        block.extend(name);
        block.push(b'=' as u16);
        block.extend(wide_z(&value));
    }
    if block.is_empty() {
        block.push(0);
    }
    block.push(0);
    block
}

fn compare_names(left: &[u16], right: &[u16]) -> Ordering {
    match unsafe {
        CompareStringOrdinal(
            left.as_ptr(),
            left.len() as i32,
            right.as_ptr(),
            right.len() as i32,
            1,
        )
    } {
        CSTR_EQUAL => Ordering::Equal,
        CSTR_LESS_THAN => Ordering::Less,
        _ => Ordering::Greater,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn terminal_default_profile_inherits_environment_and_starting_directory() {
        let directory = Path::new(r"D:\项目; new-tab & %TEMP% [test]");
        let variables = [("JAVA_HOME".into(), OsString::from(r"D:\Java 21"))];
        let command = terminal_command(Path::new("wt.exe"), None, directory, &variables);

        assert_eq!(command.get_current_dir(), Some(directory));
        assert_eq!(
            command.get_args().collect::<Vec<_>>(),
            ["-w", "0", "new-tab", "-d", ".", "--inheritEnvironment"]
        );
        assert_eq!(
            command.get_envs().collect::<Vec<_>>(),
            [(OsStr::new("JAVA_HOME"), Some(OsStr::new(r"D:\Java 21")))]
        );
    }

    #[test]
    fn direct_console_environment_overrides_existing_names_case_insensitively() {
        let pair = |name: &str, value: &str| (OsString::from(name), OsString::from(value));
        let inherited = [
            pair("Path", "original"),
            pair("LANG", "中文"),
            pair("java_home", "old"),
        ];
        let variables = [
            ("PATH".into(), OsString::from(r"D:\Java 21\bin;original")),
            ("JAVA_HOME".into(), OsString::from(r"D:\Java 21")),
        ];

        assert_eq!(
            String::from_utf16(&environment_block(inherited, &variables)).unwrap(),
            "JAVA_HOME=D:\\Java 21\0LANG=中文\0PATH=D:\\Java 21\\bin;original\0\0"
        );
    }
}
