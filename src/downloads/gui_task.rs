//! One GUI task per temporary cart.exe. Standard streams carry JSON lines.
use super::{
    Asset, Client, InstallMode, InstallOutcome, Official, Releases, Reporter,
    gui_catalog::OfficialPackage,
};
use crate::{Project, Result, choose, display_error, format_message};
use serde_json::{Value, json};
use std::ffi::OsString;
use std::fs;
use std::io::{self, BufRead, BufReader, Write};
use std::os::windows::{
    ffi::{OsStrExt, OsStringExt},
    process::CommandExt,
};
use std::path::{Path, PathBuf};
use std::process::{Command, ExitCode, Stdio};
use std::sync::{
    Arc, Mutex,
    atomic::{AtomicBool, Ordering},
    mpsc::{self, Receiver, Sender, TryRecvError},
};
use std::time::Duration;

pub struct InstallRequest(Value);

impl InstallRequest {
    /// Keep the archive identity from the displayed package through the worker.
    pub fn official(package: &OfficialPackage, replace: bool) -> Self {
        Self(json!({
            "source": "official", "tool": package.tool(),
            "asset": package.asset.to_cache(), "replace": replace,
        }))
    }

    pub(crate) fn project(
        file: &Path,
        requirements: &Project,
        only: Option<&str>,
        entries: impl Iterator<Item = (String, Option<OfficialPackage>)>,
    ) -> Self {
        let entries: Vec<_> = entries
            .map(|(tool, package)| {
                json!({"tool": tool, "asset": package.map(|package| package.asset.to_cache())})
            })
            .collect();
        Self(json!({
            "source": "project",
            "file": file.as_os_str().encode_wide().collect::<Vec<_>>(),
            "requirements": requirements, "only": only, "entries": entries,
        }))
    }

    pub fn directory(
        root: &Path,
        tool: &str,
        version: &str,
        path: &Path,
        exe: &Path,
        replace: bool,
    ) -> std::result::Result<Self, String> {
        super::directory::validate(root, tool, version, path, exe)
            .map_err(|e| display_error(&*e))?;
        Ok(Self(
            json!({"source":"directory","tool":tool,"version":version,"path":path.as_os_str().encode_wide().collect::<Vec<_>>(),"exe":exe,"replace":replace}),
        ))
    }

