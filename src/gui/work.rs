use super::core::tool_root;
use super::settings_core::{self, Action, Snapshot};
use crate::downloads::{self, Confirmation, Event, InstallOutcome, Observer, RemoteRelease};
use crate::messages::choose;
use crate::{Result, daemon, display_error, doctor, shims, tools, user_env};
use std::path::{Path, PathBuf};
use std::sync::mpsc::{self, Receiver, Sender, SyncSender};
use std::time::Duration;

pub(super) enum Update {
    Event(Event),
    Confirm(Confirmation, SyncSender<bool>),
    Done {
        result: std::result::Result<Completion, String>,
        reload: bool,
        settings: Option<Snapshot>,
    },
}

pub(super) struct Completion {
    pub summary: String,
    pub remote: Option<ReleaseQuery>,
}

pub(super) struct ReleaseQuery {
    pub tool: String,
    pub filter: String,
    pub exact: bool,
    pub releases: Vec<RemoteRelease>,
}

struct Task(Sender<Update>);

impl Observer for Task {
    fn event(&self, event: Event) {
        let _ = self.0.send(Update::Event(event));
    }

    fn confirm(&self, request: Confirmation) -> Result<bool> {
        let (answer, received) = mpsc::sync_channel(1);
        self.0.send(Update::Confirm(request, answer))?;
        Ok(received
            .recv_timeout(Duration::from_secs(600))
            .unwrap_or(false))
    }
}

pub(super) enum Operation {
    Remote {
        tool: String,
        filter: String,
        exact: bool,
    },
    Install {
        tool: String,
        version: String,
        exact: bool,
        reinstall: bool,
    },
    Import {
        tool: String,
        version: String,
        archive: PathBuf,
        sha256: String,
        reinstall: bool,
    },
    InstallProject(PathBuf),
    SetGlobal {
        tool: String,
        version: String,
    },
    ClearGlobal(String),
    Diagnose {
        tool: String,
        version: String,
    },
    RefreshShims,
    Settings(Action),
}

impl Operation {
    pub fn spawn(self) -> std::io::Result<Receiver<Update>> {
        let (sender, receiver) = mpsc::channel();
        std::thread::Builder::new()
            .name("Cart operation".into())
            .spawn(move || {
                let task = Task(sender);
                let settings = matches!(&self, Self::Settings(_));
                let reload = !matches!(
                    &self,
                    Self::Remote { .. } | Self::Diagnose { .. } | Self::Settings(_)
                );
                let result = self
                    .execute(&task)
                    .map_err(|error| display_error(error.as_ref()));
                let settings = settings.then(Snapshot::read);
                let _ = task.0.send(Update::Done {
                    result,
                    reload,
                    settings,
                });
            })?;
        Ok(receiver)
    }

