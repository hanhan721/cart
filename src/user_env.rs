use crate::Result;
use crate::messages::{choose, io_error};
use crate::tools::{self, Installation};
use serde_json::{Value, json};
use std::ffi::c_void;
use std::io;
use std::path::Path;
use std::ptr::{null, null_mut};

type Hkey = *mut c_void;
const HKEY_CURRENT_USER: Hkey = 0x8000_0001u32 as i32 as isize as Hkey;
const HKEY_LOCAL_MACHINE: Hkey = 0x8000_0002u32 as i32 as isize as Hkey;
const KEY_QUERY_VALUE: u32 = 1;
const KEY_SET_VALUE: u32 = 2;
const KEY_ENUMERATE_SUB_KEYS: u32 = 8;
const REG_SZ: u32 = 1;
const REG_EXPAND_SZ: u32 = 2;
const REG_DWORD: u32 = 4;
const REG_OPTION_NON_VOLATILE: u32 = 0;
const RRF_RT_REG_SZ: u32 = 0x2;
const RRF_RT_REG_EXPAND_SZ: u32 = 0x4;
const RRF_NOEXPAND: u32 = 0x1000_0000;
const ERROR_FILE_NOT_FOUND: i32 = 2;
const ERROR_NO_MORE_ITEMS: i32 = 259;
const MAX_VALUE_NAME: usize = 16_383;
const MAX_ENV_LENGTH: usize = 32_767;
const GLOBAL_TOOLS: &str = r"Software\cart-cli\GlobalTools";
const SETUP: &str = r"Software\cart-cli\Setup";
const SYSTEM_ENVIRONMENT: &str = r"SYSTEM\CurrentControlSet\Control\Session Manager\Environment";

pub(crate) fn app_path(executable: &str) -> Option<std::path::PathBuf> {
    let key = format!(r"Software\Microsoft\Windows\CurrentVersion\App Paths\{executable}");
    [HKEY_CURRENT_USER, HKEY_LOCAL_MACHINE]
        .into_iter()
        .find_map(|root| {
            let value = Key::open_at(root, &key).ok()??.get("").ok()??;
            let path = std::path::PathBuf::from(value.text.trim_matches('"'));
            (path.is_absolute()
                && path
                    .extension()
                    .is_some_and(|ext| ext.eq_ignore_ascii_case("exe"))
                && path.is_file())
            .then_some(path)
        })
}

pub(crate) fn jetbrains_installations() -> Vec<std::path::PathBuf> {
    let mut paths = Vec::new();
    for root in [HKEY_CURRENT_USER, HKEY_LOCAL_MACHINE] {
        let Ok(Some(parent)) = Key::open_with(
            root,
            r"Software\Microsoft\Windows\CurrentVersion\Uninstall",
            KEY_ENUMERATE_SUB_KEYS,
        ) else {
            continue;
        };
        let mut name = [0u16; 256];
        for index in 0.. {
            let mut len = name.len() as u32;
            let status = unsafe {
                RegEnumKeyExW(
                    parent.0,
                    index,
                    name.as_mut_ptr(),
                    &mut len,
                    null_mut(),
                    null_mut(),
                    null_mut(),
                    null_mut(),
                )
            };
            if status != 0 {
                break;
            }
            let subkey = String::from_utf16_lossy(&name[..len as usize]);
            let Ok(Some(key)) = Key::open_at(parent.0, &subkey) else {
                continue;
            };
            if let Ok(Some(publisher)) = key.get("Publisher")
                && publisher.text.starts_with("JetBrains")
                && let Ok(Some(location)) = key.get("InstallLocation")
            {
                let path = std::path::PathBuf::from(location.text.trim_matches('"'));
                if path.is_absolute() {
                    paths.push(path);
                }
            }
        }
    }
    paths
}

#[link(name = "advapi32")]
unsafe extern "system" {
    fn RegEnumKeyExW(
        key: Hkey,
        index: u32,
        name: *mut u16,
        length: *mut u32,
        reserved: *mut u32,
        class: *mut u16,
        class_length: *mut u32,
        last_write: *mut c_void,
    ) -> i32;
    fn RegCreateKeyExW(
        root: Hkey,
        name: *const u16,
        reserved: u32,
        class: *const u16,
        options: u32,
        access: u32,
        security: *const c_void,
        key: *mut Hkey,
        disposition: *mut u32,
    ) -> i32;
    fn RegOpenKeyExW(
        root: Hkey,
        name: *const u16,
        options: u32,
        access: u32,
        key: *mut Hkey,
    ) -> i32;
    fn RegCloseKey(key: Hkey) -> i32;
    fn RegEnumValueW(
        key: Hkey,
        index: u32,
        name: *mut u16,
        name_length: *mut u32,
        reserved: *mut u32,
        kind: *mut u32,
        data: *mut u8,
        data_length: *mut u32,
    ) -> i32;
    fn RegGetValueW(
        key: Hkey,
        subkey: *const u16,
        name: *const u16,
        flags: u32,
        kind: *mut u32,
        data: *mut c_void,
        length: *mut u32,
    ) -> i32;
    fn RegQueryValueExW(
        key: Hkey,
        name: *const u16,
        reserved: *mut u32,
        kind: *mut u32,
        data: *mut u8,
        length: *mut u32,
    ) -> i32;
    fn RegSetValueExW(
        key: Hkey,
        name: *const u16,
        reserved: u32,
        kind: u32,
        data: *const u8,
        length: u32,
    ) -> i32;
    fn RegDeleteValueW(key: Hkey, name: *const u16) -> i32;
}

#[link(name = "kernel32")]
unsafe extern "system" {
    fn CompareStringOrdinal(
        left: *const u16,
        left_length: i32,
        right: *const u16,
        right_length: i32,
        ignore_case: i32,
    ) -> i32;
}

