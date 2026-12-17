use super::{Action, App, Modal, Page, WorkResult, settings_service as service};
use std::{path::PathBuf, time::Duration};

pub(super) enum Reply {
    Status(Result<service::Status, String>),
    Rules(Result<service::RulesFile, String>),
    Saved(bool, bool),
    Changed(String, bool, bool),
    Rejected(
        service::RulesFile,
        Option<cart::gui_service::custom::Upload>,
        String,
    ),
    Icon(Result<cart::gui_service::custom::Upload, String>),
    RulesRejected(service::RulesFile, String),
    Updated(
        Action,
        Result<String, String>,
        Result<service::Status, String>,
    ),
    Diagnosis(Result<service::Diagnosis, String>),
}

impl App {
    pub fn setting(&self, index: usize) -> Option<&service::Setting> {
        let state = self.settings_status.as_ref()?.as_ref().ok()?;
        match index {
            0 => Some(&state.profile),
            1 => Some(&state.background),
            _ => None,
        }
    }

    pub(super) fn settings_job(
        &mut self,
        writing: bool,
        work: impl FnOnce() -> Reply + Send + 'static,
    ) {
        self.settings_work = true;
        self.settings_delay.start();
        self.settings_writing = writing;
        let sender = self.sender.clone();
        std::thread::spawn(move || {
            let _ = sender.send(WorkResult::Settings(work()));
        });
    }

    pub(super) fn load_settings(&mut self) {
        if self.settings_work {
            return;
        }
        let root = self.root.as_ref().ok().cloned();
        self.settings_job(false, move || {
            Reply::Status(service::status(root.as_deref(), root.is_some()))
        });
    }

    pub(super) fn toggle_terminal(&mut self, index: usize) {
        let Some(setting) = self
            .setting(index)
            .filter(|setting| setting.editable && !self.settings_work)
        else {
            return;
        };
        let enabled = !setting.enabled;
        self.clear_inline(Action::Toggle(index));
        let root = self.root.as_ref().ok().cloned();
        self.settings_job(true, move || {
            let result =
                service::set_terminal(index == 0, enabled).map(|()| match (index, enabled) {
                    (0, true) => "已添加 Cart 自动切换配置。请重新打开 PowerShell。".into(),
                    (0, false) => "已移除 Cart 自动切换配置。请重新打开 PowerShell。".into(),
                    (_, true) => "已保存后台加速设置。".into(),
                    (_, false) => "已关闭后台加速。请重新打开已激活 Cart 的 PowerShell。".into(),
                });
            Reply::Updated(
                Action::Toggle(index),
                result,
                service::status(root.as_deref(), index == 1 && enabled && root.is_some()),
            )
        });
    }

    pub(super) fn open_rules(&mut self) {
        let Ok(root) = self.root.clone() else {
            return;
        };
        if self.settings_work {
            return;
        }
        self.rules = None;
        self.rule_edit.clear();
        self.open(Modal::Rules);
        self.settings_job(false, move || Reply::Rules(service::load_rules(&root)));
    }

    pub(super) fn save_rules(&mut self) {
        if self.settings_work {
            return;
        }
        let Some(file) = self.rules.take() else {
            return;
        };
        self.error.clear();
        let edited = self.rule_edit.clone();
        self.settings_job(true, move || {
            match service::save_with_icon(&file, &edited, None) {
                Ok((changed, sync)) => Reply::Saved(changed, sync),
                Err(error) => Reply::RulesRejected(file, error),
            }
        });
    }

    pub(super) fn refresh_launchers(&mut self) {
        let Ok(root) = self.root.clone() else {
            return;
        };
        if self.settings_work {
            return;
        }
        self.clear_inline(Action::Shims);
        self.settings_job(true, move || {
            let result = service::refresh_launchers(&root).map(|()| "已同步自定义启动器。".into());
            Reply::Updated(Action::Shims, result, service::status(Some(&root), false))
        });
    }

    pub(super) fn show_settings_details(&mut self) {
        let Some(Ok(state)) = &self.settings_status else {
            return;
        };
        let root = self.root.as_ref();
        let mut report = vec![format!("程序目录　{}", state.directory.display())];
        match root {
            Ok(root) => {
                report.push(format!("CART_INSTALL_ROOT　{}", root.display()));
                report.push(format!("工具规则　{}", root.join("tools.toml").display()));
            }
            Err(error) => report.push(error.clone()),
        }
        report.push(format!("PowerShell 自动切换　{}", state.profile.detail));
        report.push(format!("后台加速　{}", state.background.detail));
        report.extend(state.launchers.iter().cloned());
        self.show_settings_report("路径和启动器", report);
    }

