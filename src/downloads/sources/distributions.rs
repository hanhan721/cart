use super::{Client, Response, StatusError, body, checksum_entry, entries, get_json, metadata};
use crate::downloads::{Asset, ChecksumKind, OFFICIAL_LIMIT, Official};
use crate::{Result, choose, tools};
use serde_json::Value;
use url::Url;

const MAVEN_CENTRAL: &str = "https://repo.maven.apache.org/maven2/org/apache/maven/apache-maven";
const MAVEN_ARCHIVE: &str = "https://archive.apache.org/dist/maven";
const GRADLE_DISTRIBUTIONS: &str = "https://services.gradle.org/distributions";
const GITHUB_PAGE_SIZE: usize = 100;
// GitHub can advertise further pages but rejects release list results after 1,000.
const GITHUB_PAGE_LIMIT: u32 = 10;
const GITHUB_HEADERS: &str = "Accept: application/vnd.github+json\r\nAccept-Encoding: identity\r\n";

fn asset(version: &str, release: &str, url: &str, filename: String) -> Option<Asset> {
    Some(Asset {
        version: version.to_owned(),
        build: 0,
        release: release.to_owned(),
        url: Url::parse(url).ok()?,
        filename: Some(filename),
        sha256: None,
        sha512: None,
        size: None,
    })
}

pub(super) fn maven_releases(client: &Client) -> Result<Vec<Asset>> {
    let url = Url::parse(&format!("{MAVEN_CENTRAL}/maven-metadata.xml"))?;
    let xml = body(
        client.get(&url, "Accept-Encoding: identity\r\n")?,
        OFFICIAL_LIMIT,
    )?;
    maven_catalog(std::str::from_utf8(&xml)?)
}

fn maven_catalog(xml: &str) -> Result<Vec<Asset>> {
    // This Maven metadata element contains plain numeric releases and prerelease labels.
    let versions = xml
        .split_once("<versions>")
        .and_then(|(_, rest)| rest.split_once("</versions>"))
        .map(|(versions, _)| versions)
        .ok_or_else(|| choose("Invalid Maven release metadata", "Maven 发布元数据无效"))?;
    Ok(versions
        .split("<version>")
        .skip(1)
        .filter_map(|entry| entry.split_once("</version>"))
        .filter_map(|(version, _)| maven_asset(version.trim()))
        .collect())
}

fn maven_asset(version: &str) -> Option<Asset> {
    let parts = tools::version_parts(version)?;
    let [major, _, _] = parts[..] else {
        return None;
    };
    // SHA-512 is published in the Apache archive from 3.5.3 and in Central from 3.9.1.
    if parts.as_slice() < [3, 5, 3].as_slice() {
        return None;
    }
    let filename = format!("apache-maven-{version}-bin.zip");
    let url = if parts.as_slice() < [3, 9, 1].as_slice() {
        maven_archive(major, version, &filename)
    } else {
        format!("{MAVEN_CENTRAL}/{version}/{filename}")
    };
    asset(version, version, &url, filename)
}

fn maven_archive(major: u32, version: &str, filename: &str) -> String {
    format!("{MAVEN_ARCHIVE}/maven-{major}/{version}/binaries/{filename}")
}

pub(super) fn gradle_releases(client: &Client) -> Result<Vec<Asset>> {
    let index = get_json(client, "https://services.gradle.org/versions/all")?;
    Ok(entries(&index)?.iter().filter_map(gradle_asset).collect())
}

fn gradle_asset(release: &Value) -> Option<Asset> {
    let version = release["version"].as_str()?;
    if tools::version_parts(version)?.len() < 2
        || [
            "snapshot",
            "nightly",
            "releaseNightly",
            "broken",
            "activeRc",
        ]
        .iter()
        .any(|&field| release[field] == true)
        || release["final"] == false
        || release["released"] == false
    {
        return None;
    }
    let filename = format!("gradle-{version}-bin.zip");
    let url = format!("{GRADLE_DISTRIBUTIONS}/{filename}");
    if release["downloadUrl"] != url {
        return None;
    }
    let mut selected = asset(version, version, &url, filename)?;
    selected.sha256 = release["checksum"]
        .as_str()
        .filter(|value| ChecksumKind::Sha256.valid(value))
        .map(str::to_ascii_lowercase);
    (selected.sha256.is_some() || release["checksumUrl"] == format!("{url}.sha256"))
        .then_some(selected)
}

fn github_source(tool: Official) -> (&'static str, &'static str) {
    match tool {
        Official::Bun => ("oven-sh/bun", "bun-v"),
        Official::Pnpm => ("pnpm/pnpm", "v"),
        _ => unreachable!("GitHub release source"),
    }
}

