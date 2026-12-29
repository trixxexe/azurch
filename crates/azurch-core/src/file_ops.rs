//! Fast, safe cross-platform file manager operations executed off the UI thread.

use crate::query::{SortColumn, SortDirection};
use anyhow::{bail, Context, Result};
use std::fs;
use std::path::{Path, PathBuf};
use std::time::UNIX_EPOCH;

/// Metadata for a single entry in a directory listing.
#[derive(Debug, Clone)]
pub struct DirEntryInfo {
    pub name: String,
    pub full_path: String,
    pub parent_path: String,
    pub extension: String,
    pub size: u64,
    pub modified_secs: i64,
    pub is_dir: bool,
    pub is_hidden: bool,
}

/// Lists a directory's immediate children sorted folders-first.
pub fn list_directory(
    dir: &Path,
    sort_col: SortColumn,
    sort_dir: SortDirection,
    show_hidden: bool,
) -> Result<Vec<DirEntryInfo>> {
    let read_dir = fs::read_dir(dir).with_context(|| format!("read_dir {}", dir.display()))?;
    let parent_str = dir.to_string_lossy().into_owned();
    let mut entries = Vec::with_capacity(64);

    for item in read_dir.flatten() {
        let name = item.file_name().to_string_lossy().into_owned();
        if name.is_empty() {
            continue;
        }
        let path = item.path();
        let meta = match fs::metadata(&path) {
            Ok(m) => m,
            Err(_) => continue,
        };
        let is_dir = meta.is_dir();
        let is_hidden = is_hidden_entry(&name, &meta);
        if !show_hidden && is_hidden {
            continue;
        }
        let size = if is_dir { 0 } else { meta.len() };
        let modified_secs = meta
            .modified()
            .ok()
            .and_then(|st| st.duration_since(UNIX_EPOCH).ok())
            .map(|d| d.as_secs() as i64)
            .unwrap_or(0);
        let extension = if is_dir {
            String::new()
        } else {
            path.extension()
                .map(|e| e.to_string_lossy().into_owned())
                .unwrap_or_default()
        };

        entries.push(DirEntryInfo {
            name,
            full_path: path.to_string_lossy().into_owned(),
            parent_path: parent_str.clone(),
            extension,
            size,
            modified_secs,
            is_dir,
            is_hidden,
        });
    }

    entries.sort_unstable_by(|a, b| {
        // Folders always come first for fast visual scanning.
        let kind_ord = b.is_dir.cmp(&a.is_dir);
        if kind_ord != std::cmp::Ordering::Equal {
            return kind_ord;
        }
        let ord = match sort_col {
            SortColumn::Relevance | SortColumn::Name => {
                crate::query::cmp_ascii_ci(&a.name, &b.name)
            }
            SortColumn::Size => a.size.cmp(&b.size),
            SortColumn::Modified => a.modified_secs.cmp(&b.modified_secs),
            SortColumn::Extension => crate::query::cmp_ascii_ci(&a.extension, &b.extension),
        };
        if sort_dir == SortDirection::Desc && sort_col != SortColumn::Relevance {
            ord.reverse()
        } else {
            ord
        }
    });

    Ok(entries)
}

#[cfg(windows)]
fn is_hidden_entry(name: &str, meta: &fs::Metadata) -> bool {
    use std::os::windows::fs::MetadataExt;
    const FILE_ATTRIBUTE_HIDDEN: u32 = 0x2;
    (meta.file_attributes() & FILE_ATTRIBUTE_HIDDEN) != 0 || name.starts_with('.')
}

#[cfg(not(windows))]
fn is_hidden_entry(name: &str, _meta: &fs::Metadata) -> bool {
    name.starts_with('.')
}

/// Validates a single filename segment so operations cannot escape the target directory.
fn validate_entry_name(name: &str) -> Result<&str> {
    let trimmed = name.trim();
    if trimmed.is_empty() {
        bail!("Name cannot be empty");
    }
    if trimmed == "." || trimmed == ".." {
        bail!("Invalid name: {trimmed}");
    }
    if trimmed.contains(['/', '\\', '\0']) {
        bail!("Name cannot contain path separators");
    }
    Ok(trimmed)
}

