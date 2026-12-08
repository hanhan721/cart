use super::core::{Project, Source, Tool};
use super::native::*;
use super::table::{Table, Tone};
use super::text_panel;
use super::window::{
    CB_ADDSTRING, CB_GETCURSEL, CB_RESETCONTENT, CB_SETCURSEL, add, button, enabled, label, reset,
    select, selected, tool_label,
};
use crate::messages::choose;
use crate::{Result, display_error, downloads};
use std::cell::{Cell, RefCell};
use std::io;
use std::path::PathBuf;

pub const OPEN: u16 = 501;
pub const REFRESH: u16 = 502;
pub const COMPLETE: u16 = 503;
pub const TABLE: u16 = 504;
pub const SAVE: u16 = 505;
pub const REMOVE: u16 = 506;
pub const INSTALL: u16 = 507;
pub const DETAILS: u16 = 508;

pub struct ProjectPage {
    pub table: Table,
    open: Handle,
    refresh: Handle,
    directory_text: Handle,
    summary: Handle,
    complete: Handle,
    tool: Handle,
    notice: Handle,
    version: Handle,
    save: Handle,
    remove: Handle,
    install: Handle,
    directory: RefCell<Option<PathBuf>>,
    project: RefCell<Option<Project>>,
    visible: Cell<bool>,
    busy: Cell<bool>,
}

impl ProjectPage {
    pub fn new(parent: Handle) -> io::Result<Self> {
        Ok(Self {
            open: button(parent, OPEN, choose("Choose folder…", "选择项目目录…"))?,
            refresh: button(parent, REFRESH, choose("Refresh", "刷新"))?,
            directory_text: control(
                parent,
                0,
                "EDIT",
                "",
                ES_READONLY | ES_AUTOHSCROLL | WS_TABSTOP,
                0,
            )?,
            summary: label(
                parent,
                choose(
                    "Choose a project folder to see which tool versions it uses.",
                    "选择项目目录，查看该项目使用的工具版本和配置来源。",
                ),
            )?,
            complete: button(parent, COMPLETE, choose("Install missing", "补齐当前目录"))?,
            table: Table::new(
                parent,
                TABLE,
                [
                    choose("Tool", "工具"),
                    choose("Active version", "生效版本"),
                    choose("Source", "来源"),
                    choose("Status", "状态"),
                ],
                DETAILS,
                choose("Details ›", "详情 ›"),
            )?,
            tool: label(parent, "")?,
            notice: label(parent, "")?,
            version: super::field::combo(parent, 0)?,
            save: button(parent, SAVE, choose("Save version", "保存版本"))?,
            remove: button(parent, REMOVE, choose("Clear override", "撤销覆盖"))?,
            install: button(parent, INSTALL, choose("Find version", "查找精确版本"))?,
            directory: RefCell::new(None),
            project: RefCell::new(None),
            visible: Cell::new(false),
            busy: Cell::new(false),
        })
    }

    pub fn controls(&self) -> impl Iterator<Item = Handle> {
        [
            self.open,
            self.refresh,
            self.directory_text,
            self.summary,
            self.complete,
            self.tool,
            self.notice,
            self.version,
            self.save,
            self.remove,
            self.install,
        ]
        .into_iter()
        .chain(self.table.controls())
    }

    pub fn layout(&self, width: i32, height: i32, dpi: u32, offset: i32) {
        let put = |window, x, y, w, h| place(window, dpi, x, y - offset, w, h);
        let right = width - 24;
        let open = action_width(self.open, dpi, 160);
        let refresh = action_width(self.refresh, dpi, 78);
        put(self.open, right - open, 24, open, 36);
        put(self.refresh, right - open - refresh - 8, 24, refresh, 36);
        put(self.directory_text, 24, 81, width - 48, 24);
        put(self.summary, 24, 112, width - 200, 42);
        let complete = action_width(self.complete, dpi, 138);
        put(self.complete, right - complete, 111, complete, 34);
        let actions = [self.save, self.remove, self.install];
        let widths = actions.map(|button| action_width(button, dpi, 104));
        let actions_width = widths.into_iter().sum::<i32>() + 16;
        let available = width - 48;
        let stacked = available - actions_width - 8 < 144;
        let editor = height - if stacked { 148 } else { 108 };
        self.table.layout(
            dpi,
            (24, 162 - offset, available, editor - 177),
            [18, 30, 24, 28],
        );
        put(self.tool, 24, editor, available, 24);
        let version_width = if stacked {
            available.min(240)
        } else {
            available - actions_width - 8
        };
        put(self.version, 24, editor + 31, version_width, 154);
        let mut x = if stacked { 24 } else { right - actions_width };
        let y = editor + if stacked { 68 } else { 28 };
        for (button, width) in actions.into_iter().zip(widths) {
            put(button, x, y, width, 34);
            x += width + 8;
        }
        put(self.notice, 24, height - 36, available, 26);
    }

