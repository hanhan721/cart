use super::{
    Asset, Catalog, Client, Official, PackageFormat, cache, cached_checksum, normalize_cached,
    ordered, release_cache, sources,
};
use crate::{Result, choose, display_error, format_message, tools};
use std::collections::BTreeSet;
use std::fs;
use std::io;
use std::path::{Path, PathBuf};

/// The precise Windows x64 package selected in the catalog. Keep this value
/// through confirmation so a new catalog cannot substitute another build.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct OfficialPackage {
    tool: &'static str,
    pub(super) asset: Asset,
}

impl OfficialPackage {
    pub fn tool(&self) -> &'static str {
        self.tool
    }

    pub fn version(&self) -> &str {
        &self.asset.version
    }

    pub fn release(&self) -> &str {
        &self.asset.release
    }

    pub fn build(&self) -> u64 {
        self.asset.build
    }

    pub fn url(&self) -> &str {
        self.asset.url.as_str()
    }

    pub fn filename(&self) -> &str {
        self.asset.filename()
    }

    pub fn sha256(&self) -> Option<&str> {
        self.asset.sha256.as_deref()
    }

    pub fn checksum(&self) -> Option<&str> {
        self.asset.checksum().map(|(_, digest)| digest)
    }

    pub fn checksum_label(&self) -> &'static str {
        Official::of(self.tool)
            .expect("catalog tool")
            .checksum_kind()
            .name()
    }

    pub fn format_label(&self) -> &'static str {
        match self.asset.format(self.tool) {
            PackageFormat::Zip => "ZIP",
            PackageFormat::PnpmExe => "EXE",
        }
    }

    pub fn size(&self) -> Option<u64> {
        self.asset.size
    }

    /// Read only the selected release's checksum cache.
    pub fn load_cached_checksum(&mut self, root: &Path) {
        if self.asset.checksum().is_none()
            && let Some(tool) = Official::of(self.tool)
            && let Some(digest) = cached_checksum(&release_cache(root), tool, &self.asset)
        {
            self.asset.set_checksum(tool.checksum_kind(), digest);
        }
    }

    pub(super) fn matches_confirmation(&self, root: &Path, confirmed: &Asset) -> bool {
        if self.asset == *confirmed {
            return true;
        }
        if self.asset.checksum().is_some()
            || confirmed.checksum().is_none()
            || !self.asset.same_package(confirmed)
        {
            return false;
        }
        let mut package = self.clone();
        package.load_cached_checksum(root);
        package.asset.checksum() == confirmed.checksum()
    }
}

#[derive(Default)]
pub struct ReleaseCatalog {
    pub packages: Vec<OfficialPackage>,
    pub cached_sections: usize,
    /// Age of the oldest successfully read catalog (Java has one per major).
    pub oldest_age_minutes: Option<u64>,
    /// Unix seconds for the oldest successfully read catalog.
    pub oldest_fetched_at: Option<u64>,
    pub read_errors: Vec<String>,
}

pub struct RefreshReport {
    pub catalog: ReleaseCatalog,
    pub updated_sections: usize,
    pub write_failures: usize,
    pub failures: Vec<String>,
}

/// Disk only. This path creates no HTTP client and never updates cache files.
pub fn cached_official_releases(root: &Path, name: &str) -> ReleaseCatalog {
    let mut snapshot = ReleaseCatalog::default();
    let Some(tool) = Official::of(name) else {
        return snapshot;
    };
    let dir = release_cache(root);
    let keys = if tool == Official::Java {
        java_cache_keys(&dir, &mut snapshot.read_errors)
    } else {
        vec![(tool.catalog_key(None), None)]
    };
    let mut assets = Vec::new();
    for (key, major) in keys {
        match cache::read(&dir, &key) {
            Ok(Some(mut catalog)) => {
                snapshot.cached_sections += 1;
                snapshot.oldest_fetched_at = Some(
                    snapshot
                        .oldest_fetched_at
                        .unwrap_or(u64::MAX)
                        .min(catalog.fetched),
                );
                snapshot.oldest_age_minutes = Some(
                    snapshot
                        .oldest_age_minutes
                        .unwrap_or(0)
                        .max(catalog.age_minutes()),
                );
                normalize_cached(tool, &mut catalog);
                assets.extend(catalog.assets.into_iter().filter(|asset| {
                    major.is_none_or(|major| {
                        tools::version_parts(&asset.version)
                            .and_then(|parts| parts.first().copied())
                            == Some(major)
                    })
                }));
            }
            Ok(None) => {}
            Err(error) => snapshot
                .read_errors
                .push(format!("{key}.bin ({})", display_error(&*error))),
        }
    }
    snapshot.packages = ordered(assets)
        .into_values()
        .rev()
        .map(|asset| OfficialPackage {
            tool: tool.name(),
            asset,
        })
        .collect();
    snapshot
}

