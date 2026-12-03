use self::http::{Client, Response, StatusError};
use crate::{Result, choose, doctor, install_root, tools};
use serde_json::Value;
use std::collections::BTreeMap;
use std::fs::{self, File, OpenOptions};
use std::io::{self, IsTerminal, Write};
use std::path::{Component, Path};
use url::Url;

mod download;
mod http;

const API: &str = "https://api.adoptium.net/v3";
const PAGE_SIZE: usize = 20;

#[derive(Clone, Debug)]
struct Asset {
    version: String,
    build: u64,
    release: String,
    url: Url,
    sha256: String,
    size: u64,
}

fn usage() -> &'static str {
    choose(
        "Usage: cart list java[@major] --remote | cart install java@version [--reinstall]",
        "用法：cart list java[@主版本] --remote | cart install java@版本 [--reinstall]",
    )
}

fn request(raw: &str) -> Result<String> {
    let (name, version) = raw.split_once('@').ok_or_else(usage)?;
    if !name.eq_ignore_ascii_case("java") {
        return Err(usage().into());
    }
    let version = match version.strip_prefix("8u") {
        Some(update) if !update.is_empty() && update.bytes().all(|byte| byte.is_ascii_digit()) => {
            format!("8.0.{update}")
        }
        _ => version.to_owned(),
    };
    tools::version_parts(&version).ok_or_else(usage)?;
    Ok(version)
}

fn metadata(response: Response) -> Result<Value> {
    // A page is small. Bound the body even when Content-Length is missing.
    use std::io::Read;
    let status = response.status()?;
    if status != 200 {
        return Err(StatusError(status).into());
    }
    let mut bytes = Vec::new();
    response.take(4 * 1024 * 1024 + 1).read_to_end(&mut bytes)?;
    if bytes.len() > 4 * 1024 * 1024 {
        return Err(choose("Temurin metadata is too large", "Temurin 元数据过大").into());
    }
    Ok(serde_json::from_slice(&bytes)?)
}

fn parse_asset(release: &Value, binary: &Value) -> Option<Asset> {
    let version = &release["version_data"];
    let package = &binary["package"];
    let mut version_number = format!(
        "{}.{}.{}",
        version["major"].as_u64()?,
        version["minor"].as_u64().unwrap_or_default(),
        version["security"].as_u64().unwrap_or_default(),
    );
    if let Some(patch) = version["patch"].as_u64().filter(|&patch| patch != 0) {
        version_number.push_str(&format!(".{patch}"));
    }
    tools::version_parts(&version_number)?;
    let sha256 = package["checksum"].as_str()?;
    let url = Url::parse(package["link"].as_str()?).ok()?;
    let size = package["size"].as_u64()?;
    if sha256.len() != 64
        || !sha256.bytes().all(|byte| byte.is_ascii_hexdigit())
        || url.scheme() != "https"
        || size == 0
        || !package["name"].as_str()?.ends_with(".zip")
    {
        return None;
    }
    Some(Asset {
        version: version_number,
        build: version["build"].as_u64().unwrap_or_default(),
        release: release["release_name"].as_str()?.to_owned(),
        url,
        sha256: sha256.to_ascii_lowercase(),
        size,
    })
}

