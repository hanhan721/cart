use crate::messages::{chinese, choose};
use crate::{Result, install_root, project_lock, tools};
use std::collections::BTreeMap;
use std::env;
use std::ffi::OsStr;
use std::fs;
use std::io::{self, Write};
use std::os::windows::ffi::OsStrExt;
use std::os::windows::fs::MetadataExt;
use std::path::Path;
use std::sync::atomic::{AtomicU64, Ordering};

const BUILT_INS: [(&str, &str); 4] = [
    ("java.exe", "java"),
    ("go.exe", "go"),
    ("python.exe", "python"),
    ("node.exe", "node"),
];

pub(crate) fn is_setup_shim(tool: &str) -> bool {
    BUILT_INS.iter().any(|(_, id)| *id == tool)
}
const MANIFEST: &str = "setup/cart-shims.json";
const FILE_ATTRIBUTE_REPARSE_POINT: u32 = 0x400;
const SHA256_ALGORITHM: usize = 0x41;
type Digest = [u8; 32];
// Each entry stores its tool and the accepted hashes during an atomic replacement.
type Manifest = BTreeMap<String, (String, Vec<Digest>)>;

#[link(name = "bcrypt")]
unsafe extern "system" {
    fn BCryptHash(
        algorithm: usize,
        secret: *const u8,
        secret_len: u32,
        input: *const u8,
        input_len: u32,
        output: *mut u8,
        output_len: u32,
    ) -> i32;
}

#[link(name = "kernel32")]
unsafe extern "system" {
    fn CompareStringOrdinal(
        first: *const u16,
        first_len: i32,
        second: *const u16,
        second_len: i32,
        ignore_case: i32,
    ) -> i32;
    fn MoveFileExW(from: *const u16, to: *const u16, flags: u32) -> i32;
}

pub fn tool_for(executable: &Path) -> Result<Option<String>> {
    let Some(name) = executable.file_name().and_then(OsStr::to_str) else {
        return Ok(None);
    };
    if let Some((_, tool)) = BUILT_INS
        .iter()
        .find(|(file, _)| name.eq_ignore_ascii_case(file))
    {
        return Ok(Some((*tool).to_owned()));
    }
    if reserved(name) {
        return Ok(None);
    }
    let manifest = read_manifest(&executable.parent().unwrap().join(MANIFEST))?;
    Ok(manifest
        .into_iter()
        .find_map(|(file, (tool, _))| same_name(&file, name).then_some(tool)))
}

pub(crate) fn check_target(name: &str) -> Result<()> {
    let exe = env::current_exe()?;
    let dir = exe.parent().unwrap();
    let manifest = read_manifest(&dir.join(MANIFEST))?;
    let entry = manifest
        .iter()
        .find(|(file, _)| same_name(file, name))
        .map(|(_, entry)| entry);
    let target = dir.join(name);
    if matches!(ownership(&target, entry)?, Ownership::External) {
        return Err(conflict(&target).into());
    }
    Ok(())
}

pub fn refresh() -> Result<()> {
    refresh_root(&install_root()?)
}

pub(crate) fn refresh_root(root: &Path) -> Result<()> {
    let executable = env::current_exe()?;
    let application = executable.parent().expect("executable has a parent");
    tools::check_root(root)?;
    let _rules = project_lock::acquire_rules(root)?;
    let report = tools::load_rules(root)?;
    let desired = desired_shims(report.effective, &executable)?;
    refresh_shims(&executable, application, desired, report.errors.is_empty())?;
    if !report.errors.is_empty() {
        return Err(report
            .errors
            .into_iter()
            .map(|(_, e)| e)
            .collect::<Vec<_>>()
            .join("\n")
            .into());
    }
    Ok(())
}

fn desired_shims(
    rules: BTreeMap<String, tools::Rule>,
    executable: &Path,
) -> Result<BTreeMap<String, String>> {
    let mut desired = BTreeMap::<String, String>::new();
    for (tool, rule) in rules {
        if !rule.shim {
            continue;
        }
        let name = rule
            .exe
            .file_name()
            .and_then(OsStr::to_str)
            .filter(|name| valid_name(name))
            .filter(|name| !same_name(name, &executable.file_name().unwrap().to_string_lossy()))
            .ok_or_else(|| invalid_name(&tool, &rule.exe))?;
        if let Some((_, other)) = desired.iter().find(|(file, _)| same_name(file, name)) {
            return Err(if chinese() {
                format!("tools.toml 中的工具“{other}”和“{tool}”使用同一个启动器“{name}”。")
            } else {
                format!("Tools {other} and {tool} in tools.toml both use the shim {name}.")
            }
            .into());
        }
        desired.insert(name.to_owned(), tool);
    }
    Ok(desired)
}

