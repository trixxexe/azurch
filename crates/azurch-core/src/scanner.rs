use crate::index::{hash_path_frn, EntryFlags, FileId, FileIndex};
use anyhow::Result;
use crossbeam_channel::Sender;
use jwalk::WalkDir;
use notify::{Event, EventKind, RecommendedWatcher, RecursiveMode, Watcher};
use parking_lot::RwLock;
use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::UNIX_EPOCH;
use tracing::{debug, info, warn};

#[derive(Debug, Clone)]
pub enum IndexEvent {
    ScanStarted { root: String },
    ScanProgress { root: String, count: usize },
    ScanFinished { root: String, count: usize, elapsed_ms: u64, is_ntfs: bool },
    LiveChange,
    Error(String),
}

/// Scans a directory tree in parallel using `jwalk` and populates `FileIndex`.
/// Used on Linux/macOS, non-NTFS volumes, or when running without Administrator privileges on Windows.
pub fn scan_directory_tree(
    index: &Arc<RwLock<FileIndex>>,
    root: &Path,
    label: &str,
    events: Option<&Sender<IndexEvent>>,
) -> Result<(u16, usize)> {
    let start = std::time::Instant::now();
    let root_str = root.to_string_lossy().into_owned();
    if let Some(tx) = events {
        let _ = tx.send(IndexEvent::ScanStarted {
            root: root_str.clone(),
        });
    }

    let volume_idx = {
        let mut idx = index.write();
        idx.add_volume(root_str.clone(), label.to_string(), false)
    };

    let mut path_to_id: HashMap<PathBuf, FileId> = HashMap::with_capacity(16_384);
    let mut inserted_links: Vec<(FileId, PathBuf)> = Vec::with_capacity(16_384);
    let mut batch: Vec<(PathBuf, PathBuf, String, u64, i64, u8)> = Vec::with_capacity(16_384);
    let mut total = 0usize;

    let flush_batch = |batch: &mut Vec<(PathBuf, PathBuf, String, u64, i64, u8)>,
                       path_to_id: &mut HashMap<PathBuf, FileId>,
                       inserted_links: &mut Vec<(FileId, PathBuf)>| {
        if batch.is_empty() {
            return;
        }
        let mut idx = index.write();
        for (full_path, parent_path, name, size, mtime, flags) in batch.drain(..) {
            let parent_id = path_to_id.get(&parent_path).copied().unwrap_or(FileId::NONE);
            let frn = hash_path_frn(&full_path.to_string_lossy());
            let id = idx.upsert(volume_idx, frn, parent_id, &name, size, mtime, flags);
            if (flags & EntryFlags::DIR) != 0 {
                path_to_id.insert(full_path, id);
            }
            if parent_id.is_none() && parent_path != root {
                inserted_links.push((id, parent_path));
            }
        }
    };

    for entry_res in WalkDir::new(root)
        .skip_hidden(false)
        .follow_links(false)
        .process_read_dir(|_depth, _path, _state, children| {
            children.retain(|child_res| {
                let Ok(child) = child_res else { return false };
                if !child.file_type().is_dir() {
                    return true;
                }
                let name = child.file_name().to_string_lossy();
                !matches!(
                    name.to_ascii_lowercase().as_str(),
                    "$recycle.bin"
                        | "system volume information"
                        | "winsxs"
                        | "recovery"
                        | "perflogs"
                )
            });
        })
    {
        let Ok(entry) = entry_res else {
            continue;
        };
        let path = entry.path();
        if path == root {
            continue;
        }
        let name = entry.file_name().to_string_lossy().into_owned();
        if name.is_empty() {
            continue;
        }
        let parent_path = path.parent().map(|p| p.to_path_buf()).unwrap_or_default();
        let is_dir = entry.file_type().is_dir();

        let (size, mtime) = match entry.metadata() {
            Ok(meta) => {
                let s = if is_dir { 0 } else { meta.len() };
                let t = meta
                    .modified()
                    .ok()
                    .and_then(|st| st.duration_since(UNIX_EPOCH).ok())
                    .map(|d| d.as_secs() as i64)
                    .unwrap_or(0);
                (s, t)
            }
            Err(_) => (0, 0),
        };

        let mut flags = 0u8;
        if is_dir {
            flags |= EntryFlags::DIR;
        }
        if name.starts_with('.') {
            flags |= EntryFlags::HIDDEN;
        }

        batch.push((path, parent_path, name, size, mtime, flags));
        total += 1;

        if batch.len() >= 16_384 {
            flush_batch(&mut batch, &mut path_to_id, &mut inserted_links);
            if let Some(tx) = events {
                let _ = tx.send(IndexEvent::ScanProgress {
                    root: root_str.clone(),
                    count: total,
                });
            }
        }
    }

    flush_batch(&mut batch, &mut path_to_id, &mut inserted_links);

    // Second pass: repair any entries whose parent directory arrived later from parallel jwalk.
    if !inserted_links.is_empty() {
        let mut idx = index.write();
        for (id, parent_path) in inserted_links {
            if let Some(&parent_id) = path_to_id.get(&parent_path)
                && parent_id != id
                && let Some(entry) = idx.entries.get_mut(id.0 as usize)
            {
                entry.parent = parent_id;
            }
        }
    }

    let elapsed_ms = start.elapsed().as_millis() as u64;
    info!("Scanned {} ({} items) in {}ms", root_str, total, elapsed_ms);
    if let Some(tx) = events {
        let _ = tx.send(IndexEvent::ScanFinished {
            root: root_str,
            count: total,
            elapsed_ms,
            is_ntfs: false,
        });
    }

    Ok((volume_idx, total))
}