#[link(name = "user32")]
unsafe extern "system" {
    fn SendMessageTimeoutW(
        window: *mut c_void,
        message: u32,
        wparam: usize,
        lparam: isize,
        flags: u32,
        timeout: u32,
        result: *mut usize,
    ) -> isize;
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct EnvironmentPreview {
    pub warnings: Vec<String>,
    values: Vec<(String, Option<RegistryValue>, Option<RegistryValue>)>,
}

pub fn preview(tool: &str, installation: &Installation) -> Result<EnvironmentPreview> {
    let environment = Key::open("Environment")?.unwrap_or(Key(null_mut()));
    let selections = Key::open(GLOBAL_TOOLS)?.unwrap_or(Key(null_mut()));
    Ok(plan(&environment, &selections, tool, installation)?.0)
}

pub(crate) fn commit_builtin_migration(
    tool: &str,
    installation: &Installation,
    expected: &EnvironmentPreview,
    commit_config: impl FnOnce() -> Result<()>,
) -> Result<()> {
    let environment = Key::create("Environment", REG_OPTION_NON_VOLATILE)?;
    let selections = Key::create(GLOBAL_TOOLS, REG_OPTION_NON_VOLATILE)?;
    commit_migration_with(&environment, &selections, tool, installation, expected, commit_config)?;
    broadcast();
    Ok(())
}

fn commit_migration_with(
    environment: &Key,
    selections: &Key,
    tool: &str,
    installation: &Installation,
    expected: &EnvironmentPreview,
    commit_config: impl FnOnce() -> Result<()>,
) -> Result<()> {
    let (current, changes) = plan(environment, selections, tool, installation)?;
    if &current != expected {
        return Err(choose(
            "The user environment changed. Confirm again.",
            "用户环境已变化，请重新确认。",
        )
        .into());
    }
    let rollback = changes
        .iter()
        .rev()
        .map(|change| Change {
            key: change.key,
            name: change.name.clone(),
            before: change.after.clone(),
            after: change.before.clone(),
        })
        .collect();
    commit_changes(changes)?;
    if let Err(error) = commit_config() {
        if let Err(restore) = commit_changes(rollback) {
            return Err(crate::format_message!(
                "{error}. Could not restore the user environment: {restore}",
                "{error}。未能恢复用户环境：{restore}"
            )
            .into());
        }
        return Err(error);
    }
    Ok(())
}

pub(crate) fn lock_updates() -> Result<crate::project_lock::NamedLock> {
    let (sid, _) = crate::daemon::identity()?;
    crate::project_lock::acquire_named(
        &format!("Global\\cart-user-env-{sid}"),
        choose(
            "Timed out waiting to update the user environment",
            "等待更新用户环境变量超时。",
        ),
    )
}

pub fn set(tool: &str, installation: &Installation, expected: &EnvironmentPreview) -> Result<()> {
    {
        let _lock = lock_updates()?;
        // A rule edit or removal may have completed while the confirmation was open.
        let root = installation
            .home
            .parent()
            .and_then(Path::parent)
            .ok_or("Invalid installation path")?;
        let _rules = crate::project_lock::acquire_rules(root)?;
        let current = tools::rules(root)?.remove(tool).ok_or_else(|| {
            choose(
                "Tool rule removed. Refresh and try again.",
                "工具规则已移除，请刷新后重试。",
            )
        })?;
        if installation.home.join(current.exe) != installation.exe
            || current.home_env != installation.home_env
        {
            return Err(choose(
                "Tool rules changed. Confirm again.",
                "工具规则已变化，请重新确认。",
            )
            .into());
        }
        installation.check_exe()?;
        let environment = Key::create("Environment", REG_OPTION_NON_VOLATILE)?;
        // Remember the old directory even after its installation has been removed.
        let selections = Key::create(GLOBAL_TOOLS, REG_OPTION_NON_VOLATILE)?;
        let (current, changes) = plan(&environment, &selections, tool, installation)?;
        if &current != expected {
            return Err(choose(
                "The user environment changed. Confirm again.",
                "用户环境已变化，请重新确认。",
            )
            .into());
        }
        commit_changes(changes)?;
    }
    // Registry writes have committed. An unresponsive window cannot undo them.
    broadcast();
    match Key::open_at(HKEY_LOCAL_MACHINE, SYSTEM_ENVIRONMENT)
        .and_then(|key| system_environment_warnings(key.as_ref(), &installation.home_env))
    {
        Ok(warnings) => {
            for warning in warnings {
                eprintln!("{warning}");
            }
        }
        Err(error) => eprintln!(
            "{} {}",
            choose(
                "Warning: could not check system environment variables.",
                "警告：无法检查系统级环境变量。",
            ),
            io_error(&error),
        ),
    }
    Ok(())
}

fn system_environment_warnings(key: Option<&Key>, home_env: &[String]) -> io::Result<Vec<String>> {
    let Some(key) = key else {
        return Ok(Vec::new());
    };
    let mut duplicates = Vec::new();
    for name in home_env {
        if key.defines_environment_variable(name)? {
            duplicates.push(name.as_str());
        }
    }
    let mut warnings = Vec::new();
    if !duplicates.is_empty() {
        let names = duplicates.join(", ");
        warnings.push(if crate::chinese() {
            format!("警告：系统级环境也定义了 {names}。新生成的用户环境会采用用户级值。")
        } else {
            format!("Warning: the system environment also defines {names}. A newly created user environment uses the user values.")
        });
    }
    if key.defines_environment_variable("Path")? {
        warnings.push(choose(
            "Warning: system Path is also defined. Windows searches system Path first, so a program with the same name there can take precedence over the Cart selection.",
            "警告：系统级 Path 也已定义。Windows 会先搜索系统级 Path，其中的同名程序可能优先于 Cart 选中的版本。",
        ).to_owned());
    }
    Ok(warnings)
}

pub fn global_installation(tool: &str) -> Result<Option<Installation>> {
    let Some(selections) = Key::open(GLOBAL_TOOLS)? else {
        return Ok(None);
    };
    selections
        .get(tool)?
        .map(|value| installation_at_bin(tool, &value.text))
        .transpose()
}

pub fn list_selections() -> Result<Vec<(String, String)>> {
    let Some(selections) = Key::open(GLOBAL_TOOLS)? else {
        return Ok(Vec::new());
    };
    list_key_selections(&selections)
}

pub(crate) fn selection_bin(tool: &str) -> Result<Option<String>> {
    let Some(selections) = Key::open(GLOBAL_TOOLS)? else {
        return Ok(None);
    };
    Ok(selections.get(tool)?.map(|value| value.text))
}

fn list_key_selections(selections: &Key) -> Result<Vec<(String, String)>> {
    let mut entries = Vec::new();
    let mut buffer = vec![0u16; MAX_VALUE_NAME + 1];
    for index in 0..u32::MAX {
        let mut length = buffer.len() as u32;
        let mut kind = 0;
        let status = unsafe {
            RegEnumValueW(
                selections.0,
                index,
                buffer.as_mut_ptr(),
                &mut length,
                null_mut(),
                &mut kind,
                null_mut(),
                null_mut(),
            )
        };
        if status == ERROR_NO_MORE_ITEMS {
            break;
        }
        checked(status)?;
        if matches!(kind, REG_SZ | REG_EXPAND_SZ)
            && let Ok(name) = String::from_utf16(&buffer[..length as usize])
            && let Some(tool) = tools::tool_name(&name)
            && let Some(value) = selections.get(&name)?
        {
            entries.push((tool, value.text));
        }
    }
    Ok(entries)
}

pub fn list_home_values(names: &[String]) -> Result<Vec<(String, Option<String>)>> {
    let environment = Key::open("Environment")?;
    names
        .iter()
        .map(|name| {
            let value = match &environment {
                Some(key) => key.get(name)?.map(|value| value.text),
                None => None,
            };
            Ok((name.clone(), value))
        })
        .collect()
}

pub fn selection_homes<'a>(
    tool: &'a str,
    bin: &'a str,
) -> impl Iterator<Item = (&'a Path, &'a str)> {
    let directory = Path::new(bin);
    directory.ancestors().filter_map(move |home| {
        let tool_dir = home.parent()?;
        let name = tool_dir.file_name()?;
        let version = home.file_name()?.to_str()?;
        (directory.is_absolute()
            && name.eq_ignore_ascii_case(tool)
            && tools::version_parts(version).is_some())
        .then_some((home, version))
    })
}

pub fn installation_at_bin(tool: &str, bin: &str) -> Result<Installation> {
    let unavailable = || {
        if crate::chinese() {
            format!("工具“{tool}”的全局版本在“{bin}”不可用。请使用 `cart use -g` 重新选择版本。")
        } else {
            format!(
                "The global selection for {tool} is unavailable at {bin}. Select a version again with `cart use -g`."
            )
        }
    };
    installation_for_bin(tool, bin, true)?.ok_or_else(|| unavailable().into())
}

fn installation_for_bin(tool: &str, bin: &str, require_exe: bool) -> Result<Option<Installation>> {
    let mut resolved = None;
    for (home, _) in selection_homes(tool, bin) {
        let Some(root) = home.parent().and_then(Path::parent) else {
            continue;
        };
        let Some(rule) = tools::rules(root)?.remove(tool) else {
            continue;
        };
        let installation = rule.installation(home.to_owned());
        let executable_bin = installation.exe.parent().and_then(Path::to_str);
        if !executable_bin.is_some_and(|path| same_path(path, bin)) {
            continue;
        }
        if require_exe {
            if !installation.exe.is_file() {
                continue;
            }
            return Ok(Some(installation));
        }
        // A legacy record with several matching version roots cannot identify the Home it wrote.
        if resolved.is_some() {
            return Ok(None);
        }
        resolved = Some(installation);
    }
    Ok(resolved)
}

fn broadcast() {
    const HWND_BROADCAST: *mut c_void = 0xffffusize as *mut c_void;
    const WM_SETTINGCHANGE: u32 = 0x001a;
    const SMTO_ABORTIFHUNG: u32 = 0x0002;
    let environment = wide("Environment");
    unsafe {
        SendMessageTimeoutW(
            HWND_BROADCAST,
            WM_SETTINGCHANGE,
            0,
            environment.as_ptr() as isize,
            SMTO_ABORTIFHUNG,
            100,
            null_mut(),
        );
    }
}

pub fn unset(tool: &str, expected_bin: Option<&str>) -> Result<bool> {
    let removed = {
        let _lock = lock_updates()?;
        let environment = Key::create("Environment", REG_OPTION_NON_VOLATILE)?;
        let selections = Key::create(GLOBAL_TOOLS, REG_OPTION_NON_VOLATILE)?;
        unset_selection(&environment, &selections, tool, expected_bin)?
    };
    if removed {
        broadcast();
    }
    Ok(removed)
}

fn home_record_name(tool: &str) -> String {
    // This prefix is outside the tool-name grammar, so old readers skip the value.
    format!(":home:{tool}")
}

