use crate::{Result, choose, format_message, tools};
use std::collections::BTreeMap;
use std::fs::{self, File};
use std::io;
use std::os::windows::fs::MetadataExt;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};
use windows_sys::Win32::Storage::FileSystem::FILE_ATTRIBUTE_REPARSE_POINT;

#[derive(Clone, Debug)]
pub struct UninstallPreview {
    pub tool: String,
    pub version: String,
    pub home: PathBuf,
    pub bytes: u64,
    pub global_default: bool,
    pub references: Vec<PathBuf>,
    pub unreadable: Vec<PathBuf>,
    pub reference_errors: Vec<String>,
    pub cleanup_only: bool,
}

impl UninstallPreview {
    pub fn size_label(&self) -> String {
        format_size(self.bytes)
    }
}

pub struct Removal {
    pub warning: Option<String>,
}

pub fn usage() -> &'static str {
    choose(
        "Usage: cart uninstall <tool>@<version> [--yes]",
        "用法：cart uninstall 工具@版本 [--yes]",
    )
}

pub fn parse_target(raw: &str) -> Result<(String, String)> {
    let (tool, version) = raw.split_once('@').ok_or_else(usage)?;
    let tool = tools::tool_name(tool).ok_or_else(usage)?;
    if tools::version_parts(version).is_none() {
        return Err(usage().into());
    }
    Ok((tool, version.to_owned()))
}

#[derive(Default)]
struct Candidates {
    entries: BTreeMap<String, (PathBuf, bool)>,
    errors: Vec<String>,
}

impl Candidates {
    fn add(&mut self, path: PathBuf, skip_missing: bool) {
        let key = path.to_string_lossy().replace('/', "\\").to_lowercase();
        match self.entries.get_mut(&key) {
            Some((_, optional)) => *optional &= skip_missing,
            None => {
                self.entries.insert(key, (path, skip_missing));
            }
        }
    }
}

fn validate_tool(tool: &str) -> Result<String> {
    tools::tool_name(tool).ok_or_else(|| usage().into())
}

fn validate_version(version: &str) -> Result<()> {
    if tools::version_parts(version).is_none() {
        return Err(usage().into());
    }
    Ok(())
}

pub fn preview(
    root: &Path,
    tool: &str,
    version: &str,
    directory: Option<&Path>,
) -> Result<UninstallPreview> {
    let tool = validate_tool(tool)?;
    validate_version(version)?;
    tools::check_root(root)?;
    let home = root.join(&tool).join(version);
    let cache = root.join(".cart-downloads");
    if !directory_exists(&home)?
        && (!pending_removals(&cache, &tool, version)?.is_empty()
            || retired_migration_backup(root, &tool, version)?.is_some())
    {
        return Ok(UninstallPreview {
            tool,
            version: version.to_owned(),
            home,
            bytes: 0,
            global_default: false,
            references: Vec::new(),
            unreadable: Vec::new(),
            reference_errors: Vec::new(),
            cleanup_only: true,
        });
    }
    let inventory = tools::discover_tool(root, &tool)?;
    let install = tools::exact(&inventory, &tool, version)?;
    let global_default = global_uses(&tool, install)?;
    let mut candidates = Candidates::default();
    if let Some(directory) = directory {
        for ancestor in directory.ancestors() {
            candidates.add(ancestor.join("cart.toml"), true);
        }
    }
    if let Some(file) = crate::gui_service::project::saved_projects_path() {
        add_saved_projects(&mut candidates, &file);
    }
    add_daemon_projects(&mut candidates);
    build_preview(root, &tool, version, install, candidates, global_default)
}

fn build_preview(
    root: &Path,
    tool: &str,
    version: &str,
    install: &tools::Installation,
    candidates: Candidates,
    global_default: bool,
) -> Result<UninstallPreview> {
    check_managed_dir(root, tool, version, &install.home)?;
    let bytes = directory_size(&install.home)?;
    let (references, unreadable) = scan_references(&candidates, tool, version);
    Ok(UninstallPreview {
        tool: tool.to_owned(),
        version: version.to_owned(),
        home: install.home.clone(),
        bytes,
        global_default,
        references,
        unreadable,
        reference_errors: candidates.errors,
        cleanup_only: false,
    })
}

