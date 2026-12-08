use crate::messages::choose;
use crate::tools::{self, Installation};
use crate::{Result, display_error, project_selection, project_version, tool_exec, user_env};
use std::collections::{BTreeMap, BTreeSet};
use std::env;
use std::ffi::OsString;
use std::path::{Path, PathBuf};
use std::{fs, io};

pub(super) enum Source {
    Project(PathBuf),
    Parent(PathBuf),
    Global(String),
}

pub(super) struct Selection {
    pub version: Option<String>,
    pub source: Source,
    pub installation: std::result::Result<Installation, String>,
    pub missing: bool,
}

pub(super) struct Tool {
    pub name: String,
    pub versions: Vec<String>,
    pub selection: Option<Selection>,
}

pub(super) struct Project {
    pub directory: PathBuf,
    pub tools: Vec<Tool>,
    pub root_error: Option<String>,
    root: Option<PathBuf>,
}

pub(super) fn tool_root() -> Result<PathBuf> {
    if env::var_os("CART_INSTALL_ROOT").is_some() {
        return crate::install_root();
    }
    let environment = user_env::fresh_environment()?;
    let value = environment
        .get("CART_INSTALL_ROOT")
        .map(|(_, value)| value.clone());
    let value = match value {
        Some(value) => Some(value),
        None => user_env::setup_text("DataDir")?.map(OsString::from),
    };
    crate::parse_install_root(value)
}

pub(super) struct Catalog {
    pub root: Option<PathBuf>,
    pub error: Option<String>,
    pub installed: tools::Inventory,
    pub globals: BTreeMap<String, String>,
    pub inventory_loaded: bool,
    pub globals_loaded: bool,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub(super) enum ToolStatus {
    GlobalUnavailable,
    Damaged,
    Unknown,
    Ready,
    NotInstalled,
}

impl ToolStatus {
    pub fn classify(inventory_loaded: bool, global: Option<bool>, versions: (bool, bool)) -> Self {
        match (inventory_loaded, global, versions) {
            (_, Some(false), _) => Self::GlobalUnavailable,
            (_, _, (_, true)) => Self::Damaged,
            (false, _, _) => Self::Unknown,
            (true, Some(true), _) | (true, _, (true, false)) => Self::Ready,
            _ => Self::NotInstalled,
        }
    }
}

impl Catalog {
    pub fn read() -> Self {
        let mut catalog = Self {
            root: None,
            error: None,
            installed: BTreeMap::new(),
            globals: BTreeMap::new(),
            inventory_loaded: false,
            globals_loaded: false,
        };
        match tool_root() {
            Ok(root) => {
                match tools::discover(&root) {
                    Ok(installed) => {
                        catalog.installed = installed;
                        catalog.inventory_loaded = true;
                    }
                    Err(error) => catalog.error = Some(display_error(error.as_ref())),
                }
                catalog.root = Some(root);
            }
            Err(error) => catalog.error = Some(display_error(error.as_ref())),
        }
        match user_env::list_selections() {
            Ok(globals) => {
                catalog.globals = globals.into_iter().collect();
                catalog.globals_loaded = true;
            }
            Err(error) => {
                let error = display_error(error.as_ref());
                catalog.error = Some(match catalog.error.take() {
                    Some(previous) => format!("{previous}\r\n{error}"),
                    None => error,
                });
            }
        }
        catalog
    }

    pub fn tool_names(&self) -> Vec<String> {
        tools::builtin_rules()
            .into_keys()
            .chain(self.installed.keys().cloned())
            .chain(self.globals.keys().cloned())
            .collect::<BTreeSet<_>>()
            .into_iter()
            .collect()
    }

    pub fn local_versions(&self, tool: &str) -> Vec<String> {
        sorted_versions(
            self.installed
                .get(tool)
                .into_iter()
                .flat_map(|entries| entries.keys().cloned()),
        )
    }