fn recorded_home(tool: &str, bin: &str, data: &Value) -> Option<(String, Vec<String>)> {
    let home = data["home"].as_str()?;
    if !selection_homes(tool, bin)
        .any(|(candidate, _)| candidate.to_str().is_some_and(|path| same_path(path, home)))
    {
        return None;
    }
    let names = data["names"]
        .as_array()?
        .iter()
        .map(|name| {
            name.as_str()
                .filter(|name| tools::valid_home_env_name(name))
                .map(str::to_owned)
        })
        .collect::<Option<_>>()?;
    Some((home.to_owned(), names))
}

fn selection_home(
    tool: &str,
    bin: &str,
    record: Option<&RegistryValue>,
) -> Option<(String, Vec<String>)> {
    if let Some(record) = record {
        if record.kind != REG_SZ {
            return None;
        }
        let data: Value = serde_json::from_slice(record.text.as_bytes()).ok()?;
        let recorded_bin = data["bin"].as_str()?;
        if same_path(recorded_bin, bin) {
            return recorded_home(tool, bin, &data);
        }
        // An older Cart can replace the bin without updating the companion record.
    }
    // Legacy selections only stored the bin. Resolve the rule from that installation's root.
    let installation = installation_for_bin(tool, bin, false).ok()??;
    Some((
        installation.home.to_str()?.to_owned(),
        installation.home_env,
    ))
}

type History = (Option<(u32, String)>, Vec<(String, String)>);
fn invalid_record() -> &'static str {
    choose(
        "Invalid Cart environment ownership record. Update stopped.",
        "Cart 环境变量归属记录损坏，已停止更新。",
    )
}

fn homes<'a>(
    environment: &'a Key,
    selections: &'a Key,
    tool: &str,
    previous: Option<&(String, Vec<String>)>,
    active: &[String],
    home: &str,
    tracked: bool,
    warnings: &mut Vec<String>,
) -> Result<Vec<Change<'a>>> {
    let mut changes = vec![];
    let retired = previous
        .into_iter()
        .flat_map(|(_, names)| names)
        .filter(|n| !active.iter().any(|a| equal_ignore_case(n, a)));
    for name in active.iter().chain(retired) {
        let taking = active.contains(name);
        let before = environment.get(name)?;
        let key = format!(":env:{name}");
        let saved = selections.get(&key)?;
        let mut history: History = match &saved {
            None => (None, vec![]),
            Some(record) if record.kind == REG_SZ => {
                serde_json::from_str(&record.text).map_err(|_| invalid_record())?
            }
            _ => return Err(invalid_record().into()),
        };
        let (original, owners) = &mut history;
        let was_owned =
            previous.is_some_and(|(_, names)| names.iter().any(|n| equal_ignore_case(n, name)));
        if saved.is_some()
            && (owners.is_empty()
                || original.as_ref().is_some_and(|(t, v)| {
                    !matches!(*t, REG_SZ | REG_EXPAND_SZ) || v.contains('\0')
                }))
        {
            return Err(invalid_record().into());
        }
        for (owner, path) in owners.iter() {
            if tools::tool_name(owner).as_deref() != Some(owner) {
                return Err(invalid_record().into());
            }
            let bin = selections.get(owner)?.ok_or(invalid_record())?;
            let record = selections
                .get(&home_record_name(owner))?
                .ok_or(invalid_record())?;
            let (actual, names) =
                selection_home(owner, &bin.text, Some(&record)).ok_or(invalid_record())?;
            if &actual != path || !names.iter().any(|n| equal_ignore_case(n, name)) {
                return Err(invalid_record().into());
            }
        }
        if tracked
            && was_owned
            && saved.is_none()
            && before
                .as_ref()
                .is_some_and(|v| previous.is_some_and(|(p, _)| v.text == *p))
        {
            return Err(invalid_record().into());
        }
        let legacy = saved.is_none()
            && !tracked
            && was_owned
            && previous.is_some_and(|(old, _)| {
                before
                    .as_ref()
                    .is_some_and(|v| v.kind == REG_SZ && same_path(&v.text, old))
            });
        let unchanged = legacy
            || owners.last().is_some_and(|(_, path)| {
                before
                    .as_ref()
                    .is_some_and(|v| v.kind == REG_SZ && v.text == *path)
            });
        let own = legacy || unchanged && owners.last().is_some_and(|(id, _)| id == tool);
        let after = if taking {
            if !unchanged {
                owners.clear();
                *original = before.as_ref().map(|v| (v.kind, v.text.clone()));
            }
            if !own
                && let Some(v) = &before
                && (unchanged || v.kind != REG_SZ || v.text != home)
            {
                let owner = owners
                    .last()
                    .map(|(id, _)| format!(" ({id})"))
                    .unwrap_or_default();
                warnings.push(format!("{name}{owner}: {} → {home}", v.text));
            }
            owners.retain(|(id, _)| id != tool);
            owners.push((tool.into(), home.into()));
            Some(RegistryValue::new(home, REG_SZ)?)
        } else {
            owners.retain(|(id, _)| id != tool);
            if !own {
                before.clone()
            } else if let Some((_, path)) = owners.last() {
                Some(RegistryValue::new(path, REG_SZ)?)
            } else {
                original
                    .as_ref()
                    .map(|(kind, text)| RegistryValue::new(text, *kind))
                    .transpose()?
            }
        };
        changes.push(Change {
            key: environment,
            name: name.clone(),
            before,
            after,
        });
        let after = if owners.is_empty() {
            None
        } else {
            Some(RegistryValue::new(
                &serde_json::to_string(&history)?,
                REG_SZ,
            )?)
        };
        changes.push(Change {
            key: selections,
            name: key,
            before: saved,
            after,
        });
    }
    Ok(changes)
}

fn ownership(record: Option<&RegistryValue>, tool: &str, bin: &str) -> Result<Option<Value>> {
    let Some(record) = record else {
        return Ok(None);
    };
    let data: Value = serde_json::from_str(&record.text).map_err(|_| invalid_record())?;
    if record.kind != REG_SZ
        || data["bin"].as_str() != Some(bin)
        || recorded_home(tool, bin, &data).is_none()
    {
        return Err(invalid_record().into());
    }
    Ok(Some(data))
}

fn restore_path(path: &str, bin: &str, record: Option<&Value>) -> Result<String> {
    let mut entries = path_entries(path);
    if let Some(index) = entries.iter().position(|entry| same_path(entry, bin)) {
        entries.remove(index);
        if let Some(saved) = record.and_then(|r| r.get("displaced")) {
            let displaced: Vec<(usize, String)> =
                serde_json::from_value(saved.clone()).map_err(|_| invalid_record())?;
            for (position, entry) in displaced {
                if !same_path(&entry, bin) {
                    return Err(invalid_record().into());
                }
                entries.insert(position.min(entries.len()), entry);
            }
        }
    }
    Ok(entries.join(";"))
}

fn unset_selection(
    environment: &Key,
    selections: &Key,
    tool: &str,
    expected_bin: Option<&str>,
) -> Result<bool> {
    let Some(previous) = selections.get(tool)? else {
        return Ok(false);
    };
    let bin = &previous.text;
    if expected_bin.is_some_and(|expected| !same_path(bin, expected)) {
        return Err(choose(
            "The global selection has changed. Refresh and try again.",
            "全局选择已变化，请刷新后重试。",
        )
        .into());
    }
    let record_name = home_record_name(tool);
    let record = selections.get(&record_name)?;
    let home = selection_home(tool, bin, record.as_ref());
    let data = ownership(record.as_ref(), tool, bin)?;
    let mut changes = homes(
        environment,
        selections,
        tool,
        home.as_ref(),
        &[],
        "",
        data.as_ref().is_some_and(|r| r.get("displaced").is_some()),
        &mut vec![],
    )?;
    if let Some(old_path) = environment.get("Path")? {
        let cleaned = restore_path(&old_path.text, bin, data.as_ref())?;
        if cleaned != old_path.text {
            changes.push(Change {
                key: environment,
                name: "Path".into(),
                after: if cleaned.is_empty()
                    && data.as_ref().is_some_and(|v| v["path_missing"] == true)
                {
                    None
                } else {
                    Some(RegistryValue::new(&cleaned, old_path.kind)?)
                },
                before: Some(old_path),
            });
        }
    }
    if record.is_some() {
        changes.push(Change {
            key: selections,
            name: record_name,
            before: record,
            after: None,
        });
    }
    changes.push(Change {
        key: selections,
        name: tool.into(),
        before: Some(previous),
        after: None,
    });
    commit_changes(changes)?;
    Ok(true)
}

