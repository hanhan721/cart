use crate::messages::chinese;
use crate::tools::{self, Installation};
use crate::{Result, discover, install_root, project_selection, project_version};
use std::env;
use std::io::{self, Read};
use std::process::{Command, Stdio};
use std::sync::mpsc::{self, Receiver};
use std::thread;
use std::time::{Duration, Instant};

const TIMEOUT: Duration = Duration::from_secs(5);
const MAX_OUTPUT: u64 = 64 * 1024;

pub fn run(target: Option<&str>) -> Result<()> {
    let selection = if let Some(target) = target {
        let (tool, version) = tools::request(target)?;
        vec![(tool, Some(version.to_owned()), None)]
    } else {
        project_selection(&env::current_dir()?, None)?
            .into_iter()
            .map(|(tool, (version, file))| (tool, version, Some(file)))
            .collect()
    };
    if selection.is_empty() {
        return Err(crate::choose(
            "No tool versions are configured. Run cart doctor <tool>@<version>.",
            "当前项目未配置工具版本。请运行 cart doctor 工具@版本。",
        )
        .into());
    }
    let root = install_root()?;
    let installed = discover(&root)?;
    let project_java = if let [(tool, _, None)] = selection.as_slice()
        && matches!(tool.as_str(), "maven" | "gradle")
    {
        project_selection(&env::current_dir()?, Some("java"))?
            .remove("java")
            .map(|(version, file)| {
                let version = project_version("java", version.as_deref(), &file)?;
                tools::exact(&installed, "java", version)
            })
            .transpose()?
    } else {
        selection
            .iter()
            .find(|(tool, _, file)| tool == "java" && file.is_some())
            .and_then(|(_, version, _)| version.as_deref())
            .and_then(|version| tools::exact(&installed, "java", version).ok())
    };
    let mut failed = false;
    for (tool, version, file) in selection {
        let result = (|| -> Result<bool> {
            let version = if let Some(file) = &file {
                project_version(&tool, version.as_deref(), file)?
            } else {
                version.as_deref().expect("explicit version")
            };
            let install = tools::exact(&installed, &tool, version)?;
            let java = if matches!(tool.as_str(), "maven" | "gradle") {
                project_java
            } else {
                None
            };
            let result = report(&tool, version, install, java);
            #[cfg(windows)]
            crate::downloads::report_archive(&root, &tool, version, &install.home);
            result
        })();
        match result {
            Ok(matches) => failed |= !matches,
            Err(error) => {
                eprintln!("{tool}: {}", crate::display_error(error.as_ref()));
                failed = true;
            }
        }
    }
    if failed {
        Err(crate::choose("Tool diagnostics failed", "工具诊断未通过。").into())
    } else {
        Ok(())
    }
}

fn report(
    tool: &str,
    version: &str,
    install: &Installation,
    java: Option<&Installation>,
) -> Result<bool> {
    println!("{tool}@{version}\t{}", install.exe.display());
    let actual = detect_version(tool, version, install, false, java)?;
    let matches = versions_match(tool, version, &actual);
    if chinese() {
        println!(
            "目录版本 {version}，程序版本 {actual}{}",
            if matches {
                "。"
            } else {
                "，版本不一致。"
            }
        );
    } else {
        println!(
            "Directory version {version}, executable version {actual}{}",
            if matches { "" } else { " (mismatch)" }
        );
    }
    Ok(matches)
}

#[cfg(windows)]
pub(crate) fn verify(
    tool: &str,
    version: &str,
    install: &Installation,
    hide_window: bool,
) -> Result<()> {
    let actual = detect_version(tool, version, install, hide_window, None)?;
    if versions_match(tool, version, &actual) {
        return Ok(());
    }
    Err(if chinese() {
        format!("预期 {tool} {version}，程序自报版本 {actual}")
    } else {
        format!("Expected {tool} {version}, executable reported {actual}")
    }
    .into())
}

fn versions_match(tool: &str, expected: &str, actual: &str) -> bool {
    expected == actual
        || (tool == "go"
            && actual.split('.').count() < 3
            && tools::version_parts(actual).is_some_and(|mut parts| {
                parts.resize(3, 0);
                tools::version_parts(expected) == Some(parts)
            }))
        || (tool == "java"
            && expected.split('.').count() > 1
            && expected.trim_end_matches(".0") == actual.trim_end_matches(".0")
            && actual != "0")
}

fn detect_version(
    tool: &str,
    expected: &str,
    install: &Installation,
    hide_window: bool,
    java: Option<&Installation>,
) -> Result<String> {
    let legacy_args =
        tool == "java" && expected.starts_with("8.") && install.version_args == ["--version"];
    let (stdout, stderr) = probe(tool, install, legacy_args, hide_window, java)?;
    let read_version = |output: &str| {
        (tool == "java")
            .then(|| legacy_java_version(output))
            .flatten()
            .or_else(|| reported_version(output).map(str::to_owned))
    };
    read_version(&stdout)
        .or_else(|| read_version(&stderr))
        .ok_or_else(|| {
            let output = format!("{stdout}\n{stderr}");
            if chinese() {
                format!("无法从程序输出识别版本：{}", output.trim())
            } else {
                format!(
                    "Could not identify a version in the executable output: {}",
                    output.trim()
                )
            }
            .into()
        })
}

fn legacy_java_version(output: &str) -> Option<String> {
    let mut words = output.split_whitespace();
    if !matches!(words.next()?, "openjdk" | "java") || words.next()? != "version" {
        return None;
    }
    let update = words.next()?.trim_matches('"').strip_prefix("1.8.0_")?;
    Some(format!("8.0.{}", update.parse::<u32>().ok()?))
}

