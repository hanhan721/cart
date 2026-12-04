use self::archive::Destination;
use self::cache::Catalog;
use self::http::Client;
use crate::{Result, choose, install_root, project_version, read_error, read_project, tools};
use serde_json::{Value, json};
use std::collections::BTreeMap;
use std::env;
use std::ffi::OsString;
use std::fs::{self, File};
use std::io::{self, IsTerminal, Read, Write};
use std::path::{Path, PathBuf};
use url::Url;

mod archive;
mod cache;
mod download;
mod http;
mod sources;

const OFFICIAL_LIMIT: u64 = 32 * 1024 * 1024;
const ARCHIVE_RECORD: &str = ".cart-archive-sha256";

#[derive(Clone, Copy, PartialEq, Eq)]
enum Official {
    Java,
    Go,
    Node,
    Python,
}

impl Official {
    fn of(name: &str) -> Option<Self> {
        match name {
            "java" => Some(Self::Java),
            "go" => Some(Self::Go),
            "node" => Some(Self::Node),
            "python" => Some(Self::Python),
            _ => None,
        }
    }

    fn name(self) -> &'static str {
        match self {
            Self::Java => "java",
            Self::Go => "go",
            Self::Node => "node",
            Self::Python => "python",
        }
    }

    fn publisher(self) -> &'static str {
        match self {
            Self::Java => "Eclipse Temurin",
            Self::Go => "Go",
            Self::Node => "Node.js",
            Self::Python => "CPython",
        }
    }

    fn catalog_key(self, major: Option<u32>) -> String {
        match self {
            Self::Java => format!("java-{}", major.expect("Java major")),
            _ => self.name().to_owned(),
        }
    }
}

#[derive(Clone, Debug)]
struct Asset {
    version: String,
    build: u64,
    release: String,
    url: Url,
    sha256: Option<String>,
    size: Option<u64>,
}

impl Asset {
    fn from_cache(value: &Value) -> Option<Self> {
        let version = value["version"].as_str()?;
        tools::version_parts(version)?;
        let url = Url::parse(value["url"].as_str()?).ok()?;
        if url.scheme() != "https" || !url.username().is_empty() || url.password().is_some() {
            return None;
        }
        let sha256 = match &value["sha256"] {
            Value::Null => None,
            value => Some(
                value
                    .as_str()
                    .filter(|value| valid_sha256(value))?
                    .to_owned(),
            ),
        };
        Some(Self {
            version: version.to_owned(),
            build: value["build"].as_u64()?,
            release: value["release"].as_str()?.to_owned(),
            url,
            sha256,
            size: value["size"].as_u64().filter(|size| *size > 0),
        })
    }

    fn to_cache(&self) -> Value {
        json!({
            "version": self.version, "build": self.build, "release": self.release,
            "url": self.url.as_str(), "sha256": self.sha256, "size": self.size,
        })
    }

    fn sha256(&self) -> &str {
        self.sha256
            .as_deref()
            .expect("official checksum resolved before download")
    }
}

fn valid_sha256(value: &str) -> bool {
    value.len() == 64 && value.bytes().all(|byte| byte.is_ascii_hexdigit())
}

fn usage() -> &'static str {
    choose(
        "Usage: cart list <java|go|node|python>[@series] --remote (cart list java[@major] --remote) | cart install <tool>@<version> [--exact] [--reinstall]",
        "用法：cart list <java|go|node|python>[@系列] --remote（Java 仅接受主版本） | cart install 工具@版本 [--exact] [--reinstall]",
    )
}

fn target(raw: &str) -> Result<(Official, String)> {
    let (name, version) = raw.split_once('@').ok_or_else(usage)?;
    let name = tools::tool_name(name).ok_or_else(usage)?;
    let tool = Official::of(&name).ok_or_else(usage)?;
    let version = if tool == Official::Java
        && let Some(update) = version.strip_prefix("8u")
    {
        format!("8.0.{update}")
    } else {
        version.to_owned()
    };
    tools::version_parts(&version).ok_or_else(usage)?;
    Ok((tool, version))
}

