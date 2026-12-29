use crate::messages::{chinese, choose};
use crate::{Result, parse_project, read_error};
use serde_json::{Value, json};
use std::collections::{BTreeMap, BTreeSet};
use std::fs;
use std::io;
use std::path::{Component, Path, PathBuf};

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Rule {
    pub display_name: String,
    pub icon: String,
    pub shim: bool,
    pub exe: PathBuf,
    pub version_args: Vec<String>,
    pub home_env: Vec<String>,
}

impl Rule {
    fn new(exe: &str, version_args: &[&str], home_env: &[&str]) -> Self {
        Self {
            exe: Path::new(exe).components().collect(),
            version_args: version_args.iter().map(|arg| (*arg).to_owned()).collect(),
            home_env: home_env.iter().map(|name| (*name).to_owned()).collect(),
            ..Self::default()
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
        (
            "maven".into(),
            Rule::new("bin/mvn.cmd", &["--version"], &["MAVEN_HOME"]),
        ),
        (
            "gradle".into(),
            Rule::new("bin/gradle.bat", &["--version"], &["GRADLE_HOME"]),
        ),
        ("pnpm".into(), Rule::new("pnpm.exe", &["--version"], &[])),
        ("bun".into(), Rule::new("bun.exe", &["--version"], &[])),
    ])
}

pub(crate) const PROMOTED_TOOLS: [&str; 4] = ["maven", "gradle", "pnpm", "bun"];
pub(crate) const BUILTIN_ADOPTIONS: &str = "cart-builtin";

fn accepts_legacy_builtin(doc: &toml_edit::DocumentMut, name: &str) -> bool {
    PROMOTED_TOOLS.contains(&name)
        && !doc
            .get(BUILTIN_ADOPTIONS)
            .and_then(toml_edit::Item::as_table_like)
            .and_then(|tools| tools.get(name))
            .is_some_and(|item| item.as_bool() == Some(true))
}

pub(crate) fn legacy_builtin_ids(doc: &toml_edit::DocumentMut) -> BTreeSet<String> {
    doc.get("tools")
        .and_then(toml_edit::Item::as_table_like)
        .into_iter()
        .flat_map(|table| table.iter())
        .map(|(name, _)| name.to_ascii_lowercase())
        .filter(|name| accepts_legacy_builtin(doc, name))
        .collect()
}

pub const ICONS: &[&str] = &[
    "rust", "php", "ruby", "kotlin", "scala", "dart", "zig", "lua", "bun", "deno", "maven",
    "gradle", "pnpm", "cmake", "llvm", "gcc", "ffmpeg",
];

pub struct RuleSet {
    pub effective: BTreeMap<String, Rule>,
    pub errors: Vec<(String, String)>,
    pub(crate) legacy_builtins: BTreeSet<String>,
}

pub(crate) fn rules(root: &Path) -> Result<BTreeMap<String, Rule>> {
    Ok(load_rules(root)?.effective)
}

pub(crate) fn load_rules(root: &Path) -> Result<RuleSet> {
    let path = root.join("tools.toml");
    let text = match fs::read_to_string(&path) {
        Ok(text) => text,
        Err(e) if e.kind() == io::ErrorKind::NotFound => String::new(),
        Err(e) => return Err(read_error(&path, e).into()),
    };
    Ok(inspect(&path, &text))
}

pub(crate) fn rules_text(path: &Path, text: &str) -> Result<BTreeMap<String, Rule>> {
    let result = inspect(path, text);
    if let Some((_, message)) = result.errors.into_iter().next() {
        return Err(message.into());
    }
    Ok(result.effective)
}

pub(crate) fn inspect(path: &Path, text: &str) -> RuleSet {
    let mut result = RuleSet {
        effective: builtin_rules(),
        errors: vec![],
        legacy_builtins: BTreeSet::new(),
    };
    let doc = match parse_project(path, text) {
        Ok(doc) => doc,
        Err(e) => {
            result
                .errors
                .push((String::new(), format!("tools.toml: {e}")));
            return result;
        }
    };
    let Some(item) = doc.get("tools") else {
        return result;
    };
    let Some(table) = item.as_table_like() else {
        result.errors.push((String::new(), rule_error("", "tools")));
        return result;
    };
    result.legacy_builtins = legacy_builtin_ids(&doc);
    let mut counts = BTreeMap::new();
    for (key, _) in table.iter() {
        *counts.entry(key.to_ascii_lowercase()).or_insert(0) += 1;
    }
    let mut commands = BTreeMap::<String, Vec<String>>::new();
    for (key, item) in table.iter() {
        let name = key.to_ascii_lowercase();
        if tool_name(key).is_none()
            || name == "tools.toml"
            || device(key)
            || counts[&name] > 1
            || (result.effective.contains_key(&name) && !result.legacy_builtins.contains(&name))
        {
            result.errors.push((
                key.into(),
                if chinese() {
                    format!("工具标识“{key}”无效、重复或由内置工具保留。")
                } else {
                    format!("Invalid, duplicate or reserved tool identifier: {key}")
                },
            ));
            continue;
        }
        match read_rule(&name, item) {
            Ok(rule) => {
                if rule.shim {
                    commands
                        .entry(
                            rule.exe
                                .file_name()
                                .unwrap()
                                .to_string_lossy()
                                .to_uppercase(),
                        )
                        .or_default()
                        .push(name.clone());
                }
                result.effective.insert(name, rule);
            }
            Err(e) => result.errors.push((key.into(), e.to_string())),
        }
    }
    for (file, names) in commands {
        if names.len() > 1 {
            let group = names.join(", ");
            for name in names {
                result.effective.remove(&name);
                result.errors.push((
                    name,
                    if chinese() {
                        format!("{group} 使用同一个启动器 {file}。")
                    } else {
                        format!("Tools {group} both use the shim {file}.")
                    },
                ));
            }
        }
    }
    result
}