fn java_cache_keys(dir: &Path, errors: &mut Vec<String>) -> Vec<(String, Option<u32>)> {
    let entries = match fs::read_dir(dir) {
        Ok(entries) => entries,
        Err(error) if error.kind() == io::ErrorKind::NotFound => return Vec::new(),
        Err(error) => {
            errors.push(format!("{} ({})", dir.display(), display_error(&error)));
            return Vec::new();
        }
    };
    let mut keys = Vec::new();
    for entry in entries {
        match entry {
            Ok(entry) => {
                let file = entry.file_name();
                if let Some(key) = file.to_str().and_then(|file| file.strip_suffix(".bin"))
                    && let Some(number) = key.strip_prefix("java-")
                    && let Ok(major) = number.parse::<u32>()
                    && number == major.to_string()
                {
                    keys.push((key.to_owned(), Some(major)));
                }
            }
            Err(error) => errors.push(format!("{} ({})", dir.display(), display_error(&error))),
        }
    }
    keys.sort_by_key(|(_, major)| *major);
    keys
}

/// Explicit network operation. Successful sections replace their disk cache;
/// failed sections keep the previous file and are returned with their errors.
pub fn refresh_official_releases(root: &Path, name: &str) -> RefreshReport {
    let client = Client::new();
    refresh_with(
        root,
        name,
        || sources::java_majors(&client),
        |tool, major| sources::releases(&client, tool, major),
    )
}

pub(super) fn refresh_with(
    root: &Path,
    name: &str,
    java_majors: impl FnOnce() -> Result<Vec<u32>>,
    fetch: impl Fn(Official, Option<u32>) -> Result<Vec<Asset>> + Sync,
) -> RefreshReport {
    let mut report = RefreshReport {
        catalog: ReleaseCatalog::default(),
        updated_sections: 0,
        write_failures: 0,
        failures: Vec::new(),
    };
    let dir = release_cache(root);
    let sections = match Official::of(name) {
        Some(Official::Java) => match java_majors() {
            Ok(majors) if !majors.is_empty() => {
                majors.into_iter().map(Some).collect::<BTreeSet<_>>()
            }
            Ok(_) => {
                report.failures.push(
                    choose(
                        "Adoptium returned no Java major versions",
                        "Adoptium 未返回 Java 主版本",
                    )
                    .into(),
                );
                BTreeSet::new()
            }
            Err(error) => {
                report.failures.push(format_message!(
                    "Cannot fetch Java major versions ({})",
                    "无法获取 Java 主版本 ({})",
                    display_error(&*error)
                ));
                BTreeSet::new()
            }
        },
        Some(_) => BTreeSet::from([None]),
        None => BTreeSet::new(),
    };
    if let Some(tool) = Official::of(name) {
        let sections: Vec<_> = sections.into_iter().collect();
        for chunk in sections.chunks(4) {
            std::thread::scope(|scope| {
                let handles: Vec<_> = chunk
                    .iter()
                    .map(|&major| {
                        let key = tool.catalog_key(major);
                        let fetch = &fetch;
                        let dir = &dir;
                        let task =
                            scope.spawn(move || refresh_section(dir, &key, || fetch(tool, major)));
                        (major, task)
                    })
                    .collect();
                for (major, task) in handles {
                    let result = task.join().unwrap_or_else(|_| {
                        Err(RefreshFailure::Fetch(
                            choose("Background task exited unexpectedly", "后台任务异常退出")
                                .into(),
                        ))
                    });
                    let key = tool.catalog_key(major);
                    match result {
                        Ok(()) => report.updated_sections += 1,
                        Err(RefreshFailure::Fetch(error)) => report.failures.push(format_message!(
                            "{key} · Cannot fetch official releases ({error})",
                            "{key} · 获取官方版本失败 ({error})"
                        )),
                        Err(RefreshFailure::Write(error)) => {
                            report.write_failures += 1;
                            report.failures.push(format_message!(
                                "{key} · Cannot write to shared cache ({error})",
                                "{key} · 无法写入共享缓存 ({error})"
                            ));
                        }
                    }
                }
            });
        }
    }
    report.catalog = cached_official_releases(root, name);
    report
}

enum RefreshFailure {
    Fetch(String),
    Write(String),
}

fn refresh_section(
    dir: &Path,
    key: &str,
    fetch: impl FnOnce() -> Result<Vec<Asset>>,
) -> std::result::Result<(), RefreshFailure> {
    let assets = fetch().map_err(|error| RefreshFailure::Fetch(display_error(&*error)))?;
    cache::write(dir, key, &Catalog::new(assets))
        .map_err(|error| RefreshFailure::Write(display_error(&*error)))
}

/// The managed destination for a package, independent of catalog changes.
pub fn official_install_path(root: &Path, package: &OfficialPackage) -> PathBuf {
    root.join(package.tool()).join(package.version())
}