pub fn supports(tool: &str) -> bool {
    Official::of(tool).is_some()
}

pub fn is_series(version: &str) -> bool {
    version.split('.').count() <= 2
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Lookup {
    Exact,
    Latest,
    CachedLatest,
    RemoteList,
    Refresh,
}

#[derive(Clone, Copy)]
enum Origin {
    Remote,
    Cached(u64),
    Fallback(u64),
}

struct Selection {
    asset: Asset,
    origin: Origin,
}

struct Releases<'a> {
    client: &'a Client,
    cache: Option<PathBuf>,
    tool: Official,
}

impl<'a> Releases<'a> {
    fn new(client: &'a Client, root: Option<&Path>, tool: Official) -> Self {
        Self {
            client,
            cache: root.map(|root| root.join(".cart-downloads").join("releases")),
            tool,
        }
    }

    fn load(&self, key: &str) -> Option<Catalog> {
        let mut catalog = cache::load(self.cache.as_deref()?, key)?;
        if self.tool == Official::Go {
            for asset in &mut catalog.assets {
                // Earlier caches added ".0" to Go releases that had two components.
                if let Some(released) = asset.release.strip_prefix("go")
                    && released.split('.').count() == 2
                    && asset.version.strip_suffix(".0") == Some(released)
                {
                    asset.version = released.to_owned();
                }
            }
        }
        Some(catalog)
    }

    fn save(&self, key: &str, catalog: &Catalog) {
        if let Some(dir) = &self.cache {
            cache::save(dir, key, catalog);
        }
    }

    fn catalog(&self, parts: &[u32], requested: &str, lookup: Lookup) -> Result<(Catalog, Origin)> {
        self.catalog_with(parts, requested, lookup, || {
            sources::releases(self.client, self.tool, parts.first().copied())
        })
    }

    fn catalog_with(
        &self,
        parts: &[u32],
        requested: &str,
        lookup: Lookup,
        refresh: impl FnOnce() -> Result<Vec<Asset>>,
    ) -> Result<(Catalog, Origin)> {
        let major = parts.first().copied();
        let key = self.tool.catalog_key(major);
        let stored = self.load(&key);
        if let Some(catalog) = &stored {
            let hit = match lookup {
                Lookup::Exact => catalog
                    .assets
                    .iter()
                    .any(|asset| asset.version == requested),
                Lookup::CachedLatest => catalog
                    .assets
                    .iter()
                    .any(|asset| matches_series(asset, parts)),
                Lookup::Latest | Lookup::RemoteList | Lookup::Refresh => false,
            };
            if hit {
                let origin = Origin::Cached(catalog.age_minutes());
                return Ok((stored.expect("cache hit"), origin));
            }
        }
        match refresh() {
            Ok(assets) => {
                let catalog = Catalog::new(assets);
                self.save(&key, &catalog);
                Ok((catalog, Origin::Remote))
            }
            Err(error) => match stored {
                Some(catalog)
                    if lookup == Lookup::Latest
                        && catalog
                            .assets
                            .iter()
                            .any(|asset| matches_series(asset, parts)) =>
                {
                    eprintln!(
                        "{} ({error})",
                        choose(
                            "Could not refresh the official release list",
                            "无法刷新官方发布列表"
                        )
                    );
                    let origin = Origin::Fallback(catalog.age_minutes());
                    Ok((catalog, origin))
                }
                Some(catalog) if lookup == Lookup::RemoteList => {
                    eprintln!(
                        "{} ({error})",
                        choose("Using cached release list", "正在使用缓存的发布列表")
                    );
                    let origin = Origin::Fallback(catalog.age_minutes());
                    Ok((catalog, origin))
                }
                _ => Err(error),
            },
        }
    }

