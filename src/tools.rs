use crate::messages::{chinese, choose};
use crate::{Result, parse_project, read_error};
use serde_json::{Value, json};
use std::collections::{BTreeMap, BTreeSet};
use std::fs;
use std::io;
use std::path::{Component, Path, PathBuf};

pub(crate) struct Rule {
    pub(crate) exe: PathBuf,
    version_args: Vec<String>,
    pub(crate) home_env: Vec<String>,
}

impl Rule {
    fn new(exe: &str, version_args: &[&str], home_env: &[&str]) -> Self {
        Self {
            exe: Path::new(exe).components().collect(),
            version_args: version_args.iter().map(|arg| (*arg).to_owned()).collect(),
            home_env: home_env.iter().map(|name| (*name).to_owned()).collect(),
        }
    }

    pub(crate) fn installation(&self, home: PathBuf) -> Installation {
        Installation {
            exe: home.join(&self.exe),
            home,
            home_env: self.home_env.clone(),
            version_args: self.version_args.clone(),
        }
    }
}

#[derive(Clone)]
pub struct Installation {
    pub home: PathBuf,
    pub exe: PathBuf,
    pub home_env: Vec<String>,
    pub version_args: Vec<String>,
}

impl Installation {
    pub fn check_exe(&self) -> Result<()> {
        if !self.exe.is_file() {
            return Err(if chinese() {
                format!("找不到可执行文件“{}”。", self.exe.display())
            } else {
                format!("Executable is missing: {}", self.exe.display())
            }
            .into());
        }
        Ok(())
    }
}

pub type Inventory = BTreeMap<String, BTreeMap<String, Installation>>;

pub fn inventory_data(installed: &Inventory) -> Value {
    let data: BTreeMap<_, _> = installed
        .iter()
        .map(|(tool, versions)| {
            let entries: BTreeMap<_, _> = versions
                .iter()
                .map(|(version, install)| {
                    (
                        version,
                        json!({
                            "home": install.home,
                            "exe": install.exe,
                            "home_env": install.home_env,
                        }),
                    )
                })
                .collect();
            (tool, entries)
        })
        .collect();
    json!(data)
}

pub fn tool_name(name: &str) -> Option<String> {
    let mut bytes = name.bytes();
    if !bytes.next()?.is_ascii_alphanumeric()
        || name.ends_with('.')
        || !bytes.all(|byte| byte.is_ascii_alphanumeric() || b"._+-".contains(&byte))
    {
        return None;
    }
    Some(name.to_ascii_lowercase())
}

pub fn version_parts(version: &str) -> Option<Vec<u32>> {
    let parts: Vec<_> = version
        .split('.')
        .map(str::parse::<u32>)
        .collect::<std::result::Result<_, _>>()
        .ok()?;
    if parts.len() > 4
        || version
            != parts
                .iter()
                .map(u32::to_string)
                .collect::<Vec<_>>()
                .join(".")
    {
        return None;
    }
    Some(parts)
}

pub(crate) fn builtin_rules() -> BTreeMap<String, Rule> {
    BTreeMap::from([
        (
            "java".into(),
            Rule::new("bin/java.exe", &["--version"], &["JAVA_HOME", "JDK_HOME"]),
        ),
        ("node".into(), Rule::new("node.exe", &["--version"], &[])),
        ("go".into(), Rule::new("bin/go.exe", &["version"], &[])),
        (
            "python".into(),
            Rule::new("python.exe", &["--version"], &[]),
        ),
    ])
}

pub(crate) fn rules(root: &Path) -> Result<BTreeMap<String, Rule>> {
    let path = root.join("tools.toml");
    let text = match fs::read_to_string(&path) {
        Ok(text) => text,
        Err(error) if error.kind() == io::ErrorKind::NotFound => return Ok(builtin_rules()),
        Err(error) => return Err(read_error(&path, error).into()),
    };
    rules_text(&path, &text)
}

pub(crate) fn rules_text(path: &Path, text: &str) -> Result<BTreeMap<String, Rule>> {
    let mut rules = builtin_rules();
    let doc = parse_project(path, text)?;
    let Some(tools) = doc.get("tools") else {
        return Ok(rules);
    };
    let tools = tools
        .as_table_like()
        .ok_or_else(|| rule_error("", "tools"))?;
    let mut local_names = BTreeSet::new();
    for (name, item) in tools.iter() {
        let tool = tool_name(name).ok_or_else(|| rule_error(name, "<tool>"))?;
        if !local_names.insert(tool.clone()) {
            return Err(rule_error(name, "<tool>").into());
        }
        let table = item
            .as_table_like()
            .ok_or_else(|| rule_error(name, "<tool>"))?;
        let exe = table
            .get("exe")
            .and_then(toml_edit::Item::as_str)
            .filter(|exe| relative_exe(exe))
            .ok_or_else(|| rule_error(name, "exe"))?;
        let version_args =
            read_strings(table, name, "version_args")?.unwrap_or_else(|| vec!["--version".into()]);
        if version_args.iter().any(|arg| arg.contains('\0')) {
            return Err(rule_error(name, "version_args").into());
        }
        let home_env = read_strings(table, name, "home_env")?.unwrap_or_default();
        let mut env_names = BTreeSet::new();
        for variable in &home_env {
            if !valid_home_env_name(variable) || !env_names.insert(variable.to_uppercase()) {
                return Err(rule_error(name, "home_env").into());
            }
        }
        rules.insert(
            tool,
            Rule {
                exe: Path::new(exe).components().collect(),
                version_args,
                home_env,
            },
        );
    }
    Ok(rules)
}

