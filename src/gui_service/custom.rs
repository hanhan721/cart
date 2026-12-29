use super::settings::{RulesFile, ordinary};
pub use crate::tools::{ICONS, Rule, invalid_home_env, relative_exe, tool_name};
use crate::{choose, display_error, format_message, tools};
use sha2::{Digest, Sha256};
use std::{
    collections::{BTreeMap, BTreeSet},
    fs,
    io::{Read, Write},
    path::Path,
};
use toml_edit::{Array, Item, Table, value};

#[derive(Default)]
pub struct Catalog {
    pub rules: BTreeMap<String, Rule>,
    pub errors: Vec<(String, String)>,
    pub pictures: BTreeMap<String, Picture>,
    pub legacy_builtins: BTreeSet<String>,
}

pub fn catalog(root: &Path) -> Catalog {
    let mut catalog = Catalog::default();
    match tools::load_rules(root) {
        Err(e) => catalog.errors.push((String::new(), display_error(&*e))),
        Ok(set) => {
            catalog.errors = set.errors;
            catalog.legacy_builtins = set.legacy_builtins;
            for (key, rule) in set.effective {
                let show_rule = if catalog.legacy_builtins.contains(&key) {
                    !catalog
                        .errors
                        .iter()
                        .any(|(id, _)| id.eq_ignore_ascii_case(&key))
                } else {
                    !crate::downloads::supports(&key)
                };
                if !show_rule {
                    continue;
                }
                if let Some(id) = tools::local_icon(&rule.icon)
                    && !catalog.pictures.contains_key(&rule.icon)
                    && let Ok(bytes) = read_icon(root, id)
                    && let Ok(picture) = decode(&bytes)
                {
                    catalog.pictures.insert(rule.icon.clone(), picture);
                }
                catalog.rules.insert(key, rule);
            }
        }
    }
    catalog
}

pub fn saved_rule(file: &RulesFile, id: &str) -> Option<Rule> {
    tools::inspect(&file.path, file.text()).effective.remove(id)
}

pub fn legacy_builtin_tools(root: &Path) -> Result<Vec<String>, String> {
    tools::load_rules(root)
        .map(|rules| rules.legacy_builtins.into_iter().collect())
        .map_err(|error| display_error(&*error))
}

// This produces an editable draft. Nothing is removed until the TOML editor saves it.
pub fn omit_invalid(file: &RulesFile) -> Result<String, String> {
    let errors = tools::inspect(&file.path, file.text()).errors;
    let mut doc = crate::parse_project(&file.path, file.text()).map_err(|e| e.to_string())?;
    let table = doc
        .get_mut("tools")
        .and_then(Item::as_table_like_mut)
        .ok_or(choose(
            "Fix the tools table manually.",
            "请手动修正 tools 表。",
        ))?;
    for (id, _) in errors {
        let matching = table
            .iter()
            .find(|(k, _)| k.eq_ignore_ascii_case(&id))
            .map(|(k, _)| k.to_owned());
        if let Some(key) = matching {
            table.remove(&key);
        }
    }
    Ok(doc.to_string())
}

pub fn edit(
    file: &RulesFile,
    id: &str,
    editing: bool,
    rule: Option<&Rule>,
) -> Result<String, String> {
    let mut doc = crate::parse_project(&file.path, file.text()).map_err(|e| e.to_string())?;
    if !doc.contains_key("tools") {
        let mut table = Table::new();
        table.set_implicit(true);
        doc["tools"] = Item::Table(table);
    }
    let inline = doc["tools"].is_inline_table();
    let table = doc["tools"].as_table_like_mut().ok_or(choose(
        "tools must be a table. Check advanced settings.",
        "tools 需要是表格，请修正高级配置。",
    ))?;
    let key = table
        .iter()
        .find(|(key, _)| key.eq_ignore_ascii_case(id))
        .map(|(key, _)| key.to_owned());
    if editing != key.is_some() {
        return Err(if editing {
            choose(
                "Tool settings changed. Refresh to continue.",
                "工具配置已变化，请刷新。",
            )
        } else {
            choose("Tool ID already exists.", "工具标识已存在。")
        }
        .into());
    }
    let key = key.unwrap_or_else(|| id.to_ascii_lowercase());
    if let Some(rule) = rule {
        if !editing {
            let item = if inline {
                value(toml_edit::InlineTable::new())
            } else {
                Item::Table(Table::new())
            };
            table.insert(&key, item);
        }
        let entry = table
            .get_mut(&key)
            .and_then(Item::as_table_like_mut)
            .ok_or(choose("Invalid rule format.", "规则格式无效。"))?;
        let mut set = |name: &str, mut item: Item| {
            if let Some(old) = entry.get_mut(name) {
                if let Some(v) = old.as_value() {
                    *item.as_value_mut().unwrap().decor_mut() = v.decor().clone()
                }
                *old = item;
            } else {
                entry.insert(name, item);
            }
        };
        set("exe", value(rule.exe.to_string_lossy().replace('\\', "/")));
        set("display_name", value(&rule.display_name));
        set(
            "version_args",
            value(rule.version_args.iter().collect::<Array>()),
        );
        set("home_env", value(rule.home_env.iter().collect::<Array>()));
        set("shim", value(rule.shim));
        if rule.icon.is_empty() {
            entry.remove("icon");
        } else {
            set("icon", value(&rule.icon));
        }
    } else {
        table.remove(&key);
    }
    let text = doc.to_string();
    tools::rules_text(&file.path, &text).map_err(|e| e.to_string())?;
    Ok(text)
}

