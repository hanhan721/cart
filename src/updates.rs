use crate::{CART_VERSION, Result, choose, display_error, format_message};
use serde_json::{Value, json};
use std::ffi::OsString;
use std::fs::{self, File, OpenOptions, TryLockError};
use std::io::{self, IsTerminal};
use std::os::windows::process::CommandExt;
use std::path::PathBuf;
use std::process::{Command, Stdio};
use std::time::{SystemTime, UNIX_EPOCH};

const API: &str = "https://api.github.com/repos/hanhan721/cart/releases/latest";
const RELEASE_PAGE: &str = "https://github.com/hanhan721/cart/releases/tag/";
const CHECK_INTERVAL: u64 = 24 * 60 * 60;
pub(crate) const WORKER: &str = "--cart-update-worker-v1";
pub(crate) const SUPPRESS: &str = "--no-cart-update-notice";

#[derive(Clone, Debug)]
pub struct Release {
    tag: String,
    version: Vec<u32>,
}

impl Release {
    fn parse(tag: &str) -> Option<Self> {
        let number = tag.strip_prefix('v').unwrap_or(tag);
        if number.len() > 64 {
            return None;
        }
        let mut version = number
            .split('.')
            .map(|part| {
                if !part.bytes().all(|byte| byte.is_ascii_digit()) {
                    return None;
                }
                part.parse::<u32>().ok()
            })
            .collect::<Option<Vec<_>>>()?;
        while version.len() > 1 && version.last() == Some(&0) {
            version.pop();
        }
        Some(Self {
            tag: tag.into(),
            version,
        })
    }

    pub fn version(&self) -> &str {
        self.tag.strip_prefix('v').unwrap_or(&self.tag)
    }

    pub fn page(&self) -> String {
        format!("{RELEASE_PAGE}{}", self.tag)
    }

    fn key(&self) -> String {
        self.version
            .iter()
            .map(u32::to_string)
            .collect::<Vec<_>>()
            .join(".")
    }

    fn is_newer(&self) -> bool {
        Release::parse(CART_VERSION).is_some_and(|current| self.version > current.version)
    }

    pub fn notice(&self) -> String {
        let version = self.version();
        format_message!("Cart {version} is available", "Cart {version} 已发布")
    }
}

fn stable_release(data: &[u8]) -> Result<Release> {
    let response: Value = serde_json::from_slice(data)?;
    if response["draft"].as_bool() == Some(false)
        && response["prerelease"].as_bool() == Some(false)
        && let Some(release) = response["tag_name"].as_str().and_then(Release::parse)
    {
        return Ok(release);
    }
    Err(choose(
        "GitHub did not return a valid stable Cart release",
        "GitHub 未返回有效的 Cart 稳定版",
    )
    .into())
}

fn fetch() -> Result<Release> {
    let body = crate::downloads::http::release_metadata(
        &url::Url::parse(API)?,
        "Accept: application/vnd.github+json\r\nX-GitHub-Api-Version: 2026-03-10\r\n",
    )?;
    stable_release(&body)
}

fn now() -> Result<u64> {
    Ok(SystemTime::now().duration_since(UNIX_EPOCH)?.as_secs())
}

#[derive(Clone, Copy)]
enum Channel {
    Cli,
    Gui,
}

impl Channel {
    fn key(self) -> &'static str {
        match self {
            Self::Cli => "notified_cli",
            Self::Gui => "notified_gui",
        }
    }
}

struct Cache(PathBuf);

impl Cache {
    fn for_user() -> Result<Self> {
        let path = crate::gui_service::project::user_state_file("updates.json")
            .filter(|path| path.is_absolute())
            .ok_or(choose(
                "Cannot find the local Cart settings folder",
                "无法找到本机 Cart 设置目录",
            ))?;
        Ok(Self(path))
    }

    fn read(&self) -> Result<Value> {
        match fs::read(&self.0) {
            Ok(bytes) => {
                let state: Value = serde_json::from_slice(&bytes)?;
                if !state.is_object() {
                    return Err(choose("Invalid Cart update settings", "Cart 更新设置无效").into());
                }
                Ok(state)
            }
            Err(error) if error.kind() == io::ErrorKind::NotFound => Ok(json!({})),
            Err(error) => Err(error.into()),
        }
    }

