use super::gui_task::Stage;
use super::{ChecksumKind, InstallMode, PackageFormat, Reporter, confirm, interactive};
use crate::{Result, choose, doctor, tools};
use std::fs::{self, File, OpenOptions};
use std::io::{self, Write};
use std::path::{Component, Path, PathBuf};
use std::time::{Duration, Instant};

pub(super) struct Destination<'a> {
    root: &'a Path,
    tool: &'a str,
    version: String,
    path: PathBuf,
    stage: PathBuf,
    backup: PathBuf,
    pub(super) existing: bool,
    _lock: File,
}

pub(super) enum Preparation<'a> {
    Ready(Destination<'a>),
    Existing,
    Cancelled,
}

impl<'a> Destination<'a> {
    pub(super) fn prepare(
        root: &'a Path,
        tool: &'a str,
        version: &str,
        mode: InstallMode,
        confirmed_replacement: Option<bool>,
        reporter: Reporter,
    ) -> Result<Preparation<'a>> {
        reporter.phase(Stage::Preparing)?;
        let cache = root.join(".cart-downloads");
        let tool_dir = root.join(tool);
        fs::create_dir_all(&cache)?;
        fs::create_dir_all(&tool_dir)?;
        let lock = lock_installation(&cache, tool, version)?;
        let path = tool_dir.join(version);
        let regular_backup = backup_path(&tool_dir, version);
        let migration_backup = crate::builtin_migration::backup_path(&tool_dir, version);
        let stage = tool_dir.join(format!(".cart-stage-{version}"));
        recover(&path, &regular_backup)?;
        let has_migration_backup =
            tools::PROMOTED_TOOLS.contains(&tool) && migration_backup.try_exists()?;
        let rules_lock = has_migration_backup
            .then(|| crate::project_lock::acquire_rules(root))
            .transpose()?;
        let interrupted = has_migration_backup && crate::builtin_migration::still_legacy(root, tool)?;
        if interrupted {
            // The rule has not switched. Restore the old directory from an interrupted install.
            if installation_exists(&path)? {
                remove_directory(&stage)?;
                rename_directory(&path, &stage)?;
            }
            rename_directory(&migration_backup, &path)?;
        }
        let existing = installation_exists(&path)?;
        if confirmed_replacement.is_some_and(|expected| expected != existing) {
            return Err(choose(
                "The installation directory changed. Review the replacement again.",
                "安装目录已变化，请重新确认覆盖。",
            )
            .into());
        }
        let replace_approved = confirmed_replacement == Some(true);
        let reinstall = match mode {
            InstallMode::Explicit { reinstall } => reinstall,
            InstallMode::Project if existing => {
                let exe = path.join(&tools::builtin_rules()[tool].exe);
                match exe.metadata() {
                    Ok(metadata) => !metadata.is_file(),
                    Err(error) if error.kind() == io::ErrorKind::NotFound => true,
                    Err(error) => return Err(crate::read_error(&exe, error).into()),
                }
            }
            InstallMode::Project => false,
        };
        if existing && !reinstall && !replace_approved {
            if has_migration_backup
                && !interrupted
                && path.join(&tools::builtin_rules()[tool].exe).is_file()
            {
                let cleanup = || -> io::Result<()> {
                    let _directory = super::guard_path(&tool_dir)?;
                    if crate::gui_service::settings::ordinary(&migration_backup, true)? {
                        remove_directory(&migration_backup)?;
                    }
                    Ok(())
                };
                if let Err(error) = cleanup() {
                    warn_cleanup(&migration_backup, error, reporter);
                }
            }
            if !reporter.quiet_stdout {
                let instruction = choose(
                    "already exists. Use --reinstall to replace it.",
                    "已存在。可使用 --reinstall 重新安装。",
                );
                reporter.stdout(format!("{tool}@{version} {instruction}"));
            }
            return Ok(Preparation::Existing);
        }
        drop(rules_lock);
        if existing && !replace_approved {
            let approved = if let Some(task) = reporter.task {
                task.confirm_replace(&path)?
            } else {
                if !interactive() {
                    return Err(choose(
                        "Reinstall requires an interactive terminal",
                        "重新安装需要交互式终端确认",
                    )
                    .into());
                }
                confirm(&format!(
                    "{} {}",
                    choose("Replace", "是否替换"),
                    path.display()
                ))?
            };

            if !approved {
                reporter.stdout(choose("Reinstall cancelled.", "已取消重新安装。"));
                return Ok(Preparation::Cancelled);
            }
        }
        Ok(Preparation::Ready(Self {
            root,
            tool,
            version: version.to_owned(),
            path,
            backup: if confirmed_replacement.is_some() {
                migration_backup
            } else {
                regular_backup
            },
            existing,
            _lock: lock,
            stage,
        }))
    }

    pub(super) fn finish(
        &self,
        archive: File,
        format: PackageFormat,
        (kind, digest): (ChecksumKind, &str),
        probe: bool,
        migration: Option<&crate::builtin_migration::Migration>,
        reporter: Reporter,
    ) -> Result<()> {
        reporter.phase(Stage::Extract)?;
        let rules = tools::builtin_rules();
        let rule = rules.get(self.tool).ok_or_else(|| {
            crate::format_message!(
                "Missing built-in installation rule for {}",
                "缺少 {} 的内置安装规则",
                self.tool
            )
        })?;
        remove_directory(&self.stage)?;
        fs::create_dir(&self.stage)?;
        let result = (|| -> Result<()> {
            unpack(archive, &self.stage, format, reporter)?;
            let home = find_home(&self.stage, &rule.exe)?;
            validate_layout(&home, self.tool, &self.version)?;
            // These launchers need an external JVM. The verified distribution and
            // its versioned runtime JAR can be checked without starting Java.
            if probe && !matches!(self.tool, "maven" | "gradle") {
                reporter.phase(Stage::Probe)?;
                reporter.stage(choose("Checking tool version…", "正在检查工具版本…"));
                doctor::verify(
                    self.tool,
                    &self.version,
                    &rule.installation(home.clone()),
                    reporter.task.is_some(),
                )?;
            }
            let mut record = File::create_new(home.join(kind.record()))?;
            writeln!(record, "{digest}")?;
            record.sync_all()?;
            drop(record);
            reporter.phase(Stage::Commit)?;
            let commit = || publish(&home, &self.path, &self.backup, self.existing);
            if let Some(migration) = migration {
                migration.commit(self.root, commit, || {
                    rename_directory(&self.path, &home)?;
                    if self.existing {
                        rename_directory(&self.backup, &self.path)?;
                    }
                    Ok(())
                })
            } else if tools::PROMOTED_TOOLS.contains(&self.tool) {
                let _rules = crate::project_lock::acquire_rules(self.root)?;
                if crate::builtin_migration::still_legacy(self.root, self.tool)? {
                    return Err(choose(
                        "A custom rule was added. Confirm its replacement before installing.",
                        "已新增自定义规则，请在确认覆盖后重新安装。",
                    )
                    .into());
                }
                commit()
            } else {
                commit()
            }
        })();
        if let Err(error) = result {
            if reporter.task.is_some() {
                // A failed swap may still need its backup for recovery.
                if let Err(cleanup) = remove_directory(&self.stage) {
                    reporter.warning(crate::format_message!(
                        "Cannot clean up temporary folder {}: {cleanup}",
                        "无法清理临时目录 {}：{cleanup}",
                        self.stage.display()
                    ));
                }
                return Err(error);
            }
            return Err(format!(
                "{} ({error}). {} {}",
                choose("Installation failed", "安装失败"),
                choose("Temporary installation directory", "临时安装目录"),
                self.stage.display()
            )
            .into());
        }
        let migration_backup = crate::builtin_migration::backup_path(
            self.path.parent().expect("installation has a tool directory"),
            &self.version,
        );
        let cleanup = [&self.stage, &self.backup].into_iter().chain(
            (tools::PROMOTED_TOOLS.contains(&self.tool) && self.backup != migration_backup)
                .then_some(&migration_backup),
        );
        for path in cleanup {
            if let Err(error) = remove_directory(path) {
                warn_cleanup(path, error, reporter);
            }
        }
        if let Err(error) = crate::daemon::refresh_inventory(self.root) {
            reporter.warning(format!(
                "{} ({error})",
                choose("Could not notify Cart daemon", "无法通知 Cart 后台")
            ));
        }
        let message = format!(
            "{} {}@{}\t{}",
            choose("Installed", "已安装"),
            self.tool,
            self.version,
            self.path.display()
        );
        reporter.stdout(message);
        Ok(())
    }
}