fn series(client: &Client, api: &str, major: u32) -> Result<Vec<Asset>> {
    let mut assets = Vec::new();
    for page in 0..100 {
        let mut url = Url::parse(&format!("{api}/assets/feature_releases/{major}/ga"))?;
        url.query_pairs_mut().extend_pairs([
            ("os", "windows"),
            ("architecture", "x64"),
            ("image_type", "jdk"),
            ("jvm_impl", "hotspot"),
            ("heap_size", "normal"),
            ("vendor", "eclipse"),
            ("page", &page.to_string()),
            ("page_size", &PAGE_SIZE.to_string()),
        ]);
        let response = client.get(&url, "")?;
        if matches!(response.status()?, 204 | 404) {
            return Ok(assets);
        }
        let value = metadata(response)?;
        let releases = value
            .as_array()
            .ok_or_else(|| choose("Invalid Temurin release list", "Temurin 版本列表无效"))?;
        for release in releases {
            if let Some(binaries) = release["binaries"].as_array() {
                assets.extend(
                    binaries
                        .iter()
                        .filter_map(|binary| parse_asset(release, binary)),
                );
            }
        }
        if releases.len() < PAGE_SIZE {
            return Ok(assets);
        }
    }
    Err(choose(
        "Temurin release list exceeded the page limit",
        "Temurin 版本列表超过分页上限",
    )
    .into())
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
                let current = entry.get();
                if (asset.build, &asset.release) > (current.build, &current.release) {
                    entry.insert(asset);
                }
            }
        }
    }
    versions
}

fn select(assets: Vec<Asset>, requested: &str, prefix: &[u32]) -> Option<Asset> {
    let mut versions = ordered(assets);
    if prefix.len() > 1
        && let Some(exact) = versions.remove(&(prefix.to_vec(), requested.to_owned()))
    {
        return Some(exact);
    }
    versions
        .into_iter()
        .rev()
        .find(|((parts, _), _)| parts.starts_with(prefix))
        .map(|(_, asset)| asset)
}

pub fn list(target: &str) -> Result<()> {
    let client = Client::new();
    let mut assets = Vec::new();
    if target.eq_ignore_ascii_case("java") {
        let releases =
            metadata(client.get(&Url::parse(&format!("{API}/info/available_releases"))?, "")?)?;
        let majors = releases["available_releases"]
            .as_array()
            .ok_or_else(usage)?;
        for chunk in majors.chunks(4) {
            std::thread::scope(|scope| -> Result<()> {
                let handles: Vec<_> = chunk
                    .iter()
                    .filter_map(Value::as_u64)
                    .filter_map(|major| u32::try_from(major).ok())
                    .map(|major| {
                        let client = &client;
                        scope.spawn(move || {
                            series(client, API, major).map_err(|error| error.to_string())
                        })
                    })
                    .collect();
                for handle in handles {
                    assets.extend(handle.join().map_err(|_| "Temurin lookup failed")??);
                }
                Ok(())
            })?;
        }
    } else {
        let major = request(target)?.parse::<u32>().map_err(|_| usage())?;
        assets = series(&client, API, major)?;
    }
    if assets.is_empty() {
        return Err(choose(
            "No matching Temurin JDK ZIP found",
            "找不到符合条件的 Temurin JDK ZIP",
        )
        .into());
    }
    for (_, asset) in ordered(assets).into_iter().rev() {
        println!("java@{}\tEclipse Temurin\t{}", asset.version, asset.release);
    }
    Ok(())
}

