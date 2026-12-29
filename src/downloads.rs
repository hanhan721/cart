use self::archive::{Destination, Preparation};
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
pub(crate) use archive::{backup_path, rename_directory};
mod directory;
pub(crate) use directory::guard as guard_path;
mod cache;
mod download;
pub(crate) mod gui_catalog;
pub(crate) mod gui_task;
pub(crate) mod http;
mod sources;

const OFFICIAL_LIMIT: u64 = 32 * 1024 * 1024;
const ARCHIVE_RECORD: &str = ".cart-archive-sha256";
const SHA512_RECORD: &str = ".cart-archive-sha512";

#[derive(Clone, Copy)]
struct Reporter<'a> {
    quiet_stdout: bool,
    task: Option<&'a gui_task::TaskControl>,
    project: Option<&'a gui_task::ProjectConfirmation>,
}

impl<'a> Reporter<'a> {
    fn cli(quiet_stdout: bool) -> Self {
        Self {
            quiet_stdout,
            task: None,
            project: None,
        }
    }

    fn stdout(self, text: impl Into<String>) {
        if self.task.is_some() {
            return;
        }
        let text = text.into();
        if self.quiet_stdout {
            eprintln!("{text}");
        } else {
            println!("{text}");
        }
    }

    fn stderr(self, text: impl Into<String>) {
        if self.task.is_none() {
            eprintln!("{}", text.into());
        }
    }

    fn stage(self, text: impl Into<String>) {
        self.stderr(text);
    }

    fn warning(self, text: impl Into<String>) {
        let text = text.into();
        if let Some(task) = self.task {
            let _ = task.emit(gui_task::Event::Warning { message: text });
        } else {
            eprintln!("{text}");
        }
    }

    fn checkpoint(self) -> Result<()> {
        self.task.map_or(Ok(()), gui_task::TaskControl::checkpoint)
    }

    fn phase(self, stage: gui_task::Stage) -> Result<()> {
        self.checkpoint()?;
        if let Some(project) = self.project
            && matches!(
                stage,
                gui_task::Stage::Checksum | gui_task::Stage::Download | gui_task::Stage::Commit
            )
        {
            self.after_wait(project.validate())?;
        }
        if let Some(task) = self.task {
            task.emit(gui_task::Event::Stage { stage })?;
        }
        Ok(())
    }

    fn after_wait<T>(self, result: Result<T>) -> Result<T> {
        self.checkpoint()?;
        result
    }

    fn copy(self, reader: &mut impl Read, writer: &mut impl Write) -> Result<u64> {
        if self.task.is_none() {
            return Ok(io::copy(reader, writer)?);
        }
        let mut buffer = [0; 64 * 1024];
        let mut size = 0;
        loop {
            self.checkpoint()?;
            let count = reader.read(&mut buffer)?;
            if count == 0 {
                return Ok(size);
            }
            writer.write_all(&buffer[..count])?;
            size += count as u64;
        }
    }
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub(crate) enum Official {
    Java,
    Go,
    Node,
    Python,
    Maven,
    Gradle,
    Pnpm,
    Bun,
}

impl Official {
    fn of(name: &str) -> Option<Self> {
        match name {
            "java" => Some(Self::Java),
            "go" => Some(Self::Go),
            "node" => Some(Self::Node),
            "python" => Some(Self::Python),
            "maven" => Some(Self::Maven),
            "gradle" => Some(Self::Gradle),
            "pnpm" => Some(Self::Pnpm),
            "bun" => Some(Self::Bun),
            _ => None,
        }
    }

    fn name(self) -> &'static str {
        match self {
            Self::Java => "java",
            Self::Go => "go",
            Self::Node => "node",
            Self::Python => "python",
            Self::Maven => "maven",
            Self::Gradle => "gradle",
            Self::Pnpm => "pnpm",
            Self::Bun => "bun",
        }
    }

