use super::*;
use cart::gui_service::project_launch::{Mode, Target};

impl Ui<'_, '_> {
    /// Draws the launch control ending at `right` and returns its area.
    pub(super) fn project_shortcut_buttons(&mut self, right: f32, mid: f32) -> R {
        let last = self.a.last_shortcut();
        let enabled = self.a.projects.directory.is_ok();
        let label = last.map_or_else(
            || choose("Open with", "打开方式").to_owned(),
            |target| {
                let name = self.a.shortcuts.name(target);
                format_message!("Open in {name}", "用 {name} 打开")
            },
        );
        let width = (self.d.text_width(&label, Text::BODY).ceil() + 28.).clamp(84., 174.);
        let b = r(right - width - 34., mid - 18., width + 34., 36.);
        let main = r(b.x, b.y, width, b.h);
        let arrow = r(b.x + width, b.y, 34., b.h);
        if enabled {
            if last.is_some() {
                if !self.a.shortcuts.working {
                    self.hit(LaunchLast, main);
                }
                self.hit(LaunchPicker, arrow);
            } else {
                self.hit(LaunchPicker, b);
            }
        }
        let hover = self.hover(LaunchPicker).max(self.hover(LaunchLast));
        let (fill, ink) = if enabled {
            (mix(PRIMARY, PRIMARY_HOVER, hover), PAPER)
        } else {
            (SOFT, DISABLED)
        };
        self.d.box_(b, 10., fill, 0);
        self.d.label(main.inset(6.), &label, Text::BODY, ink, 1);
        self.d.line(
            arrow.x,
            mid - 9.,
            arrow.x,
            mid + 9.,
            with_alpha(ink, 70),
            1.,
        );
        self.d
            .icon("down", r(arrow.x + 9., mid - 8., 16., 16.), ink);
        let (id, area) = if self.a.focus == Some(LaunchLast) {
            (LaunchLast, main)
        } else {
            (LaunchPicker, if last.is_some() { arrow } else { b })
        };
        if self.a.keyboard && self.a.focus == Some(id) {
            self.d.box_(area.inset(3.), 7., 0, PAPER);
        }
        b
    }
    fn shortcut_icon(&self, target: Target, b: R) {
        if let Some(picture) = self.a.shortcuts.icons.get(&target) {
            self.custom_art("", "", Some(picture), b);
            return;
        }
        let (initials, color) = match target {
            Target::Terminal => {
                self.d.icon("terminal", b.inset(2.), PRIMARY);
                return;
            }
            Target::Idea => ("IJ", 0xff6745bd),
            Target::IdeaOss => ("IC", 0xff4857a5),
            Target::VsCode => ("VS", 0xff1675b5),
            Target::PyCharm => ("PC", 0xff237454),
            Target::GoLand => ("Go", 0xff097d91),
            Target::Codex => ("CX", 0xff315383),
            Target::OpenCode => ("OC", 0xff3e4148),
            Target::ClaudeDesktop => ("Cl", 0xffb5502c),
            Target::Antigravity => ("AG", 0xff495cc5),
            Target::Explorer => {
                self.d.box_(b, 8., 0xffffefc4, 0);
                self.d.icon("folder", b.inset(5.), 0xff985906);
                return;
            }
            Target::Custom(_) => {
                self.custom_art(self.a.shortcuts.name(target), "", None, b.inset(-3.));
                return;
            }
        };
        self.d.box_(b, 8., color, 0);
        self.d.label(b, initials, Text::BODY_MEDIUM, PAPER, 1);
    }