    fn select(&self, requested: &str, lookup: Lookup) -> Result<Option<Selection>> {
        let parts = tools::version_parts(requested).expect("validated version");
        if self.tool == Official::Node
            && lookup == Lookup::Exact
            && let Some((asset, age)) = self.cached_node_asset(requested)
        {
            return Ok(Some(Selection {
                asset,
                origin: Origin::Cached(age),
            }));
        }
        let (catalog, origin) = self.catalog(&parts, requested, lookup)?;
        let asset = match lookup {
            Lookup::Exact | Lookup::Refresh => exact_assets(catalog.assets, requested)
                .into_iter()
                .max_by(compare_builds),
            _ => latest(catalog.assets, &parts),
        };
        Ok(asset.map(|asset| Selection { asset, origin }))
    }

    fn cached_node_asset(&self, version: &str) -> Option<(Asset, u64)> {
        let catalog = self.load(&format!("node-{version}"))?;
        let age = catalog.age_minutes();
        catalog
            .assets
            .into_iter()
            .find(|asset| asset.version == version && asset.sha256.is_some())
            .map(|asset| (asset, age))
    }

    fn resolve_checksum(&self, asset: &mut Asset, refresh: bool) -> Result<()> {
        if self.tool != Official::Node || asset.sha256.is_some() {
            return Ok(());
        }
        if !refresh && let Some((cached, _)) = self.cached_node_asset(&asset.version) {
            asset.sha256 = cached.sha256;
            return Ok(());
        }
        asset.sha256 = Some(sources::node_checksum(self.client, asset)?);
        self.save(
            &format!("node-{}", asset.version),
            &Catalog::new(vec![asset.clone()]),
        );
        Ok(())
    }

    fn archive_matches(&self, version: &str, digest: &str) -> Result<Option<bool>> {
        if self.tool == Official::Node {
            if self
                .cached_node_asset(version)
                .is_some_and(|(asset, _)| asset.sha256() == digest)
            {
                return Ok(Some(true));
            }
            let Some(mut selected) = self.select(version, Lookup::Refresh)? else {
                return Ok(None);
            };
            self.resolve_checksum(&mut selected.asset, true)?;
            return Ok(Some(selected.asset.sha256() == digest));
        }

        let parts = tools::version_parts(version).expect("validated installed version");
        let key = self.tool.catalog_key(parts.first().copied());
        let matches = |assets: Vec<Asset>| {
            let mut hashes = assets
                .iter()
                .filter(|asset| {
                    asset.version == version
                        || (self.tool == Official::Go
                            && asset.version.split('.').count() == 2
                            && version.strip_suffix(".0") == Some(asset.version.as_str()))
                })
                .filter_map(|asset| asset.sha256.as_deref())
                .peekable();
            hashes.peek()?;
            Some(hashes.any(|hash| hash == digest))
        };
        if self.load(&key).and_then(|catalog| matches(catalog.assets)) == Some(true) {
            return Ok(Some(true));
        }
        Ok(matches(
            self.catalog(&parts, version, Lookup::Refresh)?.0.assets,
        ))
    }
}

fn compare_builds(left: &Asset, right: &Asset) -> std::cmp::Ordering {
    (left.build, &left.release).cmp(&(right.build, &right.release))
}

fn ordered(assets: Vec<Asset>) -> BTreeMap<(Vec<u32>, String), Asset> {
    let mut versions = BTreeMap::<_, Asset>::new();
    for asset in assets {
        let key = (
            tools::version_parts(&asset.version).expect("validated version"),
            asset.version.clone(),
        );
        match versions.entry(key) {
            std::collections::btree_map::Entry::Vacant(entry) => {
                entry.insert(asset);
            }
            std::collections::btree_map::Entry::Occupied(mut entry) => {
                if compare_builds(&asset, entry.get()).is_gt() {
                    entry.insert(asset);
                }
            }
        }
    }
    versions
}

fn matches_series(asset: &Asset, parts: &[u32]) -> bool {
    tools::version_parts(&asset.version).is_some_and(|version| version.starts_with(parts))
}

fn exact_assets(mut assets: Vec<Asset>, version: &str) -> Vec<Asset> {
    assets.retain(|asset| asset.version == version);
    assets
}

fn latest(assets: Vec<Asset>, prefix: &[u32]) -> Option<Asset> {
    ordered(assets)
        .into_iter()
        .rev()
        .find(|((parts, _), _)| parts.starts_with(prefix))
        .map(|(_, asset)| asset)
}

