#![cfg(windows)]

mod support;

use std::fs;
use support::{CART, Fixture, assert_error, assert_probe, configure, probe};

#[test]
fn java_exec_inherits_the_nearest_java_configuration_and_can_override_it() {
    let fixture = Fixture::new();
    let jdk21 = fixture.install("21.0.1");
    fixture.install("25.0.1");
    let jdk25 = fixture.install("25.0.2");
    fixture.shim();
    configure(&fixture.project, "21.0.1");
    let cwd = fixture.project.join("nested");
    fs::create_dir(&cwd).unwrap();
    fs::write(cwd.join("cart.toml"), "[tools]\nother = '1'\n").unwrap();

    let output = fixture
        .command(CART)
        .current_dir(&cwd)
        .args(["exec", "--", "java"])
        .output()
        .unwrap();
    assert_probe(output, &cwd, &jdk21);

    fs::write(cwd.join("cart.toml"), "[invalid").unwrap();
    let output = fixture
        .command(CART)
        .current_dir(&cwd)
        .args(["exec", "java@25", "--", "JAVA.EXE"])
        .output()
        .unwrap();
    assert_probe(output, &cwd, &jdk25);
    assert_eq!(
        fs::read_to_string(cwd.join("cart.toml")).unwrap(),
        "[invalid"
    );
}

#[test]
fn custom_script_entries_preserve_arguments_and_support_manual_diagnosis() {
    let f = Fixture::new();
    let bin = f.tools.join("maven/3.9.9/中文 & bin");
    fs::create_dir_all(&bin).unwrap();
    for suffix in ["bat", "cmd"] {
        fs::write(
            f.tools.join("tools.toml"),
            format!("[tools.maven]\nexe='中文 & bin/mvn.{suffix}'\nhome_env=['MAVEN_HOME']\n"),
        )
        .unwrap();
        fs::write(bin.join(format!("mvn.{suffix}")),"@echo off\r\nif \"%~1\"==\"--version\" (echo Maven 3.9.9&exit /b 0)\r\nif not defined MAVEN_HOME exit /b 1\r\nif \"%~1\"==\"one & two\" exit /b 37\r\nexit /b 2\r\n").unwrap();
        let run = f
            .command(CART)
            .args(["exec", "maven@3.9.9", "--", "mvn", "one & two"])
            .output()
            .unwrap();
        assert_eq!(run.status.code(), Some(37), "{run:?}");
        let report = f
            .command(CART)
            .args(["doctor", "maven@3.9.9"])
            .output()
            .unwrap();
        assert!(report.status.success(), "{report:?}");
    }
}

#[test]
fn java_exec_runs_without_config_with_the_inherited_or_explicit_environment() {
    let fixture = Fixture::new();
    let output = fixture
        .command(CART)
        .env_remove("CART_INSTALL_ROOT")
        .args(["exec", "--"])
        .arg(probe())
        .output()
        .unwrap();
    assert_eq!(output.status.code(), Some(513), "{output:?}");
    let stdout = String::from_utf8(output.stdout).unwrap();
    assert!(stdout.lines().any(|line| line == "JAVA_HOME=original-java"));
    assert!(stdout.lines().any(|line| line == "JDK_HOME=original-jdk"));
    assert!(
        stdout
            .lines()
            .any(|line| line == format!("PATH={}", fixture.shims.display()))
    );

    let jdk = fixture.install("25.0.2");
    let output = fixture
        .command(CART)
        .args(["exec", "java@25", "--", "java"])
        .output()
        .unwrap();
    assert_probe(output, &fixture.project, &jdk);
}

#[test]
fn java_exec_applies_the_environment_to_an_explicit_batch_file() {
    let fixture = Fixture::new();
    let jdk = fixture.install("21.0.1");
    configure(&fixture.project, "21.0.1");
    fixture.shim();
    let script = concat!(
        "@echo off\r\n",
        "echo JAVA_HOME=%JAVA_HOME%\r\n",
        "echo JDK_HOME=%JDK_HOME%\r\n",
        "echo PATH=%PATH%\r\n",
        "echo arg=%~1\r\n",
        "exit /b 514\r\n"
    );
    for file in ["my wrapper.cmd", "my wrapper.bat"] {
        fs::write(fixture.project.join(file), script).unwrap();
        let output = fixture
            .command(CART)
            .args(["exec", "--", &format!(r".\{file}"), "two words"])
            .output()
            .unwrap();
        assert_eq!(output.status.code(), Some(514), "{output:?}");
        let stdout = String::from_utf8(output.stdout).unwrap();
        assert!(
            stdout
                .lines()
                .any(|line| line == format!("JAVA_HOME={}", jdk.display()))
        );
        assert!(
            stdout
                .lines()
                .any(|line| line == format!("JDK_HOME={}", jdk.display()))
        );
        assert!(stdout.lines().any(|line| line
            == format!(
                "PATH={};{}",
                jdk.join("bin").display(),
                fixture.shims.display()
            )));
        assert!(stdout.lines().any(|line| line == "arg=two words"));
    }
}

#[test]
fn java_exec_reports_usage_configuration_and_launch_errors() {
    let fixture = Fixture::new();
    let output = fixture.command(CART).args(["exec", "--"]).output().unwrap();
    assert_error(output, &["Usage: cart exec"]);

    let output = fixture
        .command(CART)
        .args(["exec", "--", "missing-executable.exe"])
        .output()
        .unwrap();
    assert_error(output, &["Could not start", "missing-executable.exe"]);

    fs::write(fixture.project.join("cart.toml"), "[invalid").unwrap();
    let output = fixture
        .command(CART)
        .args(["exec", "--"])
        .arg(probe())
        .output()
        .unwrap();
    assert_error(output, &["cart.toml", "TOML parse error"]);

    configure(&fixture.project, "21.0.9");
    let output = fixture
        .command(CART)
        .args(["exec", "--"])
        .arg(probe())
        .output()
        .unwrap();
    assert_error(
        output,
        &["21.0.9", "cart.toml", "is not installed", "cart list"],
    );
}

#[test]
fn java_exec_localizes_errors_in_a_chinese_installation() {
    let fixture = Fixture::new();
    let setup = fixture.shims.join("setup");
    fs::create_dir(&setup).unwrap();
    fs::write(setup.join("cart-language"), "zh-CN").unwrap();
    let cart = fixture.shims.join("cart.exe");
    fs::copy(CART, &cart).unwrap();

    fs::write(fixture.project.join("cart.toml"), "[invalid").unwrap();
    let output = fixture
        .command(&cart)
        .args(["exec", "--", "java"])
        .output()
        .unwrap();
    assert_error(output, &["无法解析", "cart.toml", "第 1 行", "TOML 语法"]);

    fs::remove_file(fixture.project.join("cart.toml")).unwrap();
    let output = fixture
        .command(&cart)
        .args(["exec", "--", "missing-executable.exe"])
        .output()
        .unwrap();
    assert_error(
        output,
        &[
            "无法启动",
            "missing-executable.exe",
            "找不到指定的文件、目录或程序",
        ],
    );
}
