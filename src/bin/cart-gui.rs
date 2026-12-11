#![cfg_attr(windows, windows_subsystem = "windows")]

#[cfg(windows)]
#[path = "../gui/window.rs"]
mod window;

#[cfg(windows)]
fn main() {
    window::run();
}

#[cfg(not(windows))]
fn main() {
    eprintln!("Cart GUI requires Windows.");
}
