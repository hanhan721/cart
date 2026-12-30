use super::{Action, App, Modal, WorkResult, folders};
use cart::gui_service::project::{self, InstallPlan, ProjectConfig};
use cart::{choose, format_message};
use std::borrow::Cow;
use std::ffi::OsString;
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

#[path = "folder_loader.rs"]
mod folder_loader;
use folder_loader::{Loader, Navigation, Response};

fn load_cached_folder() -> Option<PathBuf> {
    let file = project::user_state_file("last-folder.txt")?;
    let text = std::fs::read_to_string(file).ok()?;
    let text = text.trim();
    (!text.is_empty()).then(|| folders::clean_path(Path::new(text)))
}

fn save_cached_folder(path: &Path) {
    let Some(file) = project::user_state_file("last-folder.txt") else {
        return;
    };
    if let Some(parent) = file.parent() {
        let _ = std::fs::create_dir_all(parent);
    }
    let _ = std::fs::write(file, path.to_string_lossy().as_bytes());
}

pub(super) enum Reply {
    Read(u64, Result<ProjectConfig, String>),
    Write {
        result: Result<String, String>,
        snapshot: Result<ProjectConfig, String>,
        removing: bool,
    },
    Plan(Result<InstallPlan, String>),
}

pub struct Projects {
    pub directory: Result<PathBuf, String>,
    pub saved: Vec<PathBuf>,
    pub(super) saved_file: Option<PathBuf>,
    pub snapshot: Option<Result<ProjectConfig, String>>,
    pub reading: bool,
    pub writing: bool,
    pub planning: bool,
    pub plan: Option<InstallPlan>,
    pub notice: Option<(String, bool)>,
    pub(super) notice_deadline: Option<Instant>,
    pub tree: folders::FolderTree,
    pub tree_view: bool,
    pub picking_executable: bool,
    loader: Loader,
    pub folder_wake: Option<std::sync::Arc<dyn Fn() + Send + Sync>>,
    pub folder_area: Option<super::R>,
    pub last_folder: Option<PathBuf>,
    pub row_offset: usize,
    pub visible_rows: usize,
    revision: u64,
}

impl Projects {
    pub fn new(directory: Result<PathBuf, String>) -> Self {
        Self {
            directory,
            saved: Vec::new(),
            saved_file: None,
            snapshot: None,
            reading: false,
            writing: false,
            planning: false,
            plan: None,
            notice: None,
            notice_deadline: None,
            tree: folders::FolderTree::default(),
            tree_view: false,
            picking_executable: false,
            loader: Loader::default(),
            folder_wake: None,
            folder_area: None,
            last_folder: None,
            row_offset: 0,
            visible_rows: 1,
            revision: 0,
        }
    }

    fn edit_saved(&mut self, edit: impl FnOnce(&mut Vec<PathBuf>) -> bool) -> Result<(), String> {
        if let Some(file) = &self.saved_file {
            self.saved = project::update_saved_projects(file, edit)?;
        } else {
            edit(&mut self.saved);
        }
        Ok(())
    }

    fn save_directory(&mut self, path: &Path) -> Result<(), String> {
        let key = folders::folder_key(path);
        self.edit_saved(|paths| {
            if paths.iter().any(|entry| folders::folder_key(entry) == key) {
                return false;
            }
            paths.insert(0, path.to_owned());
            true
        })
    }

    pub fn busy(&self) -> bool {
        self.reading || self.writing || self.planning
    }

    pub fn navigating(&self) -> bool {
        self.loader.navigating()
    }

    pub(super) fn close_folders(&mut self) {
        self.loader.cancel();
        self.picking_executable = false;
        self.folder_area = None;
        self.tree = folders::FolderTree::default();
    }

    pub fn error(&self) -> Option<&str> {
        self.directory
            .as_ref()
            .err()
            .or_else(|| self.snapshot.as_ref()?.as_ref().err())
            .or_else(|| self.config()?.resolved.as_ref().err())
            .map(String::as_str)
    }