    fn save(&self, state: &Value) -> Result<()> {
        crate::replace_file(&self.0, &serde_json::to_vec(state)?, |temporary| {
            fs::rename(temporary, &self.0)
        })?;
        Ok(())
    }

    fn lock(&self, extension: &str, wait: bool) -> io::Result<Option<File>> {
        fs::create_dir_all(self.0.parent().expect("update cache has a parent"))?;
        let lock = OpenOptions::new()
            .write(true)
            .create(true)
            .truncate(false)
            .open(self.0.with_extension(extension))?;
        if wait {
            lock.lock()?;
        } else {
            match lock.try_lock() {
                Ok(()) => {}
                Err(TryLockError::WouldBlock) => return Ok(None),
                Err(TryLockError::Error(error)) => return Err(error),
            }
        }
        Ok(Some(lock))
    }

    fn automatic(state: &Value) -> bool {
        state["automatic"].as_bool().unwrap_or(true)
    }

    fn is_due(state: &Value, now: u64) -> bool {
        Self::automatic(state)
            && state["checked_at"]
                .as_u64()
                .is_none_or(|checked| now.saturating_sub(checked) >= CHECK_INTERVAL)
    }

    fn check(
        &self,
        manual: bool,
        wait: bool,
        request: impl FnOnce() -> Result<Release>,
    ) -> Result<Option<Release>> {
        if !manual && !Self::automatic(&self.read()?) {
            return Ok(None);
        }
        let Some(_network) = self.lock("check.lock", wait)? else {
            return Ok(None);
        };
        {
            let _state = self.lock("state.lock", true)?;
            let mut state = self.read()?;
            let started = now()?;
            if !manual && !Self::is_due(&state, started) {
                return Ok(None);
            }
            // Persist the attempt before contacting GitHub, including on offline starts.
            state["checked_at"] = json!(started);
            self.save(&state)?;
        }
        let release = request()?;
        let _state = self.lock("state.lock", true)?;
        let mut state = self.read()?;
        state["latest"] = json!(release.tag);
        self.save(&state)?;
        Ok(Some(release))
    }

    fn claim(&self, channel: Channel, wait: bool) -> Result<Option<Release>> {
        if Self::pending(&self.read()?, channel).is_none() {
            return Ok(None);
        }
        let Some(_lock) = self.lock("state.lock", wait)? else {
            return Ok(None);
        };
        let mut state = self.read()?;
        let Some(release) = Self::pending(&state, channel) else {
            return Ok(None);
        };
        insert_version(&mut state[channel.key()], &release.key());
        self.save(&state)?;
        Ok(Some(release))
    }

    fn pending(state: &Value, channel: Channel) -> Option<Release> {
        let release = state["latest"].as_str().and_then(Release::parse)?;
        let version = release.key();
        (Self::automatic(state)
            && release.is_newer()
            && !contains_version(&state["skipped"], &version)
            && !contains_version(&state[channel.key()], &version))
        .then_some(release)
    }
}

fn contains_version(list: &Value, version: &str) -> bool {
    list.as_array()
        .is_some_and(|items| items.iter().any(|item| item.as_str() == Some(version)))
}

fn insert_version(list: &mut Value, version: &str) {
    if !contains_version(list, version) {
        if !list.is_array() {
            *list = json!([]);
        }
        list.as_array_mut().unwrap().push(json!(version));
    }
}

fn manual() -> Result<Option<Release>> {
    Ok(Cache::for_user()?
        .check(true, true, fetch)?
        .filter(Release::is_newer))
}

fn check_error(error: Box<dyn std::error::Error>) -> String {
    let code = error
        .downcast_ref::<io::Error>()
        .and_then(io::Error::raw_os_error);
    let reason = match code {
        Some(12002) => choose("The request to GitHub timed out", "连接 GitHub 超时"),
        Some(12007) => choose(
            "Could not resolve api.github.com",
            "无法解析 api.github.com",
        ),
        Some(12029 | 12030) => choose(
            "Could not connect to GitHub. Check your network or proxy settings",
            "无法连接 GitHub，请检查网络或代理设置",
        ),
        Some(12175) => choose(
            "The secure connection to GitHub failed",
            "无法建立到 GitHub 的安全连接",
        ),
        _ => return format_check_error(&display_error(&*error)),
    };
    format_check_error(&format!("{reason} ({})", code.unwrap()))
}

