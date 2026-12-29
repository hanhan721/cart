#![cfg(windows)]

#[allow(dead_code)]
mod support;

use std::fs;
use std::thread;
use std::time::{Duration, Instant};
use support::{CART, Fixture, assert_error, configure, install_probe};

#[test]
fn terminal_cli_launches_wt_with_the_effective_project_environment() {
    let fixture = Fixture::new();
    let wt = fixture.shims.join("wt.exe");
    let pwsh = fixture.shims.join("PowerShell; tools").join("pwsh.exe");
    install_probe(&wt);
    install_probe(&pwsh);

    let parent = fixture.project.join("parent");
    let project = parent.join("项目; new-tab & %TEMP% [test]");
    fs::create_dir_all(&project).unwrap();
    let home = fixture.install("21.0.2");
    configure(&parent, "21.0.2");
    let capture = fixture.project.join("capture.txt");
    let inherited_path = std::env::join_paths([pwsh.parent().unwrap(), &fixture.shims]).unwrap();
    let output = fixture
        .command(CART)
        .current_dir(&project)
        .env("PATH", &inherited_path)
        .env("CART_TEST_TERMINAL_CAPTURE", &capture)
        .args(["open", "terminal"])
        .output()
        .unwrap();
    assert!(output.status.success(), "{output:?}");

    let deadline = Instant::now() + Duration::from_secs(3);
    let received = loop {
        match fs::read_to_string(&capture) {
            Ok(received) => break received,
            Err(error)
                if error.kind() == std::io::ErrorKind::NotFound && Instant::now() < deadline =>
            {
                thread::sleep(Duration::from_millis(20));
            }
            Err(error) => panic!("could not read the terminal launch: {error}"),
        }
    };
    let expected = [
        project.display().to_string(),
        home.display().to_string(),
        home.display().to_string(),
        format!(
            "{};{}",
            home.join("bin").display(),
            inherited_path.to_string_lossy()
        ),
        "-w\n0\nnew-tab\n-d\n.\n--inheritEnvironment".into(),
        pwsh.display().to_string().replace(';', "\\;"),
        "-NoLogo\n-NoProfile".into(),
    ];
    assert_eq!(received, expected.join("\n"));
}

#[test]
fn terminal_cli_reports_missing_inherited_tools_before_launching() {
    let fixture = Fixture::new();
    configure(&fixture.project, "21.0.2");
    let child = fixture.project.join("child");
    fs::create_dir(&child).unwrap();

    assert_error(
        fixture
            .command(CART)
            .current_dir(child)
            .args(["open", "terminal"])
            .output()
            .unwrap(),
        &["cart.toml", "java@21.0.2", "cart list"],
    );
}

#[test]
fn terminal_cli_reports_when_neither_terminal_is_available() {
    let fixture = Fixture::new();

    assert_error(
        fixture
            .command(CART)
            .env_remove("LOCALAPPDATA")
            .env_remove("ProgramW6432")
            .env_remove("ProgramFiles")
            .args(["open", "terminal"])
            .output()
            .unwrap(),
        &["Windows Terminal", "PowerShell 7.2"],
    );
}
