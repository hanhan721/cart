use std::env;
use std::ffi::OsString;
use std::fs;
use std::io::{self, IsTerminal, Write};
use std::path::{Path, PathBuf};
use std::process::ExitCode;

#[path = "../src/messages.rs"]
mod messages;
#[path = "../src/setup_shell.rs"]
#[allow(dead_code)] // This build uses the installation side of the shared shell integration.
mod setup_shell;
use messages::{choose, io_error};
use setup_shell::{update_profile, write_daemon_loader, write_replace};

fn write_probe(path: &Path) -> io::Result<()> {
    let (supported, legacy) = setup_shell::installed_shells();
    let desktop = env::var_os("SystemRoot").and_then(|root| {
        setup_shell::probe(
            PathBuf::from(root).join("System32/WindowsPowerShell/v1.0/powershell.exe"),
        )
    });
    let mut ini = String::new();
    for (section, shell) in [
        ("PowerShell", supported.as_ref().or(legacy.as_ref())),
        ("LegacyPowerShell", legacy.as_ref()),
        ("WindowsPowerShell", desktop.as_ref()),
    ] {
        if let Some(shell) = shell {
            ini.push_str(&format!(
                "[{section}]\r\nExecutable={}\r\nVersion={}\r\nSupported={}\r\nLanguage={}\r\nPolicy={}\r\nProfile={}\r\n",
                shell.executable.display(), shell.version, u8::from(shell.supported()),
                shell.language, shell.policy, shell.profile,
            ));
        }
    }
    fs::write(
        path,
        [0xfeff]
            .into_iter()
            .chain(ini.encode_utf16())
            .flat_map(u16::to_le_bytes)
            .collect::<Vec<_>>(),
    )
}

fn run(args: &[OsString]) -> io::Result<()> {
    match args {
        [action] if action == "startup-notice" => {
            if io::stdin().is_terminal() && io::stdout().is_terminal() {
                writeln!(
                    io::stdout(),
                    "{}",
                    choose(
                        "Cart works in this shell. PowerShell 7.2 or later supports automatic project version switching and optional background acceleration.",
                        "当前终端可以使用 Cart。使用 PowerShell 7.2 或更高版本，可在切换目录时自动应用项目工具版本，并开启后台加速。",
                    )
                )?;
            }
            Ok(())
        }
        [action, path] if action == "probe" => write_probe(Path::new(path)),
        [action, path, locale] if action == "probe" => {
            messages::set_locale(&locale.to_string_lossy());
            write_probe(Path::new(path))
        }
        [action, path, locale] if action == "set-language" => {
            let locale = locale.to_string_lossy();
            messages::set_locale(&locale);
            write_replace(Path::new(path), locale.as_bytes())
        }
        [action, exe, path] if action == "daemon-loader" => {
            write_daemon_loader(Path::new(exe), Path::new(path))
        }
        [action, path, command, previous] if action == "profile-replace" => update_profile(
            Path::new(path),
            &command.to_string_lossy(),
            true,
            false,
            Some(&previous.to_string_lossy()),
        ),
        [action, path, command]
            if action == "profile-add"
                || action == "profile-remove"
                || action == "profile-remove-created" =>
        {
            update_profile(
                Path::new(path),
                &command.to_string_lossy(),
                action == "profile-add",
                action == "profile-remove-created",
                None,
            )
        }
        _ => Err(io::Error::new(
            io::ErrorKind::InvalidInput,
            choose("Unknown setup helper command", "无法识别此安装辅助命令。"),
        )),
    }
}

fn main() -> ExitCode {
    match run(&env::args_os().skip(1).collect::<Vec<_>>()) {
        Ok(()) => ExitCode::SUCCESS,
        Err(error) => {
            eprintln!("{}", io_error(&error));
            ExitCode::FAILURE
        }
    }
}
