use super::archive::{lock_installation, publish, recover};
use super::sources::{PAGE_SIZE, parse_asset, series};
use super::*;
use serde_json::json;
use sha2::{Digest, Sha256};
use std::io::{BufRead, BufReader};
use std::net::TcpListener;
use std::path::PathBuf;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::thread::{self, JoinHandle};
use std::time::{Duration, Instant};

struct Temp(PathBuf);

impl Temp {
    fn new() -> Self {
        static NEXT: AtomicUsize = AtomicUsize::new(0);
        let path = Path::new("target").join(format!(
            "temurin-test-{}-{}",
            std::process::id(),
            NEXT.fetch_add(1, Ordering::Relaxed)
        ));
        fs::create_dir_all(&path).unwrap();
        Self(path)
    }
}

impl Drop for Temp {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

pub(super) fn server(responses: Vec<String>) -> (String, JoinHandle<Vec<String>>) {
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let url = format!("http://{}", listener.local_addr().unwrap());
    listener.set_nonblocking(true).unwrap();
    let handle = thread::spawn(move || {
        let mut requests = Vec::new();
        for response in responses {
            let deadline = Instant::now() + Duration::from_secs(5);
            let mut stream = loop {
                match listener.accept() {
                    Ok((stream, _)) => break stream,
                    Err(error)
                        if error.kind() == io::ErrorKind::WouldBlock
                            && Instant::now() < deadline =>
                    {
                        thread::sleep(Duration::from_millis(5));
                    }
                    Err(error) => panic!("missing fixture request: {error}"),
                }
            };
            stream.set_nonblocking(false).unwrap();
            stream
                .set_read_timeout(Some(Duration::from_secs(2)))
                .unwrap();
            let mut reader = BufReader::new(&stream);
            let mut request = String::new();
            loop {
                let mut line = String::new();
                if reader.read_line(&mut line).unwrap() == 0 || line == "\r\n" {
                    break;
                }
                request.push_str(&line);
            }
            requests.push(request.to_ascii_lowercase());
            stream.write_all(response.as_bytes()).unwrap();
        }
        requests
    });
    (url, handle)
}

pub(super) fn response(status: &str, headers: &str, body: &str) -> String {
    format!(
        "HTTP/1.1 {status}\r\nConnection: close\r\n{headers}Content-Length: {}\r\n\r\n{body}",
        body.len()
    )
}

fn test_client() -> Client {
    Client::for_test()
}

fn asset(url: &str, payload: &str) -> Asset {
    Asset {
        version: "21.0.2".to_owned(),
        build: 13,
        release: "jdk-21.0.2+13".to_owned(),
        url: Url::parse(url).unwrap(),
        filename: None,
        sha256: Some(format!("{:x}", Sha256::digest(payload.as_bytes()))),
        sha512: None,
        size: Some(payload.len() as u64),
    }
}

fn part(cache: &Path, asset: &Asset) -> PathBuf {
    cache.join(format!(
        "java-{}-{}.part",
        asset.version,
        asset.checksum().unwrap().1
    ))
}

#[test]
fn gui_cache_reads_shared_java_go_and_node_catalogs() {
    use gui_catalog::cached_official_releases;
    let temp = Temp::new();
    let root = &temp.0;
    let dir = release_cache(root);
    let absent = cached_official_releases(root, "java");
    assert_eq!(absent.cached_sections, 0);
    assert!(absent.read_errors.is_empty());

    let older = asset("https://example.invalid/jdk-old.zip", "old");
    let newest = Asset {
        build: 14,
        release: "jdk-21.0.2+14".to_owned(),
        url: Url::parse("https://example.invalid/jdk-new.zip?keep=query").unwrap(),
        filename: Some("jdk-21.0.2-windows-x64.zip".into()),
        ..older.clone()
    };
    let java8 = Asset {
        version: "8.0.402".into(),
        ..older.clone()
    };
    cache::write(&dir, "java-21", &Catalog::new(vec![older, newest.clone()])).unwrap();
    let mut older_section = Catalog::new(vec![java8]);
    older_section.fetched -= 30;
    cache::write(&dir, "java-8", &older_section).unwrap();
    cache::write(&dir, "java-17", &Catalog::new(Vec::new())).unwrap();
    fs::write(dir.join("java-11.bin"), b"broken catalog").unwrap();
    let java = cached_official_releases(root, "java");
    assert_eq!(java.cached_sections, 3);
    assert_eq!(java.oldest_age_minutes, Some(0));
    assert_eq!(java.oldest_fetched_at, Some(older_section.fetched));
    assert_eq!(java.read_errors.len(), 1);
    assert!(java.read_errors[0].contains("java-11.bin"));
    let [first, last] = java.packages.as_slice() else {
        panic!("expected two Java versions")
    };
    assert_eq!(first.version(), "21.0.2");
    assert_eq!(first.build(), 14);
    assert_eq!(first.release(), "jdk-21.0.2+14");
    assert_eq!(first.url(), newest.url.as_str());
    assert_eq!(first.filename(), "jdk-21.0.2-windows-x64.zip");
    assert_eq!(first.sha256(), newest.sha256.as_deref());
    assert_eq!(last.version(), "8.0.402");
    assert_eq!(last.filename(), "jdk-old.zip");

    let go = Asset {
        version: "1.20.0".into(),
        release: "go1.20".into(),
        ..newest
    };
    cache::write(&dir, "go", &Catalog::new(vec![go])).unwrap();
    let go = cached_official_releases(root, "go");
    assert_eq!(go.packages[0].version(), "1.20");

    let node =
        sources::node_asset(&json!({"version": "v22.0.0", "files": ["win-x64-zip"]})).unwrap();
    cache::write(&dir, "node", &Catalog::new(vec![node])).unwrap();
    let node = cached_official_releases(root, "node");
    assert_eq!(node.packages[0].sha256(), None);
    assert_eq!(node.packages[0].filename(), "node-v22.0.0-win-x64.zip");
}

#[test]
fn gui_refresh_preserves_failed_sections_and_reports_cache_write_errors() {
    use gui_catalog::{cached_official_releases, refresh_with};
    let temp = Temp::new();
    let root = &temp.0;
    let dir = release_cache(root);
    let original = asset("https://example.invalid/original.zip", "old");
    cache::write(&dir, "java-21", &Catalog::new(vec![original.clone()])).unwrap();
    let previous = fs::read(dir.join("java-21.bin")).unwrap();

    let (url, requests) = server(vec![response("200 OK", "", "[]")]);
    let client = test_client();
    let report = refresh_with(
        root,
        "java",
        || Ok(vec![21, 17, 17]),
        |tool, major| {
            assert!(tool == Official::Java);
            match major {
                Some(17) => series(&client, &url, 17),
                Some(21) => Err("fixture offline".into()),
                _ => panic!("unexpected requested series"),
            }
        },
    );
    let requests = requests.join().unwrap();
    assert_eq!(requests.len(), 1);
    assert!(requests[0].contains("/assets/feature_releases/17/ga?"));
    assert_eq!(report.updated_sections, 1);
    assert_eq!(report.catalog.cached_sections, 2);
    assert_eq!(report.catalog.packages[0].url(), original.url.as_str());
    assert!(report.failures[0].contains("java-21"));
    assert_eq!(fs::read(dir.join("java-21.bin")).unwrap(), previous);

    let report = refresh_with(
        root,
        "java",
        || Err("offline".into()),
        |_, _| panic!("series source should not run after the major index failed"),
    );
    assert_eq!(report.updated_sections, 0);
    assert_eq!(report.catalog.packages[0].url(), original.url.as_str());
    assert!(report.failures[0].contains("offline"));

    let blocked = temp.0.join("blocked");
    fs::create_dir_all(blocked.join(".cart-downloads")).unwrap();
    fs::write(
        release_cache(&blocked),
        b"regular file blocks the cache directory",
    )
    .unwrap();
    let report = refresh_with(
        &blocked,
        "go",
        || panic!("Go has no major index"),
        |tool, major| {
            assert!(tool == Official::Go && major.is_none());
            Ok(vec![original.clone()])
        },
    );
    assert_eq!(report.updated_sections, 0);
    assert!(report.failures[0].contains("Cannot write to shared cache"));
    assert!(cached_official_releases(&blocked, "go").packages.is_empty());
}

#[test]
fn interrupted_transfer_resumes_with_validator() {
    let temp = Temp::new();
    let (url, requests) = server(vec![
        "HTTP/1.1 200 OK\r\nConnection: close\r\nContent-Length: 6\r\nETag: \"v1\"\r\n\r\nabc"
            .to_owned(),
        response(
            "206 Partial Content",
            "Content-Range: bytes 3-5/6\r\nETag: \"v1\"\r\n",
            "def",
        ),
    ]);
    let asset = asset(&url, "abcdef");
    let downloaded = download::fetch(&test_client(), &temp.0, "java", &asset).unwrap();
    assert_eq!(fs::read_to_string(downloaded.path).unwrap(), "abcdef");
    let requests = requests.join().unwrap();
    assert!(requests[1].contains("range: bytes=3-\r\n"));
    assert!(requests[1].contains("if-range: \"v1\"\r\n"));
}

#[test]
fn restarts_when_range_is_ignored_or_rejected() {
    for rejection in [
        None,
        Some("416 Range Not Satisfiable"),
        Some("206 Partial Content"),
    ] {
        let temp = Temp::new();
        let mut responses = Vec::new();
        if let Some(status) = rejection {
            responses.push(response(status, "Content-Range: bytes 1-2/6\r\n", ""));
        }
        responses.push(response("200 OK", "", "abcdef"));
        let (url, requests) = server(responses);
        let asset = asset(&url, "abcdef");
        fs::write(part(&temp.0, &asset), "abc").unwrap();
        let downloaded = download::fetch(&test_client(), &temp.0, "java", &asset).unwrap();
        assert_eq!(fs::read_to_string(downloaded.path).unwrap(), "abcdef");
        let requests = requests.join().unwrap();
        assert!(requests[0].contains("range: bytes=3-\r\n"));
        if rejection.is_some() {
            assert!(requests[1].starts_with("get / http/1.1"));
            assert!(!requests[1].contains("range: bytes="));
        }
    }
}

#[test]
fn invalid_hash_discards_the_saved_bytes() {
    let temp = Temp::new();
    let (url, requests) = server(vec![response("200 OK", "ETag: \"v1\"\r\n", "abc")]);
    let asset = asset(&url, "bad");
    let Err(error) = download::fetch(&test_client(), &temp.0, "java", &asset) else {
        panic!("invalid hash must fail the transfer");
    };
    assert!(download::stale_asset(error.as_ref()));
    requests.join().unwrap();
    assert_eq!(fs::read_dir(temp.0.join("partial")).unwrap().count(), 0);
    assert_eq!(fs::read_dir(temp.0.join("verified")).unwrap().count(), 0);
}

#[test]
fn maven_uses_sha512_for_the_verified_download_and_exact_cache() {
    let temp = Temp::new();
    let payload = "archive fixture";
    let sha512 = concat!(
        "5479a9237d4c16e9ec9f3ba4de607fc5e658f68e4d16b20d1e20591b01a2da32c",
        "2614ec2ce0ffa46dd5df079314d597c6443406eaa350362a02fcc82a4425873",
    );
    let (url, requests) = server(vec![response("200 OK", "", payload)]);
    let mut selected = asset(&url, payload);
    selected.version = "3.6.3".into();
    selected.sha256 = None;
    selected.sha512 = Some(sha512.into());
    let client = test_client();
    let fetched = download::fetch(&client, &temp.0, "maven", &selected).unwrap();
    requests.join().unwrap();
    assert_eq!(fetched.path.extension().unwrap(), "zip");
    assert_eq!(fs::read_to_string(fetched.path).unwrap(), payload);

    selected.url = Url::parse(
        "https://archive.apache.org/dist/maven/maven-3/3.6.3/binaries/apache-maven-3.6.3-bin.zip",
    )
    .unwrap();
    cache::write(
        &release_cache(&temp.0),
        "maven-3.6.3",
        &Catalog::new(vec![selected.clone()]),
    )
    .unwrap();
    let releases = Releases::new(&client, Some(&temp.0), Official::Maven);
    let resolved = releases.select("3.6.3", Lookup::Exact).unwrap().unwrap();
    assert!(matches!(resolved.origin, Origin::Cached(_)));
    assert_eq!(resolved.asset, selected);
    assert_eq!(
        releases.archive_matches("3.6.3", sha512).unwrap(),
        Some(true)
    );
}

#[test]
fn gui_catalog_reports_checksum_and_format_before_checksum_resolution() {
    let temp = Temp::new();
    let dir = release_cache(&temp.0);
    let mut maven = asset("https://example.invalid/apache-maven-3.6.3-bin.zip", "zip");
    maven.version = "3.6.3".into();
    maven.sha256 = None;
    cache::write(&dir, "maven", &Catalog::new(vec![maven])).unwrap();
    let mut pnpm = asset("https://example.invalid/pnpm-win-x64.exe", "exe");
    pnpm.version = "10.26.1".into();
    cache::write(&dir, "pnpm", &Catalog::new(vec![pnpm.clone()])).unwrap();

    let maven = gui_catalog::cached_official_releases(&temp.0, "maven");
    assert_eq!(maven.packages[0].format_label(), "ZIP");
    assert_eq!(maven.packages[0].checksum_label(), "SHA-512");
    assert_eq!(maven.packages[0].checksum(), None);
    let catalog = gui_catalog::cached_official_releases(&temp.0, "pnpm");
    assert_eq!(catalog.packages[0].format_label(), "EXE");
    assert_eq!(catalog.packages[0].checksum_label(), "SHA-256");
    assert_eq!(catalog.packages[0].checksum(), pnpm.sha256.as_deref());
}

#[test]
fn pnpm_standalone_download_uses_exe_cache_and_managed_filename() {
    let temp = Temp::new();
    let payload = "standalone exe fixture";
    let (url, requests) = server(vec![response("200 OK", "", payload)]);
    let mut selected = asset(&url, payload);
    selected.version = "10.26.1".into();
    selected.filename = Some("pnpm-win-x64.exe".into());
    let fetched = download::fetch(&test_client(), &temp.0, "pnpm", &selected).unwrap();
    requests.join().unwrap();
    assert_eq!(fetched.path.extension().unwrap(), "exe");
    let stage = temp.0.join("stage");
    fs::create_dir(&stage).unwrap();
    archive::unpack(
        fetched.file,
        &stage,
        selected.format("pnpm"),
        Reporter::cli(false),
    )
    .unwrap();
    assert_eq!(fs::read_to_string(stage.join("pnpm.exe")).unwrap(), payload);
}

fn release(version: &str, build: u32) -> Value {
    let parts = tools::version_parts(version).unwrap();
    json!({"release_name": format!("jdk-{version}+{build}"),
        "version_data": {"major": parts[0], "minor": parts[1], "security": parts[2],
            "patch": parts.get(3), "semver": format!("{}.{}.{}+{build}", parts[0], parts[1], parts[2]), "build": build},
        "binaries": [{"package": {"checksum": "a".repeat(64), "size": 10,
            "link": "https://example.com/jdk.zip", "name": "jdk.zip"}}]})
}

#[test]
fn preserves_fourth_version_component_when_semver_encodes_it_in_the_build() {
    let release = release("21.0.13.1", 2);
    assert_eq!(
        parse_asset(&release, &release["binaries"][0])
            .unwrap()
            .version,
        "21.0.13.1"
    );
}

#[test]
fn paginates_and_prefers_newest_build_of_exact_match() {
    let first = serde_json::to_string(&vec![release("8.0.382", 5); PAGE_SIZE]).unwrap();
    let second = json!([release("8.0.382", 6), release("8.0.392", 8)]).to_string();
    let (url, requests) = server(vec![
        response("200 OK", "", &first),
        response("200 OK", "", &second),
    ]);
    let assets = series(&test_client(), &url, 8).unwrap();
    let (_, requested) = target("java@8u382").unwrap();
    let selected = exact_assets(assets.clone(), &requested)
        .into_iter()
        .max_by(compare_builds)
        .unwrap();
    assert_eq!(selected.version, "8.0.382");
    assert_eq!(selected.build, 6);
    assert_eq!(latest(assets, &[8]).unwrap().version, "8.0.392");
    let requests = requests.join().unwrap();
    assert!(requests[0].contains("page=0&"));
    assert!(requests[1].contains("page=1&"));
    assert!(requests[0].contains("architecture=x64"));
}

#[test]
fn publish_survives_a_short_lock_on_the_staged_runtime() {
    use std::os::windows::fs::OpenOptionsExt;

    let temp = Temp::new();
    let stage = temp.0.join(".cart-stage-26.15.0/node-v26.15.0-win-x64");
    let destination = temp.0.join("26.15.0");
    fs::create_dir_all(&stage).unwrap();
    fs::write(stage.join("node.exe"), "runtime").unwrap();
    let locked = fs::OpenOptions::new()
        .read(true)
        .share_mode(1 | 2) // Allow reads and writes, but not deletion or renaming.
        .open(stage.join("node.exe"))
        .unwrap();
    let release = thread::spawn(move || {
        thread::sleep(Duration::from_millis(235));
        drop(locked);
    });
    let result = publish(&stage, &destination, &temp.0.join("backup"), false);
    release.join().unwrap();
    result.unwrap();
    assert_eq!(
        fs::read_to_string(destination.join("node.exe")).unwrap(),
        "runtime"
    );
}

#[test]
fn failed_replacement_and_interrupted_swap_restore_old_installation() {
    let temp = Temp::new();
    let destination = temp.0.join("21.0.2");
    let backup = temp.0.join("backup");
    fs::create_dir(&destination).unwrap();
    fs::write(destination.join("old"), "old installation").unwrap();
    assert!(publish(&temp.0.join("missing-stage"), &destination, &backup, true).is_err());
    assert_eq!(
        fs::read_to_string(destination.join("old")).unwrap(),
        "old installation"
    );
    fs::rename(&destination, &backup).unwrap();
    recover(&destination, &backup).unwrap();
    assert!(destination.join("old").is_file());

    fs::rename(&destination, &backup).unwrap();
    fs::write(&destination, "unrelated file").unwrap();
    assert!(recover(&destination, &backup).is_err());
    assert!(backup.join("old").is_file());
}

#[test]
fn installations_for_the_same_version_share_a_lock() {
    let temp = Temp::new();
    let lock = lock_installation(&temp.0, "java", "21.0.2").unwrap();
    assert!(lock_installation(&temp.0, "java", "21.0.2").is_err());
    assert!(lock_installation(&temp.0, "java", "21.0.3").is_ok());
    drop(lock);
    assert!(lock_installation(&temp.0, "java", "21.0.2").is_ok());
}

#[test]
fn cached_release_survives_a_network_failure_but_corrupt_data_does_not() {
    let temp = Temp::new();
    let client = test_client();
    let releases = Releases::new(&client, Some(&temp.0), Official::Java);
    let cache_dir = releases.cache.as_ref().unwrap();
    let path = cache_dir.join("java-21.bin");
    let original = asset("https://example.com/old.zip", "old archive");
    let updated = asset("https://example.com/new.zip", "new archive");
    let parts = [21, 0, 2];
    let refresh_error = || Err("fixture is offline".into());

    releases.save("java-21", &Catalog::new(vec![original.clone()]));
    assert_eq!(
        releases
            .catalog_with(&parts, "21.0.2", Lookup::Exact, || panic!(
                "exact hit should use the cache"
            ))
            .unwrap()
            .0
            .assets[0]
            .url,
        original.url
    );
    assert_eq!(
        releases
            .catalog_with(&[21], "", Lookup::CachedLatest, || panic!(
                "use should select from the existing cache"
            ))
            .unwrap()
            .0
            .assets[0]
            .url,
        original.url
    );
    assert_eq!(
        releases
            .catalog_with(&[21], "", Lookup::RemoteList, refresh_error)
            .unwrap()
            .0
            .assets[0]
            .url,
        original.url
    );

    let mut bytes = fs::read(&path).unwrap();
    *bytes.last_mut().unwrap() ^= 1;
    fs::write(&path, bytes).unwrap();
    assert!(
        releases
            .catalog_with(&[21], "", Lookup::RemoteList, refresh_error)
            .is_err()
    );
    let catalog = releases
        .catalog_with(&parts, "21.0.2", Lookup::Exact, || {
            Ok(vec![updated.clone()])
        })
        .unwrap();
    assert_eq!(catalog.0.assets[0].url, updated.url);
    assert_eq!(releases.load("java-21").unwrap().assets[0].url, updated.url);

    let mut bytes = fs::read(&path).unwrap();
    bytes.pop();
    fs::write(&path, bytes).unwrap();
    assert!(
        releases
            .catalog_with(&parts, "21.0.2", Lookup::Exact, refresh_error)
            .is_err()
    );
}

#[test]
fn major_install_refreshes_even_with_a_cache_and_reports_a_fallback() {
    let temp = Temp::new();
    let client = test_client();
    let releases = Releases::new(&client, Some(&temp.0), Official::Java);
    let original = asset("https://example.com/old.zip", "original");
    let mut newer = asset("https://example.com/new.zip", "new");
    newer.version = "21.0.3".into();
    releases.save("java-21", &Catalog::new(vec![original]));
    let (catalog, origin) = releases
        .catalog_with(&[21], "21", Lookup::Latest, || Ok(vec![newer.clone()]))
        .unwrap();
    assert!(matches!(origin, Origin::Remote));
    assert_eq!(latest(catalog.assets, &[21]).unwrap().version, "21.0.3");

    let (catalog, origin) = releases
        .catalog_with(&[21], "21", Lookup::Latest, || {
            Err("fixture is offline".into())
        })
        .unwrap();
    assert!(matches!(origin, Origin::Fallback(_)));
    assert_eq!(latest(catalog.assets, &[21]).unwrap().version, "21.0.3");

    let (catalog, origin) = releases
        .catalog_with(&[21], "21", Lookup::Latest, || Ok(Vec::new()))
        .unwrap();
    assert!(matches!(origin, Origin::Remote));
    assert!(latest(catalog.assets, &[21]).is_none());
}

#[test]
fn temurin_checksum_matches_an_older_build_of_the_same_version() {
    let temp = Temp::new();
    let client = test_client();
    let releases = Releases::new(&client, Some(&temp.0), Official::Java);
    let original = asset("https://example.com/old.zip", "original");
    let mut newer = asset("https://example.com/new.zip", "newer");
    newer.build = original.build + 1;
    releases.save("java-21", &Catalog::new(vec![original.clone(), newer]));
    assert_eq!(
        releases
            .archive_matches("21.0.2", original.checksum().unwrap().1)
            .unwrap(),
        Some(true)
    );
}

#[test]
fn downloads_without_catalog_size_resume_using_the_http_range() {
    let temp = Temp::new();
    let (url, requests) = server(vec![response(
        "206 Partial Content",
        "Content-Range: bytes 3-5/6\r\n",
        "def",
    )]);
    let mut asset = asset(&url, "abcdef");
    asset.size = None;
    fs::write(
        temp.0.join(format!(
            "node-{}-{}.part",
            asset.version,
            asset.checksum().unwrap().1
        )),
        "abc",
    )
    .unwrap();
    let download = download::fetch(&test_client(), &temp.0, "node", &asset).unwrap();
    assert_eq!(fs::read_to_string(download.path).unwrap(), "abcdef");
    assert!(requests.join().unwrap()[0].contains("range: bytes=3-\r\n"));
}

#[test]
fn an_occupied_install_can_retry_with_the_verified_zip_without_network() {
    use std::os::windows::fs::OpenOptionsExt;

    let temp = Temp::new();
    let (url, requests) = server(vec![response("200 OK", "", "abcdef")]);
    let mut asset = asset(&url, "abcdef");
    asset.size = None;
    let downloaded = download::fetch(&test_client(), &temp.0, "node", &asset).unwrap();
    assert_eq!(
        downloaded.path.parent(),
        Some(temp.0.join("verified").as_path())
    );
    assert_eq!(fs::read_dir(temp.0.join("partial")).unwrap().count(), 0);
    requests.join().unwrap();

    let destination = temp.0.join("installed");
    let stage = temp.0.join("stage");
    let backup = temp.0.join("backup");
    fs::create_dir(&destination).unwrap();
    fs::create_dir(&stage).unwrap();
    fs::write(destination.join("original"), "existing runtime").unwrap();
    fs::write(stage.join("replacement"), "new runtime").unwrap();
    let locked = fs::OpenOptions::new()
        .read(true)
        .share_mode(1 | 2)
        .custom_flags(0x0200_0000) // FILE_FLAG_BACKUP_SEMANTICS allows opening a directory.
        .open(&destination)
        .unwrap();
    let error = publish(&stage, &destination, &backup, true).unwrap_err();
    assert!(error.to_string().contains("left unchanged"));
    assert!(destination.join("original").is_file());
    drop(downloaded.file);
    drop(locked);

    let retried = download::fetch(&test_client(), &temp.0, "node", &asset).unwrap();
    assert_eq!(retried.path, downloaded.path);
    assert_eq!(fs::read_to_string(&retried.path).unwrap(), "abcdef");
    publish(&stage, &destination, &backup, true).unwrap();
    assert!(destination.join("replacement").is_file());
}

#[test]
fn detects_expired_links_separately_from_proxy_errors() {
    let temp = Temp::new();
    for (status, stale) in [
        ("404 Not Found", true),
        ("410 Gone", true),
        ("407 Proxy Authentication Required", false),
    ] {
        let (url, requests) = server(vec![response(status, "", "")]);
        let asset = asset(&url, "abcdef");
        let Err(error) = download::fetch(&test_client(), &temp.0, "java", &asset) else {
            panic!("unexpected success for {status}");
        };
        assert_eq!(download::stale_asset(error.as_ref()), stale);
        requests.join().unwrap();
    }
}

#[test]
fn selects_official_windows_archives_from_each_release_index() {
    let sha256 = "a".repeat(64);
    let go = json!({"version":"go1.20","stable":true,"files":[
        {"filename":"go1.20.windows-amd64.msi","os":"windows","arch":"amd64","kind":"installer"},
        {"filename":"go1.20.windows-amd64.zip","os":"windows","arch":"amd64","kind":"archive","sha256":sha256,"size":123}
    ]});
    let go = sources::go_asset(&go).unwrap();
    assert_eq!(go.version, "1.20");
    assert_eq!(
        go.url.as_str(),
        "https://go.dev/dl/go1.20.windows-amd64.zip"
    );
    assert_eq!(go.checksum(), Some((ChecksumKind::Sha256, sha256.as_str())));

    let node = sources::node_asset(&json!({"version":"v22.14.0","files":["win-x64-zip"]})).unwrap();
    assert_eq!(
        node.url.as_str(),
        "https://nodejs.org/dist/v22.14.0/node-v22.14.0-win-x64.zip"
    );
    assert_eq!(
        sources::checksum_entry(
            &format!("{sha256}  node-v22.14.0-win-x64.zip\r\n"),
            "node-v22.14.0-win-x64.zip"
        )
        .as_deref(),
        Some(sha256.as_str())
    );

    let page = Url::parse("https://www.python.org/ftp/python/index-windows.json").unwrap();
    let mut release = json!({"company":"PythonCore","tag":"3.13-64","sort-version":"3.13.13",
        "url":"3.13.13/python-3.13.13-amd64.zip","hash":{"sha256":sha256}});
    let python = sources::python_asset(&release, &page).unwrap();
    assert_eq!(python.version, "3.13.13");
    assert_eq!(
        python.url.as_str(),
        "https://www.python.org/ftp/python/3.13.13/python-3.13.13-amd64.zip"
    );
    release["tag"] = json!("3.13t-64");
    assert!(sources::python_asset(&release, &page).is_none());
}

#[test]
fn two_component_release_resolves_from_a_legacy_cache_and_supports_exact_retry() {
    let temp = Temp::new();
    let client = test_client();
    let releases = Releases::new(&client, Some(&temp.0), Official::Go);
    let mut base = asset("https://go.dev/dl/go1.20.windows-amd64.zip", "original");
    base.release = "go1.20".into();
    base.version = "1.20.0".into();
    let (_, requested) = target("go@1.20").unwrap();
    assert_eq!(requested, "1.20");
    assert!(is_series(&requested));
    releases.save("go", &Catalog::new(vec![base.clone()]));

    let selected = releases
        .select(&requested, Lookup::CachedLatest)
        .unwrap()
        .unwrap();
    assert_eq!(selected.asset.version, "1.20");
    assert_eq!(selected.asset.url, base.url);
    assert_eq!(
        releases
            .archive_matches("1.20.0", base.checksum().unwrap().1)
            .unwrap(),
        Some(true)
    );

    let mut patch = asset("https://go.dev/dl/go1.20.9.windows-amd64.zip", "newer");
    patch.release = "go1.20.9".into();
    patch.version = "1.20.9".into();
    releases.save("go", &Catalog::new(vec![base, patch]));
    let latest = releases
        .select(&requested, Lookup::CachedLatest)
        .unwrap()
        .unwrap();
    assert_eq!(latest.asset.version, "1.20.9");
    let exact = releases.select(&requested, Lookup::Exact).unwrap().unwrap();
    assert_eq!(
        retry_command(Official::Go, &exact.asset.version, true),
        "cart install go@1.20 --exact --reinstall"
    );
}
