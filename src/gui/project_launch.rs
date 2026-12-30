use super::{Action, App, Modal, WorkResult};
use cart::format_message;
use cart::gui_service::project_launch::{
    self as service, Detected, Mode, Override, Preferences, Target,
};
use std::collections::{BTreeMap, BTreeSet};
use std::path::{Path, PathBuf};

#[path = "project_launch_icons.rs"]
mod icons;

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
    Saved(Result<(ShortcutPreferences, Option<Target>), String>),
    Opened(
        PathBuf,
        String,
        Result<(Mode, Result<ShortcutPreferences, String>), String>,
    ),
    Icons(icons::Icons),
}

pub struct Shortcuts {
    detected: Option<BTreeMap<Target, Detected>>,
    preferences: ShortcutPreferences,
    pub selected: Target,
    pub working: bool,
    pub icons: icons::Icons,
    pub removing: Option<Target>,
    pub restoring: bool,
    pub direct_path: bool,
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
            icons: icons::Icons::new(),
            removing: None,
            restoring: false,
            direct_path: false,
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
        self.preferences.settings.last(project).filter(|target| {
            !self.preferences.settings.hidden(*target) && self.mode(*target).is_some()
        })
    }

    pub fn targets(&self, hidden: bool) -> Vec<Target> {
        Target::ALL
            .into_iter()
            .chain(self.preferences.settings.custom_targets())
            .filter(|&t| self.preferences.settings.hidden(t) == hidden && self.mode(t).is_some())
            .collect()
    }
    pub fn executable_path(&self) -> Option<&Path> {
        let manual = self.executable.trim().trim_matches('"');
        if !manual.is_empty() {
            return Some(Path::new(manual));
        }
        if let Some(
            Detected::Executable(path)
            | Detected::AppOnly(path)
            | Detected::Claude { launcher: path, .. },
        ) = self.edit_target.and_then(|target| self.detected(target))
        {
            return Some(path);
        }
        None
    }
}