pub fn install(target: &str, reinstall: bool) -> Result<()> {
    let requested = request(target)?;
    let parts = tools::version_parts(&requested).expect("validated version");
    let root = install_root()?;
    fs::create_dir_all(&root)?;
    let client = Client::new();
    let asset = select(series(&client, API, parts[0])?, &requested, &parts).ok_or_else(|| {
        format!(
            "{}: java@{requested}",
            choose(
                "No matching Temurin JDK ZIP found",
                "找不到符合条件的 Temurin JDK ZIP"
            )
        )
    })?;
    let cache = root.join(".cart-downloads");
    let java = root.join("java");
    fs::create_dir_all(&cache)?;
    fs::create_dir_all(&java)?;
    let _lock = lock_installation(&cache, &asset.version)?;
    let destination = java.join(&asset.version);
    let backup = java.join(format!(".cart-backup-{}", asset.version));
    recover(&destination, &backup)?;
    let existing = installation_exists(&destination)?;
    if existing && !reinstall {
        println!(
            "java@{} {}",
            asset.version,
            choose(
                "already exists. Use --reinstall to replace it.",
                "已存在。可使用 --reinstall 重新安装。"
            )
        );
        return Ok(());
    }
    if existing && !confirm(&destination)? {
        println!("{}", choose("Reinstall cancelled.", "已取消重新安装。"));
        return Ok(());
    }
    let rules = tools::rules(&root)?;
    let rule = &rules["java"];
    eprintln!("Eclipse Temurin {} ({})", asset.version, asset.release);
    eprintln!(
        "{} cart install java@{}{}",
        choose("To resume, run", "续传命令"),
        asset.version,
        if reinstall { " --reinstall" } else { "" }
    );
    let archive = download::fetch(&client, &cache, &asset)?;
    let stage = java.join(format!(".cart-stage-{}", asset.version));
    remove_directory(&stage)?;
    fs::create_dir(&stage)?;
    let result = (|| -> Result<()> {
        eprintln!("{}", choose("Extracting JDK…", "正在解压 JDK…"));
        extract(&archive, &stage)?;
        let home = find_home(&stage)?;
        let install = rule.installation(home);
        eprintln!(
            "{}",
            choose("Checking Java version…", "正在检查 Java 版本…")
        );
        doctor::verify_java(&asset.version, &install)?;
        publish(&install.home, &destination, &backup, existing)
    })();
    if let Err(error) = result {
        return Err(format!(
            "{}: {error}. {} {}",
            choose("Installation failed", "安装失败"),
            choose("Temporary installation directory:", "临时安装目录："),
            stage.display()
        )
        .into());
    }
    for cleanup in [
        remove_directory(&stage),
        remove_directory(&backup),
        download::discard(&archive),
    ] {
        if let Err(error) = cleanup {
            eprintln!(
                "{}: {error}",
                choose("Installation cleanup failed", "安装后的临时文件清理失败")
            );
        }
    }
    if let Err(error) = crate::daemon::refresh_inventory(&root) {
        eprintln!(
            "{}: {error}",
            choose("Could not notify Cart daemon", "无法通知 Cart 后台")
        );
    }
    println!(
        "{} java@{}\t{}",
        choose("Installed", "已安装"),
        asset.version,
        destination.display()
    );
    Ok(())
}

fn lock_installation(cache: &Path, version: &str) -> Result<File> {
    let lock = OpenOptions::new()
        .read(true)
        .write(true)
        .create(true)
        .truncate(false)
        .open(cache.join(format!("java-{version}.lock")))?;
    match lock.try_lock() {
        Ok(()) => Ok(lock),
        Err(std::fs::TryLockError::WouldBlock) => Err(choose(
            "Another Cart process is installing this version. Retry when it finishes.",
            "另一个 Cart 进程正在安装此版本，请等待完成后重试。",
        )
        .into()),
        Err(std::fs::TryLockError::Error(error)) => Err(error.into()),
    }
}

fn confirm(destination: &Path) -> Result<bool> {
    if !io::stdin().is_terminal() || !io::stderr().is_terminal() {
        return Err(choose(
            "Reinstall requires an interactive terminal",
            "重新安装需要交互式终端确认",
        )
        .into());
    }
    eprint!(
        "{} {} [y/N] ",
        choose("Replace", "是否替换"),
        destination.display()
    );
    io::stderr().flush()?;
    let mut answer = String::new();
    io::stdin().read_line(&mut answer)?;
    Ok(matches!(
        answer.trim().to_ascii_lowercase().as_str(),
        "y" | "yes"
    ))
}

fn recover(destination: &Path, backup: &Path) -> io::Result<()> {
    if backup.try_exists()? {
        if installation_exists(destination)? {
            remove_directory(backup)?;
        } else {
            fs::rename(backup, destination)?;
        }
    }
    Ok(())
}