fn warn_cleanup(path: &Path, error: io::Error, reporter: Reporter) {
    reporter.warning(crate::format_message!(
        "Installation cleanup failed at {}: {error}",
        "无法清理安装残留 {}：{error}",
        path.display()
    ));
}

fn validate_layout(home: &Path, tool: &str, version: &str) -> Result<()> {
    let jar = match tool {
        "maven" => "maven-core",
        "gradle" => "gradle-launcher",
        _ => return Ok(()),
    };
    let jar = home.join("lib").join(format!("{jar}-{version}.jar"));
    if !jar.is_file() {
        return Err(crate::format_message!(
            "Distribution is missing {}",
            "发行包缺少 {}",
            jar.display()
        )
        .into());
    }
    Ok(())
}

pub(super) fn lock_installation(cache: &Path, tool: &str, version: &str) -> Result<File> {
    let lock = OpenOptions::new()
        .read(true)
        .write(true)
        .create(true)
        .truncate(false)
        .open(cache.join(format!("{tool}-{version}.lock")))?;
    match lock.try_lock() {
        Ok(()) => Ok(lock),
        Err(std::fs::TryLockError::WouldBlock) => Err(choose(
            "Another Cart process is installing this version. Retry when it finishes.",
            "另一个 Cart 进程正在安装此版本，请等待完成后重试。",
        )
        .into()),
        Err(std::fs::TryLockError::Error(error)) => Err(error.into()),
    }
}

