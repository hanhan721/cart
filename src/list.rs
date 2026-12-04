use crate::messages::choose;
use crate::tools::{self, Installation, Inventory};
use crate::{
    Project, ProjectSelection, Result, discover, display_error, install_root, project_selection,
};
use std::collections::BTreeMap;
use std::env;
use std::io::{self, IsTerminal, Write};
use std::path::{Path, PathBuf};
use unicode_width::{UnicodeWidthChar, UnicodeWidthStr};

#[derive(Default)]
struct Options {
    tool: Option<String>,
    global: bool,
    details: bool,
    plain: bool,
}

impl Options {
    fn parse(args: &[&str]) -> Result<Self> {
        let mut options = Self::default();
        for &arg in args {
            match arg {
                "-g" if !options.global => options.global = true,
                "--details" if !options.details => options.details = true,
                "--plain" if !options.plain => options.plain = true,
                name if !name.starts_with('-') && options.tool.is_none() => {
                    options.tool = Some(tools::tool_name(name).ok_or_else(list_usage)?)
                }
                _ => return Err(list_usage().into()),
            }
        }
        if options.plain && (options.global || options.details) {
            return Err(list_usage().into());
        }
        Ok(options)
    }

    fn includes(&self, tool: &str) -> bool {
        self.tool.as_deref().is_none_or(|name| name == tool)
    }
}

fn list_usage() -> &'static str {
    choose(
        "Usage: cart list [-g] [tool] [--details] or cart list [tool] --plain",
        "用法：cart list [-g] [工具] [--details] 或 cart list [工具] --plain",
    )
}

type CachedProjects = Vec<(PathBuf, Project)>;
type References<'a> = BTreeMap<Option<&'a str>, Vec<&'a Path>>;

#[derive(Default)]
struct GlobalRow<'a> {
    version: Option<&'a str>,
    install: Option<&'a Installation>,
    selection: Option<&'a GlobalSelection>,
    references: Vec<&'a Path>,
}

struct GlobalSelection {
    bin: String,
    version: Option<String>,
    installation: Option<Installation>,
    in_inventory: bool,
}

type Globals = BTreeMap<String, GlobalSelection>;

#[cfg(windows)]
fn global_selections(installed: &Inventory, options: &Options) -> Result<Globals> {
    use crate::user_env;
    let mut globals = Globals::new();
    for (tool, bin) in user_env::list_selections()? {
        if !options.includes(&tool) {
            continue;
        }
        let local = installed.get(&tool).and_then(|versions| {
            versions.iter().find(|(_, install)| {
                install
                    .exe
                    .parent()
                    .and_then(Path::to_str)
                    .is_some_and(|path| user_env::same_path(path, &bin))
            })
        });
        let (version, installation) = if let Some((version, install)) = local {
            (
                Some(version.clone()),
                install.exe.is_file().then(|| install.clone()),
            )
        } else {
            let installation = user_env::installation_at_bin(&tool, &bin).ok();
            let version = installation
                .as_ref()
                .and_then(|install| install.home.file_name()?.to_str())
                .or_else(|| {
                    user_env::selection_homes(&tool, &bin)
                        .next()
                        .map(|(_, version)| version)
                })
                .map(str::to_owned);
            (version, installation)
        };
        globals.insert(
            tool,
            GlobalSelection {
                bin,
                version,
                installation,
                in_inventory: local.is_some(),
            },
        );
    }
    Ok(globals)
}

#[cfg(not(windows))]
fn global_selections(_: &Inventory, _: &Options) -> Result<Globals> {
    Ok(Globals::new())
}

#[cfg(windows)]
fn cached_projects() -> Option<CachedProjects> {
    crate::daemon::list_projects().ok().flatten()
}

#[cfg(not(windows))]
fn cached_projects() -> Option<CachedProjects> {
    None
}