pub fn list(target: &str) -> Result<()> {
    let (name, series) = target
        .split_once('@')
        .map_or((target, None), |(name, series)| (name, Some(series)));
    let name = tools::tool_name(name).ok_or_else(usage)?;
    let tool = Official::of(&name).ok_or_else(usage)?;
    let parts = series
        .map(|series| tools::version_parts(series).ok_or_else(usage))
        .transpose()?
        .unwrap_or_default();
    if tool == Official::Java && parts.len() > 1 {
        return Err(usage().into());
    }
    let root = std::env::var_os("CART_INSTALL_ROOT")
        .map(|_| install_root())
        .transpose()?;
    let client = Client::new();
    let releases = Releases::new(&client, root.as_deref(), tool);
    let assets = if tool == Official::Java && parts.is_empty() {
        let mut assets = Vec::new();
        let majors = match sources::java_majors(&client) {
            Ok(majors) => majors,
            Err(error) => {
                let majors = releases
                    .cache
                    .as_deref()
                    .map(cached_java_majors)
                    .unwrap_or_default();
                if majors.is_empty() {
                    return Err(error);
                }
                eprintln!(
                    "{}",
                    choose(
                        "Using cached Java release series",
                        "正在使用缓存的 Java 版本系列"
                    )
                );
                majors
            }
        };
        for chunk in majors.chunks(4) {
            std::thread::scope(|scope| -> Result<()> {
                let handles: Vec<_> = chunk
                    .iter()
                    .map(|major| {
                        let releases = &releases;
                        scope.spawn(move || {
                            releases
                                .catalog(&[*major], "", Lookup::RemoteList)
                                .map(|(catalog, _)| catalog.assets)
                                .map_err(|e| e.to_string())
                        })
                    })
                    .collect();
                for handle in handles {
                    assets.extend(handle.join().map_err(|_| usage())??);
                }
                Ok(())
            })?;
        }
        assets
    } else {
        releases.catalog(&parts, "", Lookup::RemoteList)?.0.assets
    };
    let mut matching = ordered(assets)
        .into_iter()
        .rev()
        .filter(|((version, _), _)| version.starts_with(&parts))
        .peekable();
    if matching.peek().is_none() {
        return Err(no_package(tool, series.unwrap_or("")));
    }
    for (_, asset) in matching {
        println!(
            "{}@{}\t{}\t{}",
            tool.name(),
            asset.version,
            tool.publisher(),
            asset.release
        );
    }
    Ok(())
}

fn cached_java_majors(cache: &Path) -> Vec<u32> {
    fs::read_dir(cache)
        .into_iter()
        .flatten()
        .filter_map(|entry| {
            let file = entry.ok()?.file_name();
            file.to_str()?
                .strip_prefix("java-")?
                .strip_suffix(".bin")?
                .parse()
                .ok()
        })
        .collect()
}

fn no_package(tool: Official, version: &str) -> Box<dyn std::error::Error> {
    let target = if version.is_empty() {
        tool.name().to_owned()
    } else {
        format!("{}@{version}", tool.name())
    };
    format!(
        "{} {target} (Windows x64)",
        choose("No official ZIP found for", "找不到官方 ZIP")
    )
    .into()
}

fn offline_hint(target: &str) {
    eprintln!(
        "{} cart import {target} \"C:\\path\\package.zip\"",
        choose(
            "For a ZIP you already have, use the full tool version with",
            "已有 ZIP 时可离线导入，请将版本填写为完整版本号后运行"
        )
    );
}

fn print_download(tool: Official, asset: &Asset, reinstall: bool) {
    let target = format!("{}@{}", tool.name(), asset.version);
    eprintln!("{} {} ({})", tool.publisher(), asset.version, asset.release);
    eprintln!("{} {}", choose("Download URL", "下载链接"), asset.url);
    eprintln!(
        "{} {}",
        choose("Official SHA-256", "官方 SHA-256"),
        asset.sha256()
    );
    eprintln!(
        "{} {}",
        choose("To resume, run", "续传命令"),
        retry_command(tool, &asset.version, reinstall)
    );
    let reinstall = if reinstall { " --reinstall" } else { "" };
    eprintln!(
        "{} cart import {target} \"C:\\path\\package.zip\" --sha256 {}{reinstall}",
        choose("For a manually downloaded ZIP, run", "手动下载后导入"),
        asset.sha256()
    );
}