// A handle in a freshly probed directory can briefly prevent a Windows rename.
// Retry only the failed move, keeping the installation lock and any backup intact.
pub(crate) fn rename_directory(source: &Path, target: &Path) -> io::Result<()> {
    let started = Instant::now();
    let mut retries_ms = Vec::new();
    let mut delays = [50, 100, 200, 400, 800].into_iter();
    while let Err(error) = fs::rename(source, target) {
        // ERROR_ACCESS_DENIED, ERROR_SHARING_VIOLATION, ERROR_LOCK_VIOLATION.
        if matches!(error.raw_os_error(), Some(5 | 32 | 33))
            && let Some(delay) = delays.next()
        {
            std::thread::sleep(Duration::from_millis(delay));
            retries_ms.push(started.elapsed().as_millis());
            continue;
        }
        let mut message = crate::format_message!(
            "Could not rename directory {} -> {}: {error}",
            "无法重命名目录 {} -> {}：{error}",
            source.display(),
            target.display(),
        );
        if !retries_ms.is_empty() {
            message.push_str(&crate::format_message!(
                " (retried at {retries_ms:?} ms)",
                "（已在第 {retries_ms:?} 毫秒重试）",
            ));
        }
        return Err(io::Error::new(error.kind(), message));
    }
    Ok(())
}

pub(crate) fn backup_path(tool_dir: &Path, version: &str) -> PathBuf {
    tool_dir.join(format!(".cart-backup-{version}"))
}

pub(super) fn recover(destination: &Path, backup: &Path) -> io::Result<()> {
    if backup.try_exists()? {
        if installation_exists(destination)? {
            remove_directory(backup)?;
        } else {
            rename_directory(backup, destination)?;
        }
    }
    Ok(())
}

pub(super) fn installation_exists(path: &Path) -> io::Result<bool> {
    match fs::symlink_metadata(path) {
        Ok(metadata) if metadata.is_dir() => Ok(true),
        Ok(_) => Err(io::Error::new(
            io::ErrorKind::AlreadyExists,
            format!(
                "{} {}",
                choose(
                    "Expected an installation directory at",
                    "预期安装目录，但该位置已被占用"
                ),
                path.display(),
            ),
        )),
        Err(error) if error.kind() == io::ErrorKind::NotFound => Ok(false),
        Err(error) => Err(error),
    }
}