fn format_check_error(reason: &str) -> String {
    format_message!(
        "Could not check for Cart updates: {reason}",
        "无法检查 Cart 更新：{reason}"
    )
}

pub fn up_to_date() -> String {
    format_message!(
        "Cart {CART_VERSION} is up to date",
        "Cart {CART_VERSION} 已是最新版"
    )
}

pub(crate) fn manual_cli() -> Result<()> {
    if let Some(release) = manual().map_err(check_error)? {
        println!("{}\n{}", release.notice(), release.page());
    } else {
        println!("{}", up_to_date());
    }
    Ok(())
}

pub(crate) fn worker() {
    let _ = Cache::for_user().and_then(|cache| cache.check(false, false, fetch));
}

pub(crate) fn automatic_cli(args: &[OsString]) {
    if !eligible(args)
        || std::env::var_os("CI").is_some()
        || !crate::downloads::interactive()
        || !io::stdout().is_terminal()
    {
        return;
    }
    let Ok(cache) = Cache::for_user() else {
        return;
    };
    if let Ok(Some(release)) = cache.claim(Channel::Cli, false) {
        eprintln!("{} · {}", release.notice(), release.page());
    }
    if matches!(
        cache
            .read()
            .and_then(|state| Ok(Cache::is_due(&state, now()?))),
        Ok(true)
    ) && let Ok(exe) = std::env::current_exe()
    {
        let _ = Command::new(exe)
            .arg(WORKER)
            .creation_flags(0x0000_0008) // DETACHED_PROCESS
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .spawn();
    }
}

fn eligible(args: &[OsString]) -> bool {
    let Some(command) = args.first().and_then(|value| value.to_str()) else {
        return false;
    };
    matches!(
        command,
        "list" | "use" | "unuse" | "install" | "import" | "uninstall" | "doctor"
    ) && !args.iter().any(|arg| arg == "--plain")
}

pub fn automatic_gui() -> Option<Release> {
    let cache = Cache::for_user().ok()?;
    let _ = cache.check(false, true, fetch);
    cache.claim(Channel::Gui, true).ok().flatten()
}

pub fn manual_gui() -> std::result::Result<Option<Release>, String> {
    manual().map_err(check_error)
}

pub fn automatic_enabled() -> std::result::Result<bool, String> {
    Cache::for_user()
        .and_then(|cache| cache.read())
        .map(|state| Cache::automatic(&state))
        .map_err(|error| display_error(&*error))
}

pub fn set_automatic(enabled: bool) -> std::result::Result<(), String> {
    let update = || -> Result<()> {
        let cache = Cache::for_user()?;
        let _lock = cache.lock("state.lock", true)?;
        let mut state = cache.read()?;
        state["automatic"] = json!(enabled);
        cache.save(&state)
    };
    update().map_err(|error| display_error(&*error))
}

pub fn skip(release: &Release) -> std::result::Result<(), String> {
    let update = || -> Result<()> {
        let cache = Cache::for_user()?;
        let _lock = cache.lock("state.lock", true)?;
        let mut state = cache.read()?;
        insert_version(&mut state["skipped"], &release.key());
        cache.save(&state)
    };
    update().map_err(|error| display_error(&*error))
}

#[cfg(test)]
mod tests {
    use super::*;

    struct Fixture(Cache);

    impl Fixture {
        fn new(name: &str) -> Self {
            let folder = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
                .join("target")
                .join(format!("updates-{name}-{}", std::process::id()));
            fs::create_dir_all(&folder).unwrap();
            Self(Cache(folder.join("updates.json")))
        }
    }

    impl Drop for Fixture {
        fn drop(&mut self) {
            let _ = fs::remove_dir_all(self.0.0.parent().unwrap());
        }
    }

