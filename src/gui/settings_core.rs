use super::core::tool_root;
use super::native::{self, Com};
use crate::messages::choose;
use crate::setup_shell::{self, PowerShell, ProfileBlock};
use crate::user_env::{self, SetupState, SetupValue};
use crate::{Result, daemon, display_error, project_lock};
use sha2::{Digest, Sha256};
use std::fs;
use std::io;
use std::path::{Path, PathBuf};

const CORE_PROFILE: ProfileKeys = ProfileKeys("ProfilePath", "ProfileCode", "ProfileCreated");
const LEGACY_PROFILE: ProfileKeys = ProfileKeys(
    "LegacyProfilePath",
    "LegacyProfileCode",
    "LegacyProfileCreated",
);
const SUPPORTED_PWSH: &str =
    "$PSVersionTable.PSEdition -eq 'Core' -and $PSVersionTable.PSVersion -ge [version]'7.2'";

#[derive(Clone, Copy)]
pub(super) enum Action {
    Read,
    Automatic(bool),
    Background(bool),
}

pub(super) struct Snapshot {
    pub installation: String,
    pub profile: String,
    pub daemon: String,
    pub profile_summary: String,
    pub daemon_summary: String,
    pub writable: bool,
    pub auto_requested: bool,
    pub daemon_requested: bool,
    pub can_enable_auto: bool,
    pub can_disable_auto: bool,
    pub can_enable_daemon: bool,
    pub can_disable_daemon: bool,
}

impl Snapshot {
    pub fn read() -> Self {
        match Self::read_owned() {
            Ok(snapshot) => snapshot,
            Err(error) => Self {
                installation: display_error(error.as_ref()),
                profile: choose(
                    "Automatic switching unavailable.",
                    "无法管理 PowerShell 自动切换。",
                )
                .into(),
                daemon: choose("Background settings unavailable.", "无法管理后台加速。").into(),
                profile_summary: choose("Status unavailable", "状态不可用").into(),
                daemon_summary: choose("Status unavailable", "状态不可用").into(),
                writable: false,
                auto_requested: false,
                daemon_requested: false,
                can_enable_auto: false,
                can_disable_auto: false,
                can_enable_daemon: false,
                can_disable_daemon: false,
            },
        }
    }