pub fn run(args: &[&str]) -> Result<()> {
    let options = Options::parse(args)?;
    let installed = discover(&install_root()?)?;
    let stdout = io::stdout();
    let mut output = stdout.lock();
    if options.plain {
        if let Some(tool) = options.tool.as_deref() {
            tools::versions(&installed, tool)?;
        }
        return write_plain(&mut output, &options, &installed);
    }
    let console = output
        .is_terminal()
        .then(|| console_layout(env::var_os("NO_COLOR").is_none()));
    let mut report = Report {
        output,
        width: console.as_ref().map(|console| console.width),
        color: console.as_ref().is_some_and(|console| console.color),
        details: options.details,
    };
    let globals = global_selections(&installed, &options).unwrap_or_else(|error| {
        eprintln!(
            "{} {}",
            choose(
                "Cannot read user global selections.",
                "无法读取用户全局选择。"
            ),
            display_error(error.as_ref())
        );
        Globals::new()
    });
    if options.global {
        let projects = cached_projects();
        return report.global(&options, &installed, &globals, projects.as_deref());
    }
    let directory = env::current_dir()?;
    let selection = project_selection(&directory, options.tool.as_deref());
    let (selection, globals) = match &selection {
        Ok(selection) => (Some(selection), Some(&globals)),
        Err(error) => {
            eprintln!("{}", display_error(error.as_ref()));
            (None, None)
        }
    };
    if let Some(tool) = options.tool.as_deref()
        && !selection.is_some_and(|selection| selection.contains_key(tool))
        && !globals.is_some_and(|globals| globals.contains_key(tool))
    {
        tools::versions(&installed, tool)?;
    }
    report.current(&options, &installed, &directory, selection, globals)
}

fn write_plain(output: &mut impl Write, options: &Options, installed: &Inventory) -> Result<()> {
    for (tool, versions) in installed.iter().filter(|(tool, _)| options.includes(tool)) {
        let mut entries: Vec<_> = versions.iter().collect();
        entries.sort_by_key(|(version, _)| tools::version_parts(version));
        for (version, entry) in entries {
            writeln!(output, "{tool}@{version}\t{}", entry.home.display())?;
        }
    }
    Ok(())
}

struct Report<W> {
    output: W,
    width: Option<usize>,
    color: bool,
    details: bool,
}

impl<W: Write> Report<W> {
    fn current(
        &mut self,
        options: &Options,
        installed: &Inventory,
        directory: &Path,
        selection: Option<&ProjectSelection>,
        globals: Option<&Globals>,
    ) -> Result<()> {
        let mut projects: BTreeMap<&Path, Vec<_>> = BTreeMap::new();
        let mut active = BTreeMap::new();
        let globals = globals
            .into_iter()
            .flatten()
            .filter(|(tool, _)| !selection.is_some_and(|entries| entries.contains_key(*tool)))
            .collect::<Vec<_>>();
        for (tool, (version, file)) in selection.into_iter().flatten() {
            projects
                .entry(file)
                .or_default()
                .push((tool, version.as_deref()));
        }
        writeln!(
            self.output,
            "{}",
            choose("Current selections", "当前位置的选择")
        )?;
        if selection.is_none() {
            writeln!(
                self.output,
                "  {}",
                choose("Project selections unavailable", "项目选择不可用")
            )?;
        } else if projects.is_empty() && globals.is_empty() {
            writeln!(self.output, "  {}", choose("No selections", "暂无选择"))?;
        }
        for ancestor in directory.ancestors() {
            let file = ancestor.join("cart.toml");
            let Some(tools) = projects.remove(file.as_path()) else {
                continue;
            };
            let label = if ancestor == directory {
                choose("Current project", "当前项目")
            } else {
                choose("Parent project", "父级项目")
            };
            self.path_line(&format!("  {label}  "), &file.display().to_string())?;
            for (tool, version) in tools {
                let install = version.and_then(|version| installed.get(tool)?.get(version));
                let issue = if version.is_none() {
                    Some(choose("Invalid version configuration", "版本配置无效"))
                } else {
                    install_issue(install)
                };
                self.selection_line("    ", tool, version, issue)?;
                if let (Some(install), None) = (install, issue) {
                    active.insert(tool.as_str(), version);
                    self.install_details("      ", install, false)?;
                }
            }
        }
        if !globals.is_empty() {
            writeln!(self.output, "  {}", global_label())?;
            for (tool, global) in globals {
                self.selection_line(
                    "    ",
                    tool,
                    global.version.as_deref(),
                    global_issue(global),
                )?;
                if global.in_inventory && global.installation.is_some() {
                    active.insert(tool.as_str(), global.version.as_deref());
                }
                self.global_details("      ", global)?;
            }
        }
        let mut heading = false;
        for (tool, versions) in installed.iter().filter(|(tool, _)| options.includes(tool)) {
            let mut versions: Vec<_> = versions
                .iter()
                .filter(|(version, _)| active.get(tool.as_str()) != Some(&Some(version.as_str())))
                .collect();
            if versions.is_empty() {
                continue;
            }
            if !heading {
                writeln!(
                    self.output,
                    "\n{}",
                    choose("Other installed versions", "其余已安装")
                )?;
                heading = true;
            }
            versions.sort_by_key(|(version, _)| tools::version_parts(version));
            if self.details {
                for (version, install) in versions {
                    writeln!(self.output, "  {tool}@{version}")?;
                    self.install_details("    ", install, false)?;
                }
            } else {
                self.version_line(
                    tool,
                    versions.into_iter().map(|(version, _)| version.as_str()),
                )?;
            }
        }
        Ok(())
    }

