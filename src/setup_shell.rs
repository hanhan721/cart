use crate::messages::choose;
use std::env;
use std::fs::{self, OpenOptions};
use std::io::{self, Read, Write};
use std::os::windows::fs::MetadataExt;
use std::os::windows::process::CommandExt;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::thread;
use std::time::{Duration, Instant};

const START: &str = "# >>> cart setup >>>";
const END: &str = "# <<< cart setup <<<";
pub(crate) const SUPPORTED: &str =
    "$PSVersionTable.PSEdition -eq 'Core' -and $PSVersionTable.PSVersion -ge [version]'7.2'";
const PROBE: &str = "$PSVersionTable.PSVersion.ToString(); \
    $mode = $ExecutionContext.SessionState.LanguageMode; $mode; \
    if ($mode -eq 'FullLanguage') { [Console]::OutputEncoding = [Text.UTF8Encoding]::new($false) }; \
    Get-ExecutionPolicy; $PROFILE.CurrentUserAllHosts";

pub(crate) struct PowerShell {
    pub(crate) executable: PathBuf,
    pub(crate) version: String,
    pub(crate) language: String,
    pub(crate) policy: String,
    pub(crate) profile: String,
}

impl PowerShell {
    pub(crate) fn supported(&self) -> bool {
        let mut version = self.version.split('.').map(str::parse::<u32>);
        matches!((version.next(), version.next()), (Some(Ok(major)), Some(Ok(minor))) if (major, minor) >= (7, 2))
    }

    pub(crate) fn can_edit_profile(&self) -> bool {
        self.language == "FullLanguage"
            && !matches!(self.policy.as_str(), "Restricted" | "AllSigned")
    }
}

pub(crate) fn profile_command(executable: &Path, startup_notice: bool) -> io::Result<String> {
    let literal = |path: &Path| -> io::Result<String> {
        let path = path.to_str().ok_or(io::ErrorKind::InvalidData)?;
        let mut escaped = String::from("'");
        for c in path.chars() {
            if matches!(c, '\'' | '‘' | '’' | '‚' | '‛') {
                escaped.push(c);
            }
            escaped.push(c);
        }
        escaped.push('\'');
        Ok(escaped)
    };
    let setup = executable.with_file_name("setup");
    let exe = literal(executable)?;
    let loader = literal(&setup.join("cart-daemon-init.ps1"))?;
    let mut code = format!(
        "if ({SUPPORTED}) {{ & {{ if (Test-Path -LiteralPath {loader}) {{ $cartInit = Get-Content -LiteralPath {loader} \
         -Raw -Encoding utf8 -ErrorAction SilentlyContinue; if ($cartInit) {{ Invoke-Expression $cartInit; \
         if ($null -ne $global:CartJavaSession.Installed) {{ return }} }} }}; \
         if (Test-Path -LiteralPath {exe}) {{ $cartInit = & {exe} init pwsh | Out-String; \
         if ($LASTEXITCODE -eq 0 -and $cartInit) {{ Invoke-Expression $cartInit }} }} }} }}"
    );
    if startup_notice {
        let helper = literal(&setup.join("cart-setup-helper.exe"))?;
        code.push_str(&format!(
            " else {{ if ($Host.Name -eq 'ConsoleHost') {{ & {{ $cartArgs = [Environment]::GetCommandLineArgs(); \
             if ($cartArgs.Count -eq 1 -or ($cartArgs.Count -eq 2 -and $cartArgs[1] -match '^[-/]NoLogo$')) {{ \
             & {helper} startup-notice }} }} }} }}"
        ));
    }
    Ok(code)
}

pub(crate) fn candidates() -> Vec<PathBuf> {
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

pub(crate) fn probe(executable: PathBuf) -> Option<PowerShell> {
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

pub(crate) fn installed_shells() -> (Option<PowerShell>, Option<PowerShell>) {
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
    (supported, legacy)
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

fn read_profile(path: &Path) -> io::Result<Option<Vec<u8>>> {
    match fs::symlink_metadata(path) {
        Ok(metadata) if !metadata.is_file() || metadata.file_attributes() & 0x400 != 0 => {
            Err(io::Error::other(choose(
                "The PowerShell profile is not a regular file",
                "PowerShell 配置文件不是普通文件。",
            )))
        }
        Ok(_) => fs::read(path).map(Some),
        Err(error) if error.kind() == io::ErrorKind::NotFound => Ok(None),
        Err(error) => Err(error),
    }
}

fn profile_block(command: &str, newline: &str) -> String {
    format!("{newline}{START}{newline}{command}{newline}{END}{newline}")
}

fn matching_block(text: &str, command: &str) -> Option<String> {
    let markers = |marker| text.lines().filter(|line| *line == marker).count();
    if markers(START) != 1 || markers(END) != 1 {
        return None;
    }
    ["\r\n", "\n"]
        .into_iter()
        .map(|newline| profile_block(command, newline))
        .find(|part| text.contains(part))
}

fn has_markers(text: &str) -> bool {
    text.lines().any(|line| line == START || line == END)
}

pub(crate) fn profile_present(path: &Path, command: &str) -> io::Result<bool> {
    let bytes = read_profile(path)?.unwrap_or_default();
    let (_, text) = Encoding::decode(&bytes)?;
    let present = matching_block(&text, command).is_some();
    if !present && has_markers(&text) {
        return Err(io::Error::other(
            "PowerShell profile contains a modified Cart block",
        ));
    }
    Ok(present)
}

pub(crate) fn update_profile(
    path: &Path,
    command: &str,
    install: bool,
    created: bool,
    previous: Option<&str>,
) -> io::Result<()> {
    let original = read_profile(path)?;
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
    let current = matching_block(&text, command);
    if let Some(current) = current {
        if install {
            return Ok(());
        }
        text = text.replacen(&current, "", 1);
    } else {
        let previous_block = previous.and_then(|previous| {
            ["\r\n", "\n"].into_iter().find_map(|newline| {
                let old = profile_block(previous, newline);
                text.contains(&old).then_some((old, newline))
            })
        });
        if let Some((old, newline)) = previous_block {
            text = text.replacen(&old, &profile_block(command, newline), 1);
        } else if has_markers(&text) {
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
            text.push_str(&profile_block(command, newline));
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

#[allow(dead_code)] // Used by the standalone Inno helper.
pub(crate) fn write_daemon_loader(executable: &Path, path: &Path) -> io::Result<()> {
    write_replace(path, &daemon_loader(executable)?)
}

pub(crate) fn daemon_loader(executable: &Path) -> io::Result<Vec<u8>> {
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
    Ok(output.stdout)
}

pub(crate) fn write_replace(path: &Path, bytes: &[u8]) -> io::Result<()> {
    write_with(path, bytes, |temporary| fs::rename(temporary, path))
}

pub(crate) fn write_with(
    path: &Path,
    bytes: &[u8],
    replace: impl FnOnce(&Path) -> io::Result<()>,
) -> io::Result<()> {
    let temporary = path.with_extension(format!("cart-{}.tmp", std::process::id()));
    let mut file = OpenOptions::new()
        .write(true)
        .create_new(true)
        .open(&temporary)?;
    let written = file.write_all(bytes);
    drop(file);
    let result = written.and_then(|()| replace(&temporary));
    if result.is_err() {
        let _ = fs::remove_file(&temporary);
    }
    result
}
