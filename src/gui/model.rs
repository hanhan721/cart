pub use super::links::PathId;
use super::{links::Links, paint::R, tool_labels};
use cart::gui_service::{
    self as service, GlobalSelection, LocalInstallation, LocalInventory, LocalSnapshot,
    OfficialPackage, RefreshReport, ReleaseCatalog,
};
use cart::{choose, format_message};
pub use folders::FolderPlaceholder;
use std::{
    collections::{BTreeMap, BTreeSet, HashMap},
    path::PathBuf,
    sync::mpsc::{self, Receiver, Sender},
    time::{Duration, Instant},
};
#[path = "folders.rs"]
mod folders;
#[path = "install.rs"]
mod install;
#[path = "project.rs"]
mod project;
#[path = "project_launch.rs"]
mod project_launch;
#[path = "settings.rs"]
mod settings;
#[path = "updates.rs"]
mod updates;
pub use install::InstallConfirmation;
use install::TaskView;
pub use project::{VersionSource, VersionStatus, startup_directory};
use service::project_launch::Target as LaunchTarget;
use service::settings as settings_service;
pub use settings_service::Language;
#[path = "custom.rs"]
mod custom;
pub use custom::{Dialog, Field, Manage};
pub use tool_labels::BUILTIN_COUNT;
/// Height of one row of home cards, including the gap below it.
pub const HOME_ROW: usize = 166;
#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug)]
pub enum ToolFilter {
    All,
    Builtin,
    Custom,
}
pub fn global_hint() -> &'static str {
    choose(
        "Sets user environment variables. Project settings take priority.",
        "写入当前账户的环境变量，项目配置优先。",
    )
}
pub fn setting_name(index: usize) -> &'static str {
    match index {
        0 => choose("PowerShell auto-switching", "PowerShell 自动切换"),
        _ => choose("Background cache", "后台加速"),
    }
}
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Page {
    Home,
    Detail,
    Project,
    Settings,
}
#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug)]
pub enum Action {
    Home,
    Project,
    Settings,
    Min,
    Max,
    Close,
    Refresh,
    RefreshOfficial,
    Filter(ToolFilter),
    FindTool,
    ClearFind,
    Pick,
    Tool(usize),
    Quick(usize),
    RestoreDefault,
    Back,
    Import,
    Local,
    Official,
    Search,
    Exact,
    Clear,
    Install(usize, u64),
    Info(usize, u64),
    Global(usize, u64),
    Uninstall,
    GlobalHelp(Option<usize>),
    Log,
    Cancel,
    Ok,
    Expand,
    PathLink(PathId),
    UndoGlobal,
    SetLanguage(Language),
    Toggle(usize),
    Rules,
    Shims,
    SettingsDetails,
    CheckCartUpdates,
    ToggleCartUpdates,
    OpenCartRelease,
    SkipCartRelease,
    DismissCartRelease,
    Diagnose,
    Manage(Manage),
    Field(Field),
    ProjectTool(usize),
    ProjectFix(usize),
    Ancestor(usize),
    Drives,
    FolderView,
    EnterFolder(usize),
    Draft,
    Choice(usize),
    RemoveSavedProject(usize),
    Save,
    Remove,
    Folder,
    Projects,
    LaunchPicker,
    LaunchLast,
    LaunchTarget(LaunchTarget),
    LaunchEdit(LaunchTarget),
    LaunchDetails(LaunchTarget),
    LaunchRemove(LaunchTarget),
    LaunchConfirmRemove(LaunchTarget),
    LaunchKeep,
    LaunchRestore,
    LaunchAdd,
    LaunchDetect,
    LaunchName,
    LaunchExe,
    LaunchArguments,
    LaunchBrowse,
    LaunchReset,
    FolderRow(usize),
    FolderToggle(usize),
    InstallProject,
    InstallProjectAll,
    ProjectOfficial,
    ProjectSource,
    ProjectDiagnostic,
    CopyProjectDiagnostic,
    Locate,
    Address,
    Zip,
    Version,
    Hash,
    Overwrite,
    ScrollUp,
    ScrollDown,
}
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Modal {
    Manage(Dialog),
    Quick,
    Pick,
    Install,
    InstallProgress,
    InstallError,
    Info,
    Uninstall,
    SetGlobal { allow_undo: bool },
    UndoGlobal,
    Import,
    Log,
    Rules,
    SettingsReport,
    Folder,
    Projects,
    Shortcuts,
    ShortcutSettings,
    Draft,
    Remove,
    ProjectInstall,
    ProjectDiagnostic,
}
pub struct Scrollbar {
    pub track: R,
    pub thumb: R,
    pub max_offset: usize,
}
impl Scrollbar {
    pub fn offset_at(&self, y: f32, grab: f32) -> usize {
        let fraction = (y - self.track.y - grab) / (self.track.h - self.thumb.h);
        (fraction.clamp(0., 1.) * self.max_offset as f32).round() as usize
    }
}

// Keep controls locked immediately, but only draw progress for sustained work.
#[derive(Default)]
pub struct LoadingDelay(Option<Instant>);
impl LoadingDelay {
    fn start(&mut self) {
        self.0 = Some(Instant::now() + Duration::from_millis(200));
    }
    pub fn elapsed(&self) -> bool {
        self.0.is_none()
    }
    fn poll(&mut self, busy: bool, now: Instant) -> bool {
        if !busy || self.0.is_some_and(|deadline| now >= deadline) {
            return self.0.take().is_some() && busy;
        }
        false
    }
}

#[derive(Default)]
pub struct CatalogState {
    pub delay: LoadingDelay,
    pub data: ReleaseCatalog,
    pub work: Option<CatalogWork>,
    pub refresh_error: Option<String>,
}

#[derive(PartialEq, Eq, Clone, Copy)]
pub enum CatalogWork {
    Read,
    Refresh,
}

enum LocalUpdate {
    Background,
    Refresh,
    Global(String),
    Installed(String),
    Uninstalled {
        message: String,
        warning: Option<String>,
    },
}

enum WorkResult {
    Local(LocalSnapshot, LocalUpdate),
    GlobalError(String),
    Cached(usize, ReleaseCatalog),
    Refreshed(usize, RefreshReport),
    Project(project::Reply),
    Shortcut(project_launch::Reply),
    Settings(settings::Reply),
    CartUpdate(updates::Reply),
    UninstallPreview {
        tool: String,
        version: String,
        result: Result<service::UninstallPreview, String>,
    },
    UninstallFinished(Result<Option<String>, String>),
}

#[derive(Default)]
struct VersionView {
    focus: Option<String>,
    origin: Option<String>,
    top: Option<String>,
}

pub struct App {
    pub page: Page,
    pub detail_from_project: bool,
    pub modal: Option<Modal>,
    pub tool: usize,
    pub tools: Vec<tool_labels::Tool>,
    pub local: Vec<Vec<String>>,
    pub tool_filter: ToolFilter,
    pub tool_query: String,
    /// Pixel offset of the home cards; the view reports the grid it laid out.
    pub home_scroll: usize,
    pub home_columns: usize,
    pub home_view: usize,
    /// The sidebar only shows icons.
    pub rail: bool,
    pub custom: custom::State,
    pub root: Result<PathBuf, String>,
    inventory: LocalInventory,
    globals: BTreeMap<String, GlobalSelection>,
    pub inventory_error: Option<String>,
    pub globals_error: Option<String>,
    pub local_loading: bool,
    pub local_delay: LoadingDelay,
    pub global_delay: LoadingDelay,
    pub settings_delay: LoadingDelay,
    pub project_delay: LoadingDelay,
    pub folder_delay: LoadingDelay,
    pub install_delay: LoadingDelay,
    pub global_work: bool,
    catalogs: [CatalogState; BUILTIN_COUNT],
    messages: Receiver<WorkResult>,
    sender: Sender<WorkResult>,
    rows_revision: u64,
    pub official: bool,
    pub filter: String,
    pub exact: bool,
    pub selected: String,
    pub selected_package: Option<OfficialPackage>,
    pub env_preview: Option<service::EnvironmentPreview>,
    pub selected_installation: Option<LocalInstallation>,
    pub uninstall_preview: Option<service::UninstallPreview>,
    pub uninstall_loading: bool,
    pub uninstall_working: bool,
    pub uninstall_delay: LoadingDelay,
    selected_global_bin: Option<String>,
    previous_default: Option<(String, Option<String>)>,
    pub projects: project::Projects,
    pub shortcuts: project_launch::Shortcuts,
    pub draft: String,
    pub address: String,
    pub tree_t: f32,
    pub settings: [bool; 2],
    pub settings_status: Option<Result<settings_service::Status, String>>,
    pub settings_work: bool,
    pub settings_writing: bool,
    settings_reload: bool,
    pub rules_changed: bool,
    pub rules: Option<settings_service::RulesFile>,
    pub rule_edit: String,
    pub settings_report: Vec<String>,
    pub settings_report_title: String,
    pub updates: updates::Updates,
    pub zip: PathBuf,
    pub import_version: String,
    pub hash: String,
    pub overwrite: bool,
    pub task: Option<TaskView>,
    pub close_after_task: bool,
    install_feedback: Option<(Vec<service::install::Item>, Instant)>,
    pub error: String,
    pub expanded: bool,
    pub links: Links,
    pub status: String,
    pub status_failed: bool,
    status_until: Option<Instant>,
    inline_until: HashMap<Action, Instant>,
    pub logs: Vec<String>,
    pub hits: Vec<(Action, R)>,
    pub focus: Option<Action>,
    pub origin: Option<Action>,
    origin_keyboard: bool,
    pub hover: Option<Action>,
    pub pressed: Option<Action>,
    pub keyboard: bool,
    pub hover_anim: HashMap<Action, f32>,
    pub press_anim: HashMap<Action, f32>,
    pub switches: [f32; 2],
    pub scroll: usize,
    pub version_rows: usize,
    pub page_scrollbar: Option<Scrollbar>,
    pub overlay_scrollbar: Option<Scrollbar>,
    pub overlay_scroll: usize,
    pub overlay_max_scroll: usize,
    pub edit: Option<(Action, R)>,
    pub active_edit: Option<Action>,
    pub start: Instant,
    pub motion: bool,
    pub tab_t: f32,

    pub status_t: f32,
    pub title_h: f32,
}
impl App {
    pub fn new(
        root: Result<PathBuf, String>,
        directory: Result<PathBuf, String>,
        explicit: bool,
    ) -> Self {
        let tools = tool_labels::built_in_tools();
        let (sender, messages) = mpsc::channel();
        Self {
            page: if explicit { Page::Project } else { Page::Home },
            detail_from_project: false,
            modal: None,
            tool: 0,
            local: vec![Vec::new(); tools.len()],
            tools,
            tool_filter: ToolFilter::All,
            tool_query: String::new(),
            home_scroll: 0,
            home_columns: 2,
            home_view: 400,
            rail: false,
            custom: Default::default(),
            root,
            inventory: BTreeMap::new(),
            globals: BTreeMap::new(),
            inventory_error: None,
            globals_error: None,
            local_loading: false,
            local_delay: LoadingDelay::default(),
            global_delay: LoadingDelay::default(),
            settings_delay: LoadingDelay::default(),
            project_delay: LoadingDelay::default(),
            folder_delay: LoadingDelay::default(),
            install_delay: LoadingDelay::default(),
            global_work: false,
            catalogs: Default::default(),
            messages,
            sender,
            rows_revision: 0,
            official: false,
            filter: String::new(),
            exact: false,
            selected: String::new(),
            selected_package: None,
            env_preview: None,
            selected_installation: None,
            uninstall_preview: None,
            uninstall_loading: false,
            uninstall_working: false,
            uninstall_delay: LoadingDelay::default(),
            selected_global_bin: None,
            previous_default: None,
            projects: project::Projects::new(directory),
            shortcuts: project_launch::Shortcuts::default(),
            draft: String::new(),
            address: String::new(),
            tree_t: 1.,
            settings: [false; 2],
            settings_status: None,
            settings_work: false,
            settings_writing: false,
            settings_reload: false,
            rules_changed: false,
            rules: None,
            rule_edit: String::new(),
            settings_report: Vec::new(),
            settings_report_title: String::new(),
            updates: Default::default(),
            zip: PathBuf::new(),
            import_version: String::new(),
            hash: String::new(),
            overwrite: false,
            task: None,
            close_after_task: false,
            install_feedback: None,
            error: String::new(),
            expanded: false,
            links: Links::default(),
            status: String::new(),
            status_failed: false,
            status_until: None,
            inline_until: HashMap::new(),
            logs: vec![],
            hits: vec![],
            focus: Some(if explicit {
                Action::Project
            } else {
                Action::Tool(0)
            }),
            origin: None,
            origin_keyboard: false,
            hover: None,
            pressed: None,
            keyboard: false,
            hover_anim: HashMap::new(),
            press_anim: HashMap::new(),
            switches: [0.; 2],
            scroll: 0,
            version_rows: 1,
            page_scrollbar: None,
            overlay_scrollbar: None,
            overlay_scroll: 0,
            overlay_max_scroll: 0,
            edit: None,
            active_edit: None,
            start: Instant::now(),
            motion: true,
            tab_t: 1.,
            status_t: 1.,
            title_h: 51.,
        }
    }
    pub fn start(&mut self, explicit: bool) {
        self.initialize_saved_projects(explicit);
        self.load_local(LocalUpdate::Background);
        self.load_settings();
        self.check_cart_updates(false);
        self.read_catalogs();
        if self.page == Page::Project {
            self.initialize_shortcuts();
            self.load_project(false);
        }
    }