    fn version_line<'a>(
        &mut self,
        tool: &str,
        versions: impl Iterator<Item = &'a str>,
    ) -> io::Result<()> {
        let indent = format!("  {tool}  ");
        let continuation = " ".repeat(indent.width());
        write!(self.output, "{indent}")?;
        let mut width = indent.width();
        for version in versions {
            if width > indent.width() {
                if self
                    .width
                    .is_some_and(|limit| width + 2 + version.width() > limit)
                {
                    write!(self.output, "\n{continuation}")?;
                    width = indent.width();
                } else {
                    write!(self.output, "  ")?;
                    width += 2;
                }
            }
            write!(self.output, "{version}")?;
            width += version.width();
        }
        writeln!(self.output)
    }

    fn selection_line(
        &mut self,
        indent: &str,
        tool: &str,
        version: Option<&str>,
        issue: Option<&str>,
    ) -> io::Result<()> {
        let target = target(tool, version);
        if let Some(issue) = issue {
            writeln!(
                self.output,
                "{indent}{target}  {}",
                paint(self.color, "33", issue)
            )
        } else {
            writeln!(self.output, "{indent}{}", paint(self.color, "32", &target))
        }
    }

    fn path_line(&mut self, prefix: &str, path: &str) -> io::Result<()> {
        let path = visible(path);
        let indent;
        let prefix = if !self.details && self.width.is_some_and(|width| prefix.width() > width / 2)
        {
            writeln!(self.output, "{}", prefix.trim_end())?;
            indent = format!("{}  ", " ".repeat(prefix.len() - prefix.trim_start().len()));
            &indent
        } else {
            prefix
        };
        let path = match self.width {
            Some(width) if !self.details => {
                shorten_path(&path, width.saturating_sub(prefix.width()))
            }
            _ => path,
        };
        writeln!(self.output, "{prefix}{path}")
    }

    fn install_details(
        &mut self,
        indent: &str,
        install: &Installation,
        global: bool,
    ) -> Result<()> {
        if !self.details {
            return Ok(());
        }
        self.path_line(
            &format!("{indent}{}  ", choose("Install directory", "安装目录")),
            &install.home.display().to_string(),
        )?;
        if let Some(bin) = install.exe.parent() {
            self.path_line(&format!("{indent}bin  "), &bin.display().to_string())?;
        }
        #[cfg(windows)]
        if global {
            match crate::user_env::list_home_values(&install.home_env) {
                Ok(values) => {
                    for (name, value) in values {
                        writeln!(
                            self.output,
                            "{indent}{name}={}",
                            visible(value.as_deref().unwrap_or(choose("(unset)", "（未设置）")))
                        )?;
                    }
                }
                Err(error) => {
                    writeln!(
                        self.output,
                        "{indent}{} {}",
                        choose("Cannot read user environment.", "无法读取用户环境变量。"),
                        display_error(error.as_ref())
                    )?;
                }
            }
            return Ok(());
        }
        #[cfg(not(windows))]
        let _ = global;
        for name in &install.home_env {
            self.path_line(
                &format!("{indent}{name}="),
                &install.home.display().to_string(),
            )?;
        }
        Ok(())
    }

    fn global_details(&mut self, indent: &str, global: &GlobalSelection) -> Result<()> {
        if let Some(install) = &global.installation {
            self.install_details(indent, install, true)
        } else {
            self.path_line(indent, &global.bin)?;
            Ok(())
        }
    }

    fn global(
        &mut self,
        options: &Options,
        installed: &Inventory,
        globals: &Globals,
        projects: Option<&[(PathBuf, Project)]>,
    ) -> Result<()> {
        let mut references: BTreeMap<&str, References<'_>> = BTreeMap::new();
        for (path, config) in projects.into_iter().flatten() {
            for (tool, version) in config.iter().filter(|(tool, _)| options.includes(tool)) {
                references
                    .entry(tool)
                    .or_default()
                    .entry(version.as_deref())
                    .or_default()
                    .push(path);
            }
        }
        if let Some(tool) = options.tool.as_deref()
            && !references.contains_key(tool)
            && !globals.contains_key(tool)
        {
            tools::versions(installed, tool)?;
        }
        if projects.is_none() {
            writeln!(
                self.output,
                "{}\n",
                choose("Project reference cache unavailable", "项目引用缓存不可用")
            )?;
        }
        let mut tools: Vec<&str> = installed
            .keys()
            .chain(globals.keys())
            .map(String::as_str)
            .chain(references.keys().copied())
            .filter(|tool| options.includes(tool))
            .collect();
        tools.sort_unstable();
        tools.dedup();
        let mut displayed = false;
        for tool in tools {
            let mut rows: BTreeMap<_, GlobalRow<'_>> = BTreeMap::new();
            if let Some(versions) = installed.get(tool) {
                for (version, install) in versions {
                    rows.insert(
                        (Some(version.as_str()), false),
                        GlobalRow {
                            version: Some(version),
                            install: Some(install),
                            ..GlobalRow::default()
                        },
                    );
                }
            }
            for (version, mut paths) in references.remove(tool).into_iter().flatten() {
                paths.sort_unstable();
                rows.entry((version, false))
                    .or_insert_with(|| GlobalRow {
                        version,
                        ..GlobalRow::default()
                    })
                    .references = paths;
            }
            if let Some(selection) = globals.get(tool) {
                let version = selection.version.as_deref();
                let key = (version, !selection.in_inventory);
                rows.entry(key)
                    .or_insert_with(|| GlobalRow {
                        version,
                        ..GlobalRow::default()
                    })
                    .selection = Some(selection);
            }
            if rows.is_empty() {
                continue;
            }
            if displayed {
                writeln!(self.output)?;
            }
            displayed = true;
            let mut rows: Vec<_> = rows.into_values().collect();
            rows.sort_by_cached_key(|row| row.version.and_then(tools::version_parts));
            self.global_rows(tool, rows, projects.is_some())?;
        }
        if !displayed {
            writeln!(
                self.output,
                "{}",
                choose(
                    "No installed versions or selections",
                    "暂无已安装版本或选择"
                )
            )?;
        }
        Ok(())
    }

    fn global_rows(
        &mut self,
        tool: &str,
        rows: Vec<GlobalRow<'_>>,
        cache_available: bool,
    ) -> Result<()> {
        let headers = [
            choose("Version", "版本"),
            global_label(),
            choose("Cached references", "缓存引用"),
        ];
        let mut widths = headers.map(UnicodeWidthStr::width);
        let rows: Vec<_> = rows
            .into_iter()
            .map(|row| {
                let version = row.version.unwrap_or("—");
                let selected = match row.selection {
                    Some(selection) if selection.installation.is_none() => {
                        choose("Unavailable", "选择悬空")
                    }
                    Some(selection) if !selection.in_inventory => {
                        choose("Other install root", "其他安装目录")
                    }
                    Some(_) => choose("Selected", "已选中"),
                    None => "—",
                };
                let count = row.references.len();
                let references = if count > 0 {
                    if crate::chinese() {
                        format!("{count} 个项目")
                    } else {
                        format!("{count}")
                    }
                } else if cache_available {
                    choose("No known references", "暂无已知引用").to_owned()
                } else {
                    "—".to_owned()
                };
                for (width, value) in widths.iter_mut().zip([version, selected, &references]) {
                    *width = (*width).max(value.width());
                }
                (row, version, selected, references)
            })
            .collect();
        let table = self
            .width
            .is_none_or(|width| widths.iter().sum::<usize>() + 6 <= width);
        if table {
            writeln!(self.output, "{tool}")?;
            self.table_line(&widths, headers, false, None)?;
        }
        for (row, version, selected, references) in rows {
            let issue = if row.references.is_empty() {
                None
            } else if row.version.is_none() {
                Some(choose("Invalid version configuration", "版本配置无效"))
            } else {
                install_issue(row.install)
            };
            let state_color = row.selection.map(|selection| {
                if selection.installation.is_some() {
                    "32"
                } else {
                    "33"
                }
            });
            if table {
                self.table_line(
                    &widths,
                    [version, selected, &references],
                    issue.is_some(),
                    state_color,
                )?;
            } else {
                writeln!(
                    self.output,
                    "{}",
                    paint(
                        self.color && issue.is_some(),
                        "33",
                        &target(tool, row.version)
                    )
                )?;
                if let Some(code) = state_color {
                    writeln!(
                        self.output,
                        "  {}  {}",
                        global_label(),
                        paint(self.color, code, selected)
                    )?;
                }
                if cache_available {
                    writeln!(self.output, "  {}  {references}", headers[2])?;
                }
            }
            if let Some(issue) = issue {
                writeln!(self.output, "    {}", paint(self.color, "33", issue))?;
            }
            for path in row.references {
                self.path_line("    ", &path.display().to_string())?;
            }
            if let Some(selection) = row.selection {
                self.global_details("    ", selection)?;
            } else if let Some(install) = row.install {
                self.install_details("    ", install, false)?;
            }
        }
        Ok(())
    }

    fn table_line(
        &mut self,
        widths: &[usize; 3],
        cells: [&str; 3],
        warning: bool,
        selection: Option<&str>,
    ) -> io::Result<()> {
        let [version, state, references] = cells;
        writeln!(
            self.output,
            "  {}{:v_pad$}  {}{:s_pad$}  {references}",
            paint(self.color && warning, "33", version),
            "",
            paint(
                self.color && selection.is_some(),
                selection.unwrap_or(""),
                state
            ),
            "",
            v_pad = widths[0] - version.width(),
            s_pad = widths[1] - state.width(),
        )
    }
}

