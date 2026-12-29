#![cfg(windows)]

#[allow(dead_code)]
mod support;

use std::fs;
use support::{CART, Fixture, assert_error};

#[test]
fn version_and_redirected_commands_do_not_create_update_state() {
    let fixture = Fixture::new();
    let local = fixture.project.join("local-state");
    for command in ["--version", "-V", "version"] {
        let output = fixture
            .command(CART)
            .env_remove("CART_INSTALL_ROOT")
            .env("LOCALAPPDATA", &local)
            .arg(command)
            .output()
            .unwrap();
        assert!(output.status.success(), "{output:?}");
        assert_eq!(
            std::str::from_utf8(&output.stdout).unwrap(),
            format!("cart {}\n", env!("CARGO_PKG_VERSION"))
        );
        assert!(output.stderr.is_empty(), "{output:?}");
    }
    let output = fixture
        .command(CART)
        .env("LOCALAPPDATA", &local)
        .env_remove("CI")
        .arg("list")
        .output()
        .unwrap();
    assert!(output.status.success(), "{output:?}");
    assert!(output.stderr.is_empty(), "{output:?}");
    assert!(!local.exists());
}

#[test]
fn saved_powershell_loader_remains_valid_after_a_language_change() {
    let fixture = Fixture::new();
    let executable = fixture.shims.join("cart.exe");
    let setup = fixture.shims.join("setup");
    fs::copy(CART, &executable).unwrap();
    fs::create_dir(&setup).unwrap();
    let loader = |locale| {
        fs::write(setup.join("cart-language"), locale).unwrap();
        let output = fixture
            .command(&executable)
            .args(["init", "pwsh", "--daemon"])
            .output()
            .unwrap();
        assert!(output.status.success(), "{output:?}");
        output.stdout
    };
    let saved = loader("en");
    assert!(!saved.is_empty());
    assert!(
        saved == loader("zh-CN"),
        "Background cache would reject the saved loader"
    );
}

#[test]
fn help_lists_commands_and_examples_in_both_languages() {
    for (locale, usage_heading, examples_heading, java_usage) in [
        ("en", "Usage", "Examples", "cart list java[@major] --remote"),
        ("zh-CN", "用法", "示例", "cart list java[@主版本] --remote"),
    ] {
        let fixture = Fixture::new();
        let executable = fixture.shims.join("cart.exe");
        let setup = fixture.shims.join("setup");
        fs::copy(CART, &executable).unwrap();
        fs::create_dir(&setup).unwrap();
        fs::write(setup.join("cart-language"), locale).unwrap();
        let invoke = |args: &[&str]| {
            fixture
                .command(&executable)
                .env_remove("CART_INSTALL_ROOT")
                .args(args)
                .output()
                .unwrap()
        };

        let help = invoke(&[]);
        assert!(help.status.success(), "{help:?}");
        assert!(help.stderr.is_empty(), "{help:?}");
        for flag in ["--help", "-h"] {
            let output = invoke(&[flag]);
            assert!(output.status.success(), "{output:?}");
            assert!(output.stderr.is_empty(), "{output:?}");
            assert_eq!(output.stdout, help.stdout, "{locale} {flag}");
        }

        let help = String::from_utf8(help.stdout).unwrap();
        let (usage, examples) = help.split_once("\n\n").unwrap();
        let mut forms = usage.lines();
        assert_eq!(forms.next(), Some(usage_heading));
        let forms: Vec<_> = forms
            .map(|line| line.strip_prefix("  cart ").unwrap())
            .collect();
        assert!(forms.contains(&"install"));
        assert!(forms.contains(&"open terminal"));
        assert!(
            forms
                .iter()
                .any(|form| form.starts_with("use -g ") && form.ends_with("--allow-env-overwrite"))
        );
        assert!(forms.contains(&java_usage.strip_prefix("cart ").unwrap()));
        for command in [
            "--help",
            "-h",
            "--version",
            "-V",
            "version",
            "update",
            "list",
            "install",
            "import",
            "uninstall",
            "use",
            "unuse",
            "doctor",
            "init",
            "refresh",
            "exec",
        ] {
            assert!(
                forms
                    .iter()
                    .any(|form| form.split_whitespace().next() == Some(command)),
                "missing {locale} usage for {command}"
            );
        }

        let mut examples = examples.lines();
        assert_eq!(examples.next(), Some(examples_heading));
        let commands: Vec<_> = examples
            .map(|line| line.split_once('#').unwrap().0.trim())
            .collect();
        assert_eq!(
            commands,
            [
                "cart list",
                "cart list java@21 --remote",
                "cart install",
                "cart install java@21",
                "cart uninstall java@17.0.12",
                "cart use java@21",
                "cart exec java@21 -- java --version",
            ]
        );

        assert_error(invoke(&["unknown-command"]), &["cart --help"]);
        assert_error(invoke(&["exec"]), &["cart exec", " -- "]);

        let install = fixture.install("21.0.2");
        support::configure(&fixture.project, "21.0.2");
        let list = |args: &[&str]| {
            let output = fixture.command(&executable).args(args).output().unwrap();
            assert!(output.status.success(), "{output:?}");
            String::from_utf8(output.stdout).unwrap()
        };
        let current = list(&["list", "java", "--details"]);
        let source = if locale == "en" {
            "Current project"
        } else {
            "当前项目"
        };
        assert!(current.contains(source), "{current}");
        assert!(
            current.contains(&fixture.project.join("cart.toml").display().to_string()),
            "{current}"
        );
        assert!(current.contains("java@21.0.2"), "{current}");
        assert!(
            current.contains(&format!("JAVA_HOME={}", install.display())),
            "{current}"
        );
        assert_eq!(
            list(&["list", "java", "--plain"]),
            format!("java@21.0.2\t{}\n", install.display()),
        );
    }
}
