#![cfg(windows)]

#[allow(dead_code)]
mod support;

use std::fs;
use std::io::Write;
use std::path::Path;
use std::process::{Output, Stdio};
use support::{CART, Fixture, configure, install_probe, probe};

fn stdout(output: Output) -> String {
    assert!(
        output.status.success(),
        "{}",
        String::from_utf8_lossy(&output.stderr)
    );
    String::from_utf8(output.stdout).unwrap()
}

fn versioned_executable(exe: &Path, output: &str) {
    install_probe(exe);
    fs::write(exe.with_extension("version"), output).unwrap();
}

#[test]
fn remote_list_uses_list_with_a_trailing_flag() {
    let fixture = Fixture::new();
    support::assert_error(
        fixture
            .command(CART)
            .args(["list", "java@21.0.2", "--remote"])
            .output()
            .unwrap(),
        &["cart list java[@major] --remote"],
    );
    let retired = fixture
        .command(CART)
        .args(["list-remote", "java"])
        .output()
        .unwrap();
    support::assert_error(retired, &["cart --help"]);
}

#[test]
fn global_use_accepts_the_flag_on_either_side_of_the_tool() {
    let fixture = Fixture::new();
    for args in [["use", "-g", "java@999"], ["use", "java@999", "-g"]] {
        support::assert_error(
            fixture.command(CART).args(args).output().unwrap(),
            &["java@999 is not installed"],
        );
    }
}

#[test]
fn project_install_uses_only_the_current_config_and_exact_local_versions() {
    let fixture = Fixture::new();
    let child = fixture.project.join("child");
    fs::create_dir(&child).unwrap();
    configure(&fixture.project, "21.0.2");
    support::assert_error(
        fixture
            .command(CART)
            .current_dir(&child)
            .arg("install")
            .output()
            .unwrap(),
        &["No cart.toml in the current directory"],
    );

    let config = "[tools]\ngo = { version = \"1.20\" }\n";
    let file = child.join("cart.toml");
    fs::write(&file, config).unwrap();
    let go = fixture.tools.join("go").join("1.20");
    install_probe(&go.join("bin/go.exe"));
    install_probe(&fixture.tools.join("go/1.20.2/bin/go.exe"));

    let result = stdout(
        fixture
            .command(CART)
            .current_dir(&child)
            .arg("install")
            .output()
            .unwrap(),
    );
    assert_eq!(
        result.trim(),
        format!("Using local installation go@1.20\t{}", go.display())
    );
    assert_eq!(fs::read_to_string(file).unwrap(), config);
}

#[test]
fn imports_an_unverified_zip_offline_and_uses_its_explicit_version() {
    let fixture = Fixture::new();
    let archive = fixture.project.join("JDK from USB 版本.zip");
    let mut zip = zip::ZipWriter::new(fs::File::create_new(&archive).unwrap());
    zip.start_file(
        "vendor-jdk/bin/java.exe",
        zip::write::SimpleFileOptions::default(),
    )
    .unwrap();
    // Import only validates the layout. A non-executable fixture still imports.
    zip.write_all(b"test executable").unwrap();
    drop(zip.finish().unwrap());

    let corrupted = "0".repeat(64);
    support::assert_error(
        fixture
            .command(CART)
            .args(["import", "java@21.0.2"])
            .arg(&archive)
            .args(["--sha256", &corrupted])
            .output()
            .unwrap(),
        &["does not match"],
    );
    assert!(!fixture.tools.join("java/21.0.2").exists());

    stdout(
        fixture
            .command(CART)
            .args(["import", "java@21.0.2"])
            .arg(&archive)
            .env("HTTPS_PROXY", "http://127.0.0.1:1")
            .env("NO_PROXY", "")
            .output()
            .unwrap(),
    );
    assert!(archive.is_file());
    assert_eq!(
        fs::read(fixture.tools.join("java/21.0.2/bin/java.exe")).unwrap(),
        b"test executable"
    );
    stdout(
        fixture
            .command(CART)
            .args(["use", "java@21"])
            .output()
            .unwrap(),
    );
    assert!(
        fs::read_to_string(fixture.project.join("cart.toml"))
            .unwrap()
            .contains("21.0.2")
    );
}

