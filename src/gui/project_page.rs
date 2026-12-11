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
use std::ptr::null;

#[path = "project_picker.rs"]
mod project_picker;
use project_picker::{Locations, folder_name};

pub const OPEN: u16 = 501;
pub const REFRESH: u16 = 502;
pub const COMPLETE: u16 = 503;
pub const TABLE: u16 = 504;
pub const SAVE: u16 = 505;
pub const REMOVE: u16 = 506;
pub const INSTALL: u16 = 507;
pub const DETAILS: u16 = 508;
pub const RECENT: u16 = 509;
const BANNER: u16 = 510;
const TOOL_HEADING: u16 = 511;
pub const VERSION: u16 = 512;

pub fn register_picker() -> io::Result<()> {
    project_picker::register()
}

pub struct ProjectPage {
    pub table: Table,
    open: Handle,
    recent: Handle,
    refresh: Handle,
    banner: Handle,
    summary: Handle,
    complete: Handle,
    tool: Handle,
    notice: Handle,
    version_label: Handle,
    version: Handle,
    save: Handle,
    remove: Handle,
    install: Handle,
    directory: RefCell<Option<PathBuf>>,
    project: RefCell<Option<Project>>,
    locations: RefCell<Locations>,
    visible: Cell<bool>,
    busy: Cell<bool>,
}