/// Indexes a newly created or renamed directory subtree into an existing volume.
fn index_subtree(
    index: &Arc<RwLock<FileIndex>>,
    volume_idx: u16,
    root: &Path,
    dir: &Path,
) -> usize {
    let mut rows: Vec<(PathBuf, PathBuf, String, u64, i64, u8)> = Vec::new();
    for entry_res in WalkDir::new(dir).skip_hidden(false).follow_links(false) {
        let Ok(entry) = entry_res else {
            continue;
        };
        let path = entry.path();
        if path == root {
            continue;
        }
        let name = entry.file_name().to_string_lossy().into_owned();
        if name.is_empty() {
            continue;
        }
        let parent_path = path.parent().map(|p| p.to_path_buf()).unwrap_or_default();
        let is_dir = entry.file_type().is_dir();
        let (size, mtime) = match entry.metadata() {
            Ok(meta) => {
                let s = if is_dir { 0 } else { meta.len() };
                let t = meta
                    .modified()
                    .ok()
                    .and_then(|st| st.duration_since(UNIX_EPOCH).ok())
                    .map(|d| d.as_secs() as i64)
                    .unwrap_or(0);
                (s, t)
            }
            Err(_) => (0, 0),
        };
        let mut flags = 0u8;
        if is_dir {
            flags |= EntryFlags::DIR;
        }
        if name.starts_with('.') {
            flags |= EntryFlags::HIDDEN;
        }
        rows.push((path, parent_path, name, size, mtime, flags));
    }

    if rows.is_empty() {
        return 0;
    }

    let count = rows.len();
    let mut idx = index.write();
    let mut inserted: Vec<(FileId, PathBuf)> = Vec::with_capacity(count);
    for (full_path, parent_path, name, size, mtime, flags) in rows {
        let frn = hash_path_frn(&full_path.to_string_lossy());
        let parent_id = if parent_path == root {
            FileId::NONE
        } else {
            let p_frn = hash_path_frn(&parent_path.to_string_lossy());
            idx.frn_map.get(&(volume_idx, p_frn)).copied().unwrap_or(FileId::NONE)
        };
        let id = idx.upsert(volume_idx, frn, parent_id, &name, size, mtime, flags);
        if parent_id.is_none() && parent_path != root {
            inserted.push((id, parent_path));
        }
    }
    for (id, parent_path) in inserted {
        let p_frn = hash_path_frn(&parent_path.to_string_lossy());
        if let Some(&parent_id) = idx.frn_map.get(&(volume_idx, p_frn))
            && parent_id != id
            && let Some(entry) = idx.entries.get_mut(id.0 as usize)
        {
            entry.parent = parent_id;
        }
    }
    count
}

enum FsAction {
    Upsert {
        path: PathBuf,
        name: String,
        size: u64,
        mtime: i64,
        flags: u8,
        scan_children: bool,
    },
    Delete {
        frn: u64,
    },
}

