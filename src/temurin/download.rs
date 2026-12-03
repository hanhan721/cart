use super::Asset;
use super::http::{Client, Response, StatusError};
use crate::{Result, choose};
use sha2::{Digest, Sha256};
use std::fs::{self, File, OpenOptions};
use std::io::{self, IsTerminal, Read, Write};
use std::path::{Path, PathBuf};
use std::thread;
use std::time::{Duration, Instant};

const ATTEMPTS: usize = 3;

pub(super) fn fetch(client: &Client, cache: &Path, asset: &Asset) -> Result<PathBuf> {
    let part = cache.join(format!("java-{}-{}.part", asset.version, asset.sha256));
    for attempt in 1..=ATTEMPTS {
        let size = partial_size(&part)?;
        if size > asset.size {
            discard(&part)?;
        }
        let offset = if size <= asset.size { size } else { 0 };
        let result = if offset == asset.size {
            Ok(())
        } else {
            transfer(client, &part, asset, offset)
        };
        match result {
            Ok(()) => {
                eprintln!("{}", choose("Verifying SHA-256…", "正在校验 SHA-256…"));
                let mut sha = Sha256::new();
                let count = io::copy(&mut File::open(&part)?, &mut sha)?;
                if count == asset.size && format!("{:x}", sha.finalize()) == asset.sha256 {
                    return Ok(part);
                }
                discard(&part)?;
                return Err(choose(
                    "SHA-256 mismatch. The invalid download was discarded.",
                    "SHA-256 校验失败，已清理损坏的下载文件。",
                )
                .into());
            }
            Err(error) if attempt < ATTEMPTS && retryable(error.as_ref()) => {
                eprintln!(
                    "{} ({attempt}/{ATTEMPTS}): {error}",
                    choose("Retrying download", "正在重试下载")
                );
                thread::sleep(Duration::from_millis(500 * attempt as u64));
            }
            Err(error) => {
                return Err(format!("{}: {error}", choose("Download failed", "下载失败")).into());
            }
        }
    }
    unreachable!("the last attempt returns")
}

