#![cfg(windows)]

mod support;

use std::fs;
use std::io::Write;
use std::process::Stdio;
use support::{Fixture, assert_error, assert_probe, configure};

#[test]
fn java_shim_inherits_the_project_configuration_and_forwards_the_invocation() {
    let fixture = Fixture::new();
    let shim = fixture.shim();
    let jdk = fixture.install("21.0.2");
    configure(&fixture.project, "21.0.2");
    let cwd = fixture.project.join("nested");
    fs::create_dir(&cwd).unwrap();
    let args = [
        "exec",
        "",
        "two words",
        "embedded\"quote",
        "参数",
        r"C:\with spaces\",
    ];
    let mut child = fixture
        .command(&shim)
        .current_dir(&cwd)
        .args(args)
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .unwrap();
    child
        .stdin
        .take()
        .unwrap()
        .write_all(b"original input")
        .unwrap();
    let stdout = assert_probe(child.wait_with_output().unwrap(), &cwd, &jdk);
    let forwarded: Vec<_> = stdout
        .lines()
        .filter_map(|line| line.strip_prefix("arg="))
        .collect();
    assert_eq!(forwarded, args);
    assert!(stdout.lines().any(|line| line == "stdin=original input"));
}

#[test]
fn java_shim_guides_an_unconfigured_directory_and_reports_configuration_errors() {
    let fixture = Fixture::new();
    let shim = fixture.shim();
    let output = fixture
        .command(&shim)
        .env_remove("CART_INSTALL_ROOT")
        .arg("--version")
        .output()
        .unwrap();
    assert_error(
        output,
        &[
            "No Java version is configured",
            "cart list",
            "cart use java@25",
            "cart exec java@25 -- java --version",
        ],
    );

    configure(&fixture.project, "25.0.2");
    let output = fixture.command(&shim).output().unwrap();
    assert_error(output, &["25.0.2", "cart.toml", "is not installed"]);

    fs::write(fixture.project.join("cart.toml"), "[invalid").unwrap();
    let output = fixture.command(&shim).output().unwrap();
    assert_error(output, &["cart.toml", "TOML parse error"]);
}