    fn load_local(&mut self, update: LocalUpdate) {
        if self.local_loading || self.global_work || self.uninstall_working {
            return;
        }
        self.local_loading = true;
        self.local_delay.start();
        let root = self.root.clone();
        let daemon = self.settings[1];
        let sender = self.sender.clone();
        std::thread::spawn(move || {
            let snapshot =
                service::local_snapshot(root.as_deref().map_err(String::as_str), daemon, true);
            let _ = sender.send(WorkResult::Local(snapshot, update));
        });
    }

    fn read_catalogs(&mut self) {
        for tool in 0..self.catalogs.len() {
            self.load_catalog(tool, CatalogWork::Read);
        }
    }

    fn load_catalog(&mut self, tool: usize, work: CatalogWork) {
        let Some(entry) = self.tools.get(tool) else {
            return;
        };
        let Some(tool) = entry.builtin else {
            return;
        };
        let (Some(state), Ok(root)) = (self.catalogs.get_mut(tool), &self.root) else {
            return;
        };
        if state.work.is_some() {
            return;
        }
        state.work = Some(work);
        state.delay.start();
        let root = root.clone();
        let name = entry.id.clone();
        let sender = self.sender.clone();
        std::thread::spawn(move || {
            let message = match work {
                CatalogWork::Read => {
                    WorkResult::Cached(tool, service::cached_official_releases(&root, &name))
                }
                CatalogWork::Refresh => {
                    WorkResult::Refreshed(tool, service::refresh_official_releases(&root, &name))
                }
            };
            let _ = sender.send(message);
        });
    }

    pub fn work_pending(&self) -> bool {
        self.local_loading
            || !self.folder_delay.elapsed()
            || self.settings_work
            || self.updates.checking
            || self.updates.saving
            || self.shortcuts.working
            || self.global_work
            || self.uninstall_loading
            || self.uninstall_working
            || self.task.is_some()
            || self.projects.busy()
            || self.catalogs.iter().any(|catalog| catalog.work.is_some())
    }

    pub fn receive_work(&mut self) -> bool {
        let mut changed = false;
        while let Ok(result) = self.messages.try_recv() {
            changed = true;
            match result {
                WorkResult::Local(snapshot, update) => {
                    let global_work = matches!(update, LocalUpdate::Global(_));
                    let previous = if global_work {
                        self.previous_default.take()
                    } else {
                        None
                    };
                    self.local_loading = false;
                    self.global_work = false;
                    if global_work
                        && matches!(
                            self.modal,
                            Some(Modal::SetGlobal { .. } | Modal::UndoGlobal)
                        )
                    {
                        self.dismiss();
                    }
                    self.update_local(snapshot);
                    let errors: Vec<_> =
                        [self.inventory_error.as_ref(), self.globals_error.as_ref()]
                            .into_iter()
                            .flatten()
                            .cloned()
                            .collect();
                    match update {
                        LocalUpdate::Global(message) => {
                            let status = if errors.is_empty() {
                                message
                            } else {
                                format!("{message} · {}", errors.join(choose(" · ", "；")))
                            };
                            self.feedback(status, !errors.is_empty());
                            if self.is_current(self.tool, &self.selected) {
                                self.previous_default = previous;
                            }
                        }
                        LocalUpdate::Refresh if errors.is_empty() => {
                            self.logs
                                .push(choose("Local tools refreshed", "已刷新本机工具").into());
                        }
                        LocalUpdate::Refresh => {
                            self.feedback(errors.join(choose(" · ", "；")), true)
                        }
                        LocalUpdate::Installed(message) => {
                            if !errors.is_empty() {
                                self.feedback(
                                    format!("{message} · {}", errors.join(choose(" · ", "；"))),
                                    true,
                                );
                            } else if self.install_result_visible() {
                                self.logs.push(message);
                            } else {
                                self.note(message);
                            }
                        }
                        LocalUpdate::Uninstalled { message, warning } => {
                            let warnings: Vec<_> = warning.into_iter().chain(errors).collect();
                            if !warnings.is_empty() {
                                self.feedback(format!("{message}\n{}", warnings.join("\n")), true);
                            } else {
                                self.note(message);
                            }
                        }
                        LocalUpdate::Background => self.logs.extend(errors),
                    }
                }
                WorkResult::GlobalError(error) => {
                    self.previous_default = None;
                    self.global_work = false;
                    if self.modal.is_some() {
                        self.error.clone_from(&error);
                        self.logs.push(error);
                    } else {
                        self.feedback(error, true);
                    }
                }
                WorkResult::Cached(tool, data) => self.update_catalog(tool, data),
                WorkResult::Project(reply) => self.receive_project(reply),
                WorkResult::Shortcut(reply) => self.receive_shortcut(reply),
                WorkResult::Settings(reply) => self.receive_settings(reply),
                WorkResult::CartUpdate(reply) => self.receive_cart_update(reply),
                WorkResult::UninstallPreview {
                    tool,
                    version,
                    result,
                } => {
                    self.uninstall_loading = false;
                    if self.modal == Some(Modal::Uninstall)
                        && self.tools[self.tool].id == tool
                        && self.selected == version
                    {
                        match result {
                            Ok(preview) => self.uninstall_preview = Some(preview),
                            Err(error) => {
                                self.logs.push(format_message!(
                                    "Uninstall check failed · {error}",
                                    "卸载检查失败 · {error}"
                                ));
                                self.error = error;
                            }
                        }
                    }
                }
                WorkResult::UninstallFinished(result) => {
                    self.uninstall_working = false;
                    match result {
                        Ok(warning) => {
                            let tool = self.tools[self.tool].name.clone();
                            let version = self.selected.clone();
                            let message = if self
                                .uninstall_preview
                                .as_ref()
                                .is_some_and(|p| p.cleanup_only)
                            {
                                format_message!(
                                    "Retried uninstall cleanup for {tool} {version}",
                                    "已重试 {tool} {version} 的卸载清理"
                                )
                            } else {
                                format_message!(
                                    "Uninstalled {tool} {version}",
                                    "已卸载 {tool} {version}"
                                )
                            };
                            self.dismiss();
                            self.load_local(LocalUpdate::Uninstalled { message, warning });
                        }
                        Err(error) => {
                            self.logs.push(format_message!(
                                "Uninstall failed · {error}",
                                "卸载失败 · {error}"
                            ));
                            self.error = error;
                        }
                    }
                }
                WorkResult::Refreshed(tool, mut report) => {
                    let name = self.tools[tool].name.clone();
                    let failed = !report.failures.is_empty();
                    if failed && report.updated_sections == 0 && report.catalog.cached_sections == 0
                    {
                        let previous = std::mem::take(&mut self.catalogs[tool].data);
                        if previous.cached_sections > 0 {
                            report.catalog.cached_sections = previous.cached_sections;
                            report.catalog.oldest_age_minutes = previous.oldest_age_minutes;
                            report.catalog.oldest_fetched_at = previous.oldest_fetched_at;
                            report.catalog.packages = previous.packages;
                        }
                    }
                    let status = match (report.updated_sections, report.write_failures) {
                        _ if !failed => choose("Official releases refreshed", "官方版本已刷新"),
                        (0, 0) if report.catalog.cached_sections == 0 => {
                            choose("Refresh failed", "刷新失败")
                        }
                        (0, 0) => choose(
                            "Refresh failed · Using cached releases",
                            "刷新失败 · 使用已有缓存",
                        ),
                        (0, _) if report.catalog.cached_sections == 0 => choose(
                            "Refresh failed · Cannot write to shared cache",
                            "刷新失败 · 无法写入共享缓存",
                        ),
                        (0, _) => choose(
                            "Cannot write to shared cache · Using cached releases",
                            "无法写入共享缓存 · 使用已有缓存",
                        ),
                        (_, 0) => choose("Some series failed to refresh", "部分系列刷新失败"),
                        _ => choose(
                            "Some series failed to refresh · Cannot write to shared cache",
                            "部分系列刷新失败 · 共享缓存写入失败",
                        ),
                    }
                    .to_owned();
                    let mut feedback = format!("{name} · {status}");
                    if let Some(error) = report.failures.first() {
                        feedback.push_str(&format!(" · {error}"));
                        self.logs.extend(
                            report
                                .failures
                                .iter()
                                .skip(1)
                                .map(|error| format!("{name} · {error}")),
                        );
                    }
                    self.catalogs[tool].refresh_error = failed.then_some(status);
                    self.update_catalog(tool, report.catalog);
                    if failed && !(self.page == Page::Detail && self.official && self.tool == tool)
                    {
                        self.feedback(feedback, true);
                    } else {
                        self.logs.push(feedback);
                    }
                }
            }
        }
        changed |= self.receive_install();
        let now = Instant::now();
        changed |= self.install_delay.poll(self.task.is_some(), now);
        changed |= self.local_delay.poll(self.local_loading, now);
        changed |= self.settings_delay.poll(self.settings_work, now);
        changed |= self.global_delay.poll(self.global_work, now);
        changed |= self
            .uninstall_delay
            .poll(self.uninstall_loading || self.uninstall_working, now);
        changed |= self.project_delay.poll(self.projects.busy(), now);
        changed |= self.folder_delay.poll(
            self.modal == Some(Modal::Folder)
                && (self.projects.navigating() || self.projects.tree.pending > 0),
            now,
        );
        for state in &mut self.catalogs {
            changed |= state.delay.poll(state.work.is_some(), now);
        }
        changed
    }

    fn update_local(&mut self, snapshot: LocalSnapshot) {
        self.inventory_error = snapshot.inventory.as_ref().err().map(|error| {
            format_message!(
                "Cannot read local tools · {error}",
                "无法读取本机清单 · {error}"
            )
        });
        self.globals_error = snapshot.globals.as_ref().err().map(|error| {
            format_message!(
                "Cannot read global defaults · {error}",
                "无法读取全局选择 · {error}"
            )
        });
        self.custom.catalog = snapshot.custom;
        self.inventory = snapshot.inventory.unwrap_or_default();
        self.globals = snapshot.globals.unwrap_or_default();
        self.rebuild_tools();
        self.after_custom_refresh();
        if self.page == Page::Project && !self.project_choices().contains(&self.draft) {
            self.reset_draft();
        }
    }

    fn rebuild_tools(&mut self) {
        let view = self.capture_versions();
        let current = self.tools[self.tool].id.clone();
        let stable_action = |action: Option<Action>| match action {
            Some(Action::Tool(i) | Action::Quick(i) | Action::ProjectTool(i)) => {
                self.tools.get(i).map(|tool| tool.id.clone())
            }
            _ => None,
        };
        let focused = stable_action(self.focus);
        let origin = stable_action(self.origin);
        let mut names: BTreeSet<_> = self
            .inventory
            .keys()
            .chain(self.globals.keys())
            .cloned()
            .collect();
        if self.page == Page::Detail {
            names.insert(current.clone());
        }
        if self.page == Page::Project
            && let Some(config) = self.projects.config()
        {
            if let Ok(current) = &config.current {
                names.extend(current.keys().cloned());
            }
            if let Ok(resolved) = &config.resolved {
                names.extend(resolved.keys().cloned());
            }
        }
        self.tools = tool_labels::built_in_tools();
        for tool in &mut self.tools {
            names.remove(&tool.id);
            if self.custom.catalog.legacy_builtins.contains(&tool.id)
                && let Some(rule) = self.custom.catalog.rules.get(&tool.id)
            {
                tool.name.clone_from(&rule.display_name);
                tool.icon.clone_from(&rule.icon);
                tool.shim = rule.shim;
            }
        }
        self.tools.extend(
            names
                .into_iter()
                .filter(|id| self.page != Page::Home || self.inventory.contains_key(id))
                .map(|id| {
                    tool_labels::Tool::custom(id.clone(), self.custom.catalog.rules.get(&id))
                }),
        );
        self.local = self
            .tools
            .iter()
            .map(|tool| {
                let mut versions: Vec<_> = self
                    .inventory
                    .get(&tool.id)
                    .into_iter()
                    .flat_map(|versions| versions.keys().cloned())
                    .collect();
                versions.sort_by_cached_key(|v| std::cmp::Reverse(service::version_parts(v)));
                versions
            })
            .collect();
        self.tool = self
            .tools
            .iter()
            .position(|tool| tool.id == current)
            .unwrap_or(0);
        let remap = |action, name: Option<String>| {
            let Some(name) = name else { return action };
            let project = matches!(action, Some(Action::ProjectTool(_)));
            Some(self.tools.iter().position(|tool| tool.id == name).map_or(
                if project {
                    Action::ProjectTool(self.tool)
                } else {
                    Action::Refresh
                },
                match action {
                    Some(Action::ProjectTool(_)) => Action::ProjectTool,
                    Some(Action::Quick(_)) => Action::Quick,
                    _ => Action::Tool,
                },
            ))
        };
        self.focus = remap(self.focus, focused);
        self.origin = remap(self.origin, origin);
        if self.page == Page::Home {
            let focus = if self.modal.is_some() {
                self.origin
            } else {
                self.focus
            };
            if let Some(Action::Tool(i) | Action::Quick(i)) = focus {
                if self.keyboard || self.modal.is_some() {
                    self.reveal_home_tool(i);
                } else {
                    // Installed tools move to the front; do not leave focus out of sight.
                    let order = self.home_tools();
                    let first = self.home_scroll.div_ceil(HOME_ROW);
                    let rows = first..(self.home_scroll + self.home_view) / HOME_ROW;
                    if !order
                        .iter()
                        .position(|&tool| tool == i)
                        .is_some_and(|slot| rows.contains(&(slot / self.home_columns)))
                    {
                        self.focus = order
                            .get(first * self.home_columns)
                            .copied()
                            .map(Action::Tool);
                    }
                }
            }
        }
        if self.page == Page::Project
            && let Some(Action::ProjectTool(i)) = self.focus
        {
            self.reveal_project_tool(i);
        }
        self.restore_versions(view);
    }