fn add_saved_projects(candidates: &mut Candidates, file: &Path) {
    let report = |error: String| format!("{} · {error}", file.display());
    match crate::gui_service::project::saved_project_entries(file) {
        Ok(projects) => {
            for project in projects {
                match project {
                    Ok(directory) => {
                        candidates.add(directory.join("cart.toml"), false);
                        for ancestor in directory.ancestors().skip(1) {
                            candidates.add(ancestor.join("cart.toml"), true);
                        }
                    }
                    Err(error) => candidates.errors.push(report(error)),
                }
            }
        }
        Err(error) => candidates.errors.push(report(error)),
    }
}

fn add_daemon_projects(candidates: &mut Candidates) {
    match crate::daemon::list_projects() {
        Ok(Some(projects)) => {
            for (path, _) in projects {
                if path.is_absolute() {
                    candidates.add(path, false);
                }
            }
        }
        Ok(None) => {}
        Err(error) => candidates.errors.push(format_message!(
            "Could not read the background project list: {error}",
            "无法读取后台项目列表：{error}"
        )),
    }
}

fn scan_references(
    candidates: &Candidates,
    tool: &str,
    version: &str,
) -> (Vec<PathBuf>, Vec<PathBuf>) {
    let mut references = Vec::new();
    let mut unreadable = Vec::new();
    for (path, skip_missing) in candidates.entries.values() {
        match crate::read_project(path) {
            Ok(project) => {
                if project.get(tool).and_then(Option::as_deref) == Some(version) {
                    references.push(path.clone());
                }
            }
            Err(error)
                if error
                    .downcast_ref::<io::Error>()
                    .is_some_and(|error| error.kind() == io::ErrorKind::NotFound) =>
            {
                if !skip_missing {
                    unreadable.push(path.clone());
                }
            }
            Err(_) => unreadable.push(path.clone()),
        }
    }
    references.sort();
    unreadable.sort();
    (references, unreadable)
}

fn check_managed_dir(root: &Path, tool: &str, version: &str, home: &Path) -> Result<()> {
    let expected = root.join(tool).join(version);
    if home != expected {
        return Err(choose(
            "The installation folder is outside the managed version directory. Refresh and try again.",
            "安装目录不在受管的版本目录中，请刷新后重试。",
        )
        .into());
    }
    for path in [root.join(tool), expected] {
        if !directory_exists(&path)? {
            return Err(crate::read_error(&path, io::ErrorKind::NotFound.into()).into());
        }
    }
    Ok(())
}

fn directory_exists(path: &Path) -> Result<bool> {
    match fs::symlink_metadata(path) {
        Ok(metadata) if metadata.file_attributes() & FILE_ATTRIBUTE_REPARSE_POINT != 0 => {
            Err(format_message!(
                "Unsupported symlink, junction or reparse point: {}",
                "不支持符号链接、目录联接或重解析点：{}",
                path.display()
            )
            .into())
        }
        Ok(metadata) if metadata.is_dir() => Ok(true),
        Ok(_) => Err(format_message!(
            "Path is not a directory: {}",
            "路径不是目录：{}",
            path.display()
        )
        .into()),
        Err(error) if error.kind() == io::ErrorKind::NotFound => Ok(false),
        Err(error) => Err(error.into()),
    }
}

fn directory_size(path: &Path) -> Result<u64> {
    let mut total = 0u64;
    let mut pending = vec![path.to_path_buf()];
    while let Some(path) = pending.pop() {
        let metadata = fs::symlink_metadata(&path)?;
        if metadata.file_attributes() & FILE_ATTRIBUTE_REPARSE_POINT != 0 {
            return Err(format_message!(
                "Unsupported symlink, junction or reparse point: {}",
                "不支持符号链接、目录联接或重解析点：{}",
                path.display()
            )
            .into());
        }
        if metadata.is_dir() {
            for entry in fs::read_dir(&path)? {
                pending.push(entry?.path());
            }
        } else {
            total = total.saturating_add(metadata.len());
        }
    }
    Ok(total)
}

fn global_uses(tool: &str, install: &tools::Installation) -> Result<bool> {
    for (selected, value) in crate::user_env::list_selections()? {
        if selected != tool {
            continue;
        }
        // Compare the version directory even if a custom tool's entry has moved.
        for (home, _) in crate::user_env::selection_homes(tool, &value) {
            if install
                .home
                .to_str()
                .zip(home.to_str())
                .is_some_and(|(left, right)| crate::user_env::same_path(left, right))
                || home.canonicalize().is_ok_and(|path| {
                    install
                        .home
                        .canonicalize()
                        .is_ok_and(|expected| path == expected)
                })
            {
                return Ok(true);
            }
        }
    }
    Ok(false)
}

