use crate::choose;
use std::ffi::c_void;
use std::fmt;
use std::io::{self, Read};
use std::ptr::{null, null_mut};
use url::{Position, Url};

type Handle = *mut c_void;

#[link(name = "winhttp")]
unsafe extern "system" {
    fn WinHttpOpen(
        agent: *const u16,
        access: u32,
        proxy: *const u16,
        bypass: *const u16,
        flags: u32,
    ) -> Handle;
    fn WinHttpCloseHandle(handle: Handle) -> i32;
    fn WinHttpSetTimeouts(
        handle: Handle,
        resolve: i32,
        connect: i32,
        send: i32,
        receive: i32,
    ) -> i32;
    fn WinHttpConnect(session: Handle, server: *const u16, port: u16, reserved: u32) -> Handle;
    fn WinHttpOpenRequest(
        connection: Handle,
        verb: *const u16,
        object: *const u16,
        version: *const u16,
        referrer: *const u16,
        accept: *const *const u16,
        flags: u32,
    ) -> Handle;
    fn WinHttpSendRequest(
        request: Handle,
        headers: *const u16,
        headers_len: u32,
        body: *mut c_void,
        body_len: u32,
        total_len: u32,
        context: usize,
    ) -> i32;
    fn WinHttpReceiveResponse(request: Handle, reserved: *mut c_void) -> i32;
    fn WinHttpQueryHeaders(
        request: Handle,
        level: u32,
        name: *const u16,
        buffer: *mut c_void,
        size: *mut u32,
        index: *mut u32,
    ) -> i32;
    fn WinHttpReadData(request: Handle, buffer: *mut c_void, len: u32, read: *mut u32) -> i32;
}

fn wide(value: &str) -> Vec<u16> {
    value.encode_utf16().chain([0]).collect()
}

fn check(value: i32) -> io::Result<()> {
    if value == 0 {
        Err(io::Error::last_os_error())
    } else {
        Ok(())
    }
}

struct Internet(Handle);

impl Internet {
    fn new(handle: Handle) -> io::Result<Self> {
        if handle.is_null() {
            Err(io::Error::last_os_error())
        } else {
            Ok(Self(handle))
        }
    }
}

impl Drop for Internet {
    fn drop(&mut self) {
        unsafe { WinHttpCloseHandle(self.0) };
    }
}

#[derive(Clone, Copy)]
pub(super) struct Client {
    allow_local_http: bool,
    timeouts: [i32; 4],
}

impl Client {
    pub(super) fn new() -> Self {
        Self {
            allow_local_http: false,
            timeouts: [10_000, 10_000, 20_000, 20_000],
        }
    }

    #[cfg(test)]
    pub(super) fn for_test() -> Self {
        Self {
            allow_local_http: true,
            ..Self::new()
        }
    }

    pub(super) fn get(&self, url: &Url, headers: &str) -> crate::Result<Response> {
        let host = url.host_str().ok_or_else(invalid_url)?;
        let port = url.port_or_known_default().ok_or_else(invalid_url)?;
        let secure = url.scheme() == "https";
        if !(secure || (self.allow_local_http && host == "127.0.0.1" && url.scheme() == "http"))
            || !url.username().is_empty()
            || url.password().is_some()
        {
            return Err(invalid_url().into());
        }
        let bypass = self.allow_local_http || bypasses_proxy(host);
        let proxy = if bypass { None } else { proxy()? };
        let (access, proxy_name) = match &proxy {
            Some(name) => (3, name.as_ptr()), // WINHTTP_ACCESS_TYPE_NAMED_PROXY
            None if bypass => (1, null()),    // WINHTTP_ACCESS_TYPE_NO_PROXY
            None => (4, null()),              // WINHTTP_ACCESS_TYPE_AUTOMATIC_PROXY
        };
        unsafe {
            let session = Internet::new(WinHttpOpen(
                wide(concat!("cart/", env!("CARGO_PKG_VERSION"))).as_ptr(),
                access,
                proxy_name,
                null(),
                0,
            ))?;
            let [resolve, connect, send, receive] = self.timeouts;
            check(WinHttpSetTimeouts(session.0, resolve, connect, send, receive))?;
            let connection =
                Internet::new(WinHttpConnect(session.0, wide(host).as_ptr(), port, 0))?;
            // WinHTTP follows redirects and disallows downgrades to HTTP by default.
            let request = Internet::new(WinHttpOpenRequest(
                connection.0,
                null(),
                wide(&url[Position::BeforePath..Position::AfterQuery]).as_ptr(),
                null(),
                null(),
                null(),
                if secure { 0x0080_0000 } else { 0 },
            ))?; // WINHTTP_FLAG_SECURE
            let headers = (!headers.is_empty()).then(|| wide(headers));
            check(WinHttpSendRequest(
                request.0,
                headers.as_ref().map_or(null(), |headers| headers.as_ptr()),
                if headers.is_some() { u32::MAX } else { 0 },
                null_mut(),
                0,
                0,
                0,
            ))?;
            check(WinHttpReceiveResponse(request.0, null_mut()))?;
            Ok(Response {
                request,
                _connection: connection,
                _session: session,
            })
        }
    }
}