fn reported_version(output: &str) -> Option<&str> {
    for line in output.lines().filter(|line| !line.trim().is_empty()) {
        let mut words = line.split_whitespace();
        let first = words.next()?;
        if let Some(version) = clean_version(first) {
            return Some(version);
        }
        if matches!(
            first.to_ascii_lowercase().as_str(),
            "openjdk" | "java" | "go" | "python" | "gradle"
        ) {
            let second = words.next().unwrap_or_default();
            let candidate = if second == "version" {
                words.next().unwrap_or_default()
            } else {
                second
            };
            if let Some(version) = clean_version(candidate) {
                return Some(version);
            }
        }
    }
    let first_line = output.lines().find(|line| !line.trim().is_empty())?;
    let mut versions = first_line.split_whitespace().filter_map(clean_version);
    let version = versions.next()?;
    versions.next().is_none().then_some(version)
}

fn clean_version(word: &str) -> Option<&str> {
    let word = word.trim_matches(['"', '\'', '(', ')', ',', ':']);
    let word = word
        .strip_prefix("go")
        .or_else(|| word.strip_prefix('v'))
        .unwrap_or(word);
    tools::version_parts(word).map(|_| word)
}

fn probe(
    tool: &str,
    install: &Installation,
    legacy_args: bool,
    _hide_window: bool,
    java: Option<&Installation>,
) -> Result<(String, String)> {
    install.check_exe()?;
    let mut command = Command::new(&install.exe);
    #[cfg(windows)]
    if _hide_window {
        use std::os::windows::process::CommandExt;
        command.creation_flags(0x0800_0000); // CREATE_NO_WINDOW
    }
    if legacy_args {
        command.arg("-version");
    } else {
        command.args(&install.version_args);
    }
    command
        .current_dir(&install.home)
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped());
    if let Some(java) = java {
        java.check_exe()?;
        for name in &java.home_env {
            command.env(name, &java.home);
        }
    }
    for name in &install.home_env {
        command.env(name, &install.home);
    }
    if tool == "go" {
        command.env("GOTOOLCHAIN", "local");
    }
    let mut child = command.spawn()?;
    let deadline = Instant::now() + TIMEOUT;
    let stdout = capture(child.stdout.take().expect("stdout pipe"));
    let stderr = capture(child.stderr.take().expect("stderr pipe"));
    let status = loop {
        match child.try_wait() {
            Ok(Some(status)) => break status,
            Ok(None) if Instant::now() < deadline => thread::sleep(Duration::from_millis(10)),
            result => {
                if child.kill().is_ok() {
                    let _ = child.wait();
                }
                return Err(result.err().unwrap_or_else(timeout).into());
            }
        }
    };
    let stdout = received(stdout, deadline)?;
    let stderr = received(stderr, deadline)?;
    if !status.success() {
        let output = format!("{stdout}\n{stderr}");
        return Err(if chinese() {
            format!("版本命令失败（{status}）：{}", output.trim())
        } else {
            format!("Version command failed ({status}): {}", output.trim())
        }
        .into());
    }
    Ok((stdout, stderr))
}

fn capture(stream: impl Read + Send + 'static) -> Receiver<io::Result<Vec<u8>>> {
    let (send, receive) = mpsc::channel();
    thread::spawn(move || {
        let mut stream = stream.take(MAX_OUTPUT);
        let mut captured = Vec::new();
        let result = stream
            .read_to_end(&mut captured)
            .and_then(|_| io::copy(&mut stream.into_inner(), &mut io::sink()))
            .map(|_| captured);
        let _ = send.send(result);
    });
    receive
}

fn received(output: Receiver<io::Result<Vec<u8>>>, deadline: Instant) -> io::Result<String> {
    let output = output
        .recv_timeout(deadline.saturating_duration_since(Instant::now()))
        .map_err(|_| timeout())??;
    Ok(String::from_utf8_lossy(&output).into_owned())
}

fn timeout() -> io::Error {
    io::Error::new(
        io::ErrorKind::TimedOut,
        crate::choose(
            "Version command timed out after 5 seconds",
            "版本命令执行超过 5 秒。",
        ),
    )
}

#[cfg(test)]
mod tests {
    use super::{legacy_java_version, reported_version, versions_match};

    #[test]
    fn matches_legacy_and_modern_java_release_numbers() {
        assert_eq!(
            legacy_java_version("openjdk version \"1.8.0_382\"\n").as_deref(),
            Some("8.0.382")
        );
        assert!(versions_match("java", "21.0.0", "21"));
        assert!(!versions_match("java", "21", "21.0.2"));
        assert!(!versions_match("java", "21.0.13.1", "21.0.13"));
    }

    #[test]
    fn reads_common_version_command_formats() {
        for (output, expected) in [
            ("v22.14.0", "22.14.0"),
            ("go version go1.24.2 windows/amd64", "1.24.2"),
            ("openjdk 25.0.2 2026-01-20\nbuild 25.0.2+10", "25.0.2"),
            ("openjdk version \"21.0.2\" 2024-01-16", "21.0.2"),
            ("Python 3.13.2", "3.13.2"),
            ("Apache Maven 3.9.9 (a hash)\nJava version: 21.0.2", "3.9.9"),
            ("\n------------------------------------------------------------\nGradle 8.14.3\n------------------------------------------------------------", "8.14.3"),
            ("c++.exe (GCC) 1.1", "1.1"),
        ] {
            assert_eq!(reported_version(output), Some(expected));
        }
        assert_eq!(reported_version("1.2 or 3.4"), Some("1.2"));
        assert_eq!(reported_version("version unknown"), None);
    }
}