pub(super) fn validate_change(file: &RulesFile, text: &str) -> crate::Result<bool> {
    let old = tools::inspect(&file.path, file.text());
    let new = tools::rules_text(&file.path, text)?;
    let edited = crate::parse_project(&file.path, text)?;
    let legacy = tools::legacy_builtin_ids(&edited);
    if let Some(name) = legacy.difference(&old.legacy_builtins).next() {
        return Err(format_message!(
            "{name} is managed as a built-in tool. Choose another identifier.",
            "{name} 是内置工具，请使用其他标识。"
        )
        .into());
    }
    if let Some(name) = old.legacy_builtins.difference(&legacy).next() {
        return Err(format_message!(
            "Install a built-in {name} release to replace its legacy configuration.",
            "请安装内置的 {name} 版本来替换旧配置。"
        )
        .into());
    }
    if file.exists()
        && let Ok(previous) = crate::parse_project(&file.path, file.text())
        && previous.get(tools::BUILTIN_ADOPTIONS).map(ToString::to_string)
            != edited.get(tools::BUILTIN_ADOPTIONS).map(ToString::to_string)
    {
        return Err(choose(
            "Cart manages the built-in tool adoption records.",
            "内置工具接管记录由 Cart 管理。",
        )
        .into());
    }
    for (name, _) in crate::user_env::list_selections()? {
        if old.effective.contains_key(&name) && !new.contains_key(&name) {
            return Err(format_message!(
                "Clear the global default for {name} first.",
                "请先撤销 {name} 的全局默认版本。"
            )
            .into());
        }
    }
    let shims = |map: &BTreeMap<String, Rule>| {
        map.iter()
            .filter(|(_, r)| r.shim)
            .map(|(k, r)| (k.clone(), r.exe.clone()))
            .collect::<BTreeMap<_, _>>()
    };
    let changed = shims(&old.effective) != shims(&new);
    if changed {
        for rule in new.values().filter(|r| r.shim) {
            crate::shims::check_target(rule.exe.file_name().unwrap().to_str().unwrap())?;
        }
    }
    Ok(changed)
}

pub fn conflicts(root: &Path, id: &str, name: &str, exe: &Path, catalog: &Catalog) -> Vec<String> {
    let mut warnings = vec![];
    let stem = exe.file_stem().unwrap_or_default();
    if exe.is_absolute() || stem.to_string_lossy().contains([':', '/', '\\']) {
        return warnings;
    }
    let builtin = tools::builtin_rules();
    for (other, rule) in catalog.rules.iter().chain(&builtin) {
        if other == id {
            continue;
        }
        if rule
            .exe
            .file_stem()
            .is_some_and(|s| s.eq_ignore_ascii_case(stem))
        {
            warnings.push(format_message!(
                "Same command as {other}",
                "与 {other} 使用同名命令"
            ));
        }
        if name.eq_ignore_ascii_case(if rule.display_name.is_empty() {
            other
        } else {
            &rule.display_name
        }) {
            warnings.push(format_message!(
                "Same display name as {other}",
                "与 {other} 显示名称相同"
            ));
        }
    }
    if stem.is_empty() {
        return warnings;
    }
    for dir in std::env::split_paths(&std::env::var_os("PATH").unwrap_or_default()) {
        if !dir.is_absolute() || dir.starts_with(root.join(id)) {
            continue;
        }
        for ext in ["exe", "cmd", "bat"] {
            let mut file = stem.to_owned();
            file.push(format!(".{ext}"));
            let path = dir.join(file);
            if path.is_file() {
                if catalog.rules.get(id).is_some_and(|rule| rule.shim)
                    && crate::shims::tool_for(&path).ok().flatten().as_deref() == Some(id)
                {
                    continue;
                }
                warnings.insert(
                    0,
                    format_message!(
                        "Command already on PATH: {}",
                        "PATH 已有同名命令：{}",
                        path.display()
                    ),
                );
                return warnings;
            }
        }
    }
    warnings
}