/// Starts a lightweight filesystem watcher (`notify`) for non-NTFS / cross-platform live updates.
pub fn start_notify_watcher(
    index: Arc<RwLock<FileIndex>>,
    volume_idx: u16,
    root: PathBuf,
    events: Option<Sender<IndexEvent>>,
) -> Result<RecommendedWatcher> {
    let root_clone = root.clone();
    let mut watcher = notify::recommended_watcher(move |res: notify::Result<Event>| {
        let Ok(event) = res else {
            return;
        };

        // Gather filesystem metadata OUTSIDE the index write lock.
        let mut actions: Vec<FsAction> = Vec::with_capacity(event.paths.len());
        match event.kind {
            EventKind::Create(_) | EventKind::Modify(_) => {
                let is_create_or_rename = matches!(
                    event.kind,
                    EventKind::Create(_) | EventKind::Modify(notify::event::ModifyKind::Name(_))
                );
                for path in &event.paths {
                    let frn = hash_path_frn(&path.to_string_lossy());
                    let Ok(meta) = std::fs::metadata(path) else {
                        actions.push(FsAction::Delete { frn });
                        continue;
                    };
                    if let Some(name) = path.file_name().and_then(|n| n.to_str()) {
                        let is_dir = meta.is_dir();
                        let size = if is_dir { 0 } else { meta.len() };
                        let mtime = meta
                            .modified()
                            .ok()
                            .and_then(|st| st.duration_since(UNIX_EPOCH).ok())
                            .map(|d| d.as_secs() as i64)
                            .unwrap_or(0);
                        let mut flags = 0u8;
                        if is_dir {
                            flags |= EntryFlags::DIR;
                        }
                        if name.starts_with('.') {
                            flags |= EntryFlags::HIDDEN;
                        }
                        actions.push(FsAction::Upsert {
                            path: path.clone(),
                            name: name.to_string(),
                            size,
                            mtime,
                            flags,
                            scan_children: is_dir && is_create_or_rename,
                        });
                    }
                }
            }
            EventKind::Remove(_) => {
                for path in &event.paths {
                    let frn = hash_path_frn(&path.to_string_lossy());
                    actions.push(FsAction::Delete { frn });
                }
            }
            _ => return,
        }

        if actions.is_empty() {
            return;
        }

        let mut dirs_to_scan: Vec<PathBuf> = Vec::new();
        let mut changed = false;
        {
            let mut idx = index.write();
            for action in actions {
                match action {
                    FsAction::Upsert {
                        path,
                        name,
                        size,
                        mtime,
                        flags,
                        scan_children,
                    } => {
                        let frn = hash_path_frn(&path.to_string_lossy());
                        let is_new_dir = scan_children
                            && !idx
                                .frn_map
                                .get(&(volume_idx, frn))
                                .and_then(|id| idx.entries.get(id.0 as usize))
                                .is_some_and(|e| !e.flags.is_deleted());
                        let parent_id = path
                            .parent()
                            .and_then(|p| {
                                if p == root_clone {
                                    Some(FileId::NONE)
                                } else {
                                    let p_frn = hash_path_frn(&p.to_string_lossy());
                                    idx.frn_map.get(&(volume_idx, p_frn)).copied()
                                }
                            })
                            .unwrap_or(FileId::NONE);
                        idx.upsert(volume_idx, frn, parent_id, &name, size, mtime, flags);
                        if is_new_dir {
                            dirs_to_scan.push(path);
                        }
                        changed = true;
                    }
                    FsAction::Delete { frn } => {
                        if idx.mark_subtree_deleted(volume_idx, frn) > 0 {
                            changed = true;
                        }
                    }
                }
            }
        }

        for dir in dirs_to_scan {
            if index_subtree(&index, volume_idx, &root_clone, &dir) > 0 {
                changed = true;
            }
        }

        if changed {
            debug!("Live FS change applied to index");
            if let Some(ref tx) = events {
                let _ = tx.send(IndexEvent::LiveChange);
            }
        }
    })?;

    if let Err(e) = watcher.watch(&root, RecursiveMode::Recursive) {
        warn!("Could not watch {}: {}", root.display(), e);
    }
    Ok(watcher)
}