    fn show_settings_report(&mut self, title: &str, lines: Vec<String>) {
        self.settings_report_title = title.into();
        self.settings_report = lines;
        self.open(Modal::SettingsReport);
    }

    pub(super) fn run_diagnosis(&mut self) {
        if self.settings_work {
            return;
        }
        let Ok(root) = self.root.clone() else {
            return;
        };
        let project: PathBuf = match &self.projects.directory {
            Ok(project) => project.clone(),
            Err(error) => {
                self.show_settings_report("无法启动诊断", vec![error.clone()]);
                return;
            }
        };
        self.show_settings_report(
            "诊断当前项目",
            vec![format!("正在运行 cart doctor　{}", project.display())],
        );
        self.settings_job(false, move || {
            Reply::Diagnosis(service::diagnose(&root, &project))
        });
    }

    pub(super) fn receive_settings(&mut self, reply: Reply) {
        self.settings_work = false;
        self.settings_writing = false;
        match reply {
            Reply::Status(status) => self.update_settings(status),
            Reply::Rules(result) if self.modal == Some(Modal::Rules) => match result {
                Ok(file) => {
                    self.rule_edit = file.text().replace("\r\n", "\n").replace('\n', "\r\n");
                    self.rules = Some(file);
                    self.active_edit = Some(Action::Rules);
                    self.focus = self.active_edit;
                }
                Err(error) => self.error = error,
            },
            Reply::Rules(_) => {}
            Reply::Icon(result) => match result {
                Ok(upload) => {
                    self.custom.rule.icon = upload.icon.clone();
                    self.custom.upload = Some(upload);
                    self.open(Modal::Manage(super::Dialog::Basic));
                }
                Err(error) => self.error = error,
            },
            Reply::Rejected(file, upload, error) => {
                self.rules = Some(file);
                self.custom.upload = upload;
                self.logs.push(error.clone());
                self.error = error;
            }
            Reply::Changed(id, removing, sync) => {
                self.dismiss();
                self.logs.push(format!(
                    "{} {id}",
                    if removing {
                        "已移除工具配置"
                    } else {
                        "已保存工具"
                    }
                ));
                self.custom.locate = Some(id);
                self.load_local(super::LocalUpdate::Background);
                if self.page == Page::Project {
                    self.load_project(true);
                }
                if sync {
                    self.rules_changed = true;
                    self.refresh_launchers();
                }
            }
            Reply::Saved(changed, sync) => {
                self.dismiss();
                if changed {
                    self.logs.push("已保存 tools.toml。".into());
                    self.clear_inline(Action::Shims);
                    self.load_local(super::LocalUpdate::Background);
                    if sync {
                        self.rules_changed = true;
                        self.refresh_launchers();
                    }
                } else {
                    self.logs.push("tools.toml 无更改。".into());
                }
            }
            Reply::RulesRejected(file, error) => {
                self.rules = Some(file);
                self.error.clone_from(&error);
                self.logs.push(error);
            }
            Reply::Updated(action, result, status) => {
                self.update_settings(status);
                match result {
                    Ok(text) => {
                        self.logs.push(text);
                        match action {
                            Action::Shims => {
                                self.rules_changed = false;
                                self.show_inline(action, Duration::from_secs(2));
                            }
                            Action::Toggle(i) if i == 0 || !self.settings[1] => {
                                self.show_inline(action, Duration::from_secs(5));
                            }
                            _ => {}
                        }
                    }
                    Err(error) => {
                        if action == Action::Shims {
                            self.rules_changed = true;
                        }
                        if self.modal == Some(Modal::Manage(super::Dialog::More)) {
                            self.logs.push(error.clone());
                            self.error = error;
                        } else if self.page == Page::Settings && self.modal.is_none() {
                            self.logs.push(error.clone());
                            self.show_settings_report("设置更新未完成", vec![error]);
                        } else {
                            self.feedback(error, true);
                        }
                    }
                }
            }
            Reply::Diagnosis(result) if self.modal == Some(Modal::SettingsReport) => {
                let (title, lines) = match result {
                    Ok(result) => (
                        if result.passed {
                            "诊断通过"
                        } else {
                            "诊断未通过"
                        },
                        result.lines,
                    ),
                    Err(error) => ("无法启动诊断", vec![error]),
                };
                self.settings_report_title = title.into();
                self.settings_report = lines;
            }
            Reply::Diagnosis(_) => {}
        }
    }

    fn update_settings(&mut self, status: Result<service::Status, String>) {
        self.settings = status.as_ref().map_or([false; 2], |state| {
            [state.profile.enabled, state.background.enabled]
        });
        self.settings_status = Some(status);
    }
}