    pub fn show(&self, visible: bool) {
        self.visible.set(visible);
        let has_directory = self.directory.borrow().is_some();
        let has_project = self.project.borrow().is_some();
        for window in self.controls() {
            let shown = visible
                && match window {
                    w if [self.open, self.summary].contains(&w) => true,
                    w if [self.refresh, self.directory_text].contains(&w) => has_directory,
                    w if w == self.complete => !self.busy.get() && self.can_complete(),
                    _ => has_project,
                };
            unsafe { ShowWindow(window, if shown { 5 } else { 0 }) };
        }
        self.table.sync_action();
    }

    pub fn directory(&self) -> Option<PathBuf> {
        self.directory.borrow().clone()
    }

    pub fn load(&self, path: PathBuf) -> Result<()> {
        let previous = self.with_tool(|tool| tool.name.clone());
        set_text(self.directory_text, path.as_os_str());
        self.directory.replace(Some(path.clone()));
        let result = Project::read(path);
        let error = match &result {
            Ok(project) => project.root_error.clone(),
            Err(error) => Some(display_error(error.as_ref())),
        };
        self.project.replace(result.ok());
        let project = self.project.borrow();
        let (rows, selected) = match project.as_ref() {
            Some(project) => {
                let selected = previous
                    .and_then(|name| project.tools.iter().position(|tool| tool.name == name));
                let rows = project.tools.iter().map(project_row).collect();
                (rows, selected.or(Some(0)))
            }
            None => (Vec::new(), None),
        };
        drop(project);
        self.table.replace(rows, selected);
        set_text(
            self.summary,
            if error.is_none() {
                choose("Effective tool versions", "当前项目生效的工具版本")
            } else {
                choose(
                    "Could not read the complete project environment. See operation log.",
                    "未能完整读取项目环境。可查看操作日志。",
                )
            },
        );
        self.show(self.visible.get());
        self.update_selection();
        error.map_or(Ok(()), |error| Err(error.into()))
    }

    fn with_tool<T>(&self, inspect: impl FnOnce(&Tool) -> T) -> Option<T> {
        self.project
            .borrow()
            .as_ref()?
            .tools
            .get(self.table.selected()?)
            .map(inspect)
    }

    pub fn update_selection(&self) {
        self.set_notice("");
        reset(self.version, CB_RESETCONTENT);
        self.with_tool(|tool| {
            let current = tool
                .selection
                .as_ref()
                .and_then(|entry| entry.version.as_ref());
            let mut index = None;
            for (i, version) in tool.versions.iter().enumerate() {
                add(self.version, CB_ADDSTRING, version);
                if current == Some(version) {
                    index = Some(i);
                }
            }
            select(self.version, CB_SETCURSEL, index.or(Some(0)));
            set_text(
                self.tool,
                format!(
                    "{}  ·  {}",
                    tool_label(&tool.name),
                    choose("Current-folder version", "当前目录版本")
                ),
            );
        });
        if self.table.selected().is_none() {
            set_text(
                self.tool,
                choose(
                    "Select a tool to change its version.",
                    "选择工具后可修改版本。",
                ),
            );
        }
        self.update_actions();
    }

    pub fn busy(&self, busy: bool) {
        self.busy.set(busy);
        self.show(self.visible.get());
        self.update_actions();
    }

