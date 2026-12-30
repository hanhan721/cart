use super::{Action, App, Modal, Page, service, settings, settings_service};
use cart::choose;
use service::{custom as api, install::InstallRequest};
use std::path::{Path, PathBuf};

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Field {
    Id,
    Name,
    Entry,
    Argument(usize),
    Home(usize),
    Directory,
    Version,
}
impl Field {
    pub fn label(self) -> &'static str {
        match self {
            Self::Id => choose("Tool ID", "工具标识"),
            Self::Name => choose("Name", "显示名称"),
            Self::Entry => choose("Entry file", "入口文件"),
            Self::Argument(_) => choose("Argument", "检查参数"),
            Self::Home(_) => choose("Variable", "环境变量"),
            Self::Directory => choose("Folder", "版本目录"),
            Self::Version => choose("Version", "版本号"),
        }
    }
}
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Manage {
    More,
    Menu(usize),
    New,
    Edit,
    Remove,
    Open,
    Advanced,
    Basic,
    Icons,
    Icon(usize),
    Auto,
    Upload,
    AddArgument,
    AddHome,
    Delete(Field),
    Shim,
    Import,
    Browse,
    Problems,
    CleanDraft,
}
impl Manage {
    pub fn label(self) -> &'static str {
        use Manage::*;
        match self {
            More => choose("More actions", "更多操作"),
            Menu(_) => choose("Manage tool", "管理工具"),
            New => choose("Add tool", "添加工具"),
            Edit => choose("Edit tool", "编辑工具"),
            Remove => choose("Remove tool", "移除工具"),
            Open => choose("Open tool folder", "打开工具目录"),
            Advanced => choose("Advanced", "高级设置"),
            Basic => choose("Basic", "基本设置"),
            Icons => choose("Change icon", "更换图标"),
            Icon(i) => api::ICONS[i],
            Auto => choose("Auto-detect", "恢复自动匹配"),
            Upload => choose("Choose PNG / ICO", "选择 PNG / ICO"),
            AddArgument => choose("Add argument", "添加检查参数"),
            AddHome => choose("Add variable", "添加环境变量"),
            Delete(_) => choose("Remove item", "删除此项"),
            Shim => choose("Create launcher", "创建命令启动器"),
            Import => choose("Import version", "导入版本"),
            Browse => choose("Browse", "浏览"),
            Problems => choose("View rule errors", "查看配置异常"),
            CleanDraft => choose("Remove invalid rules", "移除异常条目"),
        }
    }
}
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Dialog {
    More,
    Menu,
    Basic,
    Advanced,
    Icons,
    Remove,
    Import,
    Impact,
    Problems,
}