fn refresh_shims(
    executable: &Path,
    application: &Path,
    desired: BTreeMap<String, String>,
    prune: bool,
) -> Result<()> {
    let _lock = project_lock::acquire_shims(application)?;
    let path = application.join(MANIFEST);
    let mut manifest = read_manifest(&path)?;
    let mut pending = Vec::new();
    for (name, tool) in desired {
        let key = manifest
            .keys()
            .find(|file| same_name(file, &name))
            .cloned()
            .unwrap_or(name);
        let target = application.join(&key);
        let previous = match ownership(&target, manifest.get(&key))? {
            Ownership::Missing => None,
            Ownership::Owned(hash) => Some(hash),
            Ownership::External => return Err(conflict(&target).into()),
        };
        pending.push((key, tool, previous));
    }

    if !pending.is_empty() {
        let image = fs::read(executable)?;
        let hash = sha256(&image)?;
        for (name, tool, previous) in &pending {
            publish(&path, &mut manifest, name, tool, *previous, &image, hash)?;
        }
    }
    // A malformed file cannot prove that a missing entry was intentionally removed.
    if !prune {
        return Ok(());
    }
    let stale = manifest
        .keys()
        .filter(|name| !pending.iter().any(|(current, _, _)| current == *name))
        .cloned()
        .collect::<Vec<_>>();
    if !stale.is_empty() {
        for name in stale {
            remove_owned(application, &name, &manifest)?;
            manifest.remove(&name);
        }
        write_manifest(&path, &manifest)?;
    }
    Ok(())
}

pub(crate) fn status(root: &Path, executable: &Path) -> Result<Vec<String>> {
    let application = executable.parent().expect("executable has a parent");
    let hash = sha256(&fs::read(executable)?)?;
    let manifest = read_manifest(&application.join(MANIFEST))?;
    let mut rows = Vec::new();
    for (name, _) in BUILT_INS {
        let path = application.join(name);
        let expected = (String::new(), vec![hash]);
        let state = match ownership(&path, Some(&expected))? {
            Ownership::Missing => choose("Missing", "缺失"),
            Ownership::Owned(_) => choose("Matches this CLI", "与当前 CLI 一致"),
            Ownership::External => choose(
                "Different CLI or externally managed",
                "与当前 CLI 不一致或由外部管理",
            ),
        };
        rows.push(format!("{name} · {state}"));
    }
    let mut desired = desired_shims(tools::rules(root)?, executable)?;
    for (file, (tool, hashes)) in &manifest {
        let pending = desired
            .iter()
            .find(|(name, _)| same_name(name, file))
            .map(|(name, tool)| (name.clone(), tool.clone()));
        let current = pending.is_some();
        let state = match ownership(&application.join(file), manifest.get(file))? {
            Ownership::Missing => choose("Missing", "缺失"),
            Ownership::External => choose("Externally managed file", "同名文件由外部管理"),
            Ownership::Owned(_) if !current => {
                choose("Rule removed, sync pending", "规则已移除，待同步")
            }
            Ownership::Owned(actual) if actual != hash || !hashes.contains(&hash) => {
                choose("Update pending", "版本待更新")
            }
            Ownership::Owned(_) if pending.as_ref().is_some_and(|(_, name)| name != tool) => {
                choose("Rule sync pending", "规则待同步")
            }
            Ownership::Owned(_) => choose("Matches this CLI", "与当前 CLI 一致"),
        };
        if let Some((name, _)) = pending {
            desired.remove(&name);
        }
        rows.push(format!("{file} · {state}"));
    }
    for file in desired.keys() {
        let state = match ownership(&application.join(file), None)? {
            Ownership::Missing => choose("Pending creation", "待生成"),
            _ => choose("Externally managed file", "同名文件由外部管理"),
        };
        rows.push(format!("{file} · {state}"));
    }
    Ok(rows)
}

