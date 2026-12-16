use super::{links::LINE_HEIGHT, model::*, paint::*};
use Action::*;

fn project_status_color(status: VersionStatus, just_installed: bool) -> u32 {
    match status {
        VersionStatus::Installed if just_installed => SUCCESS,
        VersionStatus::Invalid | VersionStatus::Broken => DANGER,
        VersionStatus::Missing | VersionStatus::NoOfficial => WARNING,
        _ => MUTED,
    }
}
#[derive(Clone, Copy, PartialEq)]
enum Button {
    Quiet,
    Primary,
    Danger,
    Secondary,
    Accent,
    Soft,
    Disabled,
}
pub struct Ui<'a, 'b> {
    pub a: &'a mut App,
    pub d: &'a Draw<'b>,
    pub w: f32,
    pub h: f32,
    pub clip: R,
}
impl Ui<'_, '_> {
    fn hit(&mut self, id: Action, b: R) {
        let b = b.intersect(self.clip);
        if b.w > 0. && b.h > 0. {
            self.a.hits.push((id, b));
        }
    }
    fn hover(&self, id: Action) -> f32 {
        *self.a.hover_anim.get(&id).unwrap_or(&0.)
    }
    fn press(&self, id: Action) -> f32 {
        *self.a.press_anim.get(&id).unwrap_or(&0.)
    }
    fn ring(&self, id: Action, b: R, rad: f32) {
        if self.a.keyboard && self.a.focus == Some(id) {
            self.d.box_(b.inset(2.), rad, 0, PRIMARY);
        }
    }
    fn shadow(&self, b: R, rad: f32, level: f32) {
        for i in (1..=4).rev() {
            let v = i as f32 * level;
            self.d.box_(
                b.inset(-v * 0.6).shift(0., v * 0.75),
                rad + v * 0.6,
                with_alpha(INK, 3),
                0,
            );
        }
    }
    fn button(&mut self, id: Action, b: R, s: &str, icon: &str, kind: Button) {
        if kind != Button::Disabled {
            self.hit(id, b);
        }
        self.draw_button(id, b, s, icon, kind);
    }
    fn draw_button(&self, id: Action, b: R, s: &str, icon: &str, kind: Button) {
        let disabled = kind == Button::Disabled;
        if !self.d.g.visible(b.inset(-2.)) {
            return;
        }
        let h = if disabled { 0. } else { self.hover(id) };
        let p = if disabled { 0. } else { self.press(id) };
        let (bg, ink, border) = match kind {
            Button::Primary => (mix(PRIMARY, PRIMARY_HOVER, h), PAPER, 0),
            Button::Danger => (mix(DANGER, 0xffb91c1c, h), PAPER, 0),
            Button::Secondary => (mix(PAPER, SOFT, h), INK, LINE),
            Button::Accent => (mix(PRIMARY_SOFT, PRIMARY_TINT, h), PRIMARY, 0),
            Button::Soft => (mix(SOFT, LINE, h), INK, 0),
            Button::Disabled => (SOFT, DISABLED, 0),
            Button::Quiet => (mix(with_alpha(HOVER, 0), HOVER, h), MUTED, 0),
        };
        let radius = if b.h <= 32. { 6. } else { 8. };
        self.d.box_(
            b,
            radius,
            mix(
                bg,
                match kind {
                    Button::Primary => PRIMARY_PRESSED,
                    Button::Danger => 0xff991b1b,
                    _ => LINE,
                },
                p,
            ),
            border,
        );
        if icon.is_empty() {
            self.d.label(b, s, Text::BODY, ink, 1)
        } else {
            let size = 16.;
            let group = if s.is_empty() {
                size
            } else {
                (size + 6. + self.d.text_width(s, Text::BODY).ceil()).min(b.w - 8.)
            };
            let x = b.x + (b.w - group) / 2.;
            let y = b.y + (b.h - size) / 2.;
            let saved = self.d.g.save();
            self.d.g.translate(x + 8., y + 8.);
            if icon == "refresh" {
                self.d.g.rotate(35. * h);
            }
            self.d.icon(
                icon,
                r(
                    -8. + if icon == "back" { -2. * h } else { 0. },
                    -8. + if icon == "download" { 2. * h } else { 0. },
                    size,
                    size,
                ),
                ink,
            );
            self.d.g.restore(saved);
            if !s.is_empty() {
                self.d.label(
                    r(x + 22., b.y, b.x + b.w - x - 25., b.h),
                    s,
                    Text::BODY,
                    ink,
                    0,
                );
            }
        }
        if !disabled {
            self.ring(id, b, radius);
        }
    }
    fn path_link(&mut self, id: PathId, b: R, value: &str) {
        if value.is_empty() || b.h <= 0. || b.w <= 0. {
            return;
        }
        let action = PathLink(id);
        self.hit(action, b);
        let clickable = self.a.can_open_path(id);
        self.a.links.draw(
            self.d,
            id,
            b,
            value,
            clickable,
            self.a.hover == Some(action),
        );
        self.ring(action, b.inset(-3.), 4.);
    }
    fn value_height(&mut self, id: PathId, width: f32, value: &str) -> f32 {
        31. + self.a.links.height(self.d, id, width - 20., value)
    }
    fn value_header(&self, b: R, label: &str) {
        self.d.box_(b, 10., SOFT, 0);
        self.d.label(
            r(b.x + 10., b.y + 3., b.w - 20., 23.),
            label,
            Text::NOTE,
            MUTED,
            0,
        );
    }
    fn value_block(&mut self, id: PathId, b: R, label: &str, value: &str) {
        self.value_header(b, label);
        self.path_link(id, r(b.x + 10., b.y + 27., b.w - 20., b.h - 31.), value);
    }
    fn field(&mut self, id: Action, b: R, placeholder: &str) {
        self.hit(id, b);
        self.d.box_(
            b,
            10.,
            PAPER,
            if self.a.active_edit == Some(id) {
                PRIMARY
            } else {
                BORDER
            },
        );
        let left = if id == Search {
            self.d
                .icon("search", r(b.x + 10., b.y + 8., 17., 17.), MUTED);
            33.
        } else {
            9.
        };
        let inner = r(b.x + left, b.y + 3., b.w - left - 7., b.h - 6.);
        if self.a.active_edit == Some(id) {
            self.a.edit = Some((id, inner));
        } else {
            let text = self.a.value(id);
            self.d.label(
                inner,
                if text.is_empty() { placeholder } else { text },
                Text::BODY,
                if text.is_empty() { MUTED } else { INK },
                0,
            );
        }
        self.ring(id, b, 10.);
    }
    pub fn shell(&mut self) {
        let (w, h) = (self.w, self.h);
        let title = if w < 790. { 44. } else { 51. };
        self.a.title_h = title;
        self.d.box_(r(0., 0., w, h), 0., BG, 0);
        self.d.line(0., title, w, title, LINE, 1.);
        if let Some(logo) = &self.d.assets.logo {
            self.d.g.image(
                logo,
                r(15., (title - 28.) / 2., 28., 28.),
                r(0., 0., 96., 96.),
            );
        }
        self.d
            .label(r(51., 0., 100., title), "Cart", Text::HEADLINE, INK, 0);
        for (i, (id, icon)) in [(Min, "min"), (Max, "max"), (Close, "close")]
            .into_iter()
            .enumerate()
        {
            let b = r(w - 132. + i as f32 * 44., 0., 44., title);
            self.hit(id, b);
            self.d.box_(
                b,
                0.,
                mix(
                    BG,
                    if id == Close { 0xffc42b1c } else { LINE },
                    self.hover(id),
                ),
                0,
            );
            self.d.icon(
                icon,
                r(b.x + 15., b.y + (title - 14.) / 2., 14., 14.),
                if id == Close {
                    mix(MUTED, PAPER, self.hover(id))
                } else {
                    MUTED
                },
            );
        }
        let side = w >= 790.;
        let nav = if side {
            r(0., title, 160., h - title - 31.)
        } else {
            r(0., title, w, 42.)
        };
        self.d.box_(nav, 0., SIDE, 0);
        if side {
            self.d.line(160., title, 160., h - 31., LINE, 1.)
        } else {
            self.d.line(0., title + 42., w, title + 42., LINE, 1.)
        }
        for (i, (id, s, ic)) in [
            (Home, "本机工具", "tools"),
            (Project, "项目", "folder"),
            (Settings, "设置", "settings"),
        ]
        .into_iter()
        .enumerate()
        {
            let b = if side {
                r(10., title + 19. + 52. * i as f32, 140., 46.)
            } else {
                r(10. + i as f32 * 125., title + 4., 120., 34.)
            };
            let active = matches!(
                (id, self.a.page),
                (Home, Page::Home | Page::Detail)
                    | (Project, Page::Project)
                    | (Settings, Page::Settings)
            );
            self.hit(id, b);
            let hov = self.hover(id).max(self.press(id));
            if active {
                self.shadow(b, 9., 0.6);
            }
            self.d
                .box_(b, 9., if active { PAPER } else { mix(SIDE, HOVER, hov) }, 0);
            self.d.icon(
                ic,
                r(b.x + 13., b.y + (b.h - 18.) / 2., 18., 18.),
                if active { PRIMARY } else { MUTED },
            );
            self.d
                .label(r(b.x + 42., b.y, b.w - 43., b.h), s, Text::NAV, INK, 0);
            self.ring(id, b, 9.);
        }
        let by = h - 31.;
        self.d.box_(r(0., by, w, 31.), 0., mix(BG, SIDE, 0.4), 0);
        self.d.line(0., by, w, by, LINE, 1.);
        let project_notice = (self.a.page == Page::Project)
            .then(|| self.a.projects.notice.as_ref())
            .flatten();
        let project_error = (self.a.page == Page::Project)
            .then(|| {
                project_notice
                    .filter(|(_, failed)| *failed)
                    .map(|(message, _)| message.as_str())
                    .or(self.a.projects.error())
                    .or(self.a.inventory_error.as_deref())
                    .or(self.a.globals_error.as_deref())
            })
            .flatten();
        self.d.box_(
            r(13., by + 13., 6., 6.),
            3.,
            if project_error.is_some() {
                DANGER
            } else {
                SUCCESS
            },
            0,
        );
        let status = project_error
            .or_else(|| project_notice.map(|(message, _)| message.as_str()))
            .unwrap_or(&self.a.status);
        self.d.label(
            r(
                25.,
                by + (1. - self.a.status_t) * 6.,
                w - if project_error.is_some() { 194. } else { 143. },
                30.,
            ),
            status,
            Text::CAPTION,
            if project_error.is_some() {
                DANGER
            } else {
                MUTED
            },
            0,
        );
        if project_error.is_some() {
            self.button(
                ProjectDiagnostic,
                r(w - 165., by + 3., 50., 25.),
                "详情",
                "",
                Button::Accent,
            );
        }
        self.d.line(w - 108., by + 8., w - 108., by + 23., LINE, 1.);
        self.button(
            Log,
            r(w - 105., by + 3., 102., 25.),
            "操作日志",
            "log",
            Button::Quiet,
        );
    }
    pub fn content(&self) -> R {
        if self.w >= 790. {
            r(161., 51., self.w - 161., self.h - 82.)
        } else {
            r(0., 86., self.w, self.h - 117.)
        }
    }
    pub fn page(&mut self) {
        let b = self.content();
        self.clip = b;
        let saved = self.d.g.save();
        self.d.g.clip(b);
        self.d.box_(b, 0., BG, 0);
        let pad = if self.w <= 660. { 12. } else { 22. };
        let area = r(b.x + pad, b.y + 10., b.w - 2. * pad, b.h - 20.);
        match self.a.page {
            Page::Home => self.home(area),
            Page::Detail => self.detail(area),
            Page::Project => self.project(area),
            Page::Settings => self.settings(area),
        }
        self.d.g.restore(saved);
    }
    fn home(&mut self, b: R) {
        let compact = b.h < 385.;
        let pager = self.a.last_home_page() > 0;
        let head = if compact && !pager && self.a.inventory_error.is_none() && !self.a.local_loading
        {
            51.
        } else {
            75.
        };
        self.d.label(
            r(b.x, b.y, b.w - 170., if compact { 39. } else { 42. }),
            "本机工具",
            if compact { Text::HEADLINE } else { Text::PAGE },
            INK,
            0,
        );
        let installed = self
            .a
            .local
            .iter()
            .enumerate()
            .filter(|(i, versions)| {
                versions
                    .iter()
                    .any(|version| self.a.is_installed(*i, version))
            })
            .count();
        if head > 51. {
            let status = if self.a.local_loading {
                "正在读取本机工具…".into()
            } else if let Some(error) = &self.a.inventory_error {
                error.clone()
            } else if installed == 0 {
                "本机尚未安装工具".into()
            } else {
                format!("{installed} 个已安装 · {} 个工具", self.a.tools.len())
            };
            self.d.label(
                r(b.x, b.y + 40., b.w - if pager { 155. } else { 0. }, 24.),
                &status,
                Text::NOTE,
                MUTED,
                0,
            );
        }
        self.button(
            Refresh,
            r(b.x + b.w - 154., b.y + 6., 36., 36.),
            "",
            "refresh",
            if self.a.local_loading || self.a.global_work {
                Button::Disabled
            } else {
                Button::Soft
            },
        );
        self.button(
            Pick,
            r(b.x + b.w - 110., b.y + 6., 110., 36.),
            "安装版本",
            "download",
            Button::Primary,
        );
        if pager {
            let x = b.x + b.w - 127.;
            self.button(
                PreviousTools,
                r(x, b.y + 43., 28., 26.),
                "",
                "back",
                if self.a.home_page > 0 {
                    Button::Secondary
                } else {
                    Button::Disabled
                },
            );
            self.d.label(
                r(x + 31., b.y + 43., 65., 26.),
                &format!("{} / {}", self.a.home_page + 1, self.a.last_home_page() + 1),
                Text::NOTE,
                MUTED,
                1,
            );
            self.button(
                NextTools,
                r(x + 99., b.y + 43., 28., 26.),
                "",
                "next",
                if self.a.home_page < self.a.last_home_page() {
                    Button::Secondary
                } else {
                    Button::Disabled
                },
            );
        }
        let gap = if compact { 9. } else { 14. };
        let cw = (b.w - gap) / 2.;
        let ch = ((b.h - head - gap - 4.) / 2.).min(176.);
        let first = self.a.home_page * HOME_TOOLS;
        for (slot, i) in (first..self.a.tools.len()).take(HOME_TOOLS).enumerate() {
            let id = Tool(i);
            let origin = r(
                b.x + (slot % 2) as f32 * (cw + gap),
                b.y + head + (slot / 2) as f32 * (ch + gap),
                cw,
                ch,
            );
            self.hit(id, origin);
            if !self.d.g.visible(origin.inset(-12.)) {
                continue;
            }
            let hover = self.hover(id);
            let a = origin.shift(0., -2. * hover).inset(self.press(id) * 1.5);
            let rad = if compact { 13. } else { 19. };
            self.shadow(a, rad, 0.65 + hover);
            self.d.tool_panel(
                a,
                rad,
                mix(LINE, PRIMARY, hover),
                r(a.x + a.w * 0.34, a.y - a.h * 0.5, a.w * 0.92, a.h * 1.8),
            );
            let foot = if compact { 29. } else { 38. };
            let top = r(a.x, a.y, a.w, a.h - foot);
            let art = (top.h - 4.).min(a.w * 0.35).min(128.);
            self.d.art(
                i,
                r(
                    a.x + a.w - art - 7.,
                    top.y + (top.h - art) / 2. - 2. * hover,
                    art,
                    art,
                ),
                3. * hover,
            );
            let tx = a.x + 15.;
            let tw = a.w - art - 22.;
            let ty = top.y + (top.h - if compact { 78. } else { 105. }) / 2.;
            self.d.label(
                r(tx, ty, tw, if compact { 31. } else { 34. }),
                &self.a.tools[i].name,
                if compact { Text::HEADLINE } else { Text::TOOL },
                INK,
                0,
            );
            if !compact {
                self.d.label(
                    r(tx, ty + 34., tw, 19.),
                    self.a.tools[i].source,
                    Text::NOTE,
                    TOOL_NOTE,
                    0,
                );
            }
            let gy = ty + if compact { 33. } else { 60. };
            let global = self.a.global_label(i);
            let current = self.a.is_current(i, &global);
            let placeholder = !current && !global.chars().any(|c| c.is_ascii_digit());
            self.d
                .label(r(tx, gy, tw, 17.), "全局版本", Text::NOTE, TOOL_NOTE, 0);
            self.d.label(
                r(tx, gy + 17., tw, 28.),
                &global,
                if current {
                    Text::HEADLINE
                } else if placeholder {
                    Text::BODY
                } else {
                    Text::ITEM
                },
                if placeholder { TOOL_NOTE } else { INK },
                0,
            );
            let s = self.d.g.save();
            self.d.g.clip(r(a.x, a.y + a.h - foot, a.w, foot));
            self.d.box_(a.inset(1.), rad, with_alpha(PAPER, 204), 0);
            self.d.g.restore(s);
            let divider = a.y + a.h - foot;
            self.d
                .line(a.x + 1., divider, a.x + a.w - 1., divider, LINE, 1.);
            self.d.label(
                r(tx, a.y + a.h - foot, a.w - 66., foot),
                &if self.a.local_loading {
                    "正在读取…".into()
                } else if self.a.inventory_error.is_some() {
                    "本机清单不可用".into()
                } else if self.a.local[i].is_empty() {
                    if i < HOME_TOOLS {
                        "尚未安装 · 查看版本"
                    } else {
                        "尚未安装"
                    }
                    .into()
                } else {
                    let count = self.a.local[i]
                        .iter()
                        .filter(|v| self.a.is_installed(i, v))
                        .count();
                    let unavailable = self.a.local[i].len() - count;
                    if unavailable == 0 {
                        format!("已安装 {count} 个版本")
                    } else {
                        format!("{count} 个已安装 · {unavailable} 个失效")
                    }
                },
                Text::NOTE,
                INK,
                0,
            );
            let dot = foot - 12.;
            let circle = r(a.x + a.w - dot - 11., a.y + a.h - foot + 6., dot, dot);
            self.d
                .box_(circle, dot / 2., mix(PRIMARY_SOFT, INK, hover), 0);
            self.d
                .icon("next", circle.inset(dot * 0.25), mix(INK, PAPER, hover));
            self.ring(id, a, rad);
        }
    }
    fn detail(&mut self, b: R) {
        let i = self.a.tool;
        let compact = b.h < 390.;
        let bar = if compact { 28. } else { 31. };
        self.button(
            Back,
            r(b.x - 4., b.y, 109., bar),
            if self.a.detail_from_project {
                "项目"
            } else {
                "本机工具"
            },
            "back",
            Button::Quiet,
        );
        if i < HOME_TOOLS {
            self.button(
                Import,
                r(b.x + b.w - 103., b.y, 103., bar),
                "导入 ZIP",
                "plus",
                Button::Quiet,
            );
        }
        if self.a.global(i).is_some() {
            self.button(
                UndoGlobal,
                r(b.x + b.w - 277., b.y, 126., bar),
                "撤销全局设置",
                "",
                Button::Quiet,
            );
        }
        let hh = if compact { 61. } else { 99. };
        let hero = r(b.x, b.y + bar + 6., b.w, hh);
        self.d.tool_panel(
            hero,
            17.,
            LINE,
            r(
                hero.x - hero.w * 0.21,
                hero.y - hh * 0.8,
                hero.w * 0.56,
                hh * 2.7,
            ),
        );
        let sz = hh * 0.85;
        self.d
            .art(i, r(hero.x + 10., hero.y + (hh - sz) / 2., sz, sz), 0.);
        self.d.label(
            r(
                hero.x + sz + 23.,
                hero.y + hh * 0.12,
                b.w - sz - 210.,
                hh * 0.46,
            ),
            &self.a.tools[i].name,
            if compact { Text::HEADLINE } else { Text::TOOL },
            INK,
            0,
        );
        self.d.label(
            r(
                hero.x + sz + 23.,
                hero.y + hh * 0.54,
                b.w - sz - 205.,
                hh * 0.33,
            ),
            self.a.tools[i].source,
            Text::NOTE,
            TOOL_NOTE,
            0,
        );
        let gx = hero.x + hero.w - 153.;
        self.d
            .line(gx, hero.y + hh * 0.2, gx, hero.y + hh * 0.8, BORDER, 1.);
        self.d.label(
            r(gx + 16., hero.y + hh * 0.12, 133., hh * 0.33),
            "账户全局版本",
            Text::NOTE,
            TOOL_NOTE,
            0,
        );
        let gv = self.a.global_label(i);
        let gv_current = self.a.is_current(i, &gv);
        let gv_placeholder = !gv_current && !gv.chars().any(|c| c.is_ascii_digit());
        self.d.label(
            r(gx + 16., hero.y + hh * 0.4, 133., hh * 0.5),
            &gv,
            if gv_current {
                Text::HEADLINE
            } else if gv_placeholder {
                Text::BODY
            } else {
                Text::ITEM
            },
            if gv_placeholder { TOOL_NOTE } else { INK },
            0,
        );
        let tabs = hero.y + hh + 5.;
        let th = if compact { 32. } else { 39. };
        self.d.line(b.x, tabs + th, b.x + b.w, tabs + th, LINE, 1.);
        for (id, x, s) in [(Local, b.x, "已安装"), (Official, b.x + 110., "官方版本")] {
            if id == Official && i >= HOME_TOOLS {
                continue;
            }
            let t = r(x, tabs, 101., th);
            self.hit(id, t);
            let selected = self.a.official == (id == Official);
            self.d
                .box_(t.inset(2.), 8., mix(BG, SOFT, self.hover(id)), 0);
            self.d.label(
                if id == Local { r(x, tabs, 66., th) } else { t },
                s,
                Text::NAV,
                if selected { INK } else { MUTED },
                1,
            );
            if id == Local {
                let badge = r(x + 68., tabs + (th - 20.) / 2., 25., 20.);
                self.d
                    .box_(badge, 7., if selected { PRIMARY_SOFT } else { SOFT }, 0);
                self.d.label(
                    badge,
                    &self.a.local[i]
                        .iter()
                        .filter(|v| self.a.is_installed(i, v))
                        .count()
                        .to_string(),
                    Text::NOTE,
                    if selected { PRIMARY } else { MUTED },
                    1,
                );
            }
            let strength = if selected {
                self.a.tab_t
            } else {
                1. - self.a.tab_t
            };
            self.d.box_(
                r(x + 50. - 45. * strength, tabs + th - 2., 90. * strength, 3.),
                1.5,
                PRIMARY,
                0,
            );
            self.ring(id, t, 8.);
        }
        let mut y = tabs + th + 9.;
        let v = self.a.versions();
        let mut empty_message = "本机尚未安装此工具";
        let mut clear_search = false;
        if self.a.official {
            let catalog = self
                .a
                .catalog()
                .expect("only built-in tools have an official tab");
            let work = catalog.work;
            let can_refresh = self.a.root.is_ok() && work.is_none();
            let refresh_label = if work == Some(CatalogWork::Refresh) {
                "正在刷新…"
            } else {
                "刷新官方版本"
            };
            let mut cache_status = match (
                catalog.data.oldest_age_minutes,
                catalog.data.cached_sections,
            ) {
                (Some(age), n) if n > 1 => format!("{n} 个系列 · 最旧缓存 {age} 分钟前"),
                (Some(age), _) => format!("缓存更新于 {age} 分钟前"),
                _ if self.a.root.is_err() => "安装根目录不可用".into(),
                _ if work == Some(CatalogWork::Read) => "正在读取缓存…".into(),
                _ if catalog.data.read_errors.is_empty() => "无官方版本缓存".into(),
                _ => "无法读取版本缓存".into(),
            };
            let mut failed = !catalog.data.read_errors.is_empty();
            if catalog.data.cached_sections > 0 && failed {
                cache_status.push_str(" · 部分缓存读取失败");
            }
            if work != Some(CatalogWork::Refresh)
                && let Some((status, refresh_failed)) = &catalog.refresh_notice
                && *refresh_failed
            {
                cache_status = format!("{status} · {cache_status}");
                failed = true;
            }
            empty_message = if self.a.root.is_err() {
                "请先配置 CART_INSTALL_ROOT"
            } else if !catalog.data.packages.is_empty() {
                clear_search = true;
                "没有找到匹配的版本"
            } else if catalog.data.cached_sections > 0 {
                "缓存中没有 Windows x64 版本"
            } else if work == Some(CatalogWork::Refresh) {
                "正在获取官方版本…"
            } else if work == Some(CatalogWork::Read) {
                "正在读取官方版本缓存…"
            } else if !catalog.data.read_errors.is_empty() {
                "版本缓存无法读取，可刷新重试"
            } else {
                "暂无缓存，可刷新获取官方版本"
            };
            self.button(
                RefreshOfficial,
                r(b.x + b.w - 155., tabs + 1., 155., th - 3.),
                refresh_label,
                "refresh",
                if can_refresh {
                    Button::Secondary
                } else {
                    Button::Disabled
                },
            );
            self.d.label(
                r(b.x + 220., tabs, b.w - 387., th),
                &cache_status,
                Text::NOTE,
                if failed { DANGER } else { MUTED },
                2,
            );
            self.field(Search, r(b.x, y, b.w - 348., 32.), "搜索版本号或系列");
            self.switch(
                Exact,
                r(b.x + b.w - 336., y, 112., 32.),
                "精确匹配",
                self.a.exact,
            );
            self.d.label(
                r(b.x + b.w - 204., y, 204., 32.),
                &format!("{} 个版本 · Windows x64 · ZIP", v.len()),
                Text::NOTE,
                MUTED,
                2,
            );
            y += 44.;
        } else if self.a.inventory_error.is_some() {
            empty_message = "无法读取本机清单，请返回首页刷新";
        } else if self.a.local_loading {
            empty_message = "正在读取本机工具…";
        }
        let rh = if compact {
            42.
        } else if self.a.official {
            51.
        } else {
            56.
        };
        let area = r(b.x, y, b.w, b.y + b.h - y);
        let vis = ((area.h - 2.) / rh).floor().max(1.) as usize;
        let rows = v.len().min(vis);
        let panel = r(
            b.x,
            y,
            b.w,
            if rows == 0 {
                82.
            } else {
                rows as f32 * rh + 2.
            },
        );
        self.d.box_(panel, 15., PAPER, LINE);
        let max_offset = v.len().saturating_sub(vis);
        self.a.version_rows = vis;
        self.a.scroll = self.a.scroll.min(max_offset);
        let gutter = if max_offset > 0 { 20. } else { 0. };
        let s = self.d.g.save();
        self.d.g.clip(area);
        if v.is_empty() {
            self.d
                .label(r(b.x, y + 3., b.w, 32.), empty_message, Text::NAV, INK, 1);
            if clear_search || (!self.a.official && i < HOME_TOOLS) {
                self.button(
                    if clear_search { Clear } else { Official },
                    r(b.x + b.w / 2. - 54., y + 40., 108., 31.),
                    if clear_search {
                        "清除筛选"
                    } else {
                        "浏览官方版本"
                    },
                    "",
                    Button::Secondary,
                );
            }
        }
        for (k, ver) in v.iter().enumerate().skip(self.a.scroll).take(rows) {
            let yy = y + 1. + (k - self.a.scroll) as f32 * rh;
            let row = r(b.x + 2., yy, b.w - 4. - gutter, rh);
            let installed = self.a.is_installed(i, ver);
            let recent = installed && self.a.just_installed(i, ver);
            let current = self.a.is_current(i, ver);
            let id = self.a.row_action(k);
            self.hit(id, row);
            let global = self.a.global_action(k);
            let focused =
                self.a.keyboard && (self.a.focus == Some(id) || self.a.focus == Some(global));
            let opacity = if focused { 1. } else { self.hover(id) };
            let fill = if recent {
                0xffdef7e7
            } else if current {
                0xfff0fdf4
            } else {
                mix(PAPER, PRIMARY_SOFT, opacity)
            };
            if recent || current || opacity > 0. {
                self.d.box_(row.inset(1.), 10., fill, 0);
            }
            if k > self.a.scroll {
                self.d
                    .line(b.x + 1., yy, b.x + b.w - 1. - gutter, yy, LINE, 1.);
            }
            if current {
                self.d.icon(
                    "check",
                    r(b.x + 16., yy + (rh - 16.) / 2., 16., 16.),
                    SUCCESS,
                );
            }
            self.d
                .label(r(b.x + 40., yy, 150., rh), ver, Text::VERSION, INK, 0);
            let right = b.x + b.w - 12. - gutter;
            if current {
                let badge = if self.a.official {
                    r(b.x + 196., yy, 100., rh)
                } else {
                    r(right - 145., yy, 100., rh)
                };
                self.d.label(
                    badge,
                    "全局使用中",
                    Text::NOTE,
                    SUCCESS,
                    if self.a.official { 0 } else { 2 },
                );
            }
            if !current && (self.a.official == installed) {
                self.d.label(
                    r(b.x + 196., yy, 120., rh),
                    if recent {
                        "✓ 本次已安装"
                    } else if installed {
                        "● 已安装"
                    } else {
                        "缺少可执行文件"
                    },
                    Text::NOTE,
                    if installed { SUCCESS } else { DANGER },
                    0,
                );
            }
            if self.a.official {
                let replace = self.a.installation(i, ver).is_some();
                let button = r(right - 96., yy + (rh - 31.) / 2., 96., 31.);
                if opacity > 0. {
                    // The whole official row already owns this action.
                    self.draw_button(
                        id,
                        button,
                        if replace { "重新安装" } else { "安装" },
                        if replace { "" } else { "download" },
                        if replace {
                            Button::Quiet
                        } else {
                            Button::Secondary
                        },
                    );
                    self.fade_action(button, fill, opacity);
                }
            } else {
                if installed && !current && !self.a.local_loading {
                    let button = r(right - 138., yy + (rh - 30.) / 2., 89., 30.);
                    self.hit(global, button);
                    if opacity > 0. {
                        self.draw_button(global, button, "设为全局", "", Button::Secondary);
                        self.fade_action(button, fill, opacity);
                    }
                }
                // The row itself opens the details; the chevron only signals that.
                self.d.icon(
                    "next",
                    r(right - 16., yy + (rh - 14.) / 2., 14., 14.),
                    mix(MUTED, INK, self.hover(id)),
                );
            }
            self.ring(id, row, 10.);
        }
        self.d.g.restore(s);
        if self.a.tab_t < 1. {
            self.d.box_(
                r(b.x, tabs + th + 3., b.w, b.y + b.h - tabs - th - 3.),
                0.,
                with_alpha(BG, ((1. - self.a.tab_t) * 210.) as u8),
                0,
            );
        }
        if max_offset > 0 {
            let track = r(panel.x + panel.w - 20., panel.y + 7., 18., panel.h - 14.);
            let height = (track.h * vis as f32 / v.len() as f32).max(16.);
            let offset = (track.h - height) * self.a.scroll as f32 / max_offset as f32;
            let thumb = r(track.x, track.y + offset, track.w, height);
            self.d
                .box_(r(track.x + 6., track.y, 6., track.h), 3., LINE, 0);
            self.d
                .box_(r(thumb.x + 6., thumb.y, 6., thumb.h), 3., SCROLL_THUMB, 0);
            if self.a.modal.is_none() {
                self.a.version_scrollbar = Some(VersionScrollbar {
                    track,
                    thumb,
                    max_offset,
                });
            }
        }
    }
    fn fade_action(&self, b: R, fill: u32, opacity: f32) {
        if opacity < 1. {
            self.d.box_(
                b.inset(-1.),
                0.,
                with_alpha(fill, ((1. - opacity) * 255.) as u8),
                0,
            );
        }
    }
    fn overlay_arrows(&mut self, b: R) {
        let x = b.x + b.w - 20.;
        self.button(ScrollUp, r(x, b.y + 4., 17., 20.), "⌃", "", Button::Soft);
        self.button(
            ScrollDown,
            r(x, b.y + b.h - 24., 17., 20.),
            "⌄",
            "",
            Button::Soft,
        );
    }
    fn popover_scrollbar(&mut self, b: R, rows: usize, arrows: bool) {
        let max_offset = self.a.overlay_max_scroll;
        if max_offset == 0 {
            return;
        }
        let pad = if arrows { 28. } else { 4. };
        let track = r(b.x + b.w - 20., b.y + pad, 17., (b.h - 2. * pad).max(16.));
        let view = rows as f32 / (rows + max_offset) as f32;
        let height = (track.h * view).clamp(16., track.h);
        let top = (track.h - height) * self.a.overlay_scroll as f32 / max_offset as f32;
        let thumb = r(track.x, track.y + top, track.w, height);
        self.d
            .box_(r(track.x + 7., track.y, 3., track.h), 1.5, LINE, 0);
        self.d
            .box_(r(thumb.x + 7., thumb.y, 3., thumb.h), 1.5, SCROLL_THUMB, 0);
        self.a.overlay_scrollbar = Some(VersionScrollbar {
            track,
            thumb,
            max_offset,
        });
    }
    fn switch(&mut self, id: Action, b: R, s: &str, on: bool) {
        self.hit(id, b);
        let t = if on { 1. } else { 0. };
        let sw = r(b.x + b.w - 34., b.y + (b.h - 20.) / 2., 34., 20.);
        self.d.box_(sw.inset(-2. * self.hover(id)), 12., SOFT, 0);
        self.d.box_(sw, 10., mix(SWITCH_OFF, PRIMARY, t), 0);
        self.d.box_(
            r(sw.x + 3. + 14. * t, sw.y + 3., 14., 14.).inset(self.press(id)),
            7.,
            PAPER,
            0,
        );
        self.d.label(
            r(b.x, b.y, b.w - 42., b.h),
            s,
            Text::NOTE,
            if on { INK } else { MUTED },
            2,
        );
        self.ring(id, b, 10.);
    }
    fn check(&mut self, id: Action, b: R, s: &str, on: bool) {
        self.hit(id, b);
        let box_ = r(b.x, b.y + (b.h - 16.) / 2., 16., 16.);
        self.d.box_(
            box_,
            4.,
            if on { PRIMARY } else { PAPER },
            if on { PRIMARY } else { SCROLL_THUMB },
        );
        if on {
            self.d.icon("check", box_.inset(2.), PAPER);
        }
        self.d
            .label(r(b.x + 22., b.y, b.w - 22., b.h), s, Text::NOTE, MUTED, 0);
        self.ring(id, b, 5.);
    }
    fn project(&mut self, b: R) {
        let tight = b.h < 430.;
        let gap = if tight { 12. } else { 16. };
        let header = if tight { 51. } else { 68. };
        let bar = if tight { 42. } else { 56. };
        let split = b.y + header;
        let top = split + bar;
        let lw = ((b.w - gap) * 0.46).round();
        let right = r(b.x + lw + gap, top, b.w - lw - gap, b.y + b.h - top);
        let size = if tight { 26. } else { 32. };
        let mid = b.y + (header - if tight { 6. } else { 12. }) / 2.;
        self.d
            .icon("folder", r(b.x, mid - size / 2., size, size), MUTED);
        let directory = self.a.projects.directory.as_ref().ok();
        let name = directory.map_or_else(
            || "选择项目目录".into(),
            |path| {
                path.file_name()
                    .unwrap_or(path.as_os_str())
                    .to_string_lossy()
                    .into_owned()
            },
        );
        let path = directory
            .map(|path| path.to_string_lossy().into_owned())
            .unwrap_or_default();
        let x = b.x + size + 10.;
        let width = b.x + b.w - 166. - x;
        let font = if tight { Text::DIALOG } else { Text::HEADLINE };
        let title = r(
            x - 5.,
            b.y,
            (self.d.text_width(&name, font).ceil() + 36.).min(width),
            if tight { 26. } else { 30. },
        );
        self.project_picker(Projects, title, &name, font, INK);
        self.path_link(PathId::Project, r(x, title.y + title.h, width, 19.), &path);
        self.button(
            Refresh,
            r(b.x + b.w - 150., mid - 17., 34., 34.),
            "",
            "refresh",
            Button::Quiet,
        );
        self.button(
            Folder,
            r(b.x + b.w - 106., mid - 17., 106., 34.),
            "选择目录",
            "folder",
            Button::Secondary,
        );
        self.d.line(b.x, split, b.x + b.w, split, LINE, 1.);

        let y = split + (bar - 24.) / 2.;
        self.d
            .label(r(b.x, y, lw - 60., 24.), "项目工具", Text::SECTION, INK, 0);
        let summary = r(right.x, split, right.w, bar);
        let count = self.a.project_issues();
        if self.a.projects.busy() || self.a.local_loading {
            let label = if self.a.projects.planning {
                "正在检查安装要求…"
            } else if self.a.projects.writing {
                "正在更新项目…"
            } else {
                "正在读取…"
            };
            self.d.label(summary, label, Text::NOTE, MUTED, 2);
        } else if !self.a.projects.current_available() || self.a.inventory_error.is_some() {
            self.d
                .label(summary, "本目录安装状态不可用", Text::NOTE, DANGER, 2);
        } else if count > 0 {
            self.d.label(
                r(right.x, split, right.w - 136., bar),
                &format!("本目录有 {count} 项待处理"),
                Text::NOTE,
                MUTED,
                2,
            );
            self.button(
                InstallProjectAll,
                r(b.x + b.w - 124., y - 4., 124., 32.),
                "补齐本目录",
                "download",
                if self.a.project_can_install() {
                    Button::Primary
                } else {
                    Button::Disabled
                },
            );
        } else {
            self.d
                .label(summary, "本目录无需补齐", Text::NOTE, MUTED, 2);
        }
        self.project_tools(r(b.x, top, lw, right.h), y, tight);
        self.project_version(right, tight, count > 0);
    }

