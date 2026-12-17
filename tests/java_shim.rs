#![cfg(windows)]

mod support;

use std::fs;
use std::io::Write;
use std::path::{Path, PathBuf};
use std::process::Stdio;
use support::{CART, Fixture, assert_error, assert_probe, configure, install_probe};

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

#[test]
fn other_built_in_shims_select_their_own_version_and_provide_localized_hints() {
    let fixture = Fixture::new();
    let nested = fixture.project.join("nested");
    fs::create_dir(&nested).unwrap();
    let tools = [
        ("node", "Node.js", "22.14.0", "node.exe", "--version"),
        ("go", "Go", "1.24.2", "bin/go.exe", "version"),
        ("python", "Python", "3.13.2", "python.exe", "--version"),
    ];
    for (tool, title, version, relative_path, option) in tools {
        let shim = cart_copy(&fixture, &format!("{tool}.exe"));
        let relative_path: PathBuf = relative_path.split('/').collect();
        let installed = fixture.tools.join(tool).join(version).join(relative_path);
        install_probe(&installed);
        let output = fixture.command(&shim).output().unwrap();
        assert_error(
            output,
            &[
                &format!("No {title} version is configured"),
                &format!("cart list {tool}"),
                &format!("cart use {tool}@{version}"),
                &format!("cart exec {tool}@{version} -- {tool} {option}"),
            ],
        );
        let configuration = fixture.project.join("cart.toml");
        fs::write(
            &configuration,
            format!("[tools]\n{tool} = {{ version = '{version}' }}\njava = {{ version = '99' }}\n"),
        )
        .unwrap();
        let output = fixture
            .command(&shim)
            .current_dir(&nested)
            .arg("argument with spaces")
            .stdin(Stdio::null())
            .output()
            .unwrap();
        assert_eq!(output.status.code(), Some(513));
        let stdout = String::from_utf8(output.stdout).unwrap();
        assert!(stdout.contains("arg=argument with spaces"));
        assert!(stdout.contains(&format!(
            "first_path={}",
            installed.parent().unwrap().display()
        )));
        fs::remove_file(configuration).unwrap();
    }

    let locale = fixture.shims.join("setup/cart-language");
    fs::create_dir_all(locale.parent().unwrap()).unwrap();
    fs::write(locale, "zh-CN").unwrap();
    let output = fixture
        .command(fixture.shims.join("node.exe"))
        .output()
        .unwrap();
    assert_error(output, &["均未配置 Node.js 版本", "cart use node@22.14.0"]);
}

#[test]
fn refresh_manages_custom_commands_by_executable_name() {
    let fixture = Fixture::new();
    let cart = cart_copy(&fixture, "cart.exe");
    let rules = fixture.tools.join("tools.toml");
    let clang = fixture.shims.join("clang.exe");
    let clang_new = fixture.shims.join("clang-new.exe");
    let installation = fixture.tools.join("llvm").join("18.1.2");
    install_probe(&installation.join("bin/clang.exe"));
    install_probe(&installation.join("bin/clang-new.exe"));
    fs::write(
        &rules,
        "[tools.llvm]\nshim = true\nexe = 'bin/clang.exe'\nhome_env = ['COMPILER_HOME']\n",
    )
    .unwrap();
    cart_command_succeeds(&fixture, &cart, "refresh");
    cart_command_succeeds(&fixture, &cart, "refresh");
    assert_error(
        fixture.command(&clang).output().unwrap(),
        &["cart list llvm", "cart exec llvm@18.1.2 -- clang --version"],
    );
    fs::write(
        fixture.project.join("cart.toml"),
        "[tools]\nllvm = { version = '18.1.2' }\n",
    )
    .unwrap();
    let output = fixture
        .command(&clang)
        .arg("exec")
        .stdin(Stdio::null())
        .output()
        .unwrap();
    assert_eq!(output.status.code(), Some(513));
    let stdout = String::from_utf8(output.stdout).unwrap();
    assert!(stdout.contains(&format!("COMPILER_HOME={}", installation.display())));
    assert!(stdout.contains("arg=exec"));

    fs::write(
        &rules,
        "[tools.llvm]\nshim = true\nexe = 'bin/clang-new.exe'\n",
    )
    .unwrap();
    cart_command_succeeds(&fixture, &cart, "refresh");
    assert!(!clang.exists());
    assert!(clang_new.is_file());

    // A trailing overlay changes the Cart image without changing its executable behavior.
    fs::OpenOptions::new()
        .append(true)
        .open(&cart)
        .unwrap()
        .write_all(b"updated cart image")
        .unwrap();
    cart_command_succeeds(&fixture, &cart, "--upgrade-shims");
    assert_eq!(fs::read(&cart).unwrap(), fs::read(&clang_new).unwrap());

    fs::write(&rules, "[tools.llvm]\nexe='bin/clang-new.exe'\n").unwrap();
    cart_command_succeeds(&fixture, &cart, "refresh");
    assert!(!clang_new.exists());
}

