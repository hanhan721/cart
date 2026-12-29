use super::http::{Client, Response, StatusError};
use super::{Asset, OFFICIAL_LIMIT, Official, valid_sha256};
use crate::{Result, choose, tools};
use serde_json::Value;
use std::io::Read;
use url::Url;

mod distributions;
pub(super) use distributions::{checksum, exact};

const API: &str = "https://api.adoptium.net/v3";
pub(super) const PAGE_SIZE: usize = 20;

pub(super) fn releases(client: &Client, tool: Official, major: Option<u32>) -> Result<Vec<Asset>> {
    match tool {
        Official::Java => series(
            client,
            API,
            major.expect("Java catalog is scoped to a major version"),
        ),
        Official::Go => {
            let index = get_json(client, "https://go.dev/dl/?mode=json&include=all")?;
            Ok(entries(&index)?.iter().filter_map(go_asset).collect())
        }
        Official::Node => {
            let index = get_json(client, "https://nodejs.org/dist/index.json")?;
            Ok(entries(&index)?.iter().filter_map(node_asset).collect())
        }
        Official::Python => python_releases(client),
        Official::Maven => distributions::maven_releases(client),
        Official::Gradle => distributions::gradle_releases(client),
        Official::Pnpm | Official::Bun => distributions::github_releases(client, tool),
    }
}

pub(super) fn java_majors(client: &Client) -> Result<Vec<u32>> {
    let index = get_json(client, &format!("{API}/info/available_releases"))?;
    Ok(entries(&index["available_releases"])?
        .iter()
        .filter_map(|v| u32::try_from(v.as_u64()?).ok())
        .collect())
}

fn entries(value: &Value) -> Result<&Vec<Value>> {
    value
        .as_array()
        .ok_or_else(|| choose("Invalid official release list", "官方版本列表无效").into())
}

fn get_json(client: &Client, url: &str) -> Result<Value> {
    metadata(client.get(&Url::parse(url)?, "Accept-Encoding: identity\r\n")?)
}

fn metadata(response: Response) -> Result<Value> {
    Ok(serde_json::from_slice(&body(response, OFFICIAL_LIMIT)?)?)
}

fn body(response: Response, limit: u64) -> Result<Vec<u8>> {
    let status = response.status()?;
    if status != 200 {
        return Err(StatusError(status).into());
    }
    let mut bytes = Vec::new();
    response.take(limit + 1).read_to_end(&mut bytes)?;
    if bytes.len() as u64 > limit {
        return Err(choose(
            "Official release metadata is too large",
            "官方发布元数据过大",
        )
        .into());
    }
    // Some endpoints return a UTF-8 BOM.
    if bytes.starts_with(b"\xef\xbb\xbf") {
        bytes.drain(..3);
    }
    Ok(bytes)
}

pub(super) fn go_asset(release: &Value) -> Option<Asset> {
    let name = release["version"].as_str()?;
    let version = name.strip_prefix("go")?;
    let parts = tools::version_parts(version)?;
    if !release["stable"].as_bool()? {
        return None;
    }
    let filename = format!("{name}.windows-amd64.zip");
    let file = release["files"].as_array()?.iter().find(|entry| {
        entry["filename"] == filename
            && entry["os"] == "windows"
            && entry["arch"] == "amd64"
            && entry["kind"] == "archive"
    })?;
    let sha256 = file["sha256"].as_str().filter(|s| valid_sha256(s))?;
    Some(Asset {
        version: match parts.as_slice() {
            [major] => format!("{major}.0.0"),
            _ => version.to_owned(),
        },
        build: 0,
        release: name.to_owned(),
        url: Url::parse(&format!("https://go.dev/dl/{filename}")).ok()?,
        filename: Some(filename),
        sha256: Some(sha256.to_ascii_lowercase()),
        sha512: None,
        size: file["size"].as_u64().filter(|n| *n > 0),
    })
}

