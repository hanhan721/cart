use crate::messages::{self, choose};
use crate::{Inventory, Result, discover, display_error, read_project};
use serde_json::{Value, json};
use std::collections::HashMap;
use std::ffi::OsString;
use std::fs;
use std::io;
use std::os::windows::ffi::{OsStrExt, OsStringExt};
use std::os::windows::fs::OpenOptionsExt;
use std::os::windows::io::{AsRawHandle, FromRawHandle, OwnedHandle, RawHandle};
use std::path::{Path, PathBuf};
use std::ptr::{null, null_mut};
use std::sync::{Arc, Mutex, mpsc};
use std::time::{Duration, Instant, SystemTime};

const MAX_FRAME: usize = 65_536;
const MAX_SNAPSHOT: usize = 64 * 1024 * 1024;
const MAX_CACHE: usize = 512;
const MAX_WORKERS: usize = 4;
const REQUEST_TIMEOUT: Duration = Duration::from_secs(1);

pub(crate) fn available() -> Result<bool> {
    Ok(connect(&PipeAddress::new(2)?, Instant::now() + REQUEST_TIMEOUT)?.is_some())
}

pub fn refresh_inventory(root: &Path) -> Result<()> {
    refresh_inventory_at(root, &PipeAddress::new(2)?)
}

fn refresh_inventory_at(root: &Path, address: &PipeAddress) -> Result<()> {
    inventory_at(root, true, address).map(|_| ())
}

pub fn inventory(root: &Path, force: bool) -> Result<Option<Value>> {
    inventory_at(root, force, &PipeAddress::new(2)?)
}

fn inventory_at(root: &Path, force: bool, address: &PipeAddress) -> Result<Option<Value>> {
    request_value(
        address,
        &json!({"op": "inventory", "path": root, "force": force}),
    )
}

pub fn project(path: &Path, force: bool) -> Result<Option<crate::Project>> {
    let Some(path) = path.to_str() else {
        return Ok(None);
    };
    let request = json!({"op": "project", "path": path, "force": force});
    request_value(&PipeAddress::new(2)?, &request)?
        .map(|mut reply| serde_json::from_value(reply["tools"].take()).map_err(Into::into))
        .transpose()
}

fn request_value(address: &PipeAddress, request: &Value) -> Result<Option<Value>> {
    let deadline = Instant::now() + REQUEST_TIMEOUT;
    let Some(pipe) = connect(address, deadline)? else {
        return Ok(None);
    };
    let request = serde_json::to_vec(request)?;
    write_frame(&pipe, &request, deadline)?;
    reply_value(serde_json::from_slice(&read_frame(&pipe, deadline)?)?).map(Some)
}

fn connect(address: &PipeAddress, deadline: Instant) -> Result<Option<OwnedHandle>> {
    let name = OsString::from_wide(&address.name[..address.name.len() - 1]);
    loop {
        match fs::OpenOptions::new()
            .read(true)
            .write(true)
            .custom_flags(0x4000_0000) // FILE_FLAG_OVERLAPPED
            .open(&name)
        {
            Ok(pipe) => return Ok(Some(pipe.into())),
            Err(error) if error.kind() == io::ErrorKind::NotFound => return Ok(None),
            Err(error) if error.raw_os_error() == Some(231) && Instant::now() < deadline => {
                std::thread::sleep(Duration::from_millis(20)); // ERROR_PIPE_BUSY
            }
            Err(error) => return Err(error.into()),
        }
    }
}

fn reply_value(mut reply: Value) -> Result<Value> {
    if reply["ok"].as_bool() == Some(true) {
        Ok(reply["value"].take())
    } else {
        Err(reply["error"]
            .as_str()
            .unwrap_or("Invalid Cart daemon response")
            .to_owned()
            .into())
    }
}

pub fn list_projects() -> Result<Option<Vec<(PathBuf, crate::Project)>>> {
    list_projects_at(&PipeAddress::new(2)?)
}