    fn project_picker(&mut self, id: Action, b: R, label: &str, font: Text, ink: u32) {
        let title = id == Projects;
        self.hit(id, b);
        let open = matches!(
            (id, self.a.modal),
            (Draft, Some(Modal::Draft)) | (Projects, Some(Modal::Projects))
        );
        let hover = if open { 1. } else { self.hover(id) };
        let border = if title { 0 } else { mix(LINE, MUTED, hover) };
        self.d.box_(
            b,
            7.,
            mix(if title { BG } else { PAPER }, SOFT, hover),
            border,
        );
        let pad = if title { 5. } else { 10. };
        self.d
            .label(r(b.x + pad, b.y, b.w - pad - 30., b.h), label, font, ink, 0);
        let saved = self.d.g.save();
        self.d.g.translate(b.x + b.w - 15., b.y + b.h / 2.);
        if open {
            self.d
                .g
                .rotate(180. * (self.a.start.elapsed().as_secs_f32() / 0.225).min(1.));
        }
        self.d.icon("down", r(-8., -8., 16., 16.), MUTED);
        self.d.g.restore(saved);
        self.ring(id, b, 7.);
    }

    fn project_tools(&mut self, b: R, y: f32, tight: bool) {
        let lw = b.w;
        let rh = if tight { 44. } else { 56. };
        let radius = if tight { 6. } else { 8. };
        let available = b.h - 8.;
        let rows = ((available / rh).floor() as usize).min(self.a.tools.len());
        self.a.projects.visible_rows = rows;
        let max_offset = self.a.tools.len().saturating_sub(rows);
        self.a.projects.row_offset = self.a.projects.row_offset.min(max_offset);
        if max_offset > 0 {
            self.button(
                ProjectUp,
                r(b.x + lw - 54., y, 24., 24.),
                "⌃",
                "",
                Button::Soft,
            );
            self.button(
                ProjectDown,
                r(b.x + lw - 26., y, 24., 24.),
                "⌄",
                "",
                Button::Soft,
            );
        }
        self.d.box_(
            r(b.x, b.y, lw, rh * rows as f32 + 8.),
            radius + 4.,
            PAPER,
            LINE,
        );
        for (row_index, i) in (self.a.projects.row_offset..).take(rows).enumerate() {
            let row = r(b.x + 4., b.y + 4. + rh * row_index as f32, lw - 8., rh);
            let id = ProjectTool(i);
            self.hit(id, row);
            self.d.box_(
                row.inset(1.),
                radius,
                if self.a.tool == i {
                    mix(PRIMARY_SOFT, PAPER, 0.2)
                } else {
                    mix(PAPER, SOFT, self.hover(id))
                },
                0,
            );
            if self.a.tool == i {
                self.d.box_(
                    r(row.x + 2., row.y + rh * 0.25, 3., rh * 0.5),
                    1.5,
                    PRIMARY,
                    0,
                );
            }
            self.d
                .art(i, r(row.x + 7., row.y + (rh - 33.) / 2., 33., 33.), 0.);
            let result = self.a.resolution(i);
            let just_installed = result.version.is_some_and(|version| {
                result.status == VersionStatus::Installed && self.a.just_installed(i, version)
            });
            self.d.label(
                r(row.x + 44., row.y + 1., row.w * 0.57 - 45., rh * 0.56),
                &self.a.tools[i].name,
                Text::SECTION,
                INK,
                0,
            );
            self.d.label(
                r(
                    row.x + 44.,
                    row.y + rh * 0.51,
                    row.w * 0.57 - 45.,
                    rh * 0.45,
                ),
                result.source,
                Text::CAPTION,
                MUTED,
                0,
            );
            self.d.label(
                r(row.x + row.w * 0.57, row.y + 1., row.w * 0.40, rh * 0.55),
                result.version.unwrap_or("—"),
                Text::NAV,
                INK,
                2,
            );
            self.d.label(
                r(
                    row.x + row.w * 0.57,
                    row.y + rh * 0.51,
                    row.w * 0.40,
                    rh * 0.45,
                ),
                if just_installed {
                    "刚安装"
                } else {
                    result.status.label()
                },
                Text::NOTE,
                project_status_color(result.status, just_installed),
                2,
            );
            self.ring(id, row, radius);
        }
    }

