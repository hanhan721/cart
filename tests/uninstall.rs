#![cfg(windows)]

#[allow(dead_code)]
mod support;

use std::fs;
use std::process::Output;
use support::{CART, Fixture, assert_error, configure};

fn stdout(output: Output) -> String {
    assert!(
        output.status.success(),
        "{}",
        String::from_utf8_lossy(&output.stderr)
    );
    String::from_utf8(output.stdout).unwrap()
}

#[test]
fn uninstall_removes_the_exact_version_and_keeps_project_config() {
    let fixture = Fixture::new();
    let java21 = fixture.install("21.0.2");
    let java25 = fixture.install("25.0.2");
    configure(&fixture.project, "21.0.2");
    let config_file = fixture.project.join("cart.toml");
    let config = fs::read_to_string(&config_file).unwrap();

    let output = stdout(
        fixture
            .command(CART)
            .args(["uninstall", "java@21.0.2", "--yes"])
            .output()
            .unwrap(),
    );
    assert!(output.contains("Uninstalled java@21.0.2"), "{output}");
    assert!(
        output.contains(&config_file.display().to_string()),
        "{output}"
    );
    assert!(!java21.exists());
    assert!(java25.join("bin/java.exe").is_file());
    assert_eq!(fs::read_to_string(&config_file).unwrap(), config);

    let list = stdout(
        fixture
            .command(CART)
            .args(["list", "java", "--plain"])
            .output()
            .unwrap(),
    );
    assert_eq!(list, format!("java@25.0.2\t{}\n", java25.display()));
}

#[test]
fn noninteractive_uninstall_requires_confirmation_flag() {
    let fixture = Fixture::new();
    let java21 = fixture.install("21.0.2");
    assert_error(
        fixture
            .command(CART)
            .args(["uninstall", "java@21.0.2"])
            .output()
            .unwrap(),
        &["interactive terminal", "--yes"],
    );
    assert!(java21.join("bin/java.exe").is_file());
}

#[test]
fn uninstall_requires_an_exact_installed_version() {
    let fixture = Fixture::new();
    let java21 = fixture.install("21.0.2");
    assert_error(
        fixture
            .command(CART)
            .args(["uninstall", "java@21", "--yes"])
            .output()
            .unwrap(),
        &["java@21 is not installed"],
    );
    assert!(java21.join("bin/java.exe").is_file());
    assert_error(
        fixture
            .command(CART)
            .args(["uninstall", "java"])
            .output()
            .unwrap(),
        &["cart uninstall"],
    );
}

#[test]
fn uninstall_retires_the_backup_before_a_fresh_import() {
    let fixture = Fixture::new();
    let home = fixture.install("21.0.2");
    let backup = fixture.tools.join("java/.cart-backup-21.0.2");
    fs::create_dir_all(backup.join("bin")).unwrap();
    fs::write(backup.join("bin/java.exe"), b"old backup").unwrap();

    stdout(
        fixture
            .command(CART)
            .args(["uninstall", "java@21.0.2", "--yes"])
            .output()
            .unwrap(),
    );

    let archive = fixture.project.join("jdk.zip");
    {
        use std::io::Write;

        let mut zip = zip::ZipWriter::new(fs::File::create(&archive).unwrap());
        zip.start_file("bin/java.exe", zip::write::SimpleFileOptions::default())
            .unwrap();
        zip.write_all(b"new package").unwrap();
        zip.finish().unwrap();
    }
    stdout(
        fixture
            .command(CART)
            .args(["import", "java@21.0.2"])
            .arg(archive)
            .output()
            .unwrap(),
    );
    assert_eq!(fs::read(home.join("bin/java.exe")).unwrap(), b"new package");
}