impl App {
    fn shortcut_job(&mut self, job: impl FnOnce() -> Reply + Send + 'static) {
        self.shortcuts.working = true;
        self.error.clear();
        let sender = self.sender.clone();
        let previous = self.shortcuts.detected.clone();
        std::thread::spawn(move || {
            let reply = job();
            let sources = match &reply {
                Reply::Detected(detected, Ok(prefs)) => Some((detected, prefs)),
                Reply::Saved(Ok((prefs, _))) => previous.as_ref().map(|detected| (detected, prefs)),
                _ => None,
            };
            if let Some((detected, prefs)) = sources {
                let _ = sender.send(WorkResult::Shortcut(Reply::Icons(icons::load(
                    detected, prefs,
                ))));
            }
            let _ = sender.send(WorkResult::Shortcut(reply));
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

    fn focus_shortcut(&mut self, selected: Option<Target>) {
        self.shortcuts.removing = None;
        self.shortcuts.restoring = false;
        let targets = self.shortcuts.targets(false);
        if targets.is_empty() {
            self.focus = Some(Action::LaunchAdd);
            self.overlay_scroll = 0;
            return;
        }
        let index = targets
            .iter()
            .position(|&t| Some(t) == selected)
            .unwrap_or(0);
        self.shortcuts.selected = targets[index];
        self.overlay_scroll = self
            .overlay_scroll
            .min(index)
            .max((index + 1).saturating_sub(5));
        self.focus = Some(Action::LaunchTarget(self.shortcuts.selected));
    }

    pub(super) fn show_shortcuts(&mut self) {
        if self.projects.directory.is_err() || self.modal.is_some() {
            return;
        }
        self.open(Modal::Shortcuts);
        self.focus_shortcut(self.last_shortcut());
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
        if self.modal != Some(Modal::Shortcuts) || self.shortcuts.working {
            return;
        }
        if self.shortcuts.restoring {
            self.change_shortcut_visibility(target, false);
        } else {
            self.launch_shortcut(target);
        }
    }

    pub(super) fn change_shortcut_visibility(&mut self, target: Target, remove: bool) {
        if self.modal != Some(Modal::Shortcuts) || self.shortcuts.working {
            return;
        }
        if !remove && target.is_custom() {
            return;
        }
        self.shortcuts.removing = None;
        self.shortcut_job(move || {
            let result = if target.is_custom() {
                Preferences::remove_custom(target)
            } else {
                Preferences::set_hidden(target, remove)
            };
            Reply::Saved(
                result
                    .map(|prefs| (prefs.into(), (!remove).then_some(target)))
                    .map_err(|e| e.to_string()),
            )
        });
    }
    pub(super) fn edit_shortcut(&mut self, target: Option<Target>, direct_path: bool) {
        if self.modal != Some(Modal::Shortcuts) || self.shortcuts.working {
            return;
        }
        self.shortcuts.removing = None;
        if let Some(target) = target {
            self.shortcuts.selected = target;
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
        if direct_path {
            self.show_folders();
            return;
        }
        self.open(Modal::ShortcutSettings);
        self.focus = Some(Action::LaunchName);
        self.active_edit = self.focus;
    }

    pub(super) fn save_shortcut(&mut self, reset: bool) {
        if self.shortcuts.working
            || reset && self.shortcuts.edit_target.is_none_or(Target::is_custom)
        {
            return;
        }
        if self.projects.picking_executable && self.shortcuts.direct_path {
            self.back_to_shortcuts();
        } else if self.modal != Some(Modal::ShortcutSettings) {
            return;
        }
        let target = self.shortcuts.edit_target;
        let name = self.shortcuts.edit_name.clone();
        let executable = self.shortcuts.executable.clone();
        let arguments = self.shortcuts.arguments.clone();
        self.shortcut_job(move || {
            let result = (|| {
                let (prefs, selected) = if let Some(preset) = target.filter(|t| !t.is_custom()) {
                    let config = if reset {
                        None
                    } else {
                        Some(Override::parse(&executable, "")?)
                    };
                    (Preferences::set_executable(preset, config)?, Some(preset))
                } else {
                    let config = Override::parse(&executable, &arguments)?;
                    let (prefs, target) = Preferences::save_custom(target, &name, config)?;
                    (prefs, Some(target))
                };
                Ok::<_, Box<dyn std::error::Error>>((prefs.into(), selected))
            })()
            .map_err(|error| error.to_string());
            Reply::Saved(result)
        });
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
        self.clear_project_notice();
        self.shortcut_job(move || {
            let result = service::open(target, &project, manual.as_ref(), detected.as_ref())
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
                if self.modal == Some(Modal::Shortcuts) {
                    let selected = if initial {
                        self.last_shortcut()
                    } else {
                        Some(self.shortcuts.selected)
                    };
                    self.focus_shortcut(selected);
                }
            }
            Reply::Saved(result) => {
                self.shortcuts.working = false;
                match result {
                    Ok((preferences, selected)) => {
                        self.shortcuts.preferences = preferences;
                        if matches!(self.modal, Some(Modal::ShortcutSettings | Modal::Shortcuts)) {
                            if self.modal == Some(Modal::ShortcutSettings) {
                                self.open(Modal::Shortcuts);
                            }
                            self.focus_shortcut(selected);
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
            Reply::Icons(icons) => self.shortcuts.icons = icons,
        }
    }

    fn shortcut_error(&mut self, error: String) {
        self.logs.push(error.clone());
        if matches!(self.modal, Some(Modal::Shortcuts | Modal::ShortcutSettings)) {
            self.error = error;
        }
    }

    pub(super) fn back_to_shortcuts(&mut self) {
        if self.modal != Some(Modal::Shortcuts) {
            self.open(Modal::Shortcuts);
        }
        self.focus_shortcut(Some(self.shortcuts.selected));
    }
}
#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn project_app_menu_omits_undetected_apps() {
        let shortcuts = Shortcuts {
            detected: Some(BTreeMap::from([
                (Target::GoLand, Detected::Executable("goland64.exe".into())),
                (Target::Codex, Detected::Protocol("codex")),
            ])),
            ..Shortcuts::default()
        };
        let managed = [Target::GoLand, Target::Codex, Target::Explorer];
        assert!(shortcuts.targets(true).is_empty());
        assert_eq!(shortcuts.targets(false), managed);
    }
}
