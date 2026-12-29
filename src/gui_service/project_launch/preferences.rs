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

    fn update(file: &Path, change: impl FnOnce(&mut Self)) -> Result<Self> {
        let _lock = project_lock::acquire_named(
            "Local\\cart-project-apps",
            choose(
                "Timed out saving project shortcuts.",
                "保存项目快捷方式超时。",
            ),
        )?;
        let mut preferences = Self::read(file)?;
        change(&mut preferences);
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
        let entry = &self.0.get("executables")?[target.id()];
        let executable = entry["path"].as_str()?.into();
        let arguments = if target == Target::Custom {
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
                entries.remove(target.id());
            }
        })
    }

    pub fn uses_environment(&self, target: Target) -> bool {
        self.0
            .get("environment")
            .and_then(|value| value[target.id()].as_bool())
            == Some(true)
    }

    pub fn set_environment(target: Target, enabled: bool) -> Result<Self> {
        Self::update(&Self::file()?, |prefs| {
            prefs
                .section("environment")
                .insert(target.id().into(), enabled.into());
        })
    }

    pub fn last(&self, project: &Path) -> Option<Target> {
        let id = self.0.get("last")?[project_key(project)].as_str()?;
        Target::ALL.into_iter().find(|target| target.id() == id)
    }

    pub fn remember(project: &Path, target: Target) -> Result<Self> {
        Self::update(&Self::file()?, |prefs| {
            prefs
                .section("last")
                .insert(project_key(project), target.id().into());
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
        })
        .unwrap();
        Preferences::update(&file, |prefs| {
            prefs
                .section("last")
                .insert(project_key(second), "idea".into());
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
        assert!(!prefs.uses_environment(Target::Idea));
    }
}