    fn update_actions(&self) {
        let busy = self.busy.get();
        let enabled_state = self
            .with_tool(|tool| !tool.versions.is_empty())
            .unwrap_or(false);
        enabled(self.save, !busy && enabled_state);
        enabled(self.version, !busy && enabled_state);
        enabled(
            self.remove,
            !busy
                && self
                    .with_tool(|tool| {
                        tool.selection
                            .as_ref()
                            .is_some_and(|entry| matches!(entry.source, Source::Project(_)))
                    })
                    .unwrap_or(false),
        );
        enabled(self.install, !busy && self.install_request().is_some());
    }

    pub fn set_notice(&self, notice: &str) {
        set_text(self.notice, notice);
    }

    pub fn can_complete(&self) -> bool {
        self.project
            .borrow()
            .as_ref()
            .is_some_and(Project::can_complete)
    }

    pub fn install_request(&self) -> Option<(String, String)> {
        self.with_tool(|tool| {
            let entry = tool.selection.as_ref()?;
            if !downloads::supports(&tool.name) || entry.installation.is_ok() {
                return None;
            }
            Some((tool.name.clone(), entry.version.clone()?))
        })?
    }

    pub fn save(&self, remove: bool) -> Result<Option<String>> {
        let project = self.project.borrow();
        let Some(project) = project.as_ref() else {
            return Ok(None);
        };
        let Some(tool) = self
            .table
            .selected()
            .and_then(|index| project.tools.get(index))
        else {
            return Ok(None);
        };
        if remove {
            return Ok(Some(
                if project.remove(&tool.name)? {
                    choose(
                        "Current-folder override removed.",
                        "已撤销当前目录的版本覆盖。",
                    )
                } else {
                    choose(
                        "This folder has no override for this tool.",
                        "当前目录没有此工具的版本覆盖。",
                    )
                }
                .to_owned(),
            ));
        }
        let version =
            selected(self.version, CB_GETCURSEL).and_then(|index| tool.versions.get(index));
        version
            .map(|version| {
                project.save(&tool.name, version)?;
                Ok(format!(
                    "{} {}@{version}",
                    choose("Saved to cart.toml", "已保存到 cart.toml"),
                    tool.name
                ))
            })
            .transpose()
    }

    pub fn show_details(&self, owner: Handle) -> Result<()> {
        if let Some(content) = self.with_tool(|tool| {
            let Some(entry) = &tool.selection else {
                return choose(
                    "Choose an installed version and save it to this folder's cart.toml.",
                    "可选择已安装版本并保存到当前目录的 cart.toml。",
                )
                .to_owned();
            };
            let source = match &entry.source {
                Source::Project(path) | Source::Parent(path) => path.display().to_string(),
                Source::Global(path) => path.clone(),
            };
            let detail = match &entry.installation {
                Ok(installation) => installation.exe.display().to_string(),
                Err(error) => error.clone(),
            };
            format!("{}\r\n{source}\r\n\r\n{detail}", tool_label(&tool.name))
        }) {
            text_panel::show(
                owner,
                choose("Cart — Project version details", "Cart — 项目版本详情"),
                &content,
                false,
            )?;
        }
        Ok(())
    }
}

fn project_row(tool: &Tool) -> ([String; 4], Tone) {
    let (version, source, status, tone) = match &tool.selection {
        Some(entry) => {
            let source = match entry.source {
                Source::Project(_) => choose("This folder", "当前目录"),
                Source::Parent(_) => choose("Parent folder", "父目录"),
                Source::Global(_) => choose("User global", "账户全局"),
            };
            let (status, tone) = if entry.installation.is_ok() {
                (choose("Available", "可用"), Tone::Good)
            } else if entry.missing {
                (choose("Not installed", "未安装"), Tone::Warning)
            } else {
                (choose("Unavailable", "不可用"), Tone::Warning)
            };
            (
                entry.version.as_deref().unwrap_or("—"),
                source,
                status,
                tone,
            )
        }
        None => ("—", "—", choose("Not configured", "未配置"), Tone::Neutral),
    };
    (
        [
            tool_label(&tool.name).to_owned(),
            version.to_owned(),
            source.to_owned(),
            status.to_owned(),
        ],
        tone,
    )
}