    pub(super) fn shortcut_menu(&mut self, anchor: R, t: f32) {
        let restoring = self.a.shortcuts.restoring;
        let targets = self.a.shortcuts.targets(restoring);
        let busy = self.a.shortcuts.working;
        let can_restore = restoring || !self.a.shortcuts.targets(true).is_empty();
        let last = self.a.last_shortcut();
        let width = 320f32.min(self.w - 16.);
        let x = (anchor.x + anchor.w - width).max(8.);
        let y = anchor.y + anchor.h + 6. - (1. - t) * 4.;
        let footer = 54. + if self.a.error.is_empty() { 0. } else { 26. };
        let rows = (((self.h - y - footer - 16.) / 40.).floor() as usize)
            .clamp(1, 9)
            .min(targets.len().max(1));
        let panel = r(x, y, width, rows as f32 * 40. + 8. + footer);
        let bottom = y + panel.h;
        let right = x + width;
        self.a.hits.clear();
        self.clip = r(0., 0., self.w, self.h);
        for outside in [
            r(0., 0., self.w, y),
            r(0., bottom, self.w, self.h - bottom),
            r(0., y, x, panel.h),
            r(right, y, self.w - right, panel.h),
        ] {
            self.hit(Cancel, outside);
        }
        self.shadow(panel, 15., 2.);
        self.d.box_(panel, 15., PAPER, BORDER);
        self.a.overlay_max_scroll = targets.len().saturating_sub(rows);
        self.a.overlay_scroll = self.a.overlay_scroll.min(self.a.overlay_max_scroll);
        let scroll = self.a.overlay_max_scroll > 0;
        let area = r(x + 6., y + 7., width - 12., rows as f32 * 40.);
        if targets.is_empty() {
            let hint = if self.a.shortcuts.scanning() {
                choose("Detecting apps…", "正在检测应用…")
            } else {
                choose("Add an app to open this project.", "添加应用后即可打开项目")
            };
            self.d.label(area, hint, Text::NOTE, MUTED, 1);
        }
        for (i, &target) in targets
            .iter()
            .skip(self.a.overlay_scroll)
            .take(rows)
            .enumerate()
        {
            let row = r(
                area.x,
                area.y + i as f32 * 40.,
                area.w - if scroll { 22. } else { 0. },
                39.,
            );
            self.shortcut_row(target, row, last == Some(target));
        }
        if scroll {
            self.overlay_arrows(area);
            self.popover_scrollbar(area, rows, true);
        }
        if !self.a.error.is_empty() {
            self.d.label(
                r(x + 14., bottom - 78., width - 28., 24.),
                &self.a.error,
                Text::NOTE,
                DANGER,
                0,
            );
        }
        self.d
            .line(x + 12., bottom - 49., right - 12., bottom - 49., LINE, 1.);
        let by = bottom - 42.;
        let kind = if busy {
            Button::Disabled
        } else {
            Button::Quiet
        };
        if can_restore {
            self.button(
                LaunchRestore,
                r(x + 8., by, 88., 34.),
                if restoring {
                    choose("Back", "返回")
                } else {
                    choose("Restore", "恢复预设")
                },
                if restoring { "back" } else { "" },
                kind,
            );
        }
        self.button(
            LaunchDetect,
            r(
                if can_restore { right - 212. } else { x + 8. },
                by,
                100.,
                34.,
            ),
            choose("Rescan", "重新检测"),
            "refresh",
            kind,
        );
        self.button(
            LaunchAdd,
            r(right - 108., by, 100., 34.),
            choose("Add app", "添加应用"),
            "plus",
            if busy {
                Button::Disabled
            } else {
                Button::Accent
            },
        );
    }

