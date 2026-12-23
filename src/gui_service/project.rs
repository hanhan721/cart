use super::{LocalInstallation, OfficialPackage, cached_official_releases, exact_installation};
use crate::downloads::{
    gui_task::{InstallRequest, no_cached_project_package},
    project_official, read_install_project,
};
use crate::{
    Project, choose, daemon, display_error, format_message, project_selection_with, read_project,
    remove_project_tool_with, tools, update_project,
};
use std::collections::BTreeMap;
use std::fs;
use std::path::{Path, PathBuf};

pub fn user_state_file(name: &str) -> Option<PathBuf> {
    let base = std::env::var_os("LOCALAPPDATA")
        .map(PathBuf::from)
        .or_else(|| {
            std::env::var_os("USERPROFILE")
                .map(|profile| PathBuf::from(profile).join(".local").join("share"))
        })?;
    Some(base.join("Cart").join(name))
}

pub fn saved_projects_path() -> Option<PathBuf> {
    user_state_file("projects.txt")
}

#[cfg(windows)]
pub fn saved_projects(file: &Path) -> Result<Vec<PathBuf>, String> {
    saved_project_entries(file)?.into_iter().collect()
}

pub(crate) fn saved_project_entries(file: &Path) -> Result<Vec<Result<PathBuf, String>>, String> {
    let text = match fs::read_to_string(file) {
        Ok(text) => text,
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => return Ok(Vec::new()),
        Err(error) => {
            return Err(format_message!(
                "Cannot read saved projects · {}",
                "无法读取我的项目 · {}",
                display_error(&error)
            ));
        }
    };
    Ok(text
        .lines()
        .enumerate()
        .map(|(index, line)| {
            let path = PathBuf::from(line);
            if path.is_absolute() {
                Ok(path)
            } else {
                let line = index + 1;
                Err(format_message!(
                    "Invalid saved project folder on line {line}.",
                    "我的项目第 {line} 行的目录无效。"
                ))
            }
        })
        .collect())
}

#[cfg(windows)]
pub fn update_saved_projects(
    file: &Path,
    edit: impl FnOnce(&mut Vec<PathBuf>) -> bool,
) -> Result<Vec<PathBuf>, String> {
    let write_error = |error: std::io::Error| {
        format_message!(
            "Cannot save projects · {}",
            "无法保存我的项目 · {}",
            display_error(&error)
        )
    };
    let _lock = crate::project_lock::acquire_named(
        "Local\\cart-saved-projects",
        choose(
            "Timed out updating saved projects.",
            "等待更新我的项目超时。",
        ),
    )
    .map_err(|error| display_error(&*error))?;
    let mut paths = saved_projects(file)?;
    if edit(&mut paths) {
        if let Some(parent) = file.parent() {
            fs::create_dir_all(parent).map_err(write_error)?;
        }
        let mut text = String::new();
        for path in &paths {
            text.push_str(&path.to_string_lossy());
            text.push('\n');
        }
        crate::replace_file(file, text.as_bytes(), |temporary| {
            fs::rename(temporary, file)
        })
        .map_err(write_error)?;
    }
    Ok(paths)
}

#[derive(Debug)]
pub struct ProjectConfig {
    pub file: PathBuf,
    pub current: Result<BTreeMap<String, Option<String>>, String>,
    pub resolved: Result<BTreeMap<String, ProjectEntry>, String>,
}

#[derive(Debug)]
pub struct ProjectEntry {
    pub version: Option<String>,
    pub file: PathBuf,
}

impl ProjectConfig {
    pub fn own(&self, tool: &str) -> Option<&Option<String>> {
        self.current.as_ref().ok()?.get(tool)
    }
}

pub fn directory(path: &Path) -> Result<PathBuf, String> {
    if !path.is_absolute() {
        return Err(choose(
            "Choose a full Windows folder path.",
            "请选择完整的 Windows 目录路径。",
        )
        .into());
    }
    let path = std::path::absolute(path).map_err(|error| display_error(&error))?;
    if !fs::metadata(&path)
        .map_err(|error| format!("{} · {}", path.display(), display_error(&error)))?
        .is_dir()
    {
        return Err(format_message!(
            "{} is not a folder.",
            "{} 不是目录。",
            path.display()
        ));
    }
    Ok(path)
}

pub fn read(
    directory_path: &Path,
    prefer_daemon: bool,
    force: bool,
) -> Result<ProjectConfig, String> {
    let directory = directory(directory_path)?;
    let file = directory.join("cart.toml");
    let mut current = Ok(BTreeMap::new());
    let resolved = project_selection_with(&directory, None, |path| {
        let project = if prefer_daemon
            && fs::metadata(path).is_ok()
            && let Ok(Some(project)) = daemon::project(path, force)
        {
            Ok(project)
        } else {
            read_project(path)
        };
        if path == file {
            current = match &project {
                Ok(project) => Ok(project.clone()),
                Err(error)
                    if error
                        .downcast_ref::<std::io::Error>()
                        .is_some_and(|error| error.kind() == std::io::ErrorKind::NotFound) =>
                {
                    Ok(BTreeMap::new())
                }
                Err(error) => Err(display_error(&**error)),
            };
        }
        project.map_err(|error| {
            if crate::chinese() && error.downcast_ref::<std::io::Error>().is_none() {
                let message = display_error(&*error);
                if !message.contains(path.to_string_lossy().as_ref()) {
                    return format!("{} · {message}", path.display()).into();
                }
            }
            error
        })
    })
    .map(|entries| {
        entries
            .into_iter()
            .map(|(tool, (version, file))| (tool, ProjectEntry { version, file }))
            .collect()
    })
    .map_err(|error| display_error(&*error));
    Ok(ProjectConfig {
        file,
        current,
        resolved,
    })
}