    fn execute(self, task: &Task) -> Result<Completion> {
        if let Self::Settings(action) = self {
            task.event(Event::Stage(
                choose(
                    "Checking PowerShell and Cart background…",
                    "正在检查 PowerShell 和 Cart 后台…",
                )
                .into(),
            ));
            let summary =
                settings_core::apply(action, |phase| task.event(Event::Stage(phase.into())))?;
            return Ok(Completion {
                summary,
                remote: None,
            });
        }
        if let Self::Remote {
            tool,
            filter,
            exact,
        } = self
        {
            task.event(Event::Stage(
                choose("Looking up official releases…", "正在查询官方发行…").into(),
            ));
            let remote = downloads::browse_versions(
                tool_root().ok().as_deref(),
                &tool,
                nonempty(&filter),
                exact,
                task,
            )?;
            let summary = format!(
                "{} {}",
                choose("Official versions found:", "找到官方版本："),
                remote.len()
            );
            return Ok(Completion {
                summary,
                remote: Some(ReleaseQuery {
                    tool,
                    filter,
                    exact,
                    releases: remote,
                }),
            });
        }

        let root = tool_root()?;
        let summary = match self {
            Self::Install {
                tool,
                version,
                exact,
                reinstall,
            } => {
                task.event(Event::Stage(
                    choose("Resolving the official ZIP…", "正在定位官方 ZIP…").into(),
                ));
                let (version, outcome) = downloads::install_version(
                    &root,
                    &format!("{tool}@{version}"),
                    exact,
                    reinstall,
                    task,
                )?;
                outcome_text(outcome, &tool, &version)
            }
            Self::Import {
                tool,
                version,
                archive,
                sha256,
                reinstall,
            } => {
                let outcome = downloads::import_zip(
                    &root,
                    &format!("{tool}@{version}"),
                    &archive,
                    nonempty(&sha256),
                    reinstall,
                    task,
                )?;
                outcome_text(outcome, &tool, &version)
            }
            Self::InstallProject(project) => {
                task.event(Event::Stage(
                    choose(
                        "Checking this directory’s cart.toml…",
                        "正在检查当前目录的 cart.toml…",
                    )
                    .into(),
                ));
                downloads::complete_project(&root, &project, task)?;
                choose(
                    "All tools in this directory’s cart.toml are installed.",
                    "当前目录的 cart.toml 所列版本已安装。",
                )
                .into()
            }
            Self::SetGlobal { tool, version } => {
                let installed = tools::discover_tool(&root, &tool)?;
                let installation = tools::exact(&installed, &tool, &version)?;
                installation.check_exe()?;
                for warning in user_env::set_reported(&tool, installation)? {
                    task.event(Event::Warning(warning));
                }
                format!(
                    "{tool}@{version} {}",
                    choose(
                        "saved for this user. Reopen terminals and IDEs.",
                        "已设为用户全局版本。请重新打开终端和 IDE。"
                    )
                )
            }
            Self::ClearGlobal(tool) => {
                let names = tools::rules(&root)
                    .ok()
                    .and_then(|mut rules| rules.remove(&tool))
                    .map(|rule| rule.home_env)
                    .unwrap_or_default();
                if user_env::unset(&tool, &names)? {
                    choose(
                        "Global version cleared. Reopen terminals and IDEs.",
                        "已撤销全局版本。请重新打开终端和 IDE。",
                    )
                    .into()
                } else {
                    choose(
                        "This tool has no user global selection.",
                        "此工具没有用户全局版本。",
                    )
                    .into()
                }
            }
            Self::Diagnose { tool, version } => {
                task.event(Event::Stage(
                    choose("Checking the installed executable…", "正在检查已安装程序…").into(),
                ));
                let installed = tools::discover_tool(&root, &tool)?;
                let install = tools::exact(&installed, &tool, &version)?;
                task.event(Event::Detail(format!(
                    "{tool}@{version}\t{}",
                    install.exe.display()
                )));
                let result = doctor::diagnose(&tool, &version, install, true);
                if let Ok((actual, _)) = &result {
                    task.event(Event::Detail(if crate::chinese() {
                        format!("目录版本 {version}，程序版本 {actual}。")
                    } else {
                        format!("Directory version {version}, executable version {actual}.")
                    }));
                }
                downloads::diagnose_archive(&root, &tool, &version, &install.home, task);
                let (_, matches) = result?;
                if !matches {
                    return Err(choose(
                        "The executable reports a different version. See the operation log.",
                        "程序自报版本与目录版本不符。请查看操作日志。",
                    )
                    .into());
                }
                choose(
                    "The executable version matches the installed version.",
                    "程序报告的版本与安装版本一致。",
                )
                .into()
            }
            Self::RefreshShims => {
                task.event(Event::Stage(
                    choose("Refreshing custom tool shims…", "正在刷新自定义工具启动器…").into(),
                ));
                let cart = std::env::current_exe()?.with_file_name("cart.exe");
                if !cart.is_file() {
                    return Err(choose("cart.exe was not found beside the desktop application. Open the GUI from your Cart installation.", "桌面程序目录中找不到 cart.exe。请打开已安装的 Cart 桌面程序。").into());
                }
                shims::refresh_at(&cart, &root)?;
                if let Err(error) = daemon::refresh_inventory(&root) {
                    task.event(Event::Warning(format!(
                        "{} {error}",
                        choose(
                            "Could not refresh the Cart background cache.",
                            "无法刷新 Cart 后台缓存。"
                        )
                    )));
                }
                choose(
                    "Custom tool rules and launchers refreshed.",
                    "自定义工具规则和启动器已刷新。",
                )
                .into()
            }
            Self::Remote { .. } | Self::Settings(_) => unreachable!(),
        };
        Ok(Completion {
            summary,
            remote: None,
        })
    }
}

fn outcome_text(outcome: InstallOutcome, tool: &str, version: &str) -> String {
    let summary = match outcome {
        InstallOutcome::Installed => choose("Installed", "已安装"),
        InstallOutcome::Existing => choose("Already installed", "已安装过"),
        InstallOutcome::Cancelled => choose("Cancelled installation of", "已取消安装"),
    };
    format!("{summary} {tool}@{version}.")
}

fn nonempty(text: &str) -> Option<&str> {
    let trimmed = text.trim();
    (!trimmed.is_empty()).then_some(trimmed)
}

pub(super) fn replacement_prompt(path: &Path) -> String {
    if crate::chinese() {
        format!(
            "是否替换此工具安装？\n\n{}\n\n请关闭正在使用此版本的程序。",
            path.display()
        )
    } else {
        format!(
            "Replace this installation?\n\n{}\n\nClose applications using this version first.",
            path.display()
        )
    }
}
