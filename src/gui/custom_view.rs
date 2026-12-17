use super::super::model::Field as Input;
use super::*;
use cart::gui_service::custom::ICONS;
impl Ui<'_, '_> {
    pub(super) fn manage_header(&self, dialog: Dialog) -> (String, &'static str, f32, bool) {
        use Dialog::*;
        let tool = &self.a.tools[self.a.tool];
        let editing = self.a.custom.editing;
        match dialog {
            More => ("自定义工具".into(), "更多操作", 260., false),
            Menu => (
                tool.name.clone(),
                if tool.shim {
                    "命令启动器已启用"
                } else {
                    "自定义工具"
                },
                302.,
                true,
            ),
            Basic => (
                (if editing {
                    "编辑工具"
                } else {
                    "添加自定义工具"
                })
                .into(),
                "所有版本共用此规则",
                444.,
                false,
            ),
            Advanced => ("高级设置".into(), "版本检查参数按列表顺序传递", 430., false),
            Icons => ("更换图标".into(), "选择内置图标或本地图片", 453., false),
            Remove => (
                format!("移除 {}？", tool.name),
                "保留安装目录与所有项目配置",
                292.,
                true,
            ),
            Import => (
                format!("导入 {} 版本", tool.name),
                "从已解压的本地目录复制",
                405.,
                true,
            ),
            Impact => ("确认更改入口文件".into(), "以下版本将失效", 326., true),
            Problems => ("配置异常".into(), "请修正或移除以下规则", 355., false),
        }
    }
    fn command(&mut self, cmd: Cmd, area: R, kind: Button) {
        self.button(Manage(cmd), area, cmd.label(), "", kind)
    }
    fn input_row(&mut self, field: Input, area: R, placeholder: &str) {
        self.d.label(
            r(area.x, area.y, 79., area.h),
            field.label(),
            Text::NOTE,
            MUTED,
            0,
        );
        let b = r(area.x + 80., area.y, area.w - 80., area.h);
        if self.a.custom.editing && field == Input::Id {
            self.d.label(b, &self.a.custom.id, Text::ITEM, MUTED, 0);
        } else {
            self.field(Field(field), b, placeholder);
        }
        if let Some((bad, error)) = &self.a.custom.field_error
            && *bad == field
        {
            self.d
                .label(r(b.x, b.y + b.h, b.w, 20.), error, Text::NOTE, DANGER, 0);
        }
    }
    pub(super) fn manage_body(&mut self, dialog: Dialog, b: R) -> &'static str {
        let (x, y, w, h) = (b.x, b.y, b.w, b.h);
        use Dialog::*;
        match dialog {
            More => {
                self.button(
                    Rules,
                    r(x, y, w, 36.),
                    "高级配置 · tools.toml",
                    "",
                    Button::Secondary,
                );
                self.button(
                    Shims,
                    r(x, y + 46., w, 36.),
                    if self.a.showing_inline(Shims) {
                        "✓ 已同步"
                    } else {
                        "同步命令启动器"
                    },
                    "",
                    if self.a.settings_work {
                        Button::Disabled
                    } else {
                        Button::Secondary
                    },
                );
            }
            Menu => {
                for (i, action) in [Cmd::Edit, Cmd::Open, Cmd::Remove].into_iter().enumerate() {
                    self.command(
                        action,
                        r(x, y + 45. * i as f32, w, 36.),
                        if i == 2 {
                            Button::Danger
                        } else {
                            Button::Secondary
                        },
                    );
                }
            }
            Basic => {
                let state = &self.a.custom;
                let picture = state
                    .upload
                    .as_ref()
                    .map(|p| &p.picture)
                    .or_else(|| state.catalog.pictures.get(&state.rule.icon));
                self.custom_art(&state.id, &state.rule.icon, picture, r(x, y, 45., 45.));
                self.command(Cmd::Icons, r(x + 54., y + 5., 102., 34.), Button::Soft);
                self.command(
                    Cmd::Advanced,
                    r(x + w - 105., y + 5., 105., 34.),
                    Button::Accent,
                );
                let row = ((h - 78.) / 3.).clamp(46., 57.);
                for (i, (field, hint)) in [
                    (Input::Id, "例如 maven"),
                    (Input::Name, "默认使用标识"),
                    (Input::Entry, "例如 bin/mvn.cmd"),
                ]
                .into_iter()
                .enumerate()
                {
                    self.input_row(field, r(x, y + 51. + row * i as f32, w, 32.), hint);
                }
                if self.a.custom.field_error.is_none() {
                    let text = self.a.custom.warnings.join(" · ");
                    if text.is_empty() {
                        self.d.label(
                            r(x + 80., y + 51. + row * 2. + 35., w - 80., 22.),
                            "相对于每个版本的根目录",
                            Text::NOTE,
                            MUTED,
                            0,
                        );
                    } else {
                        self.path_link(
                            PathId::Environment,
                            r(
                                x,
                                y + 51. + row * 2. + 35.,
                                w,
                                (h - 86. - 2. * row).max(22.),
                            ),
                            &text,
                        );
                    }
                }
                return if self.a.custom.editing {
                    "保存更改"
                } else {
                    "添加工具"
                };
            }
            Advanced => {
                self.command(Cmd::Basic, r(x, y, 90., 32.), Button::Quiet);
                if self.a.custom.supports_shim() {
                    self.check(
                        Manage(Cmd::Shim),
                        r(x + 124., y, w - 124., 32.),
                        "创建命令启动器",
                        self.a.custom.rule.shim,
                    );
                } else {
                    self.d.label(
                        r(x + 100., y, w - 100., 32.),
                        "仅 .exe 可创建启动器",
                        Text::NOTE,
                        MUTED,
                        0,
                    );
                }
                let fields: Vec<_> = (0..self.a.custom.rule.version_args.len())
                    .map(Input::Argument)
                    .chain((0..self.a.custom.rule.home_env.len()).map(Input::Home))
                    .collect();
                let row = if matches!(self.a.custom.field_error, Some((Input::Home(_), _))) {
                    56.
                } else {
                    42.
                };
                let visible = ((h - 88.) / row).floor().max(1.) as usize;
                self.a.overlay_max_scroll = fields.len().saturating_sub(visible);
                self.a.overlay_scroll = self.a.overlay_scroll.min(self.a.overlay_max_scroll);
                for (i, field) in fields
                    .into_iter()
                    .skip(self.a.overlay_scroll)
                    .take(visible)
                    .enumerate()
                {
                    let top = y + 41. + row * i as f32;
                    self.input_row(
                        field,
                        r(x, top, w - 81., 34.),
                        if matches!(field, Input::Home(_)) {
                            "例如 MAVEN_HOME"
                        } else {
                            "参数"
                        },
                    );
                    self.button(
                        Manage(Cmd::Delete(field)),
                        r(x + w - 78., top, 34., 34.),
                        "−",
                        "",
                        Button::Soft,
                    );
                }
                if self.a.overlay_max_scroll > 0 {
                    self.overlay_arrows(r(x, y + 41., w, h - 87.));
                }
                self.command(
                    Cmd::AddArgument,
                    r(x, y + h - 36., 145., 34.),
                    Button::Secondary,
                );
                self.command(
                    Cmd::AddHome,
                    r(x + 155., y + h - 36., 145., 34.),
                    Button::Secondary,
                );
                return "保存工具";
            }
            Icons => {
                let row = (h - 46.) / 4.;
                for (i, id) in ICONS.iter().enumerate() {
                    let area = r(
                        x + (i % 4) as f32 * w / 4.,
                        y + (i / 4) as f32 * row,
                        w / 4. - 4.,
                        row - 3.,
                    );
                    let action = Manage(Cmd::Icon(i));
                    self.hit(action, area);
                    self.d
                        .box_(area, 9., mix(SOFT, PRIMARY_SELECTED, self.hover(action)), 0);
                    let size = (area.h - 6.).min(35.);
                    self.custom_art(
                        id,
                        id,
                        None,
                        r(area.x + 2., area.y + (area.h - size) / 2., size, size),
                    );
                    self.d.label(
                        r(area.x + size + 3., area.y, area.w - size - 3., area.h),
                        id,
                        Text::NOTE,
                        INK,
                        0,
                    );
                    self.ring(action, area, 9.);
                }
                self.command(Cmd::Auto, r(x, y + h - 37., 160., 34.), Button::Soft);
                self.command(
                    Cmd::Upload,
                    r(x + w - 180., y + h - 37., 180., 34.),
                    Button::Accent,
                );
            }
            Import => {
                self.input_row(
                    Input::Directory,
                    r(x, y, w - 80., 36.),
                    "已解压目录的绝对路径",
                );
                self.command(Cmd::Browse, r(x + w - 74., y, 74., 36.), Button::Secondary);
                self.input_row(Input::Version, r(x, y + 50., w, 36.), "例如 3.9.9");
                let state = &self.a.custom;
                let hint = format!(
                    "{} {}",
                    if state.found {
                        "✓ 已找到"
                    } else {
                        "需要入口文件"
                    },
                    state.rule.exe.display()
                );
                self.d.label(
                    r(x, y + 93., w, 25.),
                    &hint,
                    Text::NOTE,
                    if state.found { SUCCESS } else { MUTED },
                    0,
                );
                if let Result::Ok(root) = &self.a.root {
                    let path = root.join(&state.id).join(
                        if cart::gui_service::version_parts(state.version.trim()).is_some() {
                            state.version.trim()
                        } else {
                            "<版本号>"
                        },
                    );
                    self.value_block(
                        PathId::Target,
                        r(x, y + 125., w, h - 125.),
                        "将复制到",
                        &path.to_string_lossy(),
                    );
                }
                return "导入版本";
            }
            Problems => {
                let issues = self
                    .a
                    .custom
                    .catalog
                    .errors
                    .iter()
                    .map(|(_, s)| s.clone())
                    .collect::<Vec<_>>()
                    .join("\n");
                self.scroll_text(r(x, y, w, h - 45.), &issues);
                if self
                    .a
                    .custom
                    .catalog
                    .errors
                    .iter()
                    .all(|(name, _)| !name.is_empty())
                {
                    self.button(
                        Manage(Cmd::CleanDraft),
                        r(x + w - 202., y + h - 36., 202., 36.),
                        "移除异常条目并预览",
                        "",
                        Button::Secondary,
                    );
                }
                self.button(
                    Rules,
                    r(x, y + h - 36., w - 214., 36.),
                    "编辑高级配置",
                    "",
                    Button::Accent,
                );
            }
            Impact => {
                self.scroll_text(b, &self.a.custom.invalid.join("、"));
                return "确认更改";
            }
            Remove => {
                let selected = self.a.global(self.a.tool).is_some();
                self.d.label(
                    r(x, y, w, 31.),
                    if selected {
                        "请先撤销全局默认版本，再移除工具。"
                    } else {
                        "将移除工具配置及 Cart 创建的启动器。"
                    },
                    Text::BODY,
                    INK,
                    0,
                );
                self.d.label(
                    r(x, y + 42., w, 30.),
                    &format!("将保留 {} 个本机版本。", self.a.local[self.a.tool].len()),
                    Text::NOTE,
                    MUTED,
                    0,
                );
                return if selected {
                    "撤销全局"
                } else {
                    "移除工具"
                };
            }
        }
        ""
    }
}