pub fn save(
    directory_path: &Path,
    root: &Path,
    tool: &str,
    version: &str,
    selected: &LocalInstallation,
) -> Result<(), String> {
    let file = directory(directory_path)?.join("cart.toml");
    exact_installation(root, tool, version, selected)
        .and_then(|_| update_project(&file, tool, version))
        .map_err(|error| format!("{} · {}", file.display(), display_error(&*error)))
}

pub fn remove(directory_path: &Path, tool: &str) -> Result<bool, String> {
    let file = directory(directory_path)?.join("cart.toml");
    remove_project_tool_with(&file, tool, true)
        .map_err(|error| format!("{} · {}", file.display(), display_error(&*error)))
}

pub struct InstallPlan {
    pub file: PathBuf,
    pub entries: Vec<InstallEntry>,
    requirements: Project,
    only: Option<String>,
}

pub struct InstallEntry {
    pub tool: String,
    pub version: Option<String>,
    pub package: Option<OfficialPackage>,
    pub issue: Option<String>,
}

impl InstallPlan {
    pub fn automatic(&self) -> impl Iterator<Item = &InstallEntry> {
        self.entries
            .iter()
            .filter(|e| crate::downloads::supports(&e.tool))
    }
    pub fn into_requests(mut self) -> Vec<InstallRequest> {
        self.entries.retain(|e| crate::downloads::supports(&e.tool));
        if self.entries.is_empty() {
            return Vec::new();
        }
        vec![InstallRequest::project(
            &self.file,
            &self.requirements,
            self.only.as_deref(),
            self.entries
                .into_iter()
                .map(|entry| (entry.tool, entry.package)),
        )]
    }
}

/// Prepare the exact entries in CLI order, including any entry that would stop
/// the sequence. This only reads the shared catalog cache.
pub fn install_plan(
    directory_path: &Path,
    root: &Path,
    only: Option<(&str, Option<&str>)>,
) -> Result<InstallPlan, String> {
    let file = directory(directory_path)?.join("cart.toml");
    let plan = || -> crate::Result<InstallPlan> {
        let mut requirements = read_install_project(&file)?;
        if let Some((tool, expected)) = only {
            if requirements.get(tool).map(Option::as_deref) != Some(expected) {
                return Err(choose(
                    "Tool requirements changed. Refresh the project and try again.",
                    "当前目录的工具要求已变化，请刷新项目后重试。",
                )
                .into());
            }
            requirements.retain(|name, _| name == tool);
        }
        let inventory = tools::discover(root)?;
        let mut entries = Vec::new();
        for (tool, version) in &requirements {
            let mut package = None;
            let issue = if let Some(version) = version {
                if let Some(local) = inventory
                    .get(tool)
                    .and_then(|versions| versions.get(version))
                {
                    match local.check_exe() {
                        Ok(()) => continue,
                        Err(_) if !crate::downloads::supports(tool) => Some(
                            choose(
                                "Broken entry file. Import this version again manually.",
                                "入口失效，请手动重新导入。",
                            )
                            .into(),
                        ),
                        Err(error) => Some(display_error(&*error)),
                    }
                } else if !crate::downloads::supports(tool) {
                    Some(
                        if inventory.contains_key(tool) {
                            choose(
                                "Custom tool. Import this version manually.",
                                "自定义工具，请手动导入此版本。",
                            )
                        } else {
                            choose(
                                "Add this tool first, then import this version manually.",
                                "工具未配置，请先添加工具并手动导入此版本。",
                            )
                        }
                        .into(),
                    )
                } else if let Err(error) = project_official(tool, version) {
                    Some(display_error(&*error))
                } else {
                    package = cached_official_releases(root, tool)
                        .packages
                        .into_iter()
                        .find(|package| package.version() == version);
                    if let Some(package) = &mut package {
                        package.load_cached_checksum(root);
                    }
                    package
                        .is_none()
                        .then(|| no_cached_project_package(tool, version))
                }
            } else {
                Some(choose("Invalid version configuration.", "版本配置无效。").into())
            };
            entries.push(InstallEntry {
                tool: tool.clone(),
                version: version.clone(),
                package,
                issue,
            });
        }
        Ok(InstallPlan {
            file: file.clone(),
            entries,
            requirements,
            only: only.map(|(tool, _)| tool.to_owned()),
        })
    };
    plan().map_err(|error| format!("{} · {}", file.display(), display_error(&*error)))
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn missing_custom_tools_use_manual_import_even_in_batch() {
        let dir = Path::new(env!("CARGO_MANIFEST_DIR"))
            .join(format!("target/manual-plan-{}", std::process::id()));
        fs::create_dir_all(&dir).unwrap();
        fs::write(dir.join("tools.toml"), "[tools.maven]\nexe='bin/mvn.cmd'\n").unwrap();
        fs::write(
            dir.join("cart.toml"),
            "[tools]\nmaven={version='3.9.9'}\nunknown={version='2'}\n",
        )
        .unwrap();
        let plan = install_plan(&dir, &dir, None).unwrap();
        assert_eq!(plan.entries.len(), 2);
        assert!(
            plan.entries
                .iter()
                .all(|e| e.issue.as_deref().unwrap().contains("manually"))
        );
        assert!(plan.into_requests().is_empty());
        fs::remove_dir_all(dir).unwrap();
    }
}