    fn read_owned() -> Result<Self> {
        let owner = Owner::find(false)?;
        let shell = setup_shell::installed_shell();
        let tracked = Profile::read(&owner.state, CORE_PROFILE)?;
        let auto_requested = owner.auto_requested()?;
        let daemon_requested = owner.daemon_requested()?;
        let current_profile = shell.as_ref().map(|shell| Path::new(&shell.profile));
        let recorded_profile = tracked.as_ref().map(|profile| profile.path.as_path());
        let used_profile = current_profile.or(recorded_profile);
        let matched = current_profile
            .zip(recorded_profile)
            .is_some_and(|(a, b)| same_path(a, b));
        let block = if let Some(tracked) = &tracked {
            setup_shell::inspect_profile(&tracked.path, &tracked.code)
                .map_err(|error| display_error(&error))
        } else {
            Ok(ProfileBlock::Missing)
        };
        let present = matches!(&block, Ok(ProfileBlock::Present));
        let shell_compatible = shell.as_ref().is_some_and(PowerShell::permits_activation);
        let shortcut_ready = native::programs_folder()
            .is_ok_and(|folder| folder.join("cart/Cart PowerShell.lnk").is_file());
        let profile_will_run =
            shell.as_ref().is_some_and(PowerShell::permits_profile) && matched && present;
        let mut profile = format!(
            "{} {}",
            choose("Preference", "偏好"),
            requested(auto_requested)
        );
        if let Some(shell) = &shell {
            profile.push_str(&format!(
                " · PowerShell {} · {}\r\n",
                shell.version, shell.policy
            ));
        } else {
            profile.push_str("\r\n");
        }
        if !shell_compatible || !shell.as_ref().is_some_and(PowerShell::permits_profile) {
            profile.push_str(&shell_problem(shell.as_ref()));
        } else if let Err(error) = &block {
            profile.push_str(error);
        } else if matches!(block, Ok(ProfileBlock::Changed)) {
            profile.push_str(choose(
                "The managed profile block was edited. Review it before changing this setting.",
                "受管理的配置块已被编辑。请检查该配置块后再修改此设置。",
            ));
        } else if profile_will_run {
            profile.push_str(choose(
                "The managed profile is active for new PowerShell terminals.",
                "新开的 PowerShell 终端会加载 Cart 配置。",
            ));
        } else if present {
            profile.push_str(choose(
                "The tracked profile differs from the profile PowerShell uses now.",
                "已记录的配置文件与当前 PowerShell 使用的文件不同。",
            ));
        } else {
            profile.push_str(choose(
                "PowerShell has no active Cart profile block.",
                "PowerShell 当前没有生效的 Cart 配置块。",
            ));
        }
        if let Some(path) = used_profile {
            profile.push_str(&format!("\r\n{}", path.display()));
        }
        if auto_requested && shell_compatible && !shortcut_ready {
            profile.push_str(choose(
                "\r\nThe Cart PowerShell Start menu shortcut is missing. Enable to restore it.",
                "\r\n开始菜单中的 Cart PowerShell 快捷方式缺失。点击启用可恢复。",
            ));
        }

        let loader = owner.loader();
        let existing_loader = loader.try_exists()?;
        let valid_loader = if existing_loader {
            fs::read(&loader)
                .ok()
                .zip(setup_shell::daemon_loader(&owner.executable()).ok())
                .is_some_and(|(existing, expected)| existing == expected)
        } else {
            false
        };
        let daemon_status = daemon::installed_status(&owner.executable());
        let owned_running = daemon_status.as_ref().is_ok_and(|status| status.own);
        let mut daemon_text = format!(
            "{} {}\r\n",
            choose("Preference", "偏好"),
            requested(daemon_requested)
        );
        daemon_text.push_str(if valid_loader && auto_requested && shell_compatible {
            if profile_will_run {
                choose(
                    "New PowerShell terminals start or reuse the shared cache.",
                    "新开的 PowerShell 终端会启动或复用共享缓存。",
                )
            } else {
                choose(
                    "The loader is ready for Cart PowerShell from Start.",
                    "开始菜单中的 Cart PowerShell 可加载共享缓存。",
                )
            }
        } else if existing_loader && !valid_loader {
            choose(
                "The installed background loader differs from Cart’s generated script.",
                "已安装的后台加载脚本与 Cart 生成的脚本不一致。",
            )
        } else if daemon_requested {
            choose(
                "Waiting for PowerShell automatic switching to be configured.",
                "等待配置 PowerShell 自动切换。",
            )
        } else {
            choose(
                "New terminals use their own cache.",
                "新开的终端各自使用本地缓存。",
            )
        });
        daemon_text.push_str("\r\n");
        match &daemon_status {
            Ok(status) => {
                daemon_text.push_str(if status.own {
                    choose(
                        "This installation’s background is running.",
                        "此安装的后台正在运行。",
                    )
                } else {
                    choose(
                        "This installation’s background is stopped.",
                        "此安装的后台未运行。",
                    )
                });
                if status.other {
                    daemon_text.push_str(choose(
                        " Another Cart installation is running in this session.",
                        " 当前登录会话有另一个 Cart 安装的后台在运行。",
                    ));
                }
            }
            Err(error) => daemon_text.push_str(&format!(
                "{} {}",
                choose(
                    "Unable to check the background process.",
                    "无法检查后台进程。"
                ),
                display_error(error.as_ref())
            )),
        }
        let installation = format!(
            "{} {}\r\n{} {}",
            choose("Programs", "程序目录"),
            owner.app.display(),
            choose("Tools", "工具目录"),
            owner.data.display()
        );
        Ok(Self {
            installation,
            profile,
            daemon: daemon_text,
            profile_summary: if profile_will_run {
                choose(
                    "Active in new PowerShell sessions",
                    "新开的 PowerShell 会话中生效",
                )
            } else if auto_requested {
                choose("Enabled · check configuration", "已启用 · 请检查配置")
            } else {
                choose("Disabled", "已关闭")
            }
            .into(),
            daemon_summary: format!(
                "{}  ·  {}",
                requested(daemon_requested),
                if daemon_status.is_err() {
                    choose("Runtime status unavailable", "运行状态不可用")
                } else if owned_running {
                    choose("Running", "正在运行")
                } else {
                    choose("Not running", "未运行")
                }
            ),
            writable: true,
            auto_requested,
            daemon_requested,
            can_enable_auto: shell_compatible
                && (!auto_requested
                    || !shortcut_ready
                    || (!profile_will_run
                        && shell.as_ref().is_some_and(PowerShell::permits_profile))),
            can_disable_auto: auto_requested || tracked.is_some(),
            can_enable_daemon: !daemon_requested
                || (auto_requested && shell_compatible && !valid_loader),
            can_disable_daemon: daemon_requested || existing_loader || owned_running,
        })
    }
}