fn retry_command(tool: Official, version: &str, reinstall: bool) -> String {
    let exact = if is_series(version) { " --exact" } else { "" };
    let reinstall = if reinstall { " --reinstall" } else { "" };
    format!("cart install {}@{version}{exact}{reinstall}", tool.name())
}

pub fn install_project() -> Result<()> {
    let path = env::current_dir()?.join("cart.toml");
    let project = read_project(&path).map_err(|error| match error.downcast::<io::Error>() {
        Ok(error) if error.kind() == io::ErrorKind::NotFound => choose(
            "No cart.toml in the current directory. Run from the project directory or specify a tool and version.",
            "当前目录没有 cart.toml。请切换到项目目录，或指定工具和版本。",
        )
        .into(),
        Ok(error) => read_error(&path, *error).into(),
        Err(error) => error,
    })?;
    if project.is_empty() {
        println!(
            "{}",
            choose("No tools configured in cart.toml.", "cart.toml 中没有配置工具。")
        );
        return Ok(());
    }

    let root = install_root()?;
    let installed = tools::discover(&root)?;
    let client = Client::new();
    for (tool, version) in project {
        let version = project_version(&tool, version.as_deref(), &path)?;
        if let Some(local) = installed.get(&tool).and_then(|versions| versions.get(version)) {
            local.check_exe()?;
            println!(
                "{} {tool}@{version}\t{}",
                choose("Using local installation", "使用本地已安装版本"),
                local.home.display()
            );
            continue;
        }

        let official = Official::of(&tool).ok_or_else(|| {
            if crate::chinese() {
                format!("{tool}@{version} 尚未安装。请先手动安装此自定义工具。")
            } else {
                format!("{tool}@{version} is missing. Install this custom tool manually first.")
            }
        })?;
        println!(
            "{} {tool}@{version}",
            choose("Installing missing version", "正在安装缺失版本")
        );
        let releases = Releases::new(&client, Some(&root), official);
        let selected = install_selection(&releases, version, Lookup::Exact)?;
        install_selected(&root, &releases, selected.asset, false, false)?;
    }
    Ok(())
}

pub fn install(raw: &str, options: &[&str]) -> Result<()> {
    let (tool, version) = target(raw)?;
    let mut exact = !is_series(&version);
    let mut reinstall = false;
    match options {
        [] => {}
        ["--exact"] => exact = true,
        ["--reinstall"] => reinstall = true,
        ["--exact", "--reinstall"] | ["--reinstall", "--exact"] => {
            exact = true;
            reinstall = true;
        }
        _ => return Err(usage().into()),
    }
    let root = install_root()?;
    let client = Client::new();
    let releases = Releases::new(&client, Some(&root), tool);
    let lookup = if exact { Lookup::Exact } else { Lookup::Latest };
    let selected = install_selection(&releases, &version, lookup)?;
    if let Origin::Fallback(age) = selected.origin {
        let cached = cached_version(tool.name(), &selected.asset, age);
        if !interactive() {
            return Err(format!("{} {cached}", choose(
                "Using a cached release after an online lookup failure requires confirmation in an interactive terminal.",
                "在线查询失败，使用缓存版本需要在交互终端确认。",
            )).into());
        }
        let prompt = format!(
            "{cached} {}",
            choose("Install this version?", "是否安装这个版本？")
        );
        if !confirm(&prompt)? {
            return Err(choose("Installation cancelled.", "已取消安装。").into());
        }
    }
    install_selected(&root, &releases, selected.asset, reinstall, false).map(|_| ())
}

