use super::core::{Catalog, RulesFile};
use super::native::*;
use super::text_panel;
use super::window::{
    CB_ADDSTRING, CB_GETCURSEL, CB_RESETCONTENT, CB_SETCURSEL, LB_ADDSTRING, LB_GETCURSEL,
    LB_RESETCONTENT, LB_SETCURSEL, add, button, enabled, label, reset, select, selected,
    tool_label,
};
use super::work::Operation;
use crate::downloads::{self, RemoteRelease};
use crate::messages::choose;
use crate::{Result, display_error};
use std::cell::{Cell, RefCell};
use std::io;

const TOOL: u16 = 201;
const LOCAL: u16 = 202;
const REMOTE: u16 = 203;
pub const LOOKUP: u16 = 204;
pub const INSTALL: u16 = 205;
const IMPORT: u16 = 206;
const SET_GLOBAL: u16 = 207;
const CLEAR_GLOBAL: u16 = 208;
const DOCTOR: u16 = 209;
const DETAILS: u16 = 210;
pub const INSTALLED: u16 = 211;
pub const OFFICIAL: u16 = 212;
const ADVANCED: u16 = 213;
const FILTER: u16 = 214;
pub const BACK: u16 = 215;

pub enum Request {
    None,
    Work(Operation),
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum QueryState {
    Idle,
    Loading,
    Complete,
    Failed,
}

pub struct Versions {
    owner: Handle,
    back: Handle,
    tool_label: Handle,
    tool: Handle,
    installed_tab: Handle,
    official_tab: Handle,
    local: Handle,
    local_empty: Handle,
    global: Handle,
    remote: Handle,
    remote_hint: Handle,
    version_filter: Handle,
    exact: Handle,
    lookup: Handle,
    install: Handle,
    advanced: Handle,
    import: Handle,
    reinstall: Handle,
    sha_label: Handle,
    sha256: Handle,
    set_global: Handle,
    clear_global: Handle,
    doctor: Handle,
    details: Handle,
    catalog: RefCell<Option<Catalog>>,
    tool_names: RefCell<Vec<String>>,
    local_items: RefCell<Vec<String>>,
    official: RefCell<Vec<RemoteRelease>>,
    log_text: RefCell<String>,
    busy: Cell<bool>,
    visible: Cell<bool>,
    official_tab_active: Cell<bool>,
    expanded: Cell<bool>,
    query: Cell<QueryState>,
}

impl Versions {
    pub fn new(owner: Handle, parent: Handle) -> io::Result<Self> {
        let action = |id, caption| button(parent, id, caption);
        let caption = |text| label(parent, text);
        let check = |text| control(parent, 0, "BUTTON", text, WS_TABSTOP | 3, 0);
        let edit = |id| super::field::edit(parent, id);
        let list = |id| {
            control(
                parent,
                id,
                "LISTBOX",
                "",
                WS_TABSTOP | WS_VSCROLL | 0x0101,
                0,
            )
        };
        let version_filter = edit(FILTER)?;
        unsafe {
            SendMessageW(
                version_filter,
                0x1501,
                0,
                wide(choose("Version or series", "版本或系列")).as_ptr() as isize,
            )
        };
        Ok(Self {
            owner,
            back: action(BACK, choose("‹  Local tools", "‹  本机工具"))?,
            tool_label: caption(choose("Tool", "工具"))?,
            tool: super::field::combo(parent, TOOL)?,
            installed_tab: action(INSTALLED, choose("Installed", "已安装"))?,
            official_tab: action(OFFICIAL, choose("Official", "官方版本"))?,
            local: list(LOCAL)?,
            local_empty: caption("")?,
            global: caption("")?,
            remote: list(REMOTE)?,
            remote_hint: caption("")?,
            version_filter,
            exact: check(choose("Exact", "精确"))?,
            lookup: action(LOOKUP, choose("Find releases", "查询发行版"))?,
            install: action(INSTALL, choose("Install version", "安装版本"))?,
            advanced: action(ADVANCED, choose("Import or reinstall…", "导入或重新安装…"))?,
            import: action(IMPORT, choose("Import ZIP…", "导入 ZIP…"))?,
            reinstall: check(choose("Reinstall", "重新安装"))?,
            sha_label: caption(choose("SHA-256 (optional)", "SHA-256（可选）"))?,
            sha256: edit(0)?,
            set_global: action(SET_GLOBAL, choose("Set as global", "设为全局"))?,
            clear_global: action(CLEAR_GLOBAL, choose("Clear global", "撤销全局"))?,
            doctor: action(DOCTOR, choose("Diagnose", "诊断"))?,
            details: action(DETAILS, choose("Details", "安装详情"))?,
            catalog: RefCell::new(None),
            tool_names: RefCell::new(Vec::new()),
            local_items: RefCell::new(Vec::new()),
            official: RefCell::new(Vec::new()),
            log_text: RefCell::new(String::new()),
            busy: Cell::new(false),
            visible: Cell::new(false),
            official_tab_active: Cell::new(false),
            expanded: Cell::new(false),
            query: Cell::new(QueryState::Idle),
        })
    }