fn installation_exists(path: &Path) -> io::Result<bool> {
    match fs::symlink_metadata(path) {
        Ok(metadata) if metadata.is_dir() => Ok(true),
        Ok(_) => Err(io::Error::new(
            io::ErrorKind::AlreadyExists,
            format!(
                "{} {}",
                choose(
                    "Expected an installation directory at",
                    "预期安装目录，但该位置已被占用"
                ),
                path.display(),
            ),
        )),
        Err(error) if error.kind() == io::ErrorKind::NotFound => Ok(false),
        Err(error) => Err(error),
    }
}

fn publish(home: &Path, destination: &Path, backup: &Path, existing: bool) -> Result<()> {
    if existing {
        fs::rename(destination, backup).map_err(|error| {
            format!(
                "{} {}: {error}",
                choose(
                    "Could not move the existing installation. Close programs using",
                    "无法移走原安装。请关闭正在使用以下目录的程序"
                ),
                destination.display()
            )
        })?;
    }
    if let Err(error) = fs::rename(home, destination) {
        if existing && let Err(restore) = fs::rename(backup, destination) {
            return Err(format!(
                "{} {error}; {} {}: {restore}",
                choose("Could not publish:", "无法落位："),
                choose("could not restore backup at", "无法恢复备份"),
                backup.display()
            )
            .into());
        }
        return Err(error.into());
    }
    Ok(())
}

fn remove_directory(path: &Path) -> io::Result<()> {
    match fs::remove_dir_all(path) {
        Err(error) if error.kind() == io::ErrorKind::NotFound => Ok(()),
        result => result,
    }
}

fn extract(archive: &Path, stage: &Path) -> Result<()> {
    let mut archive = zip::ZipArchive::new(File::open(archive)?)?;
    for index in 0..archive.len() {
        let mut entry = archive.by_index(index)?;
        let relative = entry
            .enclosed_name()
            .filter(|path| {
                !path.as_os_str().is_empty()
                    && path.components().all(|component| match component {
                        Component::Normal(name) => safe_windows_name(&name.to_string_lossy()),
                        _ => false,
                    })
            })
            .filter(|_| !entry.is_symlink())
            .ok_or_else(|| choose("Unsafe ZIP entry", "ZIP 条目路径不安全"))?;
        let path = stage.join(relative);
        if entry.is_dir() {
            fs::create_dir_all(path)?;
        } else {
            fs::create_dir_all(path.parent().expect("entry has parent"))?;
            io::copy(&mut entry, &mut File::create_new(path)?)?;
        }
    }
    Ok(())
}

fn safe_windows_name(name: &str) -> bool {
    let stem = name
        .split('.')
        .next()
        .unwrap_or_default()
        .trim_end()
        .to_ascii_uppercase();
    !name.ends_with(['.', ' '])
        && !name.contains([':', '\\'])
        && !matches!(
            stem.as_str(),
            "CON" | "PRN" | "AUX" | "NUL" | "CONIN$" | "CONOUT$"
        )
        && !["COM", "LPT"].iter().any(|prefix| {
            stem.strip_prefix(prefix).is_some_and(|suffix| {
                matches!(
                    suffix,
                    "1" | "2" | "3" | "4" | "5" | "6" | "7" | "8" | "9" | "¹" | "²" | "³"
                )
            })
        })
}

fn find_home(stage: &Path) -> Result<std::path::PathBuf> {
    let mut candidates = Vec::new();
    if stage.join("bin/java.exe").is_file() {
        candidates.push(stage.to_owned());
    } else {
        for entry in fs::read_dir(stage)? {
            let entry = entry?;
            if entry.file_type()?.is_dir() && entry.path().join("bin/java.exe").is_file() {
                candidates.push(entry.path());
            }
        }
    }
    if candidates.len() != 1 {
        return Err(choose(
            "Expected one JDK directory in the ZIP",
            "ZIP 中应有且只有一个 JDK 目录",
        )
        .into());
    }
    Ok(candidates.pop().expect("one JDK directory"))
}

#[cfg(test)]
mod tests;