pub fn offer_install(root: &Path, tool: &str, version: &str) -> Result<String> {
    let missing = || tools::missing_version(tool, version);
    let official = Official::of(tool).ok_or_else(missing)?;
    if !interactive() {
        return Err(missing().into());
    }
    let client = Client::new();
    let releases = Releases::new(&client, Some(root), official);
    let lookup = if is_series(version) {
        Lookup::CachedLatest
    } else {
        Lookup::Exact
    };
    let selected = install_selection(&releases, version, lookup)?;
    let candidate = match selected.origin {
        Origin::Cached(age) => cached_version(tool, &selected.asset, age),
        _ => format!("{tool}@{}.", selected.asset.version),
    };
    let prompt = format!(
        "{candidate} {}",
        choose("Download and use this version?", "是否下载并启用这个版本？")
    );
    if !confirm(&prompt)? {
        return Err(choose("Installation cancelled.", "已取消安装。").into());
    }
    install_selected(root, &releases, selected.asset, false, true)
}

fn cached_version(tool: &str, asset: &Asset, minutes: u64) -> String {
    let version = &asset.version;
    if crate::chinese() {
        format!("缓存中的版本为 {tool}@{version}（{minutes} 分钟前查询）。")
    } else {
        format!("Cached version {tool}@{version} (queried {minutes} minutes ago).")
    }
}

fn install_selection(releases: &Releases<'_>, version: &str, lookup: Lookup) -> Result<Selection> {
    let tool = releases.tool;
    releases
        .select(version, lookup)
        .and_then(|selection| selection.ok_or_else(|| no_package(tool, version)))
        .inspect_err(|_| offline_hint(&format!("{}@{version}", tool.name())))
}

fn install_selected(
    root: &Path,
    releases: &Releases<'_>,
    mut asset: Asset,
    reinstall: bool,
    quiet_stdout: bool,
) -> Result<String> {
    let tool = releases.tool;
    let Some(destination) =
        Destination::prepare(root, tool.name(), &asset.version, reinstall, quiet_stdout)?
    else {
        return Ok(asset.version);
    };
    let download_dir = root.join(".cart-downloads");
    releases
        .resolve_checksum(&mut asset, false)
        .inspect_err(|_| {
            offline_hint(&format!("{}@{}", tool.name(), asset.version));
        })?;
    print_download(tool, &asset, reinstall);
    let fetched = match download::fetch(releases.client, &download_dir, tool.name(), &asset) {
        Err(error) if download::stale_asset(error.as_ref()) => {
            eprintln!(
                "{}",
                choose(
                    "Refreshing official release information…",
                    "正在重新获取官方发布信息…"
                )
            );
            asset = install_selection(releases, &asset.version, Lookup::Refresh)?.asset;
            releases.resolve_checksum(&mut asset, true)?;
            print_download(tool, &asset, reinstall);
            download::fetch(releases.client, &download_dir, tool.name(), &asset)
        }
        result => result,
    }?;
    destination
        .finish(fetched.file, asset.sha256(), true)
        .inspect_err(|_| {
            eprintln!(
                "{} {}",
                choose("Verified ZIP retained at", "已保留通过校验的 ZIP"),
                fetched.path.display()
            );
            eprintln!(
                "{} {}",
                choose("To retry, run", "重试命令"),
                retry_command(tool, &asset.version, reinstall)
            );
        })?;
    if let Err(error) = fs::remove_file(&fetched.path) {
        eprintln!(
            "{} ({error})",
            choose("Could not remove the download cache", "无法清理下载缓存")
        );
    }
    Ok(asset.version)
}