fn requested(enabled: bool) -> &'static str {
    if enabled {
        choose("enabled", "已启用")
    } else {
        choose("disabled", "已关闭")
    }
}

struct Owner {
    state: SetupState,
    app: PathBuf,
    data: PathBuf,
}

impl Owner {
    fn find(write: bool) -> Result<Self> {
        let unavailable = || {
            choose(
                "Open Cart from this user’s installed Start menu entry to manage PowerShell and background settings.",
                "请从当前用户的开始菜单打开已安装的 Cart，以管理 PowerShell 和后台设置。",
            )
        };
        let state = SetupState::open(write)?.ok_or_else(unavailable)?;
        let app = PathBuf::from(state.text("AppDir")?.ok_or_else(unavailable)?);
        let data = PathBuf::from(state.text("DataDir")?.ok_or_else(unavailable)?);
        let directory = fs::canonicalize(&app).map_err(|_| unavailable())?;
        let current = fs::canonicalize(std::env::current_exe()?)?;
        let gui = app.join("cart-gui.exe");
        let cart = fs::canonicalize(app.join("cart.exe")).ok();
        if !app.is_absolute()
            || !data.is_absolute()
            || !data.is_dir()
            || current.parent() != Some(directory.as_path())
            || !gui.is_file()
            || fs::canonicalize(&gui)? != current
            || !cart
                .as_deref()
                .is_some_and(|cart| cart.parent() == Some(directory.as_path()))
        {
            return Err(unavailable().into());
        }
        let recorded_hash = state.text("CartGuiHash")?.ok_or_else(unavailable)?;
        let actual_hash = format!("{:x}", Sha256::digest(fs::read(&current)?));
        if !recorded_hash.eq_ignore_ascii_case(&actual_hash) {
            return Err(choose(
                "This copy of cart-gui.exe differs from the installed application. Restore it before editing installation settings.",
                "当前 cart-gui.exe 与安装记录不符。请先恢复已安装的桌面程序，再编辑设置。",
            ).into());
        }
        let active = tool_root()?;
        if !same_path(&data, &active) {
            return Err(choose(
                "CART_INSTALL_ROOT differs from this installation’s tool directory. Open Cart from Start after restoring the installed tool directory.",
                "CART_INSTALL_ROOT 与本次安装的工具目录不同。请恢复安装时的工具目录，再从开始菜单打开 Cart。",
            ).into());
        }
        Ok(Self { state, app, data })
    }