    fn update_catalog(&mut self, tool: usize, data: ReleaseCatalog) {
        let view = (self.page == Page::Detail
            && self.official
            && self.tool == tool
            && self.catalogs[tool].data.packages != data.packages)
            .then(|| self.capture_versions());
        for error in &data.read_errors {
            self.logs.push(format_message!(
                "{} · Cannot read release cache · {error}",
                "{} · 无法读取版本缓存 · {error}",
                self.tools[tool].name
            ));
        }
        self.catalogs[tool].data = data;
        self.catalogs[tool].work = None;
        if let Some(view) = view {
            self.restore_versions(view);
        }
    }

    /// Tools shown on the home page, installed ones first.
    pub fn home_tools(&self) -> Vec<usize> {
        let query = self.tool_query.to_lowercase();
        let mut order: Vec<_> = (0..self.tools.len())
            .filter(|&i| match self.tool_filter {
                ToolFilter::All => true,
                ToolFilter::Builtin => self.tools[i].official(),
                ToolFilter::Custom => !self.tools[i].official(),
            })
            .filter(|&i| {
                let tool = &self.tools[i];
                let names = format!("{} {} {}", tool.id, tool.name, tool.aliases()).to_lowercase();
                query.split_whitespace().all(|word| {
                    names.contains(word) || self.local[i].iter().any(|v| v.starts_with(word))
                })
            })
            .collect();
        order.sort_by_key(|&i| !self.has_installed_versions(i));
        order
    }

    /// Local versions named by the search text, such as "21" or "java 17".
    pub fn found_versions(&self, tool: usize) -> Vec<&str> {
        self.local[tool]
            .iter()
            .map(String::as_str)
            .filter(|version| {
                self.tool_query.split_whitespace().any(|word| {
                    word.starts_with(|c: char| c.is_ascii_digit()) && version.starts_with(word)
                })
            })
            .collect()
    }

    pub fn has_installed_versions(&self, tool: usize) -> bool {
        self.local[tool].iter().any(|v| self.is_installed(tool, v))
    }

    pub fn reveal_home_tool(&mut self, tool: usize) {
        if let Some(slot) = self.home_tools().iter().position(|&i| i == tool) {
            let top = slot / self.home_columns * HOME_ROW;
            self.home_scroll = self
                .home_scroll
                .min(top)
                .max((top + HOME_ROW).saturating_sub(self.home_view));
        }
    }

    /// Scroll position of the current page: pixels on the home page, rows elsewhere.
    pub fn page_offset(&mut self) -> &mut usize {
        match self.page {
            Page::Home => &mut self.home_scroll,
            Page::Project => &mut self.projects.row_offset,
            _ => &mut self.scroll,
        }
    }

    pub fn tooltip_text(&self, action: Action) -> Option<String> {
        match action {
            Action::GlobalHelp(_) => Some(global_hint().into()),
            Action::Quick(i) if self.global(i).is_some() => Some(format!(
                "{} · {}",
                VersionSource::Global.label(),
                global_hint()
            )),
            Action::Home | Action::Project | Action::Log | Action::Settings if self.rail => {
                Some(self.control_name(action))
            }
            _ => None,
        }
    }

    pub fn legacy_builtin(&self, i: usize) -> bool {
        self.custom
            .catalog
            .legacy_builtins
            .contains(&self.tools[i].id)
    }

    pub fn has_legacy_rule(&self, i: usize) -> bool {
        self.legacy_builtin(i) && self.custom.catalog.rules.contains_key(&self.tools[i].id)
    }

    pub fn global(&self, tool: usize) -> Option<&GlobalSelection> {
        self.globals.get(&self.tools[tool].id)
    }

    pub fn global_label(&self, tool: usize) -> String {
        let Some(selection) = self.global(tool) else {
            return if self.globals_error.is_some() {
                choose("Read failed", "读取失败")
            } else {
                choose("Not set", "未设置")
            }
            .into();
        };
        let version = selection.version.as_deref().unwrap_or("");
        if !selection.available {
            return if version.is_empty() {
                choose("Unavailable", "已失效").into()
            } else {
                format_message!("{version} · Unavailable", "{version} · 失效")
            };
        }
        if self.inventory_error.is_none() && !self.is_current(tool, version) {
            return format_message!("{version} · External", "{version} · 外部");
        }
        version.into()
    }

    pub fn installation(&self, tool: usize, version: &str) -> Option<&LocalInstallation> {
        self.inventory.get(&self.tools[tool].id)?.get(version)
    }

    pub fn is_installed(&self, tool: usize, version: &str) -> bool {
        self.installation(tool, version)
            .is_some_and(|row| row.executable_exists)
    }

    pub fn is_current(&self, tool: usize, version: &str) -> bool {
        self.global(tool)
            .zip(self.installation(tool, version))
            .is_some_and(|(global, row)| global.uses(row))
    }

    pub fn catalog(&self) -> Option<&CatalogState> {
        self.catalogs.get(self.tools[self.tool].builtin?)
    }

    fn shown_packages(&self) -> impl Iterator<Item = &OfficialPackage> {
        self.catalog()
            .into_iter()
            .flat_map(|state| &state.data.packages)
            .filter(|package| {
                let filter = self.filter.trim();
                filter.is_empty()
                    || if self.exact {
                        package.version() == filter
                    } else {
                        package.version().starts_with(filter)
                    }
            })
    }

    pub fn versions(&self) -> Vec<String> {
        if self.official {
            self.shown_packages()
                .map(|package| package.version().to_owned())
                .collect()
        } else {
            self.local[self.tool].clone()
        }
    }

    pub fn row_action(&self, index: usize) -> Action {
        if self.official {
            Action::Install(index, self.rows_revision)
        } else {
            Action::Info(index, self.rows_revision)
        }
    }

    pub fn global_action(&self, index: usize) -> Action {
        Action::Global(index, self.rows_revision)
    }

    pub fn row_index(&self, action: Action) -> Option<usize> {
        match action {
            Action::Install(i, revision)
            | Action::Info(i, revision)
            | Action::Global(i, revision)
                if revision == self.rows_revision =>
            {
                Some(i)
            }
            _ => None,
        }
    }

    fn capture_versions(&self) -> VersionView {
        if self.page != Page::Detail {
            return VersionView::default();
        }
        let versions = self.versions();
        let version = |action| {
            self.row_index(action)
                .and_then(|i| versions.get(i).cloned())
        };
        VersionView {
            focus: self.focus.and_then(version),
            origin: self.origin.and_then(version),
            top: versions.get(self.scroll).cloned(),
        }
    }

