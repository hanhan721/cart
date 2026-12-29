use super::{Action, App, Modal, WorkResult};
use cart::format_message;
use cart::gui_service::project_launch::{
    self as service, Detected, Mode, Override, Preferences, Target,
};
use std::collections::{BTreeMap, BTreeSet};
use std::path::{Path, PathBuf};

pub const SHORTCUT_ROWS: usize = 5;

#[derive(Default)]
pub(super) struct ShortcutPreferences {
    settings: Preferences,
    available: BTreeSet<Target>,
}

impl From<Preferences> for ShortcutPreferences {
    fn from(settings: Preferences) -> Self {
        let available = settings.available_executables();
        Self {
            settings,
            available,
        }
    }
}

pub(super) enum Reply {
    Detected(
        BTreeMap<Target, Detected>,
        Result<ShortcutPreferences, String>,
    ),
    Saved(Result<(ShortcutPreferences, Option<Target>), String>, bool),
    Opened(
        PathBuf,
        String,
        Result<(Mode, Result<ShortcutPreferences, String>), String>,
    ),
    Terminal(PathBuf, Result<(), String>),
}

pub struct Shortcuts {
    detected: Option<BTreeMap<Target, Detected>>,
    preferences: ShortcutPreferences,
    pub selected: Target,
    pub working: bool,
    pub terminal_working: bool,
    pub edit_target: Option<Target>,
    pub edit_name: String,
    pub executable: String,
    pub arguments: String,
}

