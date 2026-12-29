use crate::setup_shell::{self, PowerShell};
use crate::user_env::{SetupKey, SetupValue::*};
use crate::{
    Result, choose, daemon, display_error, format_message, messages, project_lock, shims, tools,
};
use std::env;
use std::fs;
use std::io;
use std::os::windows::{fs::MetadataExt, process::CommandExt};
use std::path::{Path, PathBuf};
use std::process::Command;

const LOADER: &str = "setup/cart-daemon-init.ps1";
const REPARSE_POINT: u32 = 0x400;

#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug)]
pub enum Language {
    English,
    SimplifiedChinese,
}

impl Language {
    pub fn current() -> Self {
        if messages::chinese() {
            Self::SimplifiedChinese
        } else {
            Self::English
        }
    }

    pub fn name(self) -> &'static str {
        match self {
            Self::English => "English",
            Self::SimplifiedChinese => "简体中文",
        }
    }

    pub fn save(self) -> std::result::Result<(), String> {
        let locale = match self {
            Self::English => "en",
            Self::SimplifiedChinese => "zh-CN",
        };
        let write = || -> io::Result<()> {
            let path = messages::language_file()?;
            let setup = path.parent().ok_or(io::ErrorKind::InvalidInput)?;
            if !ordinary(setup, true)? {
                fs::create_dir(setup)?;
            }
            ordinary(&path, false)?;
            setup_shell::write_replace(&path, locale.as_bytes())
        };
        write().map_err(|error| display_error(&error))?;
        messages::set_locale(locale);
        Ok(())
    }
}

fn install_required() -> &'static str {
    choose(
        "Run Setup for this account to manage terminal integration.",
        "当前程序目录不属于此账户的 Cart 安装。请运行安装程序后再管理终端集成。",
    )
}

fn profile_hint() -> &'static str {
    choose(
        "The PowerShell profile path or Cart ownership record changed. Run Setup again.",
        "PowerShell profile 路径或 Cart 归属记录已变化，请重新运行安装程序。",
    )
}

fn loader_changed() -> &'static str {
    choose(
        "The background script differs from Cart's version. Run Setup again.",
        "后台加载脚本与当前 Cart 生成的内容不同，请重新运行安装程序修复。",
    )
}

pub struct Setting {
    pub enabled: bool,
    pub editable: bool,
    pub detail: String,
}

impl Setting {
    fn unavailable(detail: impl Into<String>) -> Self {
        Self {
            enabled: false,
            editable: false,
            detail: detail.into(),
        }
    }
}

pub struct Status {
    pub directory: PathBuf,
    pub cli: bool,
    pub managed: bool,
    pub profile: Setting,
    pub background: Setting,
    pub launchers: Vec<String>,
}

fn directory() -> Result<PathBuf> {
    let executable = env::current_exe()?;
    Ok(executable
        .parent()
        .ok_or(choose(
            "Cannot locate the Cart program folder.",
            "无法确定 Cart 程序目录。",
        ))?
        .to_owned())
}

pub(crate) fn ordinary(path: &Path, directory: bool) -> io::Result<bool> {
    match fs::symlink_metadata(path) {
        Ok(metadata)
            if metadata.file_attributes() & REPARSE_POINT == 0
                && (if directory {
                    metadata.is_dir()
                } else {
                    metadata.is_file()
                }) =>
        {
            Ok(true)
        }
        Ok(_) => Err(io::Error::other(format_message!(
            "Unsupported path type or reparse point: {}",
            "路径类型或重解析点不受支持：{}",
            path.display()
        ))),
        Err(error) if error.kind() == io::ErrorKind::NotFound => Ok(false),
        Err(error) => Err(error),
    }
}

fn same_location(left: &Path, right: &Path) -> bool {
    match (left.canonicalize(), right.canonicalize()) {
        (Ok(left), Ok(right)) => {
            crate::user_env::same_path(&left.to_string_lossy(), &right.to_string_lossy())
        }
        _ => false,
    }
}

fn managed(directory: &Path, key: &SetupKey) -> Result<bool> {
    Ok(key.text("AppDir")?.is_some_and(|path| {
        let path = Path::new(&path);
        path.is_absolute() && same_location(path, directory)
    }) && ordinary(&directory.join("setup"), true)?
        && ordinary(&directory.join("cart.exe"), false)?)
}