pub(crate) fn valid_home_env_name(name: &str) -> bool {
    !name.is_empty()
        && !name.contains(['=', '\0'])
        && !name.eq_ignore_ascii_case("PATH")
        && !name.eq_ignore_ascii_case("CART_INSTALL_ROOT")
}

fn relative_exe(exe: &str) -> bool {
    !exe.contains([':', '\0'])
        && !exe.starts_with(['/', '\\'])
        && !exe
            .split(['/', '\\'])
            .any(|part| part != "." && part.ends_with([' ', '.']))
        && Path::new(exe)
            .extension()
            .is_some_and(|ext| ext.eq_ignore_ascii_case("exe"))
        && Path::new(exe)
            .components()
            .all(|part| matches!(part, Component::Normal(_) | Component::CurDir))
}

fn rule_error(tool: &str, key: &str) -> String {
    if chinese() {
        format!("tools.toml 中工具“{tool}”的规则字段“{key}”无效。")
    } else {
        format!("Invalid rule field {key} for {tool} in tools.toml")
    }
}

fn read_strings(
    table: &dyn toml_edit::TableLike,
    tool: &str,
    key: &str,
) -> Result<Option<Vec<String>>> {
    let Some(item) = table.get(key) else {
        return Ok(None);
    };
    let array = item.as_array().ok_or_else(|| rule_error(tool, key))?;
    let values = array
        .iter()
        .map(|value| {
            value
                .as_str()
                .map(str::to_owned)
                .ok_or_else(|| rule_error(tool, key))
        })
        .collect::<std::result::Result<_, _>>()?;
    Ok(Some(values))
}

pub fn discover(root: &Path) -> Result<Inventory> {
    discover_filtered(root, None)
}

#[cfg(windows)]
pub fn discover_tool(root: &Path, tool: &str) -> Result<Inventory> {
    discover_filtered(root, Some(tool))
}

pub(crate) fn check_root(root: &Path) -> Result<()> {
    if !fs::metadata(root)?.is_dir() {
        return Err(choose(
            "CART_INSTALL_ROOT must be a directory",
            "CART_INSTALL_ROOT 必须指向目录。",
        )
        .into());
    }
    Ok(())
}

fn discover_filtered(root: &Path, only: Option<&str>) -> Result<Inventory> {
    check_root(root)?;
    let mut inventory = Inventory::new();
    for (tool, rule) in rules(root)? {
        if only.is_some_and(|name| name != tool) {
            continue;
        }
        let dir = root.join(&tool);
        let mut versions = BTreeMap::new();
        match fs::read_dir(&dir) {
            Ok(entries) => {
                for entry in entries {
                    let entry = entry?;
                    let name = entry.file_name();
                    let Some(version) = name.to_str().filter(|v| version_parts(v).is_some()) else {
                        continue;
                    };
                    if !entry.file_type()?.is_dir() {
                        continue;
                    }
                    versions.insert(version.to_owned(), rule.installation(entry.path()));
                }
            }
            Err(error) if error.kind() == io::ErrorKind::NotFound => {}
            Err(error) => return Err(read_error(&dir, error).into()),
        }
        inventory.insert(tool, versions);
    }
    Ok(inventory)
}

pub fn version_usage() -> &'static str {
    choose(
        "Expected <tool>@<version>, for example java@21",
        "请使用“工具@版本”格式，例如 java@21。",
    )
}

pub fn request(raw: &str) -> Result<(String, &str)> {
    let (tool, version) = raw.split_once('@').ok_or_else(version_usage)?;
    let tool = tool_name(tool).ok_or_else(version_usage)?;
    version_parts(version).ok_or_else(version_usage)?;
    Ok((tool, version))
}

pub fn versions<'a>(
    installed: &'a Inventory,
    tool: &str,
) -> Result<&'a BTreeMap<String, Installation>> {
    installed.get(tool).ok_or_else(|| {
        if chinese() {
            format!("未找到工具“{tool}”的规则。")
        } else {
            format!("No rule is configured for tool {tool}")
        }
        .into()
    })
}

pub fn missing_version(tool: &str, version: &str) -> String {
    if chinese() {
        format!("未安装 {tool}@{version}。运行 cart list 查看已安装的版本。")
    } else {
        format!("{tool}@{version} is not installed. Run cart list to see installed versions.")
    }
}

pub fn select<'a>(
    installed: &'a Inventory,
    tool: &str,
    version: &str,
) -> Result<(&'a str, &'a Installation)> {
    select_match(installed, tool, version)?.ok_or_else(|| missing_version(tool, version).into())
}

pub(crate) fn select_match<'a>(
    installed: &'a Inventory,
    tool: &str,
    version: &str,
) -> Result<Option<(&'a str, &'a Installation)>> {
    let versions = versions(installed, tool)?;
    let prefix = version_parts(version).ok_or_else(version_usage)?;
    if prefix.len() > 1
        && let Some((key, value)) = versions.get_key_value(version)
    {
        return Ok(Some((key, value)));
    }
    Ok(latest_installed(versions, &prefix))
}

pub(crate) fn latest_installed<'a>(
    versions: &'a BTreeMap<String, Installation>,
    prefix: &[u32],
) -> Option<(&'a str, &'a Installation)> {
    versions
        .iter()
        .filter_map(|(name, install)| Some((version_parts(name)?, name, install)))
        .filter(|(parts, _, _)| parts.starts_with(prefix))
        .max_by(|(left, _, _), (right, _, _)| left.cmp(right))
        .map(|(_, version, install)| (version.as_str(), install))
}

pub fn exact<'a>(installed: &'a Inventory, tool: &str, version: &str) -> Result<&'a Installation> {
    versions(installed, tool)?
        .get(version)
        .ok_or_else(|| missing_version(tool, version).into())
}
