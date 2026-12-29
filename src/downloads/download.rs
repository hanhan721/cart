use super::gui_task::{Event, Stage};
use super::http::{Client, Response, StatusError};
use super::{Asset, ChecksumKind, Reporter};
use crate::{Result, choose};
use sha2::{Digest, Sha256, Sha512};
use std::fs::{self, File, OpenOptions};
use std::io::{self, IsTerminal, Read, Seek, Write};
use std::os::windows::fs::OpenOptionsExt;
use std::path::{Path, PathBuf};
use std::thread;
use std::time::{Duration, Instant};

const ATTEMPTS: usize = 3;
const MAX_SIZE: u64 = 4 * 1024 * 1024 * 1024;

pub(super) struct Downloaded {
    pub path: PathBuf,
    pub file: File,
}

pub(super) fn open_and_hash(
    path: &Path,
    kind: ChecksumKind,
    reporter: Reporter,
) -> Result<(u64, String, File)> {
    hash_file(
        OpenOptions::new().read(true).share_mode(1).open(path)?,
        kind,
        reporter,
    ) // FILE_SHARE_READ
}

pub(super) fn hash_file(
    mut file: File,
    kind: ChecksumKind,
    reporter: Reporter,
) -> Result<(u64, String, File)> {
    let (size, digest) = match kind {
        ChecksumKind::Sha256 => hash(&mut file, Sha256::new(), reporter)?,
        ChecksumKind::Sha512 => hash(&mut file, Sha512::new(), reporter)?,
    };
    file.rewind()?;
    Ok((size, digest, file))
}

fn hash<D: Digest + Write>(
    file: &mut File,
    mut digest: D,
    reporter: Reporter,
) -> Result<(u64, String)>
where
    sha2::digest::Output<D>: std::fmt::LowerHex,
{
    let size = reporter.copy(file, &mut digest)?;
    Ok((size, format!("{:x}", digest.finalize())))
}

#[derive(Debug)]
struct StaleArchive(String);

impl std::fmt::Display for StaleArchive {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        formatter.write_str(&self.0)
    }
}

impl std::error::Error for StaleArchive {}