    fn executable(&self) -> PathBuf {
        self.app.join("cart.exe")
    }
    fn loader(&self) -> PathBuf {
        self.app.join("setup").join("cart-daemon-init.ps1")
    }
    fn auto_requested(&self) -> io::Result<bool> {
        Ok(self.state.number("IntegrationRequested")?.unwrap_or(0) != 0)
    }
    fn daemon_requested(&self) -> io::Result<bool> {
        Ok(self.state.number("DaemonRequested")?.unwrap_or(1) != 0)
    }
    fn notices(&self) -> io::Result<bool> {
        if let Some(value) = self.state.number("StartupNoticeRequested")? {
            return Ok(value != 0);
        }
        for key in [
            "ProfileCode",
            "LegacyProfileCode",
            "DesktopProfileCode",
            "CmdNoticePrefix",
        ] {
            if self.state.text(key)?.is_some_and(|value| {
                value.contains("startup-notice") || value.contains("cart-cmd-notice")
            }) {
                return Ok(true);
            }
        }
        Ok(false)
    }
}

fn same_path(left: &Path, right: &Path) -> bool {
    if let (Ok(left), Ok(right)) = (fs::canonicalize(left), fs::canonicalize(right)) {
        left == right
    } else if let (Some(left), Some(right)) = (left.to_str(), right.to_str()) {
        user_env::same_path(left, right)
    } else {
        left == right
    }
}

fn shell_problem(shell: Option<&PowerShell>) -> String {
    match shell {
        None => choose(
            "PowerShell 7.2 or newer was not found. Install it, then refresh.",
            "未找到 PowerShell 7.2 或更新版本。安装后请刷新。 ",
        )
        .into(),
        Some(shell) if !shell.supported() => choose(
            "Update PowerShell to version 7.2 or newer.",
            "请将 PowerShell 升级至 7.2 或更新版本。",
        )
        .into(),
        Some(shell) if shell.language != "FullLanguage" => format!(
            "{} {}",
            choose(
                "PowerShell language mode blocks Cart:",
                "PowerShell 语言模式阻止 Cart："
            ),
            shell.language
        ),
        Some(shell) => format!(
            "{} {}. {}",
            choose(
                "The PowerShell profile is blocked by execution policy",
                "以下执行策略阻止加载 PowerShell 配置"
            ),
            shell.policy,
            choose(
                "Cart PowerShell from Start can activate without a profile.",
                "可从开始菜单打开 Cart PowerShell，直接激活 Cart。"
            )
        ),
    }
}