fn target(tool: &str, version: Option<&str>) -> String {
    version.map_or_else(|| tool.to_owned(), |version| format!("{tool}@{version}"))
}

fn install_issue(install: Option<&Installation>) -> Option<&'static str> {
    match install {
        None => Some(choose("Not installed", "未安装")),
        Some(install) if !install.exe.is_file() => {
            Some(choose("Executable missing", "找不到可执行文件"))
        }
        Some(_) => None,
    }
}

fn global_issue(selection: &GlobalSelection) -> Option<&'static str> {
    selection
        .installation
        .is_none()
        .then(|| choose("Global selection unavailable", "全局选择悬空"))
}

fn global_label() -> &'static str {
    choose("User global", "用户全局")
}

fn paint(color: bool, code: &str, text: &str) -> String {
    if color {
        format!("\x1b[{code}m{text}\x1b[0m")
    } else {
        text.into()
    }
}

fn visible(text: &str) -> String {
    let mut safe = String::with_capacity(text.len());
    for character in text.chars() {
        if character.is_control() {
            safe.extend(character.escape_default());
        } else {
            safe.push(character);
        }
    }
    safe
}

fn shorten_path(path: &str, limit: usize) -> String {
    if path.width() <= limit {
        return path.into();
    }
    if limit < 2 {
        return "…".into();
    }
    let root_end = if path.starts_with(['\\', '/']) {
        // Keep the start of an absolute or UNC path.
        path.chars()
            .take_while(|&ch| matches!(ch, '\\' | '/'))
            .count()
    } else if path.as_bytes().get(1) == Some(&b':') {
        path.find(['\\', '/']).map_or(2, |index| index + 1)
    } else {
        0
    };
    let prefix_budget = ((limit - 1) / 4).max(root_end).min(limit - 1);
    let mut prefix_width = 0;
    let prefix: String = path
        .chars()
        .take_while(|ch| {
            prefix_width += ch.width().unwrap_or(0);
            prefix_width <= prefix_budget
        })
        .collect();
    let mut remaining = limit - 1 - prefix.width();
    let mut suffix_start = path.len();
    for (index, ch) in path.char_indices().rev() {
        let width = ch.width().unwrap_or(0);
        if width > remaining {
            break;
        }
        remaining -= width;
        suffix_start = index;
    }
    let prefix = prefix
        .rfind(['\\', '/'])
        .map_or(prefix.as_str(), |end| &prefix[..=end]);
    let suffix = &path[suffix_start..];
    // Prefer whole trailing components when both the directory and filename fit.
    let suffix = suffix.find(['\\', '/']).map_or(suffix, |start| {
        if suffix[start + 1..].contains(['\\', '/']) {
            &suffix[start..]
        } else {
            suffix
        }
    });
    format!("{prefix}…{suffix}")
}