#[test]
fn imports_a_standalone_pnpm_executable_under_the_builtin_entry_name() {
    let fixture = Fixture::new();
    let source = fixture.project.join("pnpm-win-x64.exe");
    fs::copy(support::probe(), &source).unwrap();
    stdout(
        fixture.command(CART)
            .args(["import", "pnpm@9.15.9"])
            .arg(&source)
            .output().unwrap(),
    );
    assert_eq!(
        fs::read(fixture.tools.join("pnpm/9.15.9/pnpm.exe")).unwrap(),
        fs::read(&source).unwrap(),
    );
}

#[test]
fn importing_an_existing_builtin_cleans_its_migration_backup() {
    let fixture = Fixture::new();
    let home = fixture.tools.join("pnpm/10.0.0");
    let backup = fixture.tools.join("pnpm/.cart-before-builtin-10.0.0");
    let other_backup = fixture.tools.join("pnpm/.cart-before-builtin-10.0.1");
    fs::create_dir_all(&home).unwrap();
    fs::create_dir(&backup).unwrap();
    fs::create_dir(&other_backup).unwrap();
    fs::write(backup.join("legacy.exe"), b"old files").unwrap();
    fs::write(
        fixture.tools.join("tools.toml"),
        "[cart-builtin]\npnpm = true\n",
    )
    .unwrap();
    let source = fixture.project.join("pnpm-win-x64.exe");
    fs::write(&source, b"replacement package").unwrap();
    let import = || {
        stdout(
            fixture
                .command(CART)
                .args(["import", "pnpm@10.0.0"])
                .arg(&source)
                .output()
                .unwrap(),
        )
    };

    assert!(import().contains("already exists"));
    assert!(backup.is_dir());
    let entry = home.join("pnpm.exe");
    fs::write(&entry, b"installed package").unwrap();
    assert!(import().contains("already exists"));
    assert_eq!(fs::read(&entry).unwrap(), b"installed package");
    assert!(!backup.exists());
    assert!(other_backup.is_dir());
}

#[test]
fn scripting_cannot_confirm_adoption_of_an_existing_custom_rule() {
    let fixture = Fixture::new();
    let rules = fixture.tools.join("tools.toml");
    let legacy = "[tools.maven]\nexe = 'different/mvn.cmd'\n";
    fs::write(&rules, legacy).unwrap();
    support::assert_error(
        fixture.command(CART)
            .args(["import", "maven@3.9.9"])
            .arg(fixture.project.join("no-package.zip"))
            .output().unwrap(),
        &["replace the existing custom rule", "confirmation in an interactive terminal"],
    );
    assert_eq!(fs::read_to_string(&rules).unwrap(), legacy);
    assert!(!fixture.tools.join("maven/3.9.9").exists());
}

#[test]
fn explicit_jvm_tool_doctor_uses_the_inherited_project_java() {
    let fixture = Fixture::new();
    let java = fixture.install("21.0.2");
    configure(&fixture.project, "21.0.2");
    let child = fixture.project.join("child");
    fs::create_dir(&child).unwrap();
    for (target, entry, version) in [
        ("maven@3.9.9", "maven/3.9.9/bin/mvn.cmd", "Apache Maven 3.9.9"),
        ("gradle@8.14.3", "gradle/8.14.3/bin/gradle.bat", "Gradle 8.14.3"),
    ] {
        let entry = fixture.tools.join(entry);
        fs::create_dir_all(entry.parent().unwrap()).unwrap();
        fs::write(
            &entry,
            format!(
                "@echo off\r\nif /i not \"%JAVA_HOME%\"==\"{}\" exit /b 1\r\necho {version}\r\n",
                java.display()
            ),
        )
        .unwrap();
        let output = stdout(
            fixture
                .command(CART)
                .current_dir(&child)
                .args(["doctor", target])
                .output()
                .unwrap(),
        );
        let (_, version) = target.split_once('@').unwrap();
        assert!(output.contains(&format!("executable version {version}")));
    }
}

