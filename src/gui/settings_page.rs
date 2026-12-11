use super::native::*;
use super::settings_core::{Action, Snapshot};
use super::window::{button, enabled, label};
use crate::messages::choose;
use std::cell::{Cell, RefCell};
use std::io;

pub const AUTO: u16 = 301;
pub const CACHE: u16 = 303;
pub const REFRESH: u16 = 305;
const REPAIR_AUTO: u16 = 306;
const REPAIR_CACHE: u16 = 307;
pub const RULES: u16 = 309;
pub const SHIMS: u16 = 310;

pub struct Settings {
    sections: [Handle; 2],
    headings: [Handle; 4],
    status: [Handle; 4],
    switches: [Handle; 2],
    repair: [Handle; 2],
    refresh: Handle,
    rules: Handle,
    shims: Handle,
    state: RefCell<Option<Snapshot>>,
    busy: Cell<bool>,
    tools_writable: Cell<bool>,
}

impl Settings {
    pub fn new(parent: Handle) -> io::Result<Self> {
        let caption = |text| label(parent, text);
        let action = |id, text| button(parent, id, text);
        let loading = choose("Checking status…", "正在检查状态…");
        Ok(Self {
            sections: [
                caption(choose("Terminal integration", "终端集成"))?,
                caption(choose("Installation & tool rules", "安装与工具规则"))?,
            ],
            headings: [
                caption(choose(
                    "PowerShell automatic switching",
                    "PowerShell 自动切换",
                ))?,
                caption(choose("Background acceleration", "后台加速"))?,
                caption(choose("Installation location", "安装位置"))?,
                caption(choose("Tool rules", "工具规则"))?,
            ],
            status: [
                caption(loading)?,
                caption(loading)?,
                caption(loading)?,
                caption(choose(
                    "Manage tools.toml and Cart shims.",
                    "管理 tools.toml 和工具启动器。",
                ))?,
            ],
            switches: [action(AUTO, "")?, action(CACHE, "")?],
            repair: [
                action(REPAIR_AUTO, choose("Repair", "修复"))?,
                action(REPAIR_CACHE, choose("Repair", "修复"))?,
            ],
            refresh: action(REFRESH, choose("Refresh status", "刷新状态"))?,
            rules: action(RULES, choose("Edit tools.toml…", "编辑 tools.toml…"))?,
            shims: action(SHIMS, choose("Refresh shims", "刷新工具启动器"))?,
            state: RefCell::new(None),
            busy: Cell::new(false),
            tools_writable: Cell::new(false),
        })
    }

    pub fn controls(&self) -> impl Iterator<Item = Handle> {
        self.sections
            .into_iter()
            .chain(self.headings)
            .chain(self.status)
            .chain(self.switches)
            .chain([self.refresh, self.rules, self.shims])
            .chain(self.repair)
    }

    pub fn show(&self, visible: bool) {
        for control in self.controls() {
            let show = visible && !self.repair.contains(&control);
            unsafe { ShowWindow(control, if show { 5 } else { 0 }) };
        }
        if visible {
            self.update_buttons();
        }
    }

    pub fn layout(&self, width: i32, dpi: u32, offset: i32) {
        let put = |window, x, y, w, h| place(window, dpi, x, y - offset, w, h);
        put(self.refresh, width - 152, 18, 130, 36);
        for (index, y) in [99, 173, 282, 353].into_iter().enumerate() {
            put(self.headings[index], 40, y, width - 220, 23);
            let status_width = if index < 2 { width - 188 } else { width - 78 };
            put(self.status[index], 40, y + 25, status_width, 42);
        }
        put(self.sections[0], 40, 72, width - 80, 21);
        put(self.sections[1], 40, 256, width - 80, 21);
        for index in 0..2 {
            let y = 113 + index as i32 * 74;
            put(self.switches[index], width - 89, y, 54, 34);
            put(self.repair[index], width - 164, y, 69, 32);
        }
        put(self.rules, width - 326, 399, 144, 34);
        put(self.shims, width - 174, 399, 140, 34);
    }

    pub fn set_fonts(&self, heading: Handle) {
        for title in self.headings {
            set_font(title, heading);
        }
    }

    pub fn loaded(&self) -> bool {
        self.state.borrow().is_some()
    }

    pub fn render(&self, snapshot: Snapshot) {
        for (index, (summary, details)) in [
            (&snapshot.profile_summary, &snapshot.profile),
            (&snapshot.daemon_summary, &snapshot.daemon),
        ]
        .into_iter()
        .enumerate()
        {
            let explanation = details.lines().nth(1).unwrap_or("");
            set_text(self.status[index], format!("{summary}\r\n{explanation}"));
        }
        set_text(self.status[2], &snapshot.installation);
        self.state.replace(Some(snapshot));
        self.update_buttons();
    }

    pub fn switch_on(&self, id: u16) -> bool {
        self.state.borrow().as_ref().is_some_and(|value| {
            if id == AUTO {
                value.auto_requested
            } else {
                value.daemon_requested
            }
        })
    }

    pub fn set_tool_root(&self, available: bool) {
        self.tools_writable.set(available);
        self.update_buttons();
    }

    pub fn busy(&self, busy: bool) {
        self.busy.set(busy);
        self.update_buttons();
    }

    fn update_buttons(&self) {
        let state = self.state.borrow();
        let idle = !self.busy.get();
        for (index, title) in [
            choose("PowerShell automatic switching", "PowerShell 自动切换"),
            choose("Background acceleration", "后台加速"),
        ]
        .into_iter()
        .enumerate()
        {
            let (on, can_enable, can_disable, writable) =
                state.as_ref().map_or((false, false, false, false), |s| {
                    if index == 0 {
                        (
                            s.auto_requested,
                            s.can_enable_auto,
                            s.can_disable_auto,
                            s.writable,
                        )
                    } else {
                        (
                            s.daemon_requested,
                            s.can_enable_daemon,
                            s.can_disable_daemon,
                            s.writable,
                        )
                    }
                });
            let description = if on {
                choose("Disable", "关闭")
            } else {
                choose("Enable", "启用")
            };
            set_text(self.switches[index], format!("{description} {title}"));
            enabled(
                self.switches[index],
                writable && idle && if on { can_disable } else { can_enable },
            );
            enabled(self.repair[index], idle && writable);
            let visible = unsafe { IsWindowVisible(self.switches[index]) } != 0;
            unsafe {
                ShowWindow(
                    self.repair[index],
                    if visible && on && can_enable && writable {
                        5
                    } else {
                        0
                    },
                )
            };
        }
        enabled(self.refresh, idle);
        for control in [self.rules, self.shims] {
            enabled(control, idle && self.tools_writable.get());
        }
    }

    pub fn command(&self, id: u16) -> Option<Action> {
        if self.busy.get() {
            return None;
        }
        Some(match id {
            REFRESH => Action::Read,
            AUTO => Action::Automatic(!self.switch_on(AUTO)),
            CACHE => Action::Background(!self.switch_on(CACHE)),
            REPAIR_AUTO => Action::Automatic(true),
            REPAIR_CACHE => Action::Background(true),
            _ => return None,
        })
    }
}
