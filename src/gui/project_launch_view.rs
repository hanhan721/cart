use super::*;
use cart::gui_service::project_launch::{Mode, Target};

impl Ui<'_, '_> {
    pub(super) fn project_shortcut_buttons(&mut self, right: f32, mid: f32) {
        let has_project = self.a.projects.directory.is_ok();
        self.button(
            LaunchTerminal,
            r(right - 414., mid - 17., 90., 34.),
            choose("Terminal", "终端"),
            "terminal",
            if has_project && !self.a.shortcuts.terminal_working {
                Button::Secondary
            } else {
                Button::Disabled
            },
        );
        let last = self
            .a
            .last_shortcut()
            .map(|target| self.a.shortcuts.name(target).to_owned());
        self.button(
            LaunchLast,
            r(right - 316., mid - 17., 124., 34.),
            last.as_deref()
                .unwrap_or_else(|| choose("Open with", "打开方式")),
            "",
            if has_project && !self.a.shortcuts.working {
                Button::Accent
            } else {
                Button::Disabled
            },
        );
        self.button(
            LaunchPicker,
            r(right - 191., mid - 17., 36., 34.),
            "",
            "down",
            if has_project {
                Button::Secondary
            } else {
                Button::Disabled
            },
        );
    }

    pub(super) fn project_shortcuts(&mut self, area: R, setup: bool) {
        let targets = self.a.shortcuts.targets(setup);
        let row_count = targets.len().div_ceil(2);
        self.a.overlay_max_scroll = row_count.saturating_sub(SHORTCUT_ROWS);
        self.a.overlay_scroll = self.a.overlay_scroll.min(self.a.overlay_max_scroll);
        let list_width = area.w
            - if self.a.overlay_max_scroll > 0 {
                24.
            } else {
                0.
            };
        let width = (list_width - 8.) / 2.;
        let busy = self.a.shortcuts.working;
        let selected = self.a.shortcuts.selected;
        for (i, target) in targets
            .into_iter()
            .skip(self.a.overlay_scroll * 2)
            .take(SHORTCUT_ROWS * 2)
            .enumerate()
        {
            let bounds = r(
                area.x + (i % 2) as f32 * (width + 8.),
                area.y + (i / 2) as f32 * 36.,
                width,
                32.,
            );
            let id = LaunchTarget(target);
            let mode = self.a.shortcuts.mode(target);
            if !busy {
                self.hit(id, bounds);
            }
            self.d.box_(
                bounds,
                8.,
                if target == selected {
                    PRIMARY_SOFT
                } else {
                    mix(PAPER, HOVER, self.hover(id))
                },
                if target == selected { PRIMARY } else { LINE },
            );
            self.d.label(
                r(bounds.x + 9., bounds.y, width - 18., 17.),
                self.a.shortcuts.name(target),
                Text::NOTE,
                INK,
                0,
            );
            let status = if target.is_custom() && mode.is_some() {
                choose("Configured", "已配置")
            } else if let Some(mode) = mode {
                mode.status()
            } else if self.a.shortcuts.scanning() {
                ""
            } else if self.a.shortcuts.manual(target) {
                choose("Executable unavailable", "可执行文件不可用")
            } else {
                choose("Not detected", "未检测到")
            };
            self.d.label(
                r(bounds.x + 9., bounds.y + 15., width - 18., 16.),
                status,
                Text::NOTE,
                MUTED,
                0,
            );
            self.ring(id, bounds, 8.);
        }
        if self.a.overlay_max_scroll > 0 {
            self.overlay_arrows(r(area.x, area.y, area.w, SHORTCUT_ROWS as f32 * 36.));
        }
        let mode = self.a.shortcuts.mode(selected);
        let controls = area.y + 184.;
        let y = controls + 37.;
        self.button(
            if setup { LaunchAdd } else { LaunchSetup },
            r(area.x, controls, 131., 32.),
            if setup {
                choose("Add custom app", "添加自定义应用")
            } else {
                choose("Manage apps", "管理应用")
            },
            if setup { "plus" } else { "settings" },
            if !busy {
                Button::Secondary
            } else {
                Button::Disabled
            },
        );
        self.button(
            LaunchDetect,
            r(area.x + 137., controls, 105., 32.),
            choose("Detect again", "重新检测"),
            "refresh",
            if busy {
                Button::Disabled
            } else {
                Button::Secondary
            },
        );
        if !setup && mode.is_some_and(Mode::accepts_environment) {
            let on = self.a.shortcuts.environment();
            self.button(
                LaunchEnvironment,
                r(area.x + 248., controls, area.w - 248., 32.),
                if on {
                    choose("Project environment on", "项目环境已开启")
                } else {
                    choose("Project environment off", "项目环境已关闭")
                },
                "",
                if busy {
                    Button::Disabled
                } else if on {
                    Button::Accent
                } else {
                    Button::Secondary
                },
            );
        }
        let hint = if self.a.shortcuts.scanning() {
            choose("Detecting installed apps…", "正在检测已安装的应用…")
        } else if busy {
            choose("Working…", "正在处理…")
        } else if mode == Some(Mode::AppOnly) {
            choose(
                "Open the folder from inside the app.",
                "请在应用中选择项目目录。",
            )
        } else if mode.is_some_and(Mode::accepts_environment) && self.a.shortcuts.environment() {
            choose(
                "The environment applies to the process Cart starts.",
                "项目环境应用于 Cart 启动的进程。",
            )
        } else if self.a.shortcuts.manual(selected) {
            choose(
                "Using the configured executable.",
                "正在使用手动配置的可执行文件。",
            )
        } else if mode == Some(Mode::ClaudeDesktop) {
            choose(
                "Requires Claude Desktop and an up-to-date Claude Code.",
                "需要 Claude Desktop 和新版 Claude Code。",
            )
        } else {
            ""
        };
        self.d.label(
            r(area.x, y, area.w, (area.y + area.h - y).min(24.).max(0.)),
            hint,
            Text::NOTE,
            MUTED,
            0,
        );
    }

