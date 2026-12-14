#![cfg(windows)]

#[allow(dead_code)]
mod support;

use serde_json::{Value, json};
use sha2::{Digest, Sha256};
use std::fs::{self, File};
use std::io::{BufRead, BufReader, Cursor, Write};
use std::net::TcpListener;
use std::os::windows::ffi::OsStrExt;
use std::path::Path;
use std::process::{Child, ChildStdin, Command, Stdio};
use std::sync::mpsc::{self, Receiver};
use std::time::{Duration, Instant};
use support::{CART, Fixture};
use zip::{ZipWriter, write::SimpleFileOptions};

struct Worker {
    child: Child,
    input: ChildStdin,
    events: Receiver<Value>,
}

impl Worker {
    fn start(fixture: &Fixture, requests: Value) -> Self {
        Self::start_command(&mut fixture.command(CART), requests)
    }

    fn start_command(command: &mut Command, requests: Value) -> Self {
        let mut child = command
            .arg("--gui-install-worker-v1")
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .spawn()
            .unwrap();
        let input = child.stdin.take().unwrap();
        let output = child.stdout.take().unwrap();
        let (send, events) = mpsc::channel();
        std::thread::spawn(move || {
            for line in BufReader::new(output).lines() {
                let line = line.unwrap();
                let event: Value = serde_json::from_str(&line)
                    .unwrap_or_else(|_| panic!("Invalid worker output: {line}"));
                if send.send(event).is_err() {
                    break;
                }
            }
        });
        let mut worker = Self {
            child,
            input,
            events,
        };
        worker.send(requests);
        worker
    }

    fn send(&mut self, message: Value) {
        writeln!(self.input, "{message}").unwrap();
        self.input.flush().unwrap();
    }

    fn read_until(&self, kind: &str) -> Vec<Value> {
        let deadline = Instant::now() + Duration::from_secs(15);
        let mut messages = Vec::new();
        loop {
            let event = self
                .events
                .recv_timeout(deadline.saturating_duration_since(Instant::now()))
                .unwrap_or_else(|error| panic!("{error}; received: {messages:?}"));
            let matched = event["event"] == kind;
            assert!(matched || event["event"] != "finished", "{event}");
            messages.push(event);
            if matched {
                return messages;
            }
        }
    }

    fn finish(mut self, status: &str) -> Vec<Value> {
        let messages = self.read_until("finished");
        assert_eq!(messages.last().unwrap()["status"], status, "{messages:?}");
        assert!(
            matches!(
                self.events.recv_timeout(Duration::from_secs(5)),
                Err(mpsc::RecvTimeoutError::Disconnected)
            ),
            "worker must close stdout after its sole terminal event"
        );
        let deadline = Instant::now() + Duration::from_secs(5);
        loop {
            if let Some(exit) = self.child.try_wait().unwrap() {
                assert!(exit.success());
                break;
            }
            assert!(Instant::now() < deadline, "worker did not exit");
            std::thread::sleep(Duration::from_millis(10));
        }
        messages
    }
}

impl Drop for Worker {
    fn drop(&mut self) {
        if self.child.try_wait().ok().flatten().is_none() {
            let _ = self.child.kill();
            let _ = self.child.wait();
        }
    }
}

fn zip_request(path: &Path, version: &str, replace: bool, sha256: Option<&str>) -> Value {
    json!({
        "source": "zip", "target": format!("node@{version}"),
        "path": path.as_os_str().encode_wide().collect::<Vec<_>>(),
        "replace": replace, "sha256": sha256,
    })
}

fn write_zip(path: &Path, entries: &[(&str, &[u8])]) -> String {
    let mut zip = ZipWriter::new(File::create(path).unwrap());
    for (name, bytes) in entries {
        zip.start_file(*name, SimpleFileOptions::default()).unwrap();
        zip.write_all(bytes).unwrap();
    }
    drop(zip.finish().unwrap());
    format!("{:x}", Sha256::digest(fs::read(path).unwrap()))
}

fn write_release_cache(path: &Path, asset: &Value) {
    let mut cached = ZipWriter::new(Cursor::new(Vec::new()));
    cached
        .start_file("releases.json", SimpleFileOptions::default())
        .unwrap();
    write!(cached, "{}", json!({"fetched": 0, "assets": [asset]})).unwrap();
    let payload = cached.finish().unwrap().into_inner();
    let mut cache = File::create(path).unwrap();
    cache.write_all(b"CARTIDX\x01").unwrap();
    cache
        .write_all(&(payload.len() as u32).to_le_bytes())
        .unwrap();
    cache.write_all(&Sha256::digest(&payload)).unwrap();
    cache.write_all(&payload).unwrap();
}

