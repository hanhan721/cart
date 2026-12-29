//! Structured local operations shared by the native GUI and Cart's core.
use crate::{Result, choose, daemon, display_error, tools, user_env};
use serde_json::Value;
use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

pub use crate::user_env::EnvironmentPreview;
pub fn environment_preview(
    tool: &str,
    selected: &LocalInstallation,
) -> std::result::Result<EnvironmentPreview, String> {
    user_env::preview(
        tool,
        &tools::Installation {
            home: selected.home.clone(),
            exe: selected.exe.clone(),
            home_env: selected.home_env.clone(),
            version_args: vec![],
        },
    )
    .map_err(|e| display_error(&*e))
}
pub mod custom;
pub mod project;
pub mod project_launch;
pub mod settings;

pub use crate::downloads::gui_catalog::{
    OfficialPackage, RefreshReport, ReleaseCatalog, cached_official_releases,
    official_install_path, refresh_official_releases,
};
pub use crate::uninstall::UninstallPreview;
pub mod install {
    pub use crate::downloads::gui_task::{
        Completion, Event, InstallRequest, InstallTask, Item, Outcome, Stage,
    };
}

pub fn install_root() -> std::result::Result<PathBuf, String> {
    crate::install_root().map_err(|error| display_error(&*error))
}

pub fn version_parts(version: &str) -> Option<Vec<u32>> {
    tools::version_parts(version)
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct LocalInstallation {
    pub home: PathBuf,
    pub exe: PathBuf,
    pub home_env: Vec<String>,
    pub executable_exists: bool,
}

impl LocalInstallation {
    fn new(home: PathBuf, exe: PathBuf, home_env: Vec<String>) -> Self {
        Self {
            home,
            home_env,
            executable_exists: exe.is_file(),
            exe,
        }
    }
}

pub type LocalInventory = BTreeMap<String, BTreeMap<String, LocalInstallation>>;

#[derive(Clone, Debug)]
pub struct GlobalSelection {
    pub bin: String,
    pub version: Option<String>,
    pub available: bool,
}

impl GlobalSelection {
    pub fn uses(&self, installed: &LocalInstallation) -> bool {
        self.available && installed.executable_exists && matches_bin(installed, &self.bin)
    }
}

fn matches_bin(install: &LocalInstallation, bin: &str) -> bool {
    install
        .exe
        .parent()
        .and_then(Path::to_str)
        .is_some_and(|parent| user_env::same_path(parent, bin))
}

pub struct LocalSnapshot {
    pub custom: custom::Catalog,
    pub inventory: std::result::Result<LocalInventory, String>,
    pub globals: std::result::Result<BTreeMap<String, GlobalSelection>, String>,
}

/// Use the existing daemon if available. CLI discovery provides the same data
/// in-process when acceleration is off, the pipe is absent, or a reply fails.
pub fn local_snapshot(
    root: std::result::Result<&Path, &str>,
    prefer_daemon: bool,
    force: bool,
) -> LocalSnapshot {
    let inventory = root.map_err(str::to_owned).and_then(|root| {
        read_inventory(root, prefer_daemon, force).map_err(|error| display_error(&*error))
    });
    let globals = user_env::list_selections()
        .map(|selections| resolve_globals(inventory.as_ref().ok(), selections))
        .map_err(|error| display_error(&*error));
    LocalSnapshot {
        inventory,
        globals,
        custom: root.map(custom::catalog).unwrap_or_default(),
    }
}

fn read_inventory(root: &Path, prefer_daemon: bool, force: bool) -> Result<LocalInventory> {
    if prefer_daemon
        && let Ok(Some(reply)) = daemon::inventory(root, force)
        && let Some(inventory) = daemon_inventory(&reply)
    {
        return Ok(inventory);
    }
    Ok(tools::discover(root)?
        .into_iter()
        .map(|(tool, entries)| {
            let versions = entries
                .into_iter()
                .map(|(version, installed)| {
                    (
                        version,
                        LocalInstallation::new(installed.home, installed.exe, installed.home_env),
                    )
                })
                .collect();
            (tool, versions)
        })
        .collect())
}

fn daemon_inventory(reply: &Value) -> Option<LocalInventory> {
    reply
        .as_object()?
        .iter()
        .map(|(tool, entries)| {
            let tool = tools::tool_name(tool)?;
            let versions = entries
                .as_object()?
                .iter()
                .map(|(version, data)| {
                    tools::version_parts(version)?;
                    let home = PathBuf::from(data["home"].as_str()?);
                    let exe = PathBuf::from(data["exe"].as_str()?);
                    if !home.is_absolute() || !exe.starts_with(&home) {
                        return None;
                    }
                    let home_env = data["home_env"]
                        .as_array()?
                        .iter()
                        .map(|name| name.as_str().map(str::to_owned))
                        .collect::<Option<_>>()?;
                    Some((version.clone(), LocalInstallation::new(home, exe, home_env)))
                })
                .collect::<Option<_>>()?;
            Some((tool, versions))
        })
        .collect()
}

fn resolve_globals(
    inventory: Option<&LocalInventory>,
    selections: Vec<(String, String)>,
) -> BTreeMap<String, GlobalSelection> {
    selections
        .into_iter()
        .map(|(tool, bin)| {
            let local = inventory
                .and_then(|inventory| inventory.get(&tool))
                .and_then(|versions| {
                    versions
                        .iter()
                        .find(|(_, install)| matches_bin(install, &bin))
                });
            let (version, available) = if let Some((version, install)) = local {
                (Some(version.clone()), install.executable_exists)
            } else {
                let installed = user_env::installation_at_bin(&tool, &bin).ok();
                let version = installed
                    .as_ref()
                    .and_then(|install| install.home.file_name()?.to_str())
                    .or_else(|| {
                        user_env::selection_homes(&tool, &bin)
                            .next()
                            .map(|(_, version)| version)
                    });
                (version.map(str::to_owned), installed.is_some())
            };
            (
                tool,
                GlobalSelection {
                    bin,
                    version,
                    available,
                },
            )
        })
        .collect()
}

fn exact_installation(
    root: &Path,
    tool: &str,
    version: &str,
    selected: &LocalInstallation,
) -> Result<tools::Installation> {
    let installed = tools::discover_tool(root, tool)?;
    let install = tools::exact(&installed, tool, version)?;
    if install.home != selected.home || install.exe != selected.exe {
        return Err(choose(
            "Local install path changed. Refresh and try again.",
            "本机安装路径已变化，请刷新后重试。",
        )
        .into());
    }
    install.check_exe()?;
    Ok(install.clone())
}

/// Resolve the exact row again before applying the same account update as CLI.
pub fn set_global(
    root: &Path,
    tool: &str,
    version: &str,
    selected: &LocalInstallation,
    preview: &EnvironmentPreview,
) -> std::result::Result<(), String> {
    let install = exact_installation(root, tool, version, selected)
        .map_err(|error| display_error(&*error))?;
    if install.home_env != selected.home_env {
        return Err(choose(
            "Environment settings changed. Refresh and try again.",
            "环境变量配置已变化，请刷新后重试。",
        )
        .into());
    }
    user_env::set(tool, &install, preview).map_err(|error| display_error(&*error))
}

pub fn unset_global(tool: &str, expected_bin: &str) -> std::result::Result<bool, String> {
    let tool = tools::tool_name(tool)
        .ok_or_else(|| choose("Invalid tool name.", "工具名称无效。").to_owned())?;
    user_env::unset(&tool, Some(expected_bin)).map_err(|error| display_error(&*error))
}

pub fn uninstall_preview(
    root: &Path,
    tool: &str,
    version: &str,
    directory: Option<&Path>,
) -> std::result::Result<UninstallPreview, String> {
    crate::uninstall::preview(root, tool, version, directory)
        .map_err(|error| display_error(&*error))
}

pub fn uninstall(
    root: &Path,
    preview: &UninstallPreview,
) -> std::result::Result<Option<String>, String> {
    crate::uninstall::remove(root, preview)
        .map(|removal| removal.warning)
        .map_err(|error| display_error(&*error))
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::fs;

    #[test]
    fn gui_local_does_not_substitute_series_or_external_global_paths() {
        let root = Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("target")
            .join(format!("gui-inventory-{}", std::process::id()));
        fs::create_dir_all(&root).unwrap();
        struct Cleanup<'a>(&'a Path);
        impl Drop for Cleanup<'_> {
            fn drop(&mut self) {
                let _ = fs::remove_dir_all(self.0);
            }
        }
        let _cleanup = Cleanup(&root);
        fs::write(
            root.join("tools.toml"),
            "[tools.\"c++\"]\nexe = 'launcher\\bin\\c++.exe'\nhome_env = ['CC_HOME']\n[tools.empty]\nexe = 'empty.exe'\n",
        )
        .unwrap();
        for exe in [
            "java/21/bin/java.exe",
            "java/21.0.9/bin/java.exe",
            "c++/1.10/launcher/bin/c++.exe",
            "unknown/1/unknown.exe",
        ] {
            let exe = root.join(exe);
            fs::create_dir_all(exe.parent().unwrap()).unwrap();
            fs::write(exe, b"fixture").unwrap();
        }
        fs::create_dir_all(root.join("java/22")).unwrap();
        let local = read_inventory(&root, false, true).unwrap();
        let protocol = tools::inventory_data(&tools::discover(&root).unwrap());
        assert_eq!(daemon_inventory(&protocol).unwrap(), local);
        let java = &local["java"];
        assert!(local["empty"].is_empty());
        assert!(!local.contains_key("unknown"));
        assert_eq!(
            exact_installation(&root, "java", "21", &java["21"])
                .unwrap()
                .home,
            java["21"].home
        );
        assert!(exact_installation(&root, "java", "21", &java["21.0.9"]).is_err());
        assert!(exact_installation(&root, "java", "22", &java["22"]).is_err());

        let custom = &local["c++"]["1.10"];
        assert_eq!(custom.home_env, ["CC_HOME"]);
        let globals = resolve_globals(
            Some(&local),
            vec![
                (
                    "java".into(),
                    java["22"].exe.parent().unwrap().display().to_string(),
                ),
                (
                    "c++".into(),
                    custom.exe.parent().unwrap().display().to_string(),
                ),
            ],
        );
        assert_eq!(globals["java"].version.as_deref(), Some("22"));
        assert!(!globals["java"].available);
        assert!(globals["c++"].uses(custom));
        let outside = root.join("outside/c++/1.10/launcher/bin/c++.exe");
        fs::create_dir_all(outside.parent().unwrap()).unwrap();
        fs::write(&outside, b"fixture").unwrap();
        fs::copy(root.join("tools.toml"), root.join("outside/tools.toml")).unwrap();
        let globals = resolve_globals(
            Some(&local),
            vec![(
                "c++".into(),
                outside.parent().unwrap().display().to_string(),
            )],
        );
        assert!(globals["c++"].available);
        assert!(!globals["c++"].uses(custom));
    }
}