fn global_default_error(tool: &str, version: &str) -> String {
    format_message!(
        "{tool}@{version} is the global default. Clear it with `cart unuse -g {tool}` or switch to another version first.",
        "{tool}@{version} 是全局默认版本。请先运行 `cart unuse -g {tool}` 撤销全局默认，或切换到其他版本。"
    )
}

pub fn remove(root: &Path, preview: &UninstallPreview) -> Result<Removal> {
    remove_with(root, preview, |tool, install| global_uses(tool, install))
}

fn remove_with(
    root: &Path,
    preview: &UninstallPreview,
    is_global: impl FnOnce(&str, &tools::Installation) -> Result<bool>,
) -> Result<Removal> {
    let tool = validate_tool(&preview.tool)?;
    if tool != preview.tool {
        return Err(usage().into());
    }
    validate_version(&preview.version)?;
    let expected = root.join(&tool).join(&preview.version);
    if preview.home != expected {
        return Err(choose(
            "The installation folder changed. Refresh and try again.",
            "安装目录已变化，请刷新后重试。",
        )
        .into());
    }
    tools::check_root(root)?;
    let cache = root.join(".cart-downloads");
    fs::create_dir_all(&cache)?;
    let _cache = crate::downloads::guard_path(&cache)?;
    let _lock = crate::downloads::lock_installation(&cache, &tool, &preview.version)?;
    let version = &preview.version;
    let mut pending = pending_removals(&cache, &tool, version)?;
    if preview.cleanup_only {
        if directory_exists(&expected)? {
            return Err(choose(
                "The version was installed again. Review a new uninstall plan before continuing.",
                "该版本已重新安装，请重新查看卸载计划后再继续。",
            )
            .into());
        }
        if tools::PROMOTED_TOOLS.contains(&tool.as_str()) {
            let _rules = crate::project_lock::acquire_rules(root)?;
            if let Some(backup) = retired_migration_backup(root, &tool, version)? {
                let _tool_dir = crate::downloads::guard_path(&root.join(&tool))?;
                let staged = trash_path(&cache, &tool, version);
                crate::downloads::rename_directory(&backup, &staged)?;
                pending.push(staged);
            }
        }
    } else {
        // Match the lock order used when setting a global default.
        let _environment = crate::user_env::lock_updates()?;
        let _rules = crate::project_lock::acquire_rules(root)?;
        let tool_dir = root.join(&tool);
        let _tool_dir = crate::downloads::guard_path(&tool_dir)?;
        let inventory = tools::discover_tool(root, &tool)?;
        let install = tools::exact(&inventory, &tool, version)?;
        check_managed_dir(root, &tool, version, &install.home)?;
        if preview.global_default || is_global(&tool, install)? {
            return Err(global_default_error(&tool, version).into());
        }
        stage_removal(&tool_dir, &cache, &tool, version, &expected, &mut pending)?;
    }

    let mut warnings = Vec::new();
    if let Err(error) = crate::daemon::refresh_inventory(root) {
        warnings.push(format_message!(
            "Could not refresh the background inventory: {error}",
            "无法刷新后台工具清单：{error}"
        ));
    }
    for folder in pending {
        let failed = remove_tree(&folder);
        if !failed.is_empty() {
            let mut message = format_message!(
                "Cleanup incomplete at {}. Close programs using those files and run `cart uninstall {tool}@{version}` again before reinstalling.",
                "{} 中仍有文件未清理。请关闭占用程序，并在重新安装前再次运行 `cart uninstall {tool}@{version}`。",
                folder.display()
            );
            for (path, error) in failed {
                message.push_str(&format!("\n  {} ({error})", path.display()));
            }
            warnings.push(message);
        }
    }
    let warning = (!warnings.is_empty()).then(|| warnings.join("\n"));
    Ok(Removal { warning })
}

