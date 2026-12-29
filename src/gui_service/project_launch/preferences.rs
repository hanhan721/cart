use super::{Override, Target};
use crate::{Result, choose, display_error, format_message, project_lock};
use serde_json::{Map, Value, json};
use std::fs;
use std::path::{Path, PathBuf};

#[derive(Default)]
pub struct Preferences(Map<String, Value>);

impl Preferences {
    pub fn load() -> Result<Self> {
        Self::read(&Self::file()?)
    }

    fn file() -> Result<PathBuf> {
        super::super::project::user_state_file("project-apps.json")
            .filter(|path| path.is_absolute())
            .ok_or_else(|| {
                choose(
                    "Cannot locate Cart's local settings folder.",
                    "无法定位 Cart 的本地设置目录。",
                )
                .into()
            })
    }

    fn read(file: &Path) -> Result<Self> {
        let text = match fs::read_to_string(file) {
            Ok(text) => text,
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => {
                return Ok(Self::default());
            }
            Err(error) => return Err(display_error(&error).into()),
        };
        let document = serde_json::from_str::<Map<String, Value>>(&text).map_err(|error| {
            format_message!(
                "Could not read {}: {error}",
                "无法读取 {}：{error}",
                file.display()
            )
        })?;
        for key in ["executables", "environment", "last"] {
            if document.get(key).is_some_and(|value| !value.is_object()) {
                return Err(format_message!(
                    "Invalid project shortcut settings in {} ({key}).",
                    "{} 中的项目快捷方式设置无效（{key}）。",
                    file.display()
                )
                .into());
            }
        }
        Ok(Self(document))
    }

    fn update(file: &Path, change: impl FnOnce(&mut Self) -> Result<()>) -> Result<Self> {
        let _lock = project_lock::acquire_named(
            "Local\\cart-project-apps",
            choose(
                "Timed out saving project shortcuts.",
                "保存项目快捷方式超时。",
            ),
        )?;
        let mut preferences = Self::read(file)?;
        change(&mut preferences)?;
        fs::create_dir_all(file.parent().expect("settings file has a directory"))?;
        let data = serde_json::to_vec_pretty(&preferences.0)?;
        crate::setup_shell::write_replace(file, &data)?;
        Ok(preferences)
    }

    fn section(&mut self, key: &str) -> &mut Map<String, Value> {
        self.0
            .entry(key)
            .or_insert_with(|| Value::Object(Map::new()))
            .as_object_mut()
            .expect("preferences section was validated when read")
    }

    pub fn executable(&self, target: Target) -> Option<Override> {
        let entry = &self.0.get("executables")?[target.id().as_ref()];
        let executable = entry["path"].as_str()?.into();
        let arguments = if target.is_custom() {
            serde_json::from_value(entry["arguments"].clone()).ok()?
        } else {
            Vec::new()
        };
        Some(Override {
            executable,
            arguments,
        })
    }

    pub fn set_executable(target: Target, config: Option<Override>) -> Result<Self> {
        Self::update(&Self::file()?, |prefs| {
            let entries = prefs.section("executables");
            if let Some(config) = config {
                entries.insert(
                    target.id().into(),
                    json!({"path": config.executable, "arguments": config.arguments}),
                );
            } else {
                entries.remove(target.id().as_ref());
            }
            Ok(())
        })
    }

    pub fn custom_targets(&self) -> Vec<Target> {
        let mut targets = self
            .0
            .get("executables")
            .and_then(Value::as_object)
            .into_iter()
            .flat_map(|entries| entries.keys())
            .filter_map(|key| Target::from_id(key).filter(|target| target.is_custom()))
            .collect::<Vec<_>>();
        targets.sort_unstable();
        targets
    }

    pub fn name(&self, target: Target) -> &str {
        if target.is_custom()
            && let Some(executables) = self.0.get("executables")
            && let Some(name) = executables[target.id().as_ref()]["name"].as_str()
            && !name.trim().is_empty()
        {
            name
        } else {
            target.label()
        }
    }

    pub fn available_executables(&self) -> std::collections::BTreeSet<Target> {
        Target::ALL
            .into_iter()
            .chain(self.custom_targets())
            .filter(|target| {
                self.executable(*target)
                    .is_some_and(|config| super::check_executable(&config.executable).is_ok())
            })
            .collect()
    }

    pub fn save_custom(
        target: Option<Target>,
        name: &str,
        config: Override,
    ) -> Result<(Self, Target)> {
        let mut saved_target = target;
        let prefs = Self::update(&Self::file()?, |prefs| {
            saved_target = Some(prefs.write_custom(target, name, config)?);
            Ok(())
        })?;
        Ok((prefs, saved_target.expect("updated custom app")))
    }

    fn write_custom(
        &mut self,
        target: Option<Target>,
        name: &str,
        config: Override,
    ) -> Result<Target> {
        let name = name.trim();
        if name.is_empty() {
            return Err(choose("Enter a name for the app.", "请输入应用名称。").into());
        }
        let target = if let Some(target) = target {
            if !target.is_custom() || !self.custom_targets().contains(&target) {
                return Err(
                    choose("This custom app has been removed.", "此自定义应用已移除。").into(),
                );
            }
            target
        } else {
            let existing = self
                .custom_targets()
                .last()
                .map_or(0, |target| match target {
                    Target::Custom(id) => *id,
                    _ => unreachable!(),
                });
            let last = self
                .0
                .get("last_custom_id")
                .and_then(Value::as_u64)
                .unwrap_or(0);
            let id = last.max(existing).checked_add(1).ok_or(choose(
                "Cannot assign another custom app ID.",
                "无法分配新的自定义应用 ID。",
            ))?;
            self.0.insert("last_custom_id".into(), id.into());
            Target::Custom(id)
        };
        self.section("executables").insert(
            target.id().into_owned(),
            json!({
                "name": name, "path": config.executable, "arguments": config.arguments,
            }),
        );
        Ok(target)
    }