#[test]
fn imports_the_selected_zip_then_reports_the_next_item_failure() {
    let fixture = Fixture::new();
    let archive = fixture.project.join("本机版本 (x64).zip");
    let digest = write_zip(&archive, &[("runtime/node.exe", b"fixture")]);
    let bad = fixture.project.join("damaged.zip");
    fs::write(&bad, "invalid ZIP bytes").unwrap();
    let events = Worker::start(
        &fixture,
        json!([
            zip_request(&archive, "22.15.0", false, Some(&digest.to_uppercase())),
            zip_request(&bad, "22.16.0", false, None),
        ]),
    )
    .finish("failed");
    assert!(events.iter().any(|event| event["stage"] == "commit"));
    assert!(events.iter().any(|event| event["event"] == "item_finished"
        && event["outcome"] == "installed"
        && event["item"] == json!(["node", "22.15.0"])));
    let error = events.last().unwrap()["message"].as_str().unwrap();
    assert!(error.to_ascii_lowercase().contains("zip"), "{error}");
    let home = fixture.tools.join("node/22.15.0");
    assert_eq!(fs::read(home.join("node.exe")).unwrap(), b"fixture");
    assert_eq!(
        fs::read_to_string(home.join(".cart-archive-sha256"))
            .unwrap()
            .trim(),
        digest
    );
    assert!(archive.is_file());
    assert!(!fixture.tools.join("node/22.16.0").exists());
    assert!(!fixture.tools.join("node/.cart-stage-22.16.0").exists());
    let inventory = fixture.command(CART).arg("--inventory").output().unwrap();
    assert!(inventory.status.success());
    let inventory: Value = serde_json::from_slice(&inventory.stdout).unwrap();
    assert_eq!(
        Path::new(inventory["node"]["22.15.0"]["home"].as_str().unwrap()),
        home
    );

    let events = Worker::start(
        &fixture,
        json!([zip_request(
            &archive,
            "22.17.0",
            false,
            Some(&"0".repeat(64))
        )]),
    )
    .finish("failed");
    assert!(
        events.last().unwrap()["message"]
            .as_str()
            .unwrap()
            .contains("SHA-256")
    );
    assert!(!fixture.tools.join("node/22.17.0").exists());
}

#[test]
fn replacement_holds_the_cli_lock_and_cancel_preserves_the_old_install() {
    let fixture = Fixture::new();
    let archive = fixture.project.join("replacement.zip");
    write_zip(&archive, &[("node.exe", b"new")]);
    let home = fixture.tools.join("node/22.15.0");
    fs::create_dir_all(&home).unwrap();
    fs::write(home.join("node.exe"), b"old").unwrap();

    let request = json!([zip_request(&archive, "22.15.0", true, None)]);
    let mut worker = Worker::start(&fixture, request.clone());
    let prompt = worker.read_until("confirm_replace").pop().unwrap();
    assert_eq!(Path::new(prompt["path"].as_str().unwrap()), home);

    let blocked = fixture
        .command(CART)
        .args(["import", "node@22.15.0"])
        .arg(&archive)
        .output()
        .unwrap();
    assert!(!blocked.status.success());
    let error = String::from_utf8_lossy(&blocked.stderr);
    assert!(
        error.contains("Another Cart process") || error.contains("另一个 Cart 进程"),
        "{error}"
    );
    worker.send(json!({"command": "cancel"}));
    worker.finish("cancelled");
    assert_eq!(fs::read(home.join("node.exe")).unwrap(), b"old");
    assert!(!fixture.tools.join("node/.cart-backup-22.15.0").exists());

    let mut retry = Worker::start(&fixture, request);
    retry.read_until("confirm_replace");
    retry.send(json!({"command": "replace", "approved": true}));
    retry.finish("succeeded");
    assert_eq!(fs::read(home.join("node.exe")).unwrap(), b"new");
    let inventory = fixture.command(CART).arg("--inventory").output().unwrap();
    assert!(inventory.status.success());
    let inventory: Value = serde_json::from_slice(&inventory.stdout).unwrap();
    assert_eq!(
        Path::new(inventory["node"]["22.15.0"]["home"].as_str().unwrap()),
        home
    );
}