fn shell() -> Result<PowerShell> {
    let (supported, legacy) = setup_shell::installed_shells();
    supported.ok_or_else(|| {
        match legacy {
            Some(shell) => format_message!(
                "PowerShell {} detected. Auto-switching requires 7.2 or later.",
                "检测到 PowerShell {}；自动切换需要 7.2 或更新版本。",
                shell.version
            ),
            None => choose(
                "PowerShell 7 unavailable. Install PowerShell 7.2 or later.",
                "未找到可用的 PowerShell 7。请安装 PowerShell 7.2 或更新版本。",
            )
            .into(),
        }
        .into()
    })
}

fn recorded_profile(key: &SetupKey) -> Result<Option<(PathBuf, String, bool)>> {
    match (key.text("ProfilePath")?, key.text("ProfileCode")?) {
        (None, None) => Ok(None),
        (Some(path), Some(code)) if Path::new(&path).is_absolute() && !code.is_empty() => Ok(Some(
            (path.into(), code, key.number("ProfileCreated")? == Some(1)),
        )),
        _ => Err(profile_hint().into()),
    }
}

fn profile_state(key: &SetupKey, shell: &PowerShell) -> Result<Setting> {
    let recorded = recorded_profile(key)?;
    let enabled = if let Some((path, code, _)) = &recorded {
        if !crate::user_env::same_path(&shell.profile, &path.to_string_lossy()) {
            return Err(profile_hint().into());
        }
        setup_shell::profile_present(path, code)?
    } else {
        false
    };
    let detail = if !shell.can_edit_profile() {
        format_message!(
            "PowerShell {} · {} / {}. Use the CLI or the Cart PowerShell shortcut if available.",
            "PowerShell {} · {} / {}。可使用 CLI。若已有 Cart PowerShell 快捷方式，可尝试手动激活。",
            shell.version,
            shell.language,
            shell.policy
        )
    } else if enabled {
        format_message!(
            "PowerShell {} · Applies to new terminals. {}",
            "PowerShell {} · 对新打开的终端生效。{}",
            shell.version,
            shell.executable.display()
        )
    } else if key.number("IntegrationRequested")? == Some(1) {
        choose(
            "Enabled in Setup, but the profile block is missing.",
            "安装曾请求启用，当前 profile 中没有对应配置块。",
        )
        .into()
    } else {
        format_message!(
            "PowerShell {} · CLI available in new terminals.",
            "PowerShell {} · 新终端可用 CLI。",
            shell.version
        )
    };
    Ok(Setting {
        enabled: enabled && shell.can_edit_profile(),
        editable: shell.can_edit_profile(),
        detail,
    })
}

fn background_enabled(directory: &Path, key: &SetupKey) -> Result<bool> {
    let loader = ordinary(&directory.join(LOADER), false)?;
    let requested = key.number("DaemonRequested")?;
    if loader && requested == Some(0) {
        return Err(choose(
            "Background cache disabled, but its PowerShell script remains. Run Setup again.",
            "后台设置已关闭，但仍存在 PowerShell 后台加载脚本。请重新运行安装程序修复。",
        )
        .into());
    }
    Ok(loader)
}

fn background_state(directory: &Path, key: &SetupKey, start: bool) -> Result<Setting> {
    let enabled = background_enabled(directory, key)?;
    let detail = if !enabled {
        if key.number("DaemonRequested")? == Some(1) {
            choose(
                "Startup script missing. Cart is using local data.",
                "安装曾请求启用，当前没有加载脚本。Cart 正在使用本地回退。",
            )
            .into()
        } else {
            choose(
                "Uses local data and temporary install processes.",
                "日常操作使用本地回退，安装仍使用临时进程。",
            )
            .into()
        }
    } else {
        let exe = directory.join("cart.exe");
        let loader = directory.join(LOADER);
        if fs::read(&loader)? != setup_shell::daemon_loader(&exe)? {
            return Err(loader_changed().into());
        }
        let available = (|| -> Result<bool> {
            if daemon::available()? {
                return Ok(true);
            }
            if !start {
                return Ok(false);
            }
            run_cli(&exe, &["--launch"], None, None)?;
            for _ in 0..20 {
                std::thread::sleep(std::time::Duration::from_millis(25));
                if daemon::available()? {
                    return Ok(true);
                }
            }
            Ok(false)
        })();
        match available {
            Ok(true) => choose(
                "Background cache ready for this session.",
                "当前登录会话中的 Cart 后台可用。",
            )
            .into(),
            Ok(false) => choose(
                "Background cache not ready. Using local data.",
                "当前登录会话的 Cart 后台尚未就绪，日常操作使用本地回退。",
            )
            .into(),
            Err(error) => format_message!(
                "Background cache unavailable. Using local data. {}",
                "后台不可用，日常操作使用本地回退。{}",
                display_error(&*error)
            ),
        }
    };
    Ok(Setting {
        enabled,
        editable: true,
        detail,
    })
}

