use cart::choose;

const BUILTINS: &[(&str, &str, (&str, &str), bool)] = &[
    (
        "java",
        "Java",
        ("Eclipse Temurin JDK", "Eclipse Temurin JDK"),
        true,
    ),
    (
        "node",
        "Node.js",
        ("Official Node.js releases", "Node.js 官方发行版"),
        true,
    ),
    ("go", "Go", ("Official Go toolchain", "Go 官方工具链"), true),
    (
        "python",
        "Python",
        ("Python.org · CPython", "Python.org · CPython"),
        true,
    ),
    (
        "maven",
        "Maven",
        ("Apache Maven releases", "Apache Maven 官方发行版"),
        false,
    ),
    (
        "gradle",
        "Gradle",
        ("Official Gradle releases", "Gradle 官方发行版"),
        false,
    ),
    (
        "pnpm",
        "pnpm",
        ("Official pnpm releases", "pnpm 官方发行版"),
        false,
    ),
    (
        "bun",
        "Bun",
        ("Official Bun releases", "Bun 官方发行版"),
        false,
    ),
];
pub const BUILTIN_COUNT: usize = BUILTINS.len();

pub struct Tool {
    pub id: String,
    pub name: String,
    pub builtin: Option<usize>,
    pub icon: String,
    pub shim: bool,
    source: (&'static str, &'static str),
}

impl Tool {
    pub fn official(&self) -> bool {
        self.builtin.is_some()
    }
    pub fn official_name(&self) -> &str {
        self.builtin.map_or(self.name.as_str(), |i| BUILTINS[i].1)
    }
    /// Extra names people type when looking for a built-in tool.
    pub fn aliases(&self) -> &'static str {
        match self.id.as_str() {
            "java" => "jdk temurin",
            "node" => "nodejs npm",
            "go" => "golang",
            "python" => "py pip",
            "maven" => "mvn",
            _ => "",
        }
    }
    pub fn source(&self) -> &'static str {
        choose(self.source.0, self.source.1)
    }
    pub fn custom(id: String, rule: Option<&cart::gui_service::custom::Rule>) -> Self {
        Self {
            builtin: None,
            name: rule.map_or_else(|| id.clone(), |r| r.display_name.clone()),
            icon: rule.map(|r| r.icon.clone()).unwrap_or_default(),
            shim: rule.is_some_and(|r| r.shim),
            id,
            source: if rule.is_some() {
                ("Custom tool", "自定义工具")
            } else {
                ("Tool not configured", "工具未配置")
            },
        }
    }
}

pub fn built_in_tools() -> Vec<Tool> {
    BUILTINS
        .iter()
        .enumerate()
        .map(|(index, &(id, name, source, shim))| Tool {
            builtin: Some(index),
            icon: String::new(),
            shim,
            id: id.into(),
            name: name.into(),
            source,
        })
        .collect()
}