#[test]
fn gui_download_cancel_precedes_a_concurrent_proxy_error() {
    let fixture = Fixture::new();
    let version = "22.15.0";
    let asset = json!({
        "version": version, "build": 0, "release": "v22.15.0",
        "url": "https://nodejs.org/dist/v22.15.0/node-v22.15.0-win-x64.zip",
        "sha256": "0".repeat(64),
    });
    let releases = fixture.tools.join(".cart-downloads/releases");
    fs::create_dir_all(&releases).unwrap();
    write_release_cache(&releases.join("node.bin"), &asset);
    let home = fixture.tools.join("node").join(version);
    fs::create_dir_all(&home).unwrap();
    fs::write(home.join("node.exe"), b"old installation").unwrap();
    let request = json!([{"source": "official", "tool": "node", "asset": asset, "replace": true}]);

    for (status, cancel) in [
        ("403 Forbidden", true),
        ("502 Bad Gateway", true),
        ("403 Forbidden", false),
    ] {
        let proxy = TcpListener::bind("127.0.0.1:0").unwrap();
        proxy.set_nonblocking(true).unwrap();
        let mut command = fixture.command(CART);
        command
            .env(
                "HTTPS_PROXY",
                format!("http://{}", proxy.local_addr().unwrap()),
            )
            .env("NO_PROXY", "");
        let mut worker = Worker::start_command(&mut command, request.clone());
        worker.read_until("confirm_replace");
        worker.send(json!({"command": "replace", "approved": true}));
        assert_eq!(
            worker.read_until("stage").last().unwrap()["stage"],
            "download"
        );

        let deadline = Instant::now() + Duration::from_secs(5);
        let mut socket = loop {
            match proxy.accept() {
                Ok((socket, _)) => break socket,
                Err(error)
                    if error.kind() == std::io::ErrorKind::WouldBlock
                        && Instant::now() < deadline =>
                {
                    std::thread::sleep(Duration::from_millis(10));
                }
                Err(error) => panic!("missing proxy CONNECT: {error}"),
            }
        };
        socket.set_nonblocking(false).unwrap();
        socket
            .set_read_timeout(Some(Duration::from_secs(2)))
            .unwrap();
        let mut headers = BufReader::new(&socket);
        let mut line = String::new();
        headers.read_line(&mut line).unwrap();
        assert!(line.starts_with("CONNECT nodejs.org:443 "), "{line:?}");
        while line != "\r\n" {
            line.clear();
            assert_ne!(headers.read_line(&mut line).unwrap(), 0);
        }
        if cancel {
            worker.send(json!({"command": "cancel"}));
            // Let the worker's stdin reader process the cancel while HTTP is blocked.
            std::thread::sleep(Duration::from_millis(300));
        }
        write!(socket, "HTTP/1.1 {status}\r\nContent-Length: 0\r\n\r\n").unwrap();
        drop(socket);
        let events = worker.finish(if cancel { "cancelled" } else { "failed" });
        if !cancel {
            assert_eq!(events.last().unwrap()["message"], "HTTP 403");
        }
        assert!(
            events.iter().all(|event| event["event"] == "finished"),
            "{events:?}"
        );
        assert!(
            matches!(proxy.accept(), Err(error) if error.kind() == std::io::ErrorKind::WouldBlock)
        );
        assert_eq!(
            fs::read(home.join("node.exe")).unwrap(),
            b"old installation"
        );
        for kind in ["stage", "backup"] {
            assert!(
                !fixture
                    .tools
                    .join("node")
                    .join(format!(".cart-{kind}-{version}"))
                    .exists()
            );
        }
    }
}

#[test]
fn installs_the_exact_cached_official_package_with_a_verified_zip_and_version_probe() {
    let fixture = Fixture::new();
    let archive = fixture.project.join("official-package-fixture.zip");
    let probe = fs::read(support::probe()).unwrap();
    let digest = write_zip(
        &archive,
        &[
            ("runtime/node.exe", &probe),
            ("runtime/node.version", b"v22.15.0"),
        ],
    );
    let downloads = fixture.tools.join(".cart-downloads");
    let verified = downloads.join("verified");
    fs::create_dir_all(&verified).unwrap();
    fs::copy(
        &archive,
        verified.join(format!("node-22.15.0-{digest}.zip")),
    )
    .unwrap();

    let mut asset = json!({
        "version": "22.15.0", "build": 0, "release": "v22.15.0",
        "url": "https://nodejs.org/dist/v22.15.0/node-v22.15.0-win-x64.zip",
        "filename": "node-v22.15.0-win-x64.zip",
        "sha256": digest, "size": fs::metadata(&archive).unwrap().len(),
    });
    let releases = downloads.join("releases");
    fs::create_dir_all(&releases).unwrap();
    // The Node index lacks a digest. The worker can resolve it from the CLI's
    // per-version checksum cache and verify the exact ZIP entirely offline.
    write_release_cache(&releases.join("node-22.15.0.bin"), &asset);
    asset["sha256"] = Value::Null;
    write_release_cache(&releases.join("node.bin"), &asset);
    let catalog = cart::gui_service::cached_official_releases(&fixture.tools, "node");
    let mut selected = catalog.packages[0].clone();
    assert_eq!(selected.filename(), "node-v22.15.0-win-x64.zip");
    assert_eq!(selected.sha256(), None);
    selected.load_cached_checksum(&fixture.tools);
    assert_eq!(selected.sha256(), Some(digest.as_str()));
    let mut different_package = asset.clone();
    different_package["filename"] = json!("different-build.zip");
    Worker::start(
        &fixture,
        json!([{"source": "official", "tool": "node", "asset": different_package, "replace": false}]),
    ).finish("failed");
    let mut confirmed = asset.clone();
    confirmed["sha256"] = json!(selected.sha256());
    let checksum_cache = releases.join("node-22.15.0.bin");
    let request =
        json!([{"source": "official", "tool": "node", "asset": confirmed, "replace": false}]);
    let mut changed = confirmed.clone();
    changed["url"] = json!("https://other.invalid/node-v22.15.0-win-x64.zip");
    write_release_cache(&checksum_cache, &changed);
    let mut other_package = catalog.packages[0].clone();
    other_package.load_cached_checksum(&fixture.tools);
    assert_eq!(other_package.sha256(), None);
    Worker::start(&fixture, request.clone()).finish("failed");
    changed = confirmed.clone();
    changed["sha256"] = json!("invalid SHA-256");
    write_release_cache(&checksum_cache, &changed);
    other_package.load_cached_checksum(&fixture.tools);
    assert_eq!(other_package.sha256(), None);
    changed["sha256"] = json!("0".repeat(64));
    write_release_cache(&checksum_cache, &changed);
    Worker::start(&fixture, request.clone()).finish("failed");
    write_release_cache(&checksum_cache, &confirmed);
    let events = Worker::start(&fixture, request).finish("succeeded");
    assert!(events.iter().any(|event| event["stage"] == "verify"));
    assert!(events.iter().any(|event| event["stage"] == "probe"));
    assert_eq!(
        fs::read(fixture.tools.join("node/22.15.0/node.exe")).unwrap(),
        probe
    );
    assert_eq!(fs::read_dir(verified).unwrap().count(), 0);
}

