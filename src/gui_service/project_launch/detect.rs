use super::{Detected, Target, wide};
use crate::user_env::{app_path, jetbrains_installations};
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
        jetbrains: jetbrains_installations(),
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
    jetbrains: Vec<PathBuf>,
    local: Option<PathBuf>,
    profile: Option<PathBuf>,
    program_files: Vec<PathBuf>,
    path: Vec<PathBuf>,
}

impl Roots {
    fn find(&self, target: Target) -> Option<Detected> {
        let exe = match target {
            Target::Idea | Target::IdeaOss => {
                return self.jetbrains(
                    target,
                    "idea64.exe",
                    "IntelliJ IDEA",
                    &["IDEA-U", "IDEA-C"],
                );
            }
            Target::PyCharm => {
                return self.jetbrains(
                    target,
                    "pycharm64.exe",
                    "PyCharm",
                    &["PyCharm-P", "PyCharm-C"],
                );
            }
            Target::GoLand => return self.jetbrains(target, "goland64.exe", "GoLand", &["Goland"]),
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
            Target::Terminal => crate::project_terminal::executable()?,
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
        let desktop = self.claude_desktop()?;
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
            .find(|path| {
                path.is_file() && !path.as_os_str().eq_ignore_ascii_case(desktop.as_os_str())
            });
        Some(match native {
            Some(launcher) => Detected::Claude { launcher, desktop },
            None => Detected::AppOnly(desktop),
        })
    }

    fn claude_desktop(&self) -> Option<PathBuf> {
        if let Some(local) = &self.local
            && local.join(r"Packages\Claude_pzs8sxrjxfjjc").is_dir()
        {
            let alias = local.join(r"Microsoft\WindowsApps\Claude_pzs8sxrjxfjjc\Claude.exe");
            if alias.is_file() {
                return Some(alias);
            }
        }
        self.program_roots()
            .chain(self.local.iter().cloned())
            .map(|root| root.join(r"Claude\Claude.exe"))
            .find(|path| path.is_file())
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

    fn jetbrains(
        &self,
        target: Target,
        executable: &str,
        prefix: &str,
        legacy: &[&str],
    ) -> Option<Detected> {
        let programs = self
            .program_roots()
            .flat_map(|root| [root.join("JetBrains"), root])
            .flat_map(|root| child_folders(&root, prefix));
        let toolbox = self
            .local
            .iter()
            .map(|root| root.join(r"JetBrains\Toolbox\apps"));
        let installations = self
            .jetbrains
            .iter()
            .cloned()
            .chain(programs)
            .chain(
                toolbox
                    .clone()
                    .flat_map(|root| child_folders(&root, prefix)),
            )
            .chain(toolbox.flat_map(|root| {
                legacy.iter().flat_map(move |id| {
                    let product = root.join(id);
                    [product.clone(), product.join("ch-0"), product.join("ch-1")]
                        .into_iter()
                        .flat_map(|channel| child_folders(&channel, ""))
                })
            }));
        app_path(executable)
            .into_iter()
            .chain(self.path.iter().map(|root| root.join(executable)))
            .chain(installations.map(|root| root.join("bin").join(executable)))
            .find(|path| {
                path.is_file()
                    && match target {
                        Target::Idea | Target::IdeaOss => idea_edition(path) == target,
                        _ => true,
                    }
            })
            .map(Detected::Executable)
    }
}

// Both editions use bin\idea64.exe, including Toolbox installations.
fn idea_edition(executable: &Path) -> Target {
    let Some(root) = executable.parent().and_then(Path::parent) else {
        return Target::Idea;
    };
    if let Ok(data) = fs::read(root.join("product-info.json"))
        && let Ok(info) = serde_json::from_slice::<serde_json::Value>(&data)
    {
        match info["productCode"].as_str() {
            Some("IC") => return Target::IdeaOss,
            Some("IU") => return Target::Idea,
            _ => {}
        }
    }
    let name = root
        .file_name()
        .unwrap_or_default()
        .to_string_lossy()
        .to_ascii_lowercase();
    if name.contains("idea oss")
        || name.contains("idea open source")
        || name.contains("idea community")
    {
        Target::IdeaOss
    } else {
        Target::Idea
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

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn project_app_idea_editions_follow_product_code_in_custom_install_locations() {
        let root = env::temp_dir().join(format!("cart-idea-{}", std::process::id()));
        fs::create_dir(&root).unwrap();
        for (dir, code, edition) in [
            ("first", "IC", Target::IdeaOss),
            ("second", "IU", Target::Idea),
        ] {
            let install = root.join(dir);
            fs::create_dir(&install).unwrap();
            fs::write(
                install.join("product-info.json"),
                format!(r#"{{"productCode":"{code}"}}"#),
            )
            .unwrap();
            assert_eq!(idea_edition(&install.join(r"bin\idea64.exe")), edition);
        }
        fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn project_app_claude_requires_desktop_even_when_cli_is_on_path() {
        let root = env::temp_dir().join(format!("cart-claude-{}", std::process::id()));
        let cli = root.join(r".local\bin\claude.exe");
        let desktop = root.join(r"Claude\Claude.exe");
        fs::create_dir(&root).unwrap();
        fs::create_dir_all(cli.parent().unwrap()).unwrap();
        fs::create_dir_all(desktop.parent().unwrap()).unwrap();
        let roots = Roots {
            jetbrains: Vec::new(),
            local: Some(root.clone()),
            profile: Some(root.clone()),
            program_files: Vec::new(),
            path: vec![
                cli.parent().unwrap().into(),
                desktop.parent().unwrap().into(),
            ],
        };
        fs::write(&cli, []).unwrap();
        let cli_only = roots.claude();
        fs::write(&desktop, []).unwrap();
        let both = roots.claude();
        fs::remove_file(&cli).unwrap();
        let desktop_only = roots.claude();
        fs::remove_dir_all(root).unwrap();
        assert_eq!(cli_only, None);
        assert_eq!(
            both,
            Some(Detected::Claude {
                launcher: cli,
                desktop: desktop.clone()
            })
        );
        assert_eq!(desktop_only, Some(Detected::AppOnly(desktop)));
    }
}