const MAX_BYTES: u64 = 5 * 1024 * 1024;
pub struct Picture {
    pub width: u32,
    pub height: u32,
    pub pixels: Vec<u8>,
}
pub struct Upload {
    pub icon: String,
    pub picture: Picture,
    bytes: Vec<u8>,
}

fn read_limited(path: &Path) -> crate::Result<Vec<u8>> {
    let mut bytes = Vec::new();
    fs::File::open(path)?
        .take(MAX_BYTES + 1)
        .read_to_end(&mut bytes)?;
    if bytes.len() as u64 > MAX_BYTES {
        return Err(choose("Images must be 5 MiB or smaller.", "图片限 5 MiB。").into());
    }
    Ok(bytes)
}

pub fn upload(path: &Path) -> Result<Upload, String> {
    let bytes = read_limited(path).map_err(|e| display_error(&*e))?;
    let picture = decode(&bytes).map_err(|e| {
        format_message!(
            "Cannot read PNG/ICO (max 4096 × 4096): {e}",
            "无法读取 PNG/ICO（最大 4096 × 4096）：{e}"
        )
    })?;
    Ok(Upload {
        icon: format!("local:{:x}", Sha256::digest(&bytes)),
        picture,
        bytes,
    })
}

fn decode(bytes: &[u8]) -> crate::Result<Picture> {
    use std::ptr::null;
    use windows::Win32::{Graphics::Imaging::*, System::Com::*};
    if !bytes.starts_with(b"\x89PNG\r\n\x1a\n") && !bytes.starts_with(&[0, 0, 1, 0]) {
        return Err(choose("Invalid image format.", "图片格式无效。").into());
    }
    struct Com;
    impl Drop for Com {
        fn drop(&mut self) {
            unsafe { CoUninitialize() }
        }
    }
    unsafe {
        CoInitializeEx(None, COINIT_MULTITHREADED).ok()?;
        let _com = Com;
        let factory: IWICImagingFactory =
            CoCreateInstance(&CLSID_WICImagingFactory, None, CLSCTX_INPROC_SERVER)?;
        let stream = factory.CreateStream()?;
        stream.InitializeFromMemory(bytes)?;
        let decoder =
            factory.CreateDecoderFromStream(&stream, null(), WICDecodeMetadataCacheOnDemand)?;
        let count = decoder.GetFrameCount()?;
        let mut best = None;
        for i in 0..count {
            let frame = decoder.GetFrame(i)?;
            let (mut w, mut h) = (0, 0);
            frame.GetSize(&mut w, &mut h)?;
            if w == 0 || h == 0 || w.max(h) > 4096 {
                return Err(choose("Image too large.", "尺寸超限。").into());
            }
            if best
                .as_ref()
                .is_none_or(|(_, width, height)| w * h > width * height)
            {
                best = Some((frame, w, h));
            }
        }
        let (frame, w, h) = best.ok_or(choose("No usable image frames.", "图片没有可用帧。"))?;
        let ratio = 160. / w.max(h) as f32;
        let width = ((w as f32 * ratio).round() as u32).max(1);
        let height = ((h as f32 * ratio).round() as u32).max(1);
        let scaler = factory.CreateBitmapScaler()?;
        scaler.Initialize(&frame, width, height, WICBitmapInterpolationModeFant)?;
        let convert = factory.CreateFormatConverter()?;
        convert.Initialize(
            &scaler,
            &GUID_WICPixelFormat32bppPBGRA,
            WICBitmapDitherTypeNone,
            None,
            0.,
            WICBitmapPaletteTypeCustom,
        )?;
        let mut pixels = vec![0; (width * height * 4) as usize];
        convert.CopyPixels(null(), width * 4, &mut pixels)?;
        Ok(Picture {
            width,
            height,
            pixels,
        })
    }
}

fn read_icon(root: &Path, id: &str) -> crate::Result<Vec<u8>> {
    let dir = root.join(".cart-icons");
    let path = dir.join(id);
    if !ordinary(&dir, true)? || !ordinary(&path, false)? {
        return Err(choose("Icon not found.", "找不到图标。").into());
    }
    let bytes = read_limited(&path)?;
    if format!("{:x}", Sha256::digest(&bytes)) != id {
        return Err(choose("Damaged icon.", "图标已损坏。").into());
    }
    Ok(bytes)
}

