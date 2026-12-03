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

fn server(responses: Vec<String>) -> (String, JoinHandle<Vec<String>>) {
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

fn response(status: &str, headers: &str, body: &str) -> String {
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
        sha256: format!("{:x}", Sha256::digest(payload.as_bytes())),
        size: payload.len() as u64,
    }
}

fn part(cache: &Path, asset: &Asset) -> PathBuf {
    cache.join(format!("java-{}-{}.part", asset.version, asset.sha256))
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
    let file = download::fetch(&test_client(), &temp.0, &asset).unwrap();
    assert_eq!(fs::read_to_string(file).unwrap(), "abcdef");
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
        let file = download::fetch(&test_client(), &temp.0, &asset).unwrap();
        assert_eq!(fs::read_to_string(file).unwrap(), "abcdef");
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
    assert!(download::fetch(&test_client(), &temp.0, &asset).is_err());
    requests.join().unwrap();
    assert_eq!(fs::read_dir(&temp.0).unwrap().count(), 0);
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
    let requested = request("java@8u382").unwrap();
    let selected = select(assets.clone(), &requested, &[8, 0, 382]).unwrap();
    assert_eq!(selected.version, "8.0.382");
    assert_eq!(selected.build, 6);
    assert_eq!(select(assets, "8", &[8]).unwrap().version, "8.0.392");
    let requests = requests.join().unwrap();
    assert!(requests[0].contains("page=0&"));
    assert!(requests[1].contains("page=1&"));
    assert!(requests[0].contains("architecture=x64"));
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
    let lock = lock_installation(&temp.0, "21.0.2").unwrap();
    assert!(lock_installation(&temp.0, "21.0.2").is_err());
    assert!(lock_installation(&temp.0, "21.0.3").is_ok());
    drop(lock);
    assert!(lock_installation(&temp.0, "21.0.2").is_ok());
}