#[derive(Default)]
pub struct State {
    pub catalog: api::Catalog,
    pub editing: bool,
    pub id: String,
    pub name: String,
    pub entry: String,
    pub rule: api::Rule,
    pub upload: Option<api::Upload>,
    pub directory: String,
    pub version: String,
    pub browsing: bool,
    pub invalid: Vec<String>,
    pub warnings: Vec<String>,
    pub found: bool,
    pub field_error: Option<(Field, String)>,
    manual_name: bool,
    manual_version: bool,
    pub locate: Option<String>,
}
impl State {
    pub fn value(&self, field: Field) -> &str {
        match field {
            Field::Id => &self.id,
            Field::Name => &self.name,
            Field::Entry => &self.entry,
            Field::Argument(i) => &self.rule.version_args[i],
            Field::Home(i) => &self.rule.home_env[i],
            Field::Directory => &self.directory,
            Field::Version => &self.version,
        }
    }
    pub fn supports_shim(&self) -> bool {
        self.entry.trim().to_ascii_lowercase().ends_with(".exe")
    }
}
pub fn guess_version(path: &Path) -> String {
    let Some(name) = path.file_name().and_then(|s| s.to_str()) else {
        return String::new();
    };
    let tail = name
        .rsplit(['-', '_', ' '])
        .next()
        .unwrap_or("")
        .trim_start_matches(['v', 'V']);
    if service::version_parts(tail).is_some() {
        tail.into()
    } else {
        String::new()
    }
}
fn display(id: &str) -> String {
    match id {
        "php" | "gcc" | "llvm" => id.to_ascii_uppercase(),
        "cmake" => "CMake".into(),
        "ffmpeg" => "FFmpeg".into(),
        _ if api::ICONS.contains(&id) => format!("{}{}", &id[..1].to_ascii_uppercase(), &id[1..]),
        _ => id.to_owned(),
    }
}
impl App {
    pub(super) fn custom_input(&mut self, field: Field, value: String) {
        let state = &mut self.custom;
        if state.value(field) == value {
            return;
        }
        state.field_error = None;
        self.error.clear();
        match field {
            Field::Id if !state.editing => {
                state.id = value.to_ascii_lowercase();
                if !state.manual_name {
                    state.name = display(&state.id);
                }
            }
            Field::Id => return,
            Field::Name => {
                state.name = value;
                state.manual_name = true;
            }
            Field::Entry => {
                state.entry = value;
                if !state.supports_shim() {
                    state.rule.shim = false;
                }
            }
            Field::Argument(i) => state.rule.version_args[i] = value,
            Field::Home(i) => state.rule.home_env[i] = value,
            Field::Directory => {
                state.directory = value;
                let dir = Path::new(state.directory.trim().trim_matches('"'));
                if !state.manual_version {
                    state.version = guess_version(dir);
                }
                state.found = dir.is_absolute() && dir.join(&state.rule.exe).is_file();
            }
            Field::Version => {
                state.manual_version = true;
                state.version = value;
            }
        }
        if matches!(field, Field::Id | Field::Entry | Field::Name)
            && let Ok(root) = &self.root
        {
            state.warnings = api::conflicts(
                root,
                &state.id,
                &state.name,
                Path::new(&state.entry),
                &state.catalog,
            );
        }
    }
}

#[cfg(test)]
mod tests {
    use super::super::BUILTIN_COUNT;
    use super::*;
    use std::{
        fs,
        time::{Duration, Instant},
    };
    fn settle(app: &mut App) {
        let end = Instant::now() + Duration::from_secs(5);
        while (app.local_loading || app.settings_work) && Instant::now() < end {
            app.receive_work();
            std::thread::sleep(Duration::from_millis(5));
        }
        assert!(!app.local_loading && !app.settings_work, "{}", app.error);
    }
    #[test]
    fn custom_form_preserves_manual_names_and_leaves_installations_on_removal() {
        let root = Path::new(env!("CARGO_MANIFEST_DIR"))
            .join(format!("target/gui-custom-{}", std::process::id()));
        fs::create_dir_all(&root).unwrap();
        let mut app = App::new(Ok(root.clone()), Err("fixture".into()), false);
        app.apply(Action::Filter(super::super::ToolFilter::Custom));
        app.manage(Manage::New);
        app.custom_input(Field::Id, "Java".into());
        app.custom_input(Field::Entry, "bin/mvn.cmd".into());
        app.apply(Action::Ok);
        assert_eq!(app.custom.field_error.as_ref().unwrap().0, Field::Id);
        app.custom_input(Field::Id, "Maven".into());
        assert_eq!(app.custom.name, "Maven");
        app.custom_input(Field::Name, "Build".into());
        app.custom_input(Field::Id, "maven-test".into());
        assert_eq!(app.custom.name, "Build");
        app.manage(Manage::Advanced);
        app.manage(Manage::AddHome);
        app.custom_input(Field::Home(0), "Path".into());
        app.apply(Action::Ok);
        assert_eq!(app.focus, Some(Action::Field(Field::Home(0))));
        app.custom_input(Field::Home(0), "MAVEN_HOME".into());
        app.apply(Action::Ok);
        settle(&mut app);
        assert_eq!(
            app.focus,
            Some(Action::Tool(BUILTIN_COUNT)),
            "{}",
            app.error
        );
        assert_eq!(app.tools[BUILTIN_COUNT].name, "Build");
        app.apply(Action::Tool(BUILTIN_COUNT));
        app.manage(Manage::Import);
        app.custom_input(Field::Directory, r"D:\Packages\apache-maven-3.9.9".into());
        assert_eq!(app.custom.version, "3.9.9");
        app.apply(Action::Cancel);
        app.manage(Manage::Edit);
        app.custom_input(Field::Name, "Maven Test".into());
        app.apply(Action::Ok);
        settle(&mut app);
        assert_eq!(app.tools[app.tool].name, "Maven Test");
        app.apply(Action::Back);
        let bin = root.join("maven-test/3.9.9/bin");
        fs::create_dir_all(&bin).unwrap();
        fs::write(bin.join("mvn.cmd"), "fixture").unwrap();
        app.manage(Manage::Remove);
        app.apply(Action::Ok);
        settle(&mut app);
        assert_eq!(fs::read_to_string(bin.join("mvn.cmd")).unwrap(), "fixture");
        assert_eq!(app.focus, Some(Action::Manage(Manage::New)));
        fs::remove_dir_all(root).unwrap();
    }
}