fn path_entries(path: &str) -> Vec<String> {
    if path.is_empty() {
        return vec![];
    }
    let mut quoted = false;
    path.split(|character| {
        if character == '"' {
            quoted = !quoted;
        }
        character == ';' && !quoted
    })
    .map(str::to_owned)
    .collect()
}

#[cfg(test)]
fn apply(environment: &Key, selections: &Key, tool: &str, install: &Installation) -> Result<()> {
    commit_changes(plan(environment, selections, tool, install)?.1)
}

fn plan<'a>(
    environment: &'a Key,
    selections: &'a Key,
    tool: &str,
    install: &Installation,
) -> Result<(EnvironmentPreview, Vec<Change<'a>>)> {
    let home = path_text(&install.home)?;
    let bin = path_text(install.exe.parent().expect("executable path has a parent"))?;
    let old_path = environment.get("Path")?;
    let previous_bin = selections.get(tool)?;
    let path_kind = old_path.as_ref().map_or(REG_SZ, |value| value.kind);
    if path_kind == REG_EXPAND_SZ && bin.contains('%') {
        return Err(choose(
            "The executable directory contains '%' and cannot be added to an expandable user Path",
            "可执行文件目录包含“%”，无法加入会展开变量引用的用户 Path。",
        )
        .into());
    }
    let record_name = home_record_name(tool);
    let previous_record = selections.get(&record_name)?;
    let previous_home = previous_bin
        .as_ref()
        .and_then(|previous| selection_home(tool, &previous.text, previous_record.as_ref()));
    let mut base = old_path
        .as_ref()
        .map(|v| v.text.clone())
        .unwrap_or_default();
    let mut path_missing = old_path.is_none();
    let mut tracked = false;
    if let Some(old) = &previous_bin {
        let data = ownership(previous_record.as_ref(), tool, &old.text)?;
        tracked = data.as_ref().is_some_and(|r| r.get("displaced").is_some());
        path_missing |= data.as_ref().is_some_and(|v| v["path_missing"] == true);
        base = restore_path(&base, &old.text, data.as_ref())?;
    }
    let displaced = path_entries(&base)
        .into_iter()
        .enumerate()
        .filter(|(_, p)| same_path(p, bin))
        .collect::<Vec<_>>();
    let path = new_path(&base, bin);
    let names = &install.home_env;
    let mut warnings = vec![];
    let mut changes = homes(
        environment,
        selections,
        tool,
        previous_home.as_ref(),
        names,
        home,
        tracked,
        &mut warnings,
    )?;
    changes.push(Change {
        key: environment,
        name: "Path".into(),
        before: old_path,
        after: Some(RegistryValue::new(&path, path_kind)?),
    });
    changes.push(Change {
        key: selections,
        name: tool.into(),
        before: previous_bin,
        after: Some(RegistryValue::new(bin, REG_SZ)?),
    });
    changes.push(Change {
        key: selections,
        name: record_name,
        before: previous_record,
        after: Some(RegistryValue::new(
            &json!({ "bin": bin, "home": home, "names": names, "displaced":displaced,"path_missing":path_missing }).to_string(),
            REG_SZ,
        )?),
    });
    let values = changes
        .iter()
        .map(|c| (c.name.clone(), c.before.clone(), c.after.clone()))
        .collect();
    Ok((EnvironmentPreview { warnings, values }, changes))
}

fn commit_changes(mut changes: Vec<Change<'_>>) -> Result<()> {
    changes.retain(|change| change.before != change.after);
    for change in &changes {
        if change.key.get(&change.name)? != change.before {
            return Err(choose(
                "The user environment changed. Confirm again.",
                "用户环境已变化，请重新确认。",
            )
            .into());
        }
    }
    for (i, change) in changes.iter().enumerate() {
        if let Err(error) = change.key.write(&change.name, change.after.as_ref()) {
            let mut failed = Vec::new();
            for change in changes[..i].iter().rev() {
                if change
                    .key
                    .write(&change.name, change.before.as_ref())
                    .is_err()
                {
                    failed.push(&*change.name);
                }
            }
            if failed.is_empty() {
                return Err(error.into());
            }
            let names = failed.join(", ");
            let detail = io_error(&error);
            return Err(if crate::chinese() {
                format!("{detail}。未能恢复以下注册表值：{names}。")
            } else {
                format!("{detail}. Could not restore these registry values: {names}")
            }
            .into());
        }
    }
    Ok(())
}

fn path_text(path: &Path) -> Result<&str> {
    path.to_str().ok_or_else(|| {
        choose(
            "The selected tool path is not valid Unicode",
            "所选工具的路径不是有效的 Unicode 文本。",
        )
        .into()
    })
}

fn new_path(path: &str, bin: &str) -> String {
    let mut entries = path_entries(path);
    entries.retain(|entry| !same_path(entry, bin));
    entries.insert(
        0,
        if bin.contains(';') {
            format!("\"{bin}\"")
        } else {
            bin.into()
        },
    );
    entries.join(";")
}

pub fn same_path(entry: &str, bin: &str) -> bool {
    let normalized = |path: &str| {
        path.trim_matches('"')
            .trim_end_matches(['\\', '/'])
            .replace('/', "\\")
    };
    equal_ignore_case(&normalized(entry), &normalized(bin))
}

fn equal_ignore_case(left: &str, right: &str) -> bool {
    const CSTR_EQUAL: i32 = 2;
    let left = wide(left);
    let right = wide(right);
    unsafe { CompareStringOrdinal(left.as_ptr(), -1, right.as_ptr(), -1, 1) == CSTR_EQUAL }
}

#[derive(Clone, Debug, PartialEq, Eq)]
struct RegistryValue {
    kind: u32,
    text: String,
}

impl RegistryValue {
    fn new(text: &str, kind: u32) -> Result<Self> {
        if text.encode_utf16().count() > MAX_ENV_LENGTH {
            return Err(choose(
                "The updated user environment value exceeds the Windows length limit",
                "更新后的用户环境变量值超过 Windows 长度限制。",
            )
            .into());
        }
        Ok(Self {
            kind,
            text: text.into(),
        })
    }
}

struct Change<'a> {
    key: &'a Key,
    name: String,
    before: Option<RegistryValue>,
    after: Option<RegistryValue>,
}

struct Key(Hkey);

impl Key {
    fn open(path: &str) -> io::Result<Option<Self>> {
        Self::open_at(HKEY_CURRENT_USER, path)
    }

    fn open_at(root: Hkey, path: &str) -> io::Result<Option<Self>> {
        Self::open_with(root, path, KEY_QUERY_VALUE)
    }

    fn open_with(root: Hkey, path: &str, access: u32) -> io::Result<Option<Self>> {
        let path = wide(path);
        let mut key = null_mut();
        let status = unsafe { RegOpenKeyExW(root, path.as_ptr(), 0, access, &mut key) };
        if status == ERROR_FILE_NOT_FOUND {
            return Ok(None);
        }
        checked(status)?;
        Ok(Some(Self(key)))
    }

    fn defines_environment_variable(&self, name: &str) -> io::Result<bool> {
        let name = wide(name);
        let mut kind = 0;
        let mut length = 0;
        let status = unsafe {
            RegQueryValueExW(
                self.0,
                name.as_ptr(),
                null_mut(),
                &mut kind,
                null_mut(),
                &mut length,
            )
        };
        if status == ERROR_FILE_NOT_FOUND {
            return Ok(false);
        }
        checked(status)?;
        Ok(matches!(kind, REG_SZ | REG_EXPAND_SZ))
    }

    fn create(path: &str, options: u32) -> io::Result<Self> {
        let path = wide(path);
        let mut key = null_mut();
        checked(unsafe {
            RegCreateKeyExW(
                HKEY_CURRENT_USER,
                path.as_ptr(),
                0,
                null(),
                options,
                KEY_QUERY_VALUE | KEY_SET_VALUE,
                null(),
                &mut key,
                null_mut(),
            )
        })?;
        Ok(Self(key))
    }