pub fn status(root: Option<&Path>, start_background: bool) -> std::result::Result<Status, String> {
    let read = || -> Result<Status> {
        let directory = directory()?;
        let executable = directory.join("cart.exe");
        let cli_file = ordinary(&executable, false);
        let cli = matches!(&cli_file, Ok(true));
        let state = (|| -> Result<SetupKey> {
            let key = SetupKey::open(false)?.ok_or_else(install_required)?;
            if !managed(&directory, &key)? {
                return Err(install_required().into());
            }
            Ok(key)
        })();
        let (profile, background) = match &state {
            Ok(key) => (
                shell().and_then(|shell| profile_state(key, &shell)),
                background_state(&directory, key, start_background),
            ),
            Err(error) => (
                Err(display_error(&**error).into()),
                Err(display_error(&**error).into()),
            ),
        };
        let launchers = match (cli_file, root) {
            (Ok(true), Some(root)) => shims::status(root, &executable).unwrap_or_else(|error| {
                vec![format_message!(
                    "Cannot read launcher status: {}",
                    "无法读取启动器状态：{}",
                    display_error(&*error)
                )]
            }),
            (Ok(true), None) => vec![
                choose(
                    "Set CART_INSTALL_ROOT first.",
                    "请先设置 CART_INSTALL_ROOT。",
                )
                .into(),
            ],
            (Ok(false), _) => vec![format_message!(
                "Cart CLI not found: {}",
                "找不到同目录 CLI：{}",
                executable.display()
            )],
            (Err(error), _) => vec![format_message!(
                "Cannot read Cart CLI: {} · {}",
                "无法读取同目录 CLI：{} · {}",
                executable.display(),
                display_error(&error)
            )],
        };
        Ok(Status {
            directory,
            cli,
            managed: state.is_ok(),
            launchers,
            profile: profile.unwrap_or_else(|error| Setting::unavailable(display_error(&*error))),
            background: background
                .unwrap_or_else(|error| Setting::unavailable(display_error(&*error))),
        })
    };
    read().map_err(|error| display_error(&*error))
}

pub fn set_terminal(profile: bool, enabled: bool) -> std::result::Result<(), String> {
    let update = || -> Result<()> {
        let directory = directory()?;
        let _lock = project_lock::acquire_named(
            "Local\\cart-setup-settings",
            choose(
                "Timed out updating terminal settings.",
                "等待更新终端设置超时。",
            ),
        )?;
        let key = SetupKey::open(true)?.ok_or_else(install_required)?;
        if !managed(&directory, &key)? {
            return Err(install_required().into());
        }
        let exe = directory.join("cart.exe");
        if profile {
            set_profile(&key, &exe, &shell()?, enabled)
        } else {
            set_background(&directory, &key, &exe, enabled)
        }
    };
    update().map_err(|error| display_error(&*error))
}

fn set_profile(key: &SetupKey, exe: &Path, shell: &PowerShell, enabled: bool) -> Result<()> {
    if !shell.can_edit_profile() {
        return Err(profile_state(key, shell)?.detail.into());
    }
    let recorded = recorded_profile(key)?;
    let path = Path::new(&shell.profile);
    if recorded.as_ref().is_some_and(|(old, _, _)| {
        !crate::user_env::same_path(&shell.profile, &old.to_string_lossy())
    }) {
        return Err(profile_hint().into());
    }
    if !enabled {
        let Some((path, code, created)) = recorded else {
            return Ok(());
        };
        return key.apply(&[("IntegrationRequested", Number(0))], || {
            setup_shell::update_profile(&path, &code, false, created, None)?;
            Ok(())
        });
    }
    let (code, created) = if let Some((_, code, created)) = recorded {
        (code, created)
    } else {
        let notice = key.number("StartupNoticeRequested")? == Some(1);
        (
            setup_shell::profile_command(exe, notice)?,
            !ordinary(path, false)?,
        )
    };
    key.apply(
        &[
            ("ProfilePath", Text(shell.profile.clone())),
            ("ProfileCode", Text(code.clone())),
            ("ProfileCreated", Number(u32::from(created))),
            ("IntegrationRequested", Number(1)),
        ],
        || {
            setup_shell::update_profile(path, &code, true, false, None)?;
            Ok(())
        },
    )
}

