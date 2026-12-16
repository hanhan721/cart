use super::{Asset, OFFICIAL_LIMIT};
use crate::{Result, choose};
use serde_json::{Value, json};
use sha2::{Digest, Sha256};
use std::fs::{self, File};
use std::io::{self, Cursor, Read, Write};
use std::path::Path;
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::{SystemTime, UNIX_EPOCH};

const MAGIC: &[u8] = b"CARTIDX\x01";
const HEADER: usize = 8 + 4 + 32;

pub(super) struct Catalog {
    pub assets: Vec<Asset>,
    pub(super) fetched: u64,
}

impl Catalog {
    pub fn new(assets: Vec<Asset>) -> Self {
        Self {
            assets,
            fetched: now(),
        }
    }

    pub fn age_minutes(&self) -> u64 {
        now().saturating_sub(self.fetched) / 60
    }
}

fn now() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap_or_default()
        .as_secs()
}

pub(super) fn load(dir: &Path, key: &str) -> Option<Catalog> {
    let path = dir.join(format!("{key}.bin"));
    match read(dir, key) {
        Ok(catalog) => catalog,
        Err(error) => {
            eprintln!(
                "{} {} ({error})",
                choose("Ignoring release cache", "已忽略发布缓存"),
                path.display()
            );
            None
        }
    }
}

pub(super) fn read(dir: &Path, key: &str) -> Result<Option<Catalog>> {
    match File::open(dir.join(format!("{key}.bin"))) {
        Ok(file) => decode(file).map(Some),
        Err(error) if error.kind() == io::ErrorKind::NotFound => Ok(None),
        Err(error) => Err(error.into()),
    }
}

pub(super) fn save(dir: &Path, key: &str, catalog: &Catalog) {
    if let Err(error) = write(dir, key, catalog) {
        eprintln!(
            "{} {key} ({error})",
            choose("Could not update release cache", "无法更新发布缓存")
        );
    }
}

fn invalid() -> Box<dyn std::error::Error> {
    choose("Invalid release cache", "发布缓存无效").into()
}

fn decode(file: File) -> Result<Catalog> {
    let mut bytes = Vec::new();
    file.take(OFFICIAL_LIMIT + HEADER as u64 + 1)
        .read_to_end(&mut bytes)?;
    let header = bytes.get(..HEADER).ok_or_else(invalid)?;
    let payload = &bytes[HEADER..];
    if &header[..8] != MAGIC
        || payload.len() as u64 > OFFICIAL_LIMIT
        || u32::from_le_bytes(header[8..12].try_into()?) as usize != payload.len()
        || header[12..] != Sha256::digest(payload)[..]
    {
        return Err(invalid());
    }
    let mut archive = zip::ZipArchive::new(Cursor::new(payload))?;
    let mut json = Vec::new();
    archive
        .by_name("releases.json")?
        .take(OFFICIAL_LIMIT + 1)
        .read_to_end(&mut json)?;
    if json.len() as u64 > OFFICIAL_LIMIT {
        return Err(invalid());
    }
    let value: Value = serde_json::from_slice(&json)?;
    let fetched = value["fetched"].as_u64().ok_or_else(invalid)?;
    let assets = value["assets"]
        .as_array()
        .ok_or_else(invalid)?
        .iter()
        .map(|entry| Asset::from_cache(entry).ok_or_else(invalid))
        .collect::<Result<_>>()?;
    Ok(Catalog { assets, fetched })
}

pub(super) fn write(dir: &Path, key: &str, catalog: &Catalog) -> Result<()> {
    let payload = serde_json::to_vec(&json!({
        "fetched": catalog.fetched,
        "assets": catalog.assets.iter().map(Asset::to_cache).collect::<Vec<_>>()
    }))?;
    if payload.len() as u64 > OFFICIAL_LIMIT {
        return Err(invalid());
    }
    let mut archive = zip::ZipWriter::new(Cursor::new(Vec::new()));
    archive.start_file(
        "releases.json",
        zip::write::SimpleFileOptions::default()
            .compression_method(zip::CompressionMethod::Deflated),
    )?;
    archive.write_all(&payload)?;
    let bytes = archive.finish()?.into_inner();
    if bytes.len() as u64 > OFFICIAL_LIMIT {
        return Err(invalid());
    }

    fs::create_dir_all(dir)?;
    static NEXT: AtomicU64 = AtomicU64::new(0);
    let nonce = SystemTime::now().duration_since(UNIX_EPOCH)?.as_nanos();
    let suffix = NEXT.fetch_add(1, Ordering::Relaxed);
    let temp = dir.join(format!(
        ".{key}-{}-{nonce}-{suffix}.tmp",
        std::process::id()
    ));
    let mut file = File::create_new(&temp)?;
    let result = (|| -> io::Result<()> {
        file.write_all(MAGIC)?;
        file.write_all(&(bytes.len() as u32).to_le_bytes())?;
        file.write_all(&Sha256::digest(&bytes))?;
        file.write_all(&bytes)?;
        file.sync_all()?;
        drop(file);
        fs::rename(&temp, dir.join(format!("{key}.bin")))
    })();
    if result.is_err() {
        let _ = fs::remove_file(&temp);
    }
    Ok(result?)
}