    fn get(&self, name: &str) -> io::Result<Option<RegistryValue>> {
        if self.0.is_null() {
            return Ok(None);
        }
        let name = wide(name);
        let mut kind = 0;
        let mut buffer = vec![0u16; MAX_ENV_LENGTH + 1];
        let mut length = size_of_val(buffer.as_slice()) as u32;
        let status = unsafe {
            RegGetValueW(
                self.0,
                null(),
                name.as_ptr(),
                RRF_RT_REG_SZ | RRF_RT_REG_EXPAND_SZ | RRF_NOEXPAND,
                &mut kind,
                buffer.as_mut_ptr().cast(),
                &mut length,
            )
        };
        if status == ERROR_FILE_NOT_FOUND {
            return Ok(None);
        }
        checked(status)?;
        let invalid = || io::Error::from(io::ErrorKind::InvalidData);
        if !length.is_multiple_of(size_of::<u16>() as u32) {
            return Err(invalid());
        }
        let raw = &buffer[..length as usize / size_of::<u16>()];
        let raw = raw.strip_suffix(&[0]).ok_or_else(invalid)?;
        if raw.contains(&0) {
            return Err(invalid());
        }
        let text = String::from_utf16(raw).map_err(|_| invalid())?;
        Ok(Some(RegistryValue { kind, text }))
    }

    fn write(&self, name: &str, value: Option<&RegistryValue>) -> io::Result<()> {
        let name = wide(name);
        if let Some(value) = value {
            let text = wide(&value.text);
            checked(unsafe {
                RegSetValueExW(
                    self.0,
                    name.as_ptr(),
                    0,
                    value.kind,
                    text.as_ptr().cast(),
                    size_of_val(text.as_slice()) as u32,
                )
            })
        } else {
            let status = unsafe { RegDeleteValueW(self.0, name.as_ptr()) };
            if status == ERROR_FILE_NOT_FOUND {
                return Ok(());
            }
            checked(status)
        }
    }
}

#[derive(Clone)]
pub(crate) enum SetupValue {
    Text(String),
    Number(u32),
}

pub(crate) struct SetupKey(Key);

impl SetupKey {
    pub(crate) fn open(write: bool) -> io::Result<Option<Self>> {
        let access = KEY_QUERY_VALUE | if write { KEY_SET_VALUE } else { 0 };
        Ok(Key::open_with(HKEY_CURRENT_USER, SETUP, access)?.map(Self))
    }

    pub(crate) fn text(&self, name: &str) -> io::Result<Option<String>> {
        Ok(self.0.get(name)?.map(|value| value.text))
    }

    #[cfg(test)]
    pub(crate) fn isolated(path: &Path) -> io::Result<Self> {
        use std::os::windows::ffi::OsStrExt;
        #[link(name = "advapi32")]
        unsafe extern "system" {
            fn RegLoadAppKeyW(
                path: *const u16,
                key: *mut Hkey,
                access: u32,
                options: u32,
                reserved: u32,
            ) -> i32;
        }
        let path: Vec<u16> = path.as_os_str().encode_wide().chain([0]).collect();
        let mut key = null_mut();
        checked(unsafe {
            RegLoadAppKeyW(
                path.as_ptr(),
                &mut key,
                KEY_QUERY_VALUE | KEY_SET_VALUE,
                1,
                0,
            )
        })?;
        Ok(Self(Key(key)))
    }

    pub(crate) fn number(&self, name: &str) -> io::Result<Option<u32>> {
        let name = wide(name);
        let (mut kind, mut value) = (0, 0u32);
        let mut size = size_of::<u32>() as u32;
        let status = unsafe {
            RegQueryValueExW(
                self.0.0,
                name.as_ptr(),
                null_mut(),
                &mut kind,
                (&mut value as *mut u32).cast(),
                &mut size,
            )
        };
        if status == ERROR_FILE_NOT_FOUND {
            return Ok(None);
        }
        checked(status)?;
        if kind != REG_DWORD || size != size_of::<u32>() as u32 {
            return Err(io::ErrorKind::InvalidData.into());
        }
        Ok(Some(value))
    }

    fn write(&self, name: &str, value: Option<&SetupValue>) -> Result<()> {
        match value {
            Some(SetupValue::Number(value)) => {
                let name = wide(name);
                checked(unsafe {
                    RegSetValueExW(
                        self.0.0,
                        name.as_ptr(),
                        0,
                        REG_DWORD,
                        (value as *const u32).cast(),
                        size_of_val(value) as u32,
                    )
                })?;
            }
            Some(SetupValue::Text(text)) => self
                .0
                .write(name, Some(&RegistryValue::new(text, REG_SZ)?))?,
            None => self.0.write(name, None)?,
        }
        Ok(())
    }

    pub(crate) fn apply(
        &self,
        changes: &[(&str, SetupValue)],
        update: impl FnOnce() -> Result<()>,
    ) -> Result<()> {
        let before = changes
            .iter()
            .map(|(name, value)| match value {
                SetupValue::Number(_) => {
                    self.number(name).map(|value| value.map(SetupValue::Number))
                }
                SetupValue::Text(_) => self.text(name).map(|value| value.map(SetupValue::Text)),
            })
            .collect::<io::Result<Vec<_>>>()?;
        let mut written = 0;
        let result = (|| {
            for (name, value) in changes {
                self.write(name, Some(value))?;
                written += 1;
            }
            update()
        })();
        if let Err(error) = result {
            let restore_errors = changes
                .iter()
                .take(written)
                .zip(before)
                .rev()
                .filter_map(|((name, _), value)| self.write(name, value.as_ref()).err())
                .map(|error| crate::display_error(&*error))
                .collect::<Vec<_>>();
            if !restore_errors.is_empty() {
                return Err(crate::format_message!(
                    "{}. Could not restore setup settings: {}",
                    "{}；无法恢复安装设置：{}",
                    crate::display_error(&*error),
                    restore_errors.join(choose(" · ", "；"))
                )
                .into());
            }
            return Err(error);
        }
        Ok(())
    }
}

impl Drop for Key {
    fn drop(&mut self) {
        if !self.0.is_null() {
            unsafe { RegCloseKey(self.0) };
        }
    }
}

fn wide(text: &str) -> Vec<u16> {
    text.encode_utf16().chain([0]).collect()
}

