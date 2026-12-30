use super::{Detected, ShortcutPreferences, Target};
use cart::gui_service::custom::Picture;
use std::{
    collections::BTreeMap,
    ffi::{OsStr, OsString},
    os::windows::ffi::{OsStrExt, OsStringExt},
    ptr::{null, null_mut},
};
use windows::{
    Win32::{
        Foundation::SIZE,
        Graphics::{Gdi::DeleteObject, Imaging::*},
        System::Com::*,
        UI::Shell::{IShellItemImageFactory, SHCreateItemFromParsingName, SIIGBF_ICONONLY},
    },
    core::PCWSTR,
};
use windows_sys::Win32::UI::Shell::{
    ASSOCF_IS_PROTOCOL, ASSOCSTR, ASSOCSTR_APPID, ASSOCSTR_EXECUTABLE, AssocQueryStringW,
};

pub(super) type Icons = BTreeMap<Target, Picture>;

fn association(scheme: &str, kind: ASSOCSTR) -> Option<OsString> {
    let name: Vec<u16> = scheme.encode_utf16().chain([0]).collect();
    let mut length = 0;
    unsafe {
        AssocQueryStringW(
            ASSOCF_IS_PROTOCOL,
            kind,
            name.as_ptr(),
            null(),
            null_mut(),
            &mut length,
        );
        if length <= 1 {
            return None;
        }
        let mut value = vec![0; length as usize];
        if AssocQueryStringW(
            ASSOCF_IS_PROTOCOL,
            kind,
            name.as_ptr(),
            null(),
            value.as_mut_ptr(),
            &mut length,
        ) != 0
        {
            return None;
        }
        Some(OsString::from_wide(&value[..length as usize - 1]))
    }
}

fn picture(factory: &IWICImagingFactory, path: &OsStr) -> windows::core::Result<Picture> {
    let name: Vec<u16> = path.encode_wide().chain([0]).collect();
    unsafe {
        let item: IShellItemImageFactory =
            SHCreateItemFromParsingName(PCWSTR(name.as_ptr()), None)?;
        // One high-resolution source serves the small toolbar and menu at different DPIs.
        let flags = if path.to_string_lossy().starts_with("shell:") {
            windows::Win32::UI::Shell::SIIGBF_RESIZETOFIT
        } else {
            SIIGBF_ICONONLY
        };
        let bitmap = item.GetImage(SIZE { cx: 96, cy: 96 }, flags)?;
        let copy = factory.CreateBitmapFromHBITMAP(bitmap, None, WICBitmapUsePremultipliedAlpha);
        let _ = DeleteObject(bitmap);
        let copy = copy?;
        let converter = factory.CreateFormatConverter()?;
        converter.Initialize(
            &copy,
            &GUID_WICPixelFormat32bppPBGRA,
            WICBitmapDitherTypeNone,
            None,
            0.,
            WICBitmapPaletteTypeCustom,
        )?;
        let (mut width, mut height) = (0, 0);
        converter.GetSize(&mut width, &mut height)?;
        let mut pixels = vec![0; (width * height * 4) as usize];
        converter.CopyPixels(null(), width * 4, &mut pixels)?;
        if pixels.chunks_exact(4).all(|p| p[3] == 0) {
            return Err(windows::core::Error::from(
                windows::Win32::Foundation::E_FAIL,
            ));
        }
        // Packaged apps may supply a white, transparent logo intended for a dark tile.
        if pixels
            .chunks_exact(4)
            .filter(|p| p[3] > 128)
            .all(|p| p[..3].iter().all(|&c| c >= p[3].saturating_sub(24)))
        {
            for p in pixels.chunks_exact_mut(4) {
                p[..3].fill(0);
            }
        }
        Ok(Picture {
            width,
            height,
            pixels,
        })
    }
}

fn packaged_icon(factory: &IWICImagingFactory, id: OsString) -> Option<Picture> {
    let mut item = OsString::from(r"shell:AppsFolder\");
    item.push(id);
    picture(factory, &item).ok()
}

fn executable_icon(factory: &IWICImagingFactory, path: &std::path::Path) -> Option<Picture> {
    // wt.exe in WindowsApps is an execution alias with a generic executable icon.
    if path.file_name()?.eq_ignore_ascii_case("wt.exe")
        && path
            .parent()?
            .file_name()?
            .eq_ignore_ascii_case("WindowsApps")
    {
        let family = std::fs::read_dir(path.parent()?)
            .ok()?
            .flatten()
            .find(|entry| {
                entry
                    .file_name()
                    .to_string_lossy()
                    .starts_with("Microsoft.WindowsTerminal")
                    && entry.path().join("wt.exe").is_file()
            })?;
        let mut id = family.file_name();
        id.push("!App");
        return packaged_icon(factory, id);
    }
    picture(factory, path.as_os_str()).ok()
}

fn icon(factory: &IWICImagingFactory, source: &Detected) -> Option<Picture> {
    match source {
        Detected::Executable(path)
        | Detected::AppOnly(path)
        | Detected::Claude { desktop: path, .. } => executable_icon(factory, path),
        Detected::Protocol(scheme) => association(scheme, ASSOCSTR_APPID)
            .and_then(|id| packaged_icon(factory, id))
            .or_else(|| picture(factory, &association(scheme, ASSOCSTR_EXECUTABLE)?).ok()),
    }
}
pub(super) fn load(detected: &BTreeMap<Target, Detected>, prefs: &ShortcutPreferences) -> Icons {
    struct Com;
    impl Drop for Com {
        fn drop(&mut self) {
            unsafe { CoUninitialize() }
        }
    }
    if unsafe { CoInitializeEx(None, COINIT_APARTMENTTHREADED) }.is_err() {
        return Icons::new();
    }
    let _com = Com;
    let Ok(factory) = (unsafe {
        CoCreateInstance::<_, IWICImagingFactory>(
            &CLSID_WICImagingFactory,
            None,
            CLSCTX_INPROC_SERVER,
        )
    }) else {
        return Icons::new();
    };
    let mut sources = detected.clone();
    if let Some(root) = std::env::var_os("SystemRoot") {
        sources.insert(
            Target::Explorer,
            Detected::Executable(std::path::Path::new(&root).join("explorer.exe")),
        );
    }
    for &target in &prefs.available {
        if let Some(entry) = prefs.settings.executable(target) {
            sources.insert(target, Detected::Executable(entry.executable));
        }
    }
    sources
        .iter()
        .filter_map(|(&target, source)| icon(&factory, source).map(|pic| (target, pic)))
        .collect()
}
