pub mod content_search;
pub mod index;
pub mod ntfs;
pub mod query;
pub mod scanner;
pub mod snapshot;

use crossbeam_channel::{unbounded, Receiver, Sender};
use index::{FileIndex, ResolvedEntry};
use notify::RecommendedWatcher;
use parking_lot::RwLock;
use query::{FilterPreset, ParsedQuery, SearchResponse};
use scanner::{scan_directory_tree, start_notify_watcher, IndexEvent};
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;
use tracing::info;
#[cfg(windows)]
use tracing::warn;

/// High-level Azurch search & indexing engine.
pub struct AzurchEngine {
    pub index: Arc<RwLock<FileIndex>>,
    pub event_rx: Receiver<IndexEvent>,
    event_tx: Sender<IndexEvent>,
    stop_flag: Arc<AtomicBool>,
    watchers: parking_lot::Mutex<Vec<RecommendedWatcher>>,
}

impl AzurchEngine {
    pub fn new() -> Self {
        let (event_tx, event_rx) = unbounded();
        Self {
            index: Arc::new(RwLock::new(FileIndex::with_capacity(131_072))),
            event_rx,
            event_tx,
            stop_flag: Arc::new(AtomicBool::new(false)),
            watchers: parking_lot::Mutex::new(Vec::new()),
        }
    }

    /// Starts indexing in the background.
    /// On Windows, tries raw NTFS MFT + USN Journal first, falling back to `jwalk` + `notify`
    /// for non-NTFS volumes or when running without Administrator privileges.
    /// On Linux/macOS, indexes the user's home directory (or provided roots).
    pub fn start_indexing(&self, custom_roots: Vec<PathBuf>) {
        let index = Arc::clone(&self.index);
        let tx = self.event_tx.clone();
        #[cfg_attr(not(windows), allow(unused_variables))]
        let stop = Arc::clone(&self.stop_flag);
        let watchers_arc = std::ptr::addr_of!(self.watchers) as usize;
        let _ = watchers_arc; // Keep watchers on self when started synchronously or via channel

        std::thread::Builder::new()
            .name("azurch-indexer".to_string())
            .spawn(move || {
                // 1. Try loading snapshot for instant cold-start results
                let snap_path = snapshot::default_snapshot_path();
                if let Ok(loaded) = snapshot::load_snapshot(&snap_path) {
                    let count = loaded.active_count;
                    *index.write() = loaded;
                    info!("Loaded snapshot ({} entries) from {}", count, snap_path.display());
                    let _ = tx.send(IndexEvent::LiveChange);
                }

                #[cfg(windows)]
                {
                    if custom_roots.is_empty() {
                        let ntfs_vols = ntfs::discover_ntfs_volumes();
                        if !ntfs_vols.is_empty() {
                            let existing_vols = index.read().volumes.clone();
                            let can_catch_up = !existing_vols.is_empty()
                                && ntfs_vols.iter().all(|nv| {
                                    existing_vols.iter().any(|ev| {
                                        ev.is_ntfs
                                            && ev.root_path == nv.root_path
                                            && ev.usn_journal_id != 0
                                    })
                                });

                            if can_catch_up {
                                let mut all_ok = true;
                                for vol in &ntfs_vols {
                                    if let Some(ev) = existing_vols
                                        .iter()
                                        .find(|ev| ev.root_path == vol.root_path)
                                    {
                                        match ntfs::catch_up_ntfs_volume(
                                            &index,
                                            vol,
                                            ev.id,
                                            ev.usn_journal_id,
                                            ev.next_usn,
                                        ) {
                                            Ok(new_usn) => {
                                                ntfs::spawn_usn_watcher(
                                                    Arc::clone(&index),
                                                    vol.clone(),
                                                    ev.id,
                                                    ev.usn_journal_id,
                                                    new_usn,
                                                    Arc::clone(&stop),
                                                    Some(tx.clone()),
                                                );
                                            }
                                            Err(e) => {
                                                warn!("USN catch-up failed ({}), doing full MFT scan", e);
                                                all_ok = false;
                                                break;
                                            }
                                        }
                                    }
                                }
                                if all_ok {
                                    let total = index.read().active_count;
                                    let _ = tx.send(IndexEvent::ScanFinished {
                                        root: "Snapshot + USN".into(),
                                        count: total,
                                        elapsed_ms: 0,
                                        is_ntfs: true,
                                    });
                                    let _ = snapshot::save_snapshot(&index.read(), &snap_path);
                                    return;
                                }
                            }

                            // Full MFT sweep when no valid snapshot exists
                            *index.write() = FileIndex::with_capacity(262_144);
                            for vol in ntfs_vols {
                                match ntfs::index_ntfs_volume(&index, &vol, Some(&tx)) {
                                    Ok((v_idx, j_id, next_usn, _count)) => {
                                        ntfs::spawn_usn_watcher(
                                            Arc::clone(&index),
                                            vol,
                                            v_idx,
                                            j_id,
                                            next_usn,
                                            Arc::clone(&stop),
                                            Some(tx.clone()),
                                        );
                                    }
                                    Err(e) => {
                                        warn!(
                                            "NTFS MFT failed for {} ({}), falling back to directory scan",
                                            vol.root_path, e
                                        );
                                        let root_pb = PathBuf::from(&vol.root_path);
                                        let _ = scan_directory_tree(
                                            &index,
                                            &root_pb,
                                            &vol.label,
                                            Some(&tx),
                                        );
                                    }
                                }
                            }
                            let _ = snapshot::save_snapshot(&index.read(), &snap_path);
                            return;
                        }
                    }
                }

                let roots = if custom_roots.is_empty() {
                    default_fallback_roots()
                } else {
                    custom_roots
                };

                *index.write() = FileIndex::with_capacity(65_536);
                for root in roots {
                    let label = root
                        .file_name()
                        .map(|n| n.to_string_lossy().into_owned())
                        .unwrap_or_else(|| root.to_string_lossy().into_owned());
                    if let Ok((vol_idx, _)) = scan_directory_tree(&index, &root, &label, Some(&tx)) {
                        if let Ok(w) = start_notify_watcher(
                            Arc::clone(&index),
                            vol_idx,
                            root.clone(),
                            Some(tx.clone()),
                        ) {
                            // Leak watcher into detached thread lifetime so it stays alive
                            std::mem::forget(w);
                        }
                    }
                }
                let _ = snapshot::save_snapshot(&index.read(), &snap_path);
            })
            .ok();
    }