    fn publisher(self) -> &'static str {
        match self {
            Self::Java => "Eclipse Temurin",
            Self::Go => "Go",
            Self::Node => "Node.js",
            Self::Python => "CPython",
            Self::Maven => "Apache Maven",
            Self::Gradle => "Gradle",
            Self::Pnpm => "pnpm",
            Self::Bun => "Bun",
        }
    }

    fn catalog_key(self, major: Option<u32>) -> String {
        match self {
            Self::Java => format!("java-{}", major.expect("Java major")),
            _ => self.name().to_owned(),
        }
    }

    fn has_exact_source(self) -> bool {
        matches!(self, Self::Maven | Self::Pnpm | Self::Bun)
    }

    fn checksum_kind(self) -> ChecksumKind {
        match self {
            Self::Maven => ChecksumKind::Sha512,
            _ => ChecksumKind::Sha256,
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum ChecksumKind {
    Sha256,
    Sha512,
}

impl ChecksumKind {
    fn name(self) -> &'static str {
        match self {
            Self::Sha256 => "SHA-256",
            Self::Sha512 => "SHA-512",
        }
    }

    fn record(self) -> &'static str {
        match self {
            Self::Sha256 => ARCHIVE_RECORD,
            Self::Sha512 => SHA512_RECORD,
        }
    }

    fn flag(self) -> &'static str {
        match self {
            Self::Sha256 => "--sha256",
            Self::Sha512 => "--sha512",
        }
    }

    fn valid(self, value: &str) -> bool {
        let len = match self {
            Self::Sha256 => 64,
            Self::Sha512 => 128,
        };
        value.len() == len && value.bytes().all(|byte| byte.is_ascii_hexdigit())
    }
}

#[derive(Clone, Copy)]
enum PackageFormat {
    Zip,
    PnpmExe,
}