#[test]
fn refresh_and_uninstall_preserve_conflicting_external_files() {
    let fixture = Fixture::new();
    let cart = cart_copy(&fixture, "cart.exe");
    let rules = fixture.tools.join("tools.toml");
    let occupied = fixture.shims.join("occupied.exe");
    fs::write(&occupied, b"external").unwrap();
    fs::write(
        &rules,
        "[tools.example]\nshim = true\nexe = 'bin/occupied.exe'\n",
    )
    .unwrap();
    assert_error(
        fixture.command(&cart).arg("refresh").output().unwrap(),
        &["occupied.exe", "not managed by Cart"],
    );
    assert_eq!(fs::read(&occupied).unwrap(), b"external");
    fs::write(&rules, "[tools.example]\nshim = true\nexe = 'bin/Go.EXE'\n").unwrap();
    assert_error(
        fixture.command(&cart).arg("refresh").output().unwrap(),
        &["example", "cannot be used as a Cart shim name"],
    );
    let gui = fixture.shims.join("cart-gui.exe");
    fs::write(&gui, b"desktop application").unwrap();
    fs::write(
        &rules,
        "[tools.example]\nshim = true\nexe = 'bin/Cart-GUI.exe'\n",
    )
    .unwrap();
    assert_error(
        fixture.command(&cart).arg("refresh").output().unwrap(),
        &["example", "cannot be used as a Cart shim name"],
    );
    assert_eq!(fs::read(gui).unwrap(), b"desktop application");
    fs::write(
        &rules,
        "[tools.alpha]\nshim = true\nexe = 'bin/demo.exe'\n[tools.beta]\nshim = true\nexe = 'DEMO.exe'\n",
    )
    .unwrap();
    assert_error(
        fixture.command(&cart).arg("refresh").output().unwrap(),
        &["alpha", "beta", "both use the shim"],
    );
    fs::write(
        &rules,
        "[tools.alpha]\nshim = true\nexe = 'alpha.exe'\n[tools.beta]\nshim = true\nexe = 'beta.exe'\n",
    )
    .unwrap();
    cart_command_succeeds(&fixture, &cart, "refresh");
    let alpha = fixture.shims.join("alpha.exe");
    let beta = fixture.shims.join("beta.exe");
    fs::write(&alpha, b"user replacement").unwrap();
    cart_command_succeeds(&fixture, &cart, "--remove-shims");
    assert_eq!(fs::read(alpha).unwrap(), b"user replacement");
    assert_eq!(fs::read(occupied).unwrap(), b"external");
    assert!(!beta.exists());
}

fn cart_copy(fixture: &Fixture, name: &str) -> PathBuf {
    let path = fixture.shims.join(name);
    fs::copy(CART, &path).unwrap();
    path
}

fn cart_command_succeeds(fixture: &Fixture, cart: &Path, command: &str) {
    let output = fixture.command(cart).arg(command).output().unwrap();
    assert!(output.status.success(), "{output:?}");
}