pub fn import(args: &[OsString]) -> Result<()> {
    let usage = || {
        choose(
            "Usage: cart import <tool>@<full.version> <ZIP path> [--sha256 <digest>] [--reinstall], for example java@21.0.2",
            "用法：cart import 工具@完整数字版本 ZIP路径 [--sha256 摘要] [--reinstall]，例如 java@21.0.2",
        )
    };
    let [request, archive, rest @ ..] = args else {
        return Err(usage().into());
    };
    let (tool, version) = tools::request(request.to_str().ok_or_else(usage)?)?;
    let parts = tools::version_parts(version).expect("validated version");
    if Official::of(&tool).is_none() || parts.len() < 2 {
        return Err(usage().into());
    }
    let mut expected = None;
    let mut reinstall = false;
    let mut options = rest;
    while let Some((option, remaining)) = options.split_first() {
        options = match option.to_str() {
            Some("--reinstall") if !reinstall => {
                reinstall = true;
                remaining
            }
            Some("--sha256") if expected.is_none() => {
                let (digest, tail) = remaining.split_first().ok_or_else(usage)?;
                expected = Some(
                    digest
                        .to_str()
                        .filter(|s| valid_sha256(s))
                        .ok_or_else(usage)?
                        .to_ascii_lowercase(),
                );
                tail
            }
            _ => return Err(usage().into()),
        };
    }
    let root = install_root()?;
    let Some(destination) = Destination::prepare(&root, &tool, version, reinstall, false)? else {
        return Ok(());
    };
    let (_, digest, file) = download::open_and_hash(Path::new(archive))?;
    if expected.is_some_and(|expected| expected != digest) {
        return Err(choose(
            "Imported ZIP does not match the supplied SHA-256",
            "导入的 ZIP 与指定的 SHA-256 不匹配",
        )
        .into());
    }
    destination.finish(file, &digest, false)?;
    eprintln!(
        "{} cart doctor {tool}@{version}",
        choose("To inspect the imported tool, run", "导入后可运行")
    );
    Ok(())
}

pub fn report_archive(root: &Path, tool: &str, version: &str, home: &Path) {
    let Some(official) = Official::of(tool) else {
        return;
    };
    let record = File::open(home.join(ARCHIVE_RECORD)).and_then(|file| {
        let mut digest = String::new();
        file.take(66).read_to_string(&mut digest)?;
        Ok(digest)
    });
    let digest = match record {
        Ok(digest) if valid_sha256(digest.trim_end_matches('\n')) => {
            digest.trim_end_matches('\n').to_ascii_lowercase()
        }
        Err(error) if error.kind() == io::ErrorKind::NotFound => {
            eprintln!(
                "{}",
                choose(
                    "Archive SHA-256 not verified: no original ZIP record",
                    "原包 SHA-256 未核验：没有原包记录"
                )
            );
            return;
        }
        _ => {
            eprintln!(
                "{}",
                choose(
                    "Warning: archive SHA-256 not verified: invalid original ZIP record",
                    "警告：原包 SHA-256 未核验，原包记录无效"
                )
            );
            return;
        }
    };
    let client = Client::new();
    match Releases::new(&client, Some(root), official).archive_matches(version, &digest) {
        Ok(Some(true)) => println!(
            "{} ({})",
            choose(
                "Original ZIP matches the official SHA-256",
                "原包匹配官方 SHA-256"
            ),
            official.publisher()
        ),
        Ok(Some(false)) => eprintln!(
            "{} {} (Windows x64)",
            choose(
                "Warning: original ZIP SHA-256 did not match the official release from",
                "警告：原包 SHA-256 未匹配该版本的官方发行包"
            ),
            official.publisher()
        ),
        Ok(None) => eprintln!(
            "{} {} (Windows x64)",
            choose(
                "Warning: archive SHA-256 not verified: no official ZIP checksum for this version from",
                "警告：原包 SHA-256 未核验，未找到该版本的官方 ZIP 校验值"
            ),
            official.publisher()
        ),
        Err(error) => eprintln!(
            "{} {} ({error})",
            choose(
                "Warning: archive SHA-256 not verified: could not query",
                "警告：原包 SHA-256 未核验，无法查询"
            ),
            official.publisher()
        ),
    }
}

fn interactive() -> bool {
    io::stdin().is_terminal() && io::stderr().is_terminal()
}

fn confirm(prompt: &str) -> Result<bool> {
    eprint!("{prompt} [y/N] ");
    io::stderr().flush()?;
    let mut answer = String::new();
    io::stdin().read_line(&mut answer)?;
    Ok(matches!(
        answer.trim().to_ascii_lowercase().as_str(),
        "y" | "yes"
    ))
}

#[cfg(test)]
mod tests;
