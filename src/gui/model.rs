use super::{demo, paint::R};
use std::{collections::HashMap, time::Instant};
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
    Pick,
    Tool(usize),
    Back,
    Import,
    Local,
    Official,
    Search,
    Exact,
    Clear,
    Install(usize),
    Info(usize),
    Global(usize),
    Log,
    Cancel,
    Ok,
    Expand,
    Diagnose,
    UndoGlobal,
    Toggle(usize),
    Rules,
    Shims,
    ProjectTool(usize),
    Draft,
    Choice(usize),
    Save,
    Remove,
    Find,
    Complete,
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
    Info,
    Global,
    UndoGlobal,
    Diagnose,
    Import,
    Progress,
    Log,
    Rules,
    Folder,
    Projects,
    Draft,
    Remove,
    Complete,
}
#[derive(Clone)]
pub struct Project {
    pub path: String,
    pub own: [String; 4],
    pub parent: [String; 4],
}
pub const DIGEST: &str = "430b9afba6cf14ca66ea94e762af818fd3b13004f6abda64924fc85ebb77e894a";
pub struct App {
    pub page: Page,
    pub modal: Option<Modal>,
    pub tool: usize,
    pub tools: [demo::Tool; 4],
    pub local: [Vec<String>; 4],
    pub global: [String; 4],
    pub official: bool,
    pub filter: String,
    pub exact: bool,
    pub selected: String,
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
    pub zip: String,
    pub import_version: String,
    pub hash: String,
    pub overwrite: bool,
    pub error: String,
    pub expanded: bool,
    pub status: String,
    pub logs: Vec<String>,
    pub jobs: Vec<(usize, String)>,
    pub busy: Option<Instant>,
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
    pub overlay_scroll: usize,
    pub max_scroll: usize,
    pub list_area: R,
    pub edit: Option<(Action, R)>,
    pub active_edit: Option<Action>,
    pub start: Instant,
    pub motion: bool,
    pub clock: f32,
    pub tab_t: f32,