fn retired_migration_backup(root: &Path, tool: &str, version: &str) -> Result<Option<PathBuf>> {
    if !tools::PROMOTED_TOOLS.contains(&tool) {
        return Ok(None);
    }
    let backup = crate::builtin_migration::backup_path(&root.join(tool), version);
    if directory_exists(&backup)? && !crate::builtin_migration::still_legacy(root, tool)? {
        return Ok(Some(backup));
    }
    Ok(None)
}

fn stage_removal(
    tool_dir: &Path,
    cache: &Path,
    tool: &str,
    version: &str,
    home: &Path,
    pending: &mut Vec<PathBuf>,
) -> Result<()> {
    use crate::downloads::{backup_path, rename_directory};

    let mut backups = vec![backup_path(tool_dir, version)];
    if tools::PROMOTED_TOOLS.contains(&tool) {
        backups.push(crate::builtin_migration::backup_path(tool_dir, version));
    }
    let mut staged_backups = Vec::new();
    let trash = trash_path(cache, tool, version);
    let stage = || -> Result<()> {
        // Retire the backups before moving the installed version.
        for backup in backups {
            if directory_exists(&backup)? {
                let staged = trash_path(cache, tool, version);
                rename_directory(&backup, &staged)?;
                staged_backups.push((backup, staged));
            }
        }
        rename_directory(home, &trash)?;
        Ok(())
    };
    if let Err(error) = stage() {
        let mut message = format_message!(
            "Could not remove {}: {error}. Close programs using this version and try again.",
            "无法卸载 {}：{error}。请关闭正在使用此版本的程序后重试。",
            home.display()
        );
        for (backup, staged) in staged_backups.into_iter().rev() {
            if let Err(restore) = rename_directory(&staged, &backup) {
                message.push_str(&format_message!(
                    "\nCould not restore the installation backup from {}: {restore}",
                    "\n无法从 {} 恢复安装备份：{restore}",
                    staged.display()
                ));
            }
        }
        return Err(message.into());
    }
    pending.extend(staged_backups.into_iter().map(|(_, staged)| staged));
    pending.push(trash);
    Ok(())
}

fn trash_prefix(tool: &str, version: &str) -> String {
    format!(".uninstall-{tool}-{version}-")
}

fn pending_removals(cache: &Path, tool: &str, version: &str) -> Result<Vec<PathBuf>> {
    if !directory_exists(cache)? {
        return Ok(Vec::new());
    }
    let prefix = trash_prefix(tool, version);
    let mut paths = Vec::new();
    for entry in fs::read_dir(cache)? {
        let entry = entry?;
        let name = entry.file_name();
        if name
            .to_str()
            .and_then(|name| name.strip_prefix(&prefix))
            .and_then(|suffix| suffix.split_once('-'))
            .is_some_and(|(pid, id)| pid.parse::<u32>().is_ok() && id.parse::<u64>().is_ok())
            && entry.file_type()?.is_dir()
        {
            paths.push(entry.path());
        }
    }
    Ok(paths)
}

fn trash_path(cache: &Path, tool: &str, version: &str) -> PathBuf {
    static NEXT: AtomicU64 = AtomicU64::new(0);
    let prefix = trash_prefix(tool, version);
    loop {
        let id = NEXT.fetch_add(1, Ordering::Relaxed);
        let path = cache.join(format!("{prefix}{}-{id}", std::process::id()));
        if !path.exists() {
            return path;
        }
    }
}

fn remove_tree(root: &Path) -> Vec<(PathBuf, io::Error)> {
    let mut failed = Vec::new();
    let mut pending = vec![(root.to_path_buf(), None::<File>)];
    while let Some((path, guard)) = pending.pop() {
        if let Some(guard) = guard {
            drop(guard);
            if let Err(error) = fs::remove_dir(&path)
                && error.kind() != io::ErrorKind::NotFound
            {
                failed.push((path, error));
            }
            continue;
        }
        let metadata = match fs::symlink_metadata(&path) {
            Ok(metadata) => metadata,
            Err(error) if error.kind() == io::ErrorKind::NotFound => continue,
            Err(error) => {
                failed.push((path, error));
                continue;
            }
        };
        if metadata.file_attributes() & FILE_ATTRIBUTE_REPARSE_POINT != 0 {
            failed.push((
                path,
                io::Error::other(choose(
                    "Refusing to remove a symlink, junction or reparse point.",
                    "拒绝删除符号链接、目录联接或重解析点。",
                )),
            ));
            continue;
        }
        if metadata.is_dir() {
            match crate::downloads::guard_path(&path)
                .and_then(|guard| Ok((guard, fs::read_dir(&path)?)))
            {
                Ok((guard, entries)) => {
                    pending.push((path.clone(), Some(guard)));
                    for entry in entries {
                        match entry {
                            Ok(entry) => pending.push((entry.path(), None)),
                            Err(error) => failed.push((path.clone(), error)),
                        }
                    }
                }
                Err(error) => failed.push((path, error)),
            }
        } else if let Err(error) = fs::remove_file(&path)
            && error.kind() != io::ErrorKind::NotFound
        {
            failed.push((path, error));
        }
    }
    failed
}