    pub(super) fn project_shortcut_settings(&mut self, area: R) {
        let target = self.a.shortcuts.edit_target;
        let custom = self.a.shortcuts.editing_custom();
        let busy = self.a.shortcuts.working;
        let mut top = area.y;
        if custom {
            let label = choose("App name", "应用名称");
            self.d
                .label(r(area.x, top, 75., 32.), label, Text::NOTE, MUTED, 0);
            self.field(LaunchName, r(area.x + 76., top, area.w - 76., 32.), "");
            top += 39.;
        }
        self.d.label(
            r(area.x, top, area.w, 20.),
            choose("Executable", "可执行文件"),
            Text::NOTE,
            MUTED,
            0,
        );
        self.field(
            LaunchExe,
            r(area.x, top + 20., area.w - 94., 32.),
            choose("Full path to .exe", ".exe 文件完整路径"),
        );
        self.button(
            LaunchBrowse,
            r(area.x + area.w - 86., top + 20., 86., 32.),
            choose("Browse", "浏览"),
            "folder",
            if busy {
                Button::Disabled
            } else {
                Button::Secondary
            },
        );
        let mut y = top + 56.;
        if custom {
            self.d.label(
                r(area.x, y, area.w, 20.),
                choose("Arguments (JSON string array)", "参数（JSON 字符串数组）"),
                Text::NOTE,
                MUTED,
                0,
            );
            self.field(
                LaunchArguments,
                r(area.x, y + 20., area.w, 58.),
                "[\"--folder\", \"{project}\", \"{name}\"]",
            );
            self.d.label(
                r(area.x, y + 80., area.w, 20.),
                choose(
                    "{project} inserts the path. {name} inserts the folder name.",
                    "{project} 代表项目路径，{name} 代表目录名称。",
                ),
                Text::NOTE,
                MUTED,
                0,
            );
            y += 103.;
        } else {
            let hint = if let Some(path) = self.a.shortcuts.detected_path() {
                format_message!("Detected: {path}", "检测到：{path}")
            } else if target == Some(Target::ClaudeDesktop) {
                choose(
                    "Select the Claude Code launcher (claude.exe).",
                    "请选择 Claude Code 启动器（claude.exe）。",
                )
                .into()
            } else if matches!(target, Some(Target::Codex | Target::OpenCode)) {
                choose(
                    "A custom executable opens the app only.",
                    "手动配置的可执行文件仅打开应用。",
                )
                .into()
            } else {
                String::new()
            };
            self.d
                .label(r(area.x, y, area.w, 24.), &hint, Text::NOTE, MUTED, 0);
            y += 29.;
        }
        if target.is_some_and(|target| self.a.shortcuts.manual(target)) {
            self.button(
                LaunchReset,
                r(area.x, y, 130., 26.),
                if custom {
                    choose("Remove app", "移除应用")
                } else {
                    choose("Use detection", "恢复自动检测")
                },
                "",
                if busy {
                    Button::Disabled
                } else {
                    Button::Secondary
                },
            );
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn project_app_controls_fit_the_minimum_window() {
        let assets = Assets::new();
        let frame = Image::blank(600, 455);
        let draw = Draw {
            g: frame.graphics(),
            assets: &assets,
        };
        let mut app = App::new(
            Err("fixture".into()),
            Result::Ok(r"D:\Work Folder".into()),
            false,
        );
        app.page = Page::Project;
        let mut ui = Ui {
            a: &mut app,
            d: &draw,
            w: 600.,
            h: 455.,
            clip: r(0., 0., 600., 455.),
        };
        ui.page();
        let bounds = |action| ui.a.hits.iter().find(|(id, _)| *id == action).unwrap().1;
        let project = bounds(Projects);
        let terminal = bounds(LaunchTerminal);
        let last = bounds(LaunchLast);
        let picker = bounds(LaunchPicker);
        let refresh = bounds(Refresh);
        assert!(project.x + project.w <= terminal.x);
        assert!(terminal.x + terminal.w <= last.x);
        assert!(last.x + last.w <= picker.x);
        assert!(picker.x + picker.w <= refresh.x);

        ui.a.open(Modal::Shortcuts);
        ui.dialog(Modal::Shortcuts, 1.);
        let visible: Vec<_> =
            ui.a.hits
                .iter()
                .filter_map(|(id, _)| match id {
                    LaunchTarget(target) => Some(*target),
                    _ => None,
                })
                .collect();
        assert_eq!(visible, [Target::Explorer]);
        assert!(ui.a.hits.iter().any(|(id, _)| *id == Ok));

        ui.a.apply(LaunchSetup);
        ui.dialog(Modal::ShortcutSetup, 1.);
        assert!(
            Target::ALL.iter().all(|target| ui
                .a
                .hits
                .iter()
                .any(|(id, _)| *id == LaunchTarget(*target)))
        );
        ui.a.apply(LaunchAdd);
        ui.a.error = "Example error".into();
        ui.dialog(Modal::ShortcutSettings, 1.);
        assert!(ui.a.hits.iter().any(|(id, _)| *id == LaunchName));
        let args =
            ui.a.hits
                .iter()
                .find(|(id, _)| *id == LaunchArguments)
                .unwrap()
                .1;
        let save = ui.a.hits.iter().find(|(id, _)| *id == Ok).unwrap().1;
        assert!(args.y + args.h < save.y);
        assert!(save.y + save.h < ui.h);
    }
}
