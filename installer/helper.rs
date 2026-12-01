use std::env;
use std::ffi::OsString;
use std::fs::{self, OpenOptions};
use std::io::{self, IsTerminal, Read, Write};
use std::os::windows::process::CommandExt;
use std::path::{Path, PathBuf};
use std::process::{Command, ExitCode, Stdio};
use std::thread;
use std::time::{Duration, Instant};

#[path = "../src/messages.rs"]
mod messages;
use messages::{choose, io_error};

const START: &str = "# >>> cart setup >>>";
const END: &str = "# <<< cart setup <<<";
const PROBE: &str = "$PSVersionTable.PSVersion.ToString(); \
    $mode = $ExecutionContext.SessionState.LanguageMode; $mode; \
    if ($mode -eq 'FullLanguage') { [Console]::OutputEncoding = [Text.UTF8Encoding]::new($false) }; \
    Get-ExecutionPolicy; $PROFILE.CurrentUserAllHosts";

struct PowerShell {
    executable: PathBuf,
    version: String,
    language: String,
    policy: String,
    profile: String,
}

impl PowerShell {
    fn supported(&self) -> bool {
        let mut version = self.version.split('.').map(str::parse::<u32>);
        matches!((version.next(), version.next()), (Some(Ok(major)), Some(Ok(minor))) if (major, minor) >= (7, 2))
    }
}

fn candidates() -> Vec<PathBuf> {
    let mut paths: Vec<_> = env::var_os("Path")
        .iter()
        .flat_map(env::split_paths)
        .map(|dir| dir.join("pwsh.exe"))
        .collect();
    paths.extend(
        ["ProgramW6432", "ProgramFiles"]
            .into_iter()
            .filter_map(env::var_os)
            .map(|dir| PathBuf::from(dir).join("PowerShell/7/pwsh.exe")),
    );
    if let Some(local) = env::var_os("LOCALAPPDATA") {
        paths.push(PathBuf::from(local).join("Microsoft/WindowsApps/pwsh.exe"));
    }
    let mut seen = Vec::new();
    paths.retain(|path| {
        let key = path.to_string_lossy().replace('/', "\\").to_lowercase();
        if !path.is_absolute() || seen.contains(&key) {
            return false;
        }
        seen.push(key);
        path.is_file()
    });
    paths
}

fn probe(executable: PathBuf) -> Option<PowerShell> {
    let mut process = Command::new(&executable)
        // PowerShell editions use different module paths when started from each other.
        .env_remove("PSModulePath")
        .args([
            "-NoLogo",
            "-NoProfile",
            "-NonInteractive",
            "-Command",
            PROBE,
        ])
        .current_dir(env::var_os("SystemRoot")?)
        .creation_flags(0x0800_0000) // CREATE_NO_WINDOW
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .spawn()
        .ok()?;
    let deadline = Instant::now() + Duration::from_secs(3);
    let status = loop {
        if let Ok(Some(status)) = process.try_wait() {
            break status;
        }
        if Instant::now() >= deadline {
            let _ = process.kill();
            let _ = process.wait();
            return None;
        }
        thread::sleep(Duration::from_millis(20));
    };
    if !status.success() {
        return None;
    }
    let mut output = String::new();
    process
        .stdout
        .take()?
        .take(32_768)
        .read_to_string(&mut output)
        .ok()?;
    let mut lines = output.trim_end().lines();
    let version = lines.next()?;
    let language = lines.next()?;
    let policy = lines.next()?;
    let profile = lines.next()?;
    if !Path::new(profile).is_absolute() || lines.next().is_some() {
        return None;
    }
    Some(PowerShell {
        executable,
        version: version.into(),
        language: language.into(),
        policy: policy.into(),
        profile: profile.into(),
    })
}

