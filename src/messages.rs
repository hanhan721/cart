use std::io;
use std::sync::OnceLock;

static CHINESE: OnceLock<bool> = OnceLock::new();

pub fn set_locale(locale: &str) {
    let _ = CHINESE.set(locale == "zh-CN");
}

pub fn chinese() -> bool {
    *CHINESE.get_or_init(|| {
        let Ok(exe) = std::env::current_exe() else {
            return false;
        };
        let Some(directory) = exe.parent() else {
            return false;
        };
        let file = if exe
            .file_name()
            .is_some_and(|name| name == "cart-setup-helper.exe")
        {
            directory.join("cart-language")
        } else {
            directory.join("setup/cart-language")
        };
        std::fs::read_to_string(file).is_ok_and(|locale| locale.trim() == "zh-CN")
    })
}

pub fn choose<'a>(english: &'a str, chinese_text: &'a str) -> &'a str {
    if chinese() { chinese_text } else { english }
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