    #[test]
    fn stable_tags_compare_numerically_and_use_only_the_fixed_release_origin() {
        let response = br#"{"draft":false,"prerelease":false,"tag_name":"v1.10.2","html_url":"https://example.org/"}"#;
        let release = stable_release(response).unwrap();
        assert!(release.version > Release::parse("1.9.19").unwrap().version);
        assert_eq!(release.version, Release::parse("1.10.2.0").unwrap().version);
        assert_eq!(
            release.page(),
            "https://github.com/hanhan721/cart/releases/tag/v1.10.2"
        );
        for tag in [
            "v1.2-rc.1",
            "v1.2+metadata",
            "v/1.2",
            "1.2?x",
            "1..2",
            "v+1.2",
            "https://example.org",
        ] {
            assert!(Release::parse(tag).is_none(), "{tag}");
        }
        for (draft, prerelease) in [(true, false), (false, true)] {
            let invalid = json!({"draft": draft, "prerelease": prerelease, "tag_name": "v2.0.0"});
            assert!(stable_release(&serde_json::to_vec(&invalid).unwrap()).is_err());
        }
    }

    #[test]
    fn automatic_attempts_are_locked_and_throttled_even_when_offline() {
        let fixture = Fixture::new("attempt");
        let cache = &fixture.0;
        let release = cache.check(false, false, || {
            let other = Cache(cache.0.clone());
            assert!(
                other
                    .check(false, false, || panic!("duplicate request"))?
                    .is_none()
            );
            Err("offline".into())
        });
        assert_eq!(release.unwrap_err().to_string(), "offline");
        let state = cache.read().unwrap();
        let checked = state["checked_at"].as_u64().unwrap();
        assert!(!Cache::is_due(&state, checked + CHECK_INTERVAL - 1));
        assert!(Cache::is_due(&state, checked + CHECK_INTERVAL));
        assert!(
            cache
                .check(false, true, || panic!("throttled request"))
                .unwrap()
                .is_none()
        );
        assert!(
            cache
                .check(true, true, || Ok(Release::parse("100.2.0").unwrap()))
                .unwrap()
                .is_some()
        );
    }

    #[test]
    fn channels_claim_once_and_skip_and_opt_out_apply_to_both() {
        let fixture = Fixture::new("notices");
        let cache = &fixture.0;
        assert!(Cache::automatic(&cache.read().unwrap()));
        let mut state = json!({"latest": "v100.1.0"});
        cache.save(&state).unwrap();
        assert!(cache.claim(Channel::Cli, false).unwrap().is_some());
        assert!(cache.claim(Channel::Cli, false).unwrap().is_none());
        assert!(cache.claim(Channel::Gui, true).unwrap().is_some());
        assert!(cache.claim(Channel::Gui, true).unwrap().is_none());

        state = cache.read().unwrap();
        state["latest"] = json!("v100.2.0");
        insert_version(&mut state["skipped"], "100.2");
        cache.save(&state).unwrap();
        for channel in [Channel::Cli, Channel::Gui] {
            assert!(cache.claim(channel, false).unwrap().is_none());
        }

        state["latest"] = json!("v100.3.0");
        state["automatic"] = json!(false);
        cache.save(&state).unwrap();
        assert!(
            cache
                .check(false, true, || panic!("automatic checks disabled"))
                .unwrap()
                .is_none()
        );
        for channel in [Channel::Cli, Channel::Gui] {
            assert!(cache.claim(channel, false).unwrap().is_none());
        }
        assert!(
            cache
                .check(true, true, || Ok(Release::parse("100.3.0").unwrap()))
                .unwrap()
                .is_some()
        );
    }

    #[test]
    fn automatic_cli_only_allows_user_facing_commands() {
        let eligible =
            |args: &[&str]| super::eligible(&args.iter().map(OsString::from).collect::<Vec<_>>());
        assert!(eligible(&["list", "java"]));
        assert!(eligible(&["install", "java@21"]));
        assert!(eligible(&["import", "java@21", "archive.zip"]));
        for args in [
            [].as_slice(),
            &["--version"],
            &["exec", "--", "program"],
            &["list", "--plain"],
            &["init", "pwsh", "--daemon"],
            &["--inventory"],
            &["--read-project", "cart.toml"],
            &["--complete-catalog", "java"],
            &[WORKER],
            &[SUPPRESS, "list"],
        ] {
            assert!(!eligible(args), "{args:?}");
        }
    }
}