#[test]
fn uninstall_retires_the_builtin_migration_backup_before_import() {
    let fixture = Fixture::new();
    let home = fixture.tools.join("pnpm/10.0.0");
    let backup = fixture.tools.join("pnpm/.cart-before-builtin-10.0.0");
    fs::create_dir_all(&home).unwrap();
    fs::create_dir_all(&backup).unwrap();
    fs::write(home.join("pnpm.exe"), b"installed package").unwrap();
    fs::write(backup.join("old-pnpm.exe"), b"legacy package").unwrap();
    fs::write(
        fixture.tools.join("tools.toml"),
        "[cart-builtin]\npnpm = true\n",
    )
    .unwrap();
    stdout(
        fixture
            .command(CART)
            .env("LOCALAPPDATA", fixture.project.join("app-data"))
            .args(["uninstall", "pnpm@10.0.0", "--yes"])
            .output()
            .unwrap(),
    );
    assert!(!home.exists());
    assert!(!backup.exists());

    // Also handle a backup left by an uninstall performed with an older Cart.
    fs::create_dir_all(&backup).unwrap();
    fs::write(backup.join("old-pnpm.exe"), b"legacy package").unwrap();
    let source = fixture.project.join("pnpm-win-x64.exe");
    fs::write(&source, b"fresh package").unwrap();
    stdout(
        fixture
            .command(CART)
            .args(["import", "pnpm@10.0.0"])
            .arg(source)
            .output()
            .unwrap(),
    );
    assert_eq!(fs::read(home.join("pnpm.exe")).unwrap(), b"fresh package");
    assert!(!backup.exists());
}

#[test]
fn uninstall_cleans_an_orphaned_backup_after_adoption() {
    let fixture = Fixture::new();
    let rules = fixture.tools.join("tools.toml");
    let home = fixture.tools.join("pnpm/10.0.0");
    let backup = fixture.tools.join("pnpm/.cart-before-builtin-10.0.0");
    let other_backup = fixture.tools.join("pnpm/.cart-before-builtin-10.0.1");
    fs::create_dir_all(&backup).unwrap();
    fs::create_dir(&other_backup).unwrap();
    let old_entry = backup.join("old-pnpm.exe");
    fs::write(&old_entry, b"legacy package").unwrap();

    let uninstall = || {
        fixture
            .command(CART)
            .args(["uninstall", "pnpm@10.0.0", "--yes"])
            .output()
            .unwrap()
    };
    fs::write(&rules, "[tools.pnpm]\nexe = 'old-pnpm.exe'\n").unwrap();
    assert_error(uninstall(), &["pnpm@10.0.0 is not installed"]);
    assert!(old_entry.is_file());

    fs::write(&rules, "[cart-builtin]\npnpm = true\n").unwrap();
    let output = stdout(uninstall());
    assert!(output.contains("Retried uninstall cleanup for pnpm@10.0.0"));
    assert!(!home.exists());
    assert!(!backup.exists());
    assert!(other_backup.is_dir());
}

#[test]
fn uninstall_retries_the_requested_versions_pending_cleanup() {
    use std::os::windows::fs::OpenOptionsExt;

    let fixture = Fixture::new();
    let installed = fixture.install("21.0.2");
    let cache = fixture.tools.join(".cart-downloads");
    let pending = cache.join(".uninstall-java-21.0.2-1-0");
    let other = cache.join(".uninstall-java-21.0.20-1-0");
    fs::create_dir_all(&pending).unwrap();
    fs::create_dir(&other).unwrap();
    let file = pending.join("locked.txt");
    fs::write(&file, b"residue").unwrap();
    let held = fs::OpenOptions::new()
        .read(true)
        .share_mode(0)
        .open(&file)
        .unwrap();
    let retry = || {
        fixture
            .command(CART)
            .args(["uninstall", "java@21.0.2", "--yes"])
            .output()
            .unwrap()
    };
    let output = retry();
    assert!(output.status.success(), "{output:?}");
    let warning = String::from_utf8(output.stderr).unwrap();
    assert!(warning.contains(&file.display().to_string()), "{warning}");
    assert!(!installed.exists());

    drop(held);
    stdout(retry());
    assert!(!pending.exists());
    assert!(other.is_dir());
}

#[test]
fn uninstall_reports_saved_references_alongside_invalid_entries() {
    let fixture = Fixture::new();
    fixture.install("21.0.2");
    let saved = fixture.project.join("saved");
    fs::create_dir(&saved).unwrap();
    configure(&saved, "21.0.2");
    let app_data = fixture.project.join("app-data");
    fs::create_dir_all(app_data.join("Cart")).unwrap();
    fs::write(
        app_data.join("Cart/projects.txt"),
        format!("{}\nrelative-project\n", saved.display()),
    )
    .unwrap();

    let output = stdout(
        fixture
            .command(CART)
            .env("LOCALAPPDATA", app_data)
            .args(["uninstall", "java@21.0.2", "--yes"])
            .output()
            .unwrap(),
    );
    for expected in [
        saved.join("cart.toml").display().to_string(),
        "Invalid saved project folder on line 2".into(),
    ] {
        assert!(output.contains(&expected), "{output}");
    }
}
