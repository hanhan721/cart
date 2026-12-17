pub struct Tool {
    pub id: String,
    pub name: String,
    pub builtin: Option<usize>,
    pub icon: String,
    pub shim: bool,
    pub source: &'static str,
}

impl Tool {
    pub fn official(&self) -> bool {
        self.builtin.is_some()
    }
    pub fn custom(id: String, rule: Option<&cart::gui_service::custom::Rule>) -> Self {
        Self {
            builtin: None,
            name: rule.map_or_else(|| id.clone(), |r| r.display_name.clone()),
            icon: rule.map(|r| r.icon.clone()).unwrap_or_default(),
            shim: rule.is_some_and(|r| r.shim),
            id,
            source: if rule.is_some() {
                "自定义工具"
            } else {
                "工具未配置"
            },
        }
    }
}

pub fn built_in_tools() -> Vec<Tool> {
    [
        ("java", "Java", "Eclipse Temurin JDK"),
        ("node", "Node.js", "Node.js 官方发行版"),
        ("go", "Go", "Go 官方工具链"),
        ("python", "Python", "Python.org · CPython"),
    ]
    .into_iter()
    .enumerate()
    .map(|(index, (id, name, source))| Tool {
        builtin: Some(index),
        icon: String::new(),
        shim: true,
        id: id.into(),
        name: name.into(),
        source,
    })
    .collect()
}