/// Creates a new directory inside `parent`.
pub fn create_directory(parent: &Path, name: &str) -> Result<PathBuf> {
    let clean = validate_entry_name(name)?;
    let target = parent.join(clean);
    if target.exists() {
        bail!("Already exists: {}", target.display());
    }
    fs::create_dir(&target).with_context(|| format!("create_dir {}", target.display()))?;
    Ok(target)
}

/// Creates an empty file inside `parent`.
pub fn create_file(parent: &Path, name: &str) -> Result<PathBuf> {
    let clean = validate_entry_name(name)?;
    let target = parent.join(clean);
    if target.exists() {
        bail!("Already exists: {}", target.display());
    }
    fs::File::create(&target).with_context(|| format!("create_file {}", target.display()))?;
    Ok(target)
}

/// Renames a file or directory within its current parent folder.
pub fn rename_entry(path: &Path, new_name: &str) -> Result<PathBuf> {
    let clean = validate_entry_name(new_name)?;
    let parent = path
        .parent()
        .context("Cannot rename a root path with no parent")?;
    let target = parent.join(clean);
    if target == path {
        return Ok(target);
    }
    if target.exists() {
        bail!("Target already exists: {}", target.display());
    }
    fs::rename(path, &target)
        .with_context(|| format!("rename {} -> {}", path.display(), target.display()))?;
    Ok(target)
}

/// Returns a non-colliding destination path inside `dst_dir` (e.g. `report (copy).pdf`).
fn unique_destination(dst_dir: &Path, orig_name: &str) -> PathBuf {
    let candidate = dst_dir.join(orig_name);
    if !candidate.exists() {
        return candidate;
    }
    let p = Path::new(orig_name);
    let stem = p
        .file_stem()
        .map(|s| s.to_string_lossy().into_owned())
        .unwrap_or_else(|| orig_name.to_string());
    let ext = p.extension().map(|e| e.to_string_lossy().into_owned());

    for n in 1..=999 {
        let label = if n == 1 {
            "copy".to_string()
        } else {
            format!("copy {n}")
        };
        let next_name = match &ext {
            Some(e) if !e.is_empty() => format!("{stem} ({label}).{e}"),
            _ => format!("{stem} ({label})"),
        };
        let next_path = dst_dir.join(next_name);
        if !next_path.exists() {
            return next_path;
        }
    }
    dst_dir.join(format!("{orig_name}.copy"))
}

/// Copies a file or directory recursively into `dst_dir`.
pub fn copy_entry(src: &Path, dst_dir: &Path) -> Result<PathBuf> {
    if !src.exists() {
        bail!("Source does not exist: {}", src.display());
    }
    if !dst_dir.is_dir() {
        bail!("Destination is not a directory: {}", dst_dir.display());
    }
    let name = src
        .file_name()
        .map(|n| n.to_string_lossy().into_owned())
        .context("Invalid source filename")?;
    let target = unique_destination(dst_dir, &name);

    if src.is_dir() {
        // Prevent infinite recursion when copying a folder into itself.
        if let (Ok(cs), Ok(cd)) = (fs::canonicalize(src), fs::canonicalize(dst_dir))
            && cd.starts_with(&cs)
        {
            bail!("Cannot copy a folder into itself");
        }
        copy_dir_recursive(src, &target)?;
    } else {
        fs::copy(src, &target)
            .with_context(|| format!("copy {} -> {}", src.display(), target.display()))?;
    }
    Ok(target)
}

fn copy_dir_recursive(src: &Path, dst: &Path) -> Result<()> {
    fs::create_dir_all(dst)?;
    for entry in fs::read_dir(src)? {
        let entry = entry?;
        let src_path = entry.path();
        let dst_path = dst.join(entry.file_name());
        if src_path.is_dir() {
            copy_dir_recursive(&src_path, &dst_path)?;
        } else {
            fs::copy(&src_path, &dst_path)?;
        }
    }
    Ok(())
}