    fn restore_versions(&mut self, view: VersionView) {
        self.rows_revision += 1;
        if self.page != Page::Detail {
            return;
        }
        let versions = self.versions();
        let find = |v: String| versions.iter().position(|version| *version == v);
        let tab = if self.official {
            Action::Official
        } else {
            Action::Local
        };
        let focused_action = |old, version, this: &Self| {
            find(version).map_or(tab, |index| {
                if matches!(old, Some(Action::Global(..)))
                    && !this.is_current(this.tool, &versions[index])
                {
                    this.global_action(index)
                } else {
                    this.row_action(index)
                }
            })
        };
        if let Some(version) = view.focus {
            self.focus = Some(focused_action(self.focus, version, self));
        }
        if let Some(version) = view.origin {
            self.origin = Some(focused_action(self.origin, version, self));
        }
        if let Some(index) = view.top.and_then(find) {
            self.scroll = index;
        }
    }
    pub fn reveal_version(&mut self, index: usize) {
        self.scroll = self
            .scroll
            .min(index)
            .max((index + 1).saturating_sub(self.version_rows));
    }
    pub fn show_inline(&mut self, action: Action, duration: Duration) {
        self.inline_until.insert(action, Instant::now() + duration);
    }
    pub fn showing_inline(&self, action: Action) -> bool {
        self.inline_until.contains_key(&action)
    }
    pub fn clear_inline(&mut self, action: Action) {
        self.inline_until.remove(&action);
    }
    pub fn note(&mut self, s: impl Into<String>) {
        self.feedback(s, false);
    }
    pub fn feedback(&mut self, s: impl Into<String>, failed: bool) {
        self.status_failed = failed;
        self.previous_default = None;
        self.status = s.into();
        self.logs.push(self.status.clone());
        self.status_until = Some(Instant::now() + Duration::from_secs(5));
        self.status_t = 0.;
    }
    pub fn can_restore_default(&self) -> bool {
        self.previous_default
            .as_ref()
            .is_some_and(|(tool, _)| tool == &self.tools[self.tool].id)
            && self.status_until.is_some()
            && !self.global_work
            && !self.local_loading
    }
    pub fn just_saved(&self) -> bool {
        self.showing_inline(Action::Save)
    }
    pub fn project_picker_action(&self, index: usize) -> Action {
        if self.tool == index {
            Action::Draft
        } else {
            Action::ProjectTool(index)
        }
    }
    pub fn feedback_deadline(&self) -> Option<Instant> {
        self.status_until
            .into_iter()
            .chain(self.inline_until.values().copied())
            .chain(self.projects.notice_deadline)
            .chain(self.install_feedback.as_ref().map(|(_, until)| *until))
            .min()
    }
    pub fn expire_feedback(&mut self, now: Instant) -> bool {
        let before = self.inline_until.len();
        self.inline_until.retain(|_, until| *until > now);
        let status_expired = self.status_until.is_some_and(|until| now >= until);
        let project_expired = self
            .projects
            .notice_deadline
            .is_some_and(|until| now >= until);
        if status_expired {
            self.clear_status();
        }
        if project_expired {
            self.clear_project_notice();
        }
        let install_expired = self
            .install_feedback
            .as_ref()
            .is_some_and(|(_, until)| now >= *until);
        if install_expired {
            self.install_feedback = None;
        }
        status_expired || install_expired || project_expired || self.inline_until.len() != before
    }
    fn clear_status(&mut self) {
        self.previous_default = None;
        self.status_until = None;
        self.status_failed = false;
        self.status.clear();
        self.status_t = 1.;
    }
    fn clear_feedback(&mut self) {
        self.clear_status();
        self.clear_inline(Action::Save);
        self.install_feedback = None;
    }
    pub fn open(&mut self, m: Modal) {
        if self.modal == Some(Modal::Folder) || self.projects.navigating() {
            self.projects.close_folders();
        }
        if self.modal.is_none() {
            self.origin = self.focus;
            self.origin_keyboard = self.keyboard;
        }
        self.modal = Some(m);
        self.active_edit = None;
        self.overlay_scroll = 0;
        self.overlay_max_scroll = 0;
        self.error.clear();
        self.expanded = false;
        self.links = Links::default();
        self.focus = Some(match m {
            Modal::Pick => Action::Tool(0),
            Modal::Quick | Modal::Draft => {
                let choices = self.project_choices();
                let current = choices.iter().position(|v| {
                    if m == Modal::Quick {
                        self.is_current(self.tool, v)
                    } else {
                        *v == self.draft
                    }
                });
                self.overlay_scroll = current.unwrap_or(0);
                // If an inherited version is unavailable, Enter must not silently
                // pin the first installed alternative to this directory.
                if choices.is_empty() || (m == Modal::Draft && current.is_none()) {
                    Action::Cancel
                } else {
                    Action::Choice(current.unwrap_or(0))
                }
            }
            _ => Action::Cancel,
        });
        self.start = Instant::now();
    }
    pub fn dismiss(&mut self) {
        self.clear_inline(Action::CopyProjectDiagnostic);
        if self.modal.is_some() {
            // Escape alone should not turn a mouse-opened control into a keyboard selection.
            self.keyboard &= self.origin_keyboard;
        }
        self.modal = None;
        self.projects.plan = None;
        self.projects.close_folders();
        self.active_edit = None;
        self.focus = self.origin.take();
        self.error.clear();
        self.links = Links::default();
        self.uninstall_preview = None;
        self.uninstall_loading = false;
    }
    pub fn detail(&mut self, i: usize, official: bool) {
        self.detail_from_project = self.page == Page::Project;
        self.dismiss();
        self.clear_feedback();
        self.page = Page::Detail;
        self.tool = i;
        if self.detail_from_project {
            self.rebuild_tools();
        }
        let official = official && self.tools[self.tool].official();
        self.official = official;
        self.rows_revision += 1;
        self.scroll = 0;
        self.filter.clear();
        self.exact = false;
        self.focus = Some(if official {
            Action::Official
        } else {
            Action::Local
        });
        if official {
            self.load_catalog(self.tool, CatalogWork::Read);
        }
    }
    pub fn apply(&mut self, a: Action) {
        use Action::*;
        if self.global_work
            || self.uninstall_working
            || (self.settings_writing && self.modal.is_some())
        {
            return;
        }
        if self.projects.writing || self.projects.planning {
            return;
        }
        if self.task.is_some() && !matches!(a, Cancel | Ok | ScrollUp | ScrollDown) {
            return;
        }
        match a {
            Manage(command) => self.manage(command),
            Field(_) => self.active_edit = Some(a),
            Home | Project | Settings | Back => {
                let page = match a {
                    Project => Page::Project,
                    Back if self.detail_from_project => Page::Project,
                    Settings => Page::Settings,
                    _ => Page::Home,
                };
                if self.page != page {
                    self.cancel_navigation();
                    self.clear_feedback();
                    self.page = page;
                    self.rebuild_tools();
                    if page == Page::Project {
                        self.initialize_shortcuts();
                        self.reset_draft();
                        self.reveal_project_tool(self.tool);
                        self.load_project(false);
                    } else if page == Page::Settings {
                        self.load_settings();
                    }
                }
                self.focus = Some(match (a, page) {
                    (Back, Page::Project) => ProjectTool(self.tool),
                    (Back, _) => Tool(self.tool),
                    _ => a,
                });
                if a == Back && page == Page::Home {
                    self.reveal_home_tool(self.tool);
                }
                self.detail_from_project = false;
                self.scroll = 0;
            }
            Quick(i) if i < self.tools.len() && self.page == Page::Home && !self.local_loading => {
                self.clear_status();
                self.tool = i;
                self.official = false;
                self.open(Modal::Quick);
            }
            Quick(_) => {}
            RestoreDefault if self.can_restore_default() => {
                if let Some((_, previous)) = self.previous_default.clone() {
                    if let Some(version) = previous {
                        self.choose_default(version, false);
                    } else {
                        self.apply(UndoGlobal);
                    }
                }
            }
            RestoreDefault => {}
            Tool(i) if i < self.tools.len() => self.detail(
                i,
                self.modal == Some(Modal::Pick)
                    || (self.tools[i].official() && self.local[i].is_empty()),
            ),
            Tool(_) => {}
            Pick => self.open(Modal::Pick),
            Filter(filter) => {
                self.tool_filter = filter;
                self.home_scroll = 0;
            }
            FindTool | ClearFind => {
                if self.page != Page::Home {
                    self.apply(Home);
                }
                if a == ClearFind {
                    self.tool_query.clear();
                    self.home_scroll = 0;
                }
                self.focus = Some(FindTool);
                self.active_edit = self.focus;
            }
            Local | Official => {
                if self.official == (a == Official)
                    || a == Official && !self.tools[self.tool].official()
                {
                    return;
                }
                self.official = a == Official;
                self.rows_revision += 1;
                self.tab_t = 0.;
                self.scroll = 0;
                if self.official {
                    self.load_catalog(self.tool, CatalogWork::Read);
                }
            }
            Search | Address | Version | Hash => self.active_edit = Some(a),
            Exact => {
                self.exact = !self.exact;
                self.rows_revision += 1;
                self.scroll = 0
            }
            Clear => {
                self.filter.clear();
                self.exact = false;
                self.rows_revision += 1;
                self.scroll = 0;
                self.active_edit = Some(Search)
            }
            Install(..) | Info(..) | Global(..) => self.select_version(a),
            Uninstall => self.open_uninstall(),
            Expand => self.expanded = !self.expanded,
            UndoGlobal => {
                if let Some(global) = self.global(self.tool) {
                    self.selected_global_bin = Some(global.bin.clone());
                    self.open(Modal::UndoGlobal);
                }
            }
            Import if !self.tools[self.tool].official() => self.manage(custom::Manage::Import),
            Import => {
                self.zip.clear();
                self.hash.clear();
                self.overwrite = false;
                self.import_version.clear();
                self.open(Modal::Import)
            }
            Overwrite => self.overwrite = !self.overwrite,
            Cancel if self.task.is_some() => self.cancel_install(),
            Cancel if self.cancel_custom() => {}
            Cancel if self.projects.picking_executable => self.finish_executable_picker(None),
            Cancel if self.modal == Some(Modal::ShortcutSettings) => self.back_to_shortcuts(),
            Cancel => self.dismiss(),
            Ok => self.confirm(),
            SetLanguage(language) => self.set_language(language),
            Toggle(i) => self.toggle_terminal(i),
            Rules if self.modal == Some(Modal::Rules) => self.active_edit = Some(Rules),
            Rules => self.open_rules(),
            Shims => self.refresh_launchers(),
            SettingsDetails => self.show_settings_details(),
            CheckCartUpdates => self.check_cart_updates(true),
            ToggleCartUpdates => self.toggle_cart_updates(),
            OpenCartRelease => self.open_cart_release(),
            SkipCartRelease => self.skip_cart_release(),
            DismissCartRelease => self.updates.notice = None,
            Diagnose => self.run_diagnosis(),
            Refresh => {
                if self.status_failed {
                    self.clear_status();
                }
                self.load_local(LocalUpdate::Refresh);
                self.read_catalogs();
                if self.page == Page::Settings {
                    self.load_settings();
                }
                if self.page == Page::Project {
                    self.clear_project_notice();
                    self.load_project(true);
                }
            }
            RefreshOfficial => {
                if self.page == Page::Detail && self.modal.is_none() && self.official {
                    self.load_catalog(self.tool, CatalogWork::Refresh);
                }
            }
            Log => self.open(Modal::Log),
            ProjectTool(i) if i < self.tools.len() => {
                if self.tool != i {
                    self.tool = i;
                    self.clear_inline(Action::Save);
                    self.reset_draft();
                }
                if !self.projects.busy() && !self.local_loading {
                    self.focus = Some(Draft);
                    self.apply(Draft);
                }
            }
            ProjectTool(_) => {}
            ProjectFix(i) => {
                if i < self.tools.len() && self.project_can_install() {
                    self.tool = i;
                    self.reset_draft();
                    if !self.tools[i].official() || self.has_legacy_rule(i) {
                        self.custom_project_fix(i);
                    } else if self.resolution(i).source == VersionSource::Parent {
                        self.apply(ProjectSource);
                    } else {
                        self.apply(InstallProject);
                    }
                }
            }
            Draft if !self.projects.busy() && !self.local_loading => {
                self.reset_draft();
                self.open(Modal::Draft);
            }
            Draft => {}
            Choice(i) => {
                if self.modal == Some(Modal::Quick) {
                    let version = self.project_choices().get(i).cloned();
                    self.dismiss();
                    if let Some(version) = version
                        && !self.is_current(self.tool, &version)
                    {
                        self.choose_default(version, true);
                    }
                } else if self.modal == Some(Modal::Draft) {
                    let Some(version) = self.project_choices().get(i).cloned() else {
                        return;
                    };
                    self.dismiss();
                    if version == self.draft {
                        return;
                    }
                    self.clear_inline(Action::Save);
                    self.draft = version;
                    if !self.projects.current_available() {
                        self.project_note(
                            choose(
                                "Cannot read this folder's settings. Version not saved.",
                                "无法读取当前目录配置，未保存版本。",
                            ),
                            true,
                        );
                    } else if self.can_save_project() {
                        self.apply(Save);
                    }
                } else if self.modal == Some(Modal::Projects)
                    && let Some(path) = self.projects.saved.get(i).cloned()
                {
                    self.select_project_directory(&path);
                }
            }
            RemoveSavedProject(i) => {
                if self.modal == Some(Modal::Projects) {
                    self.remove_saved_project(i);
                }
            }
            Save => {
                if self.modal == Some(Modal::Draft) {
                    self.dismiss();
                }
                self.change_project(false);
            }
            Remove => self.open(Modal::Remove),
            Projects => self.show_saved_projects(),
            LaunchPicker => self.show_shortcuts(),
            LaunchLast => self.open_last_shortcut(),
            LaunchTarget(target) => self.select_shortcut(target),
            LaunchEdit(target) => self.edit_shortcut(Some(target), true),
            LaunchDetails(target) => self.edit_shortcut(Some(target), false),
            LaunchRemove(target) => {
                self.shortcuts.removing = Some(target);
                self.focus = Some(LaunchKeep);
            }
            LaunchKeep => {
                self.focus = self.shortcuts.removing.take().map(LaunchTarget);
            }
            LaunchConfirmRemove(target) => {
                if self.shortcuts.removing == Some(target) {
                    self.change_shortcut_visibility(target, true);
                }
            }
            LaunchRestore => {
                self.shortcuts.removing = None;
                self.shortcuts.restoring = !self.shortcuts.restoring;
                self.overlay_scroll = 0;
                self.focus = Some(LaunchRestore);
            }
            LaunchAdd => self.edit_shortcut(None, false),
            LaunchDetect => self.redetect_shortcuts(),
            LaunchBrowse
                if self.modal == Some(Modal::ShortcutSettings) && !self.shortcuts.working =>
            {
                self.show_folders()
            }
            LaunchName | LaunchExe | LaunchArguments if !self.shortcuts.working => {
                self.active_edit = Some(a)
            }
            LaunchReset => self.save_shortcut(true),
            Folder => self.show_folders(),
            FolderView => {
                self.projects.tree_view = !self.projects.tree_view;
                self.overlay_scroll = 0;
                if let Some(path) = self.projects.tree.selected.clone() {
                    self.locate_project_folder(&path);
                }
            }
            Drives => {
                self.cancel_navigation();
                self.projects.tree.clear_selection();
                self.address.clear();
                self.error.clear();
                self.overlay_scroll = 0;
            }
            EnterFolder(id) => {
                if let Some(path) = self.projects.tree.path(id) {
                    self.locate_project_folder(&path);
                }
            }
            Ancestor(depth) => {
                if let Some(path) = self
                    .projects
                    .tree
                    .selected
                    .as_ref()
                    .and_then(|p| p.ancestors().nth(depth))
                    .map(|p| p.to_owned())
                {
                    self.locate_project_folder(&path);
                }
            }
            Locate => self.locate_address(),
            FolderRow(i) => self.select_folder_row(i),
            FolderToggle(i) => self.toggle_folder_row(i),
            InstallProject => self.prepare_project_install(true),
            InstallProjectAll => self.prepare_project_install(false),
            ProjectOfficial if self.tools[self.tool].official() => self.detail(self.tool, true),
            ProjectOfficial => {}
            ProjectSource => {
                if self.modal == Some(Modal::Draft) {
                    self.dismiss();
                }
                if let Some(path) = self
                    .projects
                    .config()
                    .and_then(|config| {
                        config
                            .resolved
                            .as_ref()
                            .ok()?
                            .get(&self.tools[self.tool].id)?
                            .file
                            .parent()
                    })
                    .map(std::path::Path::to_owned)
                {
                    self.select_project_directory(&path);
                    self.focus = Some(ProjectTool(self.tool));
                }
            }
            ProjectDiagnostic => self.open(Modal::ProjectDiagnostic),
            ScrollUp => self.overlay_scroll = self.overlay_scroll.saturating_sub(1),
            ScrollDown => {
                self.overlay_scroll = (self.overlay_scroll + 1).min(self.overlay_max_scroll)
            }
            Min
            | Max
            | Close
            | Zip
            | PathLink(_)
            | GlobalHelp(_)
            | CopyProjectDiagnostic
            | LaunchExe
            | LaunchName
            | LaunchArguments
            | LaunchBrowse => {}
        }
    }
    fn choose_default(&mut self, version: String, allow_undo: bool) {
        if self.local_loading || self.global_work || self.is_current(self.tool, &version) {
            return;
        }
        let Some(install) = self
            .installation(self.tool, &version)
            .filter(|v| v.executable_exists)
        else {
            return;
        };
        let preview = service::environment_preview(&self.tools[self.tool].id, install);
        self.selected_installation = Some(install.clone());
        self.selected = version;
        self.selected_package = None;
        self.open(Modal::SetGlobal { allow_undo });
        self.env_preview = match preview {
            Ok(preview) => Some(preview),
            Err(error) => {
                self.error = error;
                None
            }
        };
    }

    fn confirm_default(&mut self, allow_undo: bool) {
        self.clear_status();
        self.change_global(false);
        if allow_undo && self.global_work {
            let old = self.global_label(self.tool);
            let previous = if self.global(self.tool).is_none() && self.globals_error.is_none() {
                Some(None)
            } else {
                self.is_current(self.tool, &old).then_some(Some(old))
            };
            self.previous_default = previous.map(|v| (self.tools[self.tool].id.clone(), v));
        }
    }
    fn open_uninstall(&mut self) {
        if self.modal != Some(Modal::Info) || self.uninstall_working {
            return;
        }
        if self.selected_installation.is_none() {
            return;
        }
        let root = match &self.root {
            Ok(root) => root.clone(),
            Err(error) => {
                self.error.clone_from(error);
                return;
            }
        };
        let tool = self.tools[self.tool].id.clone();
        let version = self.selected.clone();
        let directory = self.projects.directory.as_ref().ok().cloned();
        let row = self.local[self.tool]
            .iter()
            .position(|value| value == &version)
            .map(|index| self.row_action(index));
        self.uninstall_preview = None;
        self.uninstall_loading = true;
        self.uninstall_delay.start();
        self.open(Modal::Uninstall);
        if let Some(row) = row {
            self.origin = Some(row);
        }
        let sender = self.sender.clone();
        std::thread::spawn(move || {
            let result = service::uninstall_preview(&root, &tool, &version, directory.as_deref());
            let _ = sender.send(WorkResult::UninstallPreview {
                tool,
                version,
                result,
            });
        });
    }

    fn confirm_uninstall(&mut self) {
        if self.uninstall_loading || self.uninstall_working || self.local_loading {
            return;
        }
        let Some(preview) = self.uninstall_preview.clone() else {
            return;
        };
        if preview.global_default {
            return;
        }
        let root = match &self.root {
            Ok(root) => root.clone(),
            Err(error) => {
                self.error.clone_from(error);
                return;
            }
        };
        self.uninstall_working = true;
        self.uninstall_delay.start();
        self.error.clear();
        let sender = self.sender.clone();
        std::thread::spawn(move || {
            let result = service::uninstall(&root, &preview);
            let _ = sender.send(WorkResult::UninstallFinished(result));
        });
    }

    fn select_version(&mut self, action: Action) {
        let Some(i) = self.row_index(action) else {
            return;
        };
        match action {
            Action::Install(..) if self.official => {
                let Some(mut package) = self.shown_packages().nth(i).cloned() else {
                    return;
                };
                if let Ok(root) = &self.root {
                    package.load_cached_checksum(root);
                }
                self.selected = package.version().to_owned();
                self.selected_package = Some(package);
                self.selected_installation = None;
                self.open(Modal::Install);
            }
            Action::Info(..) | Action::Global(..) if !self.official => {
                let Some(version) = self.local[self.tool].get(i) else {
                    return;
                };
                if matches!(action, Action::Global(..)) {
                    if self.is_current(self.tool, version) {
                        self.apply(Action::UndoGlobal);
                    } else {
                        self.choose_default(version.clone(), true);
                    }
                } else if let Some(install) = self.installation(self.tool, version).cloned() {
                    self.selected.clone_from(version);
                    self.selected_installation = Some(install);
                    self.selected_package = None;
                    self.open(Modal::Info);
                }
            }
            _ => {}
        }
    }