#[test]
fn noninteractive_missing_use_preserves_project_selection() {
    let fixture = Fixture::new();
    configure(&fixture.project, "21.0.2");
    let project = fixture.project.join("cart.toml");
    let before = fs::read(&project).unwrap();
    for command in ["use", "--use-tool"] {
        support::assert_error(
            fixture
                .command(CART)
                .args([command, "node@22"])
                .output()
                .unwrap(),
            &["node@22 is not installed"],
        );
        assert_eq!(fs::read(&project).unwrap(), before);
    }
}

#[test]
fn use_selects_the_highest_matching_two_part_series() {
    let fixture = Fixture::new();
    for (tool, exe, major, minor) in [
        ("java", "bin/java.exe", 25, 0),
        ("go", "bin/go.exe", 1, 24),
        ("node", "node.exe", 22, 14),
        ("python", "python.exe", 3, 13),
    ] {
        let base = format!("{major}.{minor}");
        let latest = format!("{base}.9");
        let selector = format!("{tool}@{base}");
        let root = fixture.tools.join(tool);
        let path = fixture.project.join("cart.toml");
        for version in [&base, &latest] {
            install_probe(&root.join(version).join(exe));
            stdout(
                fixture
                    .command(CART)
                    .args(["use", &selector])
                    .output()
                    .unwrap(),
            );
            let data: toml_edit::DocumentMut = fs::read_to_string(&path).unwrap().parse().unwrap();
            assert_eq!(
                data["tools"][tool]["version"].as_str(),
                Some(version.as_str())
            );
        }
        support::assert_error(
            fixture
                .command(CART)
                .args(["use", &format!("{selector}.0")])
                .output()
                .unwrap(),
            &[&format!("{selector}.0 is not installed")],
        );
    }
}

#[test]
fn directory_versions_are_authoritative_and_doctor_reports_the_binary_version() {
    let fixture = Fixture::new();
    let java = fixture.tools.join("java/21/bin/java.exe");
    versioned_executable(&java, "openjdk 25.0.2 2026-01-20");
    fs::write(
        java.parent().unwrap().parent().unwrap().join("release"),
        "JAVA_VERSION=\"25.0.2\"",
    )
    .unwrap();
    versioned_executable(
        &fixture.tools.join("go/1.24.2/bin/go.exe"),
        "go version go1.24.2 windows/amd64",
    );
    fs::create_dir_all(fixture.tools.join("java/22")).unwrap();
    versioned_executable(
        &fixture.tools.join("java/openjdk-23/bin/java.exe"),
        "openjdk 23",
    );
    let list = stdout(
        fixture
            .command(CART)
            .args(["list", "java", "--plain"])
            .output()
            .unwrap(),
    );
    let versions: Vec<_> = list
        .lines()
        .map(|line| line.split_once('\t').unwrap().0)
        .collect();
    assert_eq!(versions, ["java@21", "java@22"]);
    stdout(
        fixture
            .command(CART)
            .args(["use", "java@21"])
            .output()
            .unwrap(),
    );
    assert_eq!(
        stdout(
            fixture
                .command(CART)
                .args(["exec", "--", "java", "--version"])
                .output()
                .unwrap()
        )
        .trim(),
        "openjdk 25.0.2 2026-01-20"
    );
    let doctor = fixture.command(CART).arg("doctor").output().unwrap();
    let report = String::from_utf8(doctor.stdout).unwrap();
    assert!(!doctor.status.success());
    assert!(report.contains("Directory version 21, executable version 25.0.2"));
    assert!(report.contains(&java.display().to_string().replace('/', "\\")));
    let missing = fixture
        .command(CART)
        .args(["doctor", "java@22"])
        .output()
        .unwrap();
    assert!(!missing.status.success());
    assert!(String::from_utf8_lossy(&missing.stderr).contains("Executable is missing"));
    let go = stdout(
        fixture
            .command(CART)
            .args(["doctor", "go@1.24.2"])
            .output()
            .unwrap(),
    );
    assert!(go.contains("Directory version 1.24.2, executable version 1.24.2"));
}