    fn shared(&self) -> [Handle; 5] {
        [
            self.back,
            self.tool_label,
            self.tool,
            self.installed_tab,
            self.official_tab,
        ]
    }

    fn installed(&self) -> [Handle; 7] {
        [
            self.global,
            self.local,
            self.local_empty,
            self.set_global,
            self.clear_global,
            self.details,
            self.doctor,
        ]
    }

    fn remote_controls(&self) -> [Handle; 7] {
        [
            self.version_filter,
            self.exact,
            self.lookup,
            self.remote_hint,
            self.remote,
            self.install,
            self.advanced,
        ]
    }

    fn advanced_controls(&self) -> [Handle; 4] {
        [self.reinstall, self.sha_label, self.sha256, self.import]
    }

    pub fn controls(&self) -> impl Iterator<Item = Handle> {
        self.shared()
            .into_iter()
            .chain(self.installed())
            .chain(self.remote_controls())
            .chain(self.advanced_controls())
    }

    pub fn official_tab(&self) -> bool {
        self.official_tab_active.get()
    }

    pub fn show(&self, visible: bool) {
        self.visible.set(visible);
        let official = self.official_tab();
        let local_empty = self.local_items.borrow().is_empty();
        let remote_empty = self.official.borrow().is_empty();
        for window in self.controls() {
            let shown = visible
                && match window {
                    w if w == self.local_empty => !official && local_empty,
                    w if w == self.local => !official && !local_empty,
                    w if w == self.remote_hint => official && remote_empty,
                    w if w == self.remote => official && !remote_empty,
                    w if self.installed().contains(&w) => !official,
                    w if self.remote_controls().contains(&w) => official,
                    w if self.advanced_controls().contains(&w) => official && self.expanded.get(),
                    _ => true,
                };
            unsafe { ShowWindow(window, if shown { 5 } else { 0 }) };
        }
        set_text(
            self.advanced,
            if self.expanded.get() {
                choose("Hide options", "收起选项")
            } else {
                choose("Import or reinstall…", "导入或重新安装…")
            },
        );
        for window in [self.installed_tab, self.official_tab] {
            unsafe { InvalidateRect(window, std::ptr::null(), 1) };
        }
    }