pub fn maintain(remove: bool) -> Result<()> {
    let executable = env::current_exe()?;
    let application = executable.parent().expect("executable has a parent");
    let _lock = project_lock::acquire_shims(application)?;
    let path = application.join(MANIFEST);
    let mut manifest = read_manifest(&path)?;
    if remove {
        for name in manifest.keys() {
            remove_owned(application, name, &manifest)?;
        }
        return match fs::remove_file(path) {
            Ok(()) => Ok(()),
            Err(error) if error.kind() == io::ErrorKind::NotFound => Ok(()),
            Err(error) => Err(error.into()),
        };
    }
    if manifest.is_empty() {
        return Ok(());
    }
    let image = fs::read(&executable)?;
    let hash = sha256(&image)?;
    for (name, (tool, _)) in manifest.clone() {
        if let Ownership::Owned(previous) =
            ownership(&application.join(&name), manifest.get(&name))?
        {
            publish(
                &path,
                &mut manifest,
                &name,
                &tool,
                Some(previous),
                &image,
                hash,
            )?;
        }
    }
    Ok(())
}

enum Ownership {
    Missing,
    Owned(Digest),
    External,
}

fn ownership(path: &Path, entry: Option<&(String, Vec<Digest>)>) -> Result<Ownership> {
    match fs::symlink_metadata(path) {
        Err(error) if error.kind() == io::ErrorKind::NotFound => return Ok(Ownership::Missing),
        Err(error) => return Err(crate::read_error(path, error).into()),
        Ok(info)
            if !info.is_file() || info.file_attributes() & FILE_ATTRIBUTE_REPARSE_POINT != 0 =>
        {
            return Ok(Ownership::External);
        }
        Ok(_) => {}
    }
    if let Some((_, hashes)) = entry {
        let actual = sha256(&fs::read(path).map_err(|error| crate::read_error(path, error))?)?;
        if hashes.contains(&actual) {
            return Ok(Ownership::Owned(actual));
        }
    }
    Ok(Ownership::External)
}

fn remove_owned(application: &Path, name: &str, manifest: &Manifest) -> Result<()> {
    let target = application.join(name);
    if matches!(ownership(&target, manifest.get(name))?, Ownership::Owned(_)) {
        fs::remove_file(&target).map_err(|error| crate::read_error(&target, error))?;
    }
    Ok(())
}

fn publish(
    path: &Path,
    manifest: &mut Manifest,
    name: &str,
    tool: &str,
    previous: Option<Digest>,
    image: &[u8],
    hash: Digest,
) -> Result<()> {
    let entry = (tool.to_owned(), vec![hash]);
    if previous == Some(hash) && manifest.get(name) == Some(&entry) {
        return Ok(());
    }
    if previous != Some(hash) {
        // Publish both hashes before replacing the file so an interrupted refresh can retry.
        let mut pending = entry.clone();
        pending.1.extend(previous);
        manifest.insert(name.to_owned(), pending);
        write_manifest(path, manifest)?;
        let target = path.parent().unwrap().parent().unwrap().join(name);
        write_atomic(path.parent().unwrap(), &target, image, previous.is_some())?;
    }
    if manifest.get(name) != Some(&entry) {
        manifest.insert(name.to_owned(), entry);
        write_manifest(path, manifest)?;
    }
    Ok(())
}

fn read_manifest(path: &Path) -> Result<Manifest> {
    let bytes = match fs::read(path) {
        Ok(bytes) => bytes,
        Err(error) if error.kind() == io::ErrorKind::NotFound => return Ok(Manifest::new()),
        Err(error) => return Err(crate::read_error(path, error).into()),
    };
    let mut manifest: Manifest =
        serde_json::from_slice(&bytes).map_err(|error| format!("{}: {error}", path.display()))?;
    // A CLI-only build could record this name before it became a program file.
    manifest.retain(|name, _| !same_name(name, "cart-gui.exe"));
    if manifest
        .iter()
        .any(|(name, (tool, _))| !valid_name(name) || tools::tool_name(tool).as_ref() != Some(tool))
    {
        return Err(format!(
            "{}: {}",
            path.display(),
            choose("Invalid shim entry", "启动器记录无效")
        )
        .into());
    }
    Ok(manifest)
}

fn write_manifest(path: &Path, manifest: &Manifest) -> Result<()> {
    let directory = path.parent().unwrap();
    fs::create_dir_all(directory)?;
    write_atomic(directory, path, &serde_json::to_vec(manifest)?, true)
}

