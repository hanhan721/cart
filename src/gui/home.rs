use super::core::{Catalog, ToolStatus};
use super::native::*;
use super::table::{Table, Tone};
use super::window::{button, enabled, label, tool_label};
use crate::messages::choose;
use std::cell::RefCell;
use std::io;

pub const TABLE: u16 = 401;
pub const INSTALL: u16 = 402;
pub const REFRESH: u16 = 403;
pub const DETAILS: u16 = 404;

pub struct Home {
    pub table: Table,
    install: Handle,
    refresh: Handle,
    summary: Handle,
    names: RefCell<Vec<String>>,
}

impl Home {
    pub fn new(parent: Handle) -> io::Result<Self> {
        Ok(Self {
            install: button(parent, INSTALL, choose("Install tools", "安装工具"))?,
            refresh: button(parent, REFRESH, choose("Refresh", "刷新"))?,
            table: Table::new(
                parent,
                TABLE,
                [
                    choose("Tool", "工具"),
                    choose("Installed versions", "本机安装"),
                    choose("User global", "账户全局"),
                    choose("Status", "状态"),
                ],
                DETAILS,
                choose("Details ›", "详情 ›"),
            )?,
            summary: label(parent, "")?,
            names: RefCell::new(Vec::new()),
        })
    }

    pub fn controls(&self) -> impl Iterator<Item = Handle> {
        [self.install, self.refresh, self.summary]
            .into_iter()
            .chain(self.table.controls())
    }

    pub fn layout(&self, width: i32, height: i32, dpi: u32, offset: i32) {
        let put = |window, x, y, w, h| place(window, dpi, x, y - offset, w, h);
        let right = width - 24;
        let install = action_width(self.install, dpi, 138);
        let refresh = action_width(self.refresh, dpi, 78);
        put(self.install, right - install, 24, install, 36);
        put(self.refresh, right - install - refresh - 8, 24, refresh, 36);
        put(self.summary, 24, 76, width - 48, 38);
        self.table.layout(
            dpi,
            (24, 122 - offset, width - 48, height - 146),
            [18, 37, 21, 24],
        );
    }

    pub fn tool(&self, row: Option<usize>) -> Option<String> {
        self.names.borrow().get(row?).cloned()
    }

    pub fn render(&self, catalog: &Catalog) {
        let selection = self.tool(self.table.selected());
        let mut tools: Vec<_> = catalog
            .tool_names()
            .into_iter()
            .map(|name| {
                let global = catalog.global_version(&name);
                let versions = catalog.local_versions(&name);
                let status = catalog.status(&name, global.map(|(_, available)| available));
                let global = match global {
                    Some((version, _)) => version,
                    None if catalog.globals_loaded => choose("Not set", "未设置"),
                    None => choose("Unknown", "未知"),
                }
                .to_owned();
                (status, name, global, versions)
            })
            .collect();
        tools.sort_by(|left, right| (&left.0, &left.1).cmp(&(&right.0, &right.1)));
        let count = tools.iter().filter(|entry| !entry.3.is_empty()).count();
        let total = tools.iter().map(|entry| entry.3.len()).sum::<usize>();
        let rows = tools
            .iter()
            .map(|(status, name, global, versions)| {
                let mut installed = versions
                    .iter()
                    .take(3)
                    .cloned()
                    .collect::<Vec<_>>()
                    .join(",  ");
                if versions.len() > 3 {
                    installed.push_str(&format!("  +{}", versions.len() - 3));
                } else if versions.is_empty() {
                    installed.push_str(if catalog.inventory_loaded {
                        "—"
                    } else {
                        choose("Unknown", "未知")
                    });
                }
                let (state, tone) = match status {
                    ToolStatus::GlobalUnavailable => (
                        choose("Global unavailable", "全局版本不可用"),
                        Tone::Warning,
                    ),
                    ToolStatus::Damaged => {
                        (choose("Installation issue", "安装异常"), Tone::Warning)
                    }
                    ToolStatus::Unknown => (choose("Unknown", "未知"), Tone::Warning),
                    ToolStatus::Ready => (choose("Available", "可用"), Tone::Good),
                    ToolStatus::NotInstalled => (choose("Not installed", "未安装"), Tone::Neutral),
                };
                (
                    [
                        tool_label(name).to_owned(),
                        installed,
                        global.clone(),
                        state.to_owned(),
                    ],
                    tone,
                )
            })
            .collect();
        let names: Vec<_> = tools.into_iter().map(|(_, name, _, _)| name).collect();
        let selected = selection
            .and_then(|name| names.iter().position(|item| *item == name))
            .or(Some(0));
        self.names.replace(names);
        self.table.replace(rows, selected);
        let summary = if let Some(error) = &catalog.error {
            error.lines().next().map(str::to_owned).unwrap_or_default()
        } else if total == 0 {
            choose(
                "No local versions yet. Use Install tools to add one.",
                "本机尚未安装工具版本。点击「安装工具」添加。",
            )
            .to_owned()
        } else if crate::chinese() {
            format!("{count} 个工具   ·   {total} 个本机版本")
        } else {
            format!("{count} tools   ·   {total} local versions")
        };
        set_text(self.summary, summary);
    }

    pub fn busy(&self, busy: bool) {
        enabled(self.refresh, !busy);
    }
}