    fn project_version(&mut self, b: R, tight: bool, has_issues: bool) {
        let i = self.a.tool;
        let result = self.a.resolution(i);
        let status = result.status;
        let just_installed = result
            .version
            .is_some_and(|v| status == VersionStatus::Installed && self.a.just_installed(i, v));
        let source = match result.source {
            "当前目录" => "当前目录指定",
            "父目录" => "继承自父目录",
            "账户全局" => "来自账户全局",
            _ => "",
        };
        let inherited_install = result.source == "父目录" && status == VersionStatus::Missing;
        let own = self.a.own_project_entry();
        let has_override = own.is_some();
        let project_install = own.is_some_and(|v| {
            self.a.project_version_status(i, v.as_deref()) == VersionStatus::Missing
        });
        let ready = self.a.projects.current_available() && !self.a.projects.busy();
        let location = result.location.map(|p| p.into_owned());
        let version = result.version.unwrap_or(match status {
            VersionStatus::None => "本项目未使用",
            VersionStatus::Unavailable => "无法读取项目版本",
            _ => "未指定版本",
        });

        let pad = if tight { 10. } else { 16. };
        let x = b.x + pad;
        let w = b.w - pad * 2.;
        let has_action = project_install || inherited_install;
        let has_location = location.is_some();
        let path_height = LINE_HEIGHT * 2.;
        struct CardLayout {
            inset: f32,
            heading: f32,
            line: f32,
            button: f32,
            summary: f32,
            origin: f32,
            install: R,
            divider: f32,
            section: f32,
            picker: R,
            actions: f32,
            height: f32,
        }
        let layout = |tight_card: bool, dense: bool| {
            let inset = if dense {
                5.
            } else if tight_card {
                8.
            } else {
                16.
            };
            let heading = if dense {
                21.
            } else if tight_card {
                22.
            } else {
                28.
            };
            let line = if tight_card { 18. } else { 21. };
            let button = if dense {
                26.
            } else if tight_card {
                28.
            } else {
                34.
            };
            let gap = if dense {
                4.
            } else if tight_card {
                5.
            } else {
                8.
            };
            let summary = b.y + inset + heading;
            let origin = summary + if tight_card { 25. } else { 34. };
            let mut end = origin;
            if !source.is_empty() {
                end += line;
            }
            if has_location {
                end += path_height;
            }
            let install = r(x, end + if tight_card { 2. } else { 6. }, 126., button);
            if has_action {
                end = install.y + button;
            }
            let spacing = if dense {
                4.
            } else if tight_card {
                6.
            } else {
                12.
            };
            let divider = end + spacing;
            let section = divider + spacing;
            let picker = r(
                x,
                section
                    + if dense {
                        16.
                    } else if tight_card {
                        20.
                    } else {
                        26.
                    },
                w,
                if dense {
                    28.
                } else if tight_card {
                    30.
                } else {
                    36.
                },
            );
            let actions = picker.y + picker.h + gap;
            let height = actions + button + inset - b.y;
            CardLayout {
                inset,
                heading,
                line,
                button,
                summary,
                origin,
                install,
                divider,
                section,
                picker,
                actions,
                height,
            }
        };
        let mut tight_card = tight;
        let mut dense = tight && has_action;
        let mut card = layout(tight_card, dense);
        if card.height > b.h {
            tight_card = true;
            dense = false;
            card = layout(tight_card, dense);
            if card.height > b.h {
                dense = true;
                card = layout(tight_card, dense);
            }
        }
        let CardLayout {
            inset,
            heading,
            line,
            button,
            summary,
            origin,
            install,
            divider,
            section,
            picker,
            actions,
            height,
        } = card;
        self.d.box_(
            r(b.x, b.y, b.w, height),
            if tight_card { 10. } else { 12. },
            PAPER,
            LINE,
        );
        self.d.label(
            r(x, b.y + inset, w, heading),
            &format!("{} 版本设置", self.a.tools[i].name),
            Text::SECTION,
            INK,
            0,
        );
        self.d.label(
            r(x, summary, w - 90., origin - summary),
            version,
            if result.version.is_none() {
                Text::NAV
            } else if tight_card {
                Text::VERSION
            } else {
                Text::HEADLINE
            },
            INK,
            0,
        );
        self.d.label(
            r(x + w - 90., summary, 90., origin - summary),
            if just_installed {
                "刚安装"
            } else {
                status.label()
            },
            Text::NOTE,
            project_status_color(status, just_installed),
            2,
        );
        if !source.is_empty() {
            self.d
                .label(r(x, origin, w, line), source, Text::NOTE, MUTED, 0);
        }
        if let Some(path) = location {
            self.path_link(PathId::Source, r(x, origin + line, w, path_height), &path);
        }
        if project_install {
            self.button(
                InstallProject,
                install,
                "安装所需版本",
                "",
                if self.a.project_can_install() {
                    Button::Accent
                } else {
                    Button::Disabled
                },
            );
            self.button(
                ProjectOfficial,
                r(x + 132., install.y, 84., button),
                "官方版本",
                "",
                Button::Quiet,
            );
        } else if inherited_install {
            self.button(
                ProjectSource,
                install,
                "转到父配置目录",
                "",
                if ready {
                    Button::Secondary
                } else {
                    Button::Disabled
                },
            );
        }

        self.d.line(x, divider, x + w, divider, LINE, 1.);
        self.d.label(
            r(x, section, w, picker.y - section),
            "当前目录覆盖",
            Text::BODY,
            INK,
            0,
        );
        if self.a.modal == Some(Modal::Draft) || (ready && !self.a.project_choices().is_empty()) {
            let draft = self.a.draft.clone();
            let (label, ink) = if draft.is_empty() {
                ("选择本机版本", MUTED)
            } else {
                (draft.as_str(), INK)
            };
            self.project_picker(
                Draft,
                picker,
                label,
                if draft.is_empty() {
                    Text::BODY
                } else {
                    Text::BODY_MEDIUM
                },
                ink,
            );
        } else {
            self.d.box_(picker, 6., SOFT, 0);
            self.d.label(
                r(x + 10., picker.y, w - 20., picker.h),
                if ready {
                    "暂无可用的本机版本"
                } else {
                    "本机版本选择不可用"
                },
                Text::NOTE,
                MUTED,
                0,
            );
        }
        if has_override {
            self.button(
                Remove,
                r(x, actions, 80., button),
                "移除覆盖",
                "",
                if ready {
                    Button::Quiet
                } else {
                    Button::Disabled
                },
            );
        }
        if self.a.just_saved() {
            self.d.label(
                r(x + 84., actions, w - 184., button),
                "已保存",
                Text::NOTE,
                SUCCESS,
                2,
            );
        }
        self.button(
            Save,
            r(x + w - 92., actions, 92., button),
            "保存版本",
            "",
            if !self.a.can_save_project() {
                Button::Disabled
            } else if has_issues {
                Button::Accent
            } else {
                Button::Primary
            },
        );
    }
    fn settings(&mut self, b: R) {
        let tight = b.h < 390.;
        let hdr = if tight { 42. } else { 58. };
        self.d
            .label(r(b.x, b.y, 180., hdr), "设置", Text::PAGE, INK, 0);
        let status = self
            .a
            .settings_status
            .as_ref()
            .and_then(|status| status.as_ref().ok());
        let busy = self.a.settings_work;
        let managed = status.is_some_and(|state| state.managed);
        let has_cli = status.is_some_and(|state| state.cli);
        let has_directory = status.is_some();
        let directory = status
            .map(|state| state.directory.display().to_string())
            .unwrap_or_else(|| {
                self.a
                    .settings_status
                    .as_ref()
                    .and_then(|status| status.as_ref().err())
                    .cloned()
                    .unwrap_or_else(|| "正在读取…".into())
            });
        for (index, (action, name, icon, enabled)) in [
            (SettingsDetails, "查看详情", "", status.is_some()),
            (Diagnose, "项目诊断", "", has_cli && self.a.root.is_ok()),
            (
                Refresh,
                if busy { "处理中…" } else { "刷新状态" },
                "refresh",
                true,
            ),
        ]
        .into_iter()
        .enumerate()
        {
            self.button(
                action,
                r(
                    b.x + b.w - 304. + index as f32 * 103.,
                    b.y + (hdr - 36.) / 2.,
                    98.,
                    36.,
                ),
                name,
                icon,
                if busy || !enabled {
                    Button::Disabled
                } else {
                    Button::Quiet
                },
            );
        }
        let mut y = b.y + hdr + 3.;
        let rh = if tight { 44. } else { 61. };
        self.d.box_(r(b.x, y, b.w, 32. + 2. * rh), 16., PAPER, LINE);
        self.d.label(
            r(b.x + 15., y + 3., 180., 27.),
            "终端集成",
            Text::NOTE,
            MUTED,
            0,
        );
        y += 31.;
        for (i, (s, ic)) in [("PowerShell 自动切换", "terminal"), ("后台加速", "refresh")]
            .into_iter()
            .enumerate()
        {
            if i == 1 {
                self.d.line(b.x + 1., y, b.x + b.w - 1., y, LINE, 1.);
            }
            let setting = self.a.setting(i);
            let editable = setting.is_some_and(|setting| setting.editable);
            let loading = setting.is_none() && busy;
            self.setting_text(
                b.x,
                y,
                b.w - 150.,
                rh,
                s,
                setting.map_or(
                    if busy {
                        "正在读取…"
                    } else {
                        "无法读取设置"
                    },
                    |setting| setting.detail.as_str(),
                ),
                ic,
            );
            let sw = r(b.x + b.w - 60., y + (rh - 26.) / 2., 44., 26.);
            if editable && !busy {
                self.hit(Toggle(i), sw.inset(-4.));
            }
            let val = self.a.switches[i];
            self.d
                .box_(sw.inset(-2. * self.hover(Toggle(i))), 16., SOFT, 0);
            self.d.box_(sw, 13., mix(SWITCH_OFF, PRIMARY, val), 0);
            self.d.box_(
                r(sw.x + 4. + 18. * val, sw.y + 4., 18., 18.).inset(self.press(Toggle(i))),
                9.,
                PAPER,
                0,
            );
            self.ring(Toggle(i), sw.inset(-4.), 15.);
            self.d.label(
                r(sw.x - 80., y, 70., rh),
                if !editable {
                    if loading { "读取中" } else { "不可用" }
                } else if self.a.settings[i] {
                    "● 已启用"
                } else {
                    "● 已关闭"
                },
                Text::NOTE,
                if self.a.settings[i] { SUCCESS } else { MUTED },
                2,
            );
            y += rh;
        }
        y += 12.;
        let path_h = if tight { 64. } else { 77. };
        self.d
            .box_(r(b.x, y, b.w, 31. + path_h + rh), 16., PAPER, LINE);
        self.d.label(
            r(b.x + 15., y + 3., 200., 27.),
            "安装与工具规则",
            Text::NOTE,
            MUTED,
            0,
        );
        y += 31.;
        self.setting_text(b.x, y, b.w, path_h - 15., "安装位置", "", "folder");
        let root = self
            .a
            .root
            .as_ref()
            .map(|p| p.display().to_string())
            .map_err(Clone::clone);
        let ypos = y + path_h - 23.;
        for (id, title, value, valid, top) in [
            (
                PathId::Program,
                "程序目录",
                directory,
                has_directory,
                ypos - 19.,
            ),
            (
                PathId::Root,
                "CART_INSTALL_ROOT",
                root.clone().unwrap_or_else(|e| e),
                root.is_ok(),
                ypos,
            ),
        ] {
            let label_w = self.d.text_width(title, Text::NOTE).ceil() + 12.;
            self.d
                .label(r(b.x + 63., top, label_w, 19.), title, Text::NOTE, MUTED, 0);
            let area = r(b.x + 63. + label_w, top, b.w - 79. - label_w, 19.);
            if valid {
                self.path_link(id, area, &value);
            } else {
                self.d.label(area, &value, Text::NOTE, MUTED, 0);
            }
        }
        y += path_h;
        self.d.line(b.x + 1., y, b.x + b.w - 1., y, LINE, 1.);
        self.setting_text(
            b.x,
            y,
            b.w - 242.,
            rh,
            "工具规则",
            if managed {
                "规则文件位于工具目录。"
            } else {
                "安装后可同步启动器。"
            },
            "log",
        );
        self.button(
            Rules,
            r(b.x + b.w - 277., y + (rh - 32.) / 2., 133., 32.),
            "编辑 tools.toml…",
            "",
            if busy || self.a.root.is_err() {
                Button::Disabled
            } else {
                Button::Secondary
            },
        );
        self.button(
            Shims,
            r(b.x + b.w - 136., y + (rh - 32.) / 2., 120., 32.),
            "刷新工具启动器",
            "",
            if busy || !managed || self.a.root.is_err() {
                Button::Disabled
            } else {
                Button::Secondary
            },
        );
    }
    fn setting_text(&self, x: f32, y: f32, w: f32, h: f32, s: &str, desc: &str, ic: &str) {
        let box_ = r(x + 15., y + (h - 36.) / 2., 36., 36.);
        self.d.box_(box_, 12., SOFT, 0);
        self.d.icon(ic, box_.inset(8.), MUTED);
        self.d
            .label(r(x + 63., y + 1., w - 66., h * 0.55), s, Text::ITEM, INK, 0);
        self.d.label(
            r(x + 63., y + h * 0.53, w - 66., h * 0.42),
            desc,
            Text::NOTE,
            MUTED,
            0,
        );
    }
    pub fn popover(&mut self, m: Modal, t: f32) {
        let anchor = match m {
            Modal::Draft => Draft,
            Modal::Projects => Projects,
            _ => Folder,
        };
        let Some(b) = self
            .a
            .hits
            .iter()
            .find(|(id, _)| *id == anchor)
            .map(|v| v.1)
        else {
            return;
        };
        let folder = m == Modal::Folder;
        let items: Vec<String> = match m {
            Modal::Draft => self.a.project_choices(),
            Modal::Projects => self
                .a
                .projects
                .recent
                .iter()
                .map(|p| p.to_string_lossy().into_owned())
                .collect(),
            Modal::Folder => Vec::new(),
            _ => Vec::new(),
        };
        let rh = if folder {
            28.
        } else if m == Modal::Projects {
            47.
        } else {
            32.
        };
        let head = if folder { 54. } else { 6. };
        let foot = if folder {
            30.
        } else if m == Modal::Projects && !self.a.error.is_empty() {
            31.
        } else {
            6.
        };
        let width = if folder {
            560f32.min(self.w - 16.)
        } else if m == Modal::Draft {
            b.w.max(164.)
        } else {
            256.
        };
        let desired_rows = if folder {
            self.a.projects.tree.len.clamp(1, 14)
        } else {
            items.len().clamp(1, 4)
        };
        let (rows, height) = if folder {
            let mut rows = desired_rows;
            loop {
                let height = head + rows as f32 * rh + foot;
                let below = b.y + b.h + 5. + height <= self.h - 8.;
                let above = b.y - height - 5. >= 8.;
                if below || above || rows <= 1 {
                    break (rows, height);
                }
                rows -= 1;
            }
        } else {
            (desired_rows, head + desired_rows as f32 * rh + foot)
        };
        let anchor_x = if m == Modal::Projects {
            b.x
        } else {
            b.x + b.w - width
        };
        let x = anchor_x.clamp(8., (self.w - width - 8.).max(8.));
        let y = if b.y + b.h + 5. + height <= self.h - 8. {
            b.y + b.h + 5.
        } else if b.y - height - 5. >= 8. {
            b.y - height - 5.
        } else {
            (self.h - height - 8.).max(8.)
        };
        let panel = r(
            x,
            y + (1. - t) * if y < b.y { 5. } else { -5. },
            width,
            height,
        );
        self.a.hits.clear();
        self.a.edit = None;
        self.clip = r(0., 0., self.w, self.h);
        self.hit(Cancel, self.clip);
        self.shadow(panel, 13., 2.);
        self.d.box_(panel, 13., PAPER, BORDER);
        let yy = panel.y + head;
        if folder {
            self.field(
                Address,
                r(x + 10., panel.y + 10., width - 88., 34.),
                "输入或粘贴目录路径",
            );
            self.button(
                Locate,
                r(x + width - 72., panel.y + 10., 62., 34.),
                "定位",
                "",
                Button::Secondary,
            );
        }
        if items.is_empty() && m == Modal::Projects {
            self.d.label(
                r(x + 8., yy, width - 16., rh),
                "尚未选择目录",
                Text::NOTE,
                MUTED,
                1,
            );
        }
        if folder {
            self.a.projects.folder_area = Some(r(x, yy, width, rows as f32 * rh));
            let total = self.a.projects.tree.len;
            let max_scroll = total.saturating_sub(rows);
            self.a.overlay_max_scroll = max_scroll;
            self.a.overlay_scroll = self.a.overlay_scroll.min(max_scroll);
            if self.a.projects.tree.reveal_selected {
                if let Some(index) = self.a.projects.tree.selected_index() {
                    let start = self.a.overlay_scroll;
                    if index < start || index >= start + rows {
                        self.a.overlay_scroll = index.saturating_sub(rows / 3).min(max_scroll);
                    }
                    self.a.projects.tree.reveal_selected = false;
                } else if self.a.projects.tree.pending == 0 {
                    self.a.projects.tree.reveal_selected = false;
                }
            }
            let row_w = width
                - if self.a.overlay_max_scroll > 0 {
                    29.
                } else {
                    10.
                };
            for slot in 0..rows {
                let index = self.a.overlay_scroll + slot;
                let Some(entry) = self.a.projects.tree.row(index) else {
                    break;
                };
                let row = r(x + 5., yy + slot as f32 * rh, row_w, rh - 1.);
                if let Some(placeholder) = &entry.placeholder {
                    let tx = row.x + 26. + entry.depth as f32 * 16.;
                    let (label, ink) = match placeholder {
                        FolderPlaceholder::Loading => ("正在读取…".to_owned(), MUTED),
                        FolderPlaceholder::Error(error) => (format!("无法读取：{error}"), DANGER),
                    };
                    self.d.label(
                        r(tx, row.y, row.x + row.w - tx - 8., row.h),
                        &label,
                        Text::NOTE,
                        ink,
                        0,
                    );
                    continue;
                }
                let on = entry.selected;
                let row_id = FolderRow(entry.id);
                let toggle_id = FolderToggle(entry.id);
                self.hit(row_id, row);
                let indent = 2. + entry.depth as f32 * 16.;
                let toggle = r(row.x + indent, row.y, 22., row.h);
                if entry.has_children {
                    self.hit(toggle_id, toggle);
                }
                let hover = self.hover(row_id).max(self.hover(toggle_id));
                self.d.box_(
                    row,
                    7.,
                    if on {
                        PRIMARY_SELECTED
                    } else {
                        mix(PAPER, SOFT, hover)
                    },
                    0,
                );
                if entry.has_children {
                    self.d.icon(
                        if entry.expanded { "down" } else { "next" },
                        r(toggle.x + 4., row.y + (row.h - 14.) / 2., 14., 14.),
                        if on {
                            PRIMARY
                        } else {
                            mix(MUTED, INK, self.hover(toggle_id))
                        },
                    );
                }
                let label = if entry.depth == 0 {
                    entry.path.to_string_lossy().into_owned()
                } else {
                    entry
                        .path
                        .file_name()
                        .map(|name| name.to_string_lossy().into_owned())
                        .unwrap_or_else(|| entry.path.to_string_lossy().into_owned())
                };
                let tx = toggle.x + 24.;
                self.d.label(
                    r(tx, row.y, row.x + row.w - tx - 8., row.h),
                    &label,
                    Text::BODY,
                    INK,
                    0,
                );
                self.ring(row_id, row, 7.);
            }
            if self.a.overlay_max_scroll > 0 {
                let area = r(x, yy, width, rows as f32 * rh);
                self.overlay_arrows(area);
                self.popover_scrollbar(area, rows, true);
            }
            if self.a.error.is_empty() {
                self.d.label(
                    r(x + 12., panel.y + height - 26., width - 24., 20.),
                    if self.a.projects.navigating() {
                        "正在检查目录…"
                    } else {
                        "单击选中 · 双击确认 · 点击箭头展开或收起"
                    },
                    Text::CAPTION,
                    MUTED,
                    0,
                );
            } else {
                self.d.label(
                    r(x + 12., panel.y + height - 26., width - 24., 20.),
                    &self.a.error,
                    Text::NOTE,
                    DANGER,
                    0,
                );
            }
            return;
        }
        self.a.overlay_max_scroll = items.len().saturating_sub(rows);
        self.a.overlay_scroll = self.a.overlay_scroll.min(self.a.overlay_max_scroll);
        for (idx, s) in items
            .iter()
            .enumerate()
            .skip(self.a.overlay_scroll)
            .take(rows)
        {
            let id = if folder { FolderRow(idx) } else { Choice(idx) };
            let row = r(
                x + 5.,
                yy + (idx - self.a.overlay_scroll) as f32 * rh,
                width
                    - if self.a.overlay_max_scroll > 0 {
                        29.
                    } else {
                        10.
                    },
                rh - 1.,
            );
            let on = match m {
                Modal::Draft => *s == self.a.draft,
                Modal::Projects => {
                    self.a.projects.recent.get(idx) == self.a.projects.directory.as_ref().ok()
                }
                _ => false,
            };
            self.hit(id, row);
            self.d.box_(
                row,
                8.,
                if on {
                    PRIMARY_SOFT
                } else {
                    mix(PAPER, SOFT, self.hover(id))
                },
                0,
            );
            let label = if m == Modal::Projects {
                std::path::Path::new(s)
                    .file_name()
                    .and_then(|n| n.to_str())
                    .unwrap_or(s)
            } else {
                s
            };
            let draft = m == Modal::Draft;
            if !draft {
                self.d.icon(
                    "folder",
                    r(row.x + 7., row.y + (rh - 17.) / 2., 17., 17.),
                    if on { PRIMARY } else { MUTED },
                );
            }
            let tx = row.x + if draft { 14. } else { 32. };
            self.d.label(
                r(
                    tx,
                    row.y,
                    row.w - if draft { 48. } else { 63. },
                    if m == Modal::Projects { 26. } else { rh },
                ),
                label,
                if draft { Text::BODY_MEDIUM } else { Text::BODY },
                INK,
                0,
            );
            if m == Modal::Projects {
                self.path_link(PathId::Recent(idx), r(tx, row.y + 23., row.w - 44., 21.), s);
            }
            if on {
                self.d.icon(
                    "check",
                    r(row.x + row.w - 23., row.y + (rh - 15.) / 2., 15., 15.),
                    PRIMARY,
                );
            }
            self.ring(id, row, 8.);
        }
        if self.a.overlay_max_scroll > 0 {
            let area = r(x, yy, width, rows as f32 * rh);
            if m != Modal::Draft {
                self.overlay_arrows(area);
            }
            self.popover_scrollbar(area, rows, m != Modal::Draft);
        }
        if m == Modal::Projects && !self.a.error.is_empty() {
            self.d.label(
                r(x + 8., panel.y + height - 27., width - 16., 24.),
                &self.a.error,
                Text::NOTE,
                DANGER,
                0,
            );
        }
    }
    pub fn dialog(&mut self, m: Modal, t: f32) {
        self.a.hits.clear();
        self.a.edit = None;
        self.clip = r(0., 0., self.w, self.h);
        self.d
            .box_(self.clip, 0., with_alpha(INK, (64. * t) as u8), 0);
        let i = self.a.tool;
        let tool = self.a.tools[i].name.clone();
        let v = self.a.selected.clone();
        let reinstall = self.a.installation(i, &v).is_some();
        let verb = if reinstall { "重新安装" } else { "安装" };
        let w = 460f32.min(self.w - 28.);
        let cw = w - 42.;
        let head = 78.;
        let body_top = head + 13.;
        let path = self.a.install_path();
        let package = if path.is_some() && self.a.expanded {
            self.a.selected_package.as_ref().map(|pkg| {
                [
                    (PathId::Package, "文件名", Some(pkg.filename().to_owned())),
                    (PathId::Digest, "SHA-256", pkg.sha256().map(str::to_owned)),
                ]
            })
        } else {
            None
        };
        let mut install_height = body_top + 37. + 30. + 50.;
        // Leave room for at least one line of the target path and the footer.
        let package = package.map(|fields| {
            let max_height = ((self.h - 18. - install_height - 51.) / 2. - 6.).max(51.);
            fields.map(|(id, label, value)| {
                let height = value
                    .as_deref()
                    .map_or(51., |text| self.value_height(id, cw, text).min(max_height));
                install_height += height + 6.;
                (id, label, value, height)
            })
        });
        let path_height = if m == Modal::Install
            && let Some(path) = &path
        {
            // Keep the disclosure and footer in view as the path wraps.
            self.value_height(PathId::Target, cw, path)
                .min((self.h - 18. - install_height).max(51.))
        } else {
            0.
        };
        let (title, sub, height, accent): (String, &str, f32, bool) = match m {
            Modal::Pick => ("选择要安装的工具".into(), "", 272., false),
            Modal::Install => (
                format!("{verb} {tool} {v}"),
                "Windows x64 · ZIP",
                install_height + path_height,
                true,
            ),
            Modal::InstallProgress => {
                let task = self.a.task.as_ref().expect("active install task");
                let title = if task.close_offer {
                    "退出 Cart".into()
                } else if task.replace_path.is_some() {
                    "确认覆盖已有安装".into()
                } else {
                    task.title.clone()
                };
                (title, &task.target, 330., true)
            }
            Modal::InstallError => ("安装任务失败".into(), "", 330., true),
            Modal::Info => {
                let height =
                    self.a
                        .selected_installation
                        .clone()
                        .as_ref()
                        .map_or(220., |install| {
                            let home = install.home.to_string_lossy();
                            let exe = install.exe.to_string_lossy();
                            body_top
                                + self.value_height(PathId::Home, cw, &home)
                                + 6.
                                + self.value_height(PathId::Exe, cw, &exe)
                                + 50.
                                + if self.a.is_current(i, &v) { 39. } else { 0. }
                        });
                (format!("{tool} {v} 安装详情"), "本机安装记录", height, true)
            }
            Modal::Global => ("切换全局版本".into(), &tool, 256., true),
            Modal::UndoGlobal => ("撤销账户全局版本".into(), &tool, 218., true),
            Modal::Import => (
                format!("导入 {tool} ZIP"),
                "从本机压缩包导入工具",
                365.,
                true,
            ),
            Modal::Log => ("操作日志".into(), "本次会话", 335., false),
            Modal::Rules => ("编辑 tools.toml".into(), "保存前验证工具规则", 343., false),
            Modal::SettingsReport => (self.a.settings_report_title.clone(), "", 385., false),
            Modal::Folder => (
                "选择目录".into(),
                "输入 Windows 路径或浏览目录",
                369.,
                false,
            ),
            Modal::Projects => ("我的项目".into(), "已选择的目录", 298., false),
            Modal::Draft => ("改用本机版本".into(), &tool, 300., true),
            Modal::Remove => ("撤销当前目录覆盖".into(), &tool, 215., true),
            Modal::ProjectInstall => (
                "确认项目安装".into(),
                "当前目录 · 精确版本 · Windows x64",
                375.,
                false,
            ),
            Modal::ProjectDiagnostic => ("项目操作详情".into(), "", 315., false),
        };
        let h = height.min(self.h - 18.);
        let b = r((self.w - w) / 2., (self.h - h) / 2., w, h);
        let state = self.d.g.save();
        let zoom = 0.97 + 0.03 * t;
        self.d
            .g
            .translate(self.w / 2., self.h / 2. + 10. * (1. - t));
        self.d.g.scale(zoom, zoom);
        self.d.g.translate(-self.w / 2., -self.h / 2.);
        self.shadow(b, 22., 3.);
        self.d.box_(b, 22., PAPER, BORDER);
        let saved = self.d.g.save();
        self.d.g.clip(r(b.x, b.y, b.w, head));
        if accent {
            self.d
                .tool_panel(b.inset(1.), 21., 0, r(b.x - 97., b.y - 60., 280., 200.));
        } else {
            self.d.box_(b.inset(1.), 21., SOFT, 0);
        }
        self.d.g.restore(saved);
        let mark = r(b.x + 19., b.y + 15., 47., 47.);
        self.d.box_(mark, 14., 0xcfffffff, 0);
        if accent {
            self.d.art(i, mark.inset(2.), 0.);
        } else {
            self.d.icon(
                match m {
                    Modal::Pick => "download",
                    Modal::Projects | Modal::Folder => "folder",
                    _ => "log",
                },
                mark.inset(12.),
                MUTED,
            );
        }
        let tx = b.x + 79.;
        self.d.label(
            r(
                tx,
                b.y + if sub.is_empty() { 16. } else { 9. },
                w - 132.,
                if sub.is_empty() { 46. } else { 37. },
            ),
            &title,
            Text::DIALOG,
            INK,
            0,
        );
        self.d
            .label(r(tx, b.y + 44., w - 126., 25.), sub, Text::NOTE, MUTED, 0);
        if !self.a.global_work
            && !self.a.projects.writing
            && self
                .a
                .task
                .as_ref()
                .is_none_or(|task| task.close_offer || (!task.committing() && !task.cancelling))
        {
            self.button(
                Cancel,
                r(b.x + w - 41., b.y + 12., 28., 28.),
                "",
                "close",
                Button::Secondary,
            );
        }
        let x = b.x + 21.;
        let y = b.y + body_top;
        let mut ok = "";
        let mut cancel = "取消";
        match m {
            Modal::Pick => {
                let width = (cw - 10.) / 2.;
                for k in 0..4 {
                    let id = Tool(k);
                    let row = r(
                        x + (k % 2) as f32 * (width + 10.),
                        y + (k / 2) as f32 * 78.,
                        width,
                        68.,
                    );
                    self.hit(id, row);
                    self.d.tool_panel(
                        row.inset(self.press(id)),
                        14.,
                        mix(LINE, PRIMARY, self.hover(id)),
                        r(row.x - 51., row.y - 26., 160., 120.),
                    );
                    self.d.art(k, r(row.x + 7., row.y + 12., 43., 43.), 0.);
                    self.d.label(
                        r(row.x + 55., row.y + 7., row.w - 78., 29.),
                        &self.a.tools[k].name,
                        Text::SECTION,
                        INK,
                        0,
                    );
                    self.d.label(
                        r(row.x + 55., row.y + 35., row.w - 75., 21.),
                        &format!("已安装 {} 个版本", self.a.local[k].len()),
                        Text::NOTE,
                        TOOL_NOTE,
                        0,
                    );
                    self.d
                        .icon("next", r(row.x + row.w - 23., row.y + 26., 15., 15.), MUTED);
                    self.ring(id, row, 14.);
                }
            }
            Modal::Install => {
                let mut yy = y;
                if let Some(path) = &path {
                    self.value_block(PathId::Target, r(x, y, cw, path_height), "安装路径", path);
                    self.button(
                        Expand,
                        r(x, y + path_height + 4., 206., 29.),
                        if self.a.expanded {
                            "收起安装包及校验值"
                        } else {
                            "查看安装包及校验值"
                        },
                        if self.a.expanded { "down" } else { "next" },
                        Button::Quiet,
                    );
                    yy += path_height + 37.;
                }
                if let Some(fields) = package {
                    for (id, label, value, height) in fields {
                        let area = r(x, yy, cw, height);
                        if let Some(value) = value {
                            self.value_block(id, area, label, &value);
                        } else {
                            self.value_header(area, label);
                            self.d.label(
                                r(x + 10., yy + 27., cw - 20., 20.),
                                "待获取 · 确认后查询",
                                Text::NOTE,
                                MUTED,
                                0,
                            );
                        }
                        yy += height + 6.;
                    }
                }
                if self.a.error.is_empty() {
                    self.d.label(
                        r(x, yy, cw, 24.),
                        if self.a.root.is_err() {
                            "工具安装目录不可用。"
                        } else if reinstall {
                            "安装前会再次确认覆盖。"
                        } else {
                            "确认后校验压缩包并安装。"
                        },
                        Text::NOTE,
                        MUTED,
                        0,
                    );
                }
                ok = if reinstall {
                    "确认重新安装"
                } else {
                    "确认安装"
                };
            }
            Modal::InstallProgress => {
                let task = self.a.task.as_ref().expect("active install task");
                if task.close_offer {
                    self.d.label(
                        r(x, y, cw, 40.),
                        "安装任务正在运行。可以继续任务，或取消任务后退出。",
                        Text::BODY,
                        INK,
                        0,
                    );
                    ok = "取消任务并退出";
                    cancel = "继续任务";
                } else if let Some(path) = task.replace_path.clone() {
                    let area = r(
                        x,
                        y + 32.,
                        cw,
                        (b.y + h - y - 90.).min(self.value_height(PathId::Target, cw, &path)),
                    );
                    self.d.label(
                        r(x, y, cw, 26.),
                        "同版本已存在。继续将替换以下目录。",
                        Text::BODY,
                        INK,
                        0,
                    );
                    self.value_block(PathId::Target, area, "安装路径", &path);
                    ok = "覆盖安装";
                } else {
                    self.a.overlay_max_scroll = 0;
                    self.d.label(
                        r(x, y + 12., cw, 31.),
                        task.phase_label(),
                        Text::ITEM,
                        INK,
                        0,
                    );
                    if let Some((done, total)) = task.bytes {
                        let mib = |bytes| bytes as f64 / (1024. * 1024.);
                        let label = if let Some(total) = total {
                            let fraction = (done as f64 / total.max(1) as f64).clamp(0., 1.) as f32;
                            let bar = r(x, y + 55., cw, 8.);
                            self.d.box_(bar, 4., SOFT, 0);
                            self.d
                                .box_(r(x, bar.y, cw * fraction, bar.h), 4., SUCCESS, 0);
                            format!("{:.1} / {:.1} MiB", mib(done), mib(total))
                        } else {
                            format!("{:.1} MiB", mib(done))
                        };
                        self.d
                            .label(r(x, y + 69., cw, 25.), &label, Text::NOTE, MUTED, 0);
                    }
                    cancel = if task.committing() || task.cancelling {
                        ""
                    } else {
                        "取消任务"
                    };
                }
            }
            Modal::InstallError => {
                let error = self.a.error.clone();
                self.scroll_text(r(x, y, cw, b.y + h - 60. - y), &error);
                cancel = "关闭";
            }
            Modal::ProjectInstall => {
                let Some(plan) = self.a.projects.plan.as_ref() else {
                    return;
                };
                let path = plan.file.to_string_lossy().into_owned();
                let mut text = String::new();
                for entry in &plan.entries {
                    let version = entry.version.as_deref().unwrap_or("版本配置无效");
                    text.push_str(&format!("{}  {version}\n", entry.tool));
                    if let Some(package) = &entry.package {
                        text.push_str(package.filename());
                    } else if let Some(issue) = &entry.issue {
                        text.push_str(issue);
                    }
                    text.push_str("\n\n");
                }
                if plan
                    .entries
                    .first()
                    .is_some_and(|entry| entry.package.is_some())
                {
                    ok = "确认安装";
                } else {
                    cancel = "关闭";
                }
                self.d.label(
                    r(x, y, cw, 25.),
                    "按下列顺序安装，遇到失败时保留已完成版本。",
                    Text::NOTE,
                    MUTED,
                    0,
                );
                self.path_link(PathId::Plan, r(x, y + 27., cw, 22.), &path);
                self.scroll_text(r(x, y + 53., cw, b.y + h - 60. - y - 53.), &text);
            }
            Modal::ProjectDiagnostic => {
                let text = self.a.project_diagnostic();
                self.scroll_text(r(x, y, cw, b.y + h - 60. - y), &text);
                self.button(
                    CopyProjectDiagnostic,
                    r(x, b.y + h - 50., 100., 36.),
                    "复制详情",
                    "",
                    Button::Quiet,
                );
                cancel = "关闭";
            }
            Modal::Info => {
                if let Some(install) = &self.a.selected_installation {
                    let home = install.home.to_string_lossy().into_owned();
                    let exe = install.exe.to_string_lossy().into_owned();
                    let executable_exists = install.executable_exists;
                    let undo = self.a.is_current(i, &v);
                    let extra = if undo { 39. } else { 0. };
                    let budget = ((h - body_top - 50. - 6. - extra) / 2.).max(31.);
                    let first = self.value_height(PathId::Home, cw, &home).min(budget);
                    let second = self.value_height(PathId::Exe, cw, &exe).min(budget);
                    self.value_block(PathId::Home, r(x, y, cw, first), "安装目录", &home);
                    self.value_block(
                        PathId::Exe,
                        r(x, y + first + 6., cw, second),
                        if executable_exists {
                            "可执行文件"
                        } else {
                            "缺少可执行文件"
                        },
                        &exe,
                    );
                    if undo {
                        self.button(
                            UndoGlobal,
                            r(x + 108., y + first + 6. + second + 6., 120., 33.),
                            "撤销全局设置",
                            "",
                            Button::Quiet,
                        );
                    }
                }
                cancel = "关闭";
            }
            Modal::Global => {
                let global = self.a.global_label(i);
                self.meta(r(x, y, cw * 0.45, 52.), "当前版本", &global);
                self.d
                    .icon("next", r(x + cw * 0.47, y + 17., 17., 17.), MUTED);
                self.meta(r(x + cw * 0.54, y, cw * 0.46, 52.), "切换到", &v);
                self.d.label(
                    r(x, y + 64., cw, 31.),
                    "新打开的终端和 IDE 会加载更新后的账户环境。",
                    Text::NOTE,
                    MUTED,
                    0,
                );
                ok = "设为全局";
            }
            Modal::UndoGlobal | Modal::Remove => {
                self.d.label(
                    r(x, y, cw, 45.),
                    if m == Modal::Remove {
                        "移除当前目录的覆盖，重新解析父目录和账户全局版本。"
                    } else {
                        "撤销此工具的账户全局版本选择。"
                    },
                    Text::BODY,
                    INK,
                    0,
                );
                ok = "确认撤销";
            }
            Modal::Import => {
                self.button(
                    Zip,
                    r(x, y, cw, 32.),
                    if self.a.zip.as_os_str().is_empty() {
                        "选择 ZIP 压缩包…"
                    } else {
                        "重新选择 ZIP 压缩包…"
                    },
                    "folder",
                    Button::Secondary,
                );
                let zip = self.a.zip.to_string_lossy().into_owned();
                self.path_link(PathId::Zip, r(x, y + 35., cw, 21.), &zip);
                let label_w = self
                    .d
                    .text_width("SHA-256（可选）", Text::NOTE)
                    .max(self.d.text_width("精确版本", Text::NOTE))
                    .ceil()
                    + 16.;
                self.d.label(
                    r(x, y + 60., label_w - 10., 32.),
                    "精确版本",
                    Text::NOTE,
                    MUTED,
                    0,
                );
                self.field(
                    Version,
                    r(x + label_w, y + 60., cw - label_w, 32.),
                    "例如 25.0.1",
                );
                self.d.label(
                    r(x, y + 100., label_w - 10., 32.),
                    "SHA-256（可选）",
                    Text::NOTE,
                    MUTED,
                    0,
                );
                self.field(
                    Hash,
                    r(x + label_w, y + 100., cw - label_w, 32.),
                    "64 位十六进制摘要",
                );
                self.check(
                    Overwrite,
                    r(x, y + 143., cw, 31.),
                    "同版本已安装时重新安装",
                    self.a.overwrite,
                );
                if let Err(error) = &self.a.root {
                    self.d
                        .label(r(x, y + 178., cw, 26.), error, Text::NOTE, DANGER, 0);
                }
                ok = "导入 ZIP";
            }
            Modal::Rules => {
                let error = self.a.error.clone();
                let error_top = b.y + h - 110.;
                if let Some(file) = &self.a.rules {
                    let path = file.path.display().to_string();
                    let prefix = if file.exists() {
                        ""
                    } else {
                        "尚无规则文件 · "
                    };
                    let offset = self.d.text_width(prefix, Text::NOTE).ceil();
                    self.d
                        .label(r(x, y, offset, 24.), prefix, Text::NOTE, MUTED, 0);
                    self.path_link(PathId::Rules, r(x + offset, y, cw - offset, 24.), &path);
                    self.field(
                        Rules,
                        r(
                            x,
                            y + 27.,
                            cw,
                            if error.is_empty() {
                                b.y + h - 62.
                            } else {
                                error_top - 7.
                            } - (y + 27.),
                        ),
                        "使用内置规则。可添加自定义工具规则。",
                    );
                    ok = "验证并保存";
                } else if self.a.settings_work {
                    self.d.label(
                        r(x, y, cw, 27.),
                        if self.a.settings_writing {
                            "正在保存…"
                        } else {
                            "正在读取规则…"
                        },
                        Text::BODY,
                        MUTED,
                        0,
                    );
                }
                if !error.is_empty() {
                    let top = if self.a.rules.is_some() { error_top } else { y };
                    self.scroll_text(r(x, top, cw, b.y + h - 58. - top), &error);
                }
            }
            Modal::SettingsReport => {
                let text = self.a.settings_report.join("\n\n");
                self.scroll_text(r(x, y, cw, b.y + h - 58. - y), &text);
                cancel = "关闭";
            }
            Modal::Folder | Modal::Projects | Modal::Draft => unreachable!("rendered by popover"),
            Modal::Log => {
                let yy = y;
                let items: Vec<String> = self.a.logs.iter().rev().cloned().collect();
                let rh = 32.;
                let area = r(x, yy, cw, b.y + h - 58. - yy);
                let vis = (area.h / rh).floor().max(1.) as usize;
                self.a.overlay_max_scroll = items.len().saturating_sub(vis);
                self.a.overlay_scroll = self.a.overlay_scroll.min(self.a.overlay_max_scroll);
                self.d.box_(area, 12., SOFT, 0);
                if items.is_empty() {
                    self.d.label(area, "暂无操作记录", Text::BODY, MUTED, 1);
                }
                for (j, item) in items
                    .iter()
                    .enumerate()
                    .skip(self.a.overlay_scroll)
                    .take(vis)
                {
                    let yy = yy + (j - self.a.overlay_scroll) as f32 * rh;
                    let row = r(
                        x + 4.,
                        yy + 1.,
                        cw - if self.a.overlay_max_scroll > 0 {
                            26.
                        } else {
                            8.
                        },
                        rh - 2.,
                    );

                    self.d.label(
                        r(row.x + 29., yy, row.w - 35., rh),
                        item,
                        Text::NOTE,
                        INK,
                        0,
                    );
                }
                if self.a.overlay_max_scroll > 0 {
                    self.overlay_arrows(area);
                }
                cancel = "关闭";
            }
        }
        if m != Modal::Pick {
            let right = b.x + w - 21.;
            let by = b.y + h - 50.;
            if !ok.is_empty() {
                let pending = self.a.global_work
                    || self.a.projects.writing
                    || self.a.local_loading
                        && matches!(
                            m,
                            Modal::Global | Modal::UndoGlobal | Modal::Install | Modal::Import
                        );
                let disabled =
                    pending || matches!(m, Modal::Install | Modal::Import) && self.a.root.is_err();
                self.button(
                    Ok,
                    r(right - 128., by, 128., 36.),
                    if self.a.global_work || self.a.projects.writing || self.a.settings_writing {
                        "正在更新…"
                    } else {
                        ok
                    },
                    "",
                    if disabled {
                        Button::Disabled
                    } else if m == Modal::Remove {
                        Button::Danger
                    } else {
                        Button::Primary
                    },
                );
                let cancel_width = if m == Modal::InstallProgress {
                    105.
                } else {
                    76.
                };
                self.button(
                    Cancel,
                    r(right - 136. - cancel_width, by, cancel_width, 36.),
                    cancel,
                    "",
                    if self.a.global_work || self.a.projects.writing || self.a.settings_writing {
                        Button::Disabled
                    } else {
                        Button::Secondary
                    },
                );
            } else if !cancel.is_empty() {
                self.button(
                    Cancel,
                    r(right - 105., by, 105., 36.),
                    cancel,
                    "",
                    Button::Secondary,
                );
            }
            if !self.a.error.is_empty() && !matches!(m, Modal::InstallError | Modal::Rules) {
                self.d.label(
                    r(x, by - 24., cw, 22.),
                    &self.a.error,
                    Text::NOTE,
                    DANGER,
                    0,
                );
            }
        }
        self.d.g.restore(state);
    }
    fn scroll_text(&mut self, area: R, value: &str) {
        const STEP: f32 = 24.;
        if self.d.mono_height(area.w, value) <= area.h {
            self.a.overlay_max_scroll = 0;
            self.a.overlay_scroll = 0;
            self.d.mono_label(area, value);
            return;
        }
        let text = r(area.x, area.y, area.w - 23., area.h);
        let height = self.d.mono_height(text.w, value);
        let extra = (height - text.h).max(0.);
        self.a.overlay_max_scroll = (extra / STEP).ceil() as usize;
        self.a.overlay_scroll = self.a.overlay_scroll.min(self.a.overlay_max_scroll);
        let offset = (self.a.overlay_scroll as f32 * STEP).min(extra);
        let clip = self.d.g.save();
        self.d.g.clip(text);
        self.d
            .mono_label(r(text.x, text.y - offset, text.w, height), value);
        self.d.g.restore(clip);
        self.overlay_arrows(area);
    }
    fn meta(&self, b: R, label: &str, value: &str) {
        self.d.box_(b, 10., SOFT, 0);
        let lw = if b.w < 220. { 69. } else { 92. };
        self.d.label(
            r(b.x + 10., b.y, lw - 10., b.h),
            label,
            Text::NOTE,
            MUTED,
            0,
        );
        self.d.label(
            r(b.x + lw, b.y, b.w - lw - 8., b.h),
            value,
            Text::BODY,
            INK,
            0,
        );
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn gui_wrapped_digest_selects_as_one_continuous_value() {
        let assets = Assets::new();
        let frame = Image::blank(600, 455);
        let draw = Draw {
            g: frame.graphics(),
            assets: &assets,
        };
        let mut app = App::new(Err("fixture".into()), Err("fixture".into()), false);
        let mut ui = Ui {
            a: &mut app,
            d: &draw,
            w: 600.,
            h: 455.,
            clip: r(0., 0., 600., 455.),
        };
        let id = PathId::Digest;
        let digest = "0123456789abcdef".repeat(4);
        let height = ui.value_height(id, 418., &digest);
        assert!(height > 51.);
        ui.value_block(id, r(0., 0., 418., height), "SHA-256", &digest);
        ui.a.links.begin(id, 10., 37.);
        ui.a.links.update(407., height - 10.);
        ui.a.links.finish(407., height - 10.);
        assert_eq!(ui.a.links.selected(id), Some(digest.as_str()));
        assert!(!ui.a.can_open_path(id));
    }

    #[test]
    fn gui_install_long_confirmation_path_scrolls_and_copies_original_text() {
        let mut app = App::new(Err("fixture".into()), Err("fixture".into()), false);
        let assets = Assets::new();
        let frame = Image::blank(600, 455);
        let draw = Draw {
            g: frame.graphics(),
            assets: &assets,
        };
        let mut ui = Ui {
            a: &mut app,
            d: &draw,
            w: 600.,
            h: 455.,
            clip: r(0., 0., 600., 455.),
        };
        let value = format!("D:\\{}node\\22.15.0", "long-tool-folder\\".repeat(36));
        let field = r(92., 128., 416., 80.);
        ui.value_block(PathId::Target, field, "安装路径", &value);
        let id = PathId::Target;
        assert!(ui.a.links.scroll(id, 100));
        ui.a.hits.clear();
        ui.value_block(PathId::Target, field, "安装路径", &value);
        assert!(ui.a.hits.iter().any(|(action, _)| *action == PathLink(id)));
        ui.a.links.select_all(id);
        assert_eq!(ui.a.links.selected(id), Some(value.as_str()));
    }
}
