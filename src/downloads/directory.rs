use super::{
    InstallOutcome, Reporter, archive,
    gui_task::{Event, Stage},
};
use crate::{Result, choose, format_message, tools};
use std::{
    fs::{self, File, OpenOptions},
    io::{self, Read, Write},
    os::windows::fs::{MetadataExt, OpenOptionsExt},
    path::{Path, PathBuf},
};
use windows_sys::Win32::Storage::FileSystem::{
    FILE_ATTRIBUTE_REPARSE_POINT, FILE_FLAG_BACKUP_SEMANTICS, FILE_FLAG_OPEN_REPARSE_POINT,
    FILE_SHARE_READ, FILE_SHARE_WRITE,
};

fn check(path: &Path) -> Result<()> {
    if fs::symlink_metadata(path)?.file_attributes() & FILE_ATTRIBUTE_REPARSE_POINT != 0 {
        return Err(format_message!(
            "Unsupported symlink, junction or reparse point: {}",
            "不支持符号链接、目录联接或重解析点：{}",
            path.display()
        )
        .into());
    }
    Ok(())
}

// Deny renames while walking a directory, and inspect the opened object itself.
pub(crate) fn guard(path: &Path) -> io::Result<File> {
    let file = OpenOptions::new()
        .read(true)
        .share_mode(FILE_SHARE_READ | FILE_SHARE_WRITE)
        .custom_flags(FILE_FLAG_BACKUP_SEMANTICS | FILE_FLAG_OPEN_REPARSE_POINT)
        .open(path)?;
    if file.metadata()?.file_attributes() & FILE_ATTRIBUTE_REPARSE_POINT != 0 {
        return Err(io::Error::other(format_message!(
            "Unsupported symlink, junction or reparse point: {}",
            "不支持符号链接、目录联接或重解析点：{}",
            path.display()
        )));
    }
    Ok(file)
}

fn check_rule(root: &Path, tool: &str, version: &str, exe: &Path) -> Result<()> {
    if tools::version_parts(version).is_none() {
        return Err(choose(
            "Enter a version with one to four numeric parts.",
            "请输入 1 至 4 段数字版本号。",
        )
        .into());
    }
    let rules = tools::load_rules(root)?;
    if (super::supports(tool) && !rules.legacy_builtins.contains(tool))
        || !rules.effective.get(tool).is_some_and(|rule| rule.exe == exe)
    {
        return Err(choose(
            "Custom tool rules changed. Refresh and try again.",
            "自定义工具规则已变化，请刷新后重试。",
        )
        .into());
    }
    Ok(())
}

pub(super) fn validate(
    root: &Path,
    tool: &str,
    version: &str,
    source: &Path,
    exe: &Path,
) -> Result<()> {
    check_rule(root, tool, version, exe)?;
    if !source.is_absolute() || !source.is_dir() {
        return Err(choose(
            "Enter the full path to the extracted folder.",
            "请输入已解压目录的绝对路径。",
        )
        .into());
    }
    for parent in source.ancestors() {
        check(parent)?
    }
    let source = source.canonicalize()?;
    let root = root.canonicalize()?;
    let dir = root.join(tool);
    let mut paths = vec![
        dir.clone(),
        root.join(".cart-downloads"),
        dir.join(version),
        archive::backup_path(&dir, version),
        dir.join(format!(".cart-stage-{version}")),
    ];
    for (i, path) in paths.iter_mut().enumerate() {
        match fs::symlink_metadata(&path) {
            Ok(_) => {
                check(path)?;
                *path = path.canonicalize()?;
            }
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => {}
            Err(e) => return Err(e.into()),
        }
        let lower = |p: &Path| PathBuf::from(p.to_string_lossy().to_lowercase());
        if lower(path).starts_with(lower(&source))
            || (i != 0 && lower(&source).starts_with(lower(path)))
        {
            return Err(choose(
                "Source overlaps the installation, backup or staging folder.",
                "源目录与安装目录、备份或暂存目录重叠。",
            )
            .into());
        }
    }
    let entry = source.join(exe);
    if !entry.is_file() {
        return Err(format_message!(
            "Entry file not found: {}",
            "找不到入口文件 {}",
            exe.display()
        )
        .into());
    }
    for p in entry.ancestors().take_while(|p| *p != source) {
        check(p)?
    }
    if !entry.canonicalize()?.starts_with(source) {
        return Err(choose(
            "Entry file is outside the source folder.",
            "入口文件超出源目录。",
        )
        .into());
    }
    Ok(())
}