/// Moves a file or directory into `dst_dir`. Uses fast atomic rename first and
/// falls back to copy+remove across different volumes (e.g. `C:\` -> `D:\`).
pub fn move_entry(src: &Path, dst_dir: &Path) -> Result<PathBuf> {
    if !src.exists() {
        bail!("Source does not exist: {}", src.display());
    }
    if !dst_dir.is_dir() {
        bail!("Destination is not a directory: {}", dst_dir.display());
    }
    if src.parent() == Some(dst_dir) {
        return Ok(src.to_path_buf());
    }
    let name = src
        .file_name()
        .map(|n| n.to_string_lossy().into_owned())
        .context("Invalid source filename")?;
    let target = unique_destination(dst_dir, &name);

    if src.is_dir()
        && let (Ok(cs), Ok(cd)) = (fs::canonicalize(src), fs::canonicalize(dst_dir))
        && cd.starts_with(&cs)
    {
        bail!("Cannot move a folder into itself");
    }

    if fs::rename(src, &target).is_ok() {
        return Ok(target);
    }

    // Cross-volume fallback
    if src.is_dir() {
        copy_dir_recursive(src, &target)?;
        fs::remove_dir_all(src)?;
    } else {
        fs::copy(src, &target)?;
        fs::remove_file(src)?;
    }
    Ok(target)
}

/// Permanently deletes a file or directory.
pub fn delete_permanently(path: &Path) -> Result<()> {
    if path.is_dir() {
        fs::remove_dir_all(path).with_context(|| format!("remove_dir_all {}", path.display()))?;
    } else {
        fs::remove_file(path).with_context(|| format!("remove_file {}", path.display()))?;
    }
    Ok(())
}

/// Computes total size of a directory tree (capped at 50,000 entries for safety).
pub fn dir_size(path: &Path) -> u64 {
    let mut total = 0u64;
    let mut count = 0usize;
    for entry in jwalk::WalkDir::new(path).skip_hidden(false).follow_links(false) {
        if count >= 50_000 {
            break;
        }
        if let Ok(e) = entry
            && !e.file_type().is_dir()
            && let Ok(meta) = e.metadata()
        {
            total = total.saturating_add(meta.len());
            count += 1;
        }
    }
    total
}

/// Compresses a file or directory into a `.zip` archive using the system `tar` binary
/// (built into Windows 10/11 and POSIX systems — zero extra dependencies).
pub fn zip_entry(src: &Path) -> Result<PathBuf> {
    let parent = src
        .parent()
        .context("Cannot zip a root path with no parent")?;
    let name = src
        .file_name()
        .map(|n| n.to_string_lossy().into_owned())
        .context("Invalid source name")?;
    let stem = src
        .file_stem()
        .map(|s| s.to_string_lossy().into_owned())
        .unwrap_or_else(|| name.clone());
    let out_zip = unique_destination(parent, &format!("{stem}.zip"));

    let status = std::process::Command::new("tar")
        .args(["-a", "-c", "-f"])
        .arg(&out_zip)
        .arg("-C")
        .arg(parent)
        .arg(&name)
        .status()
        .context("Failed to run tar to create zip")?;
    if !status.success() {
        bail!("Archive creation failed (exit {status})");
    }
    Ok(out_zip)
}

/// Extracts a `.zip` (or other `tar`-supported archive) into a sibling folder.
pub fn extract_zip(archive: &Path) -> Result<PathBuf> {
    let parent = archive
        .parent()
        .context("Cannot extract an archive with no parent")?;
    let stem = archive
        .file_stem()
        .map(|s| s.to_string_lossy().into_owned())
        .unwrap_or_else(|| "extracted".to_string());
    let out_dir = unique_destination(parent, &stem);
    fs::create_dir_all(&out_dir)?;

    let status = std::process::Command::new("tar")
        .args(["-x", "-f"])
        .arg(archive)
        .arg("-C")
        .arg(&out_dir)
        .status()
        .context("Failed to run tar to extract archive")?;
    if !status.success() {
        bail!("Extraction failed (exit {status})");
    }
    Ok(out_dir)
}