    pub fn global_version<'a>(&'a self, tool: &'a str) -> Option<(&'a str, bool)> {
        let bin = self.globals.get(tool)?;
        let version = user_env::selection_homes(tool, bin)
            .next()
            .map(|(_, version)| version)
            .unwrap_or(choose("Unknown", "未知"));
        let available = user_env::installation_at_bin(tool, bin).is_ok();
        Some((version, available))
    }

    pub fn status(&self, tool: &str, global: Option<bool>) -> ToolStatus {
        let mut usable = false;
        let mut damaged = false;
        if let Some(entries) = self.installed.get(tool) {
            for entry in entries.values() {
                if entry.exe.is_file() {
                    usable = true;
                } else {
                    damaged = true;
                }
            }
        }
        ToolStatus::classify(self.inventory_loaded, global, (usable, damaged))
    }
}

fn sorted_versions(versions: impl Iterator<Item = String>) -> Vec<String> {
    let mut versions: Vec<_> = versions.collect();
    versions.sort_by_cached_key(|version| std::cmp::Reverse(tools::version_parts(version)));
    versions
}

pub(super) struct RulesFile {
    pub path: PathBuf,
    original: Option<String>,
}

impl RulesFile {
    pub fn read() -> Result<Self> {
        let root = tool_root()?;
        tools::check_root(&root)?;
        let path = root.join("tools.toml");
        let original = Self::read_text(&path)?;
        Ok(Self { path, original })
    }

    fn read_text(path: &Path) -> Result<Option<String>> {
        match fs::read_to_string(path) {
            Ok(contents) => Ok(Some(contents)),
            Err(error) if error.kind() == io::ErrorKind::NotFound => Ok(None),
            Err(error) => Err(crate::read_error(path, error).into()),
        }
    }

    pub fn editable_text(&self) -> String {
        self.original
            .as_deref()
            .unwrap_or("[tools]\n")
            .trim_start_matches('\u{feff}')
            .replace("\r\n", "\n")
            .replace('\n', "\r\n")
    }

    pub fn save(&self, contents: &str) -> Result<()> {
        let decoded = contents
            .trim_start_matches('\u{feff}')
            .replace("\r\n", "\n");
        tools::rules_text(&self.path, &decoded)?;
        let _lock = crate::project_lock::acquire(&self.path)?;
        if Self::read_text(&self.path)? != self.original {
            return Err(choose(
                "tools.toml changed on disk. Copy your edits, close this editor and reopen the file before saving.",
                "磁盘上的 tools.toml 已变化。请复制编辑内容，关闭编辑器并重新打开文件后再保存。",
            ).into());
        }
        crate::write_toml_text(&self.path, &decoded, self.original.as_deref().unwrap_or(""))
    }
}

fn directory(path: &Path) -> Result<()> {
    if path.is_absolute() && path.is_dir() {
        Ok(())
    } else {
        Err(choose(
            "Choose an existing project directory.",
            "请选择存在的项目目录。",
        )
        .into())
    }
}