fn copy_tree(
    source: &Path,
    target: &Path,
    reporter: Reporter,
    done: &mut u64,
    buffer: &mut [u8],
) -> Result<()> {
    // Bound recursion even on extended-length Win32 paths.
    if source.components().count() > 512 {
        return Err(choose("Source folder is nested too deeply.", "源目录层级过深。").into());
    }
    let _directory = guard(source)?;
    let _target = guard(target)?;
    for entry in fs::read_dir(source)? {
        reporter.checkpoint()?;
        let entry = entry?;
        let src = entry.path();
        let dst = target.join(entry.file_name());
        check(&src)?;
        if entry.file_type()?.is_dir() {
            fs::create_dir(&dst)?;
            copy_tree(&src, &dst, reporter, done, buffer)?;
        } else {
            let mut input = guard(&src)?;
            let length = input.metadata()?.len();
            let mut output = File::create_new(dst)?;
            let mut copied = 0;
            while copied < length {
                reporter.checkpoint()?;
                let n = input.read(buffer)?;
                if n == 0 {
                    return Err(choose(
                        "Source file changed during copying.",
                        "复制时源文件已变化。",
                    )
                    .into());
                }
                output.write_all(&buffer[..n])?;
                copied += n as u64;
                *done += n as u64;
                if let Some(task) = reporter.task {
                    task.emit(Event::Progress {
                        done: *done,
                        total: None,
                    })?;
                }
            }
            if copied != length || input.metadata()?.len() != length {
                return Err(choose(
                    "Source file changed during copying.",
                    "复制时源文件已变化。",
                )
                .into());
            }
        }
    }
    Ok(())
}

pub(super) fn import(
    root: &Path,
    tool: &str,
    version: &str,
    source: &Path,
    exe: &Path,
    replace: bool,
    reporter: Reporter,
) -> Result<InstallOutcome> {
    reporter.phase(Stage::Preparing)?;
    validate(root, tool, version, source, exe)?;
    let source = source.canonicalize()?;
    let source = source.as_path();
    let destination = root.join(tool).join(version);
    let canonical_root = root.canonicalize()?;
    let root = canonical_root.as_path();
    let cache = root.join(".cart-downloads");
    let dir = root.join(tool);
    fs::create_dir_all(&cache)?;
    fs::create_dir_all(&dir)?;
    let _cache = guard(&cache)?;
    let _directory = guard(&dir)?;
    let _lock = archive::lock_installation(&cache, tool, version)?;
    let path = dir.join(version);
    let backup = archive::backup_path(&dir, version);
    validate(root, tool, version, source, exe)?;
    archive::recover(&path, &backup).map_err(|e| {
        format_message!(
            "Cannot restore backup {}: {e}",
            "恢复备份 {} 失败：{e}",
            backup.display()
        )
    })?;
    let existing = archive::installation_exists(&path)?;
    if existing && !replace {
        return Err(choose(
            "Version already installed. Confirm replacement again.",
            "版本已存在，请重新确认覆盖。",
        )
        .into());
    }
    let stamp = if existing {
        Some(fs::metadata(&path)?.creation_time())
    } else {
        None
    };
    // Only remove staging data created by this request.
    let stage = dir.join(format!(".cart-stage-{version}-{}", std::process::id()));
    fs::create_dir(&stage)?;
    let result = (|| -> Result<InstallOutcome> {
        reporter.phase(Stage::Copy)?;
        copy_tree(source, &stage, reporter, &mut 0, &mut vec![0; 512 * 1024])?;
        if !stage.join(exe).is_file() {
            return Err(choose("Entry file missing after copying.", "复制后入口文件缺失。").into());
        }
        if existing
            && !reporter
                .task
                .ok_or(choose("Confirm replacement to continue.", "需要确认覆盖。"))?
                .confirm_replace(&destination)?
        {
            return Ok(InstallOutcome::Cancelled);
        }
        let _rules = crate::project_lock::acquire_rules(root)?;
        validate(root, tool, version, source, exe)?;
        if archive::installation_exists(&path)? != existing
            || existing && Some(fs::metadata(&path)?.creation_time()) != stamp
        {
            return Err(choose(
                "Destination changed. Import again.",
                "目标目录已变化，请重新导入。",
            )
            .into());
        }
        check(&stage)?;
        if !stage.join(exe).is_file()
            || !stage
                .join(exe)
                .canonicalize()?
                .starts_with(stage.canonicalize()?)
        {
            return Err(choose(
                "Staging folder or entry file changed before installation finished.",
                "提交前暂存目录或入口文件已变化。",
            )
            .into());
        }
        reporter.phase(Stage::Commit)?;
        archive::publish(&stage, &path, &backup, existing)?;
        if existing && let Err(e) = fs::remove_dir_all(&backup) {
            reporter.warning(format_message!(
                "Cannot clean up backup {}: {e}",
                "清理备份 {} 失败：{e}",
                backup.display()
            ))
        }
        Ok(InstallOutcome::Installed)
    })();
    if matches!(result, Ok(InstallOutcome::Installed)) {
        if let Err(e) = crate::daemon::refresh_inventory(root) {
            reporter.warning(format_message!(
                "Background refresh failed: {e}",
                "后台刷新失败：{e}"
            ))
        }
    } else if stage.exists() {
        let _ = fs::remove_dir_all(&stage);
    }
    result
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn failed_publish_restores_original() {
        let dir = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
            .join(format!("target/dir-restore-{}", std::process::id()));
        let old = dir.join("1");
        fs::create_dir_all(&old).unwrap();
        fs::write(old.join("old"), "original").unwrap();
        assert!(archive::publish(&dir.join("missing"), &old, &dir.join("backup"), true).is_err());
        assert_eq!(fs::read_to_string(old.join("old")).unwrap(), "original");
        fs::remove_dir_all(dir).unwrap();
    }
}