    pub status_t: f32,
    pub title_h: f32,
}
impl App {
    pub fn new() -> Self {
        let tools = demo::tools();
        let project = Project {
            path: r"D:\Projects\storefront".into(),
            own: std::array::from_fn(|i| {
                if tools[i].origin == "当前目录" {
                    tools[i].project.to_owned()
                } else {
                    String::new()
                }
            }),
            parent: std::array::from_fn(|i| {
                if tools[i].origin == "父目录" {
                    tools[i].project.to_owned()
                } else {
                    String::new()
                }
            }),
        };
        let local =
            std::array::from_fn(|i| tools[i].installed.iter().map(|s| s.to_string()).collect());
        let global = std::array::from_fn(|i| tools[i].global.to_owned());
        Self {
            page: Page::Home,
            modal: None,
            tool: 0,
            local,
            global,
            tools,
            official: false,
            filter: String::new(),
            exact: false,
            selected: String::new(),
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
            zip: String::new(),
            import_version: String::new(),
            hash: String::new(),
            overwrite: false,
            error: String::new(),
            expanded: false,
            status: "就绪".into(),
            logs: vec![],
            jobs: vec![],
            busy: None,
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
            overlay_scroll: 0,
            max_scroll: 0,
            list_area: R::default(),
            edit: None,
            active_edit: None,
            start: Instant::now(),
            motion: true,
            clock: 0.,
            tab_t: 1.,
            status_t: 1.,
            title_h: 51.,
        }
    }
    pub fn versions(&self) -> Vec<String> {
        if self.official {
            self.tools[self.tool]
                .official
                .iter()
                .copied()
                .filter(|v| {
                    let f = self.filter.trim();
                    f.is_empty()
                        || if self.exact {
                            *v == f
                        } else {
                            v.starts_with(f)
                        }
                })
                .map(|s| s.to_string())
                .collect()
        } else {
            self.local[self.tool].clone()
        }
    }
    pub fn resolve(&self, i: usize) -> (&str, &str) {
        let p = &self.projects[self.project];
        for (v, src) in [
            (&p.own[i], "当前目录"),
            (&p.parent[i], "父目录"),
            (&self.global[i], "账户全局"),
        ] {
            if !v.is_empty() {
                return (v, src);
            }
        }
        ("", "未配置")
    }
    pub fn reset_draft(&mut self) {
        let (v, _) = self.resolve(self.tool);
        self.draft = if self.local[self.tool].iter().any(|x| x == v) {
            v.into()
        } else {
            self.local[self.tool].first().cloned().unwrap_or_default()
        };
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
        self.status_t = 0.;
    }
    pub fn open(&mut self, m: Modal) {
        if self.modal.is_none() {
            self.origin = self.focus;
        }
        self.modal = Some(m);
        self.active_edit = None;
        self.overlay_scroll = 0;
        self.error.clear();
        self.expanded = false;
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
    }
    pub fn detail(&mut self, i: usize, official: bool) {
        self.dismiss();
        self.page = Page::Detail;
        self.tool = i;
        self.official = official;
        self.scroll = 0;
        self.filter.clear();
        self.exact = false;
        self.focus = Some(if official {
            Action::Official
        } else {
            Action::Local
        });
    }
    pub fn apply(&mut self, a: Action) {
        use Action::*;
        if self.modal == Some(Modal::Progress) {
            return;
        }
        match a {
            Home | Project | Settings | Back => {
                self.page = match a {
                    Project => Page::Project,
                    Settings => Page::Settings,
                    _ => Page::Home,
                };
                self.focus = Some(if a == Back { Tool(self.tool) } else { a });
                self.scroll = 0;
                self.reset_draft();
            }
            Tool(i) => self.detail(
                i,
                self.modal == Some(Modal::Pick) || self.local[i].is_empty(),
            ),
            Pick => self.open(Modal::Pick),
            Local | Official => {
                if self.official == (a == Official) {
                    return;
                }
                self.official = a == Official;
                self.tab_t = 0.;
                self.scroll = 0;
            }
            Search | Address | Version | Hash => self.active_edit = Some(a),
            Exact => {
                self.exact = !self.exact;
                self.scroll = 0
            }
            Clear => {
                self.filter.clear();
                self.exact = false;
                self.scroll = 0;
                self.active_edit = Some(Search)
            }
            Install(i) | Info(i) | Global(i) => {
                if let Some(v) = self.versions().get(i) {
                    self.selected = v.clone();
                    self.open(match a {
                        Install(_) => Modal::Install,
                        Info(_) => Modal::Info,
                        _ => Modal::Global,
                    });
                }
            }
            Expand => self.expanded = !self.expanded,
            Diagnose => self.open(Modal::Diagnose),
            UndoGlobal => self.open(Modal::UndoGlobal),
            Import => {
                self.zip.clear();
                self.hash.clear();
                self.overwrite = false;
                self.import_version = self.tools[self.tool].official[0].into();
                self.open(Modal::Import)
            }
            Overwrite => self.overwrite = !self.overwrite,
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
            Refresh => self.note("已刷新示例数据"),
            Log => self.open(Modal::Log),
            ProjectTool(i) => {
                self.tool = i;
                self.reset_draft()
            }
            Draft => self.open(Modal::Draft),
            Choice(i) => {
                if self.modal == Some(Modal::Draft) {
                    self.draft = self.local[self.tool][i].clone()
                } else {
                    self.project = i;
                    self.reset_draft()
                }
                self.dismiss()
            }
            Save => {
                self.projects[self.project].own[self.tool] = self.draft.clone();
                self.note("已保存本次预览的项目版本")
            }
            Remove => self.open(Modal::Remove),
            Find => {
                let v = self.resolve(self.tool).0.to_owned();
                self.detail(self.tool, true);
                self.filter = v;
                self.exact = true
            }
            Complete => self.open(Modal::Complete),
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
            ScrollUp => {
                let off = if self.modal.is_some() {
                    &mut self.overlay_scroll
                } else {
                    &mut self.scroll
                };
                *off = off.saturating_sub(1)
            }
            ScrollDown => {
                let off = if self.modal.is_some() {
                    &mut self.overlay_scroll
                } else {
                    &mut self.scroll
                };
                *off = (*off + 1).min(self.max_scroll)
            }
            Min | Max | Close | Zip => {}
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
    fn confirm(&mut self) {
        use Modal::*;
        let Some(m) = self.modal else { return };
        match m {
            Install | Import | Complete => {
                self.jobs = match m {
                    Complete => self.missing(),
                    Import => {
                        let v = self.import_version.trim();
                        let parts: Vec<_> = v.split('.').collect();
                        if self.zip.is_empty()
                            || !(3..=4).contains(&parts.len())
                            || !parts
                                .iter()
                                .all(|p| !p.is_empty() && p.bytes().all(|b| b.is_ascii_digit()))
                            || (!self.hash.is_empty()
                                && (self.hash.len() != 64
                                    || !self.hash.bytes().all(|b| b.is_ascii_hexdigit())))
                        {
                            self.error = "请选择 ZIP，填写精确版本及有效的可选摘要".into();
                            return;
                        }
                        if self.local[self.tool].iter().any(|s| s == v) && !self.overwrite {
                            self.dismiss();
                            self.note("示例版本已安装，已跳过导入");
                            return;
                        }
                        vec![(self.tool, v.into())]
                    }
                    _ => vec![(self.tool, self.selected.clone())],
                };
                self.open(Progress);
                self.busy = Some(Instant::now());
                return;
            }
            Global => {
                self.global[self.tool] = self.selected.clone();
                self.note("已切换示例账户全局版本")
            }
            UndoGlobal => {
                self.global[self.tool].clear();
                self.note("已撤销全局版本")
            }
            Rules => {
                self.rules = self.rule_edit.clone();
                self.note("示例 tools.toml 已保存")
            }
            Remove => {
                self.projects[self.project].own[self.tool].clear();
                self.reset_draft();
                self.note("已移除当前目录覆盖")
            }
            Folder => {
                let raw = self.address.trim().trim_matches('"').replace('/', "\\");
                let Some(path) = normalize_dir(&raw) else {
                    self.error = "请输入带盘符的完整目录".into();
                    return;
                };
                self.project = self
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
                self.reset_draft();
                self.note("已选择项目目录")
            }
            _ => {}
        }
        self.dismiss()
    }
    pub fn finish(&mut self) {
        if self.busy.is_some_and(|s| s.elapsed().as_millis() >= 850) {
            let mut names = vec![];
            for (i, v) in self.jobs.drain(..) {
                names.push(format!("{} {v}", self.tools[i].name));
                if !self.local[i].contains(&v) {
                    self.local[i].insert(0, v);
                }
            }
            self.busy = None;
            self.dismiss();
            self.reset_draft();
            self.note(format!("模拟安装完成 · {}", names.join("、")));
        }
    }
    pub fn input(&mut self, a: Action, s: String) {
        match a {
            Action::Search => {
                self.filter = s;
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
            Pick => "安装版本",
            Back => "返回本机工具",
            Import => "导入 ZIP",
            Local => "已安装",
            Official => "官方版本",
            Search => "搜索版本号或系列",
            Exact => "精确匹配",
            Clear => "清除筛选",
            Log => "操作日志",
            Cancel => "关闭或取消",
            Ok => "确认",
            Expand => "安装包及校验值",
            Diagnose => "运行诊断",
            UndoGlobal => "撤销全局设置",
            Rules => "编辑 tools.toml",
            Shims => "刷新工具启动器",
            Draft => "使用本机版本",
            Save => "保存项目版本",
            Remove => "移除本目录设置",
            Find => "查找缺失版本",
            Complete => "补齐缺失版本",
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
            Tool(i) | ProjectTool(i) => self.tools[i].name,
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
            Install(i) | Info(i) | Global(i) => {
                return format!(
                    "{} {} {}",
                    match id {
                        Install(_) => "安装",
                        Info(_) => "安装详情",
                        _ => "设为全局",
                    },
                    self.tools[self.tool].name,
                    self.versions().get(i).map(String::as_str).unwrap_or("")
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
        self.finish();
        let rate = if self.motion { (dt * 13.).min(1.) } else { 1. };
        let mut running = self.busy.is_some();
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