fn set_background(directory: &Path, key: &SetupKey, exe: &Path, enabled: bool) -> Result<()> {
    let loader = directory.join(LOADER);
    update_background(key, &loader, enabled, || {
        Ok(setup_shell::daemon_loader(exe)?)
    })?;
    if !enabled {
        run_cli(exe, &["--stop-installed-daemon"], None, None).map_err(|error| {
            format_message!(
                "Cache disabled, but the background process could not be stopped. {}",
                "后台加速已关闭，但停止此安装的后台进程失败。{}",
                display_error(&*error)
            )
        })?;
    }
    Ok(())
}

fn update_background(
    key: &SetupKey,
    loader: &Path,
    enabled: bool,
    generate: impl FnOnce() -> Result<Vec<u8>>,
) -> Result<()> {
    let exists = ordinary(loader, false)?;
    let expected = (exists || enabled).then(generate).transpose()?;
    if exists && fs::read(loader)? != expected.as_deref().unwrap_or_default() {
        return Err(loader_changed().into());
    }
    key.apply(&[("DaemonRequested", Number(u32::from(enabled)))], || {
        if enabled && !exists {
            setup_shell::write_with(
                loader,
                expected.as_deref().unwrap_or_default(),
                |temporary| shims::rename_new(temporary, loader),
            )?;
        }
        if !enabled && exists {
            if fs::read(loader)? != expected.as_deref().unwrap_or_default() {
                return Err(choose(
                    "The background script changed during the update.",
                    "后台加载脚本在更新期间发生了变化。",
                )
                .into());
            }
            fs::remove_file(loader)?;
        }
        Ok(())
    })
}

pub struct RulesFile {
    pub path: PathBuf,
    original: Option<String>,
}

impl RulesFile {
    pub fn text(&self) -> &str {
        self.original
            .as_deref()
            .unwrap_or("")
            .trim_start_matches('\u{feff}')
    }
    pub fn exists(&self) -> bool {
        self.original.is_some()
    }
}

fn read_rules(path: &Path) -> io::Result<Option<String>> {
    ordinary(path, false)?
        .then(|| fs::read_to_string(path))
        .transpose()
}

pub fn load_rules(root: &Path) -> std::result::Result<RulesFile, String> {
    let path = root.join("tools.toml");
    let original = read_rules(&path).map_err(|error| crate::read_error(&path, error))?;
    if original.as_ref().is_some_and(|text| text.contains('\0')) {
        return Err(choose(
            "Remove null characters from tools.toml in an external editor and try again.",
            "tools.toml 含有空字符，请使用外部编辑器修正后重试。",
        )
        .into());
    }
    Ok(RulesFile { path, original })
}

pub fn save_rules(file: &RulesFile, edited: &str) -> std::result::Result<bool, String> {
    save_with_icon(file, edited, None).map(|(changed, _)| changed)
}
pub fn save_with_icon(
    file: &RulesFile,
    edited: &str,
    upload: Option<&super::custom::Upload>,
) -> std::result::Result<(bool, bool), String> {
    let save = || -> Result<(bool, bool)> {
        let path = &file.path;
        let root = path
            .parent()
            .ok_or(choose("Invalid tools folder.", "工具目录无效。"))?;
        tools::check_root(root)?;
        let _lock = project_lock::acquire_rules(root)?;
        let check_original = || -> io::Result<()> {
            if read_rules(path)? == file.original {
                return Ok(());
            }
            Err(io::Error::other(choose(
                "Another program changed tools.toml. Reopen the editor.",
                "tools.toml 已被其他程序修改。请重新打开编辑器。",
            )))
        };
        check_original()?;
        let normalize = |text: &str| text.replace("\r\n", "\n");
        // A Win32 multiline edit can normalize newlines before returning the text.
        let text = normalize(edited.trim_start_matches('\u{feff}'));
        let sync = super::custom::validate_change(file, &text)?;
        let created = upload
            .map(|image| super::custom::store_icon(root, image))
            .transpose()?
            .flatten();
        if text == normalize(file.text()) {
            return Ok((false, false));
        }
        if let Err(error) = crate::replace_toml_text(
            path,
            &text,
            file.original.as_deref().unwrap_or(""),
            |temporary| {
                check_original()?;
                if file.exists() {
                    fs::rename(temporary, path)
                } else {
                    shims::rename_new(temporary, path)
                }
            },
        ) {
            if let Some(path) = created {
                let _ = fs::remove_file(path);
            }
            return Err(error.into());
        }
        super::custom::clean_icons(file, &text);
        let _ = daemon::refresh_inventory(root);
        Ok((true, sync))
    };
    save().map_err(|error| display_error(&*error))
}

