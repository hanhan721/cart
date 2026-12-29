use crate::{Result, choose, format_message, project_lock, tools, user_env};
use std::fs;
use std::io;
use std::path::{Path, PathBuf};
use toml_edit::{DocumentMut, Item, Table, value};

pub(crate) struct Migration {
    tool: String,
    version: String,
    entries: Vec<(String, String)>,
    incompatible: Vec<String>,
    pub(crate) replaces_version: bool,
    global_bin: Option<String>,
    global: Option<(tools::Installation, user_env::EnvironmentPreview)>,
}

fn read(root: &Path) -> Result<Option<(PathBuf, String, DocumentMut)>> {
    let file = root.join("tools.toml");
    if !crate::gui_service::settings::ordinary(&file, false)? {
        return Ok(None);
    }
    let original = fs::read_to_string(&file).map_err(|error| crate::read_error(&file, error))?;
    let document = crate::parse_project(&file, &original)?;
    Ok(Some((file, original, document)))
}

fn entries(doc: &DocumentMut, tool: &str) -> Vec<(String, String)> {
    if !tools::legacy_builtin_ids(doc).contains(tool) {
        return vec![];
    }
    doc["tools"]
        .as_table_like()
        .into_iter()
        .flat_map(|table| table.iter())
        .filter(|(name, _)| name.eq_ignore_ascii_case(tool))
        .map(|(name, item)| (name.to_owned(), item.to_string()))
        .collect()
}

pub(crate) fn backup_path(tool_dir: &Path, version: &str) -> PathBuf {
    tool_dir.join(format!(".cart-before-builtin-{version}"))
}

pub(crate) fn still_legacy(root: &Path, tool: &str) -> Result<bool> {
    Ok(read(root)?.is_some_and(|(_, _, doc)| tools::legacy_builtin_ids(&doc).contains(tool)))
}

pub(crate) fn inspect(root: &Path, tool: &str, version: &str) -> Result<Option<Migration>> {
    if !tools::PROMOTED_TOOLS.contains(&tool) {
        return Ok(None);
    }
    let Some((file, original, doc)) = read(root)? else {
        return Ok(None);
    };
    let entries = entries(&doc, tool);
    if entries.is_empty() {
        return Ok(None);
    }
    let builtin = &tools::builtin_rules()[tool];
    let mut incompatible = Vec::new();
    match fs::read_dir(root.join(tool)) {
        Ok(directory) => {
            for entry in directory {
                let entry = entry?;
                let name = entry.file_name();
                let Some(name) = name
                    .to_str()
                    .filter(|name| tools::version_parts(name).is_some())
                else {
                    continue;
                };
                if name != version
                    && entry.file_type()?.is_dir()
                    && !entry.path().join(&builtin.exe).is_file()
                {
                    incompatible.push(name.to_owned());
                }
            }
        }
        Err(error) if error.kind() == io::ErrorKind::NotFound => {}
        Err(error) => return Err(error.into()),
    }
    incompatible.sort();
    let bin = user_env::selection_bin(tool)?;
    let global = bin.as_ref().and_then(|bin| {
        user_env::selection_homes(tool, bin).find(|(home, _)| {
            home.parent().and_then(Path::parent).is_some_and(|old| {
                old.to_str()
                    .zip(root.to_str())
                    .is_some_and(|(old, current)| user_env::same_path(old, current))
                    || old.canonicalize().is_ok_and(|old| {
                        root.canonicalize().is_ok_and(|current| old == current)
                    })
            })
        })
    });
    let global = global
        .map(|(home, selected)| -> Result<Option<_>> {
            let new = builtin.installation(home.to_owned());
            if selected != version && !new.exe.is_file() {
                return Err(format_message!(
                    "The global selection {tool}@{selected} cannot use the built-in entry. Run `cart unuse -g {tool}` or select a compatible version first.",
                    "全局默认 {tool}@{selected} 无法使用内置入口。请先运行 `cart unuse -g {tool}` 或切换到兼容版本。"
                )
                .into());
            }
            let rules = tools::inspect(&file, &original);
            if !rules.errors.iter().any(|(name, _)| name.eq_ignore_ascii_case(tool))
                && let Some(old) = rules.effective.get(tool)
                && old.exe == builtin.exe && old.home_env == builtin.home_env
            {
                return Ok(None);
            }
            let preview = user_env::preview(tool, &new)?;
            Ok(Some((new, preview)))
        })
        .transpose()?
        .flatten();
    Ok(Some(Migration {
        tool: tool.to_owned(),
        version: version.to_owned(),
        entries,
        incompatible,
        replaces_version: root.join(tool).join(version).try_exists()?
            || backup_path(&root.join(tool), version).try_exists()?,
        global_bin: bin,
        global,
    }))
}