    pub fn zip(
        tool: &str,
        version: &str,
        path: &Path,
        checksum: Option<&str>,
        replace: bool,
    ) -> std::result::Result<Self, String> {
        let version = version.trim();
        let target = format!("{tool}@{version}");
        super::import_target(&target).map_err(|_| {
            choose(
                "Enter a full numeric version, such as 21.0.2.",
                "请输入完整数字版本，例如 21.0.2。",
            )
            .to_owned()
        })?;
        if !path.is_absolute() {
            return Err(choose("Select a local package file.", "请选择本机安装包。").into());
        }
        let checksum = checksum.map(str::trim).filter(|value| !value.is_empty());
        let sha256 = checksum.filter(|digest| super::ChecksumKind::Sha256.valid(digest));
        let sha512 = checksum.filter(|digest| super::ChecksumKind::Sha512.valid(digest));
        if checksum.is_some() && sha256.is_none() && sha512.is_none() {
            return Err(choose(
                "Use 64 hexadecimal digits for SHA-256 or 128 for SHA-512.",
                "SHA-256 应为 64 位十六进制字符，SHA-512 应为 128 位。",
            )
            .into());
        }
        Ok(Self(json!({
            "source": "zip", "target": target,
            "path": path.as_os_str().encode_wide().collect::<Vec<_>>(),
            "sha256": sha256, "sha512": sha512, "replace": replace,
        })))
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Item {
    pub tool: String,
    pub version: String,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Stage {
    Preparing,
    Checksum,
    Download,
    Verify,
    Extract,
    Copy,
    Probe,
    Commit,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Outcome {
    Installed,
    Existing,
}

#[derive(Debug, PartialEq, Eq)]
pub enum Completion {
    Succeeded,
    Cancelled,
    Failed { message: String },
}

#[derive(Debug)]
pub enum Event {
    ItemStarted {
        item: Item,
        index: usize,
        total: usize,
    },
    Stage {
        stage: Stage,
    },
    Progress {
        done: u64,
        total: Option<u64>,
    },
    ConfirmReplace {
        path: String,
    },
    ConfirmBuiltinMigration {
        message: String,
    },
    ItemFinished {
        item: Item,
        outcome: Outcome,
    },
    Warning {
        message: String,
    },
    Finished {
        completion: Completion,
    },
}

enum Control {
    Replace { approved: bool },
    Cancel,
}

impl Stage {
    const ALL: [Self; 8] = [
        Self::Preparing,
        Self::Checksum,
        Self::Download,
        Self::Verify,
        Self::Extract,
        Self::Copy,
        Self::Probe,
        Self::Commit,
    ];

    fn name(self) -> &'static str {
        match self {
            Self::Preparing => "preparing",
            Self::Checksum => "checksum",
            Self::Download => "download",
            Self::Verify => "verify",
            Self::Copy => "copy",
            Self::Extract => "extract",
            Self::Probe => "probe",
            Self::Commit => "commit",
        }
    }
}

impl Event {
    fn encode(self) -> Value {
        match self {
            Self::ItemStarted { item, index, total } => json!({
                "event": "item_started", "item": [item.tool, item.version], "index": index, "total": total
            }),
            Self::Stage { stage } => json!({"event": "stage", "stage": stage.name()}),
            Self::Progress { done, total } => {
                json!({"event": "progress", "done": done, "total": total})
            }
            Self::ConfirmReplace { path } => json!({"event": "confirm_replace", "path": path}),
            Self::ConfirmBuiltinMigration { message } => {
                json!({"event": "confirm_builtin_migration", "message": message})
            }
            Self::ItemFinished { item, outcome } => json!({
                "event": "item_finished", "item": [item.tool, item.version],
                "outcome": match outcome { Outcome::Installed => "installed", Outcome::Existing => "existing" }
            }),
            Self::Warning { message } => json!({"event": "warning", "message": message}),
            Self::Finished { completion } => match completion {
                Completion::Succeeded => json!({"event": "finished", "status": "succeeded"}),
                Completion::Cancelled => json!({"event": "finished", "status": "cancelled"}),
                Completion::Failed { message } => {
                    json!({"event": "finished", "status": "failed", "message": message})
                }
            },
        }
    }

    fn decode(message: &mut Value) -> Result<Self> {
        let invalid = choose(
            "Invalid installation worker message.",
            "安装工作程序返回了无效消息。",
        );
        let item = |message: &mut Value| -> Result<Item> {
            let (tool, version) = serde_json::from_value(message["item"].take())?;
            Ok(Item { tool, version })
        };
        Ok(match message["event"].as_str().ok_or(invalid)? {
            "item_started" => Self::ItemStarted {
                item: item(message)?,
                index: serde_json::from_value(message["index"].take())?,
                total: serde_json::from_value(message["total"].take())?,
            },
            "stage" => Self::Stage {
                stage: Stage::ALL
                    .into_iter()
                    .find(|stage| Some(stage.name()) == message["stage"].as_str())
                    .ok_or(invalid)?,
            },
            "progress" => Self::Progress {
                done: message["done"].as_u64().ok_or(invalid)?,
                total: serde_json::from_value(message["total"].take())?,
            },
            "confirm_replace" => Self::ConfirmReplace {
                path: serde_json::from_value(message["path"].take())?,
            },
            "confirm_builtin_migration" => Self::ConfirmBuiltinMigration {
                message: serde_json::from_value(message["message"].take())?,
            },
            "item_finished" => Self::ItemFinished {
                item: item(message)?,
                outcome: match message["outcome"].as_str() {
                    Some("installed") => Outcome::Installed,
                    Some("existing") => Outcome::Existing,
                    _ => return Err(invalid.into()),
                },
            },
            "warning" => Self::Warning {
                message: serde_json::from_value(message["message"].take())?,
            },
            "finished" => Self::Finished {
                completion: match message["status"].as_str() {
                    Some("succeeded") => Completion::Succeeded,
                    Some("cancelled") => Completion::Cancelled,
                    Some("failed") => Completion::Failed {
                        message: serde_json::from_value(message["message"].take())?,
                    },
                    _ => return Err(invalid.into()),
                },
            },
            _ => return Err(invalid.into()),
        })
    }
}

impl Control {
    fn encode(self) -> Value {
        match self {
            Self::Cancel => json!({"command": "cancel"}),
            Self::Replace { approved } => json!({"command": "replace", "approved": approved}),
        }
    }

    fn decode(data: Value) -> Option<Self> {
        match data["command"].as_str()? {
            "cancel" => Some(Self::Cancel),
            "replace" => Some(Self::Replace {
                approved: data["approved"].as_bool()?,
            }),
            _ => None,
        }
    }
}

pub struct InstallTask {
    controls: Sender<Control>,
    events: Receiver<Event>,
}

impl InstallTask {
    /// Run requests in order in the same sibling cart.exe. Stop at the first
    /// failure or cancellation. Earlier ItemFinished results remain valid.
    pub fn start(root: PathBuf, requests: Vec<InstallRequest>) -> io::Result<Self> {
        let (commands, controls) = mpsc::channel();
        let (events, messages) = mpsc::channel();
        std::thread::Builder::new()
            .name("cart-install-task".into())
            .spawn(move || {
                let completion =
                    run_child(root, requests, controls, &events).unwrap_or_else(|error| {
                        Completion::Failed {
                            message: display_error(&*error),
                        }
                    });
                let _ = events.send(Event::Finished { completion });
            })?;
        Ok(Self {
            controls: commands,
            events: messages,
        })
    }

    pub fn try_event(&self) -> std::result::Result<Event, TryRecvError> {
        self.events.try_recv()
    }

    pub fn cancel(&self) {
        let _ = self.controls.send(Control::Cancel);
    }

    pub fn confirm_replace(&self, approved: bool) {
        let _ = self.controls.send(Control::Replace { approved });
    }
}

fn run_child(
    root: PathBuf,
    requests: Vec<InstallRequest>,
    controls: Receiver<Control>,
    events: &Sender<Event>,
) -> Result<Completion> {
    let exe = std::env::current_exe()?.with_file_name("cart.exe");
    if !exe.is_file() {
        return Err(format_message!(
            "Installation worker not found: {}",
            "找不到同目录的安装工作程序：{}",
            exe.display()
        )
        .into());
    }
    let mut child = Command::new(&exe)
        .arg("--gui-install-worker-v1")
        .env("CART_INSTALL_ROOT", root)
        .creation_flags(0x0800_0000) // CREATE_NO_WINDOW
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .spawn()
        .map_err(|error| {
            format_message!(
                "Cannot start {}: {}",
                "无法启动 {}：{}",
                exe.display(),
                display_error(&error)
            )
        })?;
    let mut input = child.stdin.take().expect("piped stdin");
    let output = child.stdout.take().expect("piped stdout");
    let stopped = Arc::new(AtomicBool::new(false));
    let result = (|| -> Result<Completion> {
        write_line(
            &mut input,
            &Value::Array(requests.into_iter().map(|request| request.0).collect()),
        )?;
        let done = stopped.clone();
        std::thread::Builder::new()
            .name("cart-install-controls".into())
            .spawn(move || {
                while !done.load(Ordering::Relaxed) {
                    match controls.recv_timeout(Duration::from_millis(100)) {
                        Ok(command) => {
                            if write_line(&mut input, &command.encode()).is_err() {
                                break;
                            }
                        }
                        Err(mpsc::RecvTimeoutError::Disconnected) => break,
                        Err(mpsc::RecvTimeoutError::Timeout) => {}
                    }
                }
            })?;
        for line in BufReader::new(output).lines() {
            let mut data = serde_json::from_str(&line?).map_err(|error| {
                format_message!(
                    "Invalid installation worker message: {error}",
                    "安装工作程序返回了无效消息：{error}"
                )
            })?;
            let event = Event::decode(&mut data).map_err(|error| {
                format_message!(
                    "Invalid installation worker message: {error}",
                    "安装工作程序返回了无效消息：{error}"
                )
            })?;
            if let Event::Finished { completion } = event {
                return Ok(completion);
            }
            let _ = events.send(event);
        }
        Err(choose(
            "The installation worker returned no result.",
            "安装工作程序未返回任务结果。",
        )
        .into())
    })();
    stopped.store(true, Ordering::Relaxed);
    // On transport failure, dropping the input requests cooperative shutdown.
    // A terminal event is forwarded only once the worker has exited.
    let status = child.wait()?;
    if !status.success() {
        return Err(format_message!(
            "Installation worker exited unexpectedly ({status}).",
            "安装工作程序异常退出（{status}）。"
        )
        .into());
    }
    result
}

fn write_line(output: &mut impl Write, message: &Value) -> io::Result<()> {
    serde_json::to_writer(&mut *output, message)?;
    output.write_all(b"\n")?;
    output.flush()
}

#[derive(Debug)]
pub(super) struct Cancelled;

impl std::fmt::Display for Cancelled {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(choose("Installation cancelled.", "已取消安装任务。"))
    }
}

impl std::error::Error for Cancelled {}

pub(super) struct TaskControl {
    commands: Mutex<Receiver<Control>>,
}

impl TaskControl {
    pub(super) fn emit(&self, event: Event) -> Result<()> {
        write_line(&mut io::stdout().lock(), &event.encode()).map_err(|error| {
            if error.kind() == io::ErrorKind::BrokenPipe {
                Cancelled.into()
            } else {
                error.into()
            }
        })
    }

    pub(super) fn checkpoint(&self) -> Result<()> {
        match self
            .commands
            .lock()
            .expect("worker command receiver")
            .try_recv()
        {
            Err(TryRecvError::Empty) => Ok(()),
            Ok(Control::Cancel) | Err(TryRecvError::Disconnected) => Err(Cancelled.into()),
            Ok(Control::Replace { .. }) => Err(choose(
                "No replacement awaiting confirmation.",
                "没有待确认的覆盖请求。",
            )
            .into()),
        }
    }

    fn start_item(&self, tool: &str, version: &str, index: usize, total: usize) -> Result<Item> {
        let item = Item {
            tool: tool.to_owned(),
            version: version.to_owned(),
        };
        self.emit(Event::ItemStarted {
            item: item.clone(),
            index: index + 1,
            total,
        })?;
        Ok(item)
    }

    fn finish_item(&self, item: Item, outcome: InstallOutcome) -> Result<()> {
        let outcome = match outcome {
            InstallOutcome::Installed => Outcome::Installed,
            InstallOutcome::Existing => Outcome::Existing,
            InstallOutcome::Cancelled => return Err(Cancelled.into()),
        };
        self.emit(Event::ItemFinished { item, outcome })
    }

    pub(super) fn confirm_replace(&self, path: &Path) -> Result<bool> {
        self.confirm(Event::ConfirmReplace {
            path: path.display().to_string(),
        })
    }

    pub(super) fn confirm_builtin_migration(&self, message: String) -> Result<bool> {
        self.confirm(Event::ConfirmBuiltinMigration { message })
    }

    fn confirm(&self, event: Event) -> Result<bool> {
        self.checkpoint()?;
        self.emit(event)?;
        match self
            .commands
            .lock()
            .expect("worker command receiver")
            .recv()
        {
            Ok(Control::Replace { approved }) => Ok(approved),
            Ok(Control::Cancel) | Err(_) => Err(Cancelled.into()),
        }
    }
}

pub(crate) fn worker_main() -> ExitCode {
    let completion = match receive_requests()
        .and_then(|(task, requests)| run_requests(&crate::install_root()?, &task, requests))
    {
        Ok(()) => Completion::Succeeded,
        Err(error) if error.is::<Cancelled>() => Completion::Cancelled,
        Err(error) => Completion::Failed {
            message: display_error(&*error),
        },
    };
    match write_line(
        &mut io::stdout().lock(),
        &Event::Finished { completion }.encode(),
    ) {
        Ok(()) => ExitCode::SUCCESS,
        Err(_) => ExitCode::FAILURE,
    }
}

fn receive_requests() -> Result<(TaskControl, Vec<Value>)> {
    let mut line = String::new();
    io::stdin().read_line(&mut line)?;
    let requests: Vec<Value> = serde_json::from_str(&line)?;
    if requests.is_empty() {
        return Err(choose(
            "No versions specified for installation.",
            "安装任务没有指定版本。",
        )
        .into());
    }
    let (send, commands) = mpsc::channel();
    std::thread::Builder::new()
        .name("cart-install-commands".into())
        .spawn(move || {
            for line in io::stdin().lock().lines() {
                let Some(command) = line
                    .ok()
                    .and_then(|line| serde_json::from_str(&line).ok())
                    .and_then(Control::decode)
                else {
                    break;
                };
                if send.send(command).is_err() {
                    break;
                }
            }
        })?;
    Ok((
        TaskControl {
            commands: Mutex::new(commands),
        },
        requests,
    ))
}

fn run_requests(root: &Path, task: &TaskControl, mut requests: Vec<Value>) -> Result<()> {
    if let [request] = requests.as_mut_slice()
        && request["source"] == "project"
    {
        return run_project(root, task, request);
    }
    let total = requests.len();
    let client = Client::new();
    let reporter = Reporter {
        quiet_stdout: true,
        task: Some(task),
        project: None,
    };
    for (index, mut request) in requests.into_iter().enumerate() {
        task.checkpoint()?;
        let started = |tool: &str, version: &str| task.start_item(tool, version, index, total);
        let replace = request["replace"].as_bool().ok_or(choose(
            "Missing replacement option.",
            "安装任务缺少覆盖选项。",
        ))?;
        let (item, outcome) = match request["source"].as_str() {
            Some("official") => {
                let tool = request["tool"]
                    .as_str()
                    .and_then(Official::of)
                    .ok_or(choose(
                        "Official installation is unavailable for this tool.",
                        "不支持此工具的官方安装。",
                    ))?;
                let asset = Asset::from_cache(&request["asset"]).ok_or(choose(
                    "Invalid official package data.",
                    "官方安装包数据无效。",
                ))?;
                check_confirmation(root, tool, &asset)?;
                let item = started(tool.name(), &asset.version)?;
                let releases = Releases::new(&client, Some(root), tool).with_reporter(reporter);
                let (_, outcome) = super::install_selected(
                    root,
                    &releases,
                    asset,
                    InstallMode::Explicit { reinstall: replace },
                )?;
                (item, outcome)
            }
            Some("directory") => {
                let path: Vec<u16> = serde_json::from_value(request["path"].take())?;
                let path = PathBuf::from(OsString::from_wide(&path));
                let tool = request["tool"]
                    .as_str()
                    .ok_or(choose("Missing tool", "未指定工具"))?;
                let version = request["version"]
                    .as_str()
                    .ok_or(choose("Missing version", "未指定版本"))?;
                let exe = Path::new(
                    request["exe"]
                        .as_str()
                        .ok_or(choose("Missing entry file", "未指定入口文件"))?,
                );
                let item = started(tool, version)?;
                let outcome =
                    super::directory::import(root, tool, version, &path, exe, replace, reporter)?;
                (item, outcome)
            }
            Some("zip") => {
                let path: Vec<u16> = serde_json::from_value(request["path"].take())?;
                let sha256: Option<String> = serde_json::from_value(request["sha256"].take())?;
                let sha512: Option<String> = serde_json::from_value(request["sha512"].take())?;
                let (tool, version) = super::import_target(
                    request["target"].as_str().ok_or_else(super::import_usage)?,
                )?;
                let path = PathBuf::from(OsString::from_wide(&path));
                if !path.is_absolute()
                    || sha256
                        .as_deref()
                        .is_some_and(|sha| !super::valid_sha256(sha))
                    || sha512
                        .as_deref()
                        .is_some_and(|sha| !super::ChecksumKind::Sha512.valid(sha))
                    || (sha256.is_some() && sha512.is_some())
                {
                    return Err(super::import_usage().into());
                }
                let item = started(&tool, version)?;
                let outcome = super::import_at(
                    root,
                    &tool,
                    version,
                    &path,
                    sha256
                        .as_deref()
                        .map(|digest| (super::ChecksumKind::Sha256, digest))
                        .or_else(|| sha512.as_deref().map(|digest| (super::ChecksumKind::Sha512, digest))),
                    replace,
                    reporter,
                )?;
                (item, outcome)
            }
            _ => return Err(choose("Invalid installation source.", "安装任务来源无效。").into()),
        };
        task.finish_item(item, outcome)?;
    }
    Ok(())
}

fn check_confirmation(root: &Path, tool: Official, asset: &Asset) -> Result<()> {
    if !super::gui_catalog::cached_official_releases(root, tool.name())
        .packages
        .iter()
        .any(|package| package.matches_confirmation(root, asset))
    {
        return Err(choose(
            "Package no longer in shared cache. Refresh releases and confirm again.",
            "所选安装包已不在共享缓存中。请刷新版本后重新确认。",
        )
        .into());
    }
    Ok(())
}

pub(crate) fn no_cached_project_package(tool: &str, version: &str) -> String {
    format_message!(
        "No cached official package for {tool}@{version}. Refresh this tool's releases and try again.",
        "缓存中没有 {tool}@{version} 的精确官方安装包。请到该工具的官方版本页刷新后重试。"
    )
}

pub(super) struct ProjectConfirmation {
    file: PathBuf,
    requirements: Project,
    only: Option<String>,
}

impl ProjectConfirmation {
    pub(super) fn validate(&self) -> Result<()> {
        let read = || -> Result<Project> {
            if !fs::metadata(&self.file)?.is_file() {
                return Err(choose(
                    "cart.toml is not a regular file.",
                    "cart.toml 不是普通文件。",
                )
                .into());
            }
            super::read_install_project(&self.file)
        };
        let mut current = read().map_err(|error| {
            format_message!(
                "Cannot verify the project installation plan. Check your configuration and confirm again. {}", "无法验证项目安装计划，请检查配置后重新确认。{}",
                display_error(&*error)
            )
        })?;
        if let Some(tool) = &self.only {
            current.retain(|name, _| name == tool);
        }
        if current != self.requirements {
            return Err(choose(
                "Project requirements changed. Refresh the project and confirm again.",
                "当前目录的工具要求已变化，安装计划已过期，请刷新项目后重新确认。",
            )
            .into());
        }
        Ok(())
    }
}

struct ProjectInstallItem {
    tool: String,
    asset: Option<Asset>,
}

fn run_project(root: &Path, task: &TaskControl, request: &mut Value) -> Result<()> {
    task.checkpoint()?;
    let file: Vec<u16> = serde_json::from_value(request["file"].take())?;
    let file = PathBuf::from(OsString::from_wide(&file));
    if !file.is_absolute() || file.file_name() != Some("cart.toml".as_ref()) {
        return Err(choose(
            "Project installation requires cart.toml in this folder.",
            "项目任务需要当前目录的 cart.toml。",
        )
        .into());
    }
    let project = ProjectConfirmation {
        file,
        requirements: serde_json::from_value(request["requirements"].take())?,
        only: serde_json::from_value(request["only"].take())?,
    };
    let reporter = Reporter {
        quiet_stdout: true,
        task: Some(task),
        project: Some(&project),
    };
    let with_file = |error: Box<dyn std::error::Error>| -> Box<dyn std::error::Error> {
        if error.is::<Cancelled>() {
            return error;
        }
        format!("{} · {}", project.file.display(), display_error(&*error)).into()
    };
    reporter.after_wait(project.validate()).map_err(with_file)?;
    let entries: Vec<Value> = serde_json::from_value(request["entries"].take())?;
    if entries.is_empty() {
        return Err(choose(
            "No versions specified for project installation.",
            "项目安装任务没有指定版本。",
        )
        .into());
    }
    let mut items = Vec::with_capacity(entries.len());
    for entry in entries {
        task.checkpoint()?;
        let tool = entry["tool"]
            .as_str()
            .and_then(crate::tools::tool_name)
            .ok_or(choose(
                "Invalid project tool name.",
                "项目任务的工具名称无效。",
            ))?;
        let expected = project.requirements.get(&tool).ok_or(choose(
            "Tool missing from confirmed project requirements.",
            "项目安装项不在已确认的要求中。",
        ))?;
        let asset = if entry["asset"].is_null() {
            None
        } else {
            let asset = Asset::from_cache(&entry["asset"])
                .filter(|asset| expected.as_deref() == Some(asset.version.as_str()))
                .ok_or(choose(
                    "Official package does not match the exact project version.",
                    "官方安装包与项目要求的精确版本不符。",
                ))?;
            let official = super::project_official(root, &tool, &asset.version)?;
            reporter
                .after_wait(check_confirmation(root, official, &asset))
                .map_err(with_file)?;
            Some(asset)
        };
        items.push(ProjectInstallItem { tool, asset });
    }

    let client = Client::new();
    let total = items.len();
    for (index, item) in items.into_iter().enumerate() {
        task.checkpoint()?;
        reporter.after_wait(project.validate()).map_err(with_file)?;
        let expected = project.requirements[&item.tool].as_deref();
        let started = task.start_item(
            &item.tool,
            expected.unwrap_or(choose("Invalid version", "版本配置无效")),
            index,
            total,
        )?;
        let outcome = install_project_entry(root, &client, reporter, &project.file, item, expected)
            .map_err(with_file)?;
        task.finish_item(started, outcome)?;
    }
    Ok(())
}

fn install_project_entry(
    root: &Path,
    client: &Client,
    reporter: Reporter,
    file: &Path,
    item: ProjectInstallItem,
    expected: Option<&str>,
) -> Result<InstallOutcome> {
    let tool = item.tool.as_str();
    let version = crate::project_version(tool, expected, file)?;
    let inventory = crate::tools::discover(root)?;
    if inventory
        .get(tool)
        .and_then(|versions| versions.get(version))
        .is_some_and(|local| local.exe.is_file())
    {
        return Ok(InstallOutcome::Existing);
    }
    let official = super::project_official(root, tool, version)?;
    let asset = item
        .asset
        .ok_or_else(|| no_cached_project_package(tool, version))?;
    check_confirmation(root, official, &asset)?;
    let releases = Releases::new(client, Some(root), official).with_reporter(reporter);
    let (_, outcome) = super::install_selected(root, &releases, asset, InstallMode::Project)?;
    if matches!(outcome, InstallOutcome::Existing) {
        let inventory = crate::tools::discover_tool(root, tool)?;
        crate::tools::exact(&inventory, tool, version)?.check_exe()?;
    }
    Ok(outcome)
}