#[derive(Clone, Copy)]
struct ProfileKeys(&'static str, &'static str, &'static str);

struct Profile {
    path: PathBuf,
    code: String,
    created: bool,
}

impl Profile {
    fn read(state: &SetupState, keys: ProfileKeys) -> Result<Option<Self>> {
        let path = state.text(keys.0)?.filter(|value| !value.is_empty());
        let code = state.text(keys.1)?.filter(|value| !value.is_empty());
        match (path, code) {
            (Some(path), Some(code)) if Path::new(&path).is_absolute() => Ok(Some(Self {
                path: path.into(),
                code,
                created: state.number(keys.2)?.unwrap_or(0) != 0,
            })),
            (None, None) => Ok(None),
            _ => Err(choose(
                "Cart’s profile ownership record is incomplete. Re-run Setup to repair it.",
                "Cart 配置文件归属记录不完整。请重新运行安装程序修复。",
            )
            .into()),
        }
    }

    fn record(
        profile: Option<&Self>,
        keys: ProfileKeys,
        changes: &mut Vec<(&'static str, SetupValue)>,
    ) {
        changes.extend([
            (
                keys.0,
                SetupValue::Text(
                    profile.map(|profile| profile.path.to_string_lossy().into_owned()),
                ),
            ),
            (
                keys.1,
                SetupValue::Text(profile.map(|profile| profile.code.clone())),
            ),
            (
                keys.2,
                SetupValue::Number(profile.map(|profile| u32::from(profile.created))),
            ),
        ]);
    }

    fn remove(&self, transaction: &mut Files) -> Result<()> {
        transaction.edit(&self.path, || {
            Ok(setup_shell::update_profile(
                &self.path,
                &self.code,
                false,
                self.created,
                None,
            )?)
        })
    }
}

fn literal(path: &Path) -> String {
    let mut escaped = String::from("'");
    for character in path.to_string_lossy().chars() {
        escaped.push(character);
        if matches!(
            character,
            '\'' | '\u{2018}' | '\u{2019}' | '\u{201a}' | '\u{201b}'
        ) {
            escaped.push(character);
        }
    }
    escaped.push('\'');
    escaped
}

// Keep the shortcut and profile command compatible with ActivationCode and PowerShellNotice in cart.iss.
fn activation(owner: &Owner) -> String {
    let exe = literal(&owner.executable());
    let loader = literal(&owner.loader());
    format!(
        "& {{ if (Test-Path -LiteralPath {loader}) {{ $cartInit = Get-Content -LiteralPath {loader} -Raw -Encoding utf8 -ErrorAction SilentlyContinue; if ($cartInit) {{ Invoke-Expression $cartInit; if ($null -ne $global:CartJavaSession.Installed) {{ return }} }} }}; if (Test-Path -LiteralPath {exe}) {{ $cartInit = & {exe} init pwsh | Out-String; if ($LASTEXITCODE -eq 0 -and $cartInit) {{ Invoke-Expression $cartInit }} }} }}"
    )
}

fn profile_command(owner: &Owner, activation: &str) -> Result<String> {
    let mut command = format!("if ({SUPPORTED_PWSH}) {{ {activation} }}");
    if owner.notices()? {
        let helper = literal(&owner.app.join("setup").join("cart-setup-helper.exe"));
        command.push_str(&format!(" else {{ if ($Host.Name -eq 'ConsoleHost') {{ & {{ $cartArgs = [Environment]::GetCommandLineArgs(); if ($cartArgs.Count -eq 1 -or ($cartArgs.Count -eq 2 -and $cartArgs[1] -match '^[-/]NoLogo$')) {{ & {helper} startup-notice }} }} }} }}"));
    }
    Ok(command)
}

pub(super) fn apply(action: Action, progress: impl Fn(&str)) -> Result<String> {
    if matches!(action, Action::Read) {
        return Ok(choose("Settings refreshed.", "设置状态已刷新。").into());
    }
    let (sid, _) = daemon::identity()?;
    let _lock = project_lock::acquire_named(
        &format!(r"Global\cart-settings-{sid}"),
        choose(
            "Wait for the other Cart settings window and try again.",
            "请等待另一个 Cart 窗口完成设置后重试。",
        ),
    )?;
    let owner = Owner::find(true)?;
    let shell = setup_shell::installed_shell();
    let mut files = Files::default();
    let result = match action {
        Action::Automatic(enabled) => change_automatic(&owner, shell.as_ref(), enabled, &mut files),
        Action::Background(enabled) => {
            change_background(&owner, shell.as_ref(), enabled, &mut files, progress)
        }
        Action::Read => unreachable!(),
    };
    match result {
        Ok(summary) => Ok(summary.into()),
        Err(error) => match files.rollback() {
            Ok(()) => Err(error),
            Err(rollback) => Err(format!(
                "{}\n{} {}",
                display_error(error.as_ref()),
                choose(
                    "Could not fully restore the prior files. Re-run Setup to repair Cart.",
                    "未能完整恢复原有文件。请重新运行安装程序修复 Cart。"
                ),
                display_error(rollback.as_ref())
            )
            .into()),
        },
    }
}

fn change_automatic(
    owner: &Owner,
    shell: Option<&PowerShell>,
    enabled: bool,
    files: &mut Files,
) -> Result<&'static str> {
    let _com = Com::initialize()?;
    let activation = activation(owner);
    let args = format!("-NoLogo -NoProfile -NoExit -Command \"{activation}\"");
    let shortcut = native::programs_folder()?.join("cart/Cart PowerShell.lnk");
    let shortcut_exists = shortcut.try_exists()?;
    let shortcut_owned = owner.state.number("ShortcutOwned")? == Some(1)
        && (!shortcut_exists
            || native::shortcut_arguments(&shortcut).is_ok_and(|current| current == args.as_str()));
    let tracked = Profile::read(&owner.state, CORE_PROFILE)?;
    let mut changes = vec![(
        "IntegrationRequested",
        SetupValue::Number(Some(u32::from(enabled))),
    )];

    if enabled {
        let Some(shell) = shell.filter(|shell| shell.permits_activation()) else {
            return Err(shell_problem(shell).into());
        };
        if shortcut_exists && !shortcut_owned {
            return Err(format!(
                "{}\n{}",
                choose(
                    "A different Cart PowerShell shortcut already exists. Move it and retry.",
                    "已存在其他来源的 Cart PowerShell 快捷方式。请移走后重试。"
                ),
                shortcut.display()
            )
            .into());
        }
        if shell.permits_profile() {
            let target = PathBuf::from(&shell.profile);
            let legacy = Profile::read(&owner.state, LEGACY_PROFILE)?;
            if let Some(legacy) = legacy.filter(|profile| same_path(&profile.path, &target)) {
                legacy.remove(files)?;
                Profile::record(None, LEGACY_PROFILE, &mut changes);
            }
            let prior = tracked
                .as_ref()
                .filter(|profile| same_path(&profile.path, &target));
            if prior.is_none()
                && let Some(profile) = &tracked
            {
                profile.remove(files)?;
            }
            let created = match prior {
                Some(profile) => profile.created,
                None => !target.try_exists()?,
            };
            let profile = Profile {
                path: target,
                code: profile_command(owner, &activation)?,
                created,
            };
            files.edit(&profile.path, || {
                Ok(setup_shell::update_profile(
                    &profile.path,
                    &profile.code,
                    true,
                    false,
                    prior.map(|profile| profile.code.as_str()),
                )?)
            })?;
            Profile::record(Some(&profile), CORE_PROFILE, &mut changes);
        }
        files.edit(&shortcut, || {
            create_shortcut(&shortcut, &shell.executable, &args)
        })?;
        changes.push(("ShortcutOwned", SetupValue::Number(Some(1))));
        change_loader(owner, owner.daemon_requested()?, files)?;
        owner.state.apply(&changes)?;
        if !shell.permits_profile() {
            return Ok(choose(
                "Use Cart PowerShell from Start. Execution policy still blocks automatic switching.",
                "请从开始菜单打开 Cart PowerShell。执行策略仍阻止自动切换。",
            ));
        }
        Ok(choose(
            "Automatic switching enabled. Open a new PowerShell terminal.",
            "已启用自动切换。请打开新的 PowerShell 终端。",
        ))
    } else {
        if let Some(profile) = &tracked {
            profile.remove(files)?;
        }
        if shortcut_exists && shortcut_owned {
            files.edit(&shortcut, || Ok(fs::remove_file(&shortcut)?))?;
        }
        Profile::record(None, CORE_PROFILE, &mut changes);
        changes.push(("ShortcutOwned", SetupValue::Number(None)));
        change_loader(owner, false, files)?;
        owner.state.apply(&changes)?;
        Ok(choose(
            "Automatic switching disabled for new terminals. Open terminals keep their current settings.",
            "已关闭新终端的自动切换。已打开的终端保留当前设置。",
        ))
    }
}

fn create_shortcut(path: &Path, shell: &Path, args: &str) -> Result<()> {
    fs::create_dir_all(path.parent().expect("shortcut directory"))?;
    let temp = path.with_extension(format!("cart-{}.lnk", std::process::id()));
    if temp.try_exists()? {
        return Err(io::Error::from(io::ErrorKind::AlreadyExists).into());
    }
    let written = native::save_shortcut(&temp, shell, args).and_then(|()| fs::rename(&temp, path));
    if written.is_err() {
        let _ = fs::remove_file(&temp);
    }
    Ok(written?)
}

fn change_background(
    owner: &Owner,
    shell: Option<&PowerShell>,
    enabled: bool,
    files: &mut Files,
    progress: impl Fn(&str),
) -> Result<&'static str> {
    let effective =
        enabled && owner.auto_requested()? && shell.is_some_and(PowerShell::permits_activation);
    change_loader(owner, effective, files)?;
    if !enabled {
        daemon::stop_installed_reported(&owner.executable(), |event| {
            if matches!(event, daemon::StopEvent::Stopping) {
                progress(choose(
                    "Stopping this installation’s background…",
                    "正在停止此安装的后台…",
                ));
            }
        })?;
    }
    owner.state.apply(&[(
        "DaemonRequested",
        SetupValue::Number(Some(u32::from(enabled))),
    )])?;
    Ok(if effective {
        choose(
            "Background acceleration enabled. It starts when Cart activates in a new terminal.",
            "已启用后台加速。Cart 在新终端中激活时会启动它。",
        )
    } else if enabled {
        choose(
            "Background preference saved. It takes effect once automatic switching is configured.",
            "已保存后台加速偏好。配置自动切换后生效。",
        )
    } else {
        choose(
            "Owned background stopped. Reopen existing terminals to load the new setting.",
            "已停止此安装的后台。请重新打开现有终端以加载新设置。",
        )
    })
}