    pub fn config(&self) -> Option<&ProjectConfig> {
        self.snapshot.as_ref()?.as_ref().ok()
    }

    pub fn current_available(&self) -> bool {
        self.config().is_some_and(|config| config.current.is_ok())
    }
}

pub fn startup_directory(
    mut args: impl Iterator<Item = OsString>,
) -> (Result<PathBuf, String>, bool) {
    let Some(option) = args.next() else {
        return (
            std::env::current_dir().map_err(|error| error.to_string()),
            false,
        );
    };
    let path = if option == "--project"
        && let Some(path) = args.next()
        && args.next().is_none()
    {
        std::path::absolute(path)
            .map_err(|error| error.to_string())
            .and_then(|path| project::directory(&path))
    } else {
        Err(choose(
            "Expected --project <folder>.",
            "启动参数应为 --project <目录>。",
        )
        .into())
    };
    (path, true)
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum VersionStatus {
    Installed,
    Missing,
    NoOfficial,
    Broken,
    Invalid,
    Unavailable,
    None,
}

impl VersionStatus {
    pub fn label(self) -> &'static str {
        match self {
            Self::Installed => choose("Installed", "已安装"),
            Self::Missing => choose("Missing", "待安装"),
            Self::NoOfficial => choose("Manual import", "无官方下载"),
            Self::Broken => choose("Broken", "安装失效"),
            Self::Invalid => choose("Invalid version", "版本配置无效"),
            Self::Unavailable => choose("Unknown", "无法确认"),
            Self::None => choose("Not set", "未配置"),
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum VersionSource {
    Current,
    Parent,
    Global,
    None,
}

impl VersionSource {
    pub fn label(self) -> &'static str {
        match self {
            Self::Current => choose("This folder", "当前目录"),
            Self::Parent => choose("Parent", "上级目录"),
            Self::Global => choose("Global", "全局默认"),
            Self::None => "—",
        }
    }
}

pub struct Resolution<'a> {
    pub version: Option<&'a str>,
    pub source: VersionSource,
    pub location: Option<Cow<'a, str>>,
    pub status: VersionStatus,
}

impl App {
    pub(super) fn initialize_saved_projects(&mut self, explicit: bool) {
        self.projects.saved_file = project::saved_projects_path();
        if explicit
            && let Ok(path) = self.projects.directory.clone()
            && let Err(error) = self.projects.save_directory(&path)
        {
            self.project_note(error, true);
        }
    }

    pub(super) fn show_saved_projects(&mut self) {
        self.open(Modal::Projects);
        if let Some(file) = &self.projects.saved_file {
            match project::saved_projects(file) {
                Ok(paths) => self.projects.saved = paths,
                Err(error) => self.error = error,
            }
        }
    }

    pub(super) fn remove_saved_project(&mut self, index: usize) {
        let Some(path) = self.projects.saved.get(index) else {
            return;
        };
        let key = folders::folder_key(path);
        self.cancel_navigation();
        self.error.clear();
        match self.projects.edit_saved(|paths| {
            let before = paths.len();
            paths.retain(|entry| folders::folder_key(entry) != key);
            paths.len() != before
        }) {
            Ok(()) => {
                self.focus = Some(if self.projects.saved.is_empty() {
                    Action::Folder
                } else {
                    Action::Choice(index.min(self.projects.saved.len() - 1))
                });
            }
            Err(error) => self.error = error,
        }
    }

    pub fn load_project(&mut self, force: bool) {
        let Ok(directory) = self.projects.directory.clone() else {
            return;
        };
        self.projects.revision += 1;
        let revision = self.projects.revision;
        self.projects.reading = true;
        self.project_delay.start();
        let prefer_daemon = self.settings[1];
        let sender = self.sender.clone();
        std::thread::spawn(move || {
            let result = project::read(&directory, prefer_daemon, force);
            let _ = sender.send(WorkResult::Project(Reply::Read(revision, result)));
        });
    }

    fn accept_project(&mut self, snapshot: Result<ProjectConfig, String>) {
        self.projects.snapshot = Some(snapshot);
        if let Some(error) = self.projects.error() {
            self.logs.push(error.to_owned());
        }
        self.rebuild_tools();
        if !self.project_choices().contains(&self.draft) {
            self.reset_draft();
        }
    }

    pub(super) fn receive_project(&mut self, reply: Reply) {
        match reply {
            Reply::Read(revision, snapshot) if revision == self.projects.revision => {
                self.projects.reading = false;
                self.accept_project(snapshot);
            }
            Reply::Read(..) => {}
            Reply::Write {
                result,
                snapshot,
                removing,
            } => {
                self.projects.writing = false;
                if removing {
                    self.dismiss();
                }
                self.accept_project(snapshot);
                let accepted = result.is_ok();
                let feedback = result.unwrap_or_else(|error| error);
                let read_error = self.projects.error().map(str::to_owned);
                self.reset_draft();
                if !accepted {
                    self.project_note(feedback, true);
                } else if let Some(error) = read_error {
                    self.project_note(
                        format_message!(
                            "{feedback} · Reload failed · {error}",
                            "{feedback} · 重新解析失败 · {error}"
                        ),
                        true,
                    );
                } else {
                    self.logs.push(feedback);
                    if !removing {
                        self.show_inline(Action::Save, Duration::from_secs(3));
                    }
                }
                self.focus = Some(
                    if !self.project_choices().is_empty() && self.projects.current_available() {
                        Action::Draft
                    } else {
                        Action::ProjectTool(self.tool)
                    },
                );
            }
            Reply::Plan(result) => {
                self.projects.planning = false;
                match result {
                    Ok(plan) if !plan.entries.is_empty() => {
                        self.projects.plan = Some(plan);
                        self.open(Modal::ProjectInstall);
                    }
                    Ok(_) => {
                        self.load_local(super::LocalUpdate::Background);
                        self.load_project(true);
                        self.logs.push(
                            choose("Selected versions are ready.", "当前选择的版本已就绪。").into(),
                        );
                    }
                    Err(error) => {
                        self.load_project(true);
                        self.project_note(error, true);
                    }
                }
            }
        }
    }

    fn navigate(&mut self, nav: Navigation) {
        self.folder_delay.start();
        self.error.clear();
        self.projects
            .loader
            .navigate(nav, self.projects.folder_wake.clone());
    }

    pub(super) fn select_project_directory(&mut self, path: &Path) {
        self.navigate(Navigation::Confirm(path.to_owned()));
    }

    fn accept_directory(&mut self, path: PathBuf) {
        if self.custom.browsing {
            self.return_to_import(Some(path));
            return;
        }
        self.remember_folder(&path);
        let save_error = if self.modal == Some(Modal::Projects) {
            None
        } else {
            self.projects.save_directory(&path).err()
        };
        if self.modal.is_some() {
            self.dismiss();
        }
        if self.projects.directory.as_ref() != Ok(&path) {
            self.projects.directory = Ok(path);
            self.projects.snapshot = None;
            self.clear_project_notice();
            self.projects.row_offset = 0;
            self.clear_feedback();
            self.draft.clear();
            self.rebuild_tools();
        }
        if let Some(error) = save_error {
            self.project_note(error, true);
        }
        self.load_project(false);
    }

    pub(super) fn show_folders(&mut self) {
        let executable = matches!(self.modal, Some(Modal::ShortcutSettings | Modal::Shortcuts));
        self.shortcuts.direct_path = self.modal == Some(Modal::Shortcuts);
        self.open(Modal::Folder);
        self.projects.picking_executable = executable;
        self.address.clear();
        self.focus = Some(Action::Address);
        let roots = folders::drive_roots();
        let fallback = roots[0].clone();
        self.projects.tree.reset(roots);
        let start = if executable {
            self.shortcuts
                .executable_path()
                .and_then(Path::parent)
                .map(Path::to_owned)
        } else {
            self.projects.last_folder.clone()
        };
        self.navigate(Navigation::Restore(start, fallback));
    }

    pub(super) fn finish_executable_picker(&mut self, path: Option<PathBuf>) {
        if let Some(path) = path {
            self.shortcuts.executable = path.to_string_lossy().into_owned();
            if self.shortcuts.direct_path {
                self.save_shortcut(false);
                return;
            }
        } else if self.shortcuts.direct_path {
            self.back_to_shortcuts();
            return;
        }
        self.open(Modal::ShortcutSettings);
        self.focus = Some(Action::LaunchExe);
        self.active_edit = self.focus;
    }

    pub(super) fn locate_address(&mut self) {
        let path = self.address_path().to_owned();
        if self.projects.picking_executable {
            self.navigate(Navigation::Executable(path));
        } else {
            self.locate_project_folder(&path);
        }
    }

    pub fn address_path(&self) -> &Path {
        Path::new(self.address.trim().trim_matches('"'))
    }

    pub(super) fn locate_project_folder(&mut self, path: &Path) {
        self.navigate(Navigation::Locate(path.to_owned()));
    }

    pub(super) fn cancel_navigation(&mut self) {
        self.projects.loader.cancel_target();
    }

    fn remember_folder(&mut self, path: &Path) {
        self.projects.last_folder = Some(path.to_owned());
        self.projects.loader.remember(path);
    }

    fn highlight_folder(&mut self, path: PathBuf, reveal: bool) {
        self.error.clear();
        if !self.projects.picking_executable {
            self.remember_folder(&path);
        }
        self.address = path.to_string_lossy().into_owned();
        self.projects.tree.select(path, reveal);
    }

    pub(super) fn select_folder_row(&mut self, id: usize) {
        if let Some(path) = self.projects.tree.path(id) {
            self.cancel_navigation();
            if self.projects.tree.is_executable(id) {
                self.error.clear();
                self.address = path.to_string_lossy().into_owned();
            } else {
                self.highlight_folder(path, false);
            }
        }
    }

    pub(super) fn toggle_folder_row(&mut self, id: usize) {
        let Some(path) = self.projects.tree.path(id) else {
            return;
        };
        self.cancel_navigation();
        if let Some(load) = self.projects.tree.toggle(&path) {
            self.start_folder_load(load);
        }
    }

    fn start_folder_load(&mut self, path: PathBuf) {
        self.folder_delay.start();
        if let Err(path) = self.projects.loader.read(
            path,
            self.projects.picking_executable,
            self.projects.folder_wake.clone(),
        ) {
            self.projects.tree.defer(path);
        }
    }

    pub fn receive_folders(&mut self) -> bool {
        let mut changed = false;
        let mut reindex = false;
        // Bound each turn. Every reply posts a wakeup, including those left for later.
        for _ in 0..8 {
            let Some(reply) = self.projects.loader.next() else {
                break;
            };
            changed = true;
            match reply {
                Response::Target(Ok(path), true) if self.projects.picking_executable => {
                    self.finish_executable_picker(Some(path))
                }
                Response::Target(Ok(path), true) => self.accept_directory(path),
                Response::Target(Err(error), _) if self.modal.is_none() => {
                    self.project_note(error, true)
                }
                Response::Target(Err(error), _) => self.error = error,
                Response::Target(Ok(path), false) => {
                    if !self.projects.tree_view {
                        self.overlay_scroll = 0;
                    }
                    let loads = self.projects.tree.expand_chain(&path);
                    self.highlight_folder(path, true);
                    for load in loads {
                        self.start_folder_load(load);
                    }
                    reindex = true;
                }
                Response::Children(path, result) => {
                    self.projects.tree.finish_load(&path, result);
                    reindex = true;
                }
            }
        }
        if reindex {
            let projects = &mut self.projects;
            projects.tree.resume(|path| {
                projects.loader.read(
                    path,
                    projects.picking_executable,
                    projects.folder_wake.clone(),
                )
            });
            self.projects.tree.rebuild();
        }
        changed
    }

    pub fn resolution(&self, i: usize) -> Resolution<'_> {
        let tool = &self.tools[i].id;
        if let Some(config) = self.projects.config()
            && let Ok(entries) = &config.resolved
        {
            if let Some(entry) = entries.get(tool) {
                return Resolution {
                    version: entry.version.as_deref(),
                    source: if entry.file == config.file {
                        VersionSource::Current
                    } else {
                        VersionSource::Parent
                    },
                    location: Some(entry.file.to_string_lossy()),
                    status: self.project_version_status(i, entry.version.as_deref()),
                };
            }
            if let Some(global) = self.global(i) {
                return Resolution {
                    version: global.version.as_deref(),
                    source: VersionSource::Global,
                    location: Some(Cow::Borrowed(&global.bin)),
                    status: if global.available {
                        VersionStatus::Installed
                    } else {
                        VersionStatus::Broken
                    },
                };
            }
        }
        Resolution {
            version: None,
            source: VersionSource::None,
            location: None,
            status: if self.projects.config().is_none()
                || self.projects.error().is_some()
                || self.globals_error.is_some()
                || self.local_loading
            {
                VersionStatus::Unavailable
            } else {
                VersionStatus::None
            },
        }
    }

    pub fn project_version_status(&self, i: usize, version: Option<&str>) -> VersionStatus {
        match version {
            None => VersionStatus::Invalid,
            Some(_) if self.inventory_error.is_some() || self.local_loading => {
                VersionStatus::Unavailable
            }
            Some(version) => match self.installation(i, version) {
                Some(row) if row.executable_exists => VersionStatus::Installed,
                Some(_) => VersionStatus::Broken,
                None if !self.tools[i].official() || self.has_legacy_rule(i) => {
                    VersionStatus::NoOfficial
                }
                None => VersionStatus::Missing,
            },
        }
    }

    pub fn own_project_entry(&self) -> Option<&Option<String>> {
        self.projects.config()?.own(&self.tools[self.tool].id)
    }

    pub fn project_choices(&self) -> Vec<String> {
        self.local[self.tool]
            .iter()
            .filter(|version| self.is_installed(self.tool, version))
            .cloned()
            .collect()
    }

    pub(super) fn reset_draft(&mut self) {
        let resolved = self.resolution(self.tool);
        self.draft = resolved
            .version
            .filter(|version| {
                resolved.status == VersionStatus::Installed
                    && self.is_installed(self.tool, version)
                    && (resolved.source != VersionSource::Global
                        || self.is_current(self.tool, version))
            })
            .unwrap_or_default()
            .to_owned();
    }

    pub fn can_save_project(&self) -> bool {
        self.projects.current_available()
            && !self.projects.busy()
            && !self.local_loading
            && self.is_installed(self.tool, &self.draft)
            && self.own_project_entry().and_then(Option::as_deref) != Some(&self.draft)
    }

    pub fn project_issues(&self) -> usize {
        self.projects
            .config()
            .and_then(|config| config.current.as_ref().ok())
            .into_iter()
            .flatten()
            .filter(|(tool, version)| {
                version.as_ref().is_none_or(|version| {
                    self.inventory
                        .get(*tool)
                        .and_then(|rows| rows.get(version))
                        .is_none_or(|row| !row.executable_exists)
                })
            })
            .count()
    }

    pub fn project_can_install(&self) -> bool {
        self.projects.current_available()
            && !self.projects.busy()
            && !self.local_loading
            && self.inventory_error.is_none()
            && self.task.is_none()
    }

    pub(super) fn change_project(&mut self, removing: bool) {
        if self.projects.busy()
            || if removing {
                self.own_project_entry().is_none()
            } else {
                !self.can_save_project()
            }
        {
            return;
        }
        let Ok(path) = self.projects.directory.clone() else {
            return;
        };
        let tool = self.tools[self.tool].id.clone();
        let version = self.draft.clone();
        let install = self.installation(self.tool, &version).cloned();
        let root = self.root.clone();
        let prefer_daemon = self.settings[1];
        let sender = self.sender.clone();
        self.projects.writing = true;
        self.project_delay.start();
        self.clear_project_notice();
        self.clear_inline(Action::Save);
        std::thread::spawn(move || {
            let result = if removing {
                project::remove(&path, &tool).map(|removed| {
                    if removed {
                        choose("Folder override removed", "已移除当前目录覆盖")
                    } else {
                        choose(
                            "This folder no longer has that override",
                            "当前目录已无此覆盖",
                        )
                    }
                    .into()
                })
            } else {
                root.and_then(|root| {
                    project::save(
                        &path,
                        &root,
                        &tool,
                        &version,
                        &install.expect("validated choice"),
                    )
                })
                .map(|()| {
                    format_message!(
                        "Project version saved · {tool} {version}",
                        "已保存项目版本 · {tool} {version}"
                    )
                })
            };
            let snapshot = project::read(&path, prefer_daemon, true);
            let _ = sender.send(WorkResult::Project(Reply::Write {
                result,
                snapshot,
                removing,
            }));
        });
    }

    pub(super) fn prepare_project_install(&mut self, single: bool) {
        if !self.project_can_install() {
            return;
        }
        let only = if single {
            let Some(entry) = self.own_project_entry() else {
                return;
            };
            Some((self.tools[self.tool].id.clone(), entry.clone()))
        } else {
            None
        };
        let (Ok(directory), Ok(root)) = (self.projects.directory.clone(), self.root.clone()) else {
            return;
        };
        self.projects.planning = true;
        self.project_delay.start();
        self.clear_project_notice();
        let sender = self.sender.clone();
        std::thread::spawn(move || {
            let plan = project::install_plan(
                &directory,
                &root,
                only.as_ref()
                    .map(|(tool, version)| (tool.as_str(), version.as_deref())),
            );
            let _ = sender.send(WorkResult::Project(Reply::Plan(plan)));
        });
    }

    pub(super) fn confirm_project_install(&mut self) {
        let Some(plan) = self.projects.plan.take() else {
            return;
        };
        let count = plan.entries.len();
        if let Err(error) = self.start_install_task(
            plan.into_requests(),
            if count == 1 {
                choose("Install project version", "安装项目版本")
            } else {
                choose("Install missing versions", "补齐当前目录")
            },
        ) {
            self.dismiss();
            self.project_note(error, true);
        }
    }

    pub fn project_note(&mut self, message: impl Into<String>, failed: bool) {
        let message = message.into();
        self.projects.notice = Some((message.clone(), failed));
        self.projects.notice_deadline = (!failed).then(|| Instant::now() + Duration::from_secs(5));
        self.logs.push(message);
        self.status_t = 0.;
    }

    pub(super) fn clear_project_notice(&mut self) {
        self.projects.notice = None;
        self.projects.notice_deadline = None;
    }

    pub fn project_diagnostic(&self) -> String {
        self.projects
            .notice
            .iter()
            .filter(|(_, failed)| *failed)
            .map(|(message, _)| message.as_str())
            .chain(self.projects.error())
            .chain(self.inventory_error.as_deref())
            .chain(self.globals_error.as_deref())
            .collect::<Vec<_>>()
            .join("\n\n")
    }

    /// Tools with a version come first, so unused ones do not push them out of view.
    pub fn project_tools(&self) -> Vec<usize> {
        let mut order: Vec<_> = (0..self.tools.len()).collect();
        order.sort_by_key(|&i| self.resolution(i).source == VersionSource::None);
        order
    }

    pub fn reveal_project_tool(&mut self, tool: usize) {
        let Some(index) = self.project_tools().iter().position(|&i| i == tool) else {
            return;
        };
        self.projects.row_offset = self
            .projects
            .row_offset
            .min(index)
            .max((index + 1).saturating_sub(self.projects.visible_rows));
    }
}
