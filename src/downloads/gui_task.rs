//! One GUI task per temporary cart.exe. Standard streams carry JSON lines.
use super::{
    Asset, Client, InstallOutcome, Official, Releases, Reporter, gui_catalog::OfficialPackage,
};
use crate::{Result, display_error};
use serde_json::{Value, json};
use std::ffi::OsString;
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

    pub fn zip(
        tool: &str,
        version: &str,
        path: &Path,
        sha256: Option<&str>,
        replace: bool,
    ) -> std::result::Result<Self, String> {
        let version = version.trim();
        let target = format!("{tool}@{version}");
        super::import_target(&target)
            .map_err(|_| "请输入完整数字版本，例如 21.0.2。".to_owned())?;
        if !path.is_absolute() {
            return Err("请选择本机 ZIP 压缩包。".into());
        }
        let sha256 = sha256.map(str::trim).filter(|value| !value.is_empty());
        if sha256.is_some_and(|value| !super::valid_sha256(value)) {
            return Err("SHA-256 应为 64 位十六进制字符。".into());
        }
        Ok(Self(json!({
            "source": "zip", "target": target,
            "path": path.as_os_str().encode_wide().collect::<Vec<_>>(),
            "sha256": sha256, "replace": replace,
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
    const ALL: [Self; 7] = [
        Self::Preparing,
        Self::Checksum,
        Self::Download,
        Self::Verify,
        Self::Extract,
        Self::Probe,
        Self::Commit,
    ];

    fn name(self) -> &'static str {
        match self {
            Self::Preparing => "preparing",
            Self::Checksum => "checksum",
            Self::Download => "download",
            Self::Verify => "verify",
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
        let invalid = "安装工作程序返回了无效消息。";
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
        return Err(format!("找不到同目录的安装工作程序：{}", exe.display()).into());
    }
    let mut child = Command::new(&exe)
        .arg("--gui-install-worker-v1")
        .env("CART_INSTALL_ROOT", root)
        .creation_flags(0x0800_0000) // CREATE_NO_WINDOW
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .spawn()
        .map_err(|error| format!("无法启动 {}：{}", exe.display(), display_error(&error)))?;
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
            let mut data = serde_json::from_str(&line?)
                .map_err(|error| format!("安装工作程序返回了无效消息：{error}"))?;
            let event = Event::decode(&mut data)
                .map_err(|error| format!("安装工作程序返回了无效消息：{error}"))?;
            if let Event::Finished { completion } = event {
                return Ok(completion);
            }
            let _ = events.send(event);
        }
        Err("安装工作程序未返回任务结果。".into())
    })();
    stopped.store(true, Ordering::Relaxed);
    // On transport failure, dropping the input requests cooperative shutdown.
    // A terminal event is forwarded only once the worker has exited.
    let status = child.wait()?;
    if !status.success() {
        return Err(format!("安装工作程序异常退出（{status}）。").into());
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
        f.write_str("已取消安装任务。")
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
            Ok(Control::Replace { .. }) => Err("没有待确认的覆盖请求。".into()),
        }
    }

    pub(super) fn confirm_replace(&self, path: &Path) -> Result<bool> {
        self.checkpoint()?;
        self.emit(Event::ConfirmReplace {
            path: path.display().to_string(),
        })?;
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
    crate::messages::set_locale("zh-CN");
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
        return Err("安装任务没有指定版本。".into());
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

fn run_requests(root: &Path, task: &TaskControl, requests: Vec<Value>) -> Result<()> {
    let total = requests.len();
    let client = Client::new();
    let reporter = Reporter {
        quiet_stdout: true,
        task: Some(task),
    };
    for (index, mut request) in requests.into_iter().enumerate() {
        task.checkpoint()?;
        let started = |tool: &str, version: &str| -> Result<Item> {
            let item = Item {
                tool: tool.to_owned(),
                version: version.to_owned(),
            };
            task.emit(Event::ItemStarted {
                item: item.clone(),
                index: index + 1,
                total,
            })?;
            Ok(item)
        };
        let replace = request["replace"]
            .as_bool()
            .ok_or("安装任务缺少覆盖选项。")?;
        let (item, outcome) = match request["source"].as_str() {
            Some("official") => {
                let tool = request["tool"]
                    .as_str()
                    .and_then(Official::of)
                    .ok_or("不支持此工具的官方安装。")?;
                let asset = Asset::from_cache(&request["asset"]).ok_or("官方安装包数据无效。")?;
                if !super::gui_catalog::cached_official_releases(root, tool.name())
                    .packages
                    .iter()
                    .any(|package| package.matches_confirmation(root, &asset))
                {
                    return Err("所选安装包已不在共享缓存中。请刷新版本后重新确认。".into());
                }
                let item = started(tool.name(), &asset.version)?;
                let releases = Releases::new(&client, Some(root), tool).with_reporter(reporter);
                let (_, outcome) = super::install_selected(root, &releases, asset, replace)?;
                (item, outcome)
            }
            Some("zip") => {
                let path: Vec<u16> = serde_json::from_value(request["path"].take())?;
                let sha256: Option<String> = serde_json::from_value(request["sha256"].take())?;
                let (tool, version) = super::import_target(
                    request["target"].as_str().ok_or_else(super::import_usage)?,
                )?;
                let path = PathBuf::from(OsString::from_wide(&path));
                if !path.is_absolute()
                    || sha256
                        .as_deref()
                        .is_some_and(|sha| !super::valid_sha256(sha))
                {
                    return Err(super::import_usage().into());
                }
                let item = started(&tool, version)?;
                let outcome = super::import_at(
                    root,
                    &tool,
                    version,
                    &path,
                    sha256.as_deref(),
                    replace,
                    reporter,
                )?;
                (item, outcome)
            }
            _ => return Err("安装任务来源无效。".into()),
        };
        let outcome = match outcome {
            InstallOutcome::Installed => Outcome::Installed,
            InstallOutcome::Existing => Outcome::Existing,
            InstallOutcome::Cancelled => return Err(Cancelled.into()),
        };
        task.emit(Event::ItemFinished { item, outcome })?;
    }
    Ok(())
}