#[test]
fn rejects_a_malformed_worker_request_with_a_structured_error() {
    let fixture = Fixture::new();
    let events = Worker::start(&fixture, json!({"source": "unknown"})).finish("failed");
    assert!(!events[0]["message"].as_str().unwrap().is_empty());
}

#[test]
fn gui_launcher_requires_a_sibling_and_waits_for_the_worker_result() {
    use cart::gui_service::install::{Completion, Event, InstallRequest, InstallTask};
    use std::path::PathBuf;

    const EXPECTATION: &str = "CART_GUI_INSTALL_TEST_EXPECTATION";
    if let Ok(expected) = std::env::var(EXPECTATION) {
        let root = PathBuf::from(std::env::var_os("CART_INSTALL_ROOT").unwrap());
        let archive = std::env::current_dir().unwrap().join("gui fixture.zip");
        let request = InstallRequest::zip("node", "22.15.0", &archive, None, false).unwrap();
        let worker = InstallTask::start(root, vec![request]).unwrap();
        let deadline = Instant::now() + Duration::from_secs(15);
        loop {
            match worker.try_event() {
                Ok(Event::Finished { completion }) => {
                    match completion {
                        Completion::Failed { message } => {
                            assert_ne!(expected, "installed", "{message}");
                            assert!(message.contains(&expected), "{message}");
                        }
                        Completion::Succeeded => assert_eq!(expected, "installed"),
                        other => panic!("Unexpected worker outcome: {other:?}"),
                    }
                    break;
                }
                Ok(_) => {}
                Err(mpsc::TryRecvError::Empty) if Instant::now() < deadline => {
                    std::thread::sleep(Duration::from_millis(10));
                }
                other => panic!("The worker did not finish: {other:?}"),
            }
        }
        return;
    }

    let fixture = Fixture::new();
    let driver = fixture.project.join("driver.exe");
    let sibling = fixture.project.join("cart.exe");
    let test_binary = std::env::current_exe().unwrap();
    fs::copy(&test_binary, &driver).unwrap();
    fs::copy(CART, fixture.shims.join("cart.exe")).unwrap();
    write_zip(
        &fixture.project.join("gui fixture.zip"),
        &[("node.exe", b"gui fixture")],
    );
    let launch = |expected| {
        let result = fixture
            .command(&driver)
            .args([
                "--exact",
                "gui_launcher_requires_a_sibling_and_waits_for_the_worker_result",
            ])
            .env(EXPECTATION, expected)
            .output()
            .unwrap();
        assert!(
            result.status.success(),
            "{}",
            String::from_utf8_lossy(&result.stdout)
        );
    };
    launch("找不到同目录");
    fs::copy(test_binary, &sibling).unwrap();
    launch("异常退出");
    fs::copy(CART, &sibling).unwrap();
    launch("installed");
    assert_eq!(
        fs::read(fixture.tools.join("node/22.15.0/node.exe")).unwrap(),
        b"gui fixture"
    );
}