impl Migration {
    pub(crate) fn message(&self, root: &Path) -> String {
        let cart = env!("CARGO_PKG_VERSION");
        let tool = &self.tool;
        let version = &self.version;
        let target = root.join(tool).join(version);
        let mut message = format_message!(
            "Cart {cart} now supports {tool}. Installing {tool}@{version} will replace the existing custom rule in tools.toml with Cart's built-in rule.",
            "Cart {cart} 已内置支持 {tool}。安装 {tool}@{version} 将覆盖 tools.toml 中原有的自定义规则，改由 Cart 内置规则管理。"
        );
        if self.replaces_version {
            message.push_str(&format_message!(
                "\nThe files for {tool}@{version} will also be replaced: {}",
                "\n同时会替换 {tool}@{version} 的安装文件：{}",
                target.display()
            ));
        }
        if !self.incompatible.is_empty() {
            message.push_str(&format_message!(
                "\nThese installed versions need to be reinstalled to run with the built-in entry: {}",
                "\n这些已安装版本需要重新安装后才能使用内置入口：{}",
                self.incompatible.join(", ")
            ));
        }
        if let Some((_, preview)) = &self.global {
            message.push_str(choose(
                "\nThe current global selection will use the built-in environment settings.",
                "\n当前全局默认版本将使用内置环境变量设置。",
            ));
            for warning in &preview.warnings {
                message.push_str(&format!("\n{warning}"));
            }
        }
        message
    }

