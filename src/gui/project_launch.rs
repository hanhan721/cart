use super::{Action, App, Modal, WorkResult};
use cart::format_message;
use cart::gui_service::project_launch::{
    self as service, Detected, Mode, Override, Preferences, Target,
};
use std::collections::BTreeMap;
use std::path::PathBuf;

pub(super) enum Reply {
    Detected(BTreeMap<Target, Detected>, Result<Preferences, String>),
    Saved(Result<Preferences, String>, bool),
    Opened(
        PathBuf,
        Target,
        Result<(Mode, Result<Preferences, String>), String>,
    ),
    Terminal(PathBuf, Result<(), String>),
}

pub struct Shortcuts {
    detected: Option<BTreeMap<Target, Detected>>,
    preferences: Preferences,
    pub selected: Target,
    pub working: bool,
    pub terminal_working: bool,
    pub executable: String,
    pub arguments: String,
}

impl Default for Shortcuts {
    fn default() -> Self {
        Self {
            detected: None,
            preferences: Preferences::default(),
            selected: Target::Explorer,
            working: false,
            terminal_working: false,
            executable: String::new(),
            arguments: String::new(),
        }
    }
}

impl Shortcuts {
    fn detected(&self, target: Target) -> Option<&Detected> {
        self.detected.as_ref()?.get(&target)
    }

    pub fn scanning(&self) -> bool {
        self.detected.is_none() && self.working
    }

    pub fn manual(&self, target: Target) -> bool {
        self.preferences.executable(target).is_some()
    }

    pub fn mode(&self, target: Target) -> Option<Mode> {
        service::mode(target, self.manual(target), self.detected(target))
    }

    pub fn environment(&self) -> bool {
        self.preferences.uses_environment(self.selected)
    }

    pub fn detected_path(&self) -> Option<String> {
        if let Some(Detected::Executable(path)) = self.detected(self.selected) {
            return Some(path.display().to_string());
        }
        None
    }
}

impl App {
    fn shortcut_job(&mut self, job: impl FnOnce() -> Reply + Send + 'static) {
        self.shortcuts.working = true;
        self.error.clear();
        let sender = self.sender.clone();
        std::thread::spawn(move || {
            let _ = sender.send(WorkResult::Shortcut(job()));
        });
    }

    fn select_preferred_shortcut(&mut self) {
        self.shortcuts.selected = self
            .projects
            .directory
            .as_ref()
            .ok()
            .and_then(|project| self.shortcuts.preferences.last(project))
            .unwrap_or_else(|| {
                Target::ALL
                    .into_iter()
                    .find(|target| self.shortcuts.mode(*target).is_some())
                    .unwrap_or(Target::Explorer)
            });
    }

    pub(super) fn show_shortcuts(&mut self) {
        if self.projects.directory.is_err() || self.shortcuts.working {
            return;
        }
        self.open(Modal::Shortcuts);
        self.select_preferred_shortcut();
        self.focus = Some(Action::LaunchTarget(self.shortcuts.selected));
        if self.shortcuts.detected.is_none() {
            self.redetect_shortcuts();
        }
    }

    pub(super) fn redetect_shortcuts(&mut self) {
        if self.modal != Some(Modal::Shortcuts) || self.shortcuts.working {
            return;
        }
        self.shortcut_job(|| {
            Reply::Detected(
                service::detect(),
                Preferences::load().map_err(|error| error.to_string()),
            )
        });
    }

    pub(super) fn select_shortcut(&mut self, target: Target) {
        if self.modal == Some(Modal::Shortcuts) && !self.shortcuts.working {
            self.shortcuts.selected = target;
            self.error.clear();
        }
    }

    pub(super) fn edit_shortcut(&mut self) {
        if self.modal != Some(Modal::Shortcuts) || self.shortcuts.working {
            return;
        }
        let manual = self
            .shortcuts
            .preferences
            .executable(self.shortcuts.selected);
        self.shortcuts.executable = manual
            .as_ref()
            .map_or_else(String::new, |entry| entry.executable.display().to_string());
        self.shortcuts.arguments = manual
            .as_ref()
            .filter(|entry| !entry.arguments.is_empty())
            .and_then(|entry| serde_json::to_string_pretty(&entry.arguments).ok())
            .unwrap_or_default()
            .replace('\n', "\r\n");
        self.open(Modal::ShortcutSettings);
        self.focus = Some(Action::LaunchExe);
        self.active_edit = self.focus;
    }

    pub(super) fn save_shortcut(&mut self, reset: bool) {
        if self.modal != Some(Modal::ShortcutSettings) || self.shortcuts.working {
            return;
        }
        let target = self.shortcuts.selected;
        let executable = self.shortcuts.executable.clone();
        let arguments = self.shortcuts.arguments.clone();
        self.shortcut_job(move || {
            let result = (|| {
                let config = if reset {
                    None
                } else {
                    Some(Override::parse(target, &executable, &arguments)?)
                };
                Preferences::set_executable(target, config)
            })()
            .map_err(|error| error.to_string());
            Reply::Saved(result, true)
        });
    }