pub(crate) fn release_metadata(url: &Url, headers: &str) -> crate::Result<Vec<u8>> {
    const LIMIT: u64 = 1024 * 1024;
    let client = Client {
        timeouts: [3_000, 3_000, 5_000, 5_000],
        ..Client::new()
    };
    let response = client.get(url, headers)?;
    let status = response.status()?;
    if status != 200 {
        return Err(StatusError(status).into());
    }
    let mut body = Vec::new();
    response.take(LIMIT + 1).read_to_end(&mut body)?;
    if body.len() as u64 > LIMIT {
        return Err(choose("GitHub release response is too large", "GitHub 版本响应过大").into());
    }
    Ok(body)
}

fn invalid_url() -> io::Error {
    io::Error::new(
        io::ErrorKind::InvalidInput,
        choose("Invalid HTTPS download URL", "HTTPS 下载地址无效"),
    )
}

fn bypasses_proxy(host: &str) -> bool {
    let bypass = std::env::var("NO_PROXY").unwrap_or_default();
    bypass.split(',').map(str::trim).any(|domain| {
        let domain = domain.trim_start_matches('.');
        domain == "*"
            || host.eq_ignore_ascii_case(domain)
            || host
                .to_ascii_lowercase()
                .ends_with(&format!(".{}", domain.to_ascii_lowercase()))
    })
}

fn proxy() -> crate::Result<Option<Vec<u16>>> {
    for key in ["HTTPS_PROXY", "ALL_PROXY"] {
        if let Ok(value) = std::env::var(key)
            && !value.trim().is_empty()
        {
            let value = value.trim();
            let url = if value.contains("://") {
                Url::parse(value)?
            } else {
                Url::parse(&format!("http://{value}"))?
            };
            if url.scheme() != "http" || !url.username().is_empty() || url.password().is_some() {
                return Err(choose(
                    "Expected an HTTP proxy without credentials in the proxy URL",
                    "代理地址应为不带凭据的 HTTP 代理",
                )
                .into());
            }
            let host = url.host_str().ok_or_else(invalid_url)?;
            let port = url.port_or_known_default().ok_or_else(invalid_url)?;
            return Ok(Some(wide(&format!("{host}:{port}"))));
        }
    }
    Ok(None)
}

pub(super) struct Response {
    request: Internet,
    _connection: Internet,
    _session: Internet,
}

impl Response {
    pub(super) fn status(&self) -> io::Result<u32> {
        let mut status = 0u32;
        let mut size = 4;
        unsafe {
            check(WinHttpQueryHeaders(
                self.request.0,
                19 | 0x2000_0000,
                null(),
                (&mut status as *mut u32).cast(),
                &mut size,
                null_mut(),
            ))?;
        }
        Ok(status)
    }

    pub(super) fn header(&self, name: &str) -> io::Result<Option<String>> {
        let name = wide(name);
        let mut bytes = 0;
        // WINHTTP_QUERY_CUSTOM reads a response header by its Unicode name.
        unsafe {
            WinHttpQueryHeaders(
                self.request.0,
                65535,
                name.as_ptr(),
                null_mut(),
                &mut bytes,
                null_mut(),
            )
        };
        let error = io::Error::last_os_error();
        match error.raw_os_error() {
            Some(12150) => return Ok(None), // ERROR_WINHTTP_HEADER_NOT_FOUND
            Some(122) if bytes > 0 && bytes <= 16 * 1024 => {} // ERROR_INSUFFICIENT_BUFFER
            _ => return Err(error),
        }
        let mut buffer = vec![0u16; (bytes as usize).div_ceil(2)];
        unsafe {
            check(WinHttpQueryHeaders(
                self.request.0,
                65535,
                name.as_ptr(),
                buffer.as_mut_ptr().cast(),
                &mut bytes,
                null_mut(),
            ))?;
        }
        Ok(Some(String::from_utf16_lossy(
            &buffer[..bytes as usize / 2],
        )))
    }
}

impl Read for Response {
    fn read(&mut self, buffer: &mut [u8]) -> io::Result<usize> {
        if buffer.is_empty() {
            return Ok(0);
        }
        let mut count = 0;
        let len = u32::try_from(buffer.len()).unwrap_or(u32::MAX);
        unsafe {
            check(WinHttpReadData(
                self.request.0,
                buffer.as_mut_ptr().cast(),
                len,
                &mut count,
            ))?
        };
        Ok(count as usize)
    }
}

#[derive(Debug)]
pub(super) struct StatusError(pub(super) u32);

impl fmt::Display for StatusError {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(formatter, "HTTP {}", self.0)
    }
}

impl std::error::Error for StatusError {}