    pub fn layout(&self, width: i32, height: i32, dpi: u32, offset: i32) {
        let put = |window, x, y, w, h| place(window, dpi, x, y - offset, w, h);
        let right = width - 24;
        let content = width - 48;
        let back = action_width(self.back, dpi, 126);
        put(self.back, right - back, 24, back, 34);
        put(self.tool_label, 24, 84, 48, 24);
        put(self.tool, 76, 78, 174, 174);
        put(self.installed_tab, 24, 124, 114, 34);
        put(self.official_tab, 146, 124, 132, 34);
        put(self.global, 24, 175, content, 23);
        put(self.local_empty, 24, 218, content, 25);
        put(self.local, 24, 210, content, height - 276);
        let mut x = 24;
        for (button, minimum) in [
            (self.set_global, 112),
            (self.clear_global, 112),
            (self.details, 90),
            (self.doctor, 86),
        ] {
            let width = action_width(button, dpi, minimum);
            put(button, x, height - 51, width, 33);
            x += width + 8;
        }
        let lookup = action_width(self.lookup, dpi, 126);
        put(self.version_filter, 24, 174, content - lookup - 90, 30);
        put(self.exact, right - lookup - 78, 176, 70, 26);
        put(self.lookup, right - lookup, 171, lookup, 35);
        put(self.remote_hint, 24, 224, content, 44);
        let bottom = height - if self.expanded.get() { 120 } else { 58 };
        put(self.remote, 24, 217, content, bottom - 229);
        let install = action_width(self.install, dpi, 130);
        let advanced = action_width(self.advanced, dpi, 170);
        put(self.install, 24, bottom, install, 34);
        put(self.advanced, right - advanced, bottom, advanced, 34);
        put(self.reinstall, 24, bottom + 51, 100, 26);
        put(self.sha_label, 132, bottom + 42, content - 240, 20);
        let import = action_width(self.import, dpi, 114);
        put(self.sha256, 132, bottom + 64, content - import - 120, 28);
        put(self.import, right - import, bottom + 61, import, 34);
    }

    pub fn update_catalog(&self, catalog: Catalog) {
        let current = self.selected_tool();
        let local = self.selected_version();
        let names = catalog.tool_names();
        reset(self.tool, CB_RESETCONTENT);
        add(self.tool, CB_ADDSTRING, choose("Select a tool", "选择工具"));
        for name in &names {
            add(self.tool, CB_ADDSTRING, tool_label(name));
        }
        let index = current
            .as_ref()
            .and_then(|tool| names.iter().position(|name| name == tool));
        select(self.tool, CB_SETCURSEL, Some(index.map_or(0, |i| i + 1)));
        self.tool_names.replace(names);
        self.catalog.replace(Some(catalog));
        self.update_local(local.as_deref());
        if current != self.selected_tool() {
            self.reset_query();
        }
        self.show(self.visible.get());
    }

    pub fn set_back_to_project(&self, project: bool) {
        set_text(
            self.back,
            if project {
                choose("‹  Project", "‹  项目")
            } else {
                choose("‹  Local tools", "‹  本机工具")
            },
        );
    }

    pub fn focus_entry(&self) {
        unsafe { SetFocus(self.back) };
    }

    pub fn open(&self, tool: Option<&str>, version: Option<&str>) {
        let index = tool.and_then(|tool| {
            self.tool_names
                .borrow()
                .iter()
                .position(|name| name == tool)
        });
        let same = self.selected_tool().as_deref() == tool;
        select(self.tool, CB_SETCURSEL, Some(index.map_or(0, |i| i + 1)));
        if !same || version.is_some() || tool.is_none() {
            self.reset_query();
            self.update_local(None);
        }
        self.official_tab_active.set(
            version.is_some()
                || tool.is_none()
                || (tool.is_some_and(downloads::supports) && self.local_items.borrow().is_empty()),
        );
        if let Some(version) = version {
            set_text(self.version_filter, version);
            mark(self.exact, true);
        }
        self.update_buttons();
    }

    fn reset_query(&self) {
        set_text(self.version_filter, "");
        set_text(self.sha256, "");
        mark(self.exact, false);
        mark(self.reinstall, false);
        self.expanded.set(false);
        self.query.set(QueryState::Idle);
        self.render_remote(Vec::new());
    }
    pub fn selected_tool(&self) -> Option<String> {
        let index = selected(self.tool, CB_GETCURSEL)?;
        self.tool_names.borrow().get(index.checked_sub(1)?).cloned()
    }

    fn selected_version(&self) -> Option<String> {
        let index = selected(self.local, LB_GETCURSEL)?;
        self.local_items.borrow().get(index).cloned()
    }