pub fn refresh_launchers(root: &Path) -> std::result::Result<(), String> {
    (|| -> Result<()> {
        let directory = directory()?;
        let key = SetupKey::open(false)?.ok_or_else(install_required)?;
        if !managed(&directory, &key)? {
            return Err(install_required().into());
        }
        run_cli(&directory.join("cart.exe"), &["refresh"], Some(root), None)
    })()
    .map_err(|error| display_error(&*error))
}

pub struct Diagnosis {
    pub passed: bool,
    pub lines: Vec<String>,
}

pub fn diagnose(root: &Path, project: &Path) -> std::result::Result<Diagnosis, String> {
    (|| -> Result<Diagnosis> {
        let exe = directory()?.join("cart.exe");
        let output = cli(&exe, &["doctor"], Some(root), Some(project))?;
        let mut lines = vec![format_message!(
            "Project folder  {}",
            "项目目录　{}",
            project.display()
        )];
        for stream in [&output.stdout, &output.stderr] {
            lines.extend(String::from_utf8_lossy(stream).lines().map(str::to_owned));
        }
        if !output.status.success() {
            lines.push(format_message!(
                "Exit status  {}",
                "退出状态　{}",
                output.status
            ));
        }
        Ok(Diagnosis {
            passed: output.status.success(),
            lines,
        })
    })()
    .map_err(|error| display_error(&*error))
}

fn cli(
    exe: &Path,
    args: &[&str],
    root: Option<&Path>,
    cwd: Option<&Path>,
) -> Result<std::process::Output> {
    if !ordinary(exe, false)? {
        return Err(format_message!(
            "Cart CLI not found: {}",
            "找不到同目录的 Cart CLI：{}",
            exe.display()
        )
        .into());
    }
    let mut command = Command::new(exe);
    command.args(args).creation_flags(0x0800_0000);
    if let Some(root) = root {
        command.env("CART_INSTALL_ROOT", root);
    }
    if let Some(cwd) = cwd {
        command.current_dir(cwd);
    }
    Ok(command.output().map_err(|error| {
        format_message!(
            "Cannot run {}: {}",
            "无法运行 {}：{}",
            exe.display(),
            display_error(&error)
        )
    })?)
}