impl Default for Shortcuts {
    fn default() -> Self {
        Self {
            detected: None,
            preferences: ShortcutPreferences::default(),
            selected: Target::Explorer,
            working: false,
            terminal_working: false,
            edit_target: None,
            edit_name: String::new(),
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
        self.preferences.settings.executable(target).is_some()
    }

    pub fn mode(&self, target: Target) -> Option<Mode> {
        let manual = self.manual(target);
        if manual && !self.preferences.available.contains(&target) {
            return None;
        }
        service::mode(target, manual, self.detected(target))
    }

    pub fn name(&self, target: Target) -> &str {
        self.preferences.settings.name(target)
    }

    pub fn last(&self, project: &Path) -> Option<Target> {
        self.preferences
            .settings
            .last(project)
            .filter(|target| self.mode(*target).is_some())
    }

    pub fn targets(&self, setup: bool) -> Vec<Target> {
        Target::ALL
            .into_iter()
            .chain(self.preferences.settings.custom_targets())
            .filter(|target| setup || self.mode(*target).is_some())
            .collect()
    }

    pub fn editing_custom(&self) -> bool {
        self.edit_target.is_none_or(Target::is_custom)
    }

    pub fn environment(&self) -> bool {
        self.preferences.settings.uses_environment(self.selected)
    }

    pub fn detected_path(&self) -> Option<String> {
        if let Some(Detected::Executable(path) | Detected::AppOnly(path)) =
            self.edit_target.and_then(|target| self.detected(target))
        {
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

    pub(super) fn initialize_shortcuts(&mut self) {
        if self.shortcuts.detected.is_none() {
            self.redetect_shortcuts();
        }
    }

    pub fn last_shortcut(&self) -> Option<Target> {
        self.shortcuts.last(self.projects.directory.as_ref().ok()?)
    }

    fn focus_shortcut(&mut self, selected: Target) {
        let targets = self
            .shortcuts
            .targets(self.modal == Some(Modal::ShortcutSetup));
        let index = targets
            .iter()
            .position(|target| *target == selected)
            .unwrap_or(0);
        self.shortcuts.selected = targets[index];
        self.overlay_scroll = self
            .overlay_scroll
            .min(index / 2)
            .max((index / 2 + 1).saturating_sub(SHORTCUT_ROWS));
        self.focus = Some(Action::LaunchTarget(self.shortcuts.selected));
    }

    pub(super) fn show_shortcuts(&mut self) {
        if self.projects.directory.is_err() || self.modal.is_some() {
            return;
        }
        self.open(Modal::Shortcuts);
        self.focus_shortcut(self.last_shortcut().unwrap_or(Target::Explorer));
        self.initialize_shortcuts();
    }

    pub(super) fn redetect_shortcuts(&mut self) {
        if self.shortcuts.working {
            return;
        }
        self.shortcut_job(|| {
            Reply::Detected(
                service::detect(),
                Preferences::load()
                    .map(ShortcutPreferences::from)
                    .map_err(|error| error.to_string()),
            )
        });
    }

    pub(super) fn select_shortcut(&mut self, target: Target) {
        if matches!(self.modal, Some(Modal::Shortcuts | Modal::ShortcutSetup))
            && !self.shortcuts.working
        {
            self.shortcuts.selected = target;
            self.error.clear();
        }
    }

    pub(super) fn show_shortcut_setup(&mut self) {
        if self.modal == Some(Modal::Shortcuts) && !self.shortcuts.working {
            self.back_to_shortcut_setup();
        }
    }

    pub(super) fn edit_shortcut(&mut self, target: Option<Target>) {
        if self.modal != Some(Modal::ShortcutSetup) || self.shortcuts.working {
            return;
        }
        self.shortcuts.edit_target = target;
        self.shortcuts.edit_name = target
            .filter(|target| target.is_custom())
            .map_or_else(String::new, |target| self.shortcuts.name(target).to_owned());
        let manual =
            target.and_then(|target| self.shortcuts.preferences.settings.executable(target));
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
        self.focus = Some(if self.shortcuts.editing_custom() {
            Action::LaunchName
        } else {
            Action::LaunchExe
        });
        self.active_edit = self.focus;
    }

    pub(super) fn save_shortcut(&mut self, reset: bool) {
        if self.modal != Some(Modal::ShortcutSettings)
            || self.shortcuts.working
            || reset && self.shortcuts.edit_target.is_none()
        {
            return;
        }
        let target = self.shortcuts.edit_target;
        let name = self.shortcuts.edit_name.clone();
        let executable = self.shortcuts.executable.clone();
        let arguments = self.shortcuts.arguments.clone();
        self.shortcut_job(move || {
            let result = (|| {
                let config = if reset {
                    None
                } else {
                    Some(Override::parse(
                        &executable,
                        if target.is_none_or(Target::is_custom) {
                            &arguments
                        } else {
                            ""
                        },
                    )?)
                };
                let (prefs, selected) = match (target, config) {
                    (Some(target @ Target::Custom(_)), None) => {
                        (Preferences::remove_custom(target)?, None)
                    }
                    (Some(target), None) => {
                        (Preferences::set_executable(target, None)?, Some(target))
                    }
                    (Some(target), Some(config)) if !target.is_custom() => (
                        Preferences::set_executable(target, Some(config))?,
                        Some(target),
                    ),
                    (target, Some(config)) => {
                        let (prefs, target) = Preferences::save_custom(target, &name, config)?;
                        (prefs, Some(target))
                    }
                    (None, None) => unreachable!("new custom apps cannot be reset"),
                };
                Ok::<_, Box<dyn std::error::Error>>((prefs.into(), selected))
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
                Preferences::set_environment(target, enable)
                    .map(|prefs| (prefs.into(), Some(target)))
                    .map_err(|error| error.to_string()),
                false,
            )
        });
    }

    pub(super) fn open_shortcut(&mut self) {
        if self.modal == Some(Modal::Shortcuts) {
            self.launch_shortcut(self.shortcuts.selected);
        }
    }

    pub(super) fn open_last_shortcut(&mut self) {
        if self.modal.is_some() || self.shortcuts.working {
            return;
        }
        if let Some(target) = self.last_shortcut() {
            self.launch_shortcut(target);
        } else {
            self.show_shortcuts();
        }
    }

    fn launch_shortcut(&mut self, target: Target) {
        if self.shortcuts.working || self.shortcuts.mode(target).is_none() {
            return;
        }
        let Ok(project) = self.projects.directory.clone() else {
            return;
        };
        let name = self.shortcuts.name(target).to_owned();
        let manual = self.shortcuts.preferences.settings.executable(target);
        let detected = self.shortcuts.detected(target).cloned();
        let environment = self.shortcuts.preferences.settings.uses_environment(target);
        self.clear_project_notice();
        self.shortcut_job(move || {
            let result = service::open(
                target,
                &project,
                manual.as_ref(),
                detected.as_ref(),
                environment,
            )
            .map(|mode| {
                let saved = Preferences::remember(&project, target)
                    .map(ShortcutPreferences::from)
                    .map_err(|error| error.to_string());
                (mode, saved)
            })
            .map_err(|error| error.to_string());
            Reply::Opened(project, name, result)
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
                if matches!(self.modal, Some(Modal::Shortcuts | Modal::ShortcutSetup)) {
                    let selected = if initial && self.modal == Some(Modal::Shortcuts) {
                        self.last_shortcut().unwrap_or(Target::Explorer)
                    } else {
                        self.shortcuts.selected
                    };
                    self.focus_shortcut(selected);
                }
            }
            Reply::Saved(result, executable) => {
                self.shortcuts.working = false;
                match result {
                    Ok((preferences, selected)) => {
                        self.shortcuts.preferences = preferences;
                        if executable && self.modal == Some(Modal::ShortcutSettings) {
                            self.shortcuts.selected = selected.unwrap_or(Target::Explorer);
                            self.back_to_shortcut_setup();
                        }
                    }
                    Err(error) => self.shortcut_error(error),
                }
            }
            Reply::Opened(project, app, result) => {
                self.shortcuts.working = false;
                match result {
                    Ok((mode, saved)) => {
                        if self.modal == Some(Modal::Shortcuts) {
                            self.dismiss();
                        }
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
        if matches!(
            self.modal,
            Some(Modal::Shortcuts | Modal::ShortcutSetup | Modal::ShortcutSettings)
        ) {
            self.error = error;
        }
    }

    pub(super) fn back_to_shortcuts(&mut self) {
        self.open(Modal::Shortcuts);
        self.focus_shortcut(self.shortcuts.selected);
    }

    pub(super) fn back_to_shortcut_setup(&mut self) {
        self.open(Modal::ShortcutSetup);
        self.focus_shortcut(self.shortcuts.selected);
    }
}
