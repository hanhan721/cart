use crate::Result;
use crate::messages::{choose, io_error};
use crate::tools::{self, Installation};
use std::collections::BTreeMap;
use std::ffi::{OsString, c_void};
use std::io;
use std::os::windows::ffi::OsStringExt;
use std::path::Path;
use std::ptr::{null, null_mut};

type Hkey = *mut c_void;
const HKEY_CURRENT_USER: Hkey = 0x8000_0001u32 as i32 as isize as Hkey;
const HKEY_LOCAL_MACHINE: Hkey = 0x8000_0002u32 as i32 as isize as Hkey;
const KEY_QUERY_VALUE: u32 = 1;
const KEY_SET_VALUE: u32 = 2;
const REG_SZ: u32 = 1;
const REG_EXPAND_SZ: u32 = 2;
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

#[link(name = "advapi32")]
unsafe extern "system" {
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
    fn RegOpenKeyExW(root: Hkey, name: *const u16, options: u32, access: u32, key: *mut Hkey) -> i32;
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
    fn OpenProcessToken(process: *mut c_void, access: u32, token: *mut *mut c_void) -> i32;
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
    fn GetCurrentProcess() -> *mut c_void;
    fn CloseHandle(handle: *mut c_void) -> i32;
}

#[link(name = "userenv")]
unsafe extern "system" {
    fn CreateEnvironmentBlock(block: *mut *mut u16, token: *mut c_void, inherit: i32) -> i32;
    fn DestroyEnvironmentBlock(block: *mut u16) -> i32;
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

pub fn set(tool: &str, installation: &Installation) -> Result<()> {
    for warning in set_reported(tool, installation)? {
        eprintln!("{warning}");
    }
    Ok(())
}

pub(crate) fn set_reported(tool: &str, installation: &Installation) -> Result<Vec<String>> {
    let (sid, _) = crate::daemon::identity()?;
    {
        let _lock = crate::project_lock::acquire_named(
            &format!("Global\\cart-user-env-{sid}"),
            choose(
                "Timed out waiting to update the user environment",
                "等待更新用户环境变量超时。",
            ),
        )?;
        let environment = Key::create("Environment", REG_OPTION_NON_VOLATILE)?;
        // Remember the old directory even after its installation has been removed.
        let selections = Key::create(GLOBAL_TOOLS, REG_OPTION_NON_VOLATILE)?;
        apply(&environment, &selections, tool, installation)?;
    }
    // Registry writes have committed. An unresponsive window cannot undo them.
    broadcast();
    Ok(match Key::open_at(HKEY_LOCAL_MACHINE, SYSTEM_ENVIRONMENT)
        .and_then(|key| system_environment_warnings(key.as_ref(), &installation.home_env))
    {
        Ok(warnings) => warnings,
        Err(error) => vec![format!(
            "{} {}",
            choose(
                "Warning: could not check system environment variables.",
                "警告：无法检查系统级环境变量。",
            ),
            io_error(&error),
        )],
    })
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

pub(crate) fn fresh_environment() -> io::Result<BTreeMap<String, (String, OsString)>> {
    let mut token = null_mut();
    // CreateEnvironmentBlock requires TOKEN_QUERY and TOKEN_DUPLICATE on a primary token.
    if unsafe { OpenProcessToken(GetCurrentProcess(), 0x0008 | 0x0002, &mut token) } == 0 {
        return Err(io::Error::last_os_error());
    }
    let mut block = null_mut();
    let created = if unsafe { CreateEnvironmentBlock(&mut block, token, 0) } == 0 {
        Err(io::Error::last_os_error())
    } else {
        Ok(())
    };
    unsafe { CloseHandle(token) };
    created?;

    let mut variables = BTreeMap::new();
    let mut start = block;
    // Win32 returns a double-NUL-terminated block of NUL-terminated name=value strings.
    unsafe {
        while *start != 0 {
            let mut end = start;
            while *end != 0 {
                end = end.add(1);
            }
            let entry = std::slice::from_raw_parts(start, end.offset_from(start) as usize);
            if let Some(split) = entry.iter().position(|&unit| unit == u16::from(b'='))
                && split > 0
                && let Ok(name) = String::from_utf16(&entry[..split])
            {
                variables.insert(name.to_uppercase(), (name, OsString::from_wide(&entry[split + 1..])));
            }
            start = end.add(1);
        }
        DestroyEnvironmentBlock(block);
    }
    Ok(variables)
}

pub(crate) fn setup_text(name: &str) -> io::Result<Option<String>> {
    Ok(match SetupState::open(false)? {
        Some(key) => key.text(name)?,
        None => None,
    })
}

pub(crate) enum SetupValue {
    Text(Option<String>),
    Number(Option<u32>),
}

pub(crate) struct SetupState(Key);

impl SetupState {
    pub fn open(write: bool) -> io::Result<Option<Self>> {
        let access = KEY_QUERY_VALUE | if write { KEY_SET_VALUE } else { 0 };
        Ok(Key::open_access(HKEY_CURRENT_USER, SETUP, access)?.map(Self))
    }

    pub fn text(&self, name: &str) -> io::Result<Option<String>> {
        Ok(self.0.get(name)?.map(|value| value.text))
    }

    pub fn number(&self, name: &str) -> io::Result<Option<u32>> {
        let name = wide(name);
        let mut number = 0u32;
        let mut size = size_of::<u32>() as u32;
        let result = unsafe { RegGetValueW(self.0.0, null(), name.as_ptr(), 0x10, null_mut(), (&mut number as *mut u32).cast(), &mut size) };
        if result == ERROR_FILE_NOT_FOUND { return Ok(None); }
        checked(result)?;
        Ok(Some(number))
    }

    pub fn apply(&self, changes: &[(&str, SetupValue)]) -> io::Result<()> {
        let before = changes.iter().map(|(name, value)| match value {
            SetupValue::Text(_) => self.text(name).map(SetupValue::Text),
            SetupValue::Number(_) => self.number(name).map(SetupValue::Number),
        }).collect::<io::Result<Vec<_>>>()?;
        for (index, (name, value)) in changes.iter().enumerate() {
            if let Err(error) = self.write(name, value) {
                for ((name, _), value) in changes[..index].iter().zip(&before).rev() {
                    if let Err(rollback) = self.write(name, value) {
                        return Err(io::Error::other(format!("{} ({error}; {rollback})", choose(
                            "Could not save or fully restore Cart's settings. Re-run Setup to repair the installation.",
                            "无法保存或完整恢复 Cart 设置。请重新运行安装程序修复。",
                        ))));
                    }
                }
                return Err(error);
            }
        }
        Ok(())
    }

    fn write(&self, name: &str, value: &SetupValue) -> io::Result<()> {
        match value {
            SetupValue::Text(Some(text)) => self.0.write(name, Some(&RegistryValue::new(text, REG_SZ)
                .map_err(|error| io::Error::other(error.to_string()))?)),
            SetupValue::Number(Some(number)) => {
                let name = wide(name);
                let raw = number.to_le_bytes();
                checked(unsafe { RegSetValueExW(self.0.0, name.as_ptr(), 0, 4, raw.as_ptr(), raw.len() as u32) })
            }
            SetupValue::Text(None) | SetupValue::Number(None) => self.0.write(name, None),
        }
    }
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
    // The saved bin can be below the version directory, including for custom tools.
    for (home, _) in selection_homes(tool, bin) {
        let Some(root) = home.parent().and_then(Path::parent) else {
            continue;
        };
        let Some(rule) = tools::rules(root)?.remove(tool) else {
            continue;
        };
        let installation = rule.installation(home.to_owned());
        let executable_bin = installation.exe.parent().and_then(Path::to_str);
        if executable_bin.is_some_and(|path| same_path(path, bin)) && installation.exe.is_file() {
            return Ok(installation);
        }
    }
    Err(unavailable().into())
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

pub fn unset(tool: &str, home_env: &[String]) -> Result<bool> {
    let (sid, _) = crate::daemon::identity()?;
    let removed = {
        let _lock = crate::project_lock::acquire_named(
            &format!("Global\\cart-user-env-{sid}"),
            choose(
                "Timed out waiting to update the user environment",
                "等待更新用户环境变量超时。",
            ),
        )?;
        let environment = Key::create("Environment", REG_OPTION_NON_VOLATILE)?;
        let selections = Key::create(GLOBAL_TOOLS, REG_OPTION_NON_VOLATILE)?;
        unset_selection(&environment, &selections, tool, home_env)?
    };
    if removed {
        broadcast();
    }
    Ok(removed)
}

fn unset_selection(
    environment: &Key,
    selections: &Key,
    tool: &str,
    home_env: &[String],
) -> Result<bool> {
    let Some(previous) = selections.get(tool)? else {
        return Ok(false);
    };
    let bin = previous.text;
    if let Some(old_path) = environment.get("Path")? {
        let cleaned = remove_path(&old_path.text, &bin);
        if cleaned != old_path.text {
            environment.write("Path", Some(&RegistryValue::new(&cleaned, old_path.kind)?))?;
        }
    }
    let home = Path::new(&bin).parent();
    for name in home_env {
        let Some(value) = environment.get(name)? else {
            continue;
        };
        let matches_home = home.is_some_and(|home| {
            home.to_str()
                .is_some_and(|text| same_path(&value.text, text))
        });
        if same_path(&value.text, &bin) || matches_home {
            environment.write(name, None)?;
        }
    }
    selections.write(tool, None)?;
    Ok(true)
}

fn remove_path(path: &str, bin: &str) -> String {
    let mut quoted = false;
    path.split(|character| {
        if character == '"' {
            quoted = !quoted;
        }
        character == ';' && !quoted
    })
    .filter(|entry| !same_path(entry, bin))
    .collect::<Vec<_>>()
    .join(";")
}

fn apply(environment: &Key, selections: &Key, tool: &str, install: &Installation) -> Result<()> {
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
    let path = new_path(
        old_path.as_ref().map_or("", |value| &value.text),
        previous_bin.as_ref().map(|value| value.text.as_str()),
        bin,
    );
    let mut changes = Vec::with_capacity(install.home_env.len() + 2);
    for name in &install.home_env {
        changes.push(Change {
            key: environment,
            name,
            before: environment.get(name)?,
            after: RegistryValue::new(home, REG_SZ)?,
        });
    }
    changes.push(Change {
        key: environment,
        name: "Path",
        before: old_path,
        after: RegistryValue::new(&path, path_kind)?,
    });
    changes.push(Change {
        key: selections,
        name: tool,
        before: previous_bin,
        after: RegistryValue::new(bin, REG_SZ)?,
    });
    changes.retain(|change| change.before.as_ref() != Some(&change.after));
    for (i, change) in changes.iter().enumerate() {
        if let Err(error) = change.key.write(change.name, Some(&change.after)) {
            let mut failed = Vec::new();
            for change in changes[..i].iter().rev() {
                if change
                    .key
                    .write(change.name, change.before.as_ref())
                    .is_err()
                {
                    failed.push(change.name);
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

fn new_path(path: &str, previous: Option<&str>, bin: &str) -> String {
    let mut entries = vec![if bin.contains(';') {
        format!("\"{bin}\"")
    } else {
        bin.to_owned()
    }];
    if !path.is_empty() {
        let mut quoted = false;
        let old_entries = path.split(|character| {
            if character == '"' {
                quoted = !quoted;
            }
            character == ';' && !quoted
        });
        entries.extend(
            old_entries
                .filter(|entry| {
                    !same_path(entry, bin) && !previous.is_some_and(|old| same_path(entry, old))
                })
                .map(str::to_owned),
        );
    }
    entries.join(";")
}

pub fn same_path(entry: &str, bin: &str) -> bool {
    const CSTR_EQUAL: i32 = 2;
    let normalized = |path: &str| {
        path.trim_matches('"')
            .trim_end_matches(['\\', '/'])
            .replace('/', "\\")
    };
    let entry = wide(&normalized(entry));
    let bin = wide(&normalized(bin));
    unsafe { CompareStringOrdinal(entry.as_ptr(), -1, bin.as_ptr(), -1, 1) == CSTR_EQUAL }
}

#[derive(Debug, PartialEq, Eq)]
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
    name: &'a str,
    before: Option<RegistryValue>,
    after: RegistryValue,
}

struct Key(Hkey);

impl Key {
    fn open(path: &str) -> io::Result<Option<Self>> {
        Self::open_at(HKEY_CURRENT_USER, path)
    }

    fn open_at(root: Hkey, path: &str) -> io::Result<Option<Self>> {
        Self::open_access(root, path, KEY_QUERY_VALUE)
    }

    fn open_access(root: Hkey, path: &str, access: u32) -> io::Result<Option<Self>> {
        let path = wide(path);
        let mut key = null_mut();
        let status = unsafe {
            RegOpenKeyExW(root, path.as_ptr(), 0, access, &mut key)
        };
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

impl Drop for Key {
    fn drop(&mut self) {
        unsafe { RegCloseKey(self.0) };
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
        assert!(error.contains(&bin) && error.contains("cart use -g"), "{error}");
    }

    #[test]
    fn restores_environment_values_when_recording_selection_fails() {
        let environment = TestKey::new("env");
        let selections = TestKey::new("selections");
        let original = RegistryValue::new(r"%USERPROFILE%\bin", REG_EXPAND_SZ).unwrap();
        environment.1.write("Path", Some(&original)).unwrap();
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
        let install = installation(r"D:\Tools\custom\1.0", r"bin\custom.exe", &["CUSTOM_HOME"]);
        let error = apply(&environment.1, &Key(read_only), "custom", &install).unwrap_err();
        assert_eq!(
            error.downcast_ref::<io::Error>().unwrap().raw_os_error(),
            Some(5)
        );
        assert_eq!(environment.1.get("Path").unwrap(), Some(original));
        assert_eq!(environment.1.get("CUSTOM_HOME").unwrap(), None);
    }

    #[test]
    fn unset_removes_selection_path_and_matching_home_values() {
        let environment = TestKey::new("env");
        let selections = TestKey::new("selections");
        let path = r"D:\Tools\java\25\bin;%USERPROFILE%\bin;D:\keep";
        environment
            .1
            .write("Path", Some(&RegistryValue::new(path, REG_EXPAND_SZ).unwrap()))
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
        let home_env = vec!["JAVA_HOME".into(), "JDK_HOME".into()];

        let removed = unset_selection(&environment.1, &selections.1, "java", &home_env).unwrap();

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
        let home_env = vec!["JAVA_HOME".into()];

        assert!(!unset_selection(&environment.1, &selections.1, "java", &home_env).unwrap());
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
}
