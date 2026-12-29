use super::{Detected, Target, wide};
use crate::user_env::app_path;
use std::collections::BTreeMap;
use std::env;
use std::ffi::OsStr;
use std::fs;
use std::path::{Path, PathBuf};
use std::ptr::{null, null_mut};
use windows_sys::Win32::UI::Shell::{
    ASSOCF_IS_PROTOCOL, ASSOCSTR_FRIENDLYAPPNAME, AssocQueryStringW,
};

pub fn detect() -> BTreeMap<Target, Detected> {
    let roots = Roots {
        local: path_var("LOCALAPPDATA"),
        profile: path_var("USERPROFILE"),
        program_files: ["ProgramFiles", "ProgramFiles(x86)", "ProgramW6432"]
            .into_iter()
            .filter_map(path_var)
            .collect(),
        path: env::var_os("PATH")
            .into_iter()
            .flat_map(|path| env::split_paths(&path).take(128).collect::<Vec<_>>())
            .filter(|path| path.is_absolute())
            .collect(),
    };
    Target::ALL
        .into_iter()
        .filter_map(|target| roots.find(target).map(|entry| (target, entry)))
        .collect()
}

struct Roots {
    local: Option<PathBuf>,
    profile: Option<PathBuf>,
    program_files: Vec<PathBuf>,
    path: Vec<PathBuf>,
}

impl Roots {
    fn find(&self, target: Target) -> Option<Detected> {
        let exe = match target {
            Target::Idea => {
                return self.jetbrains("idea64.exe", "IntelliJ IDEA", &["IDEA-U", "IDEA-C"]);
            }
            Target::PyCharm => {
                return self.jetbrains("pycharm64.exe", "PyCharm", &["PyCharm-P", "PyCharm-C"]);
            }
            Target::GoLand => return self.jetbrains("goland64.exe", "GoLand", &["Goland"]),
            Target::VsCode => self
                .app("Code.exe", &[r"Microsoft VS Code\Code.exe"])
                .or_else(|| self.on_path("Code.exe"))?,
            Target::Codex if protocol("codex") => return Some(Detected::Protocol("codex")),
            Target::Codex => return None,
            Target::OpenCode => {
                // The released Windows installer registers stable and beta under different names.
                if let Some(scheme) = ["opencode", "opencode-rune-beta", "opencode-rune"]
                    .into_iter()
                    .find(|scheme| protocol(scheme))
                {
                    return Some(Detected::Protocol(scheme));
                }
                self.app(
                    "opencode-desktop.exe",
                    &[
                        r"ai.opencode.desktop\opencode-desktop.exe",
                        r"ai.opencode.desktop.dev\opencode-desktop.exe",
                        r"OpenCode (Rune)\opencode-desktop.exe",
                        r"OpenCode (Rune) Beta\opencode-desktop.exe",
                        r"OpenCode\opencode-desktop.exe",
                    ],
                )
                .or_else(|| self.on_path("opencode-desktop.exe"))
                .or_else(|| self.app("OpenCode.exe", &[r"ai.opencode.desktop\OpenCode.exe"]))?
            }
            Target::ClaudeDesktop => return self.claude(),
            Target::Antigravity => self
                .app("Antigravity.exe", &[r"Antigravity\Antigravity.exe"])
                .or_else(|| {
                    self.app("antigravity-app.exe", &[r"Antigravity\antigravity-app.exe"])
                })?,
            Target::Explorer | Target::Custom(_) => return None,
        };
        Some(Detected::Executable(exe))
    }

    fn on_path(&self, executable: &str) -> Option<PathBuf> {
        self.path
            .iter()
            .map(|root| root.join(executable))
            .find(|path| path.is_file())
    }

    fn claude(&self) -> Option<Detected> {
        let native = self
            .profile
            .iter()
            .map(|root| root.join(r".local\bin"))
            .chain(
                self.path
                    .iter()
                    .filter(|root| {
                        // Store redirects can exist even when the desktop app is absent.
                        !root
                            .file_name()
                            .is_some_and(|name| name.eq_ignore_ascii_case("WindowsApps"))
                    })
                    .cloned(),
            )
            .map(|root| root.join("claude.exe"))
            .find(|path| path.is_file());
        if let Some(executable) = native {
            return Some(Detected::Executable(executable));
        }
        let local = self.local.as_ref()?;
        let package = local.join(r"Packages\Claude_pzs8sxrjxfjjc");
        if package.is_dir() {
            let alias = local.join(r"Microsoft\WindowsApps\Claude_pzs8sxrjxfjjc\Claude.exe");
            if alias.is_file() {
                return Some(Detected::AppOnly(alias));
            }
        }
        self.program_roots()
            .chain(self.local.iter().cloned())
            .map(|root| root.join(r"Claude\Claude.exe"))
            .find(|path| path.is_file())
            .map(Detected::AppOnly)
    }

    fn program_roots(&self) -> impl Iterator<Item = PathBuf> + '_ {
        self.local
            .iter()
            .map(|root| root.join("Programs"))
            .chain(self.program_files.iter().cloned())
    }

    fn app(&self, executable: &str, paths: &[&str]) -> Option<PathBuf> {
        app_path(executable).or_else(|| {
            self.program_roots()
                .chain(self.local.iter().cloned())
                .flat_map(|root| paths.iter().map(move |path| root.join(path)))
                .find(|path| path.is_file())
        })
    }

    fn jetbrains(&self, executable: &str, prefix: &str, legacy: &[&str]) -> Option<Detected> {
        app_path(executable)
            .or_else(|| self.on_path(executable))
            .or_else(|| {
                self.program_roots()
                    .flat_map(|root| [root.join("JetBrains"), root])
                    .flat_map(|root| child_folders(&root, prefix))
                    .map(|root| root.join("bin").join(executable))
                    .find(|path| path.is_file())
            })
            .or_else(|| {
                let toolbox = self.local.as_ref()?.join(r"JetBrains\Toolbox\apps");
                child_folders(&toolbox, prefix)
                    .into_iter()
                    .chain(legacy.iter().flat_map(|id| {
                        let product = toolbox.join(id);
                        [product.clone(), product.join("ch-0"), product.join("ch-1")]
                            .into_iter()
                            .flat_map(|channel| child_folders(&channel, ""))
                    }))
                    .map(|root| root.join("bin").join(executable))
                    .find(|path| path.is_file())
            })
            .map(Detected::Executable)
    }
}

fn child_folders(root: &Path, prefix: &str) -> Vec<PathBuf> {
    let prefix = prefix.to_ascii_lowercase();
    let mut paths: Vec<_> = fs::read_dir(root)
        .into_iter()
        .flatten()
        .take(64)
        .flatten()
        .filter(|entry| {
            entry
                .file_name()
                .to_string_lossy()
                .to_ascii_lowercase()
                .starts_with(&prefix)
        })
        .map(|entry| entry.path())
        .collect();
    paths.sort_unstable_by(|a, b| b.cmp(a));
    paths
}

fn path_var(name: &str) -> Option<PathBuf> {
    env::var_os(name)
        .map(PathBuf::from)
        .filter(|path| path.is_absolute())
}

fn protocol(scheme: &str) -> bool {
    let scheme = wide(OsStr::new(scheme));
    let mut length = 0;
    // With no output buffer, a registered association returns its required size.
    let status = unsafe {
        AssocQueryStringW(
            ASSOCF_IS_PROTOCOL,
            ASSOCSTR_FRIENDLYAPPNAME,
            scheme.as_ptr(),
            null(),
            null_mut(),
            &mut length,
        )
    };
    status == 1 && length > 1
}
