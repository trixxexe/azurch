use crate::index::FileIndex;
use anyhow::{bail, Context, Result};
use std::fs::File;
use std::io::{BufReader, BufWriter, Read, Write};
use std::path::{Path, PathBuf};

use std::sync::atomic::{AtomicU64, Ordering};

const SNAPSHOT_MAGIC: &[u8; 8] = b"AZURCH01";
static TEMP_COUNTER: AtomicU64 = AtomicU64::new(0);

pub fn default_snapshot_path() -> PathBuf {
    let base = dirs::cache_dir()
        .or_else(dirs::data_local_dir)
        .unwrap_or_else(|| PathBuf::from("."));
    base.join("Azurch").join("azurch.idx")
}

pub fn save_snapshot(index: &FileIndex, path: &Path) -> Result<()> {
    if let Some(parent) = path.parent() {
        std::fs::create_dir_all(parent)?;
    }
    let seq = TEMP_COUNTER.fetch_add(1, Ordering::Relaxed);
    let pid = std::process::id();
    let file_name = path
        .file_name()
        .map(|n| n.to_string_lossy())
        .unwrap_or_else(|| "azurch.idx".into());
    let tmp = path.with_file_name(format!("{file_name}.{pid}.{seq}.tmp"));

    let write_res = (|| -> Result<()> {
        let file = File::create(&tmp).with_context(|| format!("create {}", tmp.display()))?;
        let mut writer = BufWriter::with_capacity(256 * 1024, file);
        writer.write_all(SNAPSHOT_MAGIC)?;
        bincode::serialize_into(&mut writer, index)?;
        writer.flush()?;
        let file = writer.into_inner().map_err(|e| e.into_error())?;
        file.sync_all()?;
        Ok(())
    })();

    if let Err(err) = write_res {
        let _ = std::fs::remove_file(&tmp);
        return Err(err);
    }

    if let Err(err) = std::fs::rename(&tmp, path) {
        let _ = std::fs::remove_file(&tmp);
        return Err(err.into());
    }
    Ok(())
}

pub fn load_snapshot(path: &Path) -> Result<FileIndex> {
    let file = File::open(path).with_context(|| format!("open {}", path.display()))?;
    let mut reader = BufReader::with_capacity(256 * 1024, file);
    let mut magic = [0u8; 8];
    reader.read_exact(&mut magic)?;
    if &magic != SNAPSHOT_MAGIC {
        bail!("Invalid Azurch snapshot magic header");
    }
    let index: FileIndex = bincode::deserialize_from(&mut reader)?;
    Ok(index)
}
