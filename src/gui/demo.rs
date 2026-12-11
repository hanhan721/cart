pub struct Tool {
    pub name: &'static str,
    pub source: &'static str,
    pub folder: &'static str,
    pub global: &'static str,
    pub installed: Vec<&'static str>,
    pub official: &'static [&'static str],
    pub project: &'static str,
    pub origin: &'static str,
}

pub fn tools() -> [Tool; 4] {
    [
        Tool {
            name: "Java",
            source: "Eclipse Temurin JDK",
            folder: "java",
            global: "21.0.9",
            installed: vec!["21.0.9", "17.0.17", "8.0.472"],
            official: &["25.0.1", "21.0.9", "21.0.8", "17.0.17", "8.0.472"],
            project: "17.0.17",
            origin: "当前目录",
        },
        Tool {
            name: "Node.js",
            source: "Node.js 官方发行版",
            folder: "node",
            global: "22.18.0",
            installed: vec!["24.11.1", "22.18.0"],
            official: &["25.2.1", "24.11.1", "22.21.1", "22.18.0"],
            project: "22.18.0",
            origin: "账户全局",
        },
        Tool {
            name: "Go",
            source: "Go 官方工具链",
            folder: "go",
            global: "",
            installed: vec!["1.24.2"],
            official: &["1.25.4", "1.25.0", "1.24.9", "1.24.2"],
            project: "1.25.0",
            origin: "父目录",
        },
        Tool {
            name: "Python",
            source: "Python.org · CPython",
            folder: "python",
            global: "",
            installed: vec![],
            official: &["3.14.0", "3.13.9", "3.13.7", "3.12.10"],
            project: "3.13.7",
            origin: "当前目录",
        },
    ]
}