    pub(super) fn toggle_shortcut_environment(&mut self) {
        let target = self.shortcuts.selected;
        if self.modal != Some(Modal::Shortcuts)
            || self.shortcuts.working
            || !self
                .shortcuts
                .mode(target)
                .is_some_and(Mode::accepts_environment)
        {
            return;
        }
        let enable = !self.shortcuts.environment();
        self.shortcut_job(move || {
            Reply::Saved(
                Preferences::set_environment(target, enable).map_err(|error| error.to_string()),
                false,
            )
        });
    }

    pub(super) fn open_shortcut(&mut self) {
        let target = self.shortcuts.selected;
        if self.modal != Some(Modal::Shortcuts)
            || self.shortcuts.working
            || self.shortcuts.mode(target).is_none()
        {
            return;
        }
        let Ok(project) = self.projects.directory.clone() else {
            return;
        };
        let manual = self.shortcuts.preferences.executable(target);
        let detected = self.shortcuts.detected(target).cloned();
        let environment = self.shortcuts.environment();
        self.shortcut_job(move || {
            let result = service::open(
                target,
                &project,
                manual.as_ref(),
                detected.as_ref(),
                environment,
            )
            .map(|mode| {
                let saved =
                    Preferences::remember(&project, target).map_err(|error| error.to_string());
                (mode, saved)
            })
            .map_err(|error| error.to_string());
            Reply::Opened(project, target, result)
        });
    }

    pub(super) fn open_project_terminal(&mut self) {
        if self.modal.is_some() || self.shortcuts.terminal_working {
            return;
        }
        let Ok(project) = self.projects.directory.clone() else {
            return;
        };
        self.shortcuts.terminal_working = true;
        self.clear_project_notice();
        let sender = self.sender.clone();
        std::thread::spawn(move || {
            let result = cart::project_terminal::open(&project).map_err(|error| error.to_string());
            let _ = sender.send(WorkResult::Shortcut(Reply::Terminal(project, result)));
        });
    }

    fn shortcut_notice(&mut self, project: PathBuf, message: String, failed: bool) {
        if self.projects.directory.as_ref() == Ok(&project) {
            self.project_note(message, failed);
        } else {
            self.logs.push(message);
        }
    }

    pub(super) fn receive_shortcut(&mut self, reply: Reply) {
        match reply {
            Reply::Detected(detected, preferences) => {
                self.shortcuts.working = false;
                let initial = self.shortcuts.detected.replace(detected).is_none();
                match preferences {
                    Ok(preferences) => self.shortcuts.preferences = preferences,
                    Err(error) => self.shortcut_error(error),
                }
                if initial && self.modal == Some(Modal::Shortcuts) {
                    self.select_preferred_shortcut();
                    self.focus = Some(Action::LaunchTarget(self.shortcuts.selected));
                }
            }
            Reply::Saved(result, executable) => {
                self.shortcuts.working = false;
                match result {
                    Ok(preferences) => {
                        self.shortcuts.preferences = preferences;
                        if executable && self.modal == Some(Modal::ShortcutSettings) {
                            self.back_to_shortcuts();
                        }
                    }
                    Err(error) => self.shortcut_error(error),
                }
            }
            Reply::Opened(project, target, result) => {
                self.shortcuts.working = false;
                match result {
                    Ok((mode, saved)) => {
                        if self.modal == Some(Modal::Shortcuts) {
                            self.dismiss();
                        }
                        let app = target.label();
                        let message = if mode == Mode::AppOnly {
                            format_message!(
                                "Opening {app}. Choose the project folder in the app.",
                                "正在打开 {app}。请在应用中选择项目目录。"
                            )
                        } else {
                            format_message!("Opening {app}…", "正在打开 {app}…")
                        };
                        match saved {
                            Ok(preferences) => {
                                self.shortcuts.preferences = preferences;
                                self.shortcut_notice(project, message, false);
                            }
                            Err(error) => self.shortcut_notice(
                                project,
                                format_message!(
                                    "{message} Could not remember this shortcut: {error}",
                                    "{message} 无法记录此快捷方式：{error}"
                                ),
                                true,
                            ),
                        }
                    }
                    Err(error) if self.modal == Some(Modal::Shortcuts) => {
                        self.shortcut_error(error)
                    }
                    Err(error) => self.shortcut_notice(project, error, true),
                }
            }
            Reply::Terminal(project, result) => {
                self.shortcuts.terminal_working = false;
                if let Err(error) = result {
                    self.shortcut_notice(project, error, true);
                }
            }
        }
    }

    fn shortcut_error(&mut self, error: String) {
        self.logs.push(error.clone());
        if matches!(self.modal, Some(Modal::Shortcuts | Modal::ShortcutSettings)) {
            self.error = error;
        }
    }

    pub(super) fn back_to_shortcuts(&mut self) {
        self.open(Modal::Shortcuts);
        self.focus = Some(Action::LaunchTarget(self.shortcuts.selected));
    }
}