fn run_cli(exe: &Path, args: &[&str], root: Option<&Path>, cwd: Option<&Path>) -> Result<()> {
    let output = cli(exe, args, root, cwd)?;
    if !output.status.success() {
        let detail = String::from_utf8_lossy(&output.stderr);
        return Err(format!(
            "cart {} · {} · {}",
            args.join(" "),
            output.status,
            detail.trim()
        )
        .into());
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    struct Fixture(PathBuf);

    impl Fixture {
        fn new(case: &str) -> Self {
            let path = Path::new(env!("CARGO_MANIFEST_DIR"))
                .join("target/release-45-qa")
                .join(format!("{case}-{}", std::process::id()));
            fs::create_dir_all(&path).unwrap();
            Self(path)
        }
    }

    impl Drop for Fixture {
        fn drop(&mut self) {
            let _ = fs::remove_dir_all(&self.0);
        }
    }

    #[test]
    fn rules_save_validates_and_retains_bom_comments_and_external_edits() {
        let fixture = Fixture::new("rules");
        let path = fixture.0.join("tools.toml");
        let absent = load_rules(&fixture.0).unwrap();
        assert!(!absent.exists());
        assert!(!save_rules(&absent, "").unwrap());
        let before = "\u{feff}# 用户配置\r\n[tools.probe]\r\nexe = 'bin/probe.exe'\r\n";
        fs::write(&path, before).unwrap();
        assert!(save_rules(&absent, "# new file").is_err());
        let file = load_rules(&fixture.0).unwrap();
        assert!(save_rules(&file, "[tools.probe]\nexe = '../probe.exe'\n").is_err());
        assert_eq!(fs::read_to_string(&path).unwrap(), before);
        let edit = format!(
            "{}version_args = ['-v']\n",
            file.text().replace("\r\n", "\n")
        );
        assert!(save_rules(&file, &edit).unwrap());
        let after = format!("{before}version_args = ['-v']\r\n");
        assert_eq!(fs::read_to_string(&path).unwrap(), after);
        assert!(save_rules(&file, "# stale draft").is_err());
        assert_eq!(fs::read_to_string(&path).unwrap(), after);
    }

    #[test]
    fn legacy_setup_profile_and_background_round_trip_in_private_hive() {
        let fixture = Fixture::new("terminal");
        let directory = &fixture.0;
        let hive = directory.join("qa.hiv");
        let key = SetupKey::isolated(&hive).unwrap();
        let profile = directory.join("Profile.ps1");
        let executable = directory.join("cart.exe");
        fs::create_dir(directory.join("setup")).unwrap();
        let shell = PowerShell {
            executable: directory.join("pwsh.exe"),
            profile: profile.display().to_string(),
            version: "7.4.3".into(),
            language: "FullLanguage".into(),
            policy: "RemoteSigned".into(),
        };
        let noncart =
            "# 用户配置\r\n# >>> another setup >>>\r\n$env:QA = 'kept'\r\n# <<< another setup <<<";
        let bytes = [0xfeff]
            .into_iter()
            .chain(noncart.encode_utf16())
            .flat_map(u16::to_le_bytes)
            .collect::<Vec<_>>();
        fs::write(&profile, &bytes).unwrap();
        let legacy_code = "if ($true) { 'legacy Cart activation' }";
        setup_shell::update_profile(&profile, legacy_code, true, false, None).unwrap();
        let configured = fs::read(&profile).unwrap();
        key.apply(
            &[
                ("IntegrationRequested", Number(1)),
                ("ProfilePath", Text(shell.profile.clone())),
                ("ProfileCode", Text(legacy_code.into())),
                ("StartupNoticeRequested", Number(1)),
            ],
            || Ok(()),
        )
        .unwrap();
        assert!(profile_state(&key, &shell).unwrap().enabled);
        set_profile(&key, &executable, &shell, false).unwrap();
        assert_eq!(fs::read(&profile).unwrap(), bytes);
        assert_eq!(key.number("IntegrationRequested").unwrap(), Some(0));
        drop(key);

        let key = SetupKey::isolated(&hive).unwrap();
        assert!(!profile_state(&key, &shell).unwrap().enabled);
        set_profile(&key, &executable, &shell, true).unwrap();
        assert_eq!(fs::read(&profile).unwrap(), configured);
        assert_eq!(key.number("StartupNoticeRequested").unwrap(), Some(1));
        let mut restricted = shell;
        restricted.policy = "AllSigned".into();
        assert!(!profile_state(&key, &restricted).unwrap().editable);
        assert!(set_profile(&key, &executable, &restricted, false).is_err());
        assert_eq!(fs::read(&profile).unwrap(), configured);

        let loader = directory.join(LOADER);
        let expected = || Ok(b"owned loader bytes".to_vec());
        fs::write(&loader, expected().unwrap()).unwrap(); // Legacy loader without a DWORD.
        assert!(background_enabled(directory, &key).unwrap());
        update_background(&key, &loader, false, expected).unwrap();
        assert!(!background_enabled(directory, &key).unwrap());
        assert_eq!(key.number("DaemonRequested").unwrap(), Some(0));
        update_background(&key, &loader, true, expected).unwrap();
        assert!(background_enabled(directory, &key).unwrap());
        fs::write(&loader, b"external edit").unwrap();
        assert!(update_background(&key, &loader, false, expected).is_err());
        assert_eq!(fs::read(&loader).unwrap(), b"external edit");
        assert_eq!(key.number("DaemonRequested").unwrap(), Some(1));
    }
}
