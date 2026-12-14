use super::{demo, paint::R};
use cart::gui_service::{
    self as service, GlobalSelection, LocalInstallation, LocalInventory, LocalSnapshot,
    OfficialPackage, RefreshReport, ReleaseCatalog,
};
use std::{
    borrow::Cow,
    collections::{BTreeMap, BTreeSet, HashMap},
    path::PathBuf,
    sync::mpsc::{self, Receiver, Sender},
    time::{Duration, Instant},
};
#[path = "install.rs"]
mod install;
use install::TaskView;
pub const HOME_TOOLS: usize = 4;
const SAMPLE_RULES: &str = concat!(
    "# 示例工具规则\r\n",
    "[tools.\"c++\"]\r\n",
    "exe = 'bin\\c++.exe'\r\n",
    "version_args = [\"--version\"]"
);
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
    PreviousTools,
    NextTools,
    Pick,
    Tool(usize),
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
    Log,
    Cancel,
    Ok,
    Expand,
    CopyInstall(InstallField),
    UndoGlobal,
    Toggle(usize),
    Rules,
    Shims,
    ProjectTool(usize),
    Draft,
    Choice(usize),
    Save,
    Remove,
    Folder,
    Projects,
    FolderRow(usize),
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
    Pick,
    Install,
    InstallProgress,
    InstallError,
    Info,
    Global,
    UndoGlobal,
    Import,
    Log,
    Rules,
    Folder,
    Projects,
    Draft,
    Remove,
}
#[derive(Clone)]
pub struct Project {
    pub path: String,
    pub own: [String; 4],
    pub parent: [String; 4],
}
#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug)]
pub enum InstallField {
    Path,
    Package,
    Digest,
}

impl InstallField {
    pub fn label(self) -> &'static str {
        match self {
            Self::Path => "安装路径",
            Self::Package => "文件名",
            Self::Digest => "SHA-256",
        }
    }
}

pub struct VersionScrollbar {
    pub track: R,
    pub thumb: R,
    pub max_offset: usize,
}
impl VersionScrollbar {
    pub fn offset_at(&self, y: f32, grab: f32) -> usize {
        let fraction = (y - self.track.y - grab) / (self.track.h - self.thumb.h);
        (fraction.clamp(0., 1.) * self.max_offset as f32).round() as usize
    }
}

#[derive(Default)]
pub struct CatalogState {
    pub data: ReleaseCatalog,
    pub work: Option<CatalogWork>,
    pub refresh_notice: Option<(String, bool)>,
}

#[derive(PartialEq, Eq, Clone, Copy)]
pub enum CatalogWork {
    Read,
    Refresh,
}

enum WorkResult {
    Local(LocalSnapshot, Option<String>),
    GlobalError(String),
    Cached(usize, ReleaseCatalog),
    Refreshed(usize, RefreshReport),
}

#[derive(Default)]
struct VersionView {
    focus: Option<String>,
    origin: Option<String>,
    top: Option<String>,
}

