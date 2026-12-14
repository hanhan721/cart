pub struct Tool {
    pub id: String,
    pub name: String,
    pub source: &'static str,
}

impl Tool {
    pub fn custom(id: String) -> Self {
        Self {
            name: id.clone(),
            id,
            source: "自定义工具",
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
    .map(|(id, name, source)| Tool {
        id: id.into(),
        name: name.into(),
        source,
    })
    .collect()
}