fn read_rule(name: &str, item: &toml_edit::Item) -> Result<Rule> {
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
    if invalid_home_env(&home_env).is_some() {
        return Err(rule_error(name, "home_env").into());
    }
    let string = |key: &str, default: &str| -> Result<String> {
        match table.get(key) {
            None => Ok(default.to_owned()),
            Some(value) => Ok(value
                .as_str()
                .filter(|s| !s.trim().is_empty() && !s.chars().any(char::is_control))
                .ok_or_else(|| rule_error(name, key))?
                .to_owned()),
        }
    };
    let display_name = string("display_name", name)?;
    let icon = string("icon", "")?;
    if !icon.is_empty() && !ICONS.contains(&icon.as_str()) && local_icon(&icon).is_none() {
        return Err(rule_error(name, "icon").into());
    }
    let shim = table
        .get("shim")
        .map(|v| v.as_bool().ok_or_else(|| rule_error(name, "shim")))
        .transpose()?
        .unwrap_or(false);
    let exe = PathBuf::from(exe.replace('\\', "/"))
        .components()
        .collect::<PathBuf>();
    if shim
        && !exe
            .extension()
            .is_some_and(|e| e.eq_ignore_ascii_case("exe"))
    {
        return Err(rule_error(name, "shim").into());
    }
    #[cfg(windows)]
    if shim && !crate::shims::valid_name(exe.file_name().unwrap().to_str().unwrap()) {
        return Err(crate::shims::invalid_name(name, &exe).into());
    }
    Ok(Rule {
        exe,
        version_args,
        home_env,
        display_name,
        icon,
        shim,
    })
}

pub fn local_icon(icon: &str) -> Option<&str> {
    icon.strip_prefix("local:").filter(|s| {
        s.len() == 64
            && s.bytes()
                .all(|b| b.is_ascii_hexdigit() && !b.is_ascii_uppercase())
    })
}

fn device(part: &str) -> bool {
    let stem = part
        .split('.')
        .next()
        .unwrap()
        .trim_end()
        .to_ascii_uppercase();
    matches!(
        stem.as_str(),
        "AUX" | "PRN" | "CON" | "NUL" | "CONIN$" | "CONOUT$"
    ) || ["COM", "LPT"].iter().any(|p| {
        stem.strip_prefix(p).is_some_and(|n| {
            matches!(
                n,
                "1" | "2" | "3" | "4" | "5" | "6" | "7" | "8" | "9" | "¹" | "²" | "³"
            )
        })
    })
}

pub(crate) fn valid_home_env_name(name: &str) -> bool {
    !name.trim().is_empty()
        && !name.chars().any(char::is_control)
        && !name.contains('=')
        && !name.eq_ignore_ascii_case("PATH")
        && !name.eq_ignore_ascii_case("CART_INSTALL_ROOT")
        && !name.eq_ignore_ascii_case("CART_SHIM_CHAIN")
}

pub fn invalid_home_env(names: &[String]) -> Option<usize> {
    let mut seen = BTreeSet::new();
    names
        .iter()
        .position(|name| !valid_home_env_name(name) || !seen.insert(name.to_uppercase()))
}

pub fn relative_exe(exe: &str) -> bool {
    !exe.chars()
        .any(|c| c.is_control() || "<>:\"|?*".contains(c))
        && !exe.starts_with(['/', '\\'])
        && !exe
            .split(['/', '\\'])
            .any(|part| device(part) || part.is_empty() || part.ends_with([' ', '.']))
        && Path::new(exe).extension().is_some_and(|ext| {
            ["exe", "bat", "cmd"]
                .iter()
                .any(|e| ext.eq_ignore_ascii_case(e))
        })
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
    versions: impl IntoIterator<Item = (&'a String, &'a Installation)>,
    prefix: &[u32],
) -> Option<(&'a str, &'a Installation)> {
    versions
        .into_iter()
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

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn isolates_bad_rules_and_keeps_script_defaults() {
        let set = inspect(
            Path::new("tools.toml"),
            r#"
[tools.Java]
exe='wrong.exe'
[tools.Maven]
exe='bin\mvn.cmd'
[tools.gradle]
exe='gradle.bat'
version_args=[]
[tools.GradLE2]
exe='g.bat'
shim=true
[tools.a]
exe='a.exe'
[tools.A]
exe='b.exe'
"#,
        );
        for name in ["pAtH", "CART_INSTALL_ROOT", "Cart_Shim_Chain"] {
            assert!(!valid_home_env_name(name));
        }
        assert_eq!(set.errors.len(), 4);
        assert_eq!(set.effective["java"], builtin_rules()["java"]);
        let rule = &set.effective["maven"];
        assert_eq!(rule.version_args, ["--version"]);
        assert_eq!(rule.display_name, "maven");
        assert!(!rule.shim);
        assert!(set.effective["gradle"].version_args.is_empty());
        for path in [
            "../x.exe",
            "bin/aux.bat",
            "C:/bin/x.exe",
            "bin./x.cmd",
            "bad|file.exe",
        ] {
            assert!(!relative_exe(path));
        }
        assert_eq!(
            inspect(Path::new("tools.toml"), "[bad").effective,
            builtin_rules()
        );
    }
}