    pub fn search(
        &self,
        raw_query: &str,
        preset: FilterPreset,
        case_sensitive: bool,
        limit: usize,
    ) -> SearchResponse {
        self.search_sorted(
            raw_query,
            preset,
            case_sensitive,
            limit,
            query::SortColumn::Relevance,
            query::SortDirection::Desc,
        )
    }

    pub fn search_sorted(
        &self,
        raw_query: &str,
        preset: FilterPreset,
        case_sensitive: bool,
        limit: usize,
        sort_col: query::SortColumn,
        sort_dir: query::SortDirection,
    ) -> SearchResponse {
        let parsed = ParsedQuery::parse(raw_query, preset, case_sensitive);
        let guard = self.index.read();
        query::execute_query_sorted(&guard, &parsed, limit, sort_col, sort_dir)
    }

    pub fn resolve_hits(&self, response: &SearchResponse) -> Vec<ResolvedEntry> {
        let guard = self.index.read();
        response
            .hits
            .iter()
            .filter_map(|h| guard.resolve(h.id))
            .collect()
    }

    /// Hydrates missing `size` and `modified_secs` (common after raw NTFS MFT enumeration).
    pub fn hydrate_entries(&self, ids: &[index::FileId]) -> usize {
        let targets: Vec<(index::FileId, String)> = {
            let guard = self.index.read();
            ids.iter()
                .filter_map(|&id| {
                    let e = guard.entries.get(id.0 as usize)?;
                    if !e.flags.is_deleted() && e.size == 0 && e.modified_secs == 0 {
                        Some((id, guard.resolve_path(id)))
                    } else {
                        None
                    }
                })
                .collect()
        };

        if targets.is_empty() {
            return 0;
        }

        let mut updates: Vec<(index::FileId, u64, i64)> = Vec::with_capacity(targets.len());
        for (id, path) in targets {
            if let Ok(meta) = std::fs::metadata(&path) {
                let sz = if meta.is_dir() { 0 } else { meta.len() };
                let mt = meta
                    .modified()
                    .ok()
                    .and_then(|st| st.duration_since(std::time::UNIX_EPOCH).ok())
                    .map(|d| d.as_secs() as i64)
                    .unwrap_or(0);
                if sz > 0 || mt > 0 {
                    updates.push((id, sz, mt));
                }
            }
        }

        let count = updates.len();
        if count > 0 {
            let mut guard = self.index.write();
            for (id, sz, mt) in updates {
                if let Some(e) = guard.entries.get_mut(id.0 as usize) {
                    e.size = sz;
                    e.modified_secs = mt;
                }
            }
        }
        count
    }