struct Console {
    width: usize,
    color: bool,
    #[cfg(windows)]
    original_mode: Option<(std::os::windows::io::RawHandle, u32)>,
}

#[cfg(windows)]
#[link(name = "kernel32")]
unsafe extern "system" {
    fn SetConsoleMode(handle: std::os::windows::io::RawHandle, mode: u32) -> i32;
}

#[cfg(windows)]
impl Drop for Console {
    fn drop(&mut self) {
        if let Some((handle, mode)) = self.original_mode {
            unsafe { SetConsoleMode(handle, mode) };
        }
    }
}

#[cfg(windows)]
fn console_layout(want_color: bool) -> Console {
    use std::os::windows::io::AsRawHandle;

    #[repr(C)]
    struct BufferInfo {
        size: [i16; 2],
        cursor: [i16; 2],
        attributes: u16,
        window: [i16; 4],
        maximum: [i16; 2],
    }

    #[link(name = "kernel32")]
    unsafe extern "system" {
        fn GetConsoleScreenBufferInfo(
            handle: std::os::windows::io::RawHandle,
            info: *mut BufferInfo,
        ) -> i32;
        fn GetConsoleMode(handle: std::os::windows::io::RawHandle, mode: *mut u32) -> i32;
    }

    const ENABLE_VIRTUAL_TERMINAL_PROCESSING: u32 = 0x0004;
    let handle = io::stdout().as_raw_handle();
    let mut info = std::mem::MaybeUninit::uninit();
    let width = if unsafe { GetConsoleScreenBufferInfo(handle, info.as_mut_ptr()) } != 0 {
        let [left, _, right, _] = unsafe { info.assume_init() }.window;
        (i32::from(right) - i32::from(left) + 1).max(1) as usize
    } else {
        80
    };
    let mut console = Console {
        width,
        color: false,
        original_mode: None,
    };
    let mut mode = 0;
    if want_color && unsafe { GetConsoleMode(handle, &mut mode) } != 0 {
        if mode & ENABLE_VIRTUAL_TERMINAL_PROCESSING != 0 {
            console.color = true;
        } else if unsafe { SetConsoleMode(handle, mode | ENABLE_VIRTUAL_TERMINAL_PROCESSING) } != 0
        {
            console.original_mode = Some((handle, mode));
            console.color = true;
        }
    }
    console
}

