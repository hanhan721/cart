#![cfg_attr(windows, windows_subsystem = "windows")]

#[cfg(windows)]
fn main() -> std::process::ExitCode {
    cart::gui::run()
}

#[cfg(not(windows))]
fn main() -> std::process::ExitCode {
    eprintln!("Cart's desktop application requires Windows.");
    std::process::ExitCode::FAILURE
}