fn retryable(error: &(dyn std::error::Error + 'static)) -> bool {
    if let Some(StatusError(status)) = error.downcast_ref::<StatusError>() {
        return matches!(status, 408 | 429 | 500..=599);
    }
    error.downcast_ref::<io::Error>().is_some_and(|error| {
        matches!(
            error.kind(),
            io::ErrorKind::UnexpectedEof | io::ErrorKind::ConnectionReset | io::ErrorKind::TimedOut
        ) || matches!(
            error.raw_os_error(),
            Some(12002 | 12007 | 12029 | 12030 | 12031)
        )
    })
}

fn partial_size(part: &Path) -> io::Result<u64> {
    match fs::metadata(part) {
        Ok(metadata) => Ok(metadata.len()),
        Err(error) if error.kind() == io::ErrorKind::NotFound => Ok(0),
        Err(error) => Err(error),
    }
}

fn transfer(client: &Client, part: &Path, asset: &Asset, offset: u64) -> Result<()> {
    let mut headers = String::from("Accept-Encoding: identity\r\n");
    let etag_path = part.with_extension("etag");
    let etag = fs::read_to_string(&etag_path)
        .ok()
        .filter(|etag| strong_etag(etag));
    if offset > 0 {
        headers.push_str(&format!("Range: bytes={offset}-\r\n"));
        if let Some(etag) = &etag {
            headers.push_str(&format!("If-Range: {etag}\r\n"));
        }
    }
    let mut response = client.get(&asset.url, &headers)?;
    let status = response.status()?;
    if status == 416 && offset > 0 {
        discard(part)?;
        return Err(restart_error());
    }
    if !matches!(status, 200 | 206) {
        return Err(StatusError(status).into());
    }
    let new_etag = response.header("ETag")?.filter(|etag| strong_etag(etag));
    if response
        .header("Content-Encoding")?
        .is_some_and(|encoding| !encoding.eq_ignore_ascii_case("identity"))
    {
        return Err(choose(
            "Unexpected archive content encoding",
            "压缩包传输编码不符合预期",
        )
        .into());
    }
    let start = match status {
        200 => 0,
        206 if offset > 0
            && valid_range(&response, offset, asset.size)?
            && !matches!((&etag, &new_etag), (Some(old), Some(new)) if old != new) =>
        {
            offset
        }
        206 if offset > 0 => {
            discard(part)?;
            return Err(restart_error());
        }
        _ => {
            return Err(format!(
                "{} {status}",
                choose("Unexpected download response", "下载响应状态异常")
            )
            .into());
        }
    };
    if response
        .header("Content-Length")?
        .is_some_and(|length| length.parse::<u64>().ok() != Some(asset.size - start))
    {
        if start > 0 {
            discard(part)?;
            return Err(restart_error());
        }
        return Err(choose(
            "Archive size differs from Temurin metadata",
            "压缩包大小与 Temurin 元数据不符",
        )
        .into());
    }
    let mut file = OpenOptions::new()
        .write(true)
        .create(true)
        .append(start > 0)
        .truncate(start == 0)
        .open(part)?;
    if start == 0 {
        remove_file(&etag_path)?;
        if let Some(etag) = &new_etag {
            fs::write(&etag_path, etag)?;
        }
    }
    if offset > 0 {
        if start == 0 {
            eprintln!(
                "{}",
                choose(
                    "Server returned a full download. Restarting from byte 0.",
                    "服务器返回了完整文件，从第 0 字节重新下载。"
                )
            );
        } else {
            eprintln!(
                "{} {start}",
                choose("Resuming at byte", "继续下载，起始字节")
            );
        }
    } else {
        eprintln!("{}", choose("Downloading…", "正在下载…"));
    }
    let result = copy_response(&mut response, &mut file, start, asset.size);
    file.flush()?;
    result
}

fn strong_etag(value: &str) -> bool {
    value.len() >= 2
        && value.starts_with('"')
        && value.ends_with('"')
        && value[1..value.len() - 1]
            .bytes()
            .all(|byte| byte == 0x21 || (0x23..=0x7e).contains(&byte))
}

fn valid_range(response: &Response, offset: u64, size: u64) -> io::Result<bool> {
    let expected = format!("bytes {offset}-{}/{size}", size - 1);
    Ok(response.header("Content-Range")?.as_deref() == Some(expected.as_str()))
}

fn restart_error() -> Box<dyn std::error::Error> {
    io::Error::new(
        io::ErrorKind::UnexpectedEof,
        choose(
            "The saved download could not be resumed; a full download is required",
            "已保存的文件无法续传，需要重新下载完整文件",
        ),
    )
    .into()
}

fn copy_response(response: &mut Response, file: &mut File, start: u64, total: u64) -> Result<()> {
    let progress = io::stderr().is_terminal();
    let began = Instant::now();
    let mut last_update = began;
    let mut done = start;
    let mut buffer = [0; 64 * 1024];
    let result = (|| -> Result<()> {
        loop {
            if began.elapsed() >= Duration::from_secs(300) {
                return Err(io::Error::from(io::ErrorKind::TimedOut).into());
            }
            let count = response
                .read(&mut buffer)
                .map_err(|error| io::Error::new(io::ErrorKind::ConnectionReset, error))?;
            if count == 0 {
                break;
            }
            if count as u64 > total - done {
                return Err(choose(
                    "The server sent more bytes than expected",
                    "服务器返回的数据超过预期大小",
                )
                .into());
            }
            file.write_all(&buffer[..count])?;
            done += count as u64;
            if progress && (last_update.elapsed() >= Duration::from_millis(250) || done == total) {
                const MIB: f64 = 1024.0 * 1024.0;
                let speed = (done - start) as f64 / MIB / began.elapsed().as_secs_f64().max(0.001);
                eprint!(
                    "\r{:.1}/{:.1} MiB  {:.1} MiB/s    ",
                    done as f64 / MIB,
                    total as f64 / MIB,
                    speed
                );
                last_update = Instant::now();
            }
        }
        if done != total {
            return Err(io::Error::from(io::ErrorKind::UnexpectedEof).into());
        }
        Ok(())
    })();
    if progress && last_update != began {
        eprintln!();
    }
    result
}

fn remove_file(path: &Path) -> io::Result<()> {
    match fs::remove_file(path) {
        Err(error) if error.kind() == io::ErrorKind::NotFound => Ok(()),
        result => result,
    }
}

pub(super) fn discard(part: &Path) -> io::Result<()> {
    remove_file(part)?;
    remove_file(&part.with_extension("etag"))
}
