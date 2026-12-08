use super::native::*;
use super::settings_core::{Action, Snapshot};
use super::text_panel;
use super::window::{button, enabled, label};
use crate::Result;
use crate::messages::choose;
use std::cell::{Cell, RefCell};
use std::io;

const AUTO_ON: u16 = 301;
const AUTO_OFF: u16 = 302;
const CACHE_ON: u16 = 303;
const CACHE_OFF: u16 = 304;
const REFRESH: u16 = 305;
const PROFILE_DETAILS: u16 = 306;
const CACHE_DETAILS: u16 = 307;
const INSTALL_DETAILS: u16 = 308;
pub const RULES: u16 = 309;
pub const SHIMS: u16 = 310;

pub struct Settings {
    owner: Handle,
    headings: [Handle; 3],
    status: [Handle; 3],
    details: [Handle; 3],
    buttons: [Handle; 5],
    rules: Handle,
    shims: Handle,
    state: RefCell<Option<Snapshot>>,
    busy: Cell<bool>,
    tools_writable: Cell<bool>,
}

impl Settings {
    pub fn new(owner: Handle, parent: Handle) -> io::Result<Self> {
        let caption = |text| label(parent, text);
        let action = |id, text| button(parent, id, text);
        let loading = choose("Checking status…", "正在检查状态…");
        let details = choose("Details", "详情");
        Ok(Self {
            owner,
            headings: [
                caption(choose(
                    "PowerShell automatic switching",
                    "PowerShell 自动切换",
                ))?,
                caption(choose("Background acceleration", "后台加速"))?,
                caption(choose("Installation & tool rules", "安装与工具规则"))?,
            ],
            status: [caption(loading)?, caption(loading)?, caption(loading)?],
            details: [
                action(PROFILE_DETAILS, details)?,
                action(CACHE_DETAILS, details)?,
                action(INSTALL_DETAILS, details)?,
            ],
            buttons: [
                action(AUTO_ON, choose("Enable", "启用"))?,
                action(AUTO_OFF, choose("Disable", "关闭"))?,
                action(CACHE_ON, choose("Enable", "启用"))?,
                action(CACHE_OFF, choose("Disable", "关闭"))?,
                action(REFRESH, choose("Refresh status", "刷新状态"))?,
            ],
            rules: action(RULES, choose("Edit tools.toml…", "编辑 tools.toml…"))?,
            shims: action(SHIMS, choose("Refresh shims", "刷新工具启动器"))?,
            state: RefCell::new(None),
            busy: Cell::new(false),
            tools_writable: Cell::new(false),
        })
    }

    pub fn controls(&self) -> impl Iterator<Item = Handle> {
        self.headings
            .into_iter()
            .chain(self.status)
            .chain(self.details)
            .chain(self.buttons)
            .chain([self.rules, self.shims])
    }

    pub fn layout(&self, width: i32, dpi: u32, offset: i32) {
        let put = |window, x, y, w, h| place(window, dpi, x, y - offset, w, h);
        put(self.buttons[4], width - 156, 24, 132, 34);
        for index in 0..3 {
            let y = 82 + index as i32 * 105;
            put(self.headings[index], 24, y, width - 166, 24);
            put(self.status[index], 24, y + 34, width - 238, 42);
            put(self.details[index], width - 104, y - 3, 80, 31);
            if index < 2 {
                put(self.buttons[index * 2], width - 208, y + 37, 88, 33);
                put(self.buttons[index * 2 + 1], width - 112, y + 37, 88, 33);
            }
        }
        put(self.rules, 24, 359, 152, 33);
        put(self.shims, 184, 359, 144, 33);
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
        set_text(self.status[0], &snapshot.profile_summary);
        set_text(self.status[1], &snapshot.daemon_summary);
        set_text(
            self.status[2],
            if snapshot.writable {
                choose("View program and tool directories.", "查看程序和工具目录。")
            } else {
                choose("Installation status unavailable.", "无法读取此安装的状态。")
            },
        );
        self.state.replace(Some(snapshot));
        self.update_buttons();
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
        let snapshot = self.state.borrow();
        let idle = !self.busy.get();
        let actions = snapshot
            .as_ref()
            .filter(|snapshot| snapshot.writable && idle);
        let states = actions.map_or([false; 4], |snapshot| {
            [
                snapshot.can_enable_auto,
                snapshot.can_disable_auto,
                snapshot.can_enable_daemon,
                snapshot.can_disable_daemon,
            ]
        });
        for (window, state) in self
            .buttons
            .into_iter()
            .zip(states.into_iter().chain([idle]))
        {
            enabled(window, state);
        }
        for window in self.details {
            enabled(window, snapshot.is_some());
        }
        for window in [self.rules, self.shims] {
            enabled(window, idle && self.tools_writable.get());
        }
    }

    pub fn command(&self, id: u16) -> Result<Option<Action>> {
        if matches!(id, PROFILE_DETAILS | CACHE_DETAILS | INSTALL_DETAILS) {
            let details = self.state.borrow().as_ref().map(|snapshot| match id {
                PROFILE_DETAILS => (
                    choose("PowerShell automatic switching", "PowerShell 自动切换"),
                    snapshot.profile.clone(),
                ),
                CACHE_DETAILS => (
                    choose("Background acceleration", "后台加速"),
                    snapshot.daemon.clone(),
                ),
                _ => (
                    choose("Current installation", "当前安装"),
                    snapshot.installation.clone(),
                ),
            });
            if let Some((title, contents)) = details {
                text_panel::show(self.owner, title, &contents, false)?;
            }
            return Ok(None);
        }
        if self.busy.get() {
            return Ok(None);
        }
        Ok(match id {
            REFRESH => Some(Action::Read),
            AUTO_ON => Some(Action::Automatic(true)),
            AUTO_OFF => Some(Action::Automatic(false)),
            CACHE_ON => Some(Action::Background(true)),
            CACHE_OFF => Some(Action::Background(false)),
            _ => None,
        })
    }
}