impl PackageFormat {
    fn extension(self) -> &'static str {
        match self {
            Self::Zip => "zip",
            Self::PnpmExe => "exe",
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
struct Asset {
    version: String,
    build: u64,
    release: String,
    url: Url,
    filename: Option<String>,
    sha256: Option<String>,
    sha512: Option<String>,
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
        let read_checksum = |field: &str, kind: ChecksumKind| match &value[field] {
            Value::Null => Some(None),
            value => value
                .as_str()
                .filter(|value| kind.valid(value))
                .map(|value| Some(value.to_ascii_lowercase())),
        };
        let sha256 = read_checksum("sha256", ChecksumKind::Sha256)?;
        let sha512 = read_checksum("sha512", ChecksumKind::Sha512)?;
        if sha256.is_some() && sha512.is_some() {
            return None;
        }
        Some(Self {
            version: version.to_owned(),
            build: value["build"].as_u64()?,
            release: value["release"].as_str()?.to_owned(),
            url,
            filename: value["filename"].as_str().map(str::to_owned),
            sha256,
            sha512,
            size: value["size"].as_u64().filter(|size| *size > 0),
        })
    }

    fn to_cache(&self) -> Value {
        json!({
            "version": self.version, "build": self.build, "release": self.release,
            "url": self.url.as_str(), "filename": self.filename, "sha256": self.sha256,
            "sha512": self.sha512, "size": self.size,
        })
    }

    fn checksum(&self) -> Option<(ChecksumKind, &str)> {
        self.sha512
            .as_deref()
            .map(|value| (ChecksumKind::Sha512, value))
            .or_else(|| {
                self.sha256
                    .as_deref()
                    .map(|value| (ChecksumKind::Sha256, value))
            })
    }

    fn set_checksum(&mut self, kind: ChecksumKind, digest: String) {
        match kind {
            ChecksumKind::Sha256 => self.sha256 = Some(digest),
            ChecksumKind::Sha512 => self.sha512 = Some(digest),
        }
    }

    fn format(&self, tool: &str) -> PackageFormat {
        if tool == "pnpm" && self.filename() == "pnpm-win-x64.exe" {
            PackageFormat::PnpmExe
        } else {
            PackageFormat::Zip
        }
    }

    fn filename(&self) -> &str {
        self.filename
            .as_deref()
            .unwrap_or_else(|| self.url.path().rsplit('/').next().unwrap_or_default())
    }

    fn same_package(&self, other: &Self) -> bool {
        self.version == other.version
            && self.build == other.build
            && self.release == other.release
            && self.url == other.url
            && self.filename() == other.filename()
            && self.size == other.size
    }
}

fn valid_sha256(value: &str) -> bool {
    ChecksumKind::Sha256.valid(value)
}

fn usage() -> &'static str {
    choose(
        "Usage: cart list <java|go|node|python|maven|gradle|pnpm|bun>[@series] --remote (cart list java[@major] --remote) | cart install <tool>@<version> [--exact] [--reinstall]",
        "用法：cart list <java|go|node|python|maven|gradle|pnpm|bun>[@系列] --remote（Java 仅接受主版本） | cart install 工具@版本 [--exact] [--reinstall]",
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
    reporter: Reporter<'a>,
}

fn release_cache(root: &Path) -> PathBuf {
    root.join(".cart-downloads").join("releases")
}

fn cached_checksum(dir: &Path, tool: Official, selected: &Asset) -> Option<String> {
    cache::read(dir, &format!("{}-{}", tool.name(), selected.version))
        .ok()
        .flatten()?
        .assets
        .into_iter()
        .filter(|cached| selected.same_package(cached))
        .find_map(|cached| {
            let (kind, digest) = cached.checksum()?;
            (kind == tool.checksum_kind()).then(|| digest.to_owned())
        })
}

fn normalize_cached(tool: Official, catalog: &mut Catalog) {
    if tool == Official::Go {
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
}

impl<'a> Releases<'a> {
    fn new(client: &'a Client, root: Option<&Path>, tool: Official) -> Self {
        Self {
            client,
            cache: root.map(release_cache),
            tool,
            reporter: Reporter::cli(false),
        }
    }

    fn with_reporter(mut self, reporter: Reporter<'a>) -> Self {
        self.reporter = reporter;
        self
    }

    fn load(&self, key: &str) -> Option<Catalog> {
        let mut catalog = cache::load(self.cache.as_deref()?, key)?;
        normalize_cached(self.tool, &mut catalog);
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
                    self.reporter.warning(format!(
                        "{} ({error})",
                        choose(
                            "Could not refresh the official release list",
                            "无法刷新官方发布列表"
                        )
                    ));
                    let origin = Origin::Fallback(catalog.age_minutes());
                    Ok((catalog, origin))
                }
                Some(catalog) if lookup == Lookup::RemoteList => {
                    self.reporter.warning(format!(
                        "{} ({error})",
                        choose("Using cached release list", "正在使用缓存的发布列表")
                    ));
                    let origin = Origin::Fallback(catalog.age_minutes());
                    Ok((catalog, origin))
                }
                _ => Err(error),
            },
        }
    }

    fn select(&self, requested: &str, lookup: Lookup) -> Result<Option<Selection>> {
        let parts = tools::version_parts(requested).expect("validated version");
        if lookup == Lookup::Exact
            && let Some((asset, age)) = self.cached_exact_asset(requested)
        {
            return Ok(Some(Selection {
                asset,
                origin: Origin::Cached(age),
            }));
        }
        if self.tool.has_exact_source() && matches!(lookup, Lookup::Exact | Lookup::Refresh) {
            if lookup == Lookup::Exact
                && let Some(catalog) = self.load(self.tool.name())
            {
                let age = catalog.age_minutes();
                if let Some(asset) = exact_assets(catalog.assets, requested)
                    .into_iter()
                    .max_by(compare_builds)
                {
                    return Ok(Some(Selection {
                        asset,
                        origin: Origin::Cached(age),
                    }));
                }
            }
            let Some(asset) = sources::exact(self.client, self.tool, requested)? else {
                return Ok(None);
            };
            self.save(
                &format!("{}-{requested}", self.tool.name()),
                &Catalog::new(vec![asset.clone()]),
            );
            return Ok(Some(Selection {
                asset,
                origin: Origin::Remote,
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

    fn cached_exact_asset(&self, version: &str) -> Option<(Asset, u64)> {
        if !matches!(self.tool, Official::Node | Official::Gradle) && !self.tool.has_exact_source()
        {
            return None;
        }
        let catalog = self.load(&format!("{}-{version}", self.tool.name()))?;
        let age = catalog.age_minutes();
        catalog
            .assets
            .into_iter()
            .find(|asset| asset.version == version)
            .map(|asset| (asset, age))
    }

    fn resolve_checksum(&self, asset: &mut Asset, refresh: bool) -> Result<()> {
        let kind = self.tool.checksum_kind();
        if let Some((actual, _)) = asset.checksum() {
            return if actual == kind {
                Ok(())
            } else {
                Err(choose("Unexpected official checksum algorithm", "官方校验算法不符").into())
            };
        }
        if !refresh
            && let Some(digest) = self
                .cache
                .as_deref()
                .and_then(|dir| cached_checksum(dir, self.tool, asset))
        {
            asset.set_checksum(kind, digest);
            return Ok(());
        }
        asset.set_checksum(kind, sources::checksum(self.client, self.tool, asset)?);
        self.save(
            &format!("{}-{}", self.tool.name(), asset.version),
            &Catalog::new(vec![asset.clone()]),
        );
        Ok(())
    }

    fn archive_matches(&self, version: &str, digest: &str) -> Result<Option<bool>> {
        if self.tool.has_exact_source() || matches!(self.tool, Official::Node | Official::Gradle) {
            let kind = self.tool.checksum_kind();
            let matches = |asset: &Asset| asset.checksum() == Some((kind, digest));
            if self
                .cached_exact_asset(version)
                .is_some_and(|(asset, _)| matches(&asset))
                || self.load(self.tool.name()).is_some_and(|catalog| {
                    catalog
                        .assets
                        .iter()
                        .any(|asset| asset.version == version && matches(asset))
                })
            {
                return Ok(Some(true));
            }
            let Some(mut selected) = self.select(version, Lookup::Refresh)? else {
                return Ok(None);
            };
            self.resolve_checksum(&mut selected.asset, true)?;
            return Ok(Some(matches(&selected.asset)));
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
    for version in remote_list(root.as_deref(), tool, series, &parts, Reporter::cli(false))? {
        println!(
            "{}@{}\t{}\t{}",
            tool.name(),
            version.version,
            version.publisher,
            version.release
        );
    }
    Ok(())
}

struct RemoteRelease {
    version: String,
    publisher: &'static str,
    release: String,
}

fn remote_list(
    root: Option<&Path>,
    tool: Official,
    series: Option<&str>,
    parts: &[u32],
    reporter: Reporter,
) -> Result<Vec<RemoteRelease>> {
    let client = Client::new();
    let releases = Releases::new(&client, root, tool).with_reporter(reporter);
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
                reporter.warning(choose(
                    "Using cached Java release series",
                    "正在使用缓存的 Java 版本系列",
                ));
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
        releases.catalog(parts, "", Lookup::RemoteList)?.0.assets
    };
    let matching: Vec<_> = ordered(assets)
        .into_iter()
        .rev()
        .filter(|((version, _), _)| version.starts_with(parts))
        .map(|(_, asset)| RemoteRelease {
            version: asset.version,
            publisher: tool.publisher(),
            release: asset.release,
        })
        .collect();
    if matching.is_empty() {
        return Err(no_package(tool, series.unwrap_or("")));
    }
    Ok(matching)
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
        choose("No official package found for", "找不到官方安装包")
    )
    .into()
}

fn offline_hint(target: &str, reporter: Reporter) {
    reporter.stderr(format!(
        "{} cart import {target} \"C:\\path\\package.zip\"",
        choose(
            "For a ZIP you already have, use the full tool version with",
            "已有 ZIP 时可离线导入，请将版本填写为完整版本号后运行"
        )
    ));
}

fn print_download(tool: Official, asset: &Asset, reinstall: bool, reporter: Reporter) {
    let target = format!("{}@{}", tool.name(), asset.version);
    let (kind, digest) = asset.checksum().expect("resolved checksum");
    reporter.stderr(format!(
        "{} {} ({})",
        tool.publisher(),
        asset.version,
        asset.release
    ));
    reporter.stderr(format!(
        "{} {}",
        choose("Download URL", "下载链接"),
        asset.url
    ));
    reporter.stderr(format!(
        "{} {} {digest}",
        choose("Official", "官方"),
        kind.name()
    ));
    reporter.stderr(format!(
        "{} {}",
        choose("To resume, run", "续传命令"),
        retry_command(tool, &asset.version, reinstall)
    ));
    let filename = asset.filename();
    let reinstall = if reinstall { " --reinstall" } else { "" };
    reporter.stderr(format!(
        "{} cart import {target} \"C:\\path\\{filename}\" {} {digest}{reinstall}",
        choose("For a manually downloaded package, run", "手动下载安装包后导入"),
        kind.flag()
    ));
}

fn retry_command(tool: Official, version: &str, reinstall: bool) -> String {
    let exact = if is_series(version) { " --exact" } else { "" };
    let reinstall = if reinstall { " --reinstall" } else { "" };
    format!("cart install {}@{version}{exact}{reinstall}", tool.name())
}

pub fn install_project() -> Result<()> {
    install_project_at(&env::current_dir()?, install_root, Reporter::cli(false))
}

fn install_project_at(
    directory: &Path,
    root: impl FnOnce() -> Result<PathBuf>,
    reporter: Reporter,
) -> Result<()> {
    let path = directory.join("cart.toml");
    let project = read_install_project(&path)?;
    if project.is_empty() {
        reporter.stdout(choose(
            "No tools configured in cart.toml.",
            "cart.toml 中没有配置工具。",
        ));
        return Ok(());
    }

    let root = root()?;
    let installed = tools::discover(&root)?;
    let client = Client::new();
    for (tool, version) in project {
        let version = project_version(&tool, version.as_deref(), &path)?;
        if let Some(local) = installed
            .get(&tool)
            .and_then(|versions| versions.get(version))
            .filter(|local| local.exe.is_file())
        {
            reporter.stdout(format!(
                "{} {tool}@{version}\t{}",
                choose("Using local installation", "使用本地已安装版本"),
                local.home.display()
            ));
            continue;
        }

        let official = project_official(&root, &tool, version)?;
        let progress = format!(
            "{} {tool}@{version}",
            choose("Installing missing version", "正在安装缺失版本")
        );
        reporter.stdout(progress);
        let releases = Releases::new(&client, Some(&root), official).with_reporter(reporter);
        let selected = install_selection(&releases, version, Lookup::Exact)?;
        if matches!(
            install_selected(&root, &releases, selected.asset, InstallMode::Project)?.1,
            InstallOutcome::Cancelled
        ) {
            return Err(choose("Installation cancelled.", "已取消安装。").into());
        }
    }
    Ok(())
}

pub(crate) fn read_install_project(path: &Path) -> Result<crate::Project> {
    read_project(path).map_err(|error| match error.downcast::<io::Error>() {
        Ok(error) if error.kind() == io::ErrorKind::NotFound => choose(
            "No cart.toml in the current directory. Run from the project directory or specify a tool and version.",
            "当前目录没有 cart.toml。请切换到项目目录，或指定工具和版本。",
        )
        .into(),
        Ok(error) => read_error(path, *error).into(),
        Err(error) => error,
    })
}

fn project_official(root: &Path, tool: &str, version: &str) -> Result<Official> {
    if let Some(official) = Official::of(tool)
        && (!tools::PROMOTED_TOOLS.contains(&tool)
            || !crate::builtin_migration::still_legacy(root, tool)?)
    {
        return Ok(official);
    }
    Err(crate::format_message!(
        "{tool}@{version} is unavailable. Import this custom tool version manually first.",
        "{tool}@{version} 不可用。请先手动导入此自定义工具版本。"
    )
    .into())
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
    install_at(
        &root,
        tool,
        &version,
        exact,
        reinstall,
        Reporter::cli(false),
    )
    .map(|_| ())
}

#[derive(Clone, Copy)]
enum InstallOutcome {
    Installed,
    Existing,
    Cancelled,
}

#[derive(Clone, Copy)]
enum InstallMode {
    Explicit { reinstall: bool },
    Project,
}

fn install_at(
    root: &Path,
    tool: Official,
    version: &str,
    exact: bool,
    reinstall: bool,
    reporter: Reporter,
) -> Result<(String, InstallOutcome)> {
    let client = Client::new();
    let releases = Releases::new(&client, Some(root), tool).with_reporter(reporter);
    let lookup = if exact { Lookup::Exact } else { Lookup::Latest };
    let selected = install_selection(&releases, version, lookup)?;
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
    install_selected(
        root,
        &releases,
        selected.asset,
        InstallMode::Explicit { reinstall },
    )
}

pub fn offer_install(root: &Path, tool: &str, version: &str) -> Result<String> {
    let missing = || tools::missing_version(tool, version);
    let official = Official::of(tool).ok_or_else(missing)?;
    if !interactive() {
        return Err(missing().into());
    }
    let client = Client::new();
    let releases = Releases::new(&client, Some(root), official).with_reporter(Reporter::cli(true));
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
    let (version, outcome) = install_selected(
        root,
        &releases,
        selected.asset,
        InstallMode::Explicit { reinstall: false },
    )?;
    if matches!(outcome, InstallOutcome::Cancelled) {
        return Err(choose("Installation cancelled.", "已取消安装。").into());
    }
    Ok(version)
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
        .inspect_err(|_| offline_hint(&format!("{}@{version}", tool.name()), releases.reporter))
}

fn install_selected(
    root: &Path,
    releases: &Releases<'_>,
    mut asset: Asset,
    mode: InstallMode,
) -> Result<(String, InstallOutcome)> {
    let tool = releases.tool;
    let reporter = releases.reporter;
    let migration = match mode {
        InstallMode::Explicit { .. } => {
            crate::builtin_migration::inspect(root, tool.name(), &asset.version)?
        }
        InstallMode::Project => {
            project_official(root, tool.name(), &asset.version)?;
            None
        }
    };
    if let Some(migration) = &migration
        && !confirm_builtin_migration(root, migration, reporter)?
    {
        return Ok((asset.version, InstallOutcome::Cancelled));
    }
    let destination = match Destination::prepare(
        root,
        tool.name(),
        &asset.version,
        mode,
        migration.as_ref().map(|migration| migration.replaces_version),
        reporter,
    )? {
        Preparation::Ready(destination) => destination,
        Preparation::Existing => return Ok((asset.version, InstallOutcome::Existing)),
        Preparation::Cancelled => return Ok((asset.version, InstallOutcome::Cancelled)),
    };
    let reinstall =
        destination.existing || matches!(mode, InstallMode::Explicit { reinstall: true });
    let download_dir = root.join(".cart-downloads");
    if asset.checksum().is_none() {
        reporter.phase(gui_task::Stage::Checksum)?;
    }
    reporter
        .after_wait(releases.resolve_checksum(&mut asset, false))
        .inspect_err(|_| {
            offline_hint(&format!("{}@{}", tool.name(), asset.version), reporter);
        })?;
    print_download(tool, &asset, reinstall, reporter);
    let fetched = match reporter.after_wait(download::fetch_with(
        releases.client,
        &download_dir,
        tool.name(),
        &asset,
        reporter,
    )) {
        Err(error) if reporter.task.is_none() && download::stale_asset(error.as_ref()) => {
            reporter.stage(choose(
                "Refreshing official release information…",
                "正在重新获取官方发布信息…",
            ));
            asset = install_selection(releases, &asset.version, Lookup::Refresh)?.asset;
            releases.resolve_checksum(&mut asset, true)?;
            print_download(tool, &asset, reinstall, reporter);
            download::fetch_with(
                releases.client,
                &download_dir,
                tool.name(),
                &asset,
                reporter,
            )
        }
        Err(error) if download::stale_asset(error.as_ref()) => Err(crate::format_message!(
            "Package unavailable. Refresh releases and confirm again. {error}",
            "所选安装包无法使用，请刷新官方版本后重新确认。{error}"
        )
        .into()),
        result => result,
    }?;
    let checksum = asset.checksum().expect("resolved checksum");
    destination
        .finish(
            fetched.file,
            asset.format(tool.name()),
            checksum,
            true,
            migration.as_ref(),
            reporter,
        )
        .inspect_err(|_| {
            reporter.stderr(format!(
                "{} {}",
                choose("Verified package retained at", "已保留通过校验的安装包"),
                fetched.path.display()
            ));
            reporter.stderr(format!(
                "{} {}",
                choose("To retry, run", "重试命令"),
                retry_command(tool, &asset.version, reinstall)
            ));
        })?;
    if migration.is_some() {
        finish_builtin_migration(root, reporter);
    }
    if let Err(error) = fs::remove_file(&fetched.path) {
        reporter.warning(format!(
            "{} ({error})",
            choose("Could not remove the download cache", "无法清理下载缓存")
        ));
    }
    Ok((asset.version, InstallOutcome::Installed))
}

fn confirm_builtin_migration(
    root: &Path,
    migration: &crate::builtin_migration::Migration,
    reporter: Reporter,
) -> Result<bool> {
    let message = migration.message(root);
    if let Some(task) = reporter.task {
        return task.confirm_builtin_migration(message);
    }
    if !interactive() {
        return Err(format!("{message}\n{}", choose(
            "Replacing the custom configuration requires confirmation in an interactive terminal.",
            "覆盖自定义配置需要在交互式终端确认。"
        )).into());
    }
    confirm(&format!("{message}\n{}", choose(
        "Replace the configuration and install?",
        "是否覆盖配置并安装？"
    )))
}

fn finish_builtin_migration(root: &Path, reporter: Reporter) {
    if let Err(error) = crate::shims::refresh_root(root) {
        reporter.warning(crate::format_message!(
            "Built-in tool installed. Run `cart refresh` to synchronize launchers: {error}",
            "已安装内置工具。请运行 `cart refresh` 同步启动器：{error}"
        ));
    }
}

pub fn import(args: &[OsString]) -> Result<()> {
    let usage = import_usage;
    let [request, archive, rest @ ..] = args else {
        return Err(usage().into());
    };
    let (tool, version) = import_target(request.to_str().ok_or_else(usage)?)?;
    let mut expected = None;
    let mut reinstall = false;
    let mut options = rest;
    while let Some((option, remaining)) = options.split_first() {
        options = match option.to_str() {
            Some("--reinstall") if !reinstall => {
                reinstall = true;
                remaining
            }
            Some(flag @ ("--sha256" | "--sha512")) if expected.is_none() => {
                let kind = if flag == "--sha256" {
                    ChecksumKind::Sha256
                } else {
                    ChecksumKind::Sha512
                };
                let (digest, tail) = remaining.split_first().ok_or_else(usage)?;
                expected = Some((
                    kind,
                    digest
                        .to_str()
                        .filter(|s| kind.valid(s))
                        .ok_or_else(usage)?,
                ));
                tail
            }
            _ => return Err(usage().into()),
        };
    }
    import_at(
        &install_root()?,
        &tool,
        version,
        Path::new(archive),
        expected,
        reinstall,
        Reporter::cli(false),
    )
    .map(|_| ())
}

fn import_usage() -> &'static str {
    choose(
        "Usage: cart import <tool>@<full.version> <ZIP or pnpm EXE path> [--sha256 <digest> | --sha512 <digest>] [--reinstall]",
        "用法：cart import 工具@完整数字版本 ZIP或pnpm EXE路径 [--sha256 摘要 | --sha512 摘要] [--reinstall]",
    )
}

fn import_target(request: &str) -> Result<(String, &str)> {
    let (tool, version) = tools::request(request)?;
    let parts = tools::version_parts(version).expect("validated version");
    if Official::of(&tool).is_none() || parts.len() < 2 {
        return Err(import_usage().into());
    }
    Ok((tool, version))
}

fn import_at(
    root: &Path,
    tool: &str,
    version: &str,
    archive: &Path,
    expected: Option<(ChecksumKind, &str)>,
    reinstall: bool,
    reporter: Reporter,
) -> Result<InstallOutcome> {
    let format = if archive
        .extension()
        .is_some_and(|extension| extension.eq_ignore_ascii_case("exe"))
    {
        if tool != "pnpm" {
            return Err(import_usage().into());
        }
        PackageFormat::PnpmExe
    } else {
        PackageFormat::Zip
    };
    let migration = crate::builtin_migration::inspect(root, tool, version)?;
    if let Some(migration) = &migration
        && !confirm_builtin_migration(root, migration, reporter)?
    {
        return Ok(InstallOutcome::Cancelled);
    }
    let destination = match Destination::prepare(
        root,
        tool,
        version,
        InstallMode::Explicit { reinstall },
        migration.as_ref().map(|migration| migration.replaces_version),
        reporter,
    )? {
        Preparation::Ready(destination) => destination,
        Preparation::Existing => return Ok(InstallOutcome::Existing),
        Preparation::Cancelled => return Ok(InstallOutcome::Cancelled),
    };
    reporter.phase(gui_task::Stage::Verify)?;
    let kind = Official::of(tool).ok_or_else(import_usage)?.checksum_kind();
    let expected_kind = expected.map_or(kind, |(kind, _)| kind);
    let (_, digest, file) = download::open_and_hash(archive, expected_kind, reporter)?;
    if expected.is_some_and(|(_, expected)| !expected.eq_ignore_ascii_case(&digest)) {
        let name = expected_kind.name();
        return Err(crate::format_message!(
            "Imported package does not match the supplied {name}",
            "导入的安装包与指定的 {name} 不匹配"
        )
        .into());
    }
    let (digest, file) = if expected_kind == kind {
        (digest, file)
    } else {
        let (_, digest, file) = download::hash_file(file, kind, reporter)?;
        (digest, file)
    };
    destination.finish(
        file,
        format,
        (kind, &digest),
        false,
        migration.as_ref(),
        reporter,
    )?;
    if migration.is_some() {
        finish_builtin_migration(root, reporter);
    }
    reporter.stderr(format!(
        "{} cart doctor {tool}@{version}",
        choose("To inspect the imported tool, run", "导入后可运行")
    ));
    Ok(InstallOutcome::Installed)
}

pub fn report_archive(root: &Path, tool: &str, version: &str, home: &Path) {
    report_archive_with(root, tool, version, home, Reporter::cli(false));
}

fn report_archive_with(root: &Path, tool: &str, version: &str, home: &Path, reporter: Reporter) {
    let Some(official) = Official::of(tool) else {
        return;
    };
    let checksum = official.checksum_kind();
    let kind = checksum.name();
    let record = File::open(home.join(checksum.record())).and_then(|file| {
        let mut digest = String::new();
        file.take(130).read_to_string(&mut digest)?;
        Ok(digest)
    });
    let digest = match record {
        Ok(digest) if checksum.valid(digest.trim_end_matches('\n')) => {
            digest.trim_end_matches('\n').to_ascii_lowercase()
        }
        Err(error) if error.kind() == io::ErrorKind::NotFound => {
            reporter.stderr(crate::format_message!(
                "Package {kind} not verified: no original package record",
                "原包 {kind} 未核验：没有原包记录"
            ));
            return;
        }
        _ => {
            reporter.warning(crate::format_message!(
                "Warning: package {kind} not verified: invalid original package record",
                "警告：原包 {kind} 未核验，原包记录无效"
            ));
            return;
        }
    };
    let client = Client::new();
    match Releases::new(&client, Some(root), official)
        .with_reporter(reporter)
        .archive_matches(version, &digest)
    {
        Ok(Some(true)) => reporter.stdout(format!(
            "{} ({})",
            crate::format_message!(
                "Original package matches the official {kind}",
                "原包匹配官方 {kind}"
            ),
            official.publisher()
        )),
        Ok(Some(false)) => reporter.warning(format!(
            "{} {} (Windows x64)",
            crate::format_message!(
                "Warning: original package {kind} did not match the official release from",
                "警告：原包 {kind} 未匹配该版本的官方发行包"
            ),
            official.publisher()
        )),
        Ok(None) => reporter.warning(format!(
            "{} {} (Windows x64)",
            crate::format_message!(
                "Warning: package {kind} not verified: no official checksum for this version from",
                "警告：原包 {kind} 未核验，未找到该版本的官方校验值"
            ),
            official.publisher()
        )),
        Err(error) => reporter.warning(format!(
            "{} {} ({error})",
            crate::format_message!(
                "Warning: package {kind} not verified: could not query",
                "警告：原包 {kind} 未核验，无法查询"
            ),
            official.publisher()
        )),
    }
}

pub(crate) fn lock_installation(cache: &Path, tool: &str, version: &str) -> Result<File> {
    archive::lock_installation(cache, tool, version)
}

pub(crate) fn interactive() -> bool {
    io::stdin().is_terminal() && io::stderr().is_terminal()
}

pub(crate) fn confirm(prompt: &str) -> Result<bool> {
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