impl Project {
    pub fn read(directory_path: PathBuf) -> Result<Self> {
        directory(&directory_path)?;
        let current_file = directory_path.join("cart.toml");
        let mut project = project_selection(&directory_path, None)?;
        let mut globals: BTreeMap<_, _> = user_env::list_selections()?.into_iter().collect();
        let (root, installed, root_error) = match tool_root() {
            Ok(root) => match tools::discover(&root) {
                Ok(installed) => (Some(root), installed, None),
                Err(error) => (
                    Some(root),
                    BTreeMap::new(),
                    Some(display_error(error.as_ref())),
                ),
            },
            Err(error) => (None, BTreeMap::new(), Some(display_error(error.as_ref()))),
        };
        let builtins = tools::builtin_rules();
        let rules = root.as_deref().and_then(|root| tools::rules(root).ok());
        let rules = rules.as_ref().unwrap_or(&builtins);
        let names: BTreeSet<_> = rules
            .keys()
            .chain(project.keys())
            .chain(globals.keys())
            .cloned()
            .collect();
        let mut rows = Vec::with_capacity(names.len());
        for name in names {
            let versions = sorted_versions(installed.get(&name).into_iter().flat_map(|versions| {
                versions
                    .iter()
                    .filter(|(_, install)| install.exe.is_file())
                    .map(|(version, _)| version.clone())
            }));
            let selection = if let Some((version, file)) = project.remove(&name) {
                let installation = project_version(&name, version.as_deref(), &file)
                    .and_then(|version| {
                        tool_exec::configured_installation(&installed, &name, version, &file)
                    })
                    .cloned()
                    .map_err(|error| display_error(error.as_ref()));
                let source = if file == current_file {
                    Source::Project(file)
                } else {
                    Source::Parent(file)
                };
                let missing = root_error.is_none()
                    && version.as_ref().is_some_and(|version| {
                        !installed
                            .get(&name)
                            .is_some_and(|entries| entries.contains_key(version))
                    });
                Some(Selection {
                    version,
                    source,
                    installation,
                    missing,
                })
            } else if let Some(bin) = globals.remove(&name) {
                let installation = user_env::installation_at_bin(&name, &bin)
                    .map_err(|error| display_error(error.as_ref()));
                let version = installation
                    .as_ref()
                    .ok()
                    .and_then(|value| value.home.file_name()?.to_str())
                    .or_else(|| {
                        user_env::selection_homes(&name, &bin)
                            .next()
                            .map(|(_, version)| version)
                    })
                    .map(str::to_owned);
                Some(Selection {
                    version,
                    source: Source::Global(bin),
                    installation,
                    missing: false,
                })
            } else {
                None
            };
            rows.push(Tool {
                name,
                versions,
                selection,
            });
        }
        Ok(Self {
            directory: directory_path,
            tools: rows,
            root_error,
            root,
        })
    }

    pub fn save(&self, tool: &str, version: &str) -> Result<()> {
        directory(&self.directory)?;
        let root = self.root.as_deref().ok_or(choose(
            "Cart's tool directory is unavailable.",
            "Cart 工具目录不可用。",
        ))?;
        tools::exact(&tools::discover_tool(root, tool)?, tool, version)?.check_exe()?;
        crate::update_project(&self.directory.join("cart.toml"), tool, version)
    }

    pub fn remove(&self, tool: &str) -> Result<bool> {
        directory(&self.directory)?;
        crate::remove_project_tool(&self.directory.join("cart.toml"), tool)
    }

    pub fn can_complete(&self) -> bool {
        let mut missing = false;
        for tool in &self.tools {
            let Some(selection) = &tool.selection else {
                continue;
            };
            if !matches!(selection.source, Source::Project(_)) || selection.installation.is_ok() {
                continue;
            }
            if !selection.missing || !crate::downloads::supports(&tool.name) {
                return false;
            }
            missing = true;
        }
        missing
    }
}

#[cfg(test)]
mod tests {
    use super::ToolStatus;

    #[test]
    fn an_installation_does_not_need_a_global_selection() {
        assert_eq!(
            ToolStatus::classify(true, None, (true, false)),
            ToolStatus::Ready
        );
        assert_eq!(
            ToolStatus::classify(true, None, (false, false)),
            ToolStatus::NotInstalled
        );
    }

    #[test]
    fn a_broken_global_selection_stays_visible_with_a_usable_local_version() {
        assert_eq!(
            ToolStatus::classify(true, Some(false), (true, false)),
            ToolStatus::GlobalUnavailable
        );
    }

    #[test]
    fn a_failed_inventory_read_does_not_look_like_an_empty_installation() {
        assert_eq!(
            ToolStatus::classify(false, None, (false, false)),
            ToolStatus::Unknown
        );
    }
}
