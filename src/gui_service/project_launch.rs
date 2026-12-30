use crate::{Result, choose, format_message, tool_exec};
use std::borrow::Cow;
use std::collections::BTreeMap;
use std::env;
use std::ffi::{OsStr, OsString};
use std::os::windows::ffi::OsStrExt;
use std::os::windows::process::CommandExt;
use std::path::{Component, Path, PathBuf, Prefix};
use std::process::{Command, Stdio};
use std::ptr::{null, null_mut};
use std::time::{Duration, Instant};
use windows::Win32::System::Com::{
    COINIT_APARTMENTTHREADED, COINIT_DISABLE_OLE1DDE, CoInitializeEx, CoUninitialize,
};
use windows_sys::Win32::{
    System::Threading::CREATE_NO_WINDOW,
    UI::{Shell::ShellExecuteW, WindowsAndMessaging::SW_SHOWNORMAL},
};

mod detect;
mod preferences;
pub use detect::detect;
pub use preferences::Preferences;

#[derive(Clone, Copy, Debug, Eq, Ord, PartialEq, PartialOrd, Hash)]
pub enum Target {
    Idea,
    IdeaOss,
    VsCode,
    PyCharm,
    GoLand,
    Codex,
    OpenCode,
    ClaudeDesktop,
    Antigravity,
    Terminal,
    Explorer,
    Custom(u64),
}

impl Target {
    pub const ALL: [Self; 11] = [
        Self::Idea,
        Self::IdeaOss,
        Self::VsCode,
        Self::PyCharm,
        Self::GoLand,
        Self::Codex,
        Self::OpenCode,
        Self::ClaudeDesktop,
        Self::Antigravity,
        Self::Terminal,
        Self::Explorer,
    ];

