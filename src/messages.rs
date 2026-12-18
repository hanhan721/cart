use std::io;
use std::path::PathBuf;
use std::sync::OnceLock;
use std::sync::atomic::{AtomicBool, Ordering};

static CHINESE: OnceLock<AtomicBool> = OnceLock::new();

pub fn set_locale(locale: &str) {
    let chinese = locale == "zh-CN";
    CHINESE
        .get_or_init(|| AtomicBool::new(chinese))
        .store(chinese, Ordering::Relaxed);
}

pub(crate) fn language_file() -> io::Result<PathBuf> {
    let exe = std::env::current_exe()?;
    let name = if exe
        .file_name()
        .is_some_and(|name| name == "cart-setup-helper.exe")
    {
        "cart-language"
    } else {
        "setup/cart-language"
    };
    Ok(exe.with_file_name(name))
}

pub(crate) fn saved_locale() -> &'static str {
    if language_file()
        .and_then(std::fs::read_to_string)
        .is_ok_and(|locale| locale.trim() == "zh-CN")
    {
        "zh-CN"
    } else {
        "en"
    }
}

pub fn chinese() -> bool {
    CHINESE
        .get_or_init(|| AtomicBool::new(saved_locale() == "zh-CN"))
        .load(Ordering::Relaxed)
}

pub fn choose<'a>(english: &'a str, chinese_text: &'a str) -> &'a str {
    if chinese() { chinese_text } else { english }
}

/// Check both format strings at compile time and format only the selected one.
#[macro_export]
macro_rules! format_message {
    ($english:literal, $chinese:literal $(, $arg:expr)* $(,)?) => {
        if $crate::chinese() {
            format!($chinese $(, $arg)*)
        } else {
            format!($english $(, $arg)*)
        }
    };
}

pub fn io_error(error: &io::Error) -> String {
    if !chinese() || error.get_ref().is_some() {
        return error.to_string();
    }
    let reason = match error.kind() {
        io::ErrorKind::NotFound => "找不到指定的文件、目录或程序",
        io::ErrorKind::PermissionDenied => "权限不足",
        io::ErrorKind::AlreadyExists => "目标已存在",
        io::ErrorKind::InvalidInput => "参数无效",
        io::ErrorKind::InvalidData => "数据无效",
        io::ErrorKind::TimedOut => "操作超时",
        io::ErrorKind::Interrupted => "操作已中断",
        io::ErrorKind::BrokenPipe => "连接已断开",
        io::ErrorKind::UnexpectedEof => "数据未完整读取",
        io::ErrorKind::WriteZero => "未能写入数据",
        _ => "系统操作失败",
    };
    match error.raw_os_error() {
        Some(code) => format!("{reason}（Windows 错误代码 {code}）"),
        None => reason.into(),
    }
}