pub(super) fn github_releases(client: &Client, tool: Official) -> Result<Vec<Asset>> {
    let (repo, _) = github_source(tool);
    let url = format!("https://api.github.com/repos/{repo}/releases");
    github_pages(tool, |page| {
        let url = Url::parse(&format!("{url}?per_page={GITHUB_PAGE_SIZE}&page={page}"))?;
        client.get(&url, GITHUB_HEADERS)
    })
}

fn github_pages(tool: Official, request: impl Fn(u32) -> Result<Response>) -> Result<Vec<Asset>> {
    let mut assets = Vec::new();
    for page in 1..=GITHUB_PAGE_LIMIT {
        let response = request(page)?;
        let more = response
            .header("Link")?
            .is_some_and(|link| link.split(',').any(|part| part.contains("rel=\"next\"")));
        let value = metadata(response)?;
        assets.extend(
            entries(&value)?
                .iter()
                .filter_map(|entry| github_asset(tool, entry)),
        );
        if !more {
            break;
        }
    }
    Ok(assets)
}

fn github_asset(tool: Official, release: &Value) -> Option<Asset> {
    #[cfg(any(target_arch = "x86", target_arch = "x86_64"))]
    let avx2 = std::is_x86_feature_detected!("avx2");
    #[cfg(not(any(target_arch = "x86", target_arch = "x86_64")))]
    let avx2 = false;
    github_asset_for_cpu(tool, release, avx2)
}

fn github_asset_for_cpu(tool: Official, release: &Value, avx2: bool) -> Option<Asset> {
    let (repo, prefix) = github_source(tool);
    let tag = release["tag_name"].as_str()?;
    let version = tag.strip_prefix(prefix)?;
    if tools::version_parts(version)?.len() != 3
        || release["draft"].as_bool()?
        || release["prerelease"].as_bool()?
    {
        return None;
    }
    let base = format!("https://github.com/{repo}/releases/download/{tag}");
    let files = release["assets"].as_array()?;
    let find = |name: &str| {
        let url = format!("{base}/{name}");
        files.iter().find(|file| {
            file["name"] == name
                && file["browser_download_url"] == url
                && file["state"] == "uploaded"
        })
    };
    let names: &[&str] = match tool {
        Official::Bun if avx2 => &["bun-windows-x64.zip", "bun-windows-x64-baseline.zip"],
        Official::Bun => &["bun-windows-x64-baseline.zip", "bun-windows-x64.zip"],
        Official::Pnpm => &["pnpm-win32-x64.zip", "pnpm-win-x64.exe"],
        _ => unreachable!("GitHub release source"),
    };
    names.iter().find_map(|&name| {
        let file = find(name)?;
        let mut selected = asset(
            version,
            tag,
            file["browser_download_url"].as_str()?,
            name.into(),
        )?;
        selected.size = file["size"].as_u64().filter(|size| *size > 0);
        selected.sha256 = file["digest"]
            .as_str()
            .and_then(|digest| digest.strip_prefix("sha256:"))
            .filter(|digest| ChecksumKind::Sha256.valid(digest))
            .map(str::to_ascii_lowercase);
        (selected.sha256.is_some() || (tool == Official::Bun && find("SHASUMS256.txt").is_some()))
            .then_some(selected)
    })
}

pub(in crate::downloads) fn exact(
    client: &Client,
    tool: Official,
    version: &str,
) -> Result<Option<Asset>> {
    if tool == Official::Maven {
        let Some(mut selected) = maven_asset(version) else {
            return Ok(None);
        };
        return match checksum(client, tool, &selected) {
            Ok(value) => {
                selected.sha512 = Some(value);
                Ok(Some(selected))
            }
            Err(error) if not_found(&*error) => Ok(None),
            Err(error) => Err(error),
        };
    }

    let (repo, prefix) = github_source(tool);
    let url = Url::parse(&format!(
        "https://api.github.com/repos/{repo}/releases/tags/{prefix}{version}"
    ))?;
    match metadata(client.get(&url, GITHUB_HEADERS)?) {
        Ok(value) => Ok(github_asset(tool, &value).filter(|asset| asset.version == version)),
        Err(error) if not_found(&*error) => Ok(None),
        Err(error) => Err(error),
    }
}