pub(super) fn publish(
    home: &Path,
    destination: &Path,
    backup: &Path,
    existing: bool,
) -> Result<()> {
    if existing {
        rename_directory(destination, backup).map_err(|error| {
            format!(
                "{} {}: {error}",
                choose(
                    "The existing installation was left unchanged. Close programs using",
                    "原安装未改动。请关闭正在使用以下目录的程序"
                ),
                destination.display()
            )
        })?;
    }
    if let Err(error) = rename_directory(home, destination) {
        if existing && let Err(restore) = rename_directory(backup, destination) {
            return Err(format!(
                "{} {error}; {} {}: {restore}",
                choose("Could not publish:", "无法落位："),
                choose("could not restore backup at", "无法恢复备份"),
                backup.display()
            )
            .into());
        }
        return Err(error.into());
    }
    Ok(())
}

fn remove_directory(path: &Path) -> io::Result<()> {
    match fs::remove_dir_all(path) {
        Err(error) if error.kind() == io::ErrorKind::NotFound => Ok(()),
        result => result,
    }
}

pub(super) fn unpack(
    mut package: File,
    stage: &Path,
    format: PackageFormat,
    reporter: Reporter,
) -> Result<()> {
    match format {
        PackageFormat::Zip => {
            reporter.stage(choose("Extracting ZIP…", "正在解压 ZIP…"));
            extract(package, stage, reporter)?;
        }
        PackageFormat::PnpmExe => {
            reporter.stage(choose("Staging pnpm.exe…", "正在暂存 pnpm.exe…"));
            let mut exe = File::create_new(stage.join("pnpm.exe"))?;
            reporter.copy(&mut package, &mut exe)?;
        }
    }
    Ok(())
}

fn extract(archive: File, stage: &Path, reporter: Reporter) -> Result<()> {
    let mut archive = zip::ZipArchive::new(archive)?;
    for index in 0..archive.len() {
        reporter.checkpoint()?;
        let mut entry = archive.by_index(index)?;
        let relative = entry
            .enclosed_name()
            .filter(|path| {
                !path.as_os_str().is_empty()
                    && path.components().all(|component| match component {
                        Component::Normal(name) => safe_windows_name(&name.to_string_lossy()),
                        _ => false,
                    })
            })
            .filter(|_| !entry.is_symlink())
            .ok_or_else(|| choose("Unsafe ZIP entry", "ZIP 条目路径不安全"))?;
        let path = stage.join(relative);
        if entry.is_dir() {
            fs::create_dir_all(path)?;
        } else {
            fs::create_dir_all(path.parent().expect("entry has parent"))?;
            reporter.copy(&mut entry, &mut File::create_new(path)?)?;
        }
    }
    Ok(())
}

fn safe_windows_name(name: &str) -> bool {
    let stem = name
        .split('.')
        .next()
        .unwrap_or_default()
        .trim_end()
        .to_ascii_uppercase();
    !name.ends_with(['.', ' '])
        && !name.contains([':', '\\'])
        && !matches!(
            stem.as_str(),
            "CON" | "PRN" | "AUX" | "NUL" | "CONIN$" | "CONOUT$"
        )
        && !["COM", "LPT"].iter().any(|prefix| {
            stem.strip_prefix(prefix).is_some_and(|suffix| {
                matches!(
                    suffix,
                    "1" | "2" | "3" | "4" | "5" | "6" | "7" | "8" | "9" | "¹" | "²" | "³"
                )
            })
        })
}

fn find_home(stage: &Path, exe: &Path) -> Result<std::path::PathBuf> {
    let mut candidates = Vec::new();
    if stage.join(exe).is_file() {
        candidates.push(stage.to_owned());
    } else {
        for entry in fs::read_dir(stage)? {
            let entry = entry?;
            if entry.file_type()?.is_dir() && entry.path().join(exe).is_file() {
                candidates.push(entry.path());
            }
        }
    }
    if candidates.len() != 1 {
        return Err(choose(
            "Expected one tool directory in the package",
            "安装包中应有且只有一个工具目录",
        )
        .into());
    }
    Ok(candidates.pop().expect("one tool directory"))
}