    fn change_global(&mut self, undo: bool) {
        if self.global_work || self.local_loading {
            return;
        }
        let root = match &self.root {
            Ok(root) => root.clone(),
            Err(error) => {
                self.error.clone_from(error);
                if self.modal.is_none() {
                    self.feedback(self.error.clone(), true);
                }
                return;
            }
        };
        self.global_work = true;
        self.global_delay.start();
        self.error.clear();
        let tool = self.tools[self.tool].id.clone();
        let name = self.tools[self.tool].name.clone();
        let version = self.selected.clone();
        let install = self.selected_installation.clone();
        let preview = self.env_preview.clone();
        let bin = self.selected_global_bin.clone();
        let detail = self.page == Page::Detail;
        let daemon = self.settings[1];
        let sender = self.sender.clone();
        std::thread::spawn(move || {
            let result = if undo {
                bin.ok_or_else(|| {
                    choose(
                        "Global default missing. Refresh and try again.",
                        "缺少全局选择，请刷新后重试。",
                    )
                    .to_owned()
                })
                .and_then(|bin| service::unset_global(&tool, &bin))
                .map(|removed| {
                    if removed {
                        format_message!(
                            "Cleared the {name} default. Reopen your terminal or IDE.",
                            "已撤销 {name} 默认版本，请重开终端或 IDE"
                        )
                    } else {
                        format_message!("No global default for {name}", "{name} 未设置全局默认")
                    }
                })
            } else {
                install
                    .ok_or_else(|| {
                        choose(
                            "Local installation missing. Refresh and try again.",
                            "缺少本机安装，请刷新后重试。",
                        )
                        .to_owned()
                    })
                    .and_then(|install| {
                        service::set_global(
                            &root,
                            &tool,
                            &version,
                            &install,
                            preview.as_ref().ok_or(choose(
                                "Confirm the environment variables again.",
                                "请重新确认环境变量。",
                            ))?,
                        )
                    })
                    .map(|()| {
                        if detail {
                            choose(
                                "Default set. Reopen your terminal or IDE.",
                                "已设为默认，请重开终端或 IDE",
                            )
                            .into()
                        } else {
                            format_message!(
                                "{name} {version} is now the default. Reopen your terminal or IDE.",
                                "{name} {version} 已设为默认，请重开终端或 IDE"
                            )
                        }
                    })
            };
            let message = match result {
                Ok(feedback) => WorkResult::Local(
                    service::local_snapshot(Ok(&root), daemon, true),
                    LocalUpdate::Global(feedback),
                ),
                Err(error) => WorkResult::GlobalError(error),
            };
            let _ = sender.send(message);
        });
    }