    pub fn remove_custom(target: Target) -> Result<Self> {
        Self::update(&Self::file()?, |prefs| {
            prefs.delete_custom(target);
            Ok(())
        })
    }

    fn delete_custom(&mut self, target: Target) {
        assert!(target.is_custom());
        let id = target.id();
        self.section("executables").remove(id.as_ref());
        self.section("environment").remove(id.as_ref());
        self.section("last")
            .retain(|_, value| value.as_str() != Some(id.as_ref()));
    }

    pub fn uses_environment(&self, target: Target) -> bool {
        self.0
            .get("environment")
            .and_then(|value| value[target.id().as_ref()].as_bool())
            .unwrap_or(matches!(
                target,
                Target::Idea | Target::VsCode | Target::PyCharm | Target::GoLand
            ))
    }

    pub fn set_environment(target: Target, enabled: bool) -> Result<Self> {
        Self::update(&Self::file()?, |prefs| {
            prefs
                .section("environment")
                .insert(target.id().into(), enabled.into());
            Ok(())
        })
    }

    pub fn last(&self, project: &Path) -> Option<Target> {
        let id = self.0.get("last")?[project_key(project)].as_str()?;
        Target::from_id(id)
    }

    pub fn remember(project: &Path, target: Target) -> Result<Self> {
        Self::update(&Self::file()?, |prefs| {
            if target.is_custom() && !prefs.custom_targets().contains(&target) {
                return Ok(());
            }
            prefs
                .section("last")
                .insert(project_key(project), target.id().into());
            Ok(())
        })
    }
}

fn project_key(project: &Path) -> String {
    project
        .to_string_lossy()
        .replace('/', "\\")
        .trim_end_matches('\\')
        .to_lowercase()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn project_app_settings_persist_each_projects_choice_and_keep_other_preferences() {
        let file =
            std::env::temp_dir().join(format!("cart-app-settings-{}.json", std::process::id()));
        let project = Path::new(r"D:\One Project");
        let second = Path::new(r"D:\Second Project");
        let _ = fs::remove_file(&file);
        Preferences::update(&file, |prefs| {
            prefs
                .section("last")
                .insert(project_key(project), "vscode".into());
            prefs
                .section("environment")
                .insert("vscode".into(), true.into());
            Ok(())
        })
        .unwrap();
        Preferences::update(&file, |prefs| {
            prefs
                .section("last")
                .insert(project_key(second), "idea".into());
            Ok(())
        })
        .unwrap();
        let prefs = Preferences::read(&file).unwrap();
        fs::remove_file(file).unwrap();
        assert_eq!(
            prefs.last(Path::new("d:/ONE PROJECT/")),
            Some(Target::VsCode)
        );
        assert_eq!(prefs.last(second), Some(Target::Idea));
        assert!(prefs.uses_environment(Target::VsCode));
        assert!(prefs.uses_environment(Target::Idea));
        assert!(!prefs.uses_environment(Target::Custom(1)));
    }

    #[test]
    fn project_app_named_settings_preserve_identity_through_rename_and_removal() {
        let workspace = Path::new(r"D:\Workspace");
        let second = Path::new(r"D:\Second Workspace");
        let install = |path: &str, arguments: &[&str]| Override {
            executable: path.into(),
            arguments: arguments.iter().map(|arg| (*arg).into()).collect(),
        };
        let mut prefs = Preferences::default();
        prefs.section("executables").insert(
            "custom".into(),
            json!({
                "path": r"D:\Apps\legacy.exe", "arguments": ["{project}"],
            }),
        );
        prefs
            .section("last")
            .insert(project_key(workspace), "custom".into());
        prefs
            .section("environment")
            .insert("vscode".into(), false.into());
        let legacy = prefs.last(workspace).unwrap();
        assert_eq!(prefs.executable(legacy).unwrap().arguments, ["{project}"]);
        assert!(!prefs.uses_environment(Target::VsCode));

        let first_app = prefs
            .write_custom(
                None,
                "Editor",
                install(r"D:\Apps\editor.exe", &["{project}"]),
            )
            .unwrap();
        let second_app = prefs
            .write_custom(None, "Viewer", install(r"D:\Apps\viewer.exe", &["{name}"]))
            .unwrap();
        prefs
            .section("last")
            .insert(project_key(second), second_app.id().into());
        prefs
            .section("environment")
            .insert(second_app.id().into(), true.into());
        assert_eq!(prefs.custom_targets(), [legacy, first_app, second_app]);
        assert_eq!(
            prefs
                .write_custom(
                    Some(second_app),
                    "Files",
                    install(r"D:\Apps\files.exe", &["--open", "{project}"])
                )
                .unwrap(),
            second_app
        );
        assert_eq!(prefs.last(second), Some(second_app));
        assert_eq!(prefs.name(second_app), "Files");
        assert_eq!(
            prefs.executable(second_app).unwrap().arguments,
            ["--open", "{project}"]
        );
        assert!(prefs.uses_environment(second_app));
        assert!(!prefs.uses_environment(first_app));

        prefs.delete_custom(second_app);
        assert_eq!(prefs.last(second), None);
        assert_eq!(prefs.last(workspace), Some(legacy));
        assert_eq!(prefs.custom_targets(), [legacy, first_app]);
        let replacement = prefs
            .write_custom(None, "New", install(r"D:\Apps\new.exe", &[]))
            .unwrap();
        assert_ne!(replacement, second_app);
        assert!(!prefs.uses_environment(replacement));
    }
}
