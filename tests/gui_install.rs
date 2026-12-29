#![cfg(windows)]

#[allow(dead_code)]
mod support;

use serde_json::{Value, json};
use sha2::{Digest, Sha256, Sha512};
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

#[test]
fn custom_directory_import_checks_rules_overlap_and_replacement() {
    let f = Fixture::new();
    fs::write(
        f.tools.join("tools.toml"),
        "[tools.maven]\nexe='bin/mvn.cmd'\n",
    )
    .unwrap();
    let src = f.project.join("中文 & Maven 3.9");
    fs::create_dir_all(src.join("bin")).unwrap();
    let request = |p: &Path| json!([{"source":"directory","path":p.as_os_str().encode_wide().collect::<Vec<_>>(),"tool":"maven","version":"3.9","exe":"bin/mvn.cmd","replace":true}]);
    let entry = src.join("bin/mvn.cmd");
    Worker::start(&f, request(&src)).finish("failed");
    fs::write(&entry, "old").unwrap();
    Worker::start(&f, request(&src)).finish("succeeded");
    let dst = f.tools.join("maven/3.9");
    Worker::start(&f, request(&dst)).finish("failed");
    fs::write(&entry, "new").unwrap();
    // The rule can be changed while the replacement prompt is open.
    let mut pending = Worker::start(&f, request(&src));
    pending.read_until("confirm_replace");
    fs::write(
        f.tools.join("tools.toml"),
        "[tools.maven]\nexe='different.cmd'\n",
    )
    .unwrap();
    pending.send(json!({"command":"replace","approved":true}));
    pending.finish("failed");
    fs::write(
        f.tools.join("tools.toml"),
        "[tools.maven]\nexe='bin/mvn.cmd'\n",
    )
    .unwrap();
    assert_eq!(fs::read_to_string(dst.join("bin/mvn.cmd")).unwrap(), "old");

    use std::os::windows::fs::OpenOptionsExt;
    let held = fs::OpenOptions::new()
        .read(true)
        .share_mode(0)
        .custom_flags(0x02000000)
        .open(&dst)
        .unwrap();
    let mut blocked = Worker::start(&f, request(&src));
    blocked.read_until("confirm_replace");
    blocked.send(json!({"command":"replace","approved":true}));
    blocked.finish("failed");
    drop(held);
    assert_eq!(fs::read_to_string(dst.join("bin/mvn.cmd")).unwrap(), "old");

    for approved in [false, true] {
        let mut worker = Worker::start(&f, request(&src));
        worker.read_until("confirm_replace");
        worker.send(json!({"command":"replace","approved":approved}));
        worker.finish(if approved { "succeeded" } else { "cancelled" });
        assert_eq!(
            fs::read_to_string(dst.join("bin/mvn.cmd")).unwrap(),
            if approved { "new" } else { "old" }
        );
    }
    let link = src.join("outside");
    std::os::windows::fs::symlink_dir(&f.tools, &link).unwrap();
    Worker::start(&f, request(&src)).finish("failed");
    fs::remove_dir(link).unwrap();

    let payload = src.join("payload");
    File::create(&payload)
        .unwrap()
        .set_len(8 * 1024 * 1024)
        .unwrap();
    let mut copy = Worker::start(&f, request(&src));
    copy.read_until("progress");
    copy.send(json!({"command":"cancel"}));
    copy.finish("cancelled");
    assert_eq!(fs::metadata(payload).unwrap().len(), 8 * 1024 * 1024);
    assert_eq!(fs::read_to_string(entry).unwrap(), "new");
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

#[test]
fn builtin_import_replaces_legacy_maven_only_after_confirmation_and_install() {
    let fixture = Fixture::new();
    let cart = fixture.shims.join("cart.exe");
    fs::copy(CART, &cart).unwrap();
    let rules = fixture.tools.join("tools.toml");
    let original = "[tools.Maven]\nexe = 'legacy/mvn.cmd'\n[tools.helper]\nexe = 'helper.exe'\n";
    fs::write(&rules, original).unwrap();
    let home = fixture.tools.join("maven/3.9.9");
    fs::create_dir_all(home.join("legacy")).unwrap();
    fs::write(home.join("legacy/mvn.cmd"), "previous version").unwrap();
    let newer = fixture.tools.join("maven/3.9.10/legacy");
    fs::create_dir_all(&newer).unwrap();
    fs::write(newer.join("mvn.cmd"), "previous version").unwrap();
    let project = fixture.project.join("cart.toml");
    let requirements = "[tools]\nmaven = { version = '3.9.9' }\n";
    fs::write(&project, requirements).unwrap();
    let archive = fixture.project.join("maven.zip");
    write_zip(&archive, &[
        ("apache-maven/bin/mvn.cmd", b"official layout"),
        ("apache-maven/lib/maven-core-3.9.9.jar", b"runtime JAR"),
    ]);
    let digest = format!("{:x}", Sha512::digest(fs::read(&archive).unwrap()));
    let start = |digest: &str| {
        let mut request = zip_request(&archive, "3.9.9", false, None);
        request["target"] = "maven@3.9.9".into();
        request["sha512"] = digest.into();
        Worker::start_command(&mut fixture.command(&cart), json!([request]))
    };
    let mut cancelled = start(&digest);
    let prompt = cancelled.read_until("confirm_builtin_migration");
    assert!(prompt.last().unwrap()["message"].as_str().unwrap().contains("maven@3.9.9"));
    assert_eq!(fs::read_to_string(&rules).unwrap(), original);
    cancelled.send(json!({"command": "replace", "approved": false}));
    cancelled.finish("cancelled");

    let backup = fixture.tools.join("maven/.cart-before-builtin-3.9.9");
    fs::rename(&home, &backup).unwrap();
    fs::create_dir_all(home.join("bin")).unwrap();
    fs::write(home.join("bin/mvn.cmd"), "partially committed replacement").unwrap();
    let mut invalid = start(&"0".repeat(128));
    invalid.read_until("confirm_builtin_migration");
    invalid.send(json!({"command": "replace", "approved": true}));
    invalid.finish("failed");
    assert_eq!(fs::read_to_string(&rules).unwrap(), original);
    assert!(home.join("legacy/mvn.cmd").is_file());
    assert!(!backup.exists());

    let mut accepted = start(&digest);
    accepted.read_until("confirm_builtin_migration");
    accepted.send(json!({"command": "replace", "approved": true}));
    accepted.finish("succeeded");
    let updated = fs::read_to_string(rules).unwrap();
    assert!(!updated.contains("[tools.Maven]"));
    assert!(updated.contains("[tools.helper]"));
    assert!(home.join("bin/mvn.cmd").is_file());
    assert!(!home.join("legacy/mvn.cmd").exists());
    assert_eq!(fs::read_to_string(project).unwrap(), requirements);

    let selected = fixture
        .command(&cart)
        .args(["use", "maven@3.9"])
        .output()
        .unwrap();
    assert!(selected.status.success(), "{selected:?}");
    assert_eq!(
        String::from_utf8_lossy(&selected.stdout).trim(),
        "Using maven@3.9.9"
    );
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
fn project_install_repairs_a_broken_builtin_after_confirmation() {
    let fixture = Fixture::new();
    let project = fixture.project.join("cart.toml");
    fs::write(&project, "[tools.maven]\nversion = '3.9.9'\n").unwrap();
    let rules = fixture.tools.join("tools.toml");
    let home = fixture.tools.join("maven/3.9.9");
    let old_entry = home.join("legacy/mvn.cmd");
    fs::create_dir_all(old_entry.parent().unwrap()).unwrap();
    fs::write(&old_entry, "legacy files").unwrap();
    fs::write(&rules, "[tools.maven]\nexe = 'other/mvn.cmd'\n").unwrap();

    let archive = fixture.project.join("maven.zip");
    write_zip(
        &archive,
        &[
            ("bin/mvn.cmd", b"new entry"),
            ("lib/maven-core-3.9.9.jar", b"runtime JAR"),
        ],
    );
    let digest = format!("{:x}", Sha512::digest(fs::read(&archive).unwrap()));
    let cache = fixture.tools.join(".cart-downloads");
    let releases = cache.join("releases");
    let verified = cache.join("verified");
    fs::create_dir_all(&releases).unwrap();
    fs::create_dir_all(&verified).unwrap();
    fs::copy(
        &archive,
        verified.join(format!("maven-3.9.9-{digest}.zip")),
    )
    .unwrap();
    let asset = json!({
        "version": "3.9.9", "build": 0, "release": "3.9.9",
        "url": "https://repo.maven.apache.org/maven2/org/apache/maven/apache-maven/3.9.9/apache-maven-3.9.9-bin.zip",
        "filename": "apache-maven-3.9.9-bin.zip", "sha512": digest,
    });
    write_release_cache(&releases.join("maven.bin"), &asset);

    let plan = || {
        cart::gui_service::project::install_plan(&fixture.project, &fixture.tools, None).unwrap()
    };
    let cli = || fixture.command(CART).arg("install").output().unwrap();
    assert!(plan().into_requests().is_empty());
    support::assert_error(cli(), &["Import this custom tool version manually"]);

    fs::write(&rules, "[cart-builtin]\nmaven = true\n").unwrap();
    let package = plan().entries.pop().unwrap().package.unwrap();
    assert_eq!(package.version(), "3.9.9");
    let output = cli();
    assert_eq!(output.status.code(), Some(1), "{output:?}");
    assert!(
        String::from_utf8_lossy(&output.stderr).contains("Reinstall requires an interactive terminal")
    );
    assert!(old_entry.is_file());

    let request = json!([{
        "source": "project",
        "file": project.as_os_str().encode_wide().collect::<Vec<_>>(),
        "requirements": {"maven": "3.9.9"},
        "only": null,
        "entries": [{"tool": "maven", "asset": asset}],
    }]);
    let mut worker = Worker::start(&fixture, request.clone());
    worker.read_until("confirm_replace");
    worker.send(json!({"command": "replace", "approved": false}));
    worker.finish("cancelled");
    assert!(old_entry.is_file());
    assert!(!home.join("bin/mvn.cmd").exists());

    let mut worker = Worker::start(&fixture, request);
    worker.read_until("confirm_replace");
    worker.send(json!({"command": "replace", "approved": true}));
    worker.finish("succeeded");
    assert_eq!(fs::read(home.join("bin/mvn.cmd")).unwrap(), b"new entry");
    assert!(cli().status.success());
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
fn worker_and_cli_follow_the_language_changed_on_reinstall() {
    let fixture = Fixture::new();
    let exe = fixture.shims.join("cart.exe");
    let setup = fixture.shims.join("setup");
    fs::create_dir(&setup).unwrap();
    fs::copy(CART, &exe).unwrap();
    for (locale, heading, error) in [
        ("zh-CN", "用法", "安装任务没有指定版本。"),
        ("en", "Usage", "No versions specified for installation."),
    ] {
        fs::write(setup.join("cart-language"), locale).unwrap();
        let help = fixture.command(&exe).arg("--help").output().unwrap();
        assert!(help.status.success());
        assert_eq!(
            String::from_utf8_lossy(&help.stdout).lines().next(),
            Some(heading)
        );
        let events = Worker::start_command(&mut fixture.command(&exe), json!([])).finish("failed");
        assert_eq!(events[0]["message"], error);
    }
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
    launch("Installation worker not found");
    fs::copy(test_binary, &sibling).unwrap();
    launch("exited unexpectedly");
    fs::copy(CART, &sibling).unwrap();
    launch("installed");
    assert_eq!(
        fs::read(fixture.tools.join("node/22.15.0/node.exe")).unwrap(),
        b"gui fixture"
    );
}

#[test]
fn project_worker_checks_the_confirmed_manifest_and_keeps_partial_results() {
    use cart::gui_service::install::{Completion, Event, InstallTask, Outcome};
    use cart::gui_service::project;
    use std::path::PathBuf;

    const DRIVER: &str = "CART_GUI_PROJECT_TEST_DRIVER";
    const CONFIG: &str = "[tools]\njava = { version = '21.0.1' }\nnode = { version = '22.15.0' }\npython = { version = '3.13.0' }\nztool = { version = '2' }\n";
    if std::env::var_os(DRIVER).is_some() {
        let root = PathBuf::from(std::env::var_os("CART_INSTALL_ROOT").unwrap());
        let directory = std::env::current_dir().unwrap().join("nested 项目");
        let config = directory.join("cart.toml");
        assert!(project::install_plan(&directory, &root, Some(("go", Some("1.25.0")))).is_err());
        assert!(project::install_plan(&directory, &root, Some(("node", Some("22")))).is_err());
        let added = format!("{CONFIG}go = {{ version = '1.25.0' }}\n");
        let comment_only = format!("# harmless edit\n{CONFIG}");
        for (edited, error) in [
            (Some(CONFIG.replace("3.13.0", "3.13.1")), Some("要求已变化")),
            (Some(CONFIG.replace("21.0.1", "21.0.2")), Some("要求已变化")),
            (Some(added), Some("要求已变化")),
            (Some("[invalid".to_owned()), Some("TOML")),
            (None, Some("不是普通文件")),
            (Some(comment_only), None),
        ] {
            let plan = project::install_plan(&directory, &root, None).unwrap();
            assert_eq!(plan.file, config);
            assert_eq!(
                plan.entries
                    .iter()
                    .map(|entry| (entry.tool.as_str(), entry.version.as_deref()))
                    .collect::<Vec<_>>(),
                [
                    ("node", Some("22.15.0")),
                    ("python", Some("3.13.0")),
                    ("ztool", Some("2"))
                ],
            );
            assert_eq!(
                plan.entries[0].package.as_ref().unwrap().version(),
                "22.15.0"
            );
            assert!(plan.entries[1].issue.is_some());
            assert!(plan.entries[2].issue.is_some());
            if let Some(edited) = edited {
                fs::write(&config, edited).unwrap();
            } else {
                fs::remove_file(&config).unwrap();
                fs::create_dir(&config).unwrap();
            }
            let worker = InstallTask::start(root.clone(), plan.into_requests()).unwrap();
            let deadline = Instant::now() + Duration::from_secs(15);
            let mut started = Vec::new();
            let mut installed = Vec::new();
            let message = loop {
                match worker.try_event() {
                    Ok(Event::ItemStarted { item, .. }) => started.push(item.tool),
                    Ok(Event::ItemFinished {
                        item,
                        outcome: Outcome::Installed,
                    }) => installed.push(item.tool),
                    Ok(Event::Finished {
                        completion: Completion::Failed { message },
                    }) => break message,
                    Ok(Event::Finished { completion }) => {
                        panic!("Unexpected outcome: {completion:?}")
                    }
                    Ok(_) => {}
                    Err(mpsc::TryRecvError::Empty) if Instant::now() < deadline => {
                        std::thread::sleep(Duration::from_millis(5));
                    }
                    other => panic!("The project worker did not finish: {other:?}"),
                }
            };
            let home = root.join("node/22.15.0/node.exe");
            if let Some(error) = error {
                assert!(started.is_empty(), "{started:?}");
                assert!(installed.is_empty());
                assert!(message.contains(error), "{message}");
                assert!(message.contains("重新确认"), "{message}");
                assert!(!home.exists());
                if config.is_dir() {
                    fs::remove_dir(&config).unwrap();
                }
                fs::write(&config, CONFIG).unwrap();
            } else {
                assert_eq!(started, ["node", "python"]);
                assert_eq!(installed, ["node"]);
                assert!(message.contains("python@3.13.0"), "{message}");
                assert!(message.contains("刷新"), "{message}");
                assert!(home.is_file());
                let remaining = project::install_plan(&directory, &root, None).unwrap();
                assert_eq!(
                    remaining
                        .entries
                        .iter()
                        .map(|entry| entry.tool.as_str())
                        .collect::<Vec<_>>(),
                    ["python", "ztool"]
                );
            }
        }
        return;
    }

    let fixture = Fixture::new();
    let nested = fixture.project.join("nested 项目");
    fs::create_dir_all(&nested).unwrap();
    fs::write(
        fixture.project.join("cart.toml"),
        "[tools]\ngo = { version = '1.25.0' }\n",
    )
    .unwrap();
    fs::write(nested.join("cart.toml"), CONFIG).unwrap();
    fixture.install("21.0.1");
    let archive = fixture.project.join("offline-node.zip");
    let probe = fs::read(support::probe()).unwrap();
    let digest = write_zip(
        &archive,
        &[("node.exe", &probe), ("node.version", b"v22.15.0")],
    );
    let downloads = fixture.tools.join(".cart-downloads");
    let releases = downloads.join("releases");
    let verified = downloads.join("verified");
    fs::create_dir_all(&releases).unwrap();
    fs::create_dir_all(&verified).unwrap();
    fs::copy(
        &archive,
        verified.join(format!("node-22.15.0-{digest}.zip")),
    )
    .unwrap();
    write_release_cache(
        &releases.join("node.bin"),
        &json!({
            "version": "22.15.0", "build": 0, "release": "v22.15.0",
            "url": "https://nodejs.org/dist/v22.15.0/node-v22.15.0-win-x64.zip",
            "filename": "node-v22.15.0-win-x64.zip", "sha256": digest, "size": fs::metadata(&archive).unwrap().len(),
        }),
    );
    let driver = fixture.project.join("project-test-driver.exe");
    fs::create_dir(fixture.project.join("setup")).unwrap();
    fs::write(fixture.project.join("setup/cart-language"), "zh-CN").unwrap();
    fs::copy(std::env::current_exe().unwrap(), &driver).unwrap();
    fs::copy(CART, fixture.project.join("cart.exe")).unwrap();
    let output = fixture
        .command(&driver)
        .args([
            "--exact",
            "project_worker_checks_the_confirmed_manifest_and_keeps_partial_results",
        ])
        .env(DRIVER, "1")
        .env("HTTPS_PROXY", "http://127.0.0.1:1")
        .env("NO_PROXY", "")
        .output()
        .unwrap();
    assert!(
        output.status.success(),
        "{}",
        String::from_utf8_lossy(&output.stdout)
    );
}

#[test]
fn project_worker_preserves_published_items_on_download_failure_or_cancel() {
    let probe = fs::read(support::probe()).unwrap();
    for expected in ["succeeded", "failed", "cancelled"] {
        let fixture = Fixture::new();
        let config = fixture.project.join("cart.toml");
        fs::write(
            &config,
            "[tools]\nnode = { version = '22.15.0' }\npython = { version = '3.13.0' }\n",
        )
        .unwrap();
        let releases = fixture.tools.join(".cart-downloads/releases");
        let verified = fixture.tools.join(".cart-downloads/verified");
        fs::create_dir_all(&releases).unwrap();
        fs::create_dir_all(&verified).unwrap();
        let make_entry = |tool: &str, version: &str, reported: &str, url: &str, cached: bool| {
            let archive = fixture.project.join(format!("{tool}.zip"));
            let digest = write_zip(
                &archive,
                &[
                    (&format!("{tool}.exe"), &probe),
                    (&format!("{tool}.version"), reported.as_bytes()),
                ],
            );
            let asset = json!({
                "version": version, "build": 0, "release": version, "url": url,
                "sha256": digest, "size": fs::metadata(&archive).unwrap().len(),
            });
            write_release_cache(&releases.join(format!("{tool}.bin")), &asset);
            if cached {
                fs::rename(
                    archive,
                    verified.join(format!("{tool}-{version}-{digest}.zip")),
                )
                .unwrap();
            }
            json!({"tool": tool, "asset": asset})
        };
        let node = make_entry(
            "node",
            "22.15.0",
            "v22.15.0",
            "https://nodejs.org/dist/v22.15.0/node-v22.15.0-win-x64.zip",
            true,
        );
        let python = make_entry(
            "python",
            "3.13.0",
            "Python 3.13.0",
            "https://www.python.org/ftp/python/3.13.0/python-3.13.0-embed-amd64.zip",
            expected == "succeeded",
        );
        let proxy = TcpListener::bind("127.0.0.1:0").unwrap();
        proxy.set_nonblocking(true).unwrap();
        let address = format!("http://{}", proxy.local_addr().unwrap());
        let mut command = fixture.command(CART);
        command.env("HTTPS_PROXY", &address).env("NO_PROXY", "");
        let mut worker = Worker::start_command(
            &mut command,
            json!([{
                "source": "project",
                "file": config.as_os_str().encode_wide().collect::<Vec<_>>(),
                "requirements": {"node": "22.15.0", "python": "3.13.0"},
                "only": null, "entries": [node, python],
            }]),
        );
        let first = worker.read_until("item_finished");
        assert_eq!(
            first.last().unwrap()["item"],
            json!(["node", "22.15.0"]),
            "{first:?}"
        );
        assert_eq!(first.last().unwrap()["outcome"], "installed", "{first:?}");
        let node = fixture.tools.join("node/22.15.0/node.exe");
        assert!(node.is_file());

        if expected != "succeeded" {
            let deadline = Instant::now() + Duration::from_secs(5);
            let socket = loop {
                match proxy.accept() {
                    Ok((socket, _)) => break socket,
                    Err(error)
                        if error.kind() == std::io::ErrorKind::WouldBlock
                            && Instant::now() < deadline =>
                    {
                        std::thread::sleep(Duration::from_millis(10));
                    }
                    Err(error) => panic!("missing Python proxy CONNECT: {error}"),
                }
            };
            socket.set_nonblocking(false).unwrap();
            socket
                .set_read_timeout(Some(Duration::from_secs(2)))
                .unwrap();
            let mut headers = BufReader::new(socket);
            let mut line = String::new();
            headers.read_line(&mut line).unwrap();
            assert!(line.starts_with("CONNECT www.python.org:443 "), "{line:?}");
            while line != "\r\n" {
                line.clear();
                assert_ne!(headers.read_line(&mut line).unwrap(), 0);
            }
            if expected == "cancelled" {
                worker.send(json!({"command": "cancel"}));
                // Let the stdin reader receive cancellation while the download is blocked.
                std::thread::sleep(Duration::from_millis(300));
            }
            write!(
                headers.get_mut(),
                "HTTP/1.1 403 Forbidden\r\nContent-Length: 0\r\n\r\n"
            )
            .unwrap();
        }
        let events = worker.finish(expected);
        let python = fixture.tools.join("python/3.13.0/python.exe");
        match expected {
            "succeeded" => assert!(python.is_file(), "{events:?}"),
            "failed" => {
                assert!(
                    events.last().unwrap()["message"]
                        .as_str()
                        .unwrap()
                        .contains("HTTP 403")
                );
                assert!(!python.exists());
            }
            _ => assert!(!python.exists()),
        }
        assert!(
            matches!(proxy.accept(), Err(error) if error.kind() == std::io::ErrorKind::WouldBlock)
        );
        let output = fixture.command(node).arg("--version").output().unwrap();
        assert!(output.status.success());
        assert_eq!(String::from_utf8(output.stdout).unwrap().trim(), "v22.15.0");
    }
}