    fn confirm(&mut self) {
        use Modal::*;
        let Some(m) = self.modal else { return };
        match m {
            Manage(dialog) => {
                self.confirm_custom(dialog);
                return;
            }
            Install | Import => {
                self.confirm_install(m);
                return;
            }
            InstallProgress => {
                self.approve_install();
                return;
            }
            ProjectInstall => {
                self.confirm_project_install();
                return;
            }
            SetGlobal { allow_undo } => {
                self.confirm_default(allow_undo);
                return;
            }
            UndoGlobal => {
                self.clear_status();
                self.change_global(true);
                return;
            }
            Uninstall => {
                self.confirm_uninstall();
                return;
            }
            Rules => {
                self.save_rules();
                return;
            }
            Shortcuts => return,
            ShortcutSettings => {
                self.save_shortcut(false);
                return;
            }
            Remove => {
                self.change_project(true);
                return;
            }
            Folder if self.projects.picking_executable => {
                self.locate_address();
                return;
            }
            Folder => {
                let entered = self.address_path().to_owned();
                if !entered.as_os_str().is_empty() {
                    self.select_project_directory(&entered);
                } else if let Some(path) = self.projects.tree.selected.clone() {
                    self.select_project_directory(&path);
                } else {
                    self.dismiss();
                }
                return;
            }
            _ => {}
        }
        self.dismiss()
    }
    pub fn input(&mut self, a: Action, s: String) {
        match a {
            Action::Search if self.filter != s => {
                self.filter = s;
                self.rows_revision += 1;
                self.scroll = 0
            }
            Action::FindTool if self.tool_query != s => {
                self.tool_query = s;
                self.home_scroll = 0;
            }
            Action::Field(field) => self.custom_input(field, s),
            Action::Rules => self.rule_edit = s,
            Action::LaunchExe => self.shortcuts.executable = s,
            Action::LaunchName => self.shortcuts.edit_name = s,
            Action::LaunchArguments => self.shortcuts.arguments = s,
            Action::Address if self.address != s => {
                self.cancel_navigation();
                self.address = s;
            }
            Action::Version => self.import_version = s,
            Action::Hash => self.hash = s,
            _ => {}
        }
    }
    pub fn value(&self, a: Action) -> &str {
        match a {
            Action::Search => &self.filter,
            Action::FindTool => &self.tool_query,
            Action::Field(field) => self.custom.value(field),
            Action::Rules => &self.rule_edit,
            Action::LaunchExe => &self.shortcuts.executable,
            Action::LaunchName => &self.shortcuts.edit_name,
            Action::LaunchArguments => &self.shortcuts.arguments,
            Action::Address => &self.address,
            Action::Version => &self.import_version,
            Action::Hash => &self.hash,
            _ => "",
        }
    }
    pub fn install_path(&self) -> Option<String> {
        if self.modal != Some(Modal::Install) {
            return None;
        }
        let package = self.selected_package.as_ref()?;
        Some(
            service::official_install_path(self.root.as_ref().ok()?, package)
                .to_string_lossy()
                .into_owned(),
        )
    }
    // Use the inventory snapshot instead of doing filesystem I/O on every frame.
    pub fn can_open_path(&self, id: PathId) -> bool {
        match id {
            PathId::Package | PathId::Digest | PathId::Environment => false,
            PathId::Target => match self.modal {
                Some(Modal::Install) => self.installation(self.tool, &self.selected).is_some(),
                Some(Modal::InstallProgress) => {
                    self.task.as_ref().is_some_and(|t| t.confirmation.is_some())
                }
                _ => false,
            },
            PathId::Exe => self
                .selected_installation
                .as_ref()
                .is_some_and(|i| i.executable_exists),
            PathId::Rules => self.rules.as_ref().is_some_and(|file| file.exists()),
            _ => true,
        }
    }
    pub fn control_name(&self, id: Action) -> String {
        use Action::*;
        match id {
            Home => choose("Tools", "工具"),
            Filter(ToolFilter::All) => choose("All tools", "全部工具"),
            Filter(ToolFilter::Builtin) => choose("Built-in tools", "内置工具"),
            Filter(ToolFilter::Custom) => choose("Custom tools", "自定义工具"),
            FindTool => choose("Search tools or versions", "搜索工具或版本"),
            ClearFind => choose("Clear search", "清除搜索"),
            Manage(cmd) => cmd.label(),
            Field(field) => field.label(),
            Project => choose("Project", "项目"),
            Settings => choose("Settings", "设置"),
            Min => choose("Minimize", "最小化"),
            Max => choose("Maximize or restore", "最大化或还原"),
            Close => choose("Close window", "关闭窗口"),
            Refresh => choose("Refresh", "刷新"),
            RefreshOfficial => choose("Refresh releases", "刷新版本库"),
            Pick => choose("Install version", "安装版本"),
            Back if self.detail_from_project => choose("Back to project", "返回项目"),
            Back => choose("Back to tools", "返回工具"),
            Import => choose("Import package", "导入安装包"),
            Local => choose("Installed", "已安装"),
            Official => choose("Releases", "版本库"),
            Search => choose("Search version or series", "搜索版本号或系列"),
            Exact => choose("Exact match", "精确匹配"),
            Clear => choose("Clear filters", "清除筛选"),
            Log => choose("Activity", "操作记录"),
            Quick(_) => choose("Change default version", "切换默认版本"),
            RestoreDefault => choose("Undo version change", "撤销版本切换"),
            ProjectFix(_) => choose("Resolve missing version", "处理缺少的版本"),
            Ancestor(_) => choose("Go to parent folder", "定位到上级目录"),
            Drives => choose("This PC", "此电脑"),
            FolderView => choose("Switch folder view", "切换目录视图"),
            Cancel if self.task.as_ref().is_some_and(|task| task.close_offer) => {
                choose("Continue task", "继续任务")
            }
            Cancel if self.task.is_some() => choose("Cancel task", "取消任务"),
            Cancel => choose("Close or cancel", "关闭或取消"),
            Ok if self.task.as_ref().is_some_and(|task| task.close_offer) => {
                choose("Cancel and quit", "取消任务并退出")
            }
            Ok if self
                .task
                .as_ref()
                .is_some_and(|task| task.confirmation.is_some()) =>
            {
                choose("Replace", "覆盖安装")
            }
            Ok if self.modal == Some(Modal::ShortcutSettings) => {
                choose("Save shortcut", "保存快捷方式")
            }
            Ok => choose("Confirm", "确认"),
            Expand => choose("Package and checksum", "安装包及校验值"),
            PathLink(id) => return self.links.value(id).into(),
            GlobalHelp(_) => global_hint(),
            UndoGlobal => choose("Clear global default", "撤销全局设置"),
            Uninstall => choose("Uninstall version", "卸载版本"),
            Rules => choose("Edit tools.toml", "编辑 tools.toml"),
            Shims if self.showing_inline(id) => choose("Synced", "已同步"),
            Shims => choose("Sync launchers", "同步命令启动器"),
            SettingsDetails => choose("View settings details", "查看设置详情"),
            CheckCartUpdates => choose("Check for Cart updates", "检查 Cart 更新"),
            ToggleCartUpdates => {
                if matches!(self.updates.automatic, Some(Result::Ok(true))) {
                    choose("Automatic update checks enabled", "已启用自动检查更新")
                } else {
                    choose("Automatic update checks disabled", "已关闭自动检查更新")
                }
            }
            OpenCartRelease => choose("Open the Cart release page", "打开 Cart 版本发布页面"),
            SkipCartRelease => choose("Skip this Cart version", "跳过此 Cart 版本"),
            DismissCartRelease => choose("Dismiss Cart update notice", "关闭 Cart 更新提示"),
            Diagnose => choose("Diagnose current project", "诊断当前项目"),
            Draft => choose("Use a local version", "改用本机版本"),
            Save => choose("Pin to this folder", "固定到当前目录"),
            Remove => choose("Remove folder override", "移除本目录设置"),
            Folder => choose("Choose folder", "选择目录"),
            Projects => choose("My projects", "我的项目"),
            LaunchPicker => choose("Open project with an app", "使用应用打开项目"),
            LaunchLast => {
                return self.last_shortcut().map_or_else(
                    || choose("Open with", "打开方式").into(),
                    |target| {
                        let name = self.shortcuts.name(target);
                        format_message!("Open with {name}", "使用 {name} 打开")
                    },
                );
            }
            LaunchTarget(target) => {
                let state = self.shortcuts.mode(target).map_or_else(
                    || choose("Unavailable", "不可用"),
                    cart::gui_service::project_launch::Mode::status,
                );
                return format!("{} · {state}", self.shortcuts.name(target));
            }
            LaunchEdit(_) => choose("Choose executable", "配置可执行路径"),
            LaunchDetails(_) => choose("Edit name and arguments", "编辑名称和参数"),
            LaunchRemove(_) => choose("Remove shortcut", "移除快捷方式"),
            LaunchConfirmRemove(_) => choose("Confirm removal", "确认移除"),
            LaunchKeep => choose("Cancel removal", "取消移除"),
            LaunchRestore => choose("Restore presets", "恢复预设"),
            LaunchAdd => choose("Add custom app", "添加自定义应用"),
            LaunchDetect => choose("Detect apps again", "重新检测应用"),
            LaunchName => choose("App name", "应用名称"),
            LaunchExe => choose("Executable path", "可执行文件路径"),
            LaunchArguments => choose("Argument list", "参数列表"),
            LaunchBrowse => choose("Browse for an executable", "选择可执行文件"),
            LaunchReset => choose("Clear executable override", "清除手动配置"),
            InstallProject => choose("Install required version", "安装项目要求的版本"),
            InstallProjectAll => choose("Install missing versions", "补齐当前目录"),
            ProjectOfficial => choose("Install another version", "安装其他版本"),
            ProjectSource => choose("Open parent folder", "打开上级目录"),
            ProjectDiagnostic => choose("View project errors", "查看项目错误详情"),
            CopyProjectDiagnostic if self.showing_inline(id) => choose("Copied", "已复制"),
            CopyProjectDiagnostic => choose("Copy error details", "复制错误详情"),
            Address if self.projects.picking_executable => {
                choose("Folder or .exe path", "目录或 .exe 路径")
            }
            Address => choose("Folder path", "目录地址"),
            Locate => choose("Go", "定位"),
            Zip => choose("Choose package", "选择安装包"),
            Version => choose("Exact version", "精确版本"),
            Hash => choose("Package checksum", "安装包校验值"),
            Overwrite => choose("Reinstall if already installed", "同版本已安装时重新安装"),
            ScrollUp => choose("Scroll up", "向上滚动"),
            ScrollDown => choose("Scroll down", "向下滚动"),
            Tool(i)
                if self.page == Page::Home
                    && self.modal.is_none()
                    && self.local[i].is_empty()
                    && self.tools[i].official()
                    && !self.local_loading
                    && self.inventory_error.is_none() =>
            {
                return format_message!(
                    "{}, not installed, view versions",
                    "{}，尚未安装，查看版本",
                    self.tools[i].name
                );
            }
            Tool(i) if self.modal == Some(Modal::Pick) => {
                self.tools.get(i).map_or("", |tool| tool.official_name())
            }
            Tool(i) | ProjectTool(i) => self.tools.get(i).map_or("", |tool| tool.name.as_str()),
            SetLanguage(language) if language == Language::current() => {
                return format_message!("{}, selected", "{}，已选择", language.name());
            }
            SetLanguage(language) => language.name(),
            Toggle(i) => {
                return format!(
                    "{} {}",
                    setting_name(i),
                    if self.setting(i).is_none_or(|setting| !setting.editable) {
                        choose("Unavailable", "不可用")
                    } else if self.settings[i] {
                        choose("Enabled", "已启用")
                    } else {
                        choose("Off", "已关闭")
                    }
                );
            }
            Install(i, _) | Info(i, _) | Global(i, _) => {
                let version = if matches!(id, Install(..)) {
                    self.shown_packages().nth(i).map(OfficialPackage::version)
                } else {
                    self.local[self.tool].get(i).map(String::as_str)
                }
                .unwrap_or("");
                let tool = &self.tools[self.tool].name;
                if matches!(id, Install(..)) && self.installation(self.tool, version).is_some() {
                    let status = if self.is_current(self.tool, version) {
                        VersionSource::Global.label()
                    } else if self.is_installed(self.tool, version) {
                        VersionStatus::Installed.label()
                    } else {
                        choose("Missing executable", "缺少可执行文件")
                    };
                    return format_message!(
                        "Reinstall {tool} {version} · {status}",
                        "重新安装 {tool} {version} · {status}"
                    );
                }
                return format!(
                    "{} {tool} {version}",
                    match id {
                        Install(..) => choose("Install", "安装"),
                        Info(..) => choose("Installation details", "安装详情"),
                        _ if self.is_current(self.tool, version) =>
                            choose("Clear default", "撤销全局"),
                        _ => choose("Set default", "设为默认"),
                    },
                );
            }
            FolderRow(i) | EnterFolder(i) => {
                return self
                    .projects
                    .tree
                    .path(i)
                    .map(|path| path.to_string_lossy().into_owned())
                    .unwrap_or_default();
            }
            FolderToggle(i) => {
                return format_message!(
                    "Expand or collapse {}",
                    "展开或收起 {}",
                    self.projects
                        .tree
                        .path(i)
                        .map(|path| path.to_string_lossy().into_owned())
                        .unwrap_or_default()
                );
            }
            Choice(i) => {
                return if self.modal == Some(Modal::Projects) {
                    self.projects
                        .saved
                        .get(i)
                        .map(|path| path.to_string_lossy().into_owned())
                        .unwrap_or_default()
                } else {
                    self.project_choices().get(i).cloned().unwrap_or_default()
                };
            }
            RemoveSavedProject(i) => {
                return self.projects.saved.get(i).map_or_else(String::new, |path| {
                    format_message!(
                        "Remove {} from My projects",
                        "从我的项目移除 {}",
                        path.display()
                    )
                });
            }
        }
        .into()
    }
    pub fn tick(&mut self, dt: f32) -> bool {
        let rate = if self.motion { (dt * 13.).min(1.) } else { 1. };
        let mut running = false;
        for (map, target) in [
            (&mut self.hover_anim, self.hover),
            (&mut self.press_anim, self.pressed),
        ] {
            if let Some(a) = target {
                map.entry(a).or_insert(0.);
            }
            // The global action sits inside an installed row. Keep the row
            // hovered across the boundary between the label and its button.
            let parent = match target {
                Some(Action::Global(index, revision)) => Some(Action::Info(index, revision)),
                _ => None,
            };
            if let Some(row) = parent {
                map.entry(row).or_insert(0.);
            }
            map.retain(|a, v| {
                let end = if Some(*a) == target || Some(*a) == parent {
                    1.
                } else {
                    0.
                };
                if self.motion && matches!(a, Action::Info(..) | Action::Install(..)) {
                    let step = dt / 0.12;
                    *v += (end - *v).clamp(-step, step);
                } else {
                    *v += (end - *v) * rate;
                }
                if (*v - end).abs() < 0.012 {
                    *v = end;
                } else {
                    running = true;
                }
                *v > 0.
            });
        }
        for i in 0..2 {
            let end = self.settings[i] as i32 as f32;
            self.switches[i] += (end - self.switches[i]) * rate;
            if (end - self.switches[i]).abs() < 0.01 {
                self.switches[i] = end
            } else {
                running = true
            }
        }
        let step = if self.motion { dt / 0.225 } else { 1. };
        self.tab_t = (self.tab_t + step).min(1.);
        self.tree_t = (self.tree_t + step).min(1.);
        self.status_t = (self.status_t + step).min(1.);
        running
            || self.tree_t < 1.
            || self.tab_t < 1.
            || self.status_t < 1.
            || (self.modal.is_some() && self.motion && self.start.elapsed().as_millis() < 230)
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    use std::fs;

    struct Cleanup(PathBuf);
    impl Drop for Cleanup {
        fn drop(&mut self) {
            let _ = fs::remove_dir_all(&self.0);
        }
    }

    #[test]
    fn gui_follows_setup_language_on_restart() {
        const EXPECTED: &str = "CART_GUI_TEST_LOCALE";
        if let Ok(locale) = std::env::var(EXPECTED) {
            let mut app = App::new(Err("fixture".into()), Err("fixture".into()), false);
            let check = |app: &App, language| {
                let (settings, folder, tool) = match language {
                    Language::SimplifiedChinese => ("设置", "当前目录", "Go 官方工具链"),
                    Language::English => ("Settings", "This folder", "Official Go toolchain"),
                };
                assert_eq!(app.control_name(Action::Settings), settings);
                assert_eq!(VersionSource::Current.label(), folder);
                assert_eq!(app.tools[2].source(), tool);
            };
            let (before, after) = match locale.as_str() {
                "zh-CN" => (Language::SimplifiedChinese, Language::English),
                "en" => (Language::English, Language::SimplifiedChinese),
                "blocked" => {
                    app.page = Page::Settings;
                    app.apply(Action::SetLanguage(Language::SimplifiedChinese));
                    check(&app, Language::English);
                    assert!(app.modal == Some(Modal::SettingsReport));
                    assert!(!app.settings_report.is_empty());
                    return;
                }
                _ => panic!("unexpected test locale"),
            };
            check(&app, before);
            app.apply(Action::Settings);
            app.apply(Action::SetLanguage(after));
            check(&app, after);
            while app.settings_work {
                let WorkResult::Settings(reply) =
                    app.messages.recv_timeout(Duration::from_secs(5)).unwrap()
                else {
                    panic!("expected a settings update");
                };
                app.receive_settings(reply);
            }
            // The first status probe started before the switch. Its old text must not win.
            assert!(
                app.setting(0)
                    .unwrap()
                    .detail
                    .contains(choose("Run Setup", "安装程序"))
            );
            return;
        }

        let root = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
            .join(format!("target/gui-locale-{}", std::process::id()));
        let _cleanup = Cleanup(root.clone());
        fs::create_dir_all(root.join("setup")).unwrap();
        let driver = root.join("cart-gui.exe");
        fs::copy(std::env::current_exe().unwrap(), &driver).unwrap();
        let file = root.join("setup/cart-language");
        let launch = |locale: &str| {
            let result = std::process::Command::new(&driver)
                .arg("gui_follows_setup_language_on_restart")
                .env(EXPECTED, locale)
                .output()
                .unwrap();
            assert!(
                result.status.success(),
                "{}",
                String::from_utf8_lossy(&result.stdout)
            );
        };
        fs::create_dir(&file).unwrap();
        launch("blocked");
        fs::remove_dir(&file).unwrap();
        fs::write(&file, "zh-CN").unwrap();
        for (locale, saved) in [("zh-CN", "en"), ("en", "zh-CN")] {
            launch(locale);
            assert_eq!(fs::read_to_string(&file).unwrap(), saved);
        }
    }

    fn local(versions: &[&str], selected: Option<&str>) -> LocalSnapshot {
        let inventory = versions
            .iter()
            .map(|&version| {
                let home = PathBuf::from(format!(r"D:\cart-fixture\java\{version}"));
                let exe = home.join(r"bin\java.exe");
                (
                    version.into(),
                    LocalInstallation {
                        home,
                        exe,
                        home_env: vec!["JAVA_HOME".into(), "JDK_HOME".into()],
                        executable_exists: true,
                    },
                )
            })
            .collect();
        let globals = selected
            .into_iter()
            .map(|version| {
                (
                    "java".into(),
                    GlobalSelection {
                        bin: format!(r"D:\cart-fixture\java\{version}\bin"),
                        version: Some(version.into()),
                        available: true,
                    },
                )
            })
            .collect();
        LocalSnapshot {
            custom: Default::default(),
            inventory: Ok(BTreeMap::from([("java".into(), inventory)])),
            globals: Ok(globals),
        }
    }

    #[test]
    fn home_picker_uses_exact_installed_version_and_leaves_current_selection_alone() {
        let mut app = App::new(Err("测试目录不可用".into()), Err("fixture".into()), false);
        let mut snapshot = local(&["25", "21.0.9", "21"], Some("21.0.9"));
        snapshot
            .inventory
            .as_mut()
            .unwrap()
            .get_mut("java")
            .unwrap()
            .get_mut("25")
            .unwrap()
            .executable_exists = false;
        app.update_local(snapshot);
        app.official = true;
        app.apply(Action::Quick(0));
        app.apply(Action::Choice(0));
        assert!(app.modal.is_none());
        app.apply(Action::Quick(0));
        app.apply(Action::Choice(1));
        assert_eq!(app.selected, "21");
        assert!(matches!(app.modal, Some(Modal::SetGlobal { .. })));
        assert!(app.error.is_empty());
        app.apply(Action::Ok);
        assert_eq!(app.error, "测试目录不可用");
        assert_eq!(app.global_label(0), "21.0.9");
    }

    #[test]
    fn tools_home_keeps_stable_ids_across_installed_first_pages() {
        let mut app = App::new(Err("fixture".into()), Err("fixture".into()), false);
        let mut snapshot = local(&["1"], None);
        let inventory = snapshot.inventory.as_mut().unwrap();
        let installed = inventory.remove("java").unwrap();
        for name in ["node", "python", "gradle", "bun"] {
            inventory.insert(name.into(), installed.clone());
        }
        let mut broken = installed;
        broken.get_mut("1").unwrap().executable_exists = false;
        inventory.insert("maven".into(), broken);
        app.update_local(snapshot);

        let order: Vec<_> = app
            .home_tools()
            .iter()
            .map(|&i| app.tools[i].id.as_str())
            .collect();
        assert_eq!(
            order,
            [
                "node", "python", "gradle", "bun", "java", "go", "maven", "pnpm"
            ]
        );
        assert_eq!(app.focus, Some(Action::Tool(1)));
        app.apply(Action::Tool(6));
        assert_eq!(app.tools[app.tool].id, "pnpm");
        assert!(app.official && app.catalog().is_some());
        app.apply(Action::Back);
        assert_eq!(app.focus, Some(Action::Tool(6)));
        // The last row is fully visible after returning.
        assert_eq!(app.home_scroll + app.home_view, 4 * HOME_ROW);
    }

    #[test]
    fn tools_home_search_matches_names_aliases_and_local_versions() {
        let mut app = App::new(Err("fixture".into()), Err("fixture".into()), false);
        app.update_local(local(&["21.0.9", "17.0.2"], None));
        let mut find = |query: &str| {
            app.input(Action::FindTool, query.into());
            app.home_tools()
                .into_iter()
                .map(|i| (app.tools[i].id.clone(), app.found_versions(i).join(",")))
                .collect::<Vec<_>>()
        };
        let row = |id: &str, versions: &str| (id.to_owned(), versions.to_owned());
        assert_eq!(find("JDK"), [row("java", "")]);
        assert_eq!(find("mvn"), [row("maven", "")]);
        assert_eq!(find("21"), [row("java", "21.0.9")]);
        assert_eq!(find(" java 17 "), [row("java", "17.0.2")]);
        assert!(find("node 17").is_empty());

        app.apply(Action::Settings);
        app.apply(Action::ClearFind);
        assert_eq!(app.page, Page::Home);
        assert_eq!(app.active_edit, Some(Action::FindTool));
        assert_eq!(app.home_tools().len(), BUILTIN_COUNT);
        app.apply(Action::Filter(ToolFilter::Custom));
        assert!(app.home_tools().is_empty());
    }

    #[test]
    fn tools_home_keeps_a_legacy_rule_and_releases_on_one_tool() {
        let root = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
            .join("target")
            .join(format!("gui-legacy-tools-{}", std::process::id()));
        let _cleanup = Cleanup(root.clone());
        fs::create_dir_all(&root).unwrap();
        fs::write(
            root.join("tools.toml"),
            "[tools.maven]\nexe = 'custom/maven-test.exe'\ndisplay_name = 'My Maven'\nshim = true\n",
        )
        .unwrap();
        let mut snapshot = local(&["3.9.9"], None);
        let inventory = snapshot.inventory.as_mut().unwrap();
        let versions = inventory.remove("java").unwrap();
        inventory.insert("maven".into(), versions);
        snapshot.custom = service::custom::catalog(&root);
        assert!(snapshot.custom.errors.is_empty());
        let mut app = App::new(Err("fixture".into()), Err("fixture".into()), false);
        app.update_local(snapshot);

        let maven = app.home_tools()[0];
        assert_eq!(app.tools.iter().filter(|t| t.id == "maven").count(), 1);
        assert!(app.has_legacy_rule(maven));
        assert_eq!(app.tools[maven].name, "My Maven");
        assert_eq!(app.tools[maven].official_name(), "Maven");
        assert!(app.tools[maven].shim);
        app.apply(Action::Tool(maven));
        assert!(!app.official);
        assert_eq!(app.versions(), ["3.9.9"]);
        app.apply(Action::Official);
        assert!(app.official && app.catalog().is_some());

        app.update_local(local(&[], None));
        assert!(!app.legacy_builtin(maven));
        assert_eq!(app.tools[maven].name, "Maven");
        assert!(!app.tools[maven].shim);
    }

    #[test]
    fn gui_feedback_refresh_preserves_undo_and_reports_read_errors() {
        let mut app = App::new(Err("fixture".into()), Err("fixture".into()), false);
        app.note("已设为默认，请重开终端或 IDE");
        app.previous_default = Some((app.tools[0].id.clone(), None));
        app.sender
            .send(WorkResult::Local(
                local(&["21"], Some("21")),
                LocalUpdate::Refresh,
            ))
            .unwrap();
        app.sender
            .send(WorkResult::Refreshed(
                0,
                RefreshReport {
                    catalog: ReleaseCatalog::default(),
                    updated_sections: 1,
                    write_failures: 0,
                    failures: vec![],
                },
            ))
            .unwrap();
        app.receive_work();
        assert!(app.can_restore_default());
        assert_eq!(app.status, "已设为默认，请重开终端或 IDE");
        assert_eq!(app.logs[1], "Local tools refreshed");
        assert!(app.logs[2].contains("Official releases refreshed"));

        let mut snapshot = local(&[], None);
        snapshot.inventory = Err("目录不可用".into());
        app.sender
            .send(WorkResult::Local(snapshot, LocalUpdate::Refresh))
            .unwrap();
        app.receive_work();
        assert!(app.status_failed);
        assert!(app.status.contains("目录不可用"));
    }

    #[test]
    fn gui_feedback_single_install_uses_visible_row_or_summary() {
        let mut app = App::new(Err("fixture".into()), Err("fixture".into()), false);
        app.page = Page::Detail;
        app.install_feedback = Some((
            vec![service::install::Item {
                tool: app.tools[0].id.clone(),
                version: "21".into(),
            }],
            Instant::now() + Duration::from_secs(5),
        ));
        let complete = |app: &mut App| {
            app.sender
                .send(WorkResult::Local(
                    local(&["21"], None),
                    LocalUpdate::Installed("已安装 Java 21".into()),
                ))
                .unwrap();
            app.receive_work();
        };
        complete(&mut app);
        assert!(app.status.is_empty());
        assert!(app.just_installed(0, "21"));
        assert_eq!(app.logs.last().unwrap(), "已安装 Java 21");

        app.official = true;
        complete(&mut app);
        assert_eq!(app.status, "已安装 Java 21");
    }

    #[test]
    fn gui_version_restore_uses_local_installation_from_official_tab() {
        let mut app = App::new(Err("测试目录不可用".into()), Err("fixture".into()), false);
        app.update_local(local(&["25", "21"], Some("21")));
        app.note("已切换");
        app.previous_default = Some((app.tools[0].id.clone(), Some("25".into())));
        app.official = true;
        app.apply(Action::RestoreDefault);
        assert_eq!(app.selected, "25");
        assert!(matches!(app.modal, Some(Modal::SetGlobal { .. })));
        app.apply(Action::Ok);
        assert_eq!(app.error, "测试目录不可用");
    }

    #[test]
    fn gui_version_row_revokes_only_the_current_default() {
        let mut app = App::new(Err("测试目录不可用".into()), Err("fixture".into()), false);
        app.update_local(local(&["25", "21"], Some("21")));
        app.official = false;
        let current = app.local[0].iter().position(|v| v == "21").unwrap();
        app.apply(app.global_action(1 - current));
        assert!(matches!(app.modal, Some(Modal::SetGlobal { .. })));
        assert_eq!(app.selected, "25");
        app.apply(Action::Cancel);
        assert_eq!(app.global_label(0), "21");
        assert!(app.error.is_empty());
        app.apply(app.global_action(current));
        assert!(app.modal == Some(Modal::UndoGlobal));
    }

    #[test]
    fn gui_install_target_becomes_a_link_only_for_existing_versions() {
        let mut app = App::new(Err("fixture".into()), Err("fixture".into()), false);
        app.update_local(local(&["21.0.9"], None));
        app.open(Modal::Install);
        app.selected = "25.0.1".into();
        assert!(!app.can_open_path(PathId::Target));
        app.selected = "21.0.9".into();
        assert!(app.can_open_path(PathId::Target));
    }

    #[test]
    fn gui_uninstall_confirms_then_refreshes_the_inventory() {
        let root = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
            .join(format!("target/gui-uninstall-{}", std::process::id()));
        let _cleanup = Cleanup(root.clone());
        let home = root.join("java/21.0.2");
        let exe = home.join("bin/java.exe");
        fs::create_dir_all(exe.parent().unwrap()).unwrap();
        fs::write(&exe, b"fixture").unwrap();
        let install = LocalInstallation {
            home: home.clone(),
            exe,
            home_env: vec!["JAVA_HOME".into()],
            executable_exists: true,
        };
        let snapshot = LocalSnapshot {
            custom: Default::default(),
            inventory: Ok(BTreeMap::from([(
                "java".into(),
                BTreeMap::from([("21.0.2".into(), install.clone())]),
            )])),
            globals: Ok(BTreeMap::new()),
        };
        let mut app = App::new(Ok(root.clone()), Err("fixture".into()), false);
        app.update_local(snapshot);
        app.page = Page::Detail;
        app.selected = "21.0.2".into();
        app.selected_installation = Some(install);
        app.open(Modal::Info);
        app.apply(Action::Uninstall);
        assert!(app.modal == Some(Modal::Uninstall));
        let deadline = Instant::now() + Duration::from_secs(5);
        while app.uninstall_loading && Instant::now() < deadline {
            std::thread::sleep(Duration::from_millis(10));
            app.receive_work();
        }
        assert!(app.uninstall_preview.is_some());
        assert!(!app.uninstall_preview.as_ref().unwrap().global_default);
        app.apply(Action::Ok);
        let deadline = Instant::now() + Duration::from_secs(5);
        while (app.uninstall_working || app.local_loading) && Instant::now() < deadline {
            std::thread::sleep(Duration::from_millis(10));
            app.receive_work();
        }
        assert!(app.modal.is_none());
        assert!(!home.exists());
        assert!(app.status.contains("Uninstalled"), "{}", app.status);
    }

    #[test]
    fn project_app_preset_picker_saves_and_resets_executable() {
        // Keep the real preferences file untouched and isolate the process-wide location.
        const CHILD: &str = "CART_TEST_PRESET_PICKER";
        if std::env::var_os(CHILD).is_none() {
            let root = std::env::temp_dir().join(format!("cart-preset-{}", std::process::id()));
            fs::create_dir(&root).unwrap();
            let _cleanup = Cleanup(root.clone());
            let result = std::process::Command::new(std::env::current_exe().unwrap())
                .arg("project_app_preset_picker_saves_and_resets_executable")
                .env(CHILD, &root)
                .env("LOCALAPPDATA", &root)
                .output()
                .unwrap();
            assert!(
                result.status.success(),
                "{}",
                String::from_utf8_lossy(&result.stdout)
            );
            return;
        }
        let root = PathBuf::from(std::env::var_os(CHILD).unwrap());
        assert_eq!(
            std::env::var_os("LOCALAPPDATA").as_deref(),
            Some(root.as_os_str())
        );
        let exe = root.join("goland64.exe");
        fs::write(&exe, []).unwrap();
        let mut app = App::new(Err("fixture".into()), Ok(root.clone()), false);
        let settle = |app: &mut App| {
            let deadline = Instant::now() + Duration::from_secs(5);
            while app.projects.navigating() || app.shortcuts.working {
                assert!(Instant::now() < deadline);
                app.receive_folders();
                app.receive_work();
                std::thread::sleep(Duration::from_millis(5));
            }
            assert!(app.error.is_empty(), "{}", app.error);
            assert!(app.modal == Some(Modal::Shortcuts));
        };
        let target = LaunchTarget::GoLand;
        app.open(Modal::Shortcuts);
        let explorer = LaunchTarget::Explorer;
        app.apply(Action::LaunchRemove(explorer));
        app.apply(Action::LaunchConfirmRemove(explorer));
        settle(&mut app);
        assert!(app.shortcuts.targets(false).is_empty());
        assert_eq!(app.shortcuts.targets(true), [explorer]);
        app.apply(Action::LaunchRestore);
        app.apply(Action::LaunchTarget(explorer));
        settle(&mut app);
        assert_eq!(app.shortcuts.targets(false), [explorer]);
        app.open(Modal::Shortcuts);
        app.apply(Action::LaunchEdit(target));
        app.input(Action::Address, exe.display().to_string());
        app.apply(Action::Ok);
        settle(&mut app);
        let saved = service::project_launch::Preferences::load().unwrap();
        assert_eq!(saved.executable(target).unwrap().executable, exe);
        assert_eq!(app.shortcuts.targets(false)[0], target);
        app.apply(Action::LaunchEdit(target));
        app.apply(Action::LaunchReset);
        settle(&mut app);
        assert!(
            service::project_launch::Preferences::load()
                .unwrap()
                .executable(target)
                .is_none()
        );

        app.apply(Action::LaunchAdd);
        app.input(Action::LaunchName, "Editor".into());
        app.input(Action::LaunchExe, exe.display().to_string());
        app.input(Action::LaunchArguments, r#"["{project}"]"#.into());
        app.apply(Action::Ok);
        settle(&mut app);
        let custom = app.shortcuts.selected;
        assert!(custom.is_custom());
        app.apply(Action::LaunchEdit(custom));
        assert!(app.modal == Some(Modal::Folder));
        let replacement = root.join("editor.exe");
        fs::write(&replacement, []).unwrap();
        app.input(Action::Address, replacement.display().to_string());
        app.apply(Action::Ok);
        settle(&mut app);
        let saved = service::project_launch::Preferences::load().unwrap();
        let config = saved.executable(custom).unwrap();
        assert_eq!(config.executable, replacement);
        assert_eq!(config.arguments, ["{project}"]);
        assert_eq!(saved.name(custom), "Editor");
        app.apply(Action::LaunchRemove(custom));
        app.apply(Action::LaunchKeep);
        assert!(app.shortcuts.targets(false).contains(&custom));
        app.apply(Action::LaunchRemove(custom));
        app.apply(Action::LaunchConfirmRemove(custom));
        settle(&mut app);
        assert!(!app.shortcuts.targets(false).contains(&custom));
        assert!(app.shortcuts.targets(true).is_empty());
        assert!(replacement.is_file());
    }

    #[test]
    fn gui_folder_preset_configuration_opens_picker_and_cancels_to_dropdown() {
        let mut app = App::new(Err("fixture".into()), Err("fixture".into()), false);
        app.open(Modal::Shortcuts);
        app.apply(Action::LaunchEdit(LaunchTarget::GoLand));
        assert!(app.modal == Some(Modal::Folder));
        assert!(app.projects.picking_executable);
        app.apply(Action::Cancel);
        assert!(app.modal == Some(Modal::Shortcuts));
        assert_eq!(
            app.focus,
            Some(Action::LaunchTarget(LaunchTarget::Explorer))
        );
        assert!(!app.projects.picking_executable);
        assert!(!app.shortcuts.working);
    }

    #[test]
    fn gui_folder_executable_picker_preserves_form_and_project() {
        let root = std::env::temp_dir().join(format!("cart-exe-picker-{}", std::process::id()));
        fs::create_dir(&root).unwrap();
        let _cleanup = Cleanup(root.clone());
        let bin = root.join("my app");
        fs::create_dir(&bin).unwrap();
        let exe = bin.join("Editor.EXE");
        fs::write(&exe, []).unwrap();
        let other = bin.join("notes.txt");
        fs::write(&other, []).unwrap();
        let mut app = App::new(Err("fixture".into()), Ok(root.clone()), false);
        app.projects.last_folder = Some(root.clone());
        app.open(Modal::Shortcuts);
        app.apply(Action::LaunchAdd);
        app.input(Action::LaunchName, "Editor".into());
        app.input(Action::LaunchArguments, r#"["{project}"]"#.into());
        let original = bin.join("previous.exe").display().to_string();
        app.input(Action::LaunchExe, original.clone());
        app.apply(Action::LaunchBrowse);
        assert!(app.modal == Some(Modal::Folder));
        app.apply(Action::Cancel);
        assert!(app.modal == Some(Modal::ShortcutSettings));
        assert_eq!(app.shortcuts.executable, original);
        let settle = |app: &mut App| {
            let deadline = Instant::now() + Duration::from_secs(5);
            while app.projects.tree.pending != 0 || app.projects.navigating() {
                assert!(Instant::now() < deadline);
                app.receive_folders();
                std::thread::sleep(Duration::from_millis(5));
            }
        };
        app.apply(Action::LaunchBrowse);
        settle(&mut app);
        assert!(app.projects.tree.is_selected(&bin));
        let (id, count) = app.projects.tree.children().unwrap();
        assert_eq!(count, 1);
        assert_eq!(app.projects.tree.path(id), Some(exe.clone()));
        assert!(
            app.projects
                .tree
                .rows()
                .any(|row| row.path == bin && row.has_children)
        );
        app.input(Action::Address, other.display().to_string());
        app.apply(Action::Ok);
        settle(&mut app);
        assert!(app.modal == Some(Modal::Folder));
        assert!(!app.error.is_empty());
        app.apply(Action::FolderRow(id));
        app.apply(Action::Ok);
        settle(&mut app);
        assert!(app.modal == Some(Modal::ShortcutSettings));
        assert_eq!(app.shortcuts.executable, exe.display().to_string());
        assert_eq!(app.shortcuts.edit_name, "Editor");
        assert_eq!(app.shortcuts.arguments, r#"["{project}"]"#);
        assert_eq!(app.projects.last_folder, Some(root.clone()));
        assert_eq!(app.projects.directory, Ok(root));
        assert!(app.projects.saved.is_empty());
        assert!(!app.projects.picking_executable);
    }

    #[test]
    fn gui_folder_late_restore_preserves_typed_address() {
        let mut app = App::new(Err("fixture".into()), Err("fixture".into()), false);
        let (wake, ready) = std::sync::mpsc::channel();
        app.projects.folder_wake = Some(std::sync::Arc::new(move || {
            let _ = wake.send(());
        }));
        app.projects.last_folder = Some(std::env::current_dir().unwrap());
        app.apply(Action::Folder);
        ready.recv_timeout(Duration::from_secs(5)).unwrap();
        app.input(Action::Address, r"D:\typing".into());
        app.receive_folders();
        assert_eq!(app.address, r"D:\typing");
        assert_eq!(app.projects.tree.pending, 0);
        app.apply(Action::Locate);
        app.dismiss();
        app.receive_folders();
        assert!(app.modal.is_none());
        assert_eq!(app.projects.tree.len, 0);
    }

    #[test]
    fn gui_version_details_escape_restores_the_opening_input_mode() {
        let mut app = App::new(Err("fixture".into()), Err("fixture".into()), false);
        app.update_local(local(&["21"], None));
        app.official = false;
        let row = app.row_action(0);
        for keyboard in [false, true] {
            app.keyboard = keyboard;
            app.focus = Some(row);
            app.apply(row);
            assert!(app.modal == Some(Modal::Info));
            app.keyboard = true;
            app.apply(Action::Cancel);
            assert_eq!(app.focus, Some(row));
            assert_eq!(app.keyboard, keyboard);
        }
    }

    #[test]
    fn gui_loading_delay_only_signals_work_still_running_after_deadline() {
        let now = Instant::now();
        let mut delay = LoadingDelay(Some(now + Duration::from_millis(200)));
        assert!(!delay.poll(true, now + Duration::from_millis(199)));
        assert!(delay.poll(true, now + Duration::from_millis(200)));
        assert!(!delay.poll(true, now + Duration::from_secs(1)));
        delay.start();
        assert!(!delay.poll(false, now + Duration::from_secs(1)));
    }

    #[test]
    fn gui_version_escape_from_install_confirmation_keeps_mouse_mode() {
        let mut app = App::new(Err("fixture".into()), Err("fixture".into()), false);
        app.focus = Some(Action::Official);
        app.open(Modal::Install);
        app.keyboard = true;
        app.apply(Action::Cancel);
        assert_eq!(app.focus, Some(Action::Official));
        assert!(!app.keyboard);
    }

    #[test]
    fn gui_version_row_stays_visible_over_global_button_and_fades_on_leave() {
        let mut app = App::new(Err("fixture".into()), Err("fixture".into()), false);
        let row = app.row_action(0);
        app.hover = Some(row);
        app.tick(0.06);
        assert!((app.hover_anim[&row] - 0.5).abs() < 0.01);
        app.hover = Some(app.global_action(0));
        app.tick(0.06);
        assert_eq!(app.hover_anim[&row], 1.);
        app.hover = None;
        app.tick(0.06);
        assert!((app.hover_anim[&row] - 0.5).abs() < 0.01);
    }

    #[test]
    fn local_update_keeps_the_exact_selection_and_ignores_stale_row_actions() {
        let mut app = App::new(
            Ok(r"D:\cart-fixture".into()),
            Ok(r"D:\cart-fixture".into()),
            false,
        );
        app.update_local(local(&["21", "21.0.9", "8"], Some("21.0.9")));
        assert_eq!(app.global_label(0), "21.0.9");
        app.detail(0, false);
        let exact_global = app.global_action(1);
        app.focus = Some(exact_global);
        app.apply(exact_global);
        assert_eq!(app.selected, "21");
        app.update_local(local(&["21", "21.0.9", "22", "8"], Some("21")));
        assert_eq!(app.global_label(0), "21");
        assert!(app.is_current(0, "21"));
        assert_eq!(app.selected, "21");
        app.apply(Action::Cancel);
        assert_eq!(app.focus, Some(app.row_action(2)));
        app.apply(exact_global);
        assert!(app.modal.is_none());
        app.update_local(local(&["21", "22"], None));
        assert_eq!(app.global_label(0), "Not set");
    }

    #[test]
    fn a_custom_tool_has_local_rows_and_no_official_tab() {
        let mut app = App::new(
            Err("CART_INSTALL_ROOT is missing".into()),
            Ok(r"D:\cart-fixture".into()),
            false,
        );
        let mut fixture = local(&[], None);
        fixture
            .inventory
            .as_mut()
            .unwrap()
            .insert("c++".into(), BTreeMap::new());
        app.update_local(fixture);
        app.apply(Action::Filter(ToolFilter::Custom));
        assert_eq!(app.home_tools(), [BUILTIN_COUNT]);
        app.apply(Action::Tool(BUILTIN_COUNT));
        app.apply(Action::Official);
        assert!(!app.official);
        assert_eq!(app.tools[app.tool].id, "c++");
        app.apply(Action::Back);
        assert_eq!(app.page, Page::Home);
        assert_eq!(app.focus, Some(Action::Tool(BUILTIN_COUNT)));
        assert_eq!(app.home_scroll, 0);
    }

    #[test]
    fn project_edit_reparses_real_sources_and_keeps_feedback_and_focus() {
        let root = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
            .join("target")
            .join(format!("gui-project-view-{}", std::process::id()));
        let _cleanup = Cleanup(root.clone());
        let parent = root.join("parent 项目");
        let child = parent.join("child");
        let parent_file = parent.join("cart.toml");
        let child_file = child.join("cart.toml");
        let tools = root.join("tools");
        let java = tools.join("java/21/bin/java.exe");
        let broken = tools.join("java/25");
        fs::create_dir_all(&child).unwrap();
        fs::create_dir_all(java.parent().unwrap()).unwrap();
        fs::create_dir_all(&broken).unwrap();
        fs::write(&java, b"fixture").unwrap();
        fs::write(tools.join("tools.toml"), "[tools.'c++']\nexe = 'c++.exe'\n").unwrap();
        let parent_text = "[tools]\nnode = { version = '22.1.0' }\n'c++' = { version = '2' }\n";
        let child_text = "\u{feff}# retained\r\n[other]\r\nvalue = 'content'\r\n";
        fs::write(&parent_file, parent_text).unwrap();
        fs::write(&child_file, child_text).unwrap();
        let (initial, explicit) =
            startup_directory(["--project".into(), child.as_os_str().into()].into_iter());
        assert_eq!(initial.as_ref().unwrap(), &child);
        assert!(explicit);
        let mut app = App::new(Ok(tools.clone()), Ok(child.clone()), false);
        let saved_file = root.join("user-state/projects.txt");
        app.projects.saved_file = Some(saved_file.clone());
        app.settings[1] = false;
        let mut snapshot = local(&["21", "25"], Some("21"));
        snapshot.custom = service::custom::catalog(&tools);
        let rows = snapshot
            .inventory
            .as_mut()
            .unwrap()
            .get_mut("java")
            .unwrap();
        rows.get_mut("21").unwrap().home = tools.join("java/21");
        rows.get_mut("21").unwrap().exe = java.clone();
        rows.get_mut("25").unwrap().executable_exists = false;
        snapshot
            .globals
            .as_mut()
            .unwrap()
            .get_mut("java")
            .unwrap()
            .bin = java.parent().unwrap().display().to_string();
        app.update_local(snapshot);
        let settle = |app: &mut App| {
            let deadline = Instant::now() + Duration::from_secs(5);
            while (app.projects.busy()
                || app.projects.tree.pending > 0
                || app.projects.navigating())
                && Instant::now() < deadline
            {
                app.receive_folders();
                app.receive_work();
                std::thread::sleep(Duration::from_millis(5));
            }
            assert!(!app.projects.busy());
            assert_eq!(app.projects.tree.pending, 0);
            assert!(!app.projects.navigating());
        };
        app.apply(Action::Project);
        settle(&mut app);
        assert!(app.projects.saved.is_empty());
        assert_eq!(app.resolution(0).source, VersionSource::Global);
        assert_eq!(app.resolution(1).source, VersionSource::Parent);
        assert_eq!(
            app.resolution(1).location.unwrap(),
            parent_file.to_string_lossy()
        );
        let custom = app.tools.iter().position(|tool| tool.id == "c++").unwrap();
        assert_eq!(app.resolution(custom).status, VersionStatus::NoOfficial);
        app.apply(Action::ProjectFix(custom));
        assert!(app.modal == Some(Modal::Manage(Dialog::Import)));
        assert_eq!(app.custom.id, "c++");
        assert_eq!(app.custom.version, "2");
        app.apply(Action::Cancel);
        app.tool = 0;
        app.reset_draft();
        assert_eq!(app.project_issues(), 0);
        assert_eq!(app.project_choices(), ["21"]);
        assert!(app.own_project_entry().is_none());

        app.apply(Action::Draft);
        assert_eq!(app.draft, "21");
        app.apply(Action::Choice(0));
        settle(&mut app);
        assert_eq!(app.resolution(0).source, VersionSource::Global);
        assert_eq!(fs::read_to_string(&child_file).unwrap(), child_text);
        app.apply(Action::Draft);
        app.apply(Action::Save);
        settle(&mut app);
        assert_eq!(app.resolution(0).source, VersionSource::Current);
        assert_eq!(app.resolution(0).status, VersionStatus::Installed);
        assert_eq!(app.focus, Some(Action::Draft));
        assert!(app.just_saved());
        let written = fs::read_to_string(&child_file).unwrap();
        assert!(written.starts_with(child_text));
        assert!(!written.replace("\r\n", "").contains('\n'));
        app.apply(Action::Remove);
        app.apply(Action::Ok);
        settle(&mut app);
        assert_eq!(app.resolution(0).source, VersionSource::Global);
        assert_eq!(fs::read_to_string(&parent_file).unwrap(), parent_text);
        assert_eq!(app.logs.last().unwrap(), "Folder override removed");
        app.project_note("无法写入项目配置", true);
        app.note("无关后台反馈");
        assert!(app.project_diagnostic().contains("无法写入项目配置"));

        app.focus = Some(Action::Folder);
        app.projects.last_folder = Some(parent.clone());
        app.apply(Action::Folder);
        settle(&mut app);
        assert!(app.projects.tree.is_selected(&parent));
        assert!(app.projects.tree.rows().any(|row| row.path == child));
        app.input(Action::Address, child.join("missing").display().to_string());
        app.apply(Action::Locate);
        settle(&mut app);
        assert!(app.projects.saved.is_empty());
        assert!(!app.error.is_empty());
        app.input(Action::Address, parent.display().to_string());
        app.apply(Action::Locate);
        settle(&mut app);
        app.apply(Action::Ok);
        settle(&mut app);
        assert_eq!(app.focus, Some(Action::Folder));
        assert_eq!(app.projects.saved, [parent.clone()]);
        assert_eq!(app.resolution(1).source, VersionSource::Current);

        fs::write(&parent_file, "[invalid").unwrap();
        app.load_project(true);
        settle(&mut app);
        assert!(app.project_diagnostic().contains("cart.toml"));
        assert_eq!(app.resolution(0).status, VersionStatus::Unavailable);
        assert!(!app.can_save_project());
        assert_eq!(fs::read_to_string(&parent_file).unwrap(), "[invalid");

        fs::write(&child_file, "[tools]\nnode = { version = '22.15.0' }\n").unwrap();
        app.select_project_directory(&child);
        settle(&mut app);
        assert!(
            app.project_diagnostic()
                .contains(parent_file.to_str().unwrap())
        );
        assert_eq!(app.resolution(1).status, VersionStatus::Unavailable);
        assert_eq!(app.project_issues(), 1);
        app.apply(Action::ProjectTool(1));
        assert_eq!(
            app.own_project_entry().and_then(Option::as_deref),
            Some("22.15.0")
        );
        assert!(app.project_can_install());
        app.apply(Action::ProjectOfficial);
        assert_eq!(app.page, Page::Detail);
        app.apply(Action::Back);
        settle(&mut app);
        assert_eq!(app.focus, Some(Action::ProjectTool(1)));
        app.apply(Action::ProjectTool(0));
        app.apply(Action::Draft);
        app.apply(Action::Choice(0));
        app.apply(Action::Save);
        settle(&mut app);
        assert_eq!(
            app.own_project_entry().and_then(Option::as_deref),
            Some("21")
        );
        assert!(app.project_diagnostic().contains("Reload failed"));
        assert_eq!(fs::read_to_string(&parent_file).unwrap(), "[invalid");

        // A fresh window reloads the account list. Removing the active entry
        // preserves its working directory and project configuration.
        let child_before_removal = fs::read(&child_file).unwrap();
        let mut reopened = App::new(Ok(tools), Ok(child.clone()), false);
        reopened.projects.saved_file = Some(saved_file);
        reopened.apply(Action::Projects);
        assert_eq!(reopened.projects.saved, [child.clone(), parent.clone()]);
        reopened.apply(Action::RemoveSavedProject(0));
        assert_eq!(reopened.projects.saved, [parent.clone()]);
        assert_eq!(reopened.projects.directory, Ok(child));
        assert_eq!(fs::read(child_file).unwrap(), child_before_removal);
        app.apply(Action::Projects);
        assert_eq!(app.projects.saved, [parent]);
    }
}