fn change_loader(owner: &Owner, enabled: bool, files: &mut Files) -> Result<()> {
    let loader = owner.loader();
    files.edit(&loader, || {
        if enabled {
            setup_shell::write_daemon_loader(&owner.executable(), &loader)?;
        } else if loader.try_exists()? {
            fs::remove_file(&loader)?;
        }
        Ok(())
    })
}

fn read_file(path: &Path) -> io::Result<Option<Vec<u8>>> {
    match fs::symlink_metadata(path) {
        Ok(meta) if meta.is_file() && !meta.file_type().is_symlink() => fs::read(path).map(Some),
        Ok(_) => Err(io::Error::other(choose(
            "A managed file is not a regular file",
            "受管理的路径不是普通文件",
        ))),
        Err(error) if error.kind() == io::ErrorKind::NotFound => Ok(None),
        Err(error) => Err(error),
    }
}

struct Edit {
    path: PathBuf,
    before: Option<Vec<u8>>,
    after: Option<Vec<u8>>,
}

#[derive(Default)]
struct Files(Vec<Edit>);

impl Files {
    fn edit(&mut self, path: &Path, change: impl FnOnce() -> Result<()>) -> Result<()> {
        let before = read_file(path)?;
        change()?;
        let after = read_file(path)?;
        if before != after {
            self.0.push(Edit {
                path: path.to_owned(),
                before,
                after,
            });
        }
        Ok(())
    }

    fn rollback(self) -> Result<()> {
        let mut first_error = None;
        for edit in self.0.into_iter().rev() {
            let undone = (|| -> Result<()> {
                if read_file(&edit.path)? != edit.after {
                    return Err(format!(
                        "{} {}",
                        choose(
                            "File changed during the update",
                            "更新期间文件发生了其他改动"
                        ),
                        edit.path.display()
                    )
                    .into());
                }
                match edit.before {
                    Some(before) => setup_shell::write_replace(&edit.path, &before)?,
                    None => fs::remove_file(&edit.path)?,
                }
                Ok(())
            })();
            if let Err(error) = undone {
                first_error.get_or_insert(error);
            }
        }
        first_error.map_or(Ok(()), Err)
    }
}