pub fn format_size(bytes: u64) -> String {
    const MIB: f64 = 1024.0 * 1024.0;
    if bytes >= 1024 * 1024 {
        format!("{:.1} MiB", bytes as f64 / MIB)
    } else if bytes >= 1024 {
        format!("{:.1} KiB", bytes as f64 / 1024.0)
    } else {
        format!("{bytes} B")
    }
}

pub fn run(raw: &str, yes: bool) -> Result<()> {
    let (tool, version) = parse_target(raw)?;
    let root = crate::install_root()?;
    let directory = std::env::current_dir().ok();
    let preview = preview(&root, &tool, &version, directory.as_deref())?;
    if preview.global_default {
        return Err(global_default_error(&preview.tool, &preview.version).into());
    }
    if !yes && !crate::downloads::interactive() {
        return Err(choose(
            "Uninstalling requires an interactive terminal. Use --yes to confirm.",
            "卸载需要在交互终端确认。可使用 --yes 直接确认。",
        )
        .into());
    }
    println!(
        "{} {}@{}\t{}",
        if preview.cleanup_only {
            choose("Retry uninstall cleanup", "重试卸载清理")
        } else {
            choose("Uninstall", "卸载")
        },
        preview.tool,
        preview.version,
        preview.home.display()
    );
    if !preview.cleanup_only {
        println!("{} {}", choose("Size", "大小"), preview.size_label());
    }
    if !preview.references.is_empty() {
        println!(
            "{}",
            format_message!(
                "Referenced by {} project(s):",
                "被 {} 个项目引用：",
                preview.references.len()
            )
        );
        for path in &preview.references {
            println!("  {}", path.display());
        }
        println!(
            "{}",
            choose(
                "These project files will point to a missing version after uninstalling.",
                "卸载后这些项目配置将指向缺失的版本。"
            )
        );
    }
    if !preview.unreadable.is_empty() {
        println!(
            "{}",
            format_message!(
                "Could not verify {} project(s):",
                "无法确认 {} 个项目是否引用该版本：",
                preview.unreadable.len()
            )
        );
        for path in &preview.unreadable {
            println!("  {}", path.display());
        }
    }
    if !preview.reference_errors.is_empty() {
        println!(
            "{}",
            choose(
                "Project reference check is incomplete:",
                "项目引用检查未完成："
            )
        );
        for error in &preview.reference_errors {
            println!("  {error}");
        }
    }
    if !yes {
        let prompt = if preview.cleanup_only {
            choose("Retry uninstall cleanup?", "确认重试卸载清理？").to_owned()
        } else if preview.references.is_empty()
            && preview.unreadable.is_empty()
            && preview.reference_errors.is_empty()
        {
            format_message!(
                "Uninstall {}@{}?",
                "确认卸载 {}@{}？",
                preview.tool,
                preview.version
            )
        } else {
            choose(
                "This version is still referenced or its references could not be verified. Uninstall anyway?",
                "该版本仍被引用或无法确认引用情况，仍要卸载吗？",
            )
            .to_owned()
        };
        if !crate::downloads::confirm(&prompt)? {
            return Err(choose("Uninstall cancelled.", "已取消卸载。").into());
        }
    }
    let removal = remove(&root, &preview)?;
    println!(
        "{} {}@{}\t{}",
        if preview.cleanup_only {
            choose("Retried uninstall cleanup for", "已重试卸载清理")
        } else {
            choose("Uninstalled", "已卸载")
        },
        preview.tool,
        preview.version,
        preview.home.display()
    );
    if let Some(warning) = removal.warning {
        eprintln!("{warning}");
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    struct Temp(PathBuf);

    impl Temp {
        fn new() -> Self {
            static NEXT: AtomicU64 = AtomicU64::new(0);
            let path = Path::new(env!("CARGO_MANIFEST_DIR"))
                .join("target")
                .join(format!(
                    "uninstall-test-{}-{}",
                    std::process::id(),
                    NEXT.fetch_add(1, Ordering::Relaxed)
                ));
            let _ = fs::remove_dir_all(&path);
            fs::create_dir_all(&path).unwrap();
            Self(path)
        }
    }

    impl Drop for Temp {
        fn drop(&mut self) {
            let _ = fs::remove_dir_all(&self.0);
        }
    }

    fn install(root: &Path, version: &str) -> PathBuf {
        let home = root.join("java").join(version);
        let exe = home.join("bin/java.exe");
        fs::create_dir_all(exe.parent().unwrap()).unwrap();
        fs::write(exe, b"fixture").unwrap();
        home
    }

    fn preview_for_test(
        root: &Path,
        version: &str,
        candidates: Candidates,
        global_default: bool,
    ) -> UninstallPreview {
        let inventory = tools::discover_tool(root, "java").unwrap();
        let install = tools::exact(&inventory, "java", version).unwrap();
        build_preview(root, "java", version, install, candidates, global_default).unwrap()
    }

    #[test]
    fn preview_reports_confirmed_references_and_unreadable_projects() {
        let temp = Temp::new();
        let root = &temp.0;
        install(root, "21.0.2");
        let project = root.join("projects/good");
        let other = root.join("projects/other");
        let invalid = root.join("projects/invalid");
        let missing = root.join("projects/missing");
        fs::create_dir_all(&project).unwrap();
        fs::create_dir_all(&other).unwrap();
        fs::create_dir_all(&invalid).unwrap();
        fs::write(
            project.join("cart.toml"),
            "[tools]\njava = { version = \"21.0.2\" }\n",
        )
        .unwrap();
        fs::write(
            other.join("cart.toml"),
            "[tools]\njava = { version = \"25.0.2\" }\n",
        )
        .unwrap();
        fs::write(invalid.join("cart.toml"), "[invalid").unwrap();
        let mut candidates = Candidates::default();
        candidates.add(project.join("cart.toml"), false);
        candidates.add(other.join("cart.toml"), false);
        candidates.add(invalid.join("cart.toml"), false);
        candidates.add(missing.join("cart.toml"), false);
        candidates.add(root.join("projects/optional/cart.toml"), true);
        let preview = preview_for_test(root, "21.0.2", candidates, false);
        assert_eq!(preview.references, [project.join("cart.toml")]);
        let mut expected_unreadable = vec![invalid.join("cart.toml"), missing.join("cart.toml")];
        expected_unreadable.sort();
        assert_eq!(preview.unreadable, expected_unreadable);
        assert!(preview.bytes > 0);
        assert!(preview.size_label().ends_with("B"));
    }

    #[test]
    fn preview_requires_the_exact_installed_version() {
        let temp = Temp::new();
        let root = &temp.0;
        install(root, "21.0.2");
        let error = preview(root, "java", "21", None).err().unwrap().to_string();
        assert!(error.contains("21"), "{error}");
        assert!(preview(root, "java", "21.0.2", None).is_ok());
    }

    #[test]
    fn remove_deletes_only_the_target_version() {
        let temp = Temp::new();
        let root = &temp.0;
        let target = install(root, "21.0.2");
        let sibling = install(root, "25.0.2");
        fs::write(root.join("tools.toml"), "").unwrap();
        let preview = preview_for_test(root, "21.0.2", Candidates::default(), false);
        remove_with(root, &preview, |_, _| Ok(false)).unwrap();
        assert!(!target.exists());
        assert!(sibling.join("bin/java.exe").is_file());
        assert!(root.join("tools.toml").is_file());
        let leftovers: Vec<_> = fs::read_dir(root.join(".cart-downloads"))
            .unwrap()
            .map(|entry| entry.unwrap().file_name().to_string_lossy().into_owned())
            .filter(|name| name.starts_with(".uninstall-"))
            .collect();
        assert!(leftovers.is_empty(), "{leftovers:?}");
    }

    #[test]
    fn global_default_blocks_removal() {
        let temp = Temp::new();
        let root = &temp.0;
        let target = install(root, "21.0.2");
        let preview = preview_for_test(root, "21.0.2", Candidates::default(), false);
        let error = remove_with(root, &preview, |_, _| Ok(true))
            .err()
            .unwrap()
            .to_string();
        assert!(error.contains("global default"), "{error}");
        assert!(target.join("bin/java.exe").is_file());
        remove_with(root, &preview, |_, _| Ok(false)).unwrap();
        assert!(!target.exists());
    }

    #[test]
    fn uninstall_rechecks_the_default_after_a_concurrent_update() {
        use std::sync::{Arc, atomic::AtomicBool, mpsc};
        use std::time::Duration;

        let temp = Temp::new();
        let root = temp.0.clone();
        let target = install(&root, "21.0.2");
        let preview = preview_for_test(&root, "21.0.2", Candidates::default(), false);
        let setting_default = crate::user_env::lock_updates().unwrap();
        let selected = Arc::new(AtomicBool::new(false));
        let (started, worker_started) = mpsc::channel();
        let (checked, check_finished) = mpsc::channel();
        let worker = {
            let selected = selected.clone();
            std::thread::spawn(move || {
                started.send(()).unwrap();
                remove_with(&root, &preview, |_, _| {
                    checked.send(()).unwrap();
                    Ok(selected.load(Ordering::Relaxed))
                })
                .map(|_| ())
                .map_err(|error| error.to_string())
            })
        };
        worker_started.recv_timeout(Duration::from_secs(2)).unwrap();
        let during_update = check_finished.recv_timeout(Duration::from_millis(200));
        selected.store(true, Ordering::Relaxed);
        drop(setting_default);

        let error = worker.join().unwrap().unwrap_err();
        assert_eq!(during_update, Err(mpsc::RecvTimeoutError::Timeout));
        assert!(error.contains("global default"), "{error}");
        assert!(target.join("bin/java.exe").is_file());
    }

    #[test]
    fn locked_file_failure_keeps_the_version_for_retry() {
        use std::os::windows::fs::OpenOptionsExt;

        let temp = Temp::new();
        let root = &temp.0;
        let target = install(root, "21.0.2");
        let backup = crate::downloads::backup_path(&root.join("java"), "21.0.2");
        fs::create_dir(&backup).unwrap();
        let exe = target.join("bin/java.exe");
        let held = fs::OpenOptions::new()
            .read(true)
            .share_mode(0)
            .open(&exe)
            .unwrap();
        let preview = preview_for_test(root, "21.0.2", Candidates::default(), false);
        let error = remove_with(root, &preview, |_, _| Ok(false))
            .err()
            .expect("a running executable must block uninstall");
        let message = error.to_string();
        assert!(message.contains("21.0.2"), "{message}");
        assert!(target.join("bin/java.exe").is_file());
        assert!(backup.is_dir());
        drop(held);
        remove_with(root, &preview, |_, _| Ok(false)).unwrap();
        assert!(!target.exists());
    }

    #[test]
    fn uninstall_removes_deeply_nested_version_folders() {
        let temp = Temp::new();
        let root = &temp.0;
        let target = install(root, "21.0.2");
        let mut deep = target.clone();
        for _ in 0..525 {
            deep.push("a");
            fs::create_dir(&deep).unwrap();
        }
        fs::write(deep.join("fixture.txt"), b"fixture").unwrap();

        let preview = preview_for_test(root, "21.0.2", Candidates::default(), false);
        let removal = remove_with(root, &preview, |_, _| Ok(false)).unwrap();
        assert!(!target.exists());
        let pending = pending_removals(&root.join(".cart-downloads"), "java", "21.0.2").unwrap();
        assert!(pending.is_empty(), "{:?}", removal.warning);
    }

    #[test]
    fn remove_tree_lists_paths_it_cannot_delete() {
        use std::os::windows::fs::OpenOptionsExt;

        let temp = Temp::new();
        let root = &temp.0;
        let file = root.join("locked.txt");
        fs::write(&file, b"fixture").unwrap();
        let held = fs::OpenOptions::new()
            .read(true)
            .share_mode(0)
            .open(&file)
            .unwrap();
        let failed = remove_tree(root);
        drop(held);
        assert!(failed.iter().any(|(path, _)| path == &file), "{failed:?}");
        fs::remove_dir_all(root).unwrap();
    }
}