#[cfg(not(windows))]
fn console_layout(want_color: bool) -> Console {
    Console {
        width: 80,
        color: want_color && env::var_os("TERM").is_some_and(|term| term != "dumb"),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::fs;

    fn report(width: Option<usize>) -> Report<Vec<u8>> {
        Report {
            output: Vec::new(),
            width,
            color: false,
            details: false,
        }
    }

    #[test]
    fn list_preserves_end_of_long_paths_and_column_width() {
        let path = r"D:\work\很长的文件夹\nested-project\账单服务\cart.toml";
        let shortened = shorten_path(path, 28);
        assert!(shortened.starts_with(r"D:\"));
        assert!(shortened.contains('…'));
        assert!(shortened.ends_with(r"账单服务\cart.toml"));
        assert!(shortened.width() <= 28);
        assert_eq!(shorten_path("cart.toml", 9), "cart.toml");
        assert_eq!(
            shorten_path(r"D:\work\long-prefix-directory\billing\cart.toml", 32),
            r"D:\…\billing\cart.toml",
        );
        for width in [None, Some(12)] {
            let mut report = report(width);
            report.details = width.is_some();
            report.path_line("    ", path).unwrap();
            assert_eq!(
                String::from_utf8(report.output).unwrap(),
                format!("    {path}\n")
            );
        }
    }

    #[test]
    fn list_current_groups_sources_and_does_not_fall_back_for_a_missing_project_version() {
        let root = Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("target")
            .join(format!("test-list-current-{}", std::process::id()));
        let child = root.join("child");
        fs::create_dir_all(&child).unwrap();
        let parent_config = root.join("cart.toml");
        let child_config = child.join("cart.toml");
        fs::write(
            &parent_config,
            "[tools]\njava = { version = '21' }\ngo = { version = '1.24' }\n",
        )
        .unwrap();
        fs::write(&child_config, "[tools]\njava = { version = '99' }\n").unwrap();
        let mut selection = project_selection(&child, None).unwrap();
        selection.retain(|_, (_, file)| file.starts_with(&root));
        fs::remove_file(&child_config).unwrap();
        fs::remove_file(&parent_config).unwrap();
        fs::remove_dir(&child).unwrap();
        fs::remove_dir(&root).unwrap();
        let globals = Globals::from([
            (
                "java".into(),
                GlobalSelection {
                    bin: "java-bin".into(),
                    version: Some("21".into()),
                    installation: None,
                    in_inventory: false,
                },
            ),
            (
                "node".into(),
                GlobalSelection {
                    bin: "node-bin".into(),
                    version: Some("22".into()),
                    installation: None,
                    in_inventory: false,
                },
            ),
        ]);
        let mut report = report(None);
        report
            .current(
                &Options::default(),
                &Inventory::new(),
                &child,
                Some(&selection),
                Some(&globals),
            )
            .unwrap();
        let output = String::from_utf8(report.output).unwrap();
        let current = output.find("Current project").unwrap();
        let parent = output.find("Parent project").unwrap();
        let global = output.find("User global").unwrap();
        assert!(output[current..parent].contains("java@99  Not installed"));
        assert!(output[parent..global].contains("go@1.24  Not installed"));
        assert!(output[global..].contains("node@22  Global selection unavailable"));
    }

    #[test]
    fn list_global_renders_snapshot_only_and_filters_tools() {
        let projects = vec![(
            PathBuf::from(r"D:\work\long-project-directory\billing-api\cart.toml"),
            Project::from([
                ("java".into(), Some("21".into())),
                ("node".into(), Some("22".into())),
            ]),
        )];
        let options = Options::parse(&["java", "-g"]).unwrap();
        assert!(options.global);
        assert!(Options::parse(&["--plain", "-g"]).is_err());
        let mut report = report(Some(30));
        report
            .global(
                &options,
                &Inventory::new(),
                &Globals::new(),
                Some(&projects),
            )
            .unwrap();
        let output = String::from_utf8(report.output).unwrap();
        assert!(output.contains("java@21"));
        assert!(output.contains("Not installed"));
        assert!(output.contains('…'));
    }

    #[test]
    fn list_distinguishes_an_empty_cache_from_an_unavailable_cache_and_keeps_plain_output() {
        let install = Installation {
            home: PathBuf::from("java/21"),
            exe: PathBuf::from("java/21/bin/java.exe"),
            home_env: vec!["JAVA_HOME".into()],
            version_args: Vec::new(),
        };
        let inventory =
            Inventory::from([("java".into(), BTreeMap::from([("21".into(), install)]))]);
        let options = Options::parse(&["-g", "java"]).unwrap();
        for (projects, expected) in [
            (None, "Project reference cache unavailable"),
            (Some([].as_slice()), "No known references"),
        ] {
            let mut report = report(None);
            report
                .global(&options, &inventory, &Globals::new(), projects)
                .unwrap();
            let output = String::from_utf8(report.output).unwrap();
            assert!(output.contains(expected));
        }
        let mut output = Vec::new();
        write_plain(
            &mut output,
            &Options::parse(&["java", "--plain"]).unwrap(),
            &inventory,
        )
        .unwrap();
        assert_eq!(String::from_utf8(output).unwrap(), "java@21\tjava/21\n");
    }
}