pub struct App {
    pub page: Page,
    pub modal: Option<Modal>,
    pub tool: usize,
    pub tools: Vec<demo::Tool>,
    pub local: Vec<Vec<String>>,
    pub home_page: usize,
    pub root: Result<PathBuf, String>,
    inventory: LocalInventory,
    globals: BTreeMap<String, GlobalSelection>,
    pub inventory_error: Option<String>,
    pub globals_error: Option<String>,
    pub local_loading: bool,
    pub global_work: bool,
    catalogs: [CatalogState; HOME_TOOLS],
    messages: Receiver<WorkResult>,
    sender: Sender<WorkResult>,
    rows_revision: u64,
    pub official: bool,
    pub filter: String,
    pub exact: bool,
    pub selected: String,
    pub selected_package: Option<OfficialPackage>,
    pub selected_installation: Option<LocalInstallation>,
    selected_global_bin: Option<String>,
    pub projects: Vec<Project>,
    pub project: usize,
    pub draft: String,
    pub address: String,
    pub location: String,
    pub children_open: bool,
    pub tree_t: f32,
    pub settings: [bool; 2],
    pub rules: String,
    pub rule_edit: String,
    pub zip: PathBuf,
    pub import_version: String,
    pub hash: String,
    pub overwrite: bool,
    pub task: Option<TaskView>,
    pub close_after_task: bool,
    install_feedback: Option<(Vec<service::install::Item>, Instant)>,
    pub error: String,
    pub expanded: bool,
    pub copy_feedback: Option<(InstallField, bool)>,
    pub status: String,
    status_until: Option<Instant>,
    saved_until: Option<Instant>,
    pub logs: Vec<String>,
    pub hits: Vec<(Action, R)>,
    pub focus: Option<Action>,
    pub origin: Option<Action>,
    pub hover: Option<Action>,
    pub pressed: Option<Action>,
    pub keyboard: bool,
    pub hover_anim: HashMap<Action, f32>,
    pub press_anim: HashMap<Action, f32>,
    pub switches: [f32; 2],
    pub scroll: usize,
    pub version_rows: usize,
    pub version_scrollbar: Option<VersionScrollbar>,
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
    pub fn new(root: Result<PathBuf, String>) -> Self {
        let tools = demo::tools();
        let project = Project {
            path: r"D:\Projects\storefront".into(),
            own: ["17.0.17".into(), "".into(), "".into(), "3.13.7".into()],
            parent: ["".into(), "".into(), "1.25.0".into(), "".into()],
        };
        let (sender, messages) = mpsc::channel();
        Self {
            page: Page::Home,
            modal: None,
            tool: 0,
            local: vec![Vec::new(); tools.len()],
            tools,
            home_page: 0,
            root,
            inventory: BTreeMap::new(),
            globals: BTreeMap::new(),
            inventory_error: None,
            globals_error: None,
            local_loading: false,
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
            selected_installation: None,
            selected_global_bin: None,
            projects: vec![project],
            project: 0,
            draft: String::new(),
            address: String::new(),
            location: String::new(),
            children_open: false,
            tree_t: 1.,
            settings: [true; 2],
            rules: SAMPLE_RULES.into(),
            rule_edit: String::new(),
            zip: PathBuf::new(),
            import_version: String::new(),
            hash: String::new(),
            overwrite: false,
            task: None,
            close_after_task: false,
            install_feedback: None,
            error: String::new(),
            expanded: false,
            copy_feedback: None,
            status: "就绪".into(),
            status_until: None,
            saved_until: None,
            logs: vec![],
            hits: vec![],
            focus: Some(Action::Tool(0)),
            origin: None,
            hover: None,
            pressed: None,
            keyboard: false,
            hover_anim: HashMap::new(),
            press_anim: HashMap::new(),
            switches: [1.; 2],
            scroll: 0,
            version_rows: 1,
            version_scrollbar: None,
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
    pub fn start(&mut self) {
        self.load_local(false);
        self.read_catalogs();
    }

    fn load_local(&mut self, force: bool) {
        if self.local_loading || self.global_work {
            return;
        }
        self.local_loading = true;
        let root = self.root.clone();
        let daemon = self.settings[1];
        let sender = self.sender.clone();
        std::thread::spawn(move || {
            let snapshot =
                service::local_snapshot(root.as_deref().map_err(String::as_str), daemon, true);
            let _ = sender.send(WorkResult::Local(
                snapshot,
                force.then(|| "已刷新本机工具".into()),
            ));
        });
    }

    fn read_catalogs(&mut self) {
        for tool in 0..self.catalogs.len() {
            self.load_catalog(tool, CatalogWork::Read);
        }
    }

    fn load_catalog(&mut self, tool: usize, work: CatalogWork) {
        let (Some(state), Ok(root)) = (self.catalogs.get_mut(tool), &self.root) else {
            return;
        };
        if state.work.is_some() {
            return;
        }
        state.work = Some(work);
        let root = root.clone();
        let name = self.tools[tool].id.clone();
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
            || self.global_work
            || self.task.is_some()
            || self.catalogs.iter().any(|catalog| catalog.work.is_some())
    }

    pub fn receive_work(&mut self) -> bool {
        let mut changed = false;
        while let Ok(result) = self.messages.try_recv() {
            changed = true;
            match result {
                WorkResult::Local(snapshot, feedback) => {
                    let global_work = self.global_work;
                    self.local_loading = false;
                    self.global_work = false;
                    if global_work {
                        self.dismiss();
                    }
                    self.update_local(snapshot);
                    let errors: Vec<_> =
                        [self.inventory_error.as_ref(), self.globals_error.as_ref()]
                            .into_iter()
                            .flatten()
                            .cloned()
                            .collect();
                    if let Some(feedback) = feedback {
                        let status = if errors.is_empty() {
                            feedback
                        } else if global_work {
                            format!("{feedback} · {}", errors.join("；"))
                        } else {
                            errors.join("；")
                        };
                        self.note(status);
                    } else {
                        self.logs.extend(errors);
                    }
                }
                WorkResult::GlobalError(error) => {
                    self.global_work = false;
                    self.error.clone_from(&error);
                    self.note(error);
                }
                WorkResult::Cached(tool, data) => self.update_catalog(tool, data),
                WorkResult::Refreshed(tool, mut report) => {
                    let name = self.tools[tool].name.clone();
                    let failed = !report.failures.is_empty();
                    if failed && report.updated_sections == 0 && report.catalog.cached_sections == 0
                    {
                        let previous = std::mem::take(&mut self.catalogs[tool].data);
                        if previous.cached_sections > 0 {
                            report.catalog.cached_sections = previous.cached_sections;
                            report.catalog.oldest_age_minutes = previous.oldest_age_minutes;
                            report.catalog.packages = previous.packages;
                        }
                    }
                    let status = match (report.updated_sections, report.write_failures) {
                        _ if !failed => "官方版本已刷新",
                        (0, 0) if report.catalog.cached_sections == 0 => "刷新失败",
                        (0, 0) => "刷新失败 · 使用已有缓存",
                        (0, _) if report.catalog.cached_sections == 0 => {
                            "刷新失败 · 无法写入共享缓存"
                        }
                        (0, _) => "无法写入共享缓存 · 使用已有缓存",
                        (_, 0) => "部分系列刷新失败",
                        _ => "部分系列刷新失败 · 共享缓存写入失败",
                    }
                    .to_owned();
                    self.catalogs[tool].refresh_notice = Some((status.clone(), failed));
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
                    self.update_catalog(tool, report.catalog);
                    self.note(feedback);
                }
            }
        }
        self.receive_install() || changed
    }

    fn update_local(&mut self, snapshot: LocalSnapshot) {
        let view = self.capture_versions();
        let current = self.tools[self.tool].id.clone();
        let home_focus = match self.focus {
            Some(Action::Tool(i)) => Some(self.tools[i].id.clone()),
            _ => None,
        };
        self.inventory_error = snapshot
            .inventory
            .as_ref()
            .err()
            .map(|error| format!("无法读取本机清单 · {error}"));
        self.globals_error = snapshot
            .globals
            .as_ref()
            .err()
            .map(|error| format!("无法读取全局选择 · {error}"));
        self.inventory = snapshot.inventory.unwrap_or_default();
        self.globals = snapshot.globals.unwrap_or_default();
        let mut names: BTreeSet<_> = self
            .inventory
            .keys()
            .chain(self.globals.keys())
            .cloned()
            .collect();
        if self.page == Page::Detail {
            names.insert(current.clone());
        }
        self.tools.truncate(HOME_TOOLS);
        for tool in &self.tools {
            names.remove(&tool.id);
        }
        self.tools.extend(names.into_iter().map(demo::Tool::custom));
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
        self.home_page = self.home_page.min(self.last_home_page());
        if let Some(name) = home_focus {
            self.focus = Some(
                self.tools
                    .iter()
                    .position(|tool| tool.id == name)
                    .map_or(Action::Refresh, Action::Tool),
            );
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
            self.logs.push(format!(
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

    pub fn last_home_page(&self) -> usize {
        (self.tools.len() - 1) / HOME_TOOLS
    }

    pub fn global(&self, tool: usize) -> Option<&GlobalSelection> {
        self.globals.get(&self.tools[tool].id)
    }

    pub fn global_label(&self, tool: usize) -> String {
        let Some(selection) = self.global(tool) else {
            return if self.globals_error.is_some() {
                "读取失败"
            } else {
                "未设置"
            }
            .into();
        };
        let version = selection.version.as_deref().unwrap_or("");
        if !selection.available {
            return if version.is_empty() {
                "已失效".into()
            } else {
                format!("{version} · 失效")
            };
        }
        if self.inventory_error.is_none() && !self.is_current(tool, version) {
            return format!("{version} · 外部");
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
        self.catalogs.get(self.tool)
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
    pub fn resolve(&self, i: usize) -> (&str, &str) {
        let p = &self.projects[self.project];
        let global = self
            .global(i)
            .filter(|selection| selection.available)
            .and_then(|selection| selection.version.as_deref())
            .unwrap_or_default();
        for (v, src) in [
            (p.own[i].as_str(), "当前目录"),
            (p.parent[i].as_str(), "父目录"),
            (global, "账户全局"),
        ] {
            if !v.is_empty() {
                return (v, src);
            }
        }
        ("", "未配置")
    }
    pub fn reset_draft(&mut self) {
        let own = &self.projects[self.project].own[self.tool];
        self.draft.clear();
        if self.local[self.tool].contains(own) {
            self.draft.push_str(own);
        }
    }
    pub fn missing(&self) -> Vec<(usize, String)> {
        (0..4)
            .filter_map(|i| {
                let (v, _) = self.resolve(i);
                (!v.is_empty() && !self.local[i].iter().any(|s| s == v)).then(|| (i, v.into()))
            })
            .collect()
    }
    pub fn note(&mut self, s: impl Into<String>) {
        self.status = s.into();
        self.logs.push(self.status.clone());
        self.status_until = Some(Instant::now() + Duration::from_secs(5));
        self.status_t = 0.;
    }
    pub fn just_saved(&self) -> bool {
        self.saved_until.is_some()
    }
    pub fn feedback_deadline(&self) -> Option<Instant> {
        self.status_until
            .into_iter()
            .chain(self.saved_until)
            .chain(self.install_feedback.as_ref().map(|(_, until)| *until))
            .min()
    }
    pub fn expire_feedback(&mut self, now: Instant) -> bool {
        let status_expired = self.status_until.is_some_and(|until| now >= until);
        let inline_expired = self.saved_until.is_some_and(|until| now >= until);
        if status_expired {
            self.clear_status();
        }
        if inline_expired {
            self.saved_until = None;
        }
        let install_expired = self
            .install_feedback
            .as_ref()
            .is_some_and(|(_, until)| now >= *until);
        if install_expired {
            self.install_feedback = None;
        }
        status_expired || inline_expired || install_expired
    }
    fn clear_status(&mut self) {
        self.status_until = None;
        self.status = "就绪".into();
        self.status_t = 1.;
    }
    fn clear_feedback(&mut self) {
        self.clear_status();
        self.saved_until = None;
        self.install_feedback = None;
    }
    pub fn open(&mut self, m: Modal) {
        if self.modal.is_none() {
            self.origin = self.focus;
        }
        self.modal = Some(m);
        self.active_edit = None;
        self.overlay_scroll = 0;
        self.overlay_max_scroll = 0;
        self.error.clear();
        self.expanded = false;
        self.copy_feedback = None;
        self.focus = Some(if m == Modal::Pick {
            Action::Tool(0)
        } else {
            Action::Cancel
        });
        self.start = Instant::now();
    }
    pub fn dismiss(&mut self) {
        self.modal = None;
        self.active_edit = None;
        self.focus = self.origin.take();
        self.error.clear();
        self.copy_feedback = None;
    }
    pub fn detail(&mut self, i: usize, official: bool) {
        self.dismiss();
        self.clear_feedback();
        self.page = Page::Detail;
        self.tool = i;
        self.home_page = i / HOME_TOOLS;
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
        self.load_catalog(i, CatalogWork::Read);
    }
    pub fn apply(&mut self, a: Action) {
        use Action::*;
        if self.global_work && self.modal.is_some() {
            return;
        }
        if self.task.is_some() && !matches!(a, Cancel | Ok | ScrollUp | ScrollDown) {
            return;
        }
        match a {
            Home | Project | Settings | Back => {
                let page = match a {
                    Project => Page::Project,
                    Settings => Page::Settings,
                    _ => Page::Home,
                };
                if self.page != page {
                    self.clear_feedback();
                    self.page = page;
                    if page == Page::Project {
                        self.tool = self.tool.min(HOME_TOOLS - 1);
                        self.reset_draft();
                    }
                }
                self.focus = Some(if a == Back { Tool(self.tool) } else { a });
                self.scroll = 0;
            }
            Tool(i) if i < self.tools.len() => self.detail(
                i,
                self.modal == Some(Modal::Pick) || (i < HOME_TOOLS && self.local[i].is_empty()),
            ),
            Tool(_) => {}
            Pick => self.open(Modal::Pick),
            PreviousTools | NextTools => {
                let delta = if a == NextTools { 1 } else { -1 };
                self.home_page = self
                    .home_page
                    .saturating_add_signed(delta)
                    .min(self.last_home_page());
                self.focus = Some(Tool(self.home_page * HOME_TOOLS));
            }
            Local | Official => {
                if self.official == (a == Official) || a == Official && self.tool >= HOME_TOOLS {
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
            Expand => self.expanded = !self.expanded,
            UndoGlobal => {
                if let Some(global) = self.global(self.tool) {
                    self.selected_global_bin = Some(global.bin.clone());
                    self.open(Modal::UndoGlobal);
                }
            }
            Import => {
                self.zip.clear();
                self.hash.clear();
                self.overwrite = false;
                self.import_version.clear();
                self.open(Modal::Import)
            }
            Overwrite => self.overwrite = !self.overwrite,
            Cancel if self.task.is_some() => self.cancel_install(),
            Cancel => self.dismiss(),
            Ok => self.confirm(),
            Toggle(i) => {
                self.settings[i] = !self.settings[i];
                self.note(format!(
                    "{}已{}",
                    ["PowerShell 自动切换", "后台加速"][i],
                    if self.settings[i] { "启用" } else { "关闭" }
                ));
            }
            Rules => {
                self.rule_edit = self.rules.clone();
                self.open(Modal::Rules);
                self.active_edit = Some(Rules)
            }
            Shims => self.note("工具启动器已模拟刷新"),
            Refresh => {
                self.load_local(true);
                self.read_catalogs();
            }
            RefreshOfficial => {
                if self.page == Page::Detail && self.modal.is_none() && self.official {
                    self.load_catalog(self.tool, CatalogWork::Refresh);
                }
            }
            Log => self.open(Modal::Log),
            ProjectTool(i) => {
                if self.tool != i {
                    self.tool = i;
                    self.clear_feedback();
                    self.reset_draft();
                }
            }
            Draft => self.open(Modal::Draft),
            Choice(i) => {
                if self.modal == Some(Modal::Draft) {
                    if self.draft != self.local[self.tool][i] && self.just_saved() {
                        self.saved_until = None;
                    }
                    self.draft = self.local[self.tool][i].clone();
                } else if self.project != i {
                    self.project = i;
                    self.clear_feedback();
                    self.reset_draft();
                }
                self.dismiss()
            }
            Save => {
                let own = &mut self.projects[self.project].own[self.tool];
                if *own != self.draft && self.local[self.tool].contains(&self.draft) {
                    own.clone_from(&self.draft);
                    self.note(format!(
                        "已保存项目版本 · {} {}",
                        self.tools[self.tool].name, self.draft
                    ));
                    self.saved_until = Some(Instant::now() + Duration::from_secs(3));
                    self.focus = Some(Draft);
                }
            }
            Remove => self.open(Modal::Remove),
            Projects => self.open(Modal::Projects),
            Folder => {
                self.address = self.projects[self.project].path.clone();
                self.location = self.address.clone();
                self.children_open = false;
                self.open(Modal::Folder)
            }
            Locate => {
                if let Some(path) =
                    normalize_dir(&self.address.trim().trim_matches('"').replace('/', "\\"))
                {
                    self.location = path.clone();
                    self.address = path;
                    self.children_open = false;
                    self.tree_t = 0.;
                    self.overlay_scroll = 0;
                    self.error.clear();
                } else {
                    self.error = "请输入带盘符的完整目录".into();
                }
            }
            FolderRow(i) => {
                if let Some(p) = self.folders().get(i) {
                    self.children_open = self.location != *p || !self.children_open;
                    self.location = p.clone();
                    self.tree_t = 0.;
                    self.error.clear();
                    self.address = p.clone();
                    self.overlay_scroll = 0;
                }
            }
            ScrollUp => self.overlay_scroll = self.overlay_scroll.saturating_sub(1),
            ScrollDown => {
                self.overlay_scroll = (self.overlay_scroll + 1).min(self.overlay_max_scroll)
            }
            Min | Max | Close | Zip | CopyInstall(_) => {}
        }
    }
    pub fn folders(&self) -> Vec<String> {
        let mut v: Vec<String> = [r"C:\", r"D:\", r"E:\"].map(String::from).into();
        let children: &[(&str, &[&str])] = &[
            (r"C:\", &["Users", "Windows"]),
            (r"C:\Users", &["Demo"]),
            (r"C:\Users\Demo", &["Desktop", "Documents", "Downloads"]),
            (r"D:\", &["Projects", "Tools"]),
            (r"D:\Projects", &["cart", "storefront", "sandbox"]),
            (r"D:\Projects\storefront", &["src", "tests"]),
            (r"E:\", &["Archives"]),
        ];
        let mut p = std::path::Path::new(&self.location);
        while p.is_absolute() {
            let s = p.to_string_lossy().to_string();
            if self.children_open
                && s == self.location
                && let Some((_, names)) = children
                    .iter()
                    .find(|(path, _)| s.eq_ignore_ascii_case(path))
            {
                for name in *names {
                    v.push(p.join(name).to_string_lossy().into_owned());
                }
            }
            if !v.contains(&s) {
                v.push(s)
            }
            let Some(parent) = p.parent() else { break };
            p = parent;
        }
        v.sort();
        v.dedup();
        v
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
                let Some(install) = self.installation(self.tool, version).cloned() else {
                    return;
                };
                let make_global = matches!(action, Action::Global(..));
                if make_global && (self.local_loading || !install.executable_exists) {
                    return;
                }
                self.selected.clone_from(version);
                self.selected_installation = Some(install);
                self.selected_package = None;
                self.open(if make_global {
                    Modal::Global
                } else {
                    Modal::Info
                });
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
                return;
            }
        };
        self.global_work = true;
        self.error.clear();
        let tool = self.tools[self.tool].id.clone();
        let name = self.tools[self.tool].name.clone();
        let version = self.selected.clone();
        let install = self.selected_installation.clone();
        let bin = self.selected_global_bin.clone();
        let daemon = self.settings[1];
        let sender = self.sender.clone();
        std::thread::spawn(move || {
            let result = if undo {
                bin.ok_or_else(|| "缺少全局选择，请刷新后重试。".to_owned())
                    .and_then(|bin| service::unset_global(&tool, &bin))
                    .map(|removed| {
                        if removed {
                            format!("已撤销 {name} 的账户全局版本")
                        } else {
                            format!("{name} 未设置账户全局版本")
                        }
                    })
            } else {
                install
                    .ok_or_else(|| "缺少本机安装，请刷新后重试。".to_owned())
                    .and_then(|install| service::set_global(&root, &tool, &version, &install))
                    .map(|()| format!("已将 {name} {version} 设为账户全局版本"))
            };
            let message = match result {
                Ok(feedback) => WorkResult::Local(
                    service::local_snapshot(Ok(&root), daemon, true),
                    Some(feedback),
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
            Install | Import => {
                self.confirm_install(m);
                return;
            }
            InstallProgress => {
                self.approve_install();
                return;
            }
            Global | UndoGlobal => {
                self.change_global(m == UndoGlobal);
                return;
            }
            Rules => {
                self.rules = self.rule_edit.clone();
                self.note("示例 tools.toml 已保存")
            }
            Remove => {
                self.projects[self.project].own[self.tool].clear();
                self.reset_draft();
                self.saved_until = None;
                self.origin = Some(if self.local[self.tool].is_empty() {
                    Action::ProjectTool(self.tool)
                } else {
                    Action::Draft
                });
                self.note("已移除当前目录覆盖")
            }
            Folder => {
                let raw = self.address.trim().trim_matches('"').replace('/', "\\");
                let Some(path) = normalize_dir(&raw) else {
                    self.error = "请输入带盘符的完整目录".into();
                    return;
                };
                let project = self
                    .projects
                    .iter()
                    .position(|p| p.path.eq_ignore_ascii_case(&path))
                    .unwrap_or_else(|| {
                        self.projects.push(super::model::Project {
                            path,
                            own: Default::default(),
                            parent: Default::default(),
                        });
                        self.projects.len() - 1
                    });
                if self.project != project {
                    self.project = project;
                    self.clear_feedback();
                    self.reset_draft();
                }
                self.note("已选择项目目录")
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
            Action::Rules => self.rule_edit = s,
            Action::Address => self.address = s,
            Action::Version => self.import_version = s,
            Action::Hash => self.hash = s,
            _ => {}
        }
    }
    pub fn value(&self, a: Action) -> &str {
        match a {
            Action::Search => &self.filter,
            Action::Rules => &self.rule_edit,
            Action::Address => &self.address,
            Action::Version => &self.import_version,
            Action::Hash => &self.hash,
            _ => "",
        }
    }
    pub fn install_value(&self, field: InstallField) -> Option<Cow<'_, str>> {
        if self.modal == Some(Modal::InstallProgress) && field == InstallField::Path {
            return self
                .task
                .as_ref()?
                .replace_path
                .as_deref()
                .map(Cow::Borrowed);
        }
        if self.modal != Some(Modal::Install) {
            return None;
        }
        let package = self.selected_package.as_ref()?;
        match field {
            InstallField::Path => Some(
                service::official_install_path(self.root.as_ref().ok()?, package)
                    .to_string_lossy()
                    .into_owned()
                    .into(),
            ),
            InstallField::Package => Some(package.filename().into()),
            InstallField::Digest => package.sha256().map(Cow::Borrowed),
        }
    }
    pub fn control_name(&self, id: Action) -> String {
        use Action::*;
        match id {
            Home => "本机工具",
            Project => "项目",
            Settings => "设置",
            Min => "最小化",
            Max => "最大化或还原",
            Close => "关闭窗口",
            Refresh => "刷新",
            RefreshOfficial => "刷新官方版本",
            PreviousTools => "上一组工具",
            NextTools => "下一组工具",
            Pick => "安装版本",
            Back => "返回本机工具",
            Import => "导入 ZIP",
            Local => "已安装",
            Official => "官方版本",
            Search => "搜索版本号或系列",
            Exact => "精确匹配",
            Clear => "清除筛选",
            Log => "操作日志",
            Cancel if self.task.as_ref().is_some_and(|task| task.close_offer) => "继续任务",
            Cancel if self.task.is_some() => "取消任务",
            Cancel => "关闭或取消",
            Ok if self.task.as_ref().is_some_and(|task| task.close_offer) => "取消任务并退出",
            Ok if self
                .task
                .as_ref()
                .is_some_and(|task| task.replace_path.is_some()) =>
            {
                "覆盖安装"
            }
            Ok => "确认",
            Expand => "安装包及校验值",
            CopyInstall(field) => return format!("复制{}", field.label()),
            UndoGlobal => "撤销全局设置",
            Rules => "编辑 tools.toml",
            Shims => "刷新工具启动器",
            Draft => "改用本机版本",
            Save => "保存项目版本",
            Remove => "移除本目录设置",
            Folder => "选择目录",
            Projects => "我的项目",
            Address => "目录地址",
            Locate => "定位",
            Zip => "选择 ZIP 压缩包",
            Version => "精确版本",
            Hash => "SHA-256",
            Overwrite => "同版本已安装时重新安装",
            ScrollUp => "向上滚动",
            ScrollDown => "向下滚动",
            Tool(i)
                if self.page == Page::Home
                    && self.modal.is_none()
                    && self.local[i].is_empty()
                    && i < HOME_TOOLS
                    && !self.local_loading
                    && self.inventory_error.is_none() =>
            {
                return format!("{}，尚未安装，查看版本", self.tools[i].name);
            }
            Tool(i) | ProjectTool(i) => &self.tools[i].name,
            Toggle(i) => {
                return format!(
                    "{} {}",
                    ["PowerShell 自动切换", "后台加速"][i],
                    if self.settings[i] {
                        "已启用"
                    } else {
                        "已关闭"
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
                        "全局使用中"
                    } else if self.is_installed(self.tool, version) {
                        "已安装"
                    } else {
                        "缺少可执行文件"
                    };
                    return format!("重新安装 {tool} {version} · {status}");
                }
                return format!(
                    "{} {tool} {version}",
                    match id {
                        Install(..) => "安装",
                        Info(..) => "安装详情",
                        _ => "设为全局",
                    },
                );
            }
            FolderRow(i) => return self.folders().get(i).cloned().unwrap_or_default(),
            Choice(i) => {
                return if self.modal == Some(Modal::Projects) {
                    self.projects[i].path.clone()
                } else {
                    self.local[self.tool][i].clone()
                };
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
            map.retain(|a, v| {
                let end = if Some(*a) == target { 1. } else { 0. };
                *v += (end - *v) * rate;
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
fn normalize_dir(raw: &str) -> Option<String> {
    let b = raw.as_bytes();
    if b.len() < 2
        || !b[0].is_ascii_alphabetic()
        || b[1] != b':'
        || b.get(2).is_some_and(|c| *c != b'\\')
    {
        return None;
    }
    let mut parts = vec![];
    for name in raw[2..].split('\\') {
        match name {
            "" | "." => {}
            ".." => {
                parts.pop();
            }
            s if s.contains(['<', '>', ':', '"', '|', '?', '*'])
                || s.chars().any(char::is_control) =>
            {
                return None;
            }
            s => parts.push(s),
        }
    }
    Some(format!(
        "{}:\\{}",
        (b[0] as char).to_ascii_uppercase(),
        parts.join("\\")
    ))
}

#[cfg(test)]
mod tests {
    use super::*;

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
            inventory: Ok(BTreeMap::from([("java".into(), inventory)])),
            globals: Ok(globals),
        }
    }

    #[test]
    fn local_update_keeps_the_exact_selection_and_ignores_stale_row_actions() {
        let mut app = App::new(Ok(r"D:\cart-fixture".into()));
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
        assert_eq!(app.global_label(0), "未设置");
    }

    #[test]
    fn a_custom_tool_has_local_rows_and_no_official_tab() {
        let mut app = App::new(Err("CART_INSTALL_ROOT is missing".into()));
        let mut fixture = local(&[], None);
        fixture
            .inventory
            .as_mut()
            .unwrap()
            .insert("c++".into(), BTreeMap::new());
        app.update_local(fixture);
        app.apply(Action::NextTools);
        assert_eq!(app.focus, Some(Action::Tool(4)));
        app.apply(Action::Tool(4));
        app.apply(Action::Official);
        assert!(!app.official);
        assert_eq!(app.tools[app.tool].id, "c++");
        app.apply(Action::Back);
        assert_eq!(app.home_page, 1);
    }
}