#[test]
fn rule_conflicts_report_human_diagnostics_but_keep_machine_inventory_usable() {
    let fixture = Fixture::new();
    fixture.install("21");
    fs::create_dir_all(fixture.tools.join("maven/3.9")).unwrap();
    fs::write(
        fixture.tools.join("tools.toml"),
        "[tools.Java]\nexe='wrong.exe'\n[tools.maven]\nexe='mvn.cmd'\n",
    )
    .unwrap();
    let command = fixture.command(CART).arg("list").output().unwrap();
    assert!(String::from_utf8_lossy(&command.stderr).contains("Java"));
    let inventory = fixture.command(CART).arg("--inventory").output().unwrap();
    assert!(inventory.stderr.is_empty());
    let data: serde_json::Value = serde_json::from_slice(&inventory.stdout).unwrap();
    assert!(
        data["java"]["21"]["exe"]
            .as_str()
            .unwrap()
            .ends_with(r"bin\java.exe")
    );
    assert!(
        data["maven"]["3.9"]["exe"]
            .as_str()
            .unwrap()
            .ends_with("mvn.cmd")
    );
}

#[test]
fn custom_rules_select_versions_and_project_tools_inherit_independently() {
    let fixture = Fixture::new();
    let java = fixture.install("21.0.2");
    fs::write(java.join("bin/java.version"), "openjdk 21.0.2").unwrap();
    let node = fixture.tools.join("node/22.14.0/node.exe");
    versioned_executable(&node, "v22.14.0");
    let older = fixture.tools.join("c++/1.1/bin/c++.exe");
    let compiler = fixture.tools.join("c++/1.10/bin/c++.exe");
    versioned_executable(&older, "c++.exe (GCC) 1.1");
    versioned_executable(&compiler, "c++.exe (GCC) 1.10");
    fs::write(
        fixture.tools.join("tools.toml"),
        "[tools.\"c++\"]\nexe = 'bin\\c++.exe'\nhome_env = ['COMPILER_HOME']\n",
    )
    .unwrap();
    configure(&fixture.project, "21.0.2");
    let child = fixture.project.join("child");
    fs::create_dir(&child).unwrap();
    let mut node_use = fixture
        .command(CART)
        .current_dir(&child)
        .args(["use", "node@22"])
        .spawn()
        .unwrap();
    let mut compiler_use = fixture
        .command(CART)
        .current_dir(&child)
        .args(["use", "c++@1"])
        .spawn()
        .unwrap();
    assert!(node_use.wait().unwrap().success());
    assert!(compiler_use.wait().unwrap().success());
    let project = fs::read_to_string(child.join("cart.toml")).unwrap();
    let parsed: toml_edit::DocumentMut = project.parse().unwrap();
    assert_eq!(parsed["tools"]["node"]["version"].as_str(), Some("22.14.0"));
    assert_eq!(parsed["tools"]["c++"]["version"].as_str(), Some("1.10"));

    let output = fixture
        .command(CART)
        .current_dir(&child)
        .args(["exec", "--"])
        .arg(probe())
        .stdin(Stdio::null())
        .output()
        .unwrap();
    assert_eq!(output.status.code(), Some(513));
    let output = String::from_utf8(output.stdout).unwrap();
    assert!(output.contains(&format!("JAVA_HOME={}", java.display())));
    let child_path = output
        .lines()
        .find_map(|line| line.strip_prefix("PATH="))
        .unwrap();
    let child_path: Vec<_> = std::env::split_paths(child_path).collect();
    assert_eq!(
        child_path,
        [
            compiler.parent().unwrap().to_path_buf(),
            java.join("bin"),
            node.parent().unwrap().to_path_buf(),
            fixture.shims.clone(),
        ]
    );
    assert!(output.contains(&format!(
        "COMPILER_HOME={}",
        fixture.tools.join("c++").join("1.10").display()
    )));
    assert_eq!(
        stdout(
            fixture
                .command(CART)
                .current_dir(&child)
                .args(["exec", "c++@1.1", "--", "c++", "--version"])
                .output()
                .unwrap()
        )
        .trim(),
        "c++.exe (GCC) 1.1"
    );
    let report = stdout(
        fixture
            .command(CART)
            .current_dir(&child)
            .arg("doctor")
            .output()
            .unwrap(),
    );
    assert!(report.contains("Directory version 1.10, executable version 1.10"));
    assert!(report.contains("Directory version 22.14.0, executable version 22.14.0"));
}