impl App {
    pub(super) fn manage(&mut self, cmd: Manage) {
        if let Err(error) = self.manage_action(cmd) {
            self.custom_error(error)
        }
    }
    fn custom_error(&mut self, message: String) {
        self.logs.push(message.clone());
        if self.modal.is_some() {
            self.error = message;
        } else {
            self.feedback(message, true);
        }
    }
    fn manage_action(&mut self, cmd: Manage) -> Result<(), String> {
        use Manage::*;
        let dialog = match cmd {
            CleanDraft => {
                let file = settings_service::load_rules(&self.root.clone()?)?;
                self.rule_edit = api::omit_invalid(&file)?
                    .replace("\r\n", "\n")
                    .replace('\n', "\r\n");
                self.rules = Some(file);
                self.open(Modal::Rules);
                self.active_edit = Some(Action::Rules);
                self.focus = self.active_edit;
                return Ok(());
            }
            More => Dialog::More,
            Problems => Dialog::Problems,
            Menu(i) => {
                self.tool = i;
                Dialog::Menu
            }
            Open => {
                let path = self.root.clone()?.join(&self.tools[self.tool].id);
                super::super::links::reveal(&path.to_string_lossy())?;
                self.dismiss();
                return Ok(());
            }
            New | Edit | Remove => {
                let editing = cmd != New;
                let id = if editing || self.page == Page::Project {
                    self.tools[self.tool].id.clone()
                } else {
                    String::new()
                };
                let file = settings_service::load_rules(&self.root.clone()?)?;
                let rule = if editing {
                    api::saved_rule(&file, &id).ok_or(choose(
                        "Tool not configured. Refresh or check advanced settings.",
                        "工具尚未配置，请刷新或查看高级配置。",
                    ))?
                } else {
                    api::Rule {
                        version_args: vec!["--version".into()],
                        ..Default::default()
                    }
                };
                self.rules = Some(file);
                self.custom = State {
                    catalog: std::mem::take(&mut self.custom.catalog),
                    editing,
                    name: if editing {
                        rule.display_name.clone()
                    } else {
                        display(&id)
                    },
                    id,
                    entry: rule.exe.to_string_lossy().into_owned(),
                    rule,
                    manual_name: editing,
                    ..Default::default()
                };
                if cmd == Remove {
                    Dialog::Remove
                } else {
                    Dialog::Basic
                }
            }
            Advanced => Dialog::Advanced,
            Basic => Dialog::Basic,
            Icons => Dialog::Icons,
            Auto | Icon(_) => {
                self.custom.upload = None;
                self.custom.rule.icon = if let Icon(i) = cmd {
                    api::ICONS[i].into()
                } else {
                    String::new()
                };
                Dialog::Basic
            }
            Upload => return Ok(()),
            AddArgument | AddHome => {
                let list = if cmd == AddHome {
                    &mut self.custom.rule.home_env
                } else {
                    &mut self.custom.rule.version_args
                };
                let index = list.len();
                list.push(String::new());
                self.overlay_scroll = if cmd == AddHome { usize::MAX } else { index };
                let field = if cmd == AddHome {
                    Field::Home(index)
                } else {
                    Field::Argument(index)
                };
                self.focus = Some(Action::Field(field));
                self.active_edit = self.focus;
                return Ok(());
            }
            Delete(field) => {
                self.custom.field_error = None;
                match field {
                    Field::Home(i) => {
                        self.custom.rule.home_env.remove(i);
                    }
                    Field::Argument(i) => {
                        self.custom.rule.version_args.remove(i);
                    }
                    _ => {}
                }
                return Ok(());
            }
            Shim => {
                if self.custom.supports_shim() {
                    self.custom.rule.shim = !self.custom.rule.shim;
                }
                return Ok(());
            }
            Import => {
                let id = self.tools[self.tool].id.clone();
                let rule = self
                    .custom
                    .catalog
                    .rules
                    .get(&id)
                    .cloned()
                    .ok_or(choose("Add the tool first.", "请先添加工具。"))?;
                let version = if self.page == Page::Project {
                    self.resolution(self.tool)
                        .version
                        .unwrap_or_default()
                        .to_owned()
                } else {
                    String::new()
                };
                self.custom = State {
                    catalog: std::mem::take(&mut self.custom.catalog),
                    id,
                    rule,
                    manual_version: !version.is_empty(),
                    version,
                    ..Default::default()
                };
                Dialog::Import
            }
            Browse => {
                self.custom.browsing = true;
                self.show_folders();
                return Ok(());
            }
        };
        self.open(Modal::Manage(dialog));
        if matches!(cmd, New | Edit | Import) {
            self.focus = Some(Action::Field(if cmd == New {
                Field::Id
            } else if cmd == Edit {
                Field::Name
            } else {
                Field::Directory
            }));
            self.active_edit = self.focus;
        }
        Ok(())
    }
    pub fn upload_icon(&mut self, path: PathBuf) {
        if self.settings_work {
            return;
        }
        self.settings_job(true, move || settings::Reply::Icon(api::upload(&path)));
    }
    pub(super) fn return_to_import(&mut self, path: Option<PathBuf>) {
        self.custom.browsing = false;
        self.open(Modal::Manage(Dialog::Import));
        if let Some(path) = path {
            self.custom_input(Field::Directory, path.to_string_lossy().into_owned());
        }
    }
    pub(super) fn cancel_custom(&mut self) -> bool {
        match self.modal {
            Some(Modal::Folder) if self.custom.browsing => self.return_to_import(None),
            Some(Modal::Manage(Dialog::Impact | Dialog::Advanced | Dialog::Icons)) => {
                self.open(Modal::Manage(Dialog::Basic))
            }
            _ => return false,
        }
        true
    }
    pub(super) fn custom_project_fix(&mut self, i: usize) {
        let configured = self.custom.catalog.rules.contains_key(&self.tools[i].id);
        self.manage(if configured {
            Manage::Import
        } else {
            Manage::New
        });
    }
    pub(super) fn confirm_custom(&mut self, dialog: Dialog) {
        if let Err(error) = self.submit_custom(dialog) {
            self.custom_error(error);
        }
    }
    fn submit_custom(&mut self, dialog: Dialog) -> Result<(), String> {
        if self.settings_work || self.local_loading {
            return Err(choose(
                "Loading settings. Try again shortly.",
                "正在读取配置，请稍后重试。",
            )
            .into());
        }
        if dialog == Dialog::Import {
            let state = &self.custom;
            let request = InstallRequest::directory(
                &self.root.clone()?,
                &state.id,
                state.version.trim(),
                Path::new(state.directory.trim().trim_matches('"')),
                &state.rule.exe,
                true,
            )?;
            return self.start_install_task(
                vec![request],
                choose("Import local version", "导入本地版本"),
            );
        }
        if dialog == Dialog::Remove && self.global(self.tool).is_some() {
            self.apply(Action::UndoGlobal);
            return Ok(());
        }
        if !matches!(
            dialog,
            Dialog::Basic | Dialog::Advanced | Dialog::Impact | Dialog::Remove
        ) {
            return Ok(());
        }
        let state = &mut self.custom;
        let id = state.id.trim().to_owned();
        let editing_legacy = state.editing && state.catalog.legacy_builtins.contains(&id);
        if api::tool_name(&id).is_none()
            || self.tools.iter().any(|t| {
                t.id == id
                    && (t.official() && !editing_legacy
                        || !state.editing && self.inventory.contains_key(&id))
            })
        {
            state.field_error = Some((
                Field::Id,
                choose(
                    "Invalid, duplicate or reserved tool ID.",
                    "标识无效、重复或由内置工具保留。",
                )
                .into(),
            ));
            self.open(Modal::Manage(Dialog::Basic));
            return Ok(());
        }
        let removing = dialog == Dialog::Remove;
        if !removing && !api::relative_exe(state.entry.trim()) {
            state.field_error = Some((
                Field::Entry,
                choose(
                    "Enter a relative path to an .exe, .cmd or .bat file.",
                    "请输入版本目录内的 .exe、.cmd 或 .bat 相对路径。",
                )
                .into(),
            ));
            self.open(Modal::Manage(Dialog::Basic));
            self.focus = Some(Action::Field(Field::Entry));
            return Ok(());
        }
        if !removing && let Some(i) = api::invalid_home_env(&state.rule.home_env) {
            let row = state.rule.version_args.len() + i;
            state.field_error = Some((
                Field::Home(i),
                choose(
                    "Invalid, reserved or duplicate variable name.",
                    "变量名无效、保留或重复。",
                )
                .into(),
            ));
            self.open(Modal::Manage(Dialog::Advanced));
            self.overlay_scroll = row;
            self.focus = Some(Action::Field(Field::Home(i)));
            return Ok(());
        }
        state.rule.exe = PathBuf::from(state.entry.trim());
        state.rule.display_name = if state.name.trim().is_empty() {
            id.clone()
        } else {
            state.name.trim().into()
        };
        let file = self
            .rules
            .as_ref()
            .ok_or(choose("Reopen the tool form.", "请重新打开工具表单。"))?;
        let text = api::edit(file, &id, state.editing, (!removing).then_some(&state.rule))?;
        if !removing
            && state.editing
            && dialog != Dialog::Impact
            && api::saved_rule(file, &id).is_none_or(|old| state.rule.exe != old.exe)
        {
            state.invalid = self
                .inventory
                .get(&id)
                .into_iter()
                .flatten()
                .filter(|(_, row)| {
                    row.executable_exists && !row.home.join(&state.rule.exe).is_file()
                })
                .map(|(v, _)| v.clone())
                .collect();
            if !state.invalid.is_empty() {
                self.open(Modal::Manage(Dialog::Impact));
                return Ok(());
            }
        }
        let file = self.rules.take().unwrap();
        let upload = state.upload.take();
        self.settings_job(true, move || {
            match settings_service::save_with_icon(&file, &text, upload.as_ref()) {
                Ok((_, sync)) => settings::Reply::Changed(id, removing, sync),
                Err(error) => settings::Reply::Rejected(file, upload, error),
            }
        });
        Ok(())
    }
    pub(super) fn after_custom_refresh(&mut self) {
        let Some(id) = self.custom.locate.take() else {
            return;
        };
        if let Some(i) = self.tools.iter().position(|t| t.id == id) {
            self.tool = i;
            if self.page == Page::Home {
                // Show a saved tool even if the current filter or search would hide it.
                if !self.home_tools().contains(&i) {
                    self.tool_query.clear();
                    self.tool_filter = super::ToolFilter::All;
                }
                self.reveal_home_tool(i);
                self.focus = Some(Action::Tool(i));
            } else if self.page == Page::Project {
                self.focus = Some(Action::ProjectTool(i));
                self.reveal_project_tool(i);
            }
        } else if self.page == Page::Home {
            self.focus = Some(Action::Manage(Manage::New));
        }
    }
}