    fn shortcut_row(&mut self, target: Target, row: R, last: bool) {
        let id = LaunchTarget(target);
        let edit = LaunchEdit(target);
        let details = LaunchDetails(target);
        let remove = LaunchRemove(target);
        let restoring = self.a.shortcuts.restoring;
        let busy = self.a.shortcuts.working;
        let confirming = self.a.shortcuts.removing == Some(target);
        let current = if self.a.keyboard {
            self.a.focus
        } else {
            self.a.hover
        };
        let hover = current.is_some_and(|a| [id, edit, details, remove].contains(&a));
        let actions = !busy && !restoring && hover;
        let right = row.x + row.w;
        if !busy && !confirming {
            self.hit(id, row);
        }
        if hover || confirming {
            self.d.box_(row, 9., SOFT, 0);
        }
        self.shortcut_icon(target, r(row.x + 8., row.y + 7., 25., 25.));
        let mode = self.a.shortcuts.mode(target);
        let mut end = right - 10.;
        if confirming {
            self.button(
                LaunchKeep,
                r(right - 138., row.y + 4., 56., 31.),
                choose("Cancel", "取消"),
                "",
                Button::Quiet,
            );
            self.button(
                LaunchConfirmRemove(target),
                r(right - 78., row.y + 4., 74., 31.),
                choose("Remove", "确认移除"),
                "",
                Button::Danger,
            );
            end = right - 142.;
        } else if actions {
            self.button(
                edit,
                r(right - 86., row.y + 4., 48., 31.),
                choose("Path", "配置"),
                "",
                Button::Secondary,
            );
            self.button(
                remove,
                r(right - 35., row.y + 4., 31., 31.),
                "",
                "close",
                Button::Quiet,
            );
            end = right - 92.;
            if target.is_custom() {
                self.button(
                    details,
                    r(end - 44., row.y + 4., 44., 31.),
                    choose("Edit", "编辑"),
                    "",
                    Button::Quiet,
                );
                end -= 48.;
            }
        } else {
            let status = if restoring {
                choose("Restore", "恢复")
            } else if mode == Some(Mode::AppOnly) {
                choose("App only", "仅启动应用")
            } else {
                ""
            };
            if !restoring && last {
                self.d
                    .icon("check", r(end - 17., row.y + 11., 17., 17.), PRIMARY);
                end -= 25.;
            }
            if !status.is_empty() {
                self.d.label(
                    r(end - 80., row.y, 80., row.h),
                    status,
                    Text::NOTE,
                    if restoring { PRIMARY } else { MUTED },
                    2,
                );
                end -= 88.;
            }
        }
        self.d.label(
            r(row.x + 42., row.y, end - row.x - 42., row.h),
            self.a.shortcuts.name(target),
            Text::NAV,
            INK,
            0,
        );
        self.ring(id, row, 8.);
    }
    pub(super) fn project_shortcut_settings(&mut self, area: R) {
        let busy = self.a.shortcuts.working;
        let label = choose("App name", "应用名称");
        self.d
            .label(r(area.x, area.y, 75., 32.), label, Text::NOTE, MUTED, 0);
        self.field(LaunchName, r(area.x + 76., area.y, area.w - 76., 32.), "");
        let top = area.y + 39.;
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
        let y = top + 56.;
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
        let bounds = |app: &App, action| app.hits.iter().find(|(id, _)| *id == action).unwrap().1;
        let project = bounds(ui.a, Projects);
        let picker = bounds(ui.a, LaunchPicker);
        let refresh = bounds(ui.a, Refresh);
        assert!(project.x + project.w <= refresh.x);
        assert!(refresh.x + refresh.w <= picker.x);
        assert!(picker.x + picker.w <= ui.w);

        ui.a.open(Modal::Shortcuts);
        ui.popover(Modal::Shortcuts, 1.);
        let target = Target::Explorer;
        let row = bounds(ui.a, LaunchTarget(target));
        assert!(row.y > picker.y + picker.h);
        assert!(row.y + row.h <= bounds(ui.a, LaunchAdd).y);
        assert!(!ui.a.hits.iter().any(|(id, _)| matches!(
            id,
            LaunchEdit(_) | LaunchRemove(_) | LaunchTarget(Target::Idea)
        )));

        ui.a.keyboard = false;
        ui.a.hover = Some(LaunchTarget(target));
        ui.shortcut_menu(picker, 1.);
        let edit = bounds(ui.a, LaunchEdit(target));
        assert!(edit.x + edit.w <= bounds(ui.a, LaunchRemove(target)).x);
        ui.a.hover = Some(LaunchEdit(target));
        ui.shortcut_menu(picker, 1.);
        assert_eq!(bounds(ui.a, LaunchEdit(target)).x, edit.x);

        ui.a.apply(LaunchRemove(target));
        ui.shortcut_menu(picker, 1.);
        assert!(bounds(ui.a, LaunchKeep).x < bounds(ui.a, LaunchConfirmRemove(target)).x);
        assert!(!ui.a.hits.iter().any(|(id, _)| *id == LaunchTarget(target)));
        ui.a.apply(LaunchKeep);
        ui.a.apply(LaunchAdd);
        ui.a.error = "Example error".into();
        ui.dialog(Modal::ShortcutSettings, 1.);
        assert!(ui.a.hits.iter().any(|(id, _)| *id == LaunchName));
        let args = bounds(ui.a, LaunchArguments);
        let save = bounds(ui.a, Ok);
        assert!(args.y + args.h < save.y);
        assert!(save.y + save.h < ui.h);
    }
}