fn checked(status: i32) -> io::Result<()> {
    if status == 0 {
        Ok(())
    } else {
        Err(io::Error::from_raw_os_error(status))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::fs;
    use std::path::PathBuf;
    use std::time::{SystemTime, UNIX_EPOCH};
    const REG_OPTION_VOLATILE: u32 = 1;

    #[link(name = "advapi32")]
    unsafe extern "system" {
        fn RegDeleteKeyW(root: Hkey, name: *const u16) -> i32;
    }

    struct TestKey(String, Key);

    impl TestKey {
        fn new(suffix: &str) -> Self {
            let pid = std::process::id();
            let stamp = SystemTime::now()
                .duration_since(UNIX_EPOCH)
                .unwrap()
                .as_nanos();
            let name = format!(r"Software\cart-cli-test-{pid}-{stamp}-{suffix}");
            let key = Key::create(&name, REG_OPTION_VOLATILE).unwrap();
            Self(name, key)
        }
    }

    impl Drop for TestKey {
        fn drop(&mut self) {
            unsafe { RegDeleteKeyW(HKEY_CURRENT_USER, wide(&self.0).as_ptr()) };
        }
    }

    struct TestTools(PathBuf);

    impl TestTools {
        fn new(suffix: &str, rules: &str) -> Self {
            let root = Path::new(env!("CARGO_MANIFEST_DIR"))
                .join("target")
                .join(format!("test-global-{}-{suffix}", std::process::id()));
            fs::create_dir_all(&root).unwrap();
            fs::write(root.join("tools.toml"), rules).unwrap();
            Self(root)
        }
    }

    impl Drop for TestTools {
        fn drop(&mut self) {
            let _ = fs::remove_dir_all(&self.0);
        }
    }

    fn installation(home: &str, executable: &str, names: &[&str]) -> Installation {
        let home = Path::new(home).to_owned();
        Installation {
            exe: home.join(executable),
            home,
            home_env: names.iter().map(|name| (*name).into()).collect(),
            version_args: Vec::new(),
        }
    }

    #[test]
    fn builtin_migration_restores_global_path_and_owned_variables_if_config_write_fails() {
        let environment = TestKey::new("migration-env");
        let selections = TestKey::new("migration-selections");
        let environment = &environment.1;
        let selections = &selections.1;
        let root = r"D:\Cart\maven\3.9.9";
        let previous = installation(root, "custom/mvn.cmd", &["M2_HOME", "MAVEN_HOME"]);
        let builtin = installation(root, "bin/mvn.cmd", &["MAVEN_HOME"]);
        let original = RegistryValue::new(r"%SystemDrive%\maven", REG_EXPAND_SZ).unwrap();
        environment.write("M2_HOME", Some(&original)).unwrap();
        apply(environment, selections, "maven", &previous).unwrap();
        let old_bin = selections.get("maven").unwrap();
        let old_path = environment.get("Path").unwrap();
        let old_home = environment.get("M2_HOME").unwrap();
        let preview = plan(environment, selections, "maven", &builtin).unwrap().0;
        let change = |write: fn() -> Result<()>| {
            commit_migration_with(environment, selections, "maven", &builtin, &preview, write)
        };
        assert!(change(|| Err("write failed".into())).is_err());
        assert_eq!(selections.get("maven").unwrap(), old_bin);
        assert_eq!(environment.get("Path").unwrap(), old_path);
        assert_eq!(environment.get("M2_HOME").unwrap(), old_home);
        change(|| Ok(())).unwrap();
        let expected_bin = builtin.exe.parent().unwrap().to_string_lossy();
        assert_eq!(selections.get("maven").unwrap().unwrap().text, expected_bin);
        assert_eq!(environment.get("M2_HOME").unwrap(), Some(original));
    }

    #[test]
    fn reports_system_environment_names_case_insensitively_and_explains_path_order() {
        let system = TestKey::new("system-env");
        let names = vec!["JAVA_HOME".into(), "JDK_HOME".into()];
        assert!(
            system_environment_warnings(Some(&system.1), &names)
                .unwrap()
                .is_empty()
        );
        for (name, value) in [
            (
                "java_home",
                RegistryValue::new(r"C:\System JDK", REG_SZ).unwrap(),
            ),
            (
                "PATH",
                RegistryValue::new(r"%SystemRoot%\System32", REG_EXPAND_SZ).unwrap(),
            ),
        ] {
            system.1.write(name, Some(&value)).unwrap();
        }
        let warnings = system_environment_warnings(Some(&system.1), &names).unwrap();
        assert_eq!(warnings.len(), 2);
        assert!(warnings[0].contains("JAVA_HOME"));
        assert!(warnings[1].contains("Path"));
        assert_eq!(
            system_environment_warnings(Some(&system.1), &[]).unwrap(),
            warnings[1..],
        );
    }

    #[test]
    fn list_global_selections_preserves_paths_and_normalizes_tool_names() {
        let selections = TestKey::new("list-selections");
        assert!(list_key_selections(&selections.1).unwrap().is_empty());
        let bin = r"D:\工具\java\21\bin";
        selections
            .1
            .write("Java", Some(&RegistryValue::new(bin, REG_SZ).unwrap()))
            .unwrap();
        assert_eq!(
            list_key_selections(&selections.1).unwrap(),
            vec![("java".into(), bin.into())]
        );
    }

    #[test]
    fn retired_owner_does_not_return_and_manual_delete_survives_undo() {
        let env = &TestKey::new("owners-env").1;
        let keys = &TestKey::new("owners-keys").1;
        let old = RegistryValue::new("external", REG_SZ).unwrap();
        env.write("SHARED", Some(&old)).unwrap();
        let first = installation(r"D:\Tools\first\1", "first.exe", &["SHARED"]);
        let second = installation(r"D:\Tools\second\2", "second.exe", &["shared", "MANUAL"]);
        let snapshot = plan(env, keys, "second", &second).unwrap().0;
        apply(env, keys, "first", &first).unwrap();
        assert_ne!(snapshot, plan(env, keys, "second", &second).unwrap().0);
        apply(env, keys, "second", &second).unwrap();
        unset_selection(env, keys, "first", None).unwrap();
        assert_eq!(
            env.get("SHARED").unwrap().unwrap().text,
            r"D:\Tools\second\2"
        );
        env.write("MANUAL", None).unwrap();
        let path = RegistryValue::new(r"D:\Tools\second\2;D:\Added", REG_SZ).unwrap();
        env.write("Path", Some(&path)).unwrap();
        unset_selection(env, keys, "second", None).unwrap();
        assert_eq!(env.get("SHARED").unwrap(), Some(old));
        assert_eq!(env.get("MANUAL").unwrap(), None);
        assert_eq!(env.get("Path").unwrap().unwrap().text, r"D:\Added");
    }

    #[test]
    fn restores_expandable_original_and_displaced_path_across_owners() {
        let env = &TestKey::new("stack-env").1;
        let keys = &TestKey::new("stack-keys").1;
        let original = RegistryValue::new(r"%TEMP%\mine", REG_EXPAND_SZ).unwrap();
        env.write("SHARED", Some(&original)).unwrap();
        let path = r#"C:\a;"D:\Tools\ccqa\2\bin";C:\b"#;
        env.write("Path", Some(&RegistryValue::new(path, REG_SZ).unwrap()))
            .unwrap();
        let first = installation(r"D:\Tools\ccqa\2", r"bin\x.cmd", &["Shared"]);
        assert_eq!(plan(env, keys, "ccqa", &first).unwrap().0.warnings.len(), 1);
        apply(env, keys, "ccqa", &first).unwrap();
        let next = installation(r"D:\Tools\ccqa\3", r"bin\x.cmd", &["Shared"]);
        assert!(
            plan(env, keys, "ccqa", &next)
                .unwrap()
                .0
                .warnings
                .is_empty()
        );
        apply(env, keys, "ccqa", &next).unwrap();
        let other = installation(r"D:\Tools\other\4", "x.exe", &["SHARED"]);
        assert_eq!(
            plan(env, keys, "other", &other).unwrap().0.warnings.len(),
            1
        );
        apply(env, keys, "other", &other).unwrap();
        unset_selection(env, keys, "other", None).unwrap();
        assert_eq!(env.get("shared").unwrap().unwrap().text, r"D:\Tools\ccqa\3");
        unset_selection(env, keys, "ccqa", None).unwrap();
        assert_eq!(env.get("shared").unwrap(), Some(original));
        assert_eq!(env.get("Path").unwrap().unwrap().text, path);
    }

    #[test]
    fn updates_user_path_and_home_values_across_version_switches() {
        let environment = TestKey::new("env");
        let selections = TestKey::new("selections");
        let original = r#"%USERPROFILE%\bin;"C:\name;with;semicolons";D:\keep"#;
        let expandable = |text| RegistryValue::new(text, REG_EXPAND_SZ).unwrap();
        environment
            .1
            .write("Path", Some(&expandable(original)))
            .unwrap();

        let java = |home| installation(home, r"bin\java.exe", &["JAVA_HOME", "JDK_HOME"]);
        let node = installation(r"D:\Tools\node\22", "node.exe", &[]);
        apply(
            &environment.1,
            &selections.1,
            "java",
            &java(r"D:\Tools\java\21"),
        )
        .unwrap();
        apply(&environment.1, &selections.1, "node", &node).unwrap();
        let java25 = java(r"D:\工具 目录\java\25");
        for _ in 0..2 {
            apply(&environment.1, &selections.1, "java", &java25).unwrap();
        }

        assert_eq!(
            environment.1.get("Path").unwrap(),
            Some(expandable(&format!(
                r"D:\工具 目录\java\25\bin;D:\Tools\node\22;{original}"
            )))
        );
        for name in ["JAVA_HOME", "JDK_HOME"] {
            assert_eq!(
                environment.1.get(name).unwrap(),
                Some(RegistryValue::new(r"D:\工具 目录\java\25", REG_SZ).unwrap())
            );
        }
    }

    #[test]
    fn switching_rules_retires_old_homes_and_keeps_manual_and_other_tool_values() {
        let environment = &TestKey::new("switch-env").1;
        let selections = &TestKey::new("switch-selections").1;
        let original = r#"%USERPROFILE%\fixture;"C:\one;two";D:\Tools\ccqa\2.7\launcher\bin-keep"#;
        let value = |text, kind| RegistryValue::new(text, kind).unwrap();
        let old_home = r"D:\Tools\ccqa\2.7";
        let selected_home = r"D:\Tools\ccqa\2.8";
        let third_home = r"D:\Tools\ccqa\2.9";
        let java_home = r"D:\Tools\java\21";
        let initial = installation(
            old_home,
            r"launcher\bin\ccqa.exe",
            &[
                "CCQA_HOME",
                "SHARED_HOME",
                "MANUAL_SAME",
                "MANUAL_EDIT",
                "EXPAND_EDIT",
                "JAVA_HOME",
            ],
        );
        environment
            .write("Path", Some(&value(original, REG_EXPAND_SZ)))
            .unwrap();
        environment
            .write("MANUAL_SAME", Some(&value(old_home, REG_SZ)))
            .unwrap();
        apply(environment, selections, "ccqa", &initial).unwrap();
        environment
            .write("MANUAL_EDIT", Some(&value(r"D:\Manual", REG_SZ)))
            .unwrap();
        environment
            .write("EXPAND_EDIT", Some(&value(old_home, REG_EXPAND_SZ)))
            .unwrap();
        let java = installation(java_home, r"bin\java.exe", &["JAVA_HOME"]);
        apply(environment, selections, "java", &java).unwrap();

        let next = installation(
            selected_home,
            r"current\bin\ccqa.exe",
            &["NEW_HOME", "shared_home"],
        );
        apply(environment, selections, "ccqa", &next).unwrap();
        assert_eq!(environment.get("CCQA_HOME").unwrap(), None);
        for name in ["NEW_HOME", "SHARED_HOME"] {
            assert_eq!(
                environment.get(name).unwrap(),
                Some(value(selected_home, REG_SZ))
            );
        }
        let third = installation(
            third_home,
            r"dist\ccqa.exe",
            &["LAST_HOME", "OLD_LAYOUT_HOME"],
        );
        for _ in 0..2 {
            apply(environment, selections, "ccqa", &third).unwrap();
        }
        for name in ["CCQA_HOME", "NEW_HOME", "SHARED_HOME"] {
            assert_eq!(environment.get(name).unwrap(), None);
        }
        assert_eq!(
            environment.get("LAST_HOME").unwrap(),
            Some(value(third_home, REG_SZ))
        );
        let relocated = installation(third_home, r"new-dist\bin\ccqa.exe", &["last_home"]);
        apply(environment, selections, "ccqa", &relocated).unwrap();
        assert_eq!(environment.get("OLD_LAYOUT_HOME").unwrap(), None);
        assert_eq!(
            environment.get("LAST_HOME").unwrap(),
            Some(value(third_home, REG_SZ))
        );
        assert_eq!(
            selections.get("ccqa").unwrap(),
            Some(value(r"D:\Tools\ccqa\2.9\new-dist\bin", REG_SZ))
        );
        assert!(unset_selection(environment, selections, "ccqa", None).unwrap());
        assert_eq!(environment.get("LAST_HOME").unwrap(), None);
        assert_eq!(
            environment.get("MANUAL_SAME").unwrap(),
            Some(value(old_home, REG_SZ))
        );
        assert_eq!(
            environment.get("MANUAL_EDIT").unwrap(),
            Some(value(r"D:\Manual", REG_SZ))
        );
        assert_eq!(
            environment.get("EXPAND_EDIT").unwrap(),
            Some(value(old_home, REG_EXPAND_SZ))
        );
        assert_eq!(
            environment.get("JAVA_HOME").unwrap(),
            Some(value(java_home, REG_SZ))
        );
        assert_eq!(
            environment.get("Path").unwrap(),
            Some(value(
                &format!(r"{java_home}\bin;{original}"),
                REG_EXPAND_SZ
            ))
        );
        assert_eq!(
            list_key_selections(selections).unwrap(),
            vec![("java".into(), format!(r"{java_home}\bin"))]
        );
    }

    #[test]
    fn resolves_the_saved_global_installation_and_reports_a_stale_selection() {
        let environment = TestKey::new("env");
        let selections = TestKey::new("selections");
        let root = Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("target")
            .join(format!("test-global-shim-{}", std::process::id()));
        let rule = tools::rules(&root).unwrap().remove("java").unwrap();
        let selected = rule.installation(root.join("java").join("21.0.2"));
        let bin = selected.exe.parent().unwrap();
        std::fs::create_dir_all(bin).unwrap();
        std::fs::write(&selected.exe, b"fixture").unwrap();
        apply(&environment.1, &selections.1, "java", &selected).unwrap();

        let reopened = Key::open(&selections.0).unwrap().unwrap();
        let bin = reopened.get("java").unwrap().unwrap().text;
        let resolved = installation_at_bin("java", &bin).unwrap();
        assert_eq!(resolved.exe, selected.exe);
        assert_eq!(resolved.home, selected.home);
        assert_eq!(resolved.home_env, ["JAVA_HOME", "JDK_HOME"]);

        std::fs::remove_file(&selected.exe).unwrap();
        let error = installation_at_bin("java", &bin).err().unwrap().to_string();
        assert!(
            error.contains(&bin) && error.contains("cart use -g"),
            "{error}"
        );
    }

    #[test]
    fn restores_environment_values_when_recording_selection_fails() {
        let environment = TestKey::new("env");
        let selections = TestKey::new("selections");
        let original = RegistryValue::new(r"%USERPROFILE%\bin", REG_EXPAND_SZ).unwrap();
        environment.1.write("Path", Some(&original)).unwrap();
        let old = installation(
            r"D:\Tools\custom\1.0",
            r"launcher\bin\custom.exe",
            &["OLD_HOME", "SHARED_HOME"],
        );
        apply(&environment.1, &selections.1, "custom", &old).unwrap();
        let old_path = environment.1.get("Path").unwrap();
        let old_bin = selections.1.get("custom").unwrap();
        let record_name = home_record_name("custom");
        let old_record = selections.1.get(&record_name).unwrap();
        let mut read_only = null_mut();
        checked(unsafe {
            RegOpenKeyExW(
                HKEY_CURRENT_USER,
                wide(&selections.0).as_ptr(),
                0,
                KEY_QUERY_VALUE,
                &mut read_only,
            )
        })
        .unwrap();
        let install = installation(
            r"D:\Tools\custom\2.0",
            r"current\bin\custom.exe",
            &["NEW_HOME", "shared_home"],
        );
        let error = apply(&environment.1, &Key(read_only), "custom", &install).unwrap_err();
        assert_eq!(
            error.downcast_ref::<io::Error>().unwrap().raw_os_error(),
            Some(5)
        );
        assert_eq!(environment.1.get("Path").unwrap(), old_path);
        assert_eq!(selections.1.get("custom").unwrap(), old_bin);
        assert_eq!(selections.1.get(&record_name).unwrap(), old_record);
        let old_home = RegistryValue::new(path_text(&old.home).unwrap(), REG_SZ).unwrap();
        assert_eq!(
            environment.1.get("OLD_HOME").unwrap().as_ref(),
            Some(&old_home)
        );
        assert_eq!(environment.1.get("SHARED_HOME").unwrap(), Some(old_home));
        assert_eq!(environment.1.get("NEW_HOME").unwrap(), None);
    }

    #[test]
    fn unset_removes_selection_path_and_matching_home_values() {
        let environment = TestKey::new("env");
        let selections = TestKey::new("selections");
        let path = r"D:\Tools\java\25\bin;%USERPROFILE%\bin;D:\keep";
        environment
            .1
            .write(
                "Path",
                Some(&RegistryValue::new(path, REG_EXPAND_SZ).unwrap()),
            )
            .unwrap();
        environment
            .1
            .write(
                "JAVA_HOME",
                Some(&RegistryValue::new(r"D:\Tools\java\25", REG_SZ).unwrap()),
            )
            .unwrap();
        environment
            .1
            .write(
                "JDK_HOME",
                Some(&RegistryValue::new(r"D:\Tools\java\25", REG_SZ).unwrap()),
            )
            .unwrap();
        selections
            .1
            .write(
                "java",
                Some(&RegistryValue::new(r"D:\Tools\java\25\bin", REG_SZ).unwrap()),
            )
            .unwrap();
        let removed = unset_selection(&environment.1, &selections.1, "java", None).unwrap();

        assert!(removed);
        assert_eq!(
            environment.1.get("Path").unwrap(),
            Some(RegistryValue::new(r"%USERPROFILE%\bin;D:\keep", REG_EXPAND_SZ).unwrap())
        );
        assert_eq!(environment.1.get("JAVA_HOME").unwrap(), None);
        assert_eq!(environment.1.get("JDK_HOME").unwrap(), None);
        assert_eq!(selections.1.get("java").unwrap(), None);
    }

    #[test]
    fn unset_keeps_home_values_not_set_by_cart_and_reports_absent_selection() {
        let environment = TestKey::new("env");
        let selections = TestKey::new("selections");
        let path = r"%USERPROFILE%\bin;D:\keep";
        environment
            .1
            .write(
                "Path",
                Some(&RegistryValue::new(path, REG_EXPAND_SZ).unwrap()),
            )
            .unwrap();
        environment
            .1
            .write(
                "JAVA_HOME",
                Some(&RegistryValue::new(r"D:\Manual\jdk", REG_SZ).unwrap()),
            )
            .unwrap();
        assert!(!unset_selection(&environment.1, &selections.1, "java", None).unwrap());
        assert_eq!(
            environment.1.get("Path").unwrap(),
            Some(RegistryValue::new(path, REG_EXPAND_SZ).unwrap())
        );
        assert_eq!(
            environment.1.get("JAVA_HOME").unwrap(),
            Some(RegistryValue::new(r"D:\Manual\jdk", REG_SZ).unwrap())
        );
        assert_eq!(selections.1.get("java").unwrap(), None);
    }

    #[test]
    fn unsets_legacy_nested_selection_from_its_saved_root_even_without_exe() {
        let environment = TestKey::new("legacy-env");
        let selections = TestKey::new("legacy-selections");
        let root = TestTools::new(
            "legacy-custom",
            r"
[tools.CCQA]
exe = 'launcher\vendor\bin\ccqa.exe'
home_env = ['CCQA_HOME', 'MANUAL_HOME', 'EXPAND_HOME']
",
        );
        let home = root.0.join(r"CCQA\2.7");
        let bin = home.join(r"launcher\vendor\bin");
        let home = path_text(&home).unwrap();
        let bin = path_text(&bin).unwrap();
        let original = format!(r#"%USERPROFILE%\fixture;"C:\one;two";{bin}-keep"#);
        let selected_path = format!(
            r#""{}";{original}"#,
            bin.to_ascii_lowercase().replace('\\', "/")
        );
        for (name, value, kind) in [
            ("Path", selected_path.as_str(), REG_EXPAND_SZ),
            ("CCQA_HOME", home, REG_SZ),
            ("MANUAL_HOME", bin, REG_SZ),
            ("EXPAND_HOME", home, REG_EXPAND_SZ),
        ] {
            environment
                .1
                .write(name, Some(&RegistryValue::new(value, kind).unwrap()))
                .unwrap();
        }
        let saved = RegistryValue::new(bin, REG_SZ).unwrap();
        selections.1.write("ccqa", Some(&saved)).unwrap();
        assert!(
            unset_selection(
                &environment.1,
                &selections.1,
                "ccqa",
                Some(&bin.to_ascii_uppercase())
            )
            .unwrap()
        );
        assert_eq!(environment.1.get("CCQA_HOME").unwrap(), None);
        assert_eq!(
            environment.1.get("MANUAL_HOME").unwrap(),
            Some(RegistryValue::new(bin, REG_SZ).unwrap())
        );
        assert_eq!(
            environment.1.get("EXPAND_HOME").unwrap(),
            Some(RegistryValue::new(home, REG_EXPAND_SZ).unwrap())
        );
        assert_eq!(
            environment.1.get("Path").unwrap(),
            Some(RegistryValue::new(&original, REG_EXPAND_SZ).unwrap())
        );
        assert_eq!(selections.1.get("ccqa").unwrap(), None);

        // Switching from another install root can still retire Home names from its legacy rule.
        selections.1.write("ccqa", Some(&saved)).unwrap();
        environment
            .1
            .write(
                "CCQA_HOME",
                Some(&RegistryValue::new(home, REG_SZ).unwrap()),
            )
            .unwrap();
        let replacement = root.0.join(r"external\ccqa\2.8");
        let replacement = installation(
            path_text(&replacement).unwrap(),
            r"current\bin\ccqa.exe",
            &["NEW_HOME"],
        );
        apply(&environment.1, &selections.1, "ccqa", &replacement).unwrap();
        assert_eq!(environment.1.get("CCQA_HOME").unwrap(), None);
        assert_eq!(
            environment.1.get("NEW_HOME").unwrap(),
            Some(RegistryValue::new(path_text(&replacement.home).unwrap(), REG_SZ).unwrap())
        );
        assert!(unset_selection(&environment.1, &selections.1, "ccqa", None).unwrap());
        assert_eq!(environment.1.get("NEW_HOME").unwrap(), None);

        // The old record cannot establish ownership if the rule points at a different bin.
        fs::write(
            root.0.join("tools.toml"),
            "[tools.ccqa]\nexe = 'new-bin/ccqa.exe'\nhome_env = ['CCQA_HOME']\n",
        )
        .unwrap();
        let ambiguous_home = RegistryValue::new(home, REG_SZ).unwrap();
        selections.1.write("ccqa", Some(&saved)).unwrap();
        environment
            .1
            .write(
                "Path",
                Some(&RegistryValue::new(&selected_path, REG_SZ).unwrap()),
            )
            .unwrap();
        environment
            .1
            .write("CCQA_HOME", Some(&ambiguous_home))
            .unwrap();
        assert!(unset_selection(&environment.1, &selections.1, "ccqa", None).unwrap());
        assert_eq!(
            environment.1.get("CCQA_HOME").unwrap(),
            Some(ambiguous_home)
        );
        assert_eq!(
            environment.1.get("Path").unwrap(),
            Some(RegistryValue::new(&original, REG_SZ).unwrap())
        );
        assert_eq!(selections.1.get("ccqa").unwrap(), None);
    }

    #[test]
    fn unsets_recorded_homes_after_rule_changes_and_preserves_manual_values() {
        let environment = TestKey::new("changed-env");
        let selections = TestKey::new("changed-selections");
        let root = TestTools::new(
            "changed-custom",
            r"
[tools.ccqa]
exe = 'launcher\bin\ccqa.exe'
home_env = ['CCQA_HOME', 'SAME_HOME', 'EXPAND_HOME', 'MANUAL_HOME']
",
        );
        let installation =
            tools::rules(&root.0).unwrap()["ccqa"].installation(root.0.join(r"ccqa\2.7"));
        let home = path_text(&installation.home).unwrap();
        let bin = path_text(installation.exe.parent().unwrap()).unwrap();
        let same = RegistryValue::new(&home.to_ascii_uppercase(), REG_SZ).unwrap();
        let original = RegistryValue::new(r"C:\fixture-keep", REG_SZ).unwrap();
        environment.1.write("SAME_HOME", Some(&same)).unwrap();
        environment.1.write("Path", Some(&original)).unwrap();
        for _ in 0..2 {
            apply(&environment.1, &selections.1, "ccqa", &installation).unwrap();
        }
        assert_eq!(
            list_key_selections(&selections.1).unwrap(),
            vec![("ccqa".into(), bin.into())]
        );
        fs::write(
            root.0.join("tools.toml"),
            "[tools.ccqa]\nexe = 'new-bin/ccqa.exe'\nhome_env = ['NEW_HOME']\n",
        )
        .unwrap();
        let expanded = RegistryValue::new(home, REG_EXPAND_SZ).unwrap();
        let manual = RegistryValue::new(&format!(r"{home}\launcher"), REG_SZ).unwrap();
        environment.1.write("EXPAND_HOME", Some(&expanded)).unwrap();
        environment.1.write("MANUAL_HOME", Some(&manual)).unwrap();
        environment.1.write("NEW_HOME", Some(&same)).unwrap();

        assert!(unset_selection(&environment.1, &selections.1, "ccqa", Some(bin)).unwrap());
        assert_eq!(environment.1.get("CCQA_HOME").unwrap(), None);
        assert_eq!(environment.1.get("Path").unwrap(), Some(original));
        assert_eq!(
            environment.1.get("SAME_HOME").unwrap().as_ref(),
            Some(&same)
        );
        assert_eq!(environment.1.get("NEW_HOME").unwrap(), Some(same));
        assert_eq!(environment.1.get("MANUAL_HOME").unwrap(), Some(manual));
        assert_eq!(environment.1.get("EXPAND_HOME").unwrap(), Some(expanded));
        assert_eq!(selections.1.get("ccqa").unwrap(), None);
        assert_eq!(selections.1.get(&home_record_name("ccqa")).unwrap(), None);
    }
}