    fn update_local(&self, preferred: Option<&str>) {
        let tool = self.selected_tool();
        let catalog = self.catalog.borrow();
        let local = match (catalog.as_ref(), tool.as_deref()) {
            (Some(catalog), Some(tool)) => catalog.local_versions(tool),
            _ => Vec::new(),
        };
        reset(self.local, LB_RESETCONTENT);
        let mut global = None;
        if let (Some(catalog), Some(tool)) = (catalog.as_ref(), tool.as_deref()) {
            global = catalog.global_version(tool);
            for version in &local {
                let install = &catalog.installed[tool][version];
                let state = if install.exe.is_file() {
                    ""
                } else {
                    choose(" · Executable missing", " · 缺少可执行程序")
                };
                add(self.local, LB_ADDSTRING, &format!("{version}{state}"));
            }
        }
        select(
            self.local,
            LB_SETCURSEL,
            preferred
                .and_then(|v| local.iter().position(|s| s == v))
                .or(Some(0)),
        );
        let global = match global {
            Some((version, true)) => version.to_owned(),
            Some((version, false)) => format!("{version} · {}", choose("Unavailable", "不可用")),
            None if catalog
                .as_ref()
                .is_some_and(|catalog| !catalog.globals_loaded) =>
            {
                choose("Unknown", "未知").to_owned()
            }
            None => choose("Not set", "未设置").to_owned(),
        };
        set_text(
            self.global,
            format!("{}  ·  {global}", choose("User global", "账户全局")),
        );
        set_text(
            self.local_empty,
            if local.is_empty() {
                choose("No installed versions.", "本机尚无已安装版本。")
            } else {
                ""
            },
        );
        self.local_items.replace(local);
        drop(catalog);
        self.update_buttons();
    }

    pub fn render_remote(&self, remote: Vec<RemoteRelease>) {
        reset(self.remote, LB_RESETCONTENT);
        for item in &remote {
            add(
                self.remote,
                LB_ADDSTRING,
                &format!(
                    "{}   ·   {}   ·   {}",
                    item.version, item.publisher, item.release
                ),
            );
        }
        self.official.replace(remote);
        self.update_buttons();
    }

    pub fn busy(&self, busy: bool) {
        self.busy.set(busy);
        self.update_buttons();
    }

    fn update_buttons(&self) {
        let tool = self.selected_tool();
        let local = self.selected_version();
        let catalog = self.catalog.borrow();
        let have_root = catalog
            .as_ref()
            .is_some_and(|catalog| catalog.root.is_some());
        let has_global = catalog.as_ref().is_some_and(|catalog| {
            tool.as_ref()
                .is_some_and(|tool| catalog.globals.contains_key(tool))
        });
        let usable = catalog
            .as_ref()
            .zip(tool.as_ref())
            .zip(local.as_ref())
            .and_then(|((catalog, tool), version)| catalog.installed.get(tool)?.get(version))
            .is_some_and(|install| install.exe.is_file());
        let official = tool.as_deref().is_some_and(downloads::supports);
        let idle = !self.busy.get();
        let installable = idle
            && official
            && have_root
            && !text(self.version_filter)
                .to_string_lossy()
                .trim()
                .is_empty();
        for window in [self.tool, self.local] {
            enabled(window, idle);
        }
        for window in [self.remote, self.version_filter, self.exact, self.lookup] {
            enabled(window, idle && official);
        }
        enabled(self.advanced, idle && official && have_root);
        for window in [self.install, self.import] {
            enabled(window, installable);
        }
        for window in [self.sha256, self.reinstall] {
            enabled(window, idle && official && have_root);
        }
        enabled(self.details, local.is_some() || has_global);
        enabled(self.doctor, idle && local.is_some());
        enabled(self.set_global, idle && usable);
        enabled(self.clear_global, idle && has_global && have_root);
        set_text(
            self.remote_hint,
            if tool.is_none() {
                choose(
                    "Select a tool to browse official versions.",
                    "选择工具后即可查询官方版本。",
                )
            } else if !official {
                choose(
                    "This custom tool uses a local installation.",
                    "此自定义工具使用本地安装。",
                )
            } else {
                match self.query.get() {
                    QueryState::Idle => choose(
                        "Search all releases or enter a version to narrow the results.",
                        "可直接查询全部发行版，也可输入版本缩小结果范围。",
                    ),
                    QueryState::Loading => {
                        choose("Searching for official releases…", "正在查询官方版本…")
                    }
                    QueryState::Complete => {
                        choose("No matching official versions.", "未找到匹配的官方版本。")
                    }
                    QueryState::Failed => choose(
                        "Could not load official versions. Try again or open the operation log.",
                        "未能加载官方版本。请重试，或查看操作日志。",
                    ),
                }
            },
        );
    }