fn not_found(error: &(dyn std::error::Error + 'static)) -> bool {
    matches!(
        error.downcast_ref::<StatusError>(),
        Some(StatusError(404 | 410))
    )
}

pub(in crate::downloads) fn checksum(
    client: &Client,
    tool: Official,
    selected: &Asset,
) -> Result<String> {
    if tool == Official::Node {
        return super::node_checksum(client, selected);
    }
    let (url, limit) = match tool {
        Official::Maven => (Url::parse(&format!("{}.sha512", selected.url))?, 4096),
        Official::Gradle => (Url::parse(&format!("{}.sha256", selected.url))?, 4096),
        Official::Bun => (selected.url.join("SHASUMS256.txt")?, 1024 * 1024),
        _ => return Err(missing_checksum(tool)),
    };
    let get = |url| body(client.get(url, "Accept-Encoding: identity\r\n")?, limit);
    let bytes = match get(&url) {
        Err(error)
            if tool == Official::Maven
                && url.host_str() == Some("repo.maven.apache.org")
                && not_found(&*error) =>
        {
            let major =
                tools::version_parts(&selected.version).expect("validated Maven version")[0];
            let archive = maven_archive(major, &selected.version, selected.filename());
            get(&Url::parse(&format!("{archive}.sha512"))?)?
        }
        result => result?,
    };
    let text = std::str::from_utf8(&bytes)?;
    if tool == Official::Bun {
        return checksum_entry(text, selected.filename()).ok_or_else(|| missing_checksum(tool));
    }
    sidecar_checksum(text, selected.filename(), tool.checksum_kind())
        .ok_or_else(|| missing_checksum(tool))
}

fn sidecar_checksum(text: &str, filename: &str, kind: ChecksumKind) -> Option<String> {
    let text = text.trim();
    let digest = if let Some((digest, name)) = text.split_once(char::is_whitespace) {
        if name.trim_start().trim_start_matches('*') != filename {
            return None;
        }
        digest
    } else {
        text
    };
    kind.valid(digest).then(|| digest.to_ascii_lowercase())
}

fn missing_checksum(tool: Official) -> Box<dyn std::error::Error> {
    let kind = tool.checksum_kind().name();
    crate::format_message!(
        "No official {kind} checksum for the package",
        "未找到安装包的官方 {kind} 校验值"
    )
    .into()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::downloads::tests::{response, server};
    use serde_json::json;

    #[test]
    fn maven_catalog_uses_archived_checksums_for_older_stable_releases() {
        let xml = r#"<metadata><versioning><latest>4.0.0-rc-7</latest><versions>
            <version>3.3.9</version><version>3.6.3</version><version>3.8.8</version>
            <version>3.9.9</version><version>4.0.0-rc-7</version>
        </versions></versioning></metadata>"#;
        let versions = maven_catalog(xml).unwrap();
        assert_eq!(
            versions
                .iter()
                .map(|v| v.version.as_str())
                .collect::<Vec<_>>(),
            ["3.6.3", "3.8.8", "3.9.9"]
        );
        assert_eq!(
            versions[0].url.as_str(),
            "https://archive.apache.org/dist/maven/maven-3/3.6.3/binaries/apache-maven-3.6.3-bin.zip"
        );
        assert_eq!(
            versions[2].url.as_str(),
            "https://repo.maven.apache.org/maven2/org/apache/maven/apache-maven/3.9.9/apache-maven-3.9.9-bin.zip"
        );
    }

    #[test]
    fn maven_sidecar_accepts_a_digest_with_the_matching_filename() {
        let digest = "A".repeat(128);
        let name = "apache-maven-3.6.2-bin.zip";
        let sidecar = format!("{digest}  {name}\n");
        assert_eq!(
            sidecar_checksum(&sidecar, name, ChecksumKind::Sha512),
            Some(digest.to_ascii_lowercase())
        );
        assert_eq!(
            sidecar_checksum(
                &sidecar,
                "apache-maven-3.6.2-bin.tar.gz",
                ChecksumKind::Sha512
            ),
            None
        );
    }

    #[test]
    fn gradle_catalog_selects_the_binary_distribution_checksum() {
        let sha256 = "a".repeat(64);
        let mut release = json!({
            "version": "8.14", "final": true, "released": true,
            "downloadUrl": "https://services.gradle.org/distributions/gradle-8.14-bin.zip",
            "checksumUrl": "https://services.gradle.org/distributions/gradle-8.14-bin.zip.sha256",
            "checksum": sha256, "wrapperChecksum": "b".repeat(64),
        });
        assert_eq!(
            gradle_asset(&release).unwrap().checksum(),
            Some((ChecksumKind::Sha256, sha256.as_str()))
        );
        release["checksum"] = Value::Null;
        assert_eq!(gradle_asset(&release).unwrap().checksum(), None);
        release["snapshot"] = json!(true);
        assert!(gradle_asset(&release).is_none());
        release["snapshot"] = json!(false);
        release["downloadUrl"] =
            json!("https://services.gradle.org/distributions/gradle-8.14-all.zip");
        assert!(gradle_asset(&release).is_none());
    }

    fn github_release(tool: Official, version: &str, files: &[(&str, Option<&str>)]) -> Value {
        let (repo, prefix) = github_source(tool);
        let tag = format!("{prefix}{version}");
        let assets = files.iter().map(|(name, digest)| {
            json!({
                "name":name, "digest":digest, "size":32, "state":"uploaded",
                "browser_download_url":format!("https://github.com/{repo}/releases/download/{tag}/{name}"),
            })
        }).collect::<Vec<_>>();
        json!({"tag_name":tag, "draft":false, "prerelease":false, "assets":assets})
    }

    #[test]
    fn github_catalog_follows_pages_and_skips_unverifiable_pnpm() {
        let sha256 = "a".repeat(64);
        let digest = format!("sha256:{sha256}");
        let zip = github_release(
            Official::Pnpm,
            "11.0.0",
            &[("pnpm-win32-x64.zip", Some(&digest))],
        );
        let mut preview = zip.clone();
        preview["prerelease"] = json!(true);
        let exe = github_release(
            Official::Pnpm,
            "10.26.1",
            &[("pnpm-win-x64.exe", Some(&digest))],
        );
        let unsigned = github_release(Official::Pnpm, "9.15.9", &[("pnpm-win-x64.exe", None)]);
        let (base, requests) = server(vec![
            response(
                "200 OK",
                "Link: <https://api.github.com/repositories/123/releases?page=2>; rel=\"next\"\r\n",
                &json!([zip, preview]).to_string(),
            ),
            response(
                "200 OK",
                "Link: <https://api.github.com/repositories/123/releases?page=1>; rel=\"prev\"\r\n",
                &json!([exe, unsigned]).to_string(),
            ),
        ]);
        let client = Client::for_test();
        let assets = github_pages(Official::Pnpm, |page| {
            client.get(&Url::parse(&format!("{base}/?page={page}"))?, "")
        })
        .unwrap();
        let requests = requests.join().unwrap();
        assert!(requests[1].starts_with("get /?page=2 "));
        assert_eq!(
            assets
                .iter()
                .map(|asset| asset.filename())
                .collect::<Vec<_>>(),
            ["pnpm-win32-x64.zip", "pnpm-win-x64.exe"]
        );
        assert_eq!(
            assets[1].checksum(),
            Some((ChecksumKind::Sha256, sha256.as_str()))
        );
    }

    #[test]
    fn bun_catalog_uses_only_the_official_windows_x64_zip_and_its_checksum() {
        let mut release = github_release(
            Official::Bun,
            "1.1.0",
            &[("bun-windows-x64.zip", None), ("SHASUMS256.txt", None)],
        );
        let mut asset = github_asset(Official::Bun, &release).unwrap();
        assert_eq!(asset.checksum(), None);
        let sha256 = "a".repeat(64);
        let (base, requests) = server(vec![response(
            "200 OK",
            "",
            &format!(
                "{}  bun-windows-x64-baseline.zip\n{sha256} *bun-windows-x64.zip\n",
                "b".repeat(64)
            ),
        )]);
        asset.url = Url::parse(&format!("{base}/bun-windows-x64.zip")).unwrap();
        assert_eq!(
            checksum(&Client::for_test(), Official::Bun, &asset).unwrap(),
            sha256
        );
        assert!(requests.join().unwrap()[0].starts_with("get /shasums256.txt "));
        release["assets"][1]["browser_download_url"] =
            json!("https://example.invalid/SHASUMS256.txt");
        assert!(github_asset(Official::Bun, &release).is_none());
    }

    #[test]
    fn bun_prefers_the_baseline_package_on_older_windows_processors() {
        let sha256 = format!("sha256:{}", "a".repeat(64));
        let release = github_release(
            Official::Bun,
            "1.1.0",
            &[
                ("bun-windows-x64.zip", Some(&sha256)),
                ("bun-windows-x64-baseline.zip", Some(&sha256)),
            ],
        );
        let selected = |avx2| github_asset_for_cpu(Official::Bun, &release, avx2).unwrap();
        assert_eq!(selected(false).filename(), "bun-windows-x64-baseline.zip");
        assert_eq!(selected(true).filename(), "bun-windows-x64.zip");
    }
}