fn list_projects_at(address: &PipeAddress) -> Result<Option<Vec<(PathBuf, crate::Project)>>> {
    let deadline = Instant::now() + REQUEST_TIMEOUT;
    let Some(pipe) = connect(address, deadline)? else {
        return Ok(None);
    };
    write_frame(&pipe, br#"{"op":"list-projects"}"#, deadline)?;
    let length = reply_value(serde_json::from_slice(&read_frame(&pipe, deadline)?)?)?
        .as_u64()
        .filter(|&size| size > 0 && size <= MAX_SNAPSHOT as u64)
        .ok_or_else(|| io::Error::from(io::ErrorKind::InvalidData))? as usize;
    let mut snapshot = Vec::new();
    while snapshot.len() < length {
        let frame = read_frame(&pipe, deadline)?;
        if frame.len() > length - snapshot.len() {
            return Err(io::Error::from(io::ErrorKind::InvalidData).into());
        }
        snapshot.extend(frame);
    }
    Ok(Some(serde_json::from_slice(&snapshot)?))
}

#[repr(C)]
struct SecurityAttributes {
    length: u32,
    descriptor: RawHandle,
    inheritable: i32,
}

#[repr(C)]
struct Overlapped {
    internal: usize,
    internal_high: usize,
    offset: u64,
    event: RawHandle,
}

#[repr(C)]
struct StartupInfo {
    size: u32,
    reserved: *mut u16,
    desktop: *mut u16,
    title: *mut u16,
    position: [u32; 7],
    flags: u32,
    show: u16,
    reserved_size: u16,
    reserved_data: *mut u8,
    input: RawHandle,
    output: RawHandle,
    error: RawHandle,
}

#[repr(C)]
struct ProcessInfo {
    process: RawHandle,
    thread: RawHandle,
    process_id: u32,
    thread_id: u32,
}

#[link(name = "kernel32")]
unsafe extern "system" {
    fn CreateProcessW(
        application: *const u16,
        command_line: *mut u16,
        process_attrs: *const SecurityAttributes,
        thread_attrs: *const SecurityAttributes,
        inherit_handles: i32,
        flags: u32,
        environment: RawHandle,
        directory: *const u16,
        startup: *mut StartupInfo,
        information: *mut ProcessInfo,
    ) -> i32;
    fn GetCurrentProcess() -> RawHandle;
    fn GetNamedPipeServerProcessId(pipe: RawHandle, process_id: *mut u32) -> i32;
    fn OpenProcess(access: u32, inherit: i32, process_id: u32) -> RawHandle;
    fn QueryFullProcessImageNameW(
        process: RawHandle,
        flags: u32,
        name: *mut u16,
        size: *mut u32,
    ) -> i32;
    fn TerminateProcess(process: RawHandle, exit_code: u32) -> i32;
    fn ProcessIdToSessionId(pid: u32, session: *mut u32) -> i32;
    fn LocalFree(memory: RawHandle) -> RawHandle;
    fn CreateEventW(
        attrs: *const SecurityAttributes,
        manual: i32,
        initial: i32,
        name: *const u16,
    ) -> RawHandle;
    fn CreateNamedPipeW(
        name: *const u16,
        access: u32,
        mode: u32,
        instances: u32,
        out_size: u32,
        in_size: u32,
        timeout: u32,
        attrs: *const SecurityAttributes,
    ) -> RawHandle;
    fn ConnectNamedPipe(pipe: RawHandle, operation: *mut Overlapped) -> i32;
    fn ReadFile(
        pipe: RawHandle,
        bytes: *mut u8,
        size: u32,
        count: *mut u32,
        operation: *mut Overlapped,
    ) -> i32;
    fn WriteFile(
        pipe: RawHandle,
        bytes: *const u8,
        size: u32,
        count: *mut u32,
        operation: *mut Overlapped,
    ) -> i32;
    fn WaitForSingleObject(event: RawHandle, timeout: u32) -> u32;
    fn CancelIoEx(pipe: RawHandle, operation: *mut Overlapped) -> i32;
    fn GetOverlappedResult(
        pipe: RawHandle,
        operation: *mut Overlapped,
        count: *mut u32,
        wait: i32,
    ) -> i32;
}

#[link(name = "advapi32")]
unsafe extern "system" {
    fn OpenProcessToken(process: RawHandle, access: u32, token: *mut RawHandle) -> i32;
    fn GetTokenInformation(
        token: RawHandle,
        class: u32,
        buffer: *mut u8,
        size: u32,
        length: *mut u32,
    ) -> i32;
    fn ConvertSidToStringSidW(sid: RawHandle, text: *mut *mut u16) -> i32;
    fn ConvertStringSecurityDescriptorToSecurityDescriptorW(
        text: *const u16,
        revision: u32,
        descriptor: *mut RawHandle,
        size: *mut u32,
    ) -> i32;
}

fn wide(text: &str) -> Vec<u16> {
    text.encode_utf16().chain([0]).collect()
}

fn checked(ok: i32) -> io::Result<()> {
    if ok == 0 {
        Err(io::Error::last_os_error())
    } else {
        Ok(())
    }
}

pub fn launch() -> Result<()> {
    let exe = std::env::current_exe()?;
    let path: Vec<_> = exe.as_os_str().encode_wide().collect();
    let application: Vec<_> = path.iter().copied().chain([0]).collect();
    let mut command_line: Vec<_> = ['"' as u16]
        .into_iter()
        .chain(path)
        .chain(wide("\" --serve"))
        .collect();
    unsafe {
        let mut startup: StartupInfo = std::mem::zeroed();
        startup.size = size_of::<StartupInfo>() as u32;
        let mut info: ProcessInfo = std::mem::zeroed();
        // Keep the daemon clear of the shell's console and redirected pipe handles.
        checked(CreateProcessW(
            application.as_ptr(),
            command_line.as_mut_ptr(),
            null(),
            null(),
            0,
            0x0800_0000,
            null_mut(),
            null(),
            &mut startup,
            &mut info,
        ))?;
        drop(OwnedHandle::from_raw_handle(info.thread));
        drop(OwnedHandle::from_raw_handle(info.process));
    }
    Ok(())
}

pub fn identity() -> io::Result<(String, u32)> {
    unsafe {
        let mut token = null_mut();
        checked(OpenProcessToken(GetCurrentProcess(), 8, &mut token))?; // TOKEN_QUERY
        let token = OwnedHandle::from_raw_handle(token);
        let mut size = 0;
        GetTokenInformation(token.as_raw_handle(), 1, null_mut(), 0, &mut size); // TokenUser
        if size == 0 {
            return Err(io::Error::last_os_error());
        }
        let mut info = vec![0usize; (size as usize).div_ceil(size_of::<usize>())];
        checked(GetTokenInformation(
            token.as_raw_handle(),
            1,
            info.as_mut_ptr().cast(),
            size,
            &mut size,
        ))?;
        let mut sid = null_mut();
        checked(ConvertSidToStringSidW(info[0] as RawHandle, &mut sid))?;
        let len = (0..).take_while(|&i| *sid.add(i) != 0).count();
        let user = String::from_utf16_lossy(std::slice::from_raw_parts(sid, len));
        LocalFree(sid.cast());
        let mut session = 0;
        checked(ProcessIdToSessionId(std::process::id(), &mut session))?;
        Ok((user, session))
    }
}

struct PipeAddress {
    name: Vec<u16>,
    descriptor: RawHandle,
}

impl PipeAddress {
    fn new(version: u32) -> io::Result<Self> {
        let (sid, session) = identity()?;
        let name = wide(&format!(r"\\.\pipe\cart-v{version}-{sid}-{session}"));
        let mut descriptor = null_mut();
        let sddl = wide(&format!("O:{sid}D:P(A;;GA;;;{sid})"));
        unsafe {
            checked(ConvertStringSecurityDescriptorToSecurityDescriptorW(
                sddl.as_ptr(),
                1,
                &mut descriptor,
                null_mut(),
            ))?;
        }
        Ok(Self { name, descriptor })
    }

    fn listen(&self, first: bool) -> io::Result<OwnedHandle> {
        let attrs = SecurityAttributes {
            length: size_of::<SecurityAttributes>() as u32,
            descriptor: self.descriptor,
            inheritable: 0,
        };
        // Overlapped duplex I/O, byte stream, local clients only.
        let access = 0x4000_0003 | if first { 0x0008_0000 } else { 0 };
        let handle = unsafe {
            CreateNamedPipeW(
                self.name.as_ptr(),
                access,
                8,
                (MAX_WORKERS * 2 + 2) as u32,
                4096,
                4096,
                0,
                &attrs,
            )
        };
        if handle as isize == -1 {
            Err(io::Error::last_os_error())
        } else {
            Ok(unsafe { OwnedHandle::from_raw_handle(handle) })
        }
    }
}

impl Drop for PipeAddress {
    fn drop(&mut self) {
        unsafe {
            LocalFree(self.descriptor);
        }
    }
}

pub fn stop_installed(executable: &Path) -> Result<()> {
    for version in [2, 1] {
        stop_installed_version(executable, version)?;
    }
    Ok(())
}

fn stop_installed_version(executable: &Path, version: u32) -> Result<()> {
    let address = PipeAddress::new(version)?;
    let name = OsString::from_wide(&address.name[..address.name.len() - 1]);
    let deadline = Instant::now() + REQUEST_TIMEOUT;
    let pipe = loop {
        match fs::OpenOptions::new().read(true).write(true).open(&name) {
            Ok(pipe) => break pipe,
            Err(error) if error.kind() == io::ErrorKind::NotFound => return Ok(()),
            Err(error) if error.raw_os_error() == Some(231) && Instant::now() < deadline => {
                std::thread::sleep(Duration::from_millis(20)); // ERROR_PIPE_BUSY
            }
            Err(error) => return Err(error.into()),
        }
    };
    let mut pid = 0;
    unsafe {
        checked(GetNamedPipeServerProcessId(pipe.as_raw_handle(), &mut pid))?;
    }
    drop(pipe);

    // Keep a handle while checking the path so PID reuse cannot change the target.
    let query = unsafe { OpenProcess(0x101000, 0, pid) }; // SYNCHRONIZE | QUERY_LIMITED_INFORMATION
    if query.is_null() {
        let error = io::Error::last_os_error();
        return if error.raw_os_error() == Some(87) {
            Ok(())
        } else {
            Err(error.into())
        };
    }
    let query = unsafe { OwnedHandle::from_raw_handle(query) };
    let mut image = vec![0; 32768];
    let mut size = image.len() as u32;
    unsafe {
        if WaitForSingleObject(query.as_raw_handle(), 0) == 0 {
            return Ok(());
        }
        checked(QueryFullProcessImageNameW(
            query.as_raw_handle(),
            0,
            image.as_mut_ptr(),
            &mut size,
        ))?;
    }
    let image = PathBuf::from(OsString::from_wide(&image[..size as usize]));
    if fs::canonicalize(image)? != fs::canonicalize(executable)? {
        return Ok(());
    }

    // The daemon holds only in-memory caches. Wait for its image to unlock before copying files.
    println!("cart-daemon-stopping");
    unsafe {
        let process = OpenProcess(1, 0, pid); // PROCESS_TERMINATE
        if process.is_null() {
            let error = io::Error::last_os_error();
            return if WaitForSingleObject(query.as_raw_handle(), 0) == 0 {
                Ok(())
            } else {
                Err(error.into())
            };
        }
        let process = OwnedHandle::from_raw_handle(process);
        if let Err(error) = checked(TerminateProcess(process.as_raw_handle(), 0))
            && WaitForSingleObject(query.as_raw_handle(), 0) != 0
        {
            return Err(error.into());
        }
        if WaitForSingleObject(query.as_raw_handle(), 2000) != 0 {
            println!("cart-daemon-stop-timeout");
            return Err(choose(
                "Timed out waiting for the installed Cart background process to stop",
                "等待此安装的 Cart 后台进程退出超时。",
            )
            .into());
        }
    }
    Ok(())
}

fn pipe_io(
    pipe: &OwnedHandle,
    deadline: Option<Instant>,
    connecting: bool,
    start: impl FnOnce(RawHandle, *mut Overlapped) -> i32,
) -> io::Result<usize> {
    let timeout = || io::Error::from(io::ErrorKind::TimedOut);
    if deadline.is_some_and(|deadline| Instant::now() >= deadline) {
        return Err(timeout());
    }
    let event = unsafe { CreateEventW(null(), 1, 0, null()) };
    if event.is_null() {
        return Err(io::Error::last_os_error());
    }
    let event = unsafe { OwnedHandle::from_raw_handle(event) };
    let handle = pipe.as_raw_handle();
    let mut operation = Overlapped {
        internal: 0,
        internal_high: 0,
        offset: 0,
        event: event.as_raw_handle(),
    };
    let mut count = 0;
    if start(handle, &mut operation) != 0 {
        if !connecting {
            unsafe {
                checked(GetOverlappedResult(handle, &mut operation, &mut count, 0))?;
            }
        }
        return Ok(count as usize);
    }
    let error = io::Error::last_os_error();
    match error.raw_os_error() {
        Some(535) if connecting => return Ok(0), // ERROR_PIPE_CONNECTED
        Some(997) => {}                          // ERROR_IO_PENDING
        _ => return Err(error),
    }
    let wait_ms = deadline.map_or(u32::MAX, |deadline| {
        deadline
            .saturating_duration_since(Instant::now())
            .as_millis() as u32
    });
    let wait = unsafe { WaitForSingleObject(event.as_raw_handle(), wait_ms) };
    if wait != 0 {
        let error = if wait == 258 {
            timeout()
        } else {
            io::Error::last_os_error()
        };
        // Keep the OVERLAPPED state and caller's buffer alive until cancellation completes.
        unsafe {
            CancelIoEx(handle, &mut operation);
            GetOverlappedResult(handle, &mut operation, &mut count, 1);
        }
        return Err(error);
    }
    unsafe {
        checked(GetOverlappedResult(handle, &mut operation, &mut count, 0))?;
    }
    Ok(count as usize)
}

fn read_exact(pipe: &OwnedHandle, mut bytes: &mut [u8], deadline: Instant) -> io::Result<()> {
    while !bytes.is_empty() {
        let count = pipe_io(pipe, Some(deadline), false, |handle, operation| unsafe {
            ReadFile(
                handle,
                bytes.as_mut_ptr(),
                bytes.len() as u32,
                null_mut(),
                operation,
            )
        })?;
        if count == 0 {
            return Err(io::ErrorKind::UnexpectedEof.into());
        }
        bytes = &mut bytes[count..];
    }
    Ok(())
}

type CacheSlots<T> = Mutex<HashMap<PathBuf, Arc<Mutex<Option<T>>>>>;

struct CachedProject {
    modified: SystemTime,
    path: PathBuf,
    tools: crate::Project,
}

#[derive(Default)]
struct Cache {
    configs: CacheSlots<CachedProject>,
    inventories: CacheSlots<(Option<SystemTime>, Inventory)>,
}

fn slot<T>(map: &CacheSlots<T>, path: &Path) -> Result<Arc<Mutex<Option<T>>>> {
    let mut map = map
        .lock()
        .map_err(|_| choose("cart cache lock failed", "无法访问 Cart 缓存。"))?;
    if map.len() >= MAX_CACHE && !map.contains_key(path) {
        // Avoid replacing slots still in use by other requests.
        map.retain(|_, cached| Arc::strong_count(cached) > 1);
    }
    Ok(map.entry(path.into()).or_default().clone())
}

impl Cache {
    fn list_projects(&self) -> Result<Vec<(PathBuf, crate::Project)>> {
        let lock_error = || {
            choose(
                "cart project lock failed",
                "无法访问 Cart 后台的项目配置缓存。",
            )
        };
        let slots: Vec<_> = self
            .configs
            .lock()
            .map_err(|_| lock_error())?
            .values()
            .cloned()
            .collect();
        let mut projects = Vec::new();
        for slot in slots {
            if let Some(project) = slot.lock().map_err(|_| lock_error())?.as_ref() {
                projects.push((project.path.clone(), project.tools.clone()));
            }
        }
        Ok(projects)
    }

    fn request(&self, request: &Value) -> Result<Value> {
        let path = PathBuf::from(
            request["path"]
                .as_str()
                .ok_or(choose("Missing path", "后台请求缺少路径。"))?,
        );
        if !path.is_absolute() {
            return Err(choose("Expected an absolute path", "请求路径必须是绝对路径。").into());
        }
        let key = fs::canonicalize(&path)?;
        let force = request["force"].as_bool().unwrap_or(false);
        match request["op"].as_str() {
            Some("inventory") => {
                let slot = slot(&self.inventories, &key)?;
                let mut inventory = slot.lock().map_err(|_| {
                    choose(
                        "cart inventory lock failed",
                        "无法访问 Cart 后台的工具清单缓存。",
                    )
                })?;
                let stamp = fs::metadata(path.join("tools.toml"))
                    .and_then(|m| m.modified())
                    .ok();
                if force || inventory.as_ref().is_none_or(|(saved, _)| *saved != stamp) {
                    *inventory = None;
                    // A running daemon outlives Settings changes. Refresh before producing diagnostics.
                    messages::set_locale(messages::saved_locale());
                    *inventory = Some((stamp, discover(&path)?));
                }
                Ok(crate::inventory_data(
                    &inventory.as_ref().expect("inventory is loaded").1,
                ))
            }
            Some("project")
                if path
                    .file_name()
                    .is_some_and(|name| name.eq_ignore_ascii_case("cart.toml")) =>
            {
                if let Some(root) = request["invalidate_inventory"].as_str().map(Path::new)
                    && root.is_absolute()
                    && let Ok(root) = fs::canonicalize(root)
                {
                    // The shell already has the inventory from `use`. Reload lazily for other shells.
                    self.inventories
                        .lock()
                        .map_err(|_| {
                            choose(
                                "cart inventory lock failed",
                                "无法访问 Cart 后台的工具清单缓存。",
                            )
                        })?
                        .remove(&root);
                }
                let slot = slot(&self.configs, &key)?;
                let mut config = slot.lock().map_err(|_| {
                    choose(
                        "cart project lock failed",
                        "无法访问 Cart 后台的项目配置缓存。",
                    )
                })?;
                for _ in 0..2 {
                    let modified = fs::metadata(&path)?.modified()?;
                    if let Some(project) = config.as_ref() {
                        if !force && project.modified == modified {
                            return Ok(json!({"tools": project.tools, "parsed": false}));
                        }
                    }
                    messages::set_locale(messages::saved_locale());
                    let tools = read_project(&path);
                    if fs::metadata(&path)?.modified()? == modified {
                        let tools = tools?;
                        let value = json!({"tools": tools, "parsed": true});
                        *config = Some(CachedProject {
                            modified,
                            path,
                            tools,
                        });
                        return Ok(value);
                    }
                }
                Err(choose(
                    "cart.toml changed while reading; retry cart refresh",
                    "读取期间 cart.toml 发生了变化。请运行 `cart refresh` 重试。",
                )
                .into())
            }
            _ => Err(choose("Unknown cart daemon request", "无法识别此后台请求。").into()),
        }
    }
}

fn read_frame(pipe: &OwnedHandle, deadline: Instant) -> Result<Vec<u8>> {
    let mut header = [0u8; 4];
    read_exact(pipe, &mut header, deadline)?;
    let size = u32::from_le_bytes(header) as usize;
    if size == 0 || size > MAX_FRAME {
        return Err(choose("Invalid cart request size", "Cart 后台的请求大小无效。").into());
    }
    let mut bytes = vec![0; size];
    read_exact(pipe, &mut bytes, deadline)?;
    Ok(bytes)
}

fn write_frame(pipe: &OwnedHandle, payload: &[u8], deadline: Instant) -> Result<()> {
    if payload.len() > MAX_FRAME {
        return Err(choose(
            "Cart response is too large",
            "Cart 后台的响应超出大小限制。",
        )
        .into());
    }
    let mut frame = Vec::with_capacity(payload.len() + 4);
    frame.extend_from_slice(&(payload.len() as u32).to_le_bytes());
    frame.extend_from_slice(payload);
    let mut remaining = frame.as_slice();
    while !remaining.is_empty() {
        let count = pipe_io(pipe, Some(deadline), false, |handle, operation| unsafe {
            WriteFile(
                handle,
                remaining.as_ptr(),
                remaining.len() as u32,
                null_mut(),
                operation,
            )
        })?;
        if count == 0 {
            return Err(io::Error::from(io::ErrorKind::WriteZero).into());
        }
        remaining = &remaining[count..];
    }
    Ok(())
}

fn handle_request(pipe: &OwnedHandle, cache: &Cache) -> Result<()> {
    let deadline = Instant::now() + REQUEST_TIMEOUT;
    let request: Value = serde_json::from_slice(&read_frame(pipe, deadline)?)?;
    if request["op"] == "list-projects" {
        let snapshot = serde_json::to_vec(&cache.list_projects()?)?;
        if snapshot.len() > MAX_SNAPSHOT {
            return Err(io::Error::from(io::ErrorKind::InvalidData).into());
        }
        write_frame(
            pipe,
            &serde_json::to_vec(&json!({"ok": true, "value": snapshot.len()}))?,
            deadline,
        )?;
        for chunk in snapshot.chunks(MAX_FRAME) {
            write_frame(pipe, chunk, deadline)?;
        }
    } else {
        let value = match cache.request(&request) {
            Ok(value) => json!({"ok": true, "value": value}),
            Err(error) => json!({"ok": false, "error": display_error(error.as_ref())}),
        };
        write_frame(pipe, &serde_json::to_vec(&value)?, deadline)?;
    }
    // Leave the instance open until the client consumes the reply and disconnects.
    let _ = read_exact(pipe, &mut [0], deadline);
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::Barrier;

    #[test]
    fn list_projects_streams_cached_references_even_after_files_vanish() {
        let cache = Cache::default();
        assert!(cache.list_projects().unwrap().is_empty());
        let directory = Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("target")
            .join(format!("test-list-project-{}", std::process::id()));
        fs::create_dir_all(&directory).unwrap();
        let path = directory.join("cart.toml");
        fs::write(&path, "[tools]\njava = { version = '21.0.2' }\n").unwrap();
        cache
            .request(&json!({"op":"project", "path":path}))
            .unwrap();
        fs::remove_file(&path).unwrap();
        fs::remove_dir(&directory).unwrap();
        // Populate enough successful cached configurations to exceed the wire frame size.
        for index in 0..300 {
            let file = directory
                .join(format!("{index}-{}", "long-project-name".repeat(14)))
                .join("cart.toml");
            let cached = slot(&cache.configs, &file).unwrap();
            *cached.lock().unwrap() = Some(CachedProject {
                modified: SystemTime::UNIX_EPOCH,
                path: file,
                tools: crate::Project::from([("node".into(), Some("22.14.0".into()))]),
            });
        }
        assert!(
            serde_json::to_vec(&cache.list_projects().unwrap())
                .unwrap()
                .len()
                > MAX_FRAME
        );
        let mut address = PipeAddress::new(2).unwrap();
        address.name = wide(&format!(r"\\.\pipe\cart-list-test-{}", std::process::id()));
        assert!(list_projects_at(&address).unwrap().is_none());
        let server = address.listen(true).unwrap();
        let projects = std::thread::scope(|scope| {
            let worker = scope.spawn(|| {
                pipe_io(
                    &server,
                    Some(Instant::now() + REQUEST_TIMEOUT),
                    true,
                    |handle, operation| unsafe { ConnectNamedPipe(handle, operation) },
                )
                .unwrap();
                handle_request(&server, &cache).unwrap();
            });
            let projects = list_projects_at(&address).unwrap().unwrap();
            worker.join().unwrap();
            projects
        });
        assert_eq!(projects.len(), 301);
        let (_, tools) = projects.iter().find(|(file, _)| *file == path).unwrap();
        assert_eq!(tools["java"].as_deref(), Some("21.0.2"));
    }

    #[test]
    fn refresh_inventory_updates_cached_root() {
        let id = std::process::id();
        let root = Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("target")
            .join(format!("test-daemon-inventory-{id}"));
        fs::create_dir_all(&root).unwrap();
        let cache = Cache::default();
        let request = json!({"op": "inventory", "path": root});
        assert!(cache.request(&request).unwrap()["java"]["21.0.2"].is_null());
        fs::create_dir_all(root.join("java/21.0.2")).unwrap();
        assert!(cache.request(&request).unwrap()["java"]["21.0.2"].is_null());

        let mut address = PipeAddress::new(2).unwrap();
        address.name = wide(&format!(r"\\.\pipe\cart-inventory-test-{id}"));
        let pipe = address.listen(true).unwrap();
        std::thread::scope(|scope| {
            let server = scope.spawn(|| {
                pipe_io(
                    &pipe,
                    Some(Instant::now() + REQUEST_TIMEOUT),
                    true,
                    |handle, operation| unsafe { ConnectNamedPipe(handle, operation) },
                )
                .unwrap();
                handle_request(&pipe, &cache).unwrap();
            });
            let inventory = inventory_at(&root, true, &address).unwrap().unwrap();
            assert!(inventory["java"]["21.0.2"]["home"].is_string());
            server.join().unwrap();
        });
        assert!(cache.request(&request).unwrap()["java"]["21.0.2"]["home"].is_string());
        fs::create_dir_all(root.join("maven/3.9")).unwrap();
        fs::write(root.join("tools.toml"), "[tools.Maven]\nexe='mvn.cmd'\n").unwrap();
        assert!(cache.request(&request).unwrap()["maven"]["3.9"]["exe"].is_string());
        fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn simultaneous_requests_parse_a_changed_project_once() {
        let dir = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
            .join("target")
            .join(format!("test-daemon-{}", std::process::id()));
        fs::create_dir_all(&dir).unwrap();
        let path = dir.join("cart.toml");
        fs::write(
            &path,
            "[tools]\njava = { distribution = 'openjdk', version = '21.0.2' }\n",
        )
        .unwrap();
        let cache = Cache::default();
        let request = json!({"op":"project", "path":path});
        let initial_time = fs::metadata(&path).unwrap().modified().unwrap();
        assert_eq!(cache.request(&request).unwrap()["tools"]["java"], "21.0.2");
        fs::write(
            &path,
            "[tools]\njava = { distribution = 'openjdk', version = '25.0.2' }\n",
        )
        .unwrap();
        fs::File::options()
            .write(true)
            .open(&path)
            .unwrap()
            .set_modified(initial_time + Duration::from_secs(2))
            .unwrap();
        let barrier = Barrier::new(2);
        let (a, b) = std::thread::scope(|scope| {
            let work = || {
                barrier.wait();
                cache.request(&request).unwrap()
            };
            let a = scope.spawn(work);
            let b = scope.spawn(work);
            (a.join().unwrap(), b.join().unwrap())
        });
        assert_eq!(a["tools"]["java"], "25.0.2");
        assert_eq!(b["tools"]["java"], "25.0.2");
        assert_ne!(a["parsed"], b["parsed"]);
    }
}

pub fn serve() -> Result<()> {
    let address = PipeAddress::new(2)?;
    let mut pipe = match address.listen(true) {
        Ok(pipe) => pipe,
        Err(error) if error.kind() == io::ErrorKind::PermissionDenied => return Ok(()),
        Err(error) => return Err(error.into()),
    };
    let cache = Arc::new(Cache::default());
    let (pending, receiver) = mpsc::sync_channel::<OwnedHandle>(MAX_WORKERS);
    let receiver = Arc::new(Mutex::new(receiver));
    for _ in 0..MAX_WORKERS {
        let receiver = Arc::clone(&receiver);
        let cache = Arc::clone(&cache);
        std::thread::spawn(move || {
            loop {
                let connection = receiver.lock().unwrap().recv();
                let Ok(connection) = connection else { break };
                let _ = handle_request(&connection, &cache);
            }
        });
    }
    loop {
        let result = pipe_io(&pipe, None, true, |handle, operation| unsafe {
            ConnectNamedPipe(handle, operation)
        });
        match result {
            Err(error) if matches!(error.raw_os_error(), Some(109 | 232)) => {
                pipe = address.listen(false)?;
                continue;
            }
            Err(error) => return Err(error.into()),
            Ok(_) => {}
        }
        // Keep the pipe name owned while the accepted instance is processed.
        let connection = std::mem::replace(&mut pipe, address.listen(false)?);
        let _ = pending.try_send(connection);
    }
}