    pub fn finish_query(
        &self,
        tool: &str,
        filter: &str,
        exact: bool,
        releases: Vec<RemoteRelease>,
    ) {
        if self.selected_tool().as_deref() == Some(tool)
            && text(self.version_filter) == filter
            && checked(self.exact) == exact
        {
            self.query.set(QueryState::Complete);
            self.render_remote(releases);
            self.show(self.visible.get());
        }
    }

    pub fn begin_query(&self) {
        self.query.set(QueryState::Loading);
        self.render_remote(Vec::new());
        self.show(self.visible.get());
    }

    pub fn fail_query(&self) {
        if self.query.get() == QueryState::Loading {
            self.query.set(QueryState::Failed);
            self.update_buttons();
        }
    }

    pub fn append_log(&self, value: &str) {
        let mut log = self.log_text.borrow_mut();
        if !log.is_empty() {
            log.push_str("\r\n");
        }
        log.push_str(&value.replace("\r\n", "\n").replace('\n', "\r\n"));
    }

    pub fn clear_log(&self) {
        self.log_text.borrow_mut().clear();
    }

    pub fn show_log(&self) -> Result<()> {
        let contents = self.log_text.borrow().clone();
        let contents = if contents.is_empty() {
            choose("No operations recorded yet.", "本次会话暂无操作记录。")
        } else {
            &contents
        };
        text_panel::show(
            self.owner,
            choose("Cart — Operation log", "Cart — 操作日志"),
            contents,
            false,
        )?;
        Ok(())
    }
    pub fn command(&self, id: u16, notification: u16) -> Result<Request> {
        if id == FILTER && notification == 0x0300 {
            // EN_CHANGE
            self.update_buttons();
            return Ok(Request::None);
        }
        if notification == 1 {
            match id {
                TOOL => {
                    self.reset_query();
                    self.update_local(None);
                    self.show(true);
                }
                LOCAL => {
                    if let Some(version) = self.selected_version() {
                        set_text(self.version_filter, &version);
                        mark(self.exact, true);
                    }
                    self.update_buttons();
                }
                REMOTE => {
                    let official = self.official.borrow();
                    if let Some(item) =
                        selected(self.remote, LB_GETCURSEL).and_then(|index| official.get(index))
                    {
                        set_text(self.version_filter, &item.version);
                        mark(self.exact, true);
                    }
                }
                _ => {}
            }
            return Ok(Request::None);
        }
        if notification != 0 {
            return Ok(Request::None);
        }
        if matches!(id, INSTALLED | OFFICIAL | ADVANCED) {
            match id {
                INSTALLED => self.official_tab_active.set(false),
                OFFICIAL => self.official_tab_active.set(true),
                _ => self.expanded.set(!self.expanded.get()),
            }
            self.show(true);
            return Ok(Request::None);
        }
        if id == DETAILS {
            self.show_details()?;
            return Ok(Request::None);
        }
        if self.busy.get() {
            return Ok(Request::None);
        }
        let operation = match id {
            LOOKUP => {
                let Some(tool) = self.selected_tool() else {
                    return Ok(Request::None);
                };
                Operation::Remote {
                    tool,
                    filter: text(self.version_filter).to_string_lossy().into_owned(),
                    exact: checked(self.exact),
                }
            }
            INSTALL | IMPORT => {
                let Some(tool) = self.selected_tool() else {
                    return Ok(Request::None);
                };
                let version = text(self.version_filter);
                let version = version.to_string_lossy().trim().to_owned();
                if version.is_empty() {
                    return Err(choose(
                        "Enter a version or choose one from the list.",
                        "请输入版本，或从列表中选择版本。",
                    )
                    .into());
                }
                let reinstall = checked(self.reinstall);
                if id == INSTALL {
                    Operation::Install {
                        tool,
                        version,
                        exact: checked(self.exact),
                        reinstall,
                    }
                } else {
                    let filter = (choose("ZIP archives", "ZIP 压缩包"), "*.zip");
                    let Some(archive) = choose_file(
                        self.owner,
                        choose("Choose a tool ZIP", "选择工具 ZIP"),
                        Some(filter),
                    )?
                    else {
                        return Ok(Request::None);
                    };
                    let sha256 = text(self.sha256).to_string_lossy().into_owned();
                    Operation::Import {
                        tool,
                        version,
                        archive,
                        sha256,
                        reinstall,
                    }
                }
            }
            SET_GLOBAL | DOCTOR => {
                let (Some(tool), Some(version)) = (self.selected_tool(), self.selected_version())
                else {
                    return Ok(Request::None);
                };
                if id == SET_GLOBAL {
                    Operation::SetGlobal { tool, version }
                } else {
                    Operation::Diagnose { tool, version }
                }
            }
            CLEAR_GLOBAL => {
                let Some(tool) = self.selected_tool() else {
                    return Ok(Request::None);
                };
                Operation::ClearGlobal(tool)
            }
            _ => return Ok(Request::None),
        };
        Ok(Request::Work(operation))
    }