/// Fast, zero-dependency image header parser returning `(width, height)` for PNG, GIF, BMP, and JPEG.
pub fn read_image_dimensions(path: &Path) -> Option<(u32, u32)> {
    use std::io::Read;
    let mut f = fs::File::open(path).ok()?;
    let mut buf = [0u8; 64];
    let n = f.read(&mut buf).ok()?;
    let b = &buf[..n];

    // PNG: 89 50 4E 47 0D 0A 1A 0A ... IHDR at offset 16
    if b.len() >= 24 && b[0..8] == [0x89, 0x50, 0x4E, 0x47, 0x0D, 0x0A, 0x1A, 0x0A] {
        let w = u32::from_be_bytes([b[16], b[17], b[18], b[19]]);
        let h = u32::from_be_bytes([b[20], b[21], b[22], b[23]]);
        return Some((w, h));
    }
    // GIF: GIF87a / GIF89a
    if b.len() >= 10 && (b[0..6] == *b"GIF87a" || b[0..6] == *b"GIF89a") {
        let w = u16::from_le_bytes([b[6], b[7]]) as u32;
        let h = u16::from_le_bytes([b[8], b[9]]) as u32;
        return Some((w, h));
    }
    // BMP: 'B' 'M'
    if b.len() >= 26 && b[0] == b'B' && b[1] == b'M' {
        let w = i32::from_le_bytes([b[18], b[19], b[20], b[21]]).unsigned_abs();
        let h = i32::from_le_bytes([b[22], b[23], b[24], b[25]]).unsigned_abs();
        return Some((w, h));
    }
    // JPEG: scan SOF0..SOF3 markers
    if b.len() >= 4 && b[0] == 0xFF && b[1] == 0xD8 {
        let mut full = Vec::with_capacity(64 * 1024);
        f = fs::File::open(path).ok()?;
        let _ = f.take(128 * 1024).read_to_end(&mut full);
        let mut i = 2usize;
        while i + 9 < full.len() {
            if full[i] != 0xFF {
                i += 1;
                continue;
            }
            let marker = full[i + 1];
            if marker == 0xC0 || marker == 0xC1 || marker == 0xC2 || marker == 0xC3 {
                let h = u16::from_be_bytes([full[i + 5], full[i + 6]]) as u32;
                let w = u16::from_be_bytes([full[i + 7], full[i + 8]]) as u32;
                return Some((w, h));
            }
            if marker == 0xD8 || marker == 0xD9 || marker == 0x01 || (0xD0..=0xD7).contains(&marker)
            {
                i += 2;
                continue;
            }
            let seg_len = u16::from_be_bytes([full[i + 2], full[i + 3]]) as usize;
            if seg_len < 2 {
                break;
            }
            i += 2 + seg_len;
        }
    }
    None
}

/// Discovers all mounted drive roots / fixed volumes available on this machine.
pub fn list_available_roots() -> Vec<String> {
    #[cfg(windows)]
    {
        let mut out = Vec::new();
        for b in b'A'..=b'Z' {
            let root = format!("{}:\\", b as char);
            if Path::new(&root).exists() {
                out.push(root);
            }
        }
        if out.is_empty() {
            out.push("C:\\".to_string());
        }
        out
    }
    #[cfg(not(windows))]
    {
        vec!["/".to_string()]
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn file_ops_crud_copy_move_and_list() {
        let base = std::env::temp_dir().join("azurch_file_ops_test");
        let _ = fs::remove_dir_all(&base);
        fs::create_dir_all(&base).unwrap();

        // Create dir & file
        let d1 = create_directory(&base, "alpha").unwrap();
        let f1 = create_file(&d1, "note.txt").unwrap();
        fs::write(&f1, b"hello").unwrap();

        // Rename
        let f2 = rename_entry(&f1, "renamed.txt").unwrap();
        assert!(f2.exists() && !f1.exists());

        // Copy (and collision copy)
        let c1 = copy_entry(&f2, &d1).unwrap();
        assert!(c1.file_name().unwrap().to_string_lossy().contains("(copy)"));
        assert_eq!(fs::read(&c1).unwrap(), b"hello");

        // Move into sibling dir
        let d2 = create_directory(&base, "beta").unwrap();
        let moved = move_entry(&c1, &d2).unwrap();
        assert!(moved.exists() && !c1.exists());

        // Directory listing (folders first)
        let listed = list_directory(&base, SortColumn::Name, SortDirection::Asc, true).unwrap();
        assert_eq!(listed.len(), 2);
        assert!(listed[0].is_dir && listed[0].name == "alpha");
        assert!(listed[1].is_dir && listed[1].name == "beta");

        // dir_size
        assert!(dir_size(&base) >= 10);

        // Validation rejects path traversal
        assert!(create_file(&base, "../escape.txt").is_err());
        assert!(rename_entry(&f2, "a/b.txt").is_err());

        // Cleanup
        delete_permanently(&base).unwrap();
        assert!(!base.exists());
    }
}