    pub fn label(self) -> &'static str {
        match self {
            Self::Idea => "IntelliJ IDEA",
            Self::IdeaOss => "IntelliJ IDEA OSS",
            Self::VsCode => "VS Code",
            Self::PyCharm => "PyCharm",
            Self::GoLand => "GoLand",
            Self::Codex => "Codex App",
            Self::OpenCode => "OpenCode Desktop",
            Self::ClaudeDesktop => "Claude Desktop",
            Self::Antigravity => "Google Antigravity",
            Self::Terminal => choose("Terminal", "终端"),
            Self::Explorer => choose("File Explorer", "文件资源管理器"),
            Self::Custom(_) => choose("Custom app", "自定义应用"),
        }
    }

    pub fn is_custom(self) -> bool {
        matches!(self, Self::Custom(_))
    }

    fn id(self) -> Cow<'static, str> {
        let key = match self {
            Self::Idea => "idea",
            Self::IdeaOss => "idea-oss",
            Self::VsCode => "vscode",
            Self::PyCharm => "pycharm",
            Self::GoLand => "goland",
            Self::Codex => "codex",
            Self::OpenCode => "opencode",
            Self::ClaudeDesktop => "claude-desktop",
            Self::Antigravity => "antigravity",
            Self::Terminal => "terminal",
            Self::Explorer => "explorer",
            Self::Custom(0) => "custom",
            Self::Custom(id) => return format!("custom:{id}").into(),
        };
        key.into()
    }

    fn from_id(key: &str) -> Option<Self> {
        if key == "custom" {
            return Some(Self::Custom(0));
        }
        if let Some(id) = key.strip_prefix("custom:") {
            let target = Self::Custom(id.parse().ok()?);
            return (target.id() == key).then_some(target);
        }
        Self::ALL.into_iter().find(|target| target.id() == key)
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Override {
    pub executable: PathBuf,
    pub arguments: Vec<String>,
}

impl Override {
    pub fn parse(executable: &str, arguments: &str) -> Result<Self> {
        let executable = PathBuf::from(executable.trim().trim_matches('"'));
        check_executable(&executable)?;
        let arguments = if !arguments.trim().is_empty() {
            serde_json::from_str::<Vec<String>>(arguments).map_err(|error| {
                format_message!(
                    "Enter arguments as a JSON array of strings. {error}",
                    "参数必须是 JSON 字符串数组。{error}"
                )
            })?
        } else {
            Vec::new()
        };
        if arguments.iter().any(|arg| arg.contains('\0')) {
            return Err(choose("Arguments cannot contain NUL.", "参数不能包含 NUL 字符。").into());
        }
        Ok(Self {
            executable,
            arguments,
        })
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Detected {
    Executable(PathBuf),
    Claude { launcher: PathBuf, desktop: PathBuf },
    AppOnly(PathBuf),
    Protocol(&'static str),
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Mode {
    Folder,
    Terminal,
    AppOnly,
    ClaudeDesktop,
    Protocol,
    Explorer,
}

impl Mode {
    fn accepts_environment(self) -> bool {
        matches!(self, Self::Folder | Self::AppOnly)
    }

    pub fn status(self) -> &'static str {
        match self {
            Self::AppOnly => choose("App only", "仅打开应用"),
            Self::Terminal => choose("Project terminal", "项目终端"),
            Self::Protocol | Self::Folder | Self::Explorer | Self::ClaudeDesktop => {
                choose("Opens project", "打开项目")
            }
        }
    }
}

pub fn mode(target: Target, manual: bool, detected: Option<&Detected>) -> Option<Mode> {
    match target {
        Target::Explorer if !manual => Some(Mode::Explorer),
        // A manual Claude Code launcher still needs the desktop application.
        Target::ClaudeDesktop if detected.is_none() => None,
        _ if !manual && matches!(detected, Some(Detected::Protocol(_))) => Some(Mode::Protocol),
        _ if !manual && matches!(detected, Some(Detected::AppOnly(_))) => Some(Mode::AppOnly),
        _ if !manual && detected.is_none() => None,
        Target::Terminal => Some(Mode::Terminal),
        Target::Codex | Target::OpenCode | Target::Antigravity => Some(Mode::AppOnly),
        Target::ClaudeDesktop => Some(Mode::ClaudeDesktop),
        _ => Some(Mode::Folder),
    }
}

#[derive(Debug, PartialEq, Eq)]
enum Plan {
    Terminal,
    Process {
        executable: PathBuf,
        args: Vec<OsString>,
        mode: Mode,
    },
    Protocol(String),
    Explorer,
}

fn plan(
    target: Target,
    project: &Path,
    manual: Option<&Override>,
    detected: Option<&Detected>,
) -> Result<Plan> {
    let mode = mode(target, manual.is_some(), detected).ok_or_else(|| {
        format_message!(
            "{} was not found. Choose its executable or detect again.",
            "未找到 {}。请选择其可执行文件或重新检测。",
            target.label()
        )
    })?;
    if mode == Mode::Explorer {
        return Ok(Plan::Explorer);
    }
    if mode == Mode::Terminal {
        return Ok(Plan::Terminal);
    }
    if mode == Mode::Protocol
        && let Some(Detected::Protocol(scheme)) = detected
    {
        let directory = project.to_str().ok_or(choose(
            "This project path cannot be represented in an app link.",
            "此项目路径无法通过应用链接传递。",
        ))?;
        let (link, parameter) = if target == Target::Codex {
            ("codex://threads/new".to_owned(), "path")
        } else {
            if !matches!(project.components().next(), Some(Component::Prefix(prefix)) if matches!(prefix.kind(), Prefix::Disk(_)))
            {
                return Err(choose(
                    "OpenCode project links require a local drive path. Open the folder inside OpenCode.",
                    "OpenCode 的项目链接需要本地驱动器路径。请在 OpenCode 中选择目录。",
                ).into());
            }
            (format!("{scheme}://open-project"), "directory")
        };
        let mut uri = url::Url::parse(&link)?;
        uri.query_pairs_mut().append_pair(parameter, directory);
        return Ok(Plan::Protocol(uri.to_string()));
    }
    let executable = if let Some(config) = manual {
        config.executable.clone()
    } else if let Some(
        Detected::Executable(executable)
        | Detected::AppOnly(executable)
        | Detected::Claude {
            launcher: executable,
            ..
        },
    ) = detected
    {
        executable.clone()
    } else {
        unreachable!("a process plan has an executable")
    };
    let args = match (target, mode) {
        (Target::Custom(_), _) => manual
            .into_iter()
            .flat_map(|config| &config.arguments)
            .map(|arg| substitute(arg, project))
            .collect(),
        (_, Mode::AppOnly) => Vec::new(),
        (_, Mode::ClaudeDesktop) => vec!["--desktop".into()],
        _ => vec![project.as_os_str().to_owned()],
    };
    Ok(Plan::Process {
        executable,
        args,
        mode,
    })
}

fn substitute(mut template: &str, project: &Path) -> OsString {
    let name = project.file_name().unwrap_or(project.as_os_str());
    let mut value = OsString::new();
    while let Some(start) = template.find('{') {
        let (literal, rest) = template.split_at(start);
        value.push(literal);
        if let Some(rest) = rest.strip_prefix("{project}") {
            value.push(project);
            template = rest;
        } else if let Some(rest) = rest.strip_prefix("{name}") {
            value.push(name);
            template = rest;
        } else {
            value.push("{");
            template = &rest[1..];
        }
    }
    value.push(template);
    value
}

fn check_executable(path: &Path) -> Result<()> {
    if !path.is_absolute()
        || !path
            .extension()
            .is_some_and(|ext| ext.eq_ignore_ascii_case("exe"))
    {
        return Err(choose(
            "Choose an absolute .exe path.",
            "请选择 .exe 文件的绝对路径。",
        )
        .into());
    }
    if !path.is_file() {
        return Err(format_message!(
            "Executable not found: {}",
            "找不到可执行文件：{}",
            path.display()
        )
        .into());
    }
    Ok(())
}

pub fn open(
    target: Target,
    project: &Path,
    manual: Option<&Override>,
    detected: Option<&Detected>,
) -> Result<Mode> {
    let project = super::project::directory(project)?;
    let (executable, args, mode) = match plan(target, &project, manual, detected)? {
        Plan::Terminal => {
            crate::project_terminal::open_with(
                &project,
                manual.map(|entry| entry.executable.as_path()),
            )?;
            return Ok(Mode::Terminal);
        }
        Plan::Protocol(uri) => {
            shell_open(OsStr::new(&uri))?;
            return Ok(Mode::Protocol);
        }
        Plan::Explorer => {
            shell_open(project.as_os_str())?;
            return Ok(Mode::Explorer);
        }
        Plan::Process {
            executable,
            args,
            mode,
        } => (executable, args, mode),
    };
    check_executable(&executable)?;
    let mut command = Command::new(&executable);
    command.args(args).current_dir(&project);
    if mode.accepts_environment() {
        command.envs(environment(&project)?.into_values());
    }
    let claude = mode == Mode::ClaudeDesktop;
    if claude {
        command
            .creation_flags(CREATE_NO_WINDOW)
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::null());
    }
    let mut child = command
        .spawn()
        .map_err(|error| tool_exec::launch_error(executable.as_os_str(), &error))?;
    if claude {
        let deadline = Instant::now() + Duration::from_secs(10);
        loop {
            if let Some(status) = child.try_wait()? {
                if !status.success() {
                    return Err(format_message!(
                        "Claude Desktop handoff failed ({status}). Check that Claude Desktop is installed and Claude Code is up to date.",
                        "启动 Claude Desktop 失败（{status}）。请确认已安装 Claude Desktop，且 Claude Code 已更新。"
                    ).into());
                }
                break;
            }
            if Instant::now() >= deadline {
                let _ = child.kill();
                return Err(choose(
                    "Claude Desktop handoff timed out. Check that Claude Desktop is installed and Claude Code is up to date.",
                    "启动 Claude Desktop 超时。请确认已安装 Claude Desktop，且 Claude Code 已更新。",
                ).into());
            }
            std::thread::sleep(Duration::from_millis(50));
        }
    }
    Ok(mode)
}

fn environment(project: &Path) -> Result<BTreeMap<String, (String, OsString)>> {
    tool_exec::with_project_installations(project, |active| {
        tool_exec::environment(active, env::var_os("PATH").as_deref())
    })
}

fn wide(text: &OsStr) -> Vec<u16> {
    text.encode_wide().chain([0]).collect()
}

fn shell_open(value: &OsStr) -> Result<()> {
    let value = wide(value);
    // Shell extensions can require an STA. The GUI runs this operation on a worker.
    let status = unsafe {
        CoInitializeEx(None, COINIT_APARTMENTTHREADED | COINIT_DISABLE_OLE1DDE).ok()?;
        let status = ShellExecuteW(
            null_mut(),
            null(),
            value.as_ptr(),
            null(),
            null(),
            SW_SHOWNORMAL,
        );
        CoUninitialize();
        status as isize
    };
    if status <= 32 {
        return Err(format_message!(
            "Windows could not open this shortcut (Shell error {status}).",
            "Windows 无法打开此快捷方式（Shell 错误 {status}）。"
        )
        .into());
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn project_app_links_encode_paths_as_one_query_value() {
        let project = Path::new(r"D:\Work & notes\项目+#={name}");
        for (target, scheme, prefix, parameter) in [
            (Target::Codex, "codex", "codex://threads/new?", "path"),
            (
                Target::OpenCode,
                "opencode",
                "opencode://open-project?",
                "directory",
            ),
            (
                Target::OpenCode,
                "opencode-rune-beta",
                "opencode-rune-beta://open-project?",
                "directory",
            ),
        ] {
            let Plan::Protocol(uri) =
                plan(target, project, None, Some(&Detected::Protocol(scheme))).unwrap()
            else {
                panic!("expected an app link");
            };
            assert!(uri.starts_with(prefix));
            let uri = url::Url::parse(&uri).unwrap();
            assert!(uri.fragment().is_none());
            assert_eq!(
                uri.query_pairs().collect::<Vec<_>>(),
                [(parameter.into(), project.to_str().unwrap().into())]
            );
        }
        assert!(
            plan(
                Target::OpenCode,
                Path::new(r"\\server\share\folder"),
                None,
                Some(&Detected::Protocol("opencode"))
            )
            .is_err()
        );
    }

    #[test]
    fn project_app_custom_override_keeps_literal_arguments_and_takes_precedence() {
        let project = Path::new(r"D:\Work & notes\项目 {project}");
        let manual = Override {
            executable: r"C:\Portable apps\Editor.exe".into(),
            arguments: vec![
                "--here={project}".into(),
                "{name}".into(),
                "".into(),
                "\"literal\" & tail".into(),
            ],
        };
        let detected = Detected::Executable(r"C:\Other\Editor.exe".into());
        let actual = plan(Target::Custom(1), project, Some(&manual), Some(&detected)).unwrap();
        assert_eq!(
            actual,
            Plan::Process {
                executable: manual.executable,
                args: [
                    r"--here=D:\Work & notes\项目 {project}",
                    "项目 {project}",
                    "",
                    "\"literal\" & tail"
                ]
                .map(OsString::from)
                .to_vec(),
                mode: Mode::Folder,
            }
        );
    }

    #[test]
    fn project_app_desktop_routes_use_only_verified_arguments() {
        let project = Path::new(r"D:\Workspace with spaces");
        let executable = PathBuf::from(r"C:\Program Files\App\App.exe");
        let detected = Detected::Executable(executable.clone());
        for target in [
            Target::Idea,
            Target::IdeaOss,
            Target::VsCode,
            Target::PyCharm,
            Target::GoLand,
        ] {
            assert_eq!(
                plan(target, project, None, Some(&detected)).unwrap(),
                Plan::Process {
                    executable: executable.clone(),
                    args: vec![project.as_os_str().to_owned()],
                    mode: Mode::Folder,
                }
            );
        }
        for target in [Target::Codex, Target::OpenCode, Target::Antigravity] {
            assert_eq!(
                plan(target, project, None, Some(&detected)).unwrap(),
                Plan::Process {
                    executable: executable.clone(),
                    args: Vec::new(),
                    mode: Mode::AppOnly,
                }
            );
        }
        assert_eq!(
            plan(Target::ClaudeDesktop, project, None, Some(&detected)).unwrap(),
            Plan::Process {
                executable: executable.clone(),
                args: vec!["--desktop".into()],
                mode: Mode::ClaudeDesktop,
            }
        );
        assert_eq!(
            plan(
                Target::ClaudeDesktop,
                project,
                None,
                Some(&Detected::AppOnly(executable.clone()))
            )
            .unwrap(),
            Plan::Process {
                executable,
                args: vec![],
                mode: Mode::AppOnly,
            }
        );
        assert_eq!(
            plan(Target::Explorer, project, None, None).unwrap(),
            Plan::Explorer
        );
        assert_eq!(
            plan(Target::Terminal, project, None, Some(&detected)).unwrap(),
            Plan::Terminal
        );
        assert_eq!(mode(Target::Terminal, false, None), None);
        assert!(!Mode::ClaudeDesktop.accepts_environment());
        assert_eq!(mode(Target::ClaudeDesktop, true, None), None);
        assert!(!Mode::Protocol.accepts_environment());
        assert!(Mode::Folder.accepts_environment());
        assert!(Mode::AppOnly.accepts_environment());
        assert!(plan(Target::Idea, project, None, None).is_err());
    }
}