    pub fn edit_rules(&self) -> Result<bool> {
        let file = RulesFile::read()?;
        let title = format!("Cart — {}", file.path.display());
        let mut draft = file.editable_text();
        while let Some(edited) = text_panel::show(self.owner, &title, &draft, true)? {
            if edited == file.editable_text() {
                return Ok(false);
            }
            match file.save(&edited) {
                Ok(()) => {
                    self.append_log(choose(
                        "tools.toml saved. Use Refresh shims to synchronize the launchers.",
                        "tools.toml 已保存。请用“刷新工具启动器”同步启动器。",
                    ));
                    return Ok(true);
                }
                Err(error) => message(
                    self.owner,
                    choose("Unable to save tools.toml", "未能保存 tools.toml"),
                    &display_error(error.as_ref()),
                    0x0010,
                ),
            };
            draft = edited;
        }
        Ok(false)
    }

    fn show_details(&self) -> Result<()> {
        let Some(tool) = self.selected_tool() else {
            return Ok(());
        };
        let version = self.selected_version();
        let mut details = String::new();
        if let Some(catalog) = self.catalog.borrow().as_ref() {
            if let Some(version) = version.as_ref().filter(|version| {
                catalog
                    .installed
                    .get(&tool)
                    .is_some_and(|entries| entries.contains_key(*version))
            }) {
                let entry = &catalog.installed[&tool][version];
                details.push_str(&format!(
                    "{tool}@{version}\r\n\r\n{}\r\n{}\r\n{}\r\n{}\r\n",
                    choose("Installation directory", "安装目录"),
                    entry.home.display(),
                    choose("Executable", "可执行程序"),
                    entry.exe.display()
                ));
                for variable in &entry.home_env {
                    details.push_str(&format!("{variable}={}\r\n", entry.home.display()));
                }
            }
            if let Some(global) = catalog.globals.get(&tool) {
                details.push_str(&format!(
                    "\r\n{}\r\n{global}\r\n",
                    choose("User global executable directory", "用户全局可执行程序目录")
                ));
            }
        }
        text_panel::show(
            self.owner,
            choose("Cart — Installation details", "Cart — 安装详情"),
            &details,
            false,
        )?;
        Ok(())
    }
}

fn mark(window: Handle, checked: bool) {
    unsafe { SendMessageW(window, 0x00f1, usize::from(checked), 0) }; // BM_SETCHECK
}

fn checked(window: Handle) -> bool {
    (unsafe { SendMessageW(window, 0x00f0, 0, 0) }) == 1 // BM_GETCHECK
}
