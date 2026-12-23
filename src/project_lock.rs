#[cfg(windows)]
mod platform {
    use crate::messages::choose;
    use std::ffi::c_void;
    use std::hash::{DefaultHasher, Hash, Hasher};
    use std::io;
    use std::path::Path;

    type Handle = *mut c_void;

    #[link(name = "kernel32")]
    unsafe extern "system" {
        fn CreateMutexW(attributes: *mut c_void, initial_owner: i32, name: *const u16) -> Handle;
        fn WaitForSingleObject(handle: Handle, milliseconds: u32) -> u32;
        fn ReleaseMutex(handle: Handle) -> i32;
        fn CloseHandle(handle: Handle) -> i32;
    }

    pub struct NamedLock(Handle);

    impl Drop for NamedLock {
        fn drop(&mut self) {
            unsafe {
                ReleaseMutex(self.0);
                CloseHandle(self.0);
            }
        }
    }

    pub fn acquire(path: &Path) -> crate::Result<NamedLock> {
        acquire_in(
            path.parent().expect("project path has a directory"),
            "project",
            choose(
                "Timed out waiting to update cart.toml",
                "等待更新 cart.toml 超时。",
            ),
        )
    }

    pub fn acquire_shims(directory: &Path) -> crate::Result<NamedLock> {
        acquire_in(
            directory,
            "shims",
            choose(
                "Timed out waiting to update Cart shims",
                "等待更新 Cart 启动器超时。",
            ),
        )
    }

    pub fn acquire_rules(directory: &Path) -> crate::Result<NamedLock> {
        acquire_in(
            directory,
            "rules",
            choose(
                "Timed out updating tools.toml.",
                "等待更新 tools.toml 超时。",
            ),
        )
    }

    fn acquire_in(directory: &Path, kind: &str, timeout: &str) -> crate::Result<NamedLock> {
        let path = directory.canonicalize()?;
        let mut hash = DefaultHasher::new();
        path.to_string_lossy().to_lowercase().hash(&mut hash);
        acquire_named(&format!("Local\\cart-{kind}-{:016x}", hash.finish()), timeout)
    }

    pub fn acquire_named(name: &str, timeout: &str) -> crate::Result<NamedLock> {
        let name: Vec<_> = name.encode_utf16().chain([0]).collect();
        let handle = unsafe { CreateMutexW(std::ptr::null_mut(), 0, name.as_ptr()) };
        if handle.is_null() {
            return Err(io::Error::last_os_error().into());
        }
        match unsafe { WaitForSingleObject(handle, 5000) } {
            0 | 0x80 => Ok(NamedLock(handle)),
            status => {
                let error = io::Error::last_os_error();
                unsafe { CloseHandle(handle) };
                if status == 0x102 {
                    Err(timeout.into())
                } else {
                    Err(error.into())
                }
            }
        }
    }
}

#[cfg(windows)]
pub use platform::{NamedLock, acquire, acquire_named, acquire_rules, acquire_shims};

#[cfg(not(windows))]
pub fn acquire(_path: &std::path::Path) -> crate::Result<std::sync::MutexGuard<'static, ()>> {
    static LOCK: std::sync::Mutex<()> = std::sync::Mutex::new(());
    LOCK.lock()
        .map_err(|_| "Could not lock project configuration".into())
}
