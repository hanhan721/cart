use super::{Action, App, LocalUpdate, Modal, Page, VersionStatus};
use cart::gui_service::install::{
    Completion, Event, InstallRequest, InstallTask, Item, Outcome, Stage,
};
use cart::{choose, format_message};
use std::sync::mpsc::TryRecvError;
use std::time::{Duration, Instant};

pub enum InstallConfirmation {
    Files(String),
    Builtin(String),
}

pub struct TaskView {
    worker: InstallTask,
    pub title: String,
    pub target: String,
    pub stage: Stage,
    pub bytes: Option<(u64, Option<u64>)>,
    pub confirmation: Option<InstallConfirmation>,
    pub close_offer: bool,
    pub cancelling: bool,
    pub exit_after: bool,
    installed: Vec<Item>,
    existing: usize,
}

impl TaskView {
    pub fn committing(&self) -> bool {
        self.stage == Stage::Commit
    }

    pub fn phase_label(&self) -> &'static str {
        if self.committing() && self.exit_after {
            return choose(
                "Finishing installation before quitting…",
                "正在提交安装，完成后退出…",
            );
        }
        if self.committing() {
            return choose("Finishing installation…", "正在提交安装…");
        }
        if self.cancelling {
            return choose("Cancelling and cleaning up…", "正在取消，等待工作程序清理…");
        }
        match self.stage {
            Stage::Preparing => choose("Preparing installation…", "正在准备安装…"),
            Stage::Checksum => choose("Fetching official checksum…", "正在获取官方校验值…"),
            Stage::Download => choose("Downloading package…", "正在下载安装包…"),
            Stage::Verify => choose("Verifying package…", "正在校验安装包…"),
            Stage::Copy => choose("Copying version folder…", "正在复制版本目录…"),
            Stage::Extract => choose("Preparing package files…", "正在准备工具文件…"),
            Stage::Probe => choose("Checking tool version…", "正在检查工具版本…"),
            Stage::Commit => unreachable!(),
        }
    }

    fn request_cancel(&mut self) {
        if !self.cancelling {
            self.cancelling = true;
            self.confirmation = None;
            self.worker.cancel();
        }
    }
}

impl App {
    pub(super) fn confirm_install(&mut self, modal: Modal) {
        let (request, title) = if modal == Modal::Install {
            let Some(package) = &self.selected_package else {
                return;
            };
            let replace = self.installation(self.tool, package.version()).is_some();
            (
                Ok(InstallRequest::official(package, replace)),
                choose("Install official release", "安装官方版本"),
            )
        } else {
            (
                InstallRequest::zip(
                    &self.tools[self.tool].id,
                    &self.import_version,
                    &self.zip,
                    Some(&self.hash),
                    self.overwrite,
                ),
                choose("Import package", "导入安装包"),
            )
        };
        if let Err(error) =
            request.and_then(|request| self.start_install_task(vec![request], title))
        {
            self.error = error;
        }
    }

    /// Entry point for a user-approved sequence of exact packages.
    pub fn start_install_task(
        &mut self,
        requests: Vec<InstallRequest>,
        title: &str,
    ) -> Result<(), String> {
        if self.task.is_some() || self.local_loading || self.global_work {
            return Err(choose(
                "Wait for local operations to finish and try again.",
                "请等待本机操作结束后重试。",
            )
            .into());
        }
        let root = self.root.clone()?;
        let worker = InstallTask::start(root, requests).map_err(|error| error.to_string())?;
        self.task = Some(TaskView {
            worker,
            title: title.to_owned(),
            target: String::new(),
            stage: Stage::Preparing,
            bytes: None,
            confirmation: None,
            close_offer: false,
            cancelling: false,
            exit_after: false,
            installed: Vec::new(),
            existing: 0,
        });
        self.install_delay.start();
        self.open(Modal::InstallProgress);
        Ok(())
    }

    pub fn ask_install_exit(&mut self) -> bool {
        let Some(task) = &mut self.task else {
            return false;
        };
        if task.committing() || task.cancelling {
            task.exit_after = true;
            task.request_cancel();
        } else {
            task.close_offer = true;
            self.focus = Some(Action::Cancel);
        }
        true
    }

    pub(super) fn approve_install(&mut self) {
        let Some(task) = &mut self.task else { return };
        if task.close_offer {
            task.close_offer = false;
            task.exit_after = true;
            task.request_cancel();
        } else if task.confirmation.take().is_some() {
            task.worker.confirm_replace(true);
        }
        self.overlay_scroll = 0;
        self.focus = Some(Action::Cancel);
    }

    pub(super) fn cancel_install(&mut self) {
        let Some(task) = &mut self.task else { return };
        if task.close_offer {
            task.close_offer = false;
        } else if task.confirmation.take().is_some() {
            task.cancelling = true;
            task.worker.confirm_replace(false);
        } else if !task.committing() {
            task.request_cancel();
        }
        self.overlay_scroll = 0;
        self.focus = Some(Action::Cancel);
    }

    pub fn just_installed(&self, tool: usize, version: &str) -> bool {
        self.install_feedback.as_ref().is_some_and(|(items, _)| {
            items
                .iter()
                .any(|item| self.tools[tool].id == item.tool && version == item.version)
        })
    }

