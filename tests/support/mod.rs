use std::env;
use std::fs;
use std::path::{Path, PathBuf};
use std::process::{self, Command, Output};
use std::sync::OnceLock;
use std::sync::atomic::{AtomicU32, Ordering};

pub const CART: &str = env!("CARGO_BIN_EXE_cart");

pub struct Fixture {
    root: PathBuf,
    pub project: PathBuf,
    pub tools: PathBuf,
    pub shims: PathBuf,
}

impl Fixture {
    pub fn new() -> Self {
        static NEXT: AtomicU32 = AtomicU32::new(0);
        let root =
            fixture_directory().join(format!("case {}", NEXT.fetch_add(1, Ordering::Relaxed)));
        let project = root.join("project with spaces");
        let tools = root.join("tool storage");
        let shims = root.join("launchers");
        fs::create_dir_all(&project).unwrap();
        fs::create_dir_all(tools.join("java")).unwrap();
        fs::create_dir_all(&shims).unwrap();
        Self {
            root,
            project,
            tools,
            shims,
        }
    }

    pub fn install(&self, version: &str) -> PathBuf {
        let home = self.tools.join("java").join(format!("openjdk-{version}"));
        fs::create_dir_all(home.join("bin")).unwrap();
        fs::write(
            home.join("release"),
            format!("JAVA_VERSION=\"{version}\"\n"),
        )
        .unwrap();
        fs::copy(probe(), home.join("bin/java.exe")).unwrap();
        home
    }

    pub fn shim(&self) -> PathBuf {
        let shim = self.shims.join("java.exe");
        fs::copy(CART, &shim).unwrap();
        shim
    }

    pub fn command(&self, program: impl AsRef<Path>) -> Command {
        let mut command = Command::new(program.as_ref());
        command
            .current_dir(&self.project)
            .env("CART_INSTALL_ROOT", &self.tools)
            .env("JAVA_HOME", "original-java")
            .env("JDK_HOME", "original-jdk")
            .env("PATH", &self.shims);
        command
    }
}

impl Drop for Fixture {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.root);
    }
}

fn fixture_directory() -> &'static Path {
    static ROOT: OnceLock<PathBuf> = OnceLock::new();
    ROOT.get_or_init(|| {
        let root = Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("target")
            .join(format!("java-cli-test-{}", process::id()));
        fs::create_dir_all(&root).unwrap();
        root
    })
}

pub fn probe() -> &'static Path {
    static PROBE: OnceLock<PathBuf> = OnceLock::new();
    PROBE.get_or_init(|| {
        let output = fixture_directory().join("probe.exe");
        let mut rustc = Command::new(env::var_os("RUSTC").unwrap_or_else(|| "rustc".into()));
        if let Some(linker) = env::var_os("CARGO_TARGET_X86_64_PC_WINDOWS_GNU_LINKER") {
            rustc
                .arg("-C")
                .arg(format!("linker={}", linker.to_string_lossy()));
        }
        let status = rustc
            .arg(Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/support/probe.rs"))
            .arg("-o")
            .arg(&output)
            .status()
            .unwrap();
        assert!(status.success(), "could not build the native child fixture");
        output
    })
}

pub fn configure(directory: &Path, version: &str) {
    fs::write(
        directory.join("cart.toml"),
        format!("[tools]\njava = {{ distribution = \"openjdk\", version = \"{version}\" }}\n"),
    )
    .unwrap();
}

pub fn assert_probe(output: Output, cwd: &Path, home: &Path) -> String {
    assert_eq!(output.status.code(), Some(513), "{:?}", output);
    assert_eq!(
        String::from_utf8_lossy(&output.stderr).trim(),
        "probe stderr"
    );
    let stdout = String::from_utf8(output.stdout).unwrap();
    let bin = home.join("bin");
    for expected in [
        format!("cwd={}", cwd.display()),
        format!("JAVA_HOME={}", home.display()),
        format!("JDK_HOME={}", home.display()),
        format!("first_path={}", bin.display()),
    ] {
        assert!(stdout.lines().any(|line| line == expected), "{stdout:?}");
    }
    stdout
}

pub fn assert_error(output: Output, expected: &[&str]) {
    assert_eq!(output.status.code(), Some(1), "{output:?}");
    assert!(output.stdout.is_empty(), "{output:?}");
    let message = String::from_utf8(output.stderr).unwrap();
    for fragment in expected {
        assert!(
            message.contains(fragment),
            "{fragment:?} missing from {message:?}"
        );
    }
}