fn write_atomic(directory: &Path, target: &Path, data: &[u8], replace: bool) -> Result<()> {
    static NEXT: AtomicU64 = AtomicU64::new(0);
    let suffix = NEXT.fetch_add(1, Ordering::Relaxed);
    let temporary = directory.join(format!("cart-shims-{}-{suffix}.tmp", std::process::id()));
    let mut file = fs::OpenOptions::new()
        .write(true)
        .create_new(true)
        .open(&temporary)?;
    let written = file.write_all(data);
    drop(file);
    let result = written.and_then(|()| {
        if replace {
            fs::rename(&temporary, target)
        } else {
            rename_new(&temporary, target)
        }
    });
    if result.is_err() {
        let _ = fs::remove_file(&temporary);
    }
    Ok(result.map_err(|error| crate::read_error(target, error))?)
}

pub(crate) fn rename_new(temporary: &Path, target: &Path) -> io::Result<()> {
    let temporary = wide(temporary.canonicalize()?.as_os_str());
    let parent = target.parent().unwrap().canonicalize()?;
    let target = wide(parent.join(target.file_name().unwrap()).as_os_str());
    if unsafe { MoveFileExW(temporary.as_ptr(), target.as_ptr(), 0) } == 0 {
        return Err(io::Error::last_os_error());
    }
    Ok(())
}

fn wide(value: &OsStr) -> Vec<u16> {
    value.encode_wide().chain([0]).collect()
}

fn same_name(first: &str, second: &str) -> bool {
    let first = wide(OsStr::new(first));
    let second = wide(OsStr::new(second));
    // CSTR_EQUAL is 2. Both inputs are NUL-terminated.
    unsafe { CompareStringOrdinal(first.as_ptr(), -1, second.as_ptr(), -1, 1) == 2 }
}

fn reserved(name: &str) -> bool {
    BUILT_INS
        .iter()
        .any(|(file, _)| name.eq_ignore_ascii_case(file))
        || [
            "cart.exe",
            "cart-gui.exe",
            "cart-daemon-stop.exe",
            "cart-setup-helper.exe",
        ]
        .iter()
        .any(|file| name.eq_ignore_ascii_case(file))
        || name.to_ascii_lowercase().starts_with("unins")
            && name.to_ascii_lowercase().ends_with(".exe")
}

pub(crate) fn valid_name(name: &str) -> bool {
    let Some((stem, extension)) = name.rsplit_once('.') else {
        return false;
    };
    let device = stem
        .split('.')
        .next()
        .unwrap()
        .trim_end_matches(' ')
        .to_ascii_uppercase();
    extension.eq_ignore_ascii_case("exe")
        && !stem.is_empty()
        && !name
            .chars()
            .any(|c| c.is_control() || "<>:\"/\\|?*".contains(c))
        && !reserved(name)
        && !matches!(
            device.as_str(),
            "CON" | "PRN" | "AUX" | "NUL" | "CONIN$" | "CONOUT$"
        )
        && !["COM", "LPT"].iter().any(|prefix| {
            device.strip_prefix(prefix).is_some_and(|number| {
                matches!(
                    number,
                    "1" | "2" | "3" | "4" | "5" | "6" | "7" | "8" | "9" | "¹" | "²" | "³"
                )
            })
        })
}

fn sha256(bytes: &[u8]) -> Result<Digest> {
    let mut hash = [0; 32];
    let status = unsafe {
        BCryptHash(
            SHA256_ALGORITHM,
            std::ptr::null(),
            0,
            bytes.as_ptr(),
            bytes.len().try_into()?,
            hash.as_mut_ptr(),
            hash.len() as u32,
        )
    };
    if status < 0 {
        return Err(format!(
            "{} ({status:#010x})",
            choose("Could not hash Cart shim", "无法校验 Cart 启动器")
        )
        .into());
    }
    Ok(hash)
}

pub(crate) fn invalid_name(tool: &str, executable: &Path) -> String {
    if chinese() {
        format!(
            "tools.toml 中工具“{tool}”的可执行文件“{}”无法用作 Cart 启动器名称。",
            executable.display()
        )
    } else {
        format!(
            "The executable {} for {tool} in tools.toml cannot be used as a Cart shim name.",
            executable.display()
        )
    }
}

fn conflict(target: &Path) -> String {
    if chinese() {
        format!("“{}”已存在，且不由 Cart 管理。", target.display())
    } else {
        format!(
            "{} already exists and is not managed by Cart.",
            target.display()
        )
    }
}