fn write_probe(path: &Path) -> io::Result<()> {
    let mut supported = None;
    let mut legacy = None;
    for shell in candidates().into_iter().filter_map(probe) {
        if shell.supported() {
            supported.get_or_insert(shell);
        } else {
            legacy.get_or_insert(shell);
        }
        if supported.is_some() && legacy.is_some() {
            break;
        }
    }
    let desktop = env::var_os("SystemRoot").and_then(|root| {
        probe(PathBuf::from(root).join("System32/WindowsPowerShell/v1.0/powershell.exe"))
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

#[derive(Clone, Copy)]
enum Encoding {
    Utf8,
    Utf8Bom,
    Utf16Le,
    Utf16Be,
}

impl Encoding {
    fn decode(bytes: &[u8]) -> io::Result<(Self, String)> {
        let (encoding, text) = match bytes {
            [0xff, 0xfe, rest @ ..] => (Self::Utf16Le, rest),
            [0xfe, 0xff, rest @ ..] => (Self::Utf16Be, rest),
            [0xef, 0xbb, 0xbf, rest @ ..] => (Self::Utf8Bom, rest),
            _ => (Self::Utf8, bytes),
        };
        let invalid = || {
            io::Error::new(
                io::ErrorKind::InvalidData,
                choose(
                    "Unknown profile encoding",
                    "无法识别 PowerShell 配置文件的编码。",
                ),
            )
        };
        let decoded = match encoding {
            Self::Utf8 | Self::Utf8Bom => {
                String::from_utf8(text.to_vec()).map_err(|_| invalid())?
            }
            _ if text.len() % 2 == 0 => {
                let units = text
                    .chunks_exact(2)
                    .map(|part| {
                        let pair = [part[0], part[1]];
                        match encoding {
                            Self::Utf16Le => u16::from_le_bytes(pair),
                            _ => u16::from_be_bytes(pair),
                        }
                    })
                    .collect::<Vec<_>>();
                String::from_utf16(&units).map_err(|_| invalid())?
            }
            _ => return Err(invalid()),
        };
        Ok((encoding, decoded))
    }

    fn encode(self, text: &str) -> Vec<u8> {
        match self {
            Self::Utf8 => text.as_bytes().to_vec(),
            Self::Utf8Bom => [0xef, 0xbb, 0xbf].into_iter().chain(text.bytes()).collect(),
            Self::Utf16Le => [0xfeff]
                .into_iter()
                .chain(text.encode_utf16())
                .flat_map(u16::to_le_bytes)
                .collect(),
            Self::Utf16Be => [0xfeff]
                .into_iter()
                .chain(text.encode_utf16())
                .flat_map(u16::to_be_bytes)
                .collect(),
        }
    }
}

fn update_profile(
    path: &Path,
    command: &str,
    install: bool,
    created: bool,
    previous: Option<&str>,
) -> io::Result<()> {
    let original = match fs::symlink_metadata(path) {
        Ok(metadata) if metadata.file_type().is_symlink() => {
            return Err(io::Error::other(choose(
                "The PowerShell profile is a symbolic link",
                "PowerShell 配置文件是符号链接。",
            )));
        }
        Ok(_) => Some(fs::read(path)?),
        Err(error) if error.kind() == io::ErrorKind::NotFound => None,
        Err(error) => return Err(error),
    };
    let (encoding, mut text) = Encoding::decode(original.as_deref().unwrap_or_default())?;
    if text
        .lines()
        .any(|line| line.starts_with("# SIG # Begin signature block"))
    {
        return Err(io::Error::other(choose(
            "The PowerShell profile is signed",
            "PowerShell 配置文件带有数字签名。",
        )));
    }
    // Include the separator in the managed block so removal restores the preceding text exactly.
    let block = |command: &str, newline| {
        format!("{newline}{START}{newline}{command}{newline}{END}{newline}")
    };
    let current = ["\r\n", "\n"]
        .into_iter()
        .map(|newline| block(command, newline))
        .find(|part| text.contains(part));
    if let Some(current) = current {
        if install {
            return Ok(());
        }
        text = text.replacen(&current, "", 1);
    } else {
        let previous_block = previous.and_then(|previous| {
            ["\r\n", "\n"].into_iter().find_map(|newline| {
                let old = block(previous, newline);
                text.contains(&old).then_some((old, newline))
            })
        });
        if let Some((old, newline)) = previous_block {
            text = text.replacen(&old, &block(command, newline), 1);
        } else if text.lines().any(|line| line == START || line == END) {
            return Err(io::Error::other(choose(
                "The existing cart profile block has been edited",
                "PowerShell 配置文件中由 Cart 管理的配置块已被编辑。",
            )));
        } else if install {
            let newline = text.find('\n').map_or("\r\n", |at| {
                if text[..at].ends_with('\r') {
                    "\r\n"
                } else {
                    "\n"
                }
            });
            text.push_str(&block(command, newline));
        } else {
            return Ok(());
        }
    }

    if created && text.is_empty() {
        if Some(fs::read(path)?) != original {
            return Err(io::Error::other(choose(
                "The PowerShell profile changed during setup",
                "PowerShell 配置文件在安装期间发生了变化。",
            )));
        }
        return fs::remove_file(path);
    }

    let parent = path.parent().ok_or_else(|| {
        io::Error::other(choose(
            "Invalid profile path",
            "PowerShell 配置文件的路径无效。",
        ))
    })?;
    fs::create_dir_all(parent)?;
    let temporary = path.with_extension(format!("cart-{}.tmp", std::process::id()));
    let mut file = OpenOptions::new()
        .write(true)
        .create_new(true)
        .open(&temporary)?;
    let result = file.write_all(&encoding.encode(&text));
    drop(file);
    let result = result.and_then(|()| match (&original, fs::read(path)) {
        (Some(before), Ok(after)) if *before == after => fs::rename(&temporary, path),
        (None, Err(error)) if error.kind() == io::ErrorKind::NotFound => {
            fs::rename(&temporary, path)
        }
        _ => Err(io::Error::other(choose(
            "The PowerShell profile changed during setup",
            "PowerShell 配置文件在安装期间发生了变化。",
        ))),
    });
    if result.is_err() {
        let _ = fs::remove_file(temporary);
    }
    result
}

fn write_daemon_loader(executable: &Path, path: &Path) -> io::Result<()> {
    let output = Command::new(executable)
        .args(["init", "pwsh", "--daemon"])
        .creation_flags(0x0800_0000) // CREATE_NO_WINDOW
        .output()?;
    if !output.status.success() || output.stdout.is_empty() {
        let detail = String::from_utf8_lossy(&output.stderr);
        let context = choose(
            "Could not generate the Cart activation script",
            "无法生成 Cart 激活脚本",
        );
        return Err(io::Error::other(format!("{context}: {}", detail.trim())));
    }
    write_replace(path, &output.stdout)
}

fn write_replace(path: &Path, bytes: &[u8]) -> io::Result<()> {
    let temporary = path.with_extension(format!("cart-{}.tmp", std::process::id()));
    let mut file = OpenOptions::new()
        .write(true)
        .create_new(true)
        .open(&temporary)?;
    let written = file.write_all(bytes);
    drop(file);
    let result = written.and_then(|()| fs::rename(&temporary, path));
    if result.is_err() {
        let _ = fs::remove_file(&temporary);
    }
    result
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