pub(super) fn stale_asset(error: &(dyn std::error::Error + 'static)) -> bool {
    matches!(
        error.downcast_ref::<StatusError>(),
        Some(StatusError(404 | 410))
    ) || error.is::<StaleArchive>()
}

#[cfg(test)]
pub(super) fn fetch(
    client: &Client,
    cache: &Path,
    tool: &str,
    asset: &Asset,
) -> Result<Downloaded> {
    fetch_with(client, cache, tool, asset, Reporter::cli(false))
}

pub(super) fn fetch_with(
    client: &Client,
    cache: &Path,
    tool: &str,
    asset: &Asset,
    reporter: Reporter,
) -> Result<Downloaded> {
    reporter.checkpoint()?;
    let checksum @ (kind, digest) = asset.checksum().expect("resolved checksum");
    let key = format!("{tool}-{}-{digest}", asset.version);
    let verified_dir = cache.join("verified");
    let extension = asset.format(tool).extension();
    let archive = verified_dir.join(format!("{key}.{extension}"));
    if archive.try_exists()? {
        if partial_size(&archive)? <= MAX_SIZE {
            reporter.phase(Stage::Verify)?;
            let (size, actual, file) = open_and_hash(&archive, kind, reporter)?;
            if matches_archive(asset.size, size, digest, &actual) {
                reporter.stderr(format!(
                    "{} {}",
                    choose("Using verified local package", "正在使用本地已校验的安装包"),
                    archive.display()
                ));
                return Ok(Downloaded {
                    path: archive,
                    file,
                });
            }
        }
        remove_file(&archive)?;
    }

    let partial_dir = cache.join("partial");
    fs::create_dir_all(&partial_dir)?;
    fs::create_dir_all(&verified_dir)?;
    let filename = format!("{key}.part");
    let part = partial_dir.join(&filename);
    let legacy = cache.join(filename);
    if !part.try_exists()? && legacy.try_exists()? {
        fs::rename(&legacy, &part)?;
        let etag = legacy.with_extension("etag");
        if etag.try_exists()? {
            fs::rename(etag, part.with_extension("etag"))?;
        }
        // Older Cart versions also kept completed downloads as .part.
        if asset.size.is_none()
            && partial_size(&part)? <= MAX_SIZE
            && let Some(file) = verify_partial(&part, asset.size, checksum, reporter)?
        {
            return promote(&part, archive, file);
        }
    }
    for attempt in 1..=ATTEMPTS {
        reporter.checkpoint()?;
        let mut offset = partial_size(&part)?;
        if offset > asset.size.unwrap_or(MAX_SIZE) {
            discard(&part)?;
            offset = 0;
        }
        let result = if Some(offset) == asset.size && offset != 0 {
            Ok(())
        } else {
            reporter.phase(Stage::Download)?;
            reporter.stage(format!(
                "{} {tool}@{}",
                choose("Downloading", "正在下载"),
                asset.version
            ));
            transfer(client, &part, asset, offset, reporter)
        };
        match reporter.after_wait(result) {
            Ok(()) => {
                reporter.phase(Stage::Verify)?;
                let kind = kind.name();
                reporter.stage(crate::format_message!(
                    "Verifying {kind}…",
                    "正在校验 {kind}…"
                ));
                if let Some(file) = verify_partial(&part, asset.size, checksum, reporter)? {
                    return promote(&part, archive, file);
                }
                discard(&part)?;
                return Err(StaleArchive(crate::format_message!(
                    "{kind} mismatch. The invalid download was discarded.",
                    "{kind} 校验失败，已清理损坏的下载文件。"
                ))
                .into());
            }
            Err(error) if attempt < ATTEMPTS && retryable(error.as_ref()) => {
                reporter.warning(format!(
                    "{} ({attempt}/{ATTEMPTS}): {error}",
                    choose("Retrying download", "正在重试下载")
                ));
                thread::sleep(Duration::from_millis(500 * attempt as u64));
            }
            Err(error) => return Err(error),
        }
    }
    unreachable!("the last attempt returns")
}

fn matches_archive(expected_size: Option<u64>, size: u64, expected: &str, actual: &str) -> bool {
    expected_size.is_none_or(|expected| size == expected) && actual == expected
}

fn verify_partial(
    part: &Path,
    expected_size: Option<u64>,
    (kind, expected): (ChecksumKind, &str),
    reporter: Reporter,
) -> Result<Option<File>> {
    // Keep the hashed handle open through the rename, allowing rename but denying writes.
    let file = OpenOptions::new().read(true).share_mode(1 | 4).open(part)?;
    let (size, actual, file) = hash_file(file, kind, reporter)?;
    Ok(matches_archive(expected_size, size, expected, &actual).then_some(file))
}

fn promote(part: &Path, archive: PathBuf, file: File) -> Result<Downloaded> {
    fs::rename(part, &archive)?;
    remove_file(&part.with_extension("etag"))?;
    Ok(Downloaded {
        path: archive,
        file,
    })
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

fn transfer(
    client: &Client,
    part: &Path,
    asset: &Asset,
    offset: u64,
    reporter: Reporter,
) -> Result<()> {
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
    let mut response = reporter.after_wait(client.get(&asset.url, &headers))?;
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
    let length = response
        .header("Content-Length")?
        .map(|length| length.parse::<u64>())
        .transpose()?;
    let (start, total) = match status {
        200 => (0, asset.size.or(length)),
        206 if offset > 0 => {
            let total = response
                .header("Content-Range")?
                .and_then(|range| range_total(&range, offset));
            if total.is_none()
                || asset.size.is_some_and(|expected| total != Some(expected))
                || matches!((&etag, &new_etag), (Some(old), Some(new)) if old != new)
            {
                discard(part)?;
                return Err(restart_error());
            }
            (offset, total)
        }
        _ => {
            return Err(format!(
                "{} {status}",
                choose("Unexpected download response", "下载响应状态异常")
            )
            .into());
        }
    };
    if let (Some(length), Some(total)) = (length, total)
        && length != total - start
    {
        if start > 0 {
            discard(part)?;
            return Err(restart_error());
        }
        return Err(StaleArchive(
            choose(
                "Package size differs from official metadata",
                "安装包大小与官方元数据不符",
            )
            .into(),
        )
        .into());
    }
    if total.is_some_and(|total| total == 0 || total > MAX_SIZE) {
        return Err(choose(
            "Archive size outside supported range",
            "压缩包大小超出支持范围",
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
            reporter.stderr(choose(
                "Server returned a full download. Restarting from byte 0.",
                "服务器返回了完整文件，从第 0 字节重新下载。",
            ));
        } else {
            reporter.stderr(format!(
                "{} {start}",
                choose("Resuming at byte", "继续下载，起始字节")
            ));
        }
    } else {
        reporter.stderr(choose("Downloading…", "正在下载…"));
    }
    let result = copy_response(&mut response, &mut file, start, total, reporter);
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

fn range_total(header: &str, offset: u64) -> Option<u64> {
    let (range, total) = header.strip_prefix("bytes ")?.split_once('/')?;
    let (start, end) = range.split_once('-')?;
    let total = total.parse::<u64>().ok()?;
    (offset == start.parse::<u64>().ok()?
        && offset < total
        && end.parse::<u64>().ok()? == total - 1)
        .then_some(total)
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

fn copy_response(
    response: &mut Response,
    file: &mut File,
    start: u64,
    total: Option<u64>,
    reporter: Reporter,
) -> Result<()> {
    let progress = reporter.task.is_none() && io::stderr().is_terminal();
    let began = Instant::now();
    let mut last_update = began;
    let mut done = start;
    if let Some(task) = reporter.task {
        task.emit(Event::Progress { done, total })?;
    }
    let mut buffer = [0; 64 * 1024];
    let result = (|| -> Result<()> {
        loop {
            reporter.checkpoint()?;
            if began.elapsed() >= Duration::from_secs(300) {
                return Err(io::Error::from(io::ErrorKind::TimedOut).into());
            }
            let count = response
                .read(&mut buffer)
                .map_err(|error| io::Error::new(io::ErrorKind::ConnectionReset, error))?;
            if count == 0 {
                break;
            }
            if count as u64 > total.unwrap_or(MAX_SIZE) - done {
                return Err(choose(
                    "The server sent more bytes than expected",
                    "服务器返回的数据超过预期大小",
                )
                .into());
            }
            file.write_all(&buffer[..count])?;
            done += count as u64;
            if (progress || reporter.task.is_some())
                && (last_update.elapsed() >= Duration::from_millis(250) || Some(done) == total)
            {
                last_update = Instant::now();
                if let Some(task) = reporter.task {
                    task.emit(Event::Progress { done, total })?;
                    continue;
                }
                const MIB: f64 = 1024.0 * 1024.0;
                let speed = (done - start) as f64 / MIB / began.elapsed().as_secs_f64().max(0.001);
                if let Some(total) = total {
                    eprint!(
                        "\r{:.1}/{:.1} MiB  {speed:.1} MiB/s    ",
                        done as f64 / MIB,
                        total as f64 / MIB
                    );
                } else {
                    eprint!("\r{:.1} MiB  {speed:.1} MiB/s    ", done as f64 / MIB);
                }
            }
        }
        if total.is_some_and(|total| done != total) {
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

fn discard(part: &Path) -> io::Result<()> {
    remove_file(part)?;
    remove_file(&part.with_extension("etag"))
}