    pub(crate) fn commit(
        &self,
        root: &Path,
        publish: impl FnOnce() -> Result<()>,
        rollback: impl FnOnce() -> Result<()>,
    ) -> Result<()> {
        let _env = user_env::lock_updates()?;
        let _rules = project_lock::acquire_rules(root)?;
        let changed = || {
            choose(
                "The custom tool or global selection changed. Review the replacement again.",
                "自定义工具或全局默认版本已变更，请重新确认覆盖。",
            )
        };
        let (file, original, mut doc) = read(root)?.ok_or_else(changed)?;
        if entries(&doc, &self.tool) != self.entries
            || user_env::selection_bin(&self.tool)? != self.global_bin
        {
            return Err(changed().into());
        }
        let tools = doc["tools"].as_table_like_mut().ok_or_else(changed)?;
        let mut comments = String::new();
        for (key, _) in &self.entries {
            if let Some(Item::Table(table)) = tools.remove(key)
                && let Some(prefix) = table
                    .decor()
                    .prefix()
                    .and_then(toml_edit::RawString::as_str)
            {
                comments.push_str(prefix);
            }
        }
        if !comments.is_empty() {
            let root = doc.as_table_mut().decor_mut();
            comments.push_str(
                root.prefix()
                    .and_then(toml_edit::RawString::as_str)
                    .unwrap_or_default(),
            );
            root.set_prefix(comments);
        }
        let installed = doc
            .entry(tools::BUILTIN_ADOPTIONS)
            .or_insert(Item::Table(Table::new()))
            .as_table_like_mut()
            .ok_or_else(changed)?;
        installed.insert(&self.tool, value(true));
        let text = doc.to_string();
        publish()?;
        let write = || {
            crate::replace_toml_text(&file, &text, &original, |temporary| {
                if fs::read_to_string(&file)? != original {
                    return Err(io::Error::other(changed()));
                }
                fs::rename(temporary, &file)
            })
        };
        let saved = match &self.global {
            Some((installation, preview)) => {
                user_env::commit_builtin_migration(&self.tool, installation, preview, write)
            }
            None => write(),
        };
        if let Err(error) = saved {
            if let Err(restore) = rollback() {
                return Err(format_message!(
                    "{error}. Could not restore the old installation: {restore}",
                    "{error}。未能恢复原有安装：{restore}"
                )
                .into());
            }
            return Err(error);
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::cell::Cell;
    use std::sync::atomic::{AtomicU64, Ordering};

    struct Fixture(PathBuf);

    impl Fixture {
        fn new() -> Self {
            static NEXT: AtomicU64 = AtomicU64::new(0);
            let path = std::env::temp_dir().join(format!(
                "cart-migration-{}-{}",
                std::process::id(),
                NEXT.fetch_add(1, Ordering::Relaxed)
            ));
            fs::create_dir(&path).unwrap();
            Self(path)
        }
    }

    impl Drop for Fixture {
        fn drop(&mut self) {
            let _ = fs::remove_dir_all(&self.0);
        }
    }

    #[test]
    fn adoption_replaces_only_the_changed_rule_and_uses_the_builtin_entry() {
        let Fixture(root) = &Fixture::new();
        let file = root.join("tools.toml");
        let original = concat!(
            "\u{feff}# tools\r\n[tools.Maven]\r\nexe = 'old/mvn.cmd'\r\n",
            "\r\n# Internal distribution\r\n[tools.maven-company]\r\nexe = 'internal.exe'\r\n"
        );
        fs::write(&file, original).unwrap();
        assert_eq!(
            tools::rules(root).unwrap()["maven"].exe,
            Path::new("old/mvn.cmd")
        );
        let migration = inspect(root, "maven", "3.9.9").unwrap().unwrap();
        migration
            .commit(root, || Ok(()), || panic!("unexpected rollback"))
            .unwrap();
        let updated = fs::read_to_string(&file).unwrap();
        assert!(updated.starts_with("\u{feff}# tools\r\n"));
        assert!(updated.contains("# Internal distribution\r\n[tools.maven-company]\r\n"));
        assert!(!updated.contains("[tools.Maven]"));
        assert_eq!(
            tools::rules(root).unwrap()["maven"].exe,
            Path::new("bin/mvn.cmd")
        );
        assert!(inspect(root, "maven", "3.9.9").unwrap().is_none());
        fs::write(
            &file,
            format!("{updated}\r\n[tools.maven]\r\nexe = 'old.cmd'\r\n"),
        )
        .unwrap();
        assert_eq!(tools::load_rules(root).unwrap().errors.len(), 1);
    }

    #[test]
    fn adoption_rolls_back_published_files_when_the_confirmed_config_changes() {
        let Fixture(root) = &Fixture::new();
        let file = root.join("tools.toml");
        let original = "[tools.gradle]\nexe = 'old/gradle.bat'\n";
        fs::write(&file, original).unwrap();
        let migration = inspect(root, "gradle", "9.0.0").unwrap().unwrap();
        let rolled_back = Cell::new(false);
        let result = migration.commit(
            root,
            || {
                fs::write(&file, format!("{original}# external edit\n"))?;
                Ok(())
            },
            || {
                rolled_back.set(true);
                Ok(())
            },
        );
        assert!(result.is_err());
        assert!(rolled_back.get());
        assert_eq!(
            fs::read_to_string(&file).unwrap(),
            format!("{original}# external edit\n")
        );
        assert!(inspect(root, "gradle", "9.0.0").unwrap().is_some());
    }
}