    pub(super) fn install_result_visible(&self) -> bool {
        match self.page {
            Page::Detail => self
                .versions()
                .iter()
                .skip(self.scroll)
                .take(self.version_rows)
                .any(|v| self.just_installed(self.tool, v) && self.is_installed(self.tool, v)),
            Page::Project => self
                .tools
                .iter()
                .enumerate()
                .skip(self.projects.row_offset)
                .take(self.projects.visible_rows)
                .any(|(i, _)| {
                    let row = self.resolution(i);
                    row.status == VersionStatus::Installed
                        && row.version.is_some_and(|v| self.just_installed(i, v))
                }),
            _ => false,
        }
    }

    pub(super) fn receive_install(&mut self) -> bool {
        let mut changed = false;
        while let Some(task) = &mut self.task {
            let event = match task.worker.try_event() {
                Ok(event) => event,
                Err(TryRecvError::Empty) => break,
                Err(TryRecvError::Disconnected) => Event::Finished {
                    completion: Completion::Failed {
                        message: choose(
                            "The installation worker disconnected.",
                            "安装工作程序连接已断开。",
                        )
                        .into(),
                    },
                },
            };
            changed = true;
            match event {
                Event::ItemStarted { item, index, total } => {
                    let name = self
                        .tools
                        .iter()
                        .find(|tool| tool.id == item.tool)
                        .map_or(item.tool.as_str(), |tool| tool.name.as_str());
                    task.target = if total == 1 {
                        format!("{name} {}", item.version)
                    } else {
                        format_message!(
                            "{name} {} ({index}/{total})",
                            "{name} {}（{index}/{total}）",
                            item.version
                        )
                    };
                    task.stage = Stage::Preparing;
                    task.bytes = None;
                }
                Event::Stage { stage } => {
                    task.stage = stage;
                    task.bytes = None;
                }
                Event::Progress { done, total } => task.bytes = Some((done, total)),
                Event::ConfirmReplace { path } if !task.cancelling => {
                    task.confirmation = Some(InstallConfirmation::Files(path));
                    self.overlay_scroll = 0;
                    self.focus = Some(Action::Cancel);
                }
                Event::ConfirmBuiltinMigration { message } if !task.cancelling => {
                    task.confirmation = Some(InstallConfirmation::Builtin(message));
                    self.overlay_scroll = 0;
                    self.focus = Some(Action::Cancel);
                }
                Event::ConfirmReplace { .. } | Event::ConfirmBuiltinMigration { .. } => {}
                Event::ItemFinished { item, outcome } => match outcome {
                    Outcome::Installed => task.installed.push(item),
                    Outcome::Existing => task.existing += 1,
                },
                Event::Warning { message } => self.logs.push(message),
                Event::Finished { completion } => {
                    let task = self.task.take().expect("task receiving an event");
                    self.finish_install(task, completion);
                }
            }
        }
        changed
    }

    fn finish_install(&mut self, task: TaskView, completion: Completion) {
        self.close_after_task = task.exit_after;
        let installed = task.installed.len();
        if installed > 0 {
            self.install_feedback = Some((task.installed, Instant::now() + Duration::from_secs(5)));
        }
        let project = self.page == Page::Project;
        if project {
            self.load_project(true);
            self.origin = Some(Action::ProjectTool(self.tool));
            self.reveal_project_tool(self.tool);
        }
        if matches!(completion, Completion::Succeeded) && installed == 1 && task.existing == 0 {
            self.dismiss();
            self.load_local(LocalUpdate::Installed(format_message!(
                "Installed {}",
                "已安装 {}",
                task.target
            )));
            return;
        }
        self.load_local(LocalUpdate::Background);
        let feedback = match completion {
            Completion::Succeeded => {
                self.dismiss();
                match (installed, task.existing) {
                    (0, 1) => format_message!(
                        "Skipped {} (already installed)",
                        "{} 已存在，已跳过",
                        task.target
                    ),
                    (0, existing) => format_message!(
                        "Skipped {existing} existing versions",
                        "已跳过 {existing} 个已有版本"
                    ),
                    (installed, existing) => {
                        format_message!(
                            "Installed {installed} · Skipped {existing}",
                            "已安装 {installed} 个版本 · 跳过 {existing} 个"
                        )
                    }
                }
            }
            Completion::Cancelled => {
                self.dismiss();
                if installed == 0 {
                    self.logs
                        .push(choose("Installation cancelled", "已取消安装任务").into());
                    return;
                }
                format_message!(
                    "Installation cancelled · Installed {installed}",
                    "已取消安装任务 · 已完成 {installed} 个版本"
                )
            }
            Completion::Failed { message } => {
                self.open(Modal::InstallError);
                self.error = if installed == 0 {
                    message
                } else {
                    format_message!(
                        "Installed {installed}.\n{message}",
                        "已完成 {installed} 个版本。\n{message}"
                    )
                };
                self.logs.push(format_message!(
                    "Installation failed · {}",
                    "安装任务失败 · {}",
                    self.error
                ));
                return;
            }
        };
        if project {
            self.project_note(feedback, false);
        } else {
            self.note(feedback);
        }
    }
}