pub(super) fn store_icon(root: &Path, image: &Upload) -> crate::Result<Option<std::path::PathBuf>> {
    let id = tools::local_icon(&image.icon).ok_or(choose("Invalid icon ID.", "图标标识无效。"))?;
    let dir = root.join(".cart-icons");
    if !ordinary(&dir, true)? {
        fs::create_dir(&dir)?;
    }
    let path = dir.join(id);
    if ordinary(&path, false)? {
        read_icon(root, id)?;
        return Ok(None);
    }
    let mut out = fs::File::create_new(&path)?;
    if let Err(e) = out.write_all(&image.bytes) {
        drop(out);
        let _ = fs::remove_file(path);
        return Err(e.into());
    }
    Ok(Some(path))
}

pub(super) fn clean_icons(file: &RulesFile, text: &str) {
    let retained = tools::inspect(&file.path, text).effective;
    let root = file.path.parent().unwrap();
    for rule in tools::inspect(&file.path, file.text()).effective.values() {
        if let Some(id) = tools::local_icon(&rule.icon)
            && !retained.values().any(|r| r.icon == rule.icon)
            && read_icon(root, id).is_ok()
        {
            let _ = fs::remove_file(root.join(".cart-icons").join(id));
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::gui_service::settings;
    #[test]
    fn invalid_entry_preview_retains_valid_rules_and_waits_for_save() {
        let dir = Path::new(env!("CARGO_MANIFEST_DIR"))
            .join(format!("target/custom-draft-{}", std::process::id()));
        fs::create_dir_all(&dir).unwrap();
        let original = "[tools.Java]\nexe='wrong.exe'\n[tools.good]\nexe='good.cmd'\n";
        fs::write(dir.join("tools.toml"), original).unwrap();
        let file = settings::load_rules(&dir).unwrap();
        let text = omit_invalid(&file).unwrap();
        assert_eq!(fs::read_to_string(&file.path).unwrap(), original);
        assert_eq!(
            tools::rules_text(&file.path, &text).unwrap()["good"].exe,
            Path::new("good.cmd")
        );
        fs::remove_dir_all(dir).unwrap();
    }
    #[test]
    fn uploaded_icon_is_independent_and_shared_until_last_rule_retires() {
        let dir = Path::new(env!("CARGO_MANIFEST_DIR"))
            .join(format!("target/icon-{}", std::process::id()));
        fs::create_dir_all(&dir).unwrap();
        let path = dir.join("source.ico");
        fs::write(&path, include_bytes!("../gui/cart.ico")).unwrap();
        let image = upload(&path).unwrap();
        let file = settings::load_rules(&dir).unwrap();
        let text = format!(
            "[tools.a]\nexe='a.exe'\nicon='{}'\n[tools.b]\nexe='b.exe'\nicon='{}'\n",
            image.icon, image.icon
        );
        settings::save_with_icon(&file, &text, Some(&image)).unwrap();
        fs::remove_file(&path).unwrap();
        assert_eq!(catalog(&dir).pictures[&image.icon].width, 160);
        let local = dir
            .join(".cart-icons")
            .join(tools::local_icon(&image.icon).unwrap());
        let file = settings::load_rules(&dir).unwrap();
        let text = edit(&file, "a", true, None).unwrap();
        settings::save_rules(&file, &text).unwrap();
        assert!(local.is_file());
        settings::save_rules(&settings::load_rules(&dir).unwrap(), "").unwrap();
        assert!(!local.exists());
        fs::write(path.clone(), b"broken").unwrap();
        assert!(upload(&path).is_err());
        fs::remove_dir_all(dir).unwrap();
    }
    #[test]
    fn custom_editor_retains_unknown_fields_comments_and_bom() {
        let dir = Path::new(env!("CARGO_MANIFEST_DIR"))
            .join(format!("target/custom-edit-{}", std::process::id()));
        fs::create_dir_all(&dir).unwrap();
        fs::write(
            dir.join("tools.toml"),
            "\u{feff}# 文件\r\n[tools.Maven]\r\nexe='old.cmd' # keep\r\nother=7\r\n",
        )
        .unwrap();
        let file = settings::load_rules(&dir).unwrap();
        let rule = Rule {
            display_name: "Maven".into(),
            exe: "bin/mvn.cmd".into(),
            icon: "maven".into(),
            home_env: vec!["MAVEN_HOME".into()],
            ..Rule::default()
        };
        let text = edit(&file, "maven", true, Some(&rule)).unwrap();
        settings::save_rules(&file, &text).unwrap();
        let saved = fs::read_to_string(&file.path).unwrap();
        assert!(saved.starts_with("\u{feff}# 文件\r\n") && saved.contains("# keep\r\nother=7"));
        assert_eq!(catalog(&dir).rules["maven"], rule);
        fs::remove_dir_all(dir).unwrap();
    }
}