impl ProjectPage {
    pub fn new(parent: Handle) -> io::Result<Self> {
        Ok(Self {
            open: button(parent, OPEN, choose("Choose folder ⌄", "选择目录 ⌄"))?,
            recent: button(parent, RECENT, choose("My projects ⌄", "我的项目 ⌄"))?,
            refresh: button(parent, REFRESH, choose("Refresh", "刷新"))?,
            banner: control(parent, BANNER, "STATIC", "", 13, 0)?,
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
            )?
            .project_list(),
            tool: control(parent, TOOL_HEADING, "STATIC", "", 13, 0)?,
            notice: label(parent, "")?,
            version_label: label(parent, choose("Use an installed version", "使用本机版本"))?,
            version: super::field::combo(parent, VERSION)?,
            save: button(parent, SAVE, choose("Save project version", "保存项目版本"))?,
            remove: button(
                parent,
                REMOVE,
                choose("Clear folder setting", "移除本目录设置"),
            )?,
            install: button(parent, INSTALL, choose("Find version", "查找精确版本"))?,
            directory: RefCell::new(None),
            project: RefCell::new(None),
            locations: RefCell::new(Locations::read()),
            visible: Cell::new(false),
            busy: Cell::new(false),
        })
    }

    pub fn controls(&self) -> impl Iterator<Item = Handle> {
        [
            self.open,
            self.recent,
            self.refresh,
            self.banner,
            self.summary,
            self.complete,
            self.tool,
            self.notice,
            self.version_label,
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
        let open = action_width(self.open, dpi, 110);
        let recent = action_width(self.recent, dpi, 112).min(158);
        let refresh = action_width(self.refresh, dpi, 64);
        put(self.open, right - open, 24, open, 36);
        put(self.recent, right - open - recent - 8, 24, recent, 36);
        put(
            self.refresh,
            right - open - recent - refresh - 16,
            24,
            refresh,
            36,
        );
        put(self.banner, 24, 76, width - 48, 80);
        let complete = action_width(self.complete, dpi, 135);
        put(self.complete, right - complete - 10, 99, complete, 35);
        put(
            self.summary,
            24,
            if self.directory.borrow().is_some() {
                168
            } else {
                93
            },
            width - 48,
            25,
        );
        let editor_width = ((width - 60) * 36 / 100).max(167);
        let editor_x = right - editor_width;
        self.table.layout(
            dpi,
            (24, 198 - offset, editor_x - 36, (height - 213).max(100)),
            [26, 24, 21, 29],
        );
        put(self.tool, editor_x, 170, editor_width, 69);
        put(self.version_label, editor_x + 7, 246, editor_width - 14, 22);
        put(self.version, editor_x + 7, 268, editor_width - 14, 154);
        put(self.save, editor_x + 7, 309, editor_width - 14, 35);
        put(self.remove, editor_x + 7, 351, editor_width - 14, 33);
        put(self.install, editor_x + 7, 389, editor_width - 14, 34);
        put(self.notice, editor_x, 426, editor_width, 24);
    }

    pub fn show(&self, visible: bool) {
        self.visible.set(visible);
        let has_directory = self.directory.borrow().is_some();
        let has_project = self.project.borrow().is_some();
        for window in self.controls() {
            let shown = visible
                && match window {
                    w if [self.open, self.recent, self.banner].contains(&w) => true,
                    w if [self.refresh, self.summary].contains(&w) => has_directory,
                    w if w == self.complete => !self.busy.get() && self.can_complete(),
                    w if w == self.install || w == self.remove => {
                        has_project && unsafe { IsWindowEnabled(w) != 0 }
                    }
                    _ => has_project,
                };
            unsafe { ShowWindow(window, if shown { 5 } else { 0 }) };
        }
        self.table.sync_action();
    }

    pub fn directory(&self) -> Option<PathBuf> {
        self.directory.borrow().clone()
    }

    pub fn choose_directory(&self, owner: Handle) -> io::Result<Option<PathBuf>> {
        self.locations.borrow_mut().choose(owner, self.open, false)
    }

    pub fn choose_recent(&self, owner: Handle) -> io::Result<Option<PathBuf>> {
        self.locations.borrow_mut().choose(owner, self.recent, true)
    }

    pub fn draw(&self, item: &DrawItem, dpi: u32, contrast: bool, input: &Interaction) -> bool {
        let s = |value| scale(dpi, value);
        let dc = item.dc;
        let area = item.area;
        let id = item.control_id as u16;
        if id == TABLE {
            self.draw_project_tool(item, dpi, contrast, input);
            return true;
        }
        let system = |default, fallback| {
            if contrast {
                unsafe { GetSysColor(fallback) }
            } else {
                default
            }
        };
        let surface = system(color(252, 251, 248), 5);
        let paint = |fill, ink, title: &str, sub: Option<&str>, inset: i32| {
            let mut text_area = area;
            text_area.left += s(inset);
            unsafe {
                let background = CreateSolidBrush(surface);
                FillRect(dc, &area, background);
                DeleteObject(background);
            }
            rounded_fill(dc, area, fill, s(if id == RECENT { 35 } else { 17 }));
            let regular = font(dpi, if id == RECENT { 14 } else { 12 }, 400);
            let heading = font(dpi, if id == BANNER { 24 } else { 19 }, 700);
            if id == BANNER {
                let folder = Rect {
                    left: area.left + s(17),
                    top: area.top + s(25),
                    right: area.left + s(61),
                    bottom: area.top + s(57),
                };
                rounded_fill(
                    dc,
                    Rect {
                        right: folder.left + s(19),
                        top: folder.top - s(6),
                        ..folder
                    },
                    system(color(195, 136, 48), 8),
                    s(4),
                );
                rounded_fill(dc, folder, system(color(202, 147, 63), 8), s(6));
                rounded_fill(
                    dc,
                    Rect {
                        top: folder.top + s(7),
                        left: folder.left + s(1),
                        ..folder
                    },
                    system(color(240, 180, 75), 13),
                    s(6),
                );
                text_area.left += s(75);
                text_area.right -= s(if self.can_complete() { 163 } else { 12 });
            }
            unsafe {
                let old = SelectObject(dc, if id == RECENT { regular } else { heading });
                SetBkMode(dc, 1);
                SetTextColor(dc, ink);
                let mut headline = text_area;
                if sub.is_some() {
                    headline.top += s(14);
                    headline.bottom = headline.top + s(29);
                } else {
                    headline.left += s(10);
                    headline.right -= s(10);
                }
                DrawTextW(
                    dc,
                    wide(title).as_ptr(),
                    -1,
                    &mut headline,
                    if id == RECENT { 0x8825 } else { 0x8824 },
                );
                if let Some(subtitle) = sub {
                    text_area.top = headline.bottom;
                    SelectObject(dc, regular);
                    DrawTextW(dc, wide(subtitle).as_ptr(), -1, &mut text_area, 0x8820);
                }
                SelectObject(dc, old);
                DeleteObject(heading);
                DeleteObject(regular);
            }
        };
        match id {
            BANNER => {
                if let Some(path) = self.directory.borrow().as_ref() {
                    paint(
                        system(color(247, 236, 215), 5),
                        system(color(71, 59, 41), 8),
                        &folder_name(path).to_string_lossy(),
                        Some(&path.to_string_lossy()),
                        0,
                    );
                } else {
                    paint(
                        system(color(247, 236, 215), 5),
                        system(color(71, 59, 41), 8),
                        choose("Open a project folder", "打开项目目录"),
                        Some(choose(
                            "Choose a directory to configure its tools.",
                            "选择目录后即可查看和配置工具版本。",
                        )),
                        0,
                    );
                }
                true
            }
            TOOL_HEADING => {
                if let Some(tool) = self.with_tool(|tool| tool.name.clone()) {
                    let (fill, ink) = super::home::tool_colors(&tool);
                    // Keep the prototype art on the left while text remains native GDI text.
                    paint(
                        system(fill, 5),
                        system(ink, 8),
                        &tool_label(&tool),
                        Some(choose("Project version settings", "本项目的版本设置")),
                        53,
                    );
                    if !contrast {
                        super::home::draw_tool_art(
                            dc,
                            Rect {
                                left: area.left + s(8),
                                top: area.top + s(10),
                                right: area.left + s(50),
                                bottom: area.top + s(52),
                            },
                            &tool,
                        );
                    }
                }
                true
            }
            RECENT => {
                let caption = text(item.window);
                let hover = input.hovered(item.window) || item.state & 1 != 0;
                let fill = if hover {
                    color(242, 235, 222)
                } else {
                    color(245, 242, 235)
                };
                paint(
                    system(fill, 5),
                    system(color(61, 53, 44), 8),
                    &caption.to_string_lossy(),
                    None,
                    15,
                );
                project_picker::draw_folder(
                    dc,
                    area.left + s(11),
                    area.top + (area.bottom - area.top - s(12)) / 2,
                    dpi,
                    system(color(157, 118, 65), 8),
                );
                if item.state & 0x10 != 0 && input.keyboard() {
                    focus_outline(dc, area, dpi, contrast.then(|| unsafe { GetSysColor(8) }));
                }
                true
            }
            _ => false,
        }
    }

    fn draw_project_tool(&self, item: &DrawItem, dpi: u32, contrast: bool, input: &Interaction) {
        let project = self.project.borrow();
        let Some(tool) = project
            .as_ref()
            .and_then(|project| project.tools.get(item.item_id as usize))
        else {
            return;
        };
        let selected = self.table.selected() == Some(item.item_id as usize);
        let dc = item.dc;
        let s = |n| scale(dpi, n);
        let system = |normal, sys| {
            if contrast {
                unsafe { GetSysColor(sys) }
            } else {
                normal
            }
        };
        let ([name, version, source, status], tone) = project_row(tool);
        let (language_fill, _) = super::home::tool_colors(&tool.name);
        let mut area = item.area;
        let mut client = Rect::default();
        unsafe { GetClientRect(item.window, &mut client) };
        area.right = client.right;
        let backdrop = system(color(255, 255, 255), 5);
        let foreground = system(color(50, 44, 37), if selected { 14 } else { 8 });
        let secondary = system(color(108, 103, 93), if selected { 14 } else { 8 });
        let status_color = if matches!(tone, Tone::Warning) {
            system(color(135, 78, 34), if selected { 14 } else { 8 })
        } else {
            secondary
        };
        let fill = if selected {
            system(language_fill, 13)
        } else if self.table.row_hovered(item.item_id as usize) {
            system(color(248, 245, 240), 15)
        } else {
            backdrop
        };
        unsafe {
            let brush = CreateSolidBrush(backdrop);
            FillRect(dc, &area, brush);
            DeleteObject(brush);
        }
        rounded_fill(dc, area.inset(s(3)), fill, s(12));
        let art_left = area.left + s(10);
        let art_top = area.top + s(8);
        let art_drawn = !contrast
            && super::home::draw_tool_art(
                dc,
                Rect {
                    left: art_left,
                    top: art_top,
                    right: art_left + s(37),
                    bottom: art_top + s(37),
                },
                &tool.name,
            );
        let art_space = s(if art_drawn { 55 } else { 13 });
        let regular = unsafe { SendMessageW(item.window, 0x0031, 0, 0) as Handle };
        let heading = font(dpi, 16, 630);
        unsafe {
            let previous = SelectObject(dc, heading);
            SetBkMode(dc, 1);
            SetTextColor(dc, foreground);
            let mut main = Rect {
                left: area.left + art_space,
                top: area.top + s(6),
                right: area.right - s(83),
                bottom: area.top + s(28),
            };
            DrawTextW(dc, wide(name).as_ptr(), -1, &mut main, 0x8824);
            let mut active = Rect {
                left: area.right - s(88),
                top: main.top,
                right: area.right - s(12),
                bottom: main.bottom,
            };
            DrawTextW(dc, wide(version).as_ptr(), -1, &mut active, 0x8826);
            SelectObject(dc, regular);
            SetTextColor(dc, secondary);
            let mut origin = Rect {
                top: main.bottom,
                bottom: area.bottom - s(5),
                ..main
            };
            DrawTextW(dc, wide(source).as_ptr(), -1, &mut origin, 0x8824);
            SetTextColor(dc, status_color);
            let mut state = Rect {
                top: active.bottom,
                bottom: origin.bottom,
                ..active
            };
            DrawTextW(dc, wide(status).as_ptr(), -1, &mut state, 0x8826);
            SelectObject(dc, previous);
            DeleteObject(heading);
            if selected && GetFocus() == item.window && input.keyboard() {
                focus_outline(dc, area, dpi, contrast.then(|| GetSysColor(14)));
            }
        }
    }

    pub fn load(&self, path: PathBuf) -> Result<()> {
        let previous = self.with_tool(|tool| tool.name.clone());
        self.directory.replace(Some(path.clone()));
        set_text(self.banner, path.as_os_str());
        set_text(
            self.recent,
            format!("{}  ⌄", folder_name(&path).to_string_lossy()),
        );
        unsafe { InvalidateRect(self.banner, null(), 1) };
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
        self.update_selection();
        self.show(self.visible.get());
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
        unsafe { InvalidateRect(self.tool, null(), 1) };
    }

    pub fn busy(&self, busy: bool) {
        self.busy.set(busy);
        self.show(self.visible.get());
        self.update_actions();
    }

    pub fn update_actions(&self) {
        let busy = self.busy.get();
        let enabled_state = self
            .with_tool(|tool| !tool.versions.is_empty())
            .unwrap_or(false);
        let changed = self
            .with_tool(|tool| {
                let candidate =
                    selected(self.version, CB_GETCURSEL).and_then(|index| tool.versions.get(index));
                let setting = tool
                    .selection
                    .as_ref()
                    .filter(|entry| matches!(entry.source, Source::Project(_)))
                    .and_then(|entry| entry.version.as_ref());
                candidate.is_some() && candidate != setting
            })
            .unwrap_or(false);
        enabled(self.save, !busy && changed);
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
        for window in [self.remove, self.install] {
            let visible = self.visible.get()
                && self.project.borrow().is_some()
                && unsafe { IsWindowEnabled(window) != 0 };
            unsafe { ShowWindow(window, if visible { 5 } else { 0 }) };
        }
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