pub(super) fn node_asset(release: &Value) -> Option<Asset> {
    let name = release["version"].as_str()?;
    let version = name.strip_prefix('v')?;
    tools::version_parts(version)?;
    if !release["files"]
        .as_array()?
        .iter()
        .any(|file| file == "win-x64-zip")
    {
        return None;
    }
    let filename = format!("node-{name}-win-x64.zip");
    Some(Asset {
        version: version.to_owned(),
        build: 0,
        release: name.to_owned(),
        url: Url::parse(&format!("https://nodejs.org/dist/{name}/{filename}")).ok()?,
        filename: Some(filename),
        sha256: None,
        sha512: None,
        size: None,
    })
}

pub(super) fn node_checksum(client: &Client, asset: &Asset) -> Result<String> {
    let url = asset.url.join("SHASUMS256.txt")?;
    let bytes = body(
        client.get(&url, "Accept-Encoding: identity\r\n")?,
        1024 * 1024,
    )?;
    checksum_entry(std::str::from_utf8(&bytes)?, asset.filename()).ok_or_else(|| {
        choose(
            "Official Node.js checksum for the ZIP was not found",
            "未找到 Node.js ZIP 的官方 SHA-256",
        )
        .into()
    })
}

pub(super) fn checksum_entry(text: &str, filename: &str) -> Option<String> {
    text.lines().find_map(|line| {
        let (sha256, name) = line.split_once(char::is_whitespace)?;
        (name.trim_start().trim_start_matches('*') == filename && valid_sha256(sha256))
            .then(|| sha256.to_ascii_lowercase())
    })
}

fn python_releases(client: &Client) -> Result<Vec<Asset>> {
    let mut page = Url::parse("https://www.python.org/ftp/python/index-windows.json")?;
    let mut assets = Vec::new();
    for _ in 0..32 {
        let catalog = metadata(client.get(&page, "Accept-Encoding: identity\r\n")?)?;
        assets.extend(
            entries(&catalog["versions"])?
                .iter()
                .filter_map(|entry| python_asset(entry, &page)),
        );
        let Some(next) = catalog["next"].as_str().filter(|next| !next.is_empty()) else {
            return Ok(assets);
        };
        page = page.join(next)?;
        if !python_url(&page) {
            return Err(choose(
                "Invalid Python release index URL",
                "Python 发布索引地址无效",
            )
            .into());
        }
    }
    Err(choose(
        "Python release list exceeded the page limit",
        "Python 版本列表超过分页上限",
    )
    .into())
}

fn python_url(url: &Url) -> bool {
    url.scheme() == "https"
        && url.host_str() == Some("www.python.org")
        && url.path().starts_with("/ftp/python/")
}

pub(super) fn python_asset(entry: &Value, page: &Url) -> Option<Asset> {
    let version = entry["sort-version"].as_str()?;
    tools::version_parts(version)?;
    let tag = entry["tag"].as_str()?.strip_suffix("-64")?;
    tools::version_parts(tag)?;
    if entry["company"] != "PythonCore" {
        return None;
    }
    let url = page.join(entry["url"].as_str()?).ok()?;
    let sha256 = entry["hash"]["sha256"]
        .as_str()
        .filter(|s| valid_sha256(s))?;
    if !python_url(&url) || !url.path().ends_with("-amd64.zip") {
        return None;
    }
    Some(Asset {
        version: version.to_owned(),
        build: 0,
        release: version.to_owned(),
        url,
        filename: None,
        sha256: Some(sha256.to_ascii_lowercase()),
        sha512: None,
        size: None,
    })
}

pub(super) fn parse_asset(release: &Value, binary: &Value) -> Option<Asset> {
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
    let filename = package["name"].as_str()?;
    let size = package["size"].as_u64()?;
    if sha256.len() != 64
        || !sha256.bytes().all(|byte| byte.is_ascii_hexdigit())
        || url.scheme() != "https"
        || size == 0
        || !filename.ends_with(".zip")
    {
        return None;
    }
    Some(Asset {
        version: version_number,
        build: version["build"].as_u64().unwrap_or_default(),
        release: release["release_name"].as_str()?.to_owned(),
        url,
        filename: Some(filename.to_owned()),
        sha256: Some(sha256.to_ascii_lowercase()),
        sha512: None,
        size: Some(size),
    })
}

pub(super) fn series(client: &Client, api: &str, major: u32) -> Result<Vec<Asset>> {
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