    pub fn stats(&self) -> (usize, usize, Vec<index::VolumeInfo>) {
        let guard = self.index.read();
        (
            guard.active_count,
            guard.estimated_memory_bytes(),
            guard.volumes.clone(),
        )
    }
}

impl Default for AzurchEngine {
    fn default() -> Self {
        Self::new()
    }
}

impl Drop for AzurchEngine {
    fn drop(&mut self) {
        self.stop_flag.store(true, Ordering::Relaxed);
    }
}

fn default_fallback_roots() -> Vec<PathBuf> {
    if let Some(home) = dirs::home_dir() {
        vec![home]
    } else {
        vec![PathBuf::from(".")]
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::content_search::search_file_contents;
    use crate::index::{EntryFlags, FileId};
    use crate::query::execute_query;

    #[test]
    fn index_query_and_content_search() {
        let mut idx = FileIndex::with_capacity(16);
        let v = idx.add_volume("/workspace".into(), "ws".into(), false);
        let src_id = idx.upsert(v, 1, FileId::NONE, "src", 0, 1000, EntryFlags::DIR);
        let main_id = idx.upsert(v, 2, src_id, "main.rs", 2048, 2000, 0);
        let _readme_id = idx.upsert(v, 3, FileId::NONE, "README.md", 512, 2000, 0);
        let _big_id = idx.upsert(v, 4, FileId::NONE, "video.mp4", 20 * 1024 * 1024, 2000, 0);

        assert_eq!(idx.resolve_path(main_id), "/workspace/src/main.rs");

        // Extension + path filter
        let q = ParsedQuery::parse("ext:rs path:src", FilterPreset::All, false);
        let res = execute_query(&idx, &q, 100);
        assert_eq!(res.total_matched, 1);
        assert_eq!(res.hits[0].id, main_id);

        // Size filter
        let q_big = ParsedQuery::parse("size:>10mb", FilterPreset::All, false);
        let res_big = execute_query(&idx, &q_big, 100);
        assert_eq!(res_big.total_matched, 1);

        // OR + NOT filter
        let q_or = ParsedQuery::parse("ext:rs | ext:md !README", FilterPreset::All, false);
        let res_or = execute_query(&idx, &q_or, 100);
        assert_eq!(res_or.total_matched, 1);
        assert_eq!(res_or.hits[0].id, main_id);

        // Fuzzy filter
        let q_fz = ParsedQuery::parse("~mnrs", FilterPreset::All, false);
        let res_fz = execute_query(&idx, &q_fz, 100);
        assert_eq!(res_fz.total_matched, 1);
        assert_eq!(res_fz.hits[0].id, main_id);

        // Content search on a temp file
        let tmp = std::env::temp_dir().join("azurch_test_content.rs");
        std::fs::write(&tmp, "fn main() {\n    println!(\"Hello Azurch!\");\n}\n").unwrap();
        let cres = search_file_contents(
            &[(main_id, tmp.to_string_lossy().into_owned(), 48)],
            "azurch",
            10,
            5,
        );
        let _ = std::fs::remove_file(&tmp);
        assert_eq!(cres.matches.len(), 1);
        assert_eq!(cres.matches[0].line_number, 2);
    }
}
