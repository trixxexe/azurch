pub mod content_search;
pub mod file_ops;
pub mod index;
pub mod ntfs;
pub mod query;
pub mod scanner;
pub mod snapshot;

use crossbeam_channel::{unbounded, Receiver, Sender};
use index::{FileIndex, ResolvedEntry};
use notify::RecommendedWatcher;
use parking_lot::{Mutex, RwLock};
use query::{FilterPreset, ParsedQuery, SearchResponse};
use scanner::{scan_directory_tree, start_notify_watcher, IndexEvent};
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;
use tracing::info;
#[cfg(windows)]
use tracing::warn;

/// `(score, resolved_entry, match_ranges)` returned by [`AzurchEngine::search_and_resolve`].
pub type ResolvedHit = (i32, ResolvedEntry, Vec<(usize, usize)>);

/// High-level Azurch search & indexing engine.
pub struct AzurchEngine {
    pub index: Arc<RwLock<FileIndex>>,
    pub event_rx: Receiver<IndexEvent>,
    event_tx: Sender<IndexEvent>,
    stop_flag: Mutex<Arc<AtomicBool>>,
    indexing_active: Arc<AtomicBool>,
    watchers: Arc<Mutex<Vec<RecommendedWatcher>>>,
}

impl AzurchEngine {
    pub fn new() -> Self {
        let (event_tx, event_rx) = unbounded();
        Self {
            index: Arc::new(RwLock::new(FileIndex::with_capacity(131_072))),
            event_rx,
            event_tx,
            stop_flag: Mutex::new(Arc::new(AtomicBool::new(false))),
            indexing_active: Arc::new(AtomicBool::new(false)),
            watchers: Arc::new(Mutex::new(Vec::new())),
        }
    }

    /// Starts indexing in the background, stopping any prior watchers cleanly.
    /// On Windows, tries raw NTFS MFT + USN Journal first (with incremental snapshot
    /// delta catch-up), falling back to `jwalk` + `notify` on non-NTFS volumes or
    /// when running without Administrator privileges.
    pub fn start_indexing(&self, custom_roots: Vec<PathBuf>) {
        let _ = self.start_indexing_inner(custom_roots, false);
    }

    /// Forces a full rebuild from disk, skipping any cached snapshot or USN delta catch-up.
    /// Returns `true` if a rebuild was started, or `false` if indexing is already running.
    pub fn rebuild_index(&self, custom_roots: Vec<PathBuf>) -> bool {
        self.start_indexing_inner(custom_roots, true)
    }

    fn start_indexing_inner(&self, custom_roots: Vec<PathBuf>, force_rebuild: bool) -> bool {
        if self
            .indexing_active
            .compare_exchange(false, true, Ordering::SeqCst, Ordering::SeqCst)
            .is_err()
        {
            return false;
        }

        // Stop previous USN & notify watchers before starting new ones
        let new_stop = Arc::new(AtomicBool::new(false));
        {
            let mut flag_guard = self.stop_flag.lock();
            flag_guard.store(true, Ordering::Relaxed);
            *flag_guard = Arc::clone(&new_stop);
        }
        self.watchers.lock().clear();

        let index = Arc::clone(&self.index);
        let tx = self.event_tx.clone();
        let stop = new_stop;
        let watchers_ref = Arc::clone(&self.watchers);
        let active_flag = Arc::clone(&self.indexing_active);
        let active_flag_on_err = Arc::clone(&self.indexing_active);

        let spawn_res = std::thread::Builder::new()
            .name("azurch-indexer".to_string())
            .spawn(move || {
                struct ResetGuard(Arc<AtomicBool>);
                impl Drop for ResetGuard {
                    fn drop(&mut self) {
                        self.0.store(false, Ordering::SeqCst);
                    }
                }
                let _guard = ResetGuard(active_flag);

                // 1. Load snapshot for instant cold-start results (skip when forcing rebuild)
                let snap_path = snapshot::default_snapshot_path();
                if !force_rebuild
                    && custom_roots.is_empty()
                    && let Ok(loaded) = snapshot::load_snapshot(&snap_path)
                {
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
                            if !force_rebuild {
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
                                        spawn_bulk_hydration(
                                            Arc::clone(&index),
                                            Arc::clone(&stop),
                                            tx.clone(),
                                        );
                                        return;
                                    }
                                }
                            }

                            // Full MFT sweep when no valid snapshot exists or rebuild forced.
                            // If running without elevation, fall back to parallel multi-drive jwalk
                            // so D:\ and other drives finish in seconds instead of waiting behind C:\!
                            let mut fallback_vols: Vec<ntfs::NtfsVolume> = Vec::new();
                            let had_snapshot = !force_rebuild && index.read().active_count > 0;
                            let mut mft_succeeded = false;
                            let mut temp_vols: Vec<(ntfs::NtfsVolume, Result<(u16, u64, i64, usize), anyhow::Error>)> = Vec::new();

                            if !had_snapshot || force_rebuild {
                                *index.write() = FileIndex::with_capacity(262_144);
                            }

                            for vol in ntfs_vols {
                                if !mft_succeeded && had_snapshot && !force_rebuild {
                                    // Probe MFT access quickly before wiping a valid cached snapshot.
                                    match ntfs::index_ntfs_volume(&index, &vol, Some(&tx)) {
                                        Ok(ok) => {
                                            mft_succeeded = true;
                                            temp_vols.push((vol, Ok(ok)));
                                        }
                                        Err(e) => {
                                            warn!(
                                                "NTFS MFT failed for {} ({}), keeping snapshot & falling back to parallel drive scan",
                                                vol.root_path, e
                                            );
                                            fallback_vols.push(vol);
                                        }
                                    }
                                } else {
                                    match ntfs::index_ntfs_volume(&index, &vol, Some(&tx)) {
                                        Ok(ok) => {
                                            mft_succeeded = true;
                                            temp_vols.push((vol, Ok(ok)));
                                        }
                                        Err(e) => {
                                            warn!(
                                                "NTFS MFT failed for {} ({}), falling back to parallel drive scan",
                                                vol.root_path, e
                                            );
                                            fallback_vols.push(vol);
                                        }
                                    }
                                }
                            }

                            for (vol, res) in temp_vols {
                                if let Ok((v_idx, j_id, next_usn, _count)) = res {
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
                            }

                            if !fallback_vols.is_empty() {
                                if !mft_succeeded && (!had_snapshot || force_rebuild) {
                                    *index.write() = FileIndex::with_capacity(131_072);
                                }
                                std::thread::scope(|s| {
                                    for vol in fallback_vols {
                                        let idx_ref = Arc::clone(&index);
                                        let tx_ref = tx.clone();
                                        let watchers_inner = Arc::clone(&watchers_ref);
                                        s.spawn(move || {
                                            let root_pb = PathBuf::from(&vol.root_path);
                                            if let Ok((vol_idx, _)) = scan_directory_tree(
                                                &idx_ref,
                                                &root_pb,
                                                &vol.label,
                                                Some(&tx_ref),
                                            ) && let Ok(w) = start_notify_watcher(
                                                Arc::clone(&idx_ref),
                                                vol_idx,
                                                root_pb,
                                                Some(tx_ref),
                                            ) {
                                                watchers_inner.lock().push(w);
                                            }
                                        });
                                    }
                                });
                            }

                            let _ = snapshot::save_snapshot(&index.read(), &snap_path);
                            if mft_succeeded {
                                spawn_bulk_hydration(
                                    Arc::clone(&index),
                                    Arc::clone(&stop),
                                    tx.clone(),
                                );
                            }
                            return;
                        }
                    }
                }

                #[cfg(not(windows))]
                let _ = &stop;

                let roots = if custom_roots.is_empty() {
                    default_fallback_roots()
                } else {
                    custom_roots
                };

                *index.write() = FileIndex::with_capacity(65_536);
                for root in roots {
                    if !root.exists() {
                        continue;
                    }
                    let label = root
                        .file_name()
                        .map(|n| n.to_string_lossy().into_owned())
                        .unwrap_or_else(|| root.to_string_lossy().into_owned());
                    if let Ok((vol_idx, _)) = scan_directory_tree(&index, &root, &label, Some(&tx))
                        && let Ok(w) = start_notify_watcher(
                            Arc::clone(&index),
                            vol_idx,
                            root.clone(),
                            Some(tx.clone()),
                        )
                    {
                        watchers_ref.lock().push(w);
                    }
                }
                let _ = snapshot::save_snapshot(&index.read(), &snap_path);
            });

        if let Err(err) = spawn_res {
            active_flag_on_err.store(false, Ordering::SeqCst);
            let _ = self
                .event_tx
                .send(IndexEvent::Error(format!("Failed to start indexer: {err}")));
            return false;
        }
        true
    }

    /// Immediately marks a filesystem path (and its subtree, if directory) deleted in the index.
    pub fn mark_path_deleted(&self, path: &std::path::Path) {
        let p_str = path.to_string_lossy();
        let frn = index::hash_path_frn(&p_str);
        let mut guard = self.index.write();
        for v_idx in 0..guard.volumes.len() {
            if !guard.volumes[v_idx].is_ntfs {
                guard.mark_subtree_deleted(v_idx as u16, frn);
            }
        }
        let _ = self.event_tx.send(IndexEvent::LiveChange);
    }

    /// Immediately inserts or refreshes a single path in the index after a File Manager operation.
    pub fn upsert_single_path(&self, path: &std::path::Path) {
        let Ok(meta) = std::fs::metadata(path) else {
            self.mark_path_deleted(path);
            return;
        };
        let Some(name) = path.file_name().and_then(|n| n.to_str()) else {
            return;
        };
        let is_dir = meta.is_dir();
        let size = if is_dir { 0 } else { meta.len() };
        let mtime = meta
            .modified()
            .ok()
            .and_then(|st| st.duration_since(std::time::UNIX_EPOCH).ok())
            .map(|d| d.as_secs() as i64)
            .unwrap_or(0);
        let mut flags = 0u8;
        if is_dir {
            flags |= index::EntryFlags::DIR;
        }
        if name.starts_with('.') {
            flags |= index::EntryFlags::HIDDEN;
        }
        let p_str = path.to_string_lossy();
        let frn = index::hash_path_frn(&p_str);

        let mut guard = self.index.write();
        let vol_idx = guard
            .volumes
            .iter()
            .find(|v| p_str.starts_with(&v.root_path) || p_str.to_ascii_lowercase().starts_with(&v.root_path.to_ascii_lowercase()))
            .map(|v| v.id);
        let Some(v_idx) = vol_idx else {
            return;
        };
        let parent_id = path
            .parent()
            .and_then(|p| {
                let p_frn = index::hash_path_frn(&p.to_string_lossy());
                guard.frn_map.get(&(v_idx, p_frn)).copied()
            })
            .unwrap_or(index::FileId::NONE);
        guard.upsert(v_idx, frn, parent_id, name, size, mtime, flags);
        let _ = self.event_tx.send(IndexEvent::LiveChange);
    }

    pub fn save_snapshot_now(&self) {
        let snap_path = snapshot::default_snapshot_path();
        {
            let mut guard = self.index.write();
            if guard.deleted_count > 1024 && guard.deleted_count > guard.active_count / 2 {
                guard.compact_arena();
            }
        }
        let _ = snapshot::save_snapshot(&self.index.read(), &snap_path);
    }

    pub fn search(
        &self,
        raw_query: &str,
        preset: FilterPreset,
        case_sensitive: bool,
        limit: usize,
    ) -> SearchResponse {
        self.search_with_exclusions(
            raw_query,
            preset,
            case_sensitive,
            limit,
            query::SortColumn::Relevance,
            query::SortDirection::Desc,
            Vec::new(),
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
        self.search_with_exclusions(
            raw_query,
            preset,
            case_sensitive,
            limit,
            sort_col,
            sort_dir,
            Vec::new(),
        )
    }

    #[allow(clippy::too_many_arguments)]
    pub fn search_with_exclusions(
        &self,
        raw_query: &str,
        preset: FilterPreset,
        case_sensitive: bool,
        limit: usize,
        sort_col: query::SortColumn,
        sort_dir: query::SortDirection,
        exclusions: Vec<String>,
    ) -> SearchResponse {
        let parsed = ParsedQuery::parse_with_exclusions(
            raw_query,
            preset,
            case_sensitive,
            exclusions,
        );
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
    /// Marks unreadable entries with `modified_secs = -1` to avoid retrying protected system paths.
    pub fn hydrate_entries(&self, ids: &[index::FileId]) -> Vec<(index::FileId, u64, i64)> {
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
            return Vec::new();
        }

        let mut updates: Vec<(index::FileId, u64, i64)> = Vec::with_capacity(targets.len());
        for (id, path) in targets {
            match std::fs::metadata(&path) {
                Ok(meta) => {
                    let sz = if meta.is_dir() { 0 } else { meta.len() };
                    let mt = meta
                        .modified()
                        .ok()
                        .and_then(|st| st.duration_since(std::time::UNIX_EPOCH).ok())
                        .map(|d| d.as_secs() as i64)
                        .unwrap_or(1);
                    updates.push((id, sz, mt.max(1)));
                }
                Err(_) => {
                    updates.push((id, 0, -1));
                }
            }
        }

        if !updates.is_empty() {
            let mut guard = self.index.write();
            for &(id, sz, mt) in &updates {
                if let Some(e) = guard.entries.get_mut(id.0 as usize) {
                    e.size = sz;
                    e.modified_secs = mt;
                }
            }
        }
        updates
    }

    pub fn stats(&self) -> (usize, usize, Vec<index::VolumeInfo>) {
        let guard = self.index.read();
        (
            guard.active_count,
            guard.estimated_memory_bytes(),
            guard.volumes.clone(),
        )
    }

    /// Non-blocking stats lookup for UI rendering; returns `None` while a write lock is held.
    pub fn try_stats(&self) -> Option<(usize, usize, Vec<index::VolumeInfo>)> {
        let guard = self.index.try_read()?;
        Some((
            guard.active_count,
            guard.estimated_memory_bytes(),
            guard.volumes.clone(),
        ))
    }

    /// Runs a search and resolves hits under a single read lock (intended for background threads).
    #[allow(clippy::too_many_arguments)]
    pub fn search_and_resolve(
        &self,
        raw_query: &str,
        preset: FilterPreset,
        case_sensitive: bool,
        limit: usize,
        sort_col: query::SortColumn,
        sort_dir: query::SortDirection,
        exclusions: Vec<String>,
    ) -> (SearchResponse, Vec<ResolvedHit>) {
        self.search_and_resolve_filtered(
            raw_query,
            "",
            None,
            preset,
            case_sensitive,
            limit,
            sort_col,
            sort_dir,
            exclusions,
        )
    }

    /// Runs a search with mandatory UI filter pills (`required_filters`) and a segment-boundary
    /// folder/drive `scope_prefix` that cannot be bypassed by `|` / `OR` operators in `raw_query`.
    #[allow(clippy::too_many_arguments)]
    pub fn search_and_resolve_filtered(
        &self,
        raw_query: &str,
        required_filters: &str,
        scope_prefix: Option<&str>,
        preset: FilterPreset,
        case_sensitive: bool,
        limit: usize,
        sort_col: query::SortColumn,
        sort_dir: query::SortDirection,
        exclusions: Vec<String>,
    ) -> (SearchResponse, Vec<ResolvedHit>) {
        let parsed = ParsedQuery::parse_with_exclusions(
            raw_query,
            preset,
            case_sensitive,
            exclusions,
        )
        .with_required_filters(required_filters)
        .with_scope_prefix(scope_prefix);
        let guard = self.index.read();
        let resp = query::execute_query_sorted(&guard, &parsed, limit, sort_col, sort_dir);
        let resolved = resp
            .hits
            .iter()
            .filter_map(|h| {
                guard
                    .resolve(h.id)
                    .map(|entry| (h.score, entry, h.match_ranges.clone()))
            })
            .collect();
        (resp, resolved)
    }
}

impl Default for AzurchEngine {
    fn default() -> Self {
        Self::new()
    }
}

impl Drop for AzurchEngine {
    fn drop(&mut self) {
        self.stop_flag.lock().store(true, Ordering::Relaxed);
        self.watchers.lock().clear();
    }
}

#[cfg(windows)]
fn spawn_bulk_hydration(
    index: Arc<RwLock<FileIndex>>,
    stop: Arc<AtomicBool>,
    tx: Sender<IndexEvent>,
) {
    let _ = std::thread::Builder::new()
        .name("azurch-hydrator".to_string())
        .spawn(move || {
            const BATCH_SIZE: usize = 1_024;
            let mut cursor = 0usize;
            let mut batches_since_notify = 0usize;
            while !stop.load(Ordering::Relaxed) {
                let batch: Vec<(index::FileId, String)> = {
                    let guard = index.read();
                    if cursor >= guard.entries.len() {
                        break;
                    }
                    let mut out = Vec::with_capacity(BATCH_SIZE);
                    while cursor < guard.entries.len() && out.len() < BATCH_SIZE {
                        let e = &guard.entries[cursor];
                        let id = index::FileId(cursor as u32);
                        cursor += 1;
                        if !e.flags.is_deleted() && e.size == 0 && e.modified_secs == 0 {
                            out.push((id, guard.resolve_path(id)));
                        }
                    }
                    out
                };

                if batch.is_empty() {
                    continue;
                }

                let updates: Vec<(index::FileId, u64, i64)> = {
                    use rayon::prelude::*;
                    batch
                        .par_iter()
                        .filter_map(|(id, path)| {
                            if stop.load(Ordering::Relaxed) {
                                return None;
                            }
                            match std::fs::metadata(path) {
                                Ok(meta) => {
                                    let sz = if meta.is_dir() { 0 } else { meta.len() };
                                    let mt = meta
                                        .modified()
                                        .ok()
                                        .and_then(|st| {
                                            st.duration_since(std::time::UNIX_EPOCH).ok()
                                        })
                                        .map(|d| d.as_secs() as i64)
                                        .unwrap_or(1);
                                    Some((*id, sz, mt.max(1)))
                                }
                                Err(_) => Some((*id, 0, -1)),
                            }
                        })
                        .collect()
                };
                if stop.load(Ordering::Relaxed) {
                    return;
                }

                if !updates.is_empty() {
                    let mut guard = index.write();
                    for (id, sz, mt) in updates {
                        if let Some(e) = guard.entries.get_mut(id.0 as usize)
                            && e.size == 0
                            && e.modified_secs == 0
                        {
                            e.size = sz;
                            e.modified_secs = mt;
                        }
                    }
                    batches_since_notify += 1;
                    if batches_since_notify >= 16 {
                        batches_since_notify = 0;
                        let _ = tx.send(IndexEvent::LiveChange);
                    }
                }
                std::thread::sleep(std::time::Duration::from_millis(2));
            }
            if batches_since_notify > 0 {
                let _ = tx.send(IndexEvent::LiveChange);
            }
        });
}

fn default_fallback_roots() -> Vec<PathBuf> {
    #[cfg(windows)]
    {
        file_ops::list_available_roots()
            .into_iter()
            .map(PathBuf::from)
            .collect()
    }
    #[cfg(not(windows))]
    {
        if let Some(home) = dirs::home_dir() {
            vec![home]
        } else {
            vec![PathBuf::from(".")]
        }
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
        let git_id = idx.upsert(v, 5, FileId::NONE, ".git", 0, 1000, EntryFlags::DIR);
        let _git_cfg = idx.upsert(v, 6, git_id, "config", 128, 1000, 0);
        let _readme_id = idx.upsert(v, 3, FileId::NONE, "README.md", 512, 2000, 0);
        let _big_id = idx.upsert(
            v,
            4,
            FileId::NONE,
            "video.mp4",
            20 * 1024 * 1024,
            2000,
            0,
        );

        assert_eq!(idx.resolve_path(main_id), "/workspace/src/main.rs");

        // Extension + path filter
        let q = ParsedQuery::parse("ext:rs path:src", FilterPreset::All, false);
        let res = execute_query(&idx, &q, 100);
        assert_eq!(res.total_matched, 1);
        assert_eq!(res.hits[0].id, main_id);

        // Fractional size filter
        let q_big = ParsedQuery::parse("size:>10.5mb", FilterPreset::All, false);
        let res_big = execute_query(&idx, &q_big, 100);
        assert_eq!(res_big.total_matched, 1);

        // OR + NOT filter
        let q_or = ParsedQuery::parse("ext:rs | ext:md !README", FilterPreset::All, false);
        let res_or = execute_query(&idx, &q_or, 100);
        assert_eq!(res_or.total_matched, 1);
        assert_eq!(res_or.hits[0].id, main_id);

        // Ancestor exclusion check (.git/config excluded even when querying "config" or all)
        let q_excl = ParsedQuery::parse_with_exclusions(
            "config",
            FilterPreset::All,
            false,
            vec![".git".into()],
        );
        let res_excl = execute_query(&idx, &q_excl, 100);
        assert_eq!(res_excl.total_matched, 0);

        // Case-insensitive quoted exact phrase
        let q_exact = ParsedQuery::parse("\"MAIN.RS\"", FilterPreset::All, false);
        let res_exact = execute_query(&idx, &q_exact, 100);
        assert_eq!(res_exact.total_matched, 1);

        // Fuzzy filter
        let q_fz = ParsedQuery::parse("~mnrs", FilterPreset::All, false);
        let res_fz = execute_query(&idx, &q_fz, 100);
        assert_eq!(res_fz.total_matched, 1);
        assert_eq!(res_fz.hits[0].id, main_id);

        // Content search on a temp file (even when size passed as 0 before hydration)
        let tmp = std::env::temp_dir().join("azurch_test_content.rs");
        std::fs::write(&tmp, "fn main() {\n    println!(\"Hello Azurch!\");\n}\n").unwrap();
        let cres = search_file_contents(
            &[(main_id, tmp.to_string_lossy().into_owned(), 0)],
            "azurch",
            10,
            5,
        );
        let _ = std::fs::remove_file(&tmp);
        assert_eq!(cres.matches.len(), 1);
        assert_eq!(cres.matches[0].line_number, 2);
    }

    #[test]
    fn snapshot_sorting_and_deletion() {
        use crate::query::{execute_query_sorted, SortColumn, SortDirection};

        let mut idx = FileIndex::with_capacity(8);
        let v = idx.add_volume("C:\\".into(), "Local Disk (C:)".into(), true);
        let a_id = idx.upsert(v, 10, FileId::NONE, "alpha.txt", 100, 1000, 0);
        let b_id = idx.upsert(v, 20, FileId::NONE, "beta.log", 5000, 2000, 0);
        assert_eq!(idx.resolve_path(a_id), "C:\\alpha.txt");

        // Sort by size descending
        let q = ParsedQuery::parse("", FilterPreset::All, false);
        let sorted = execute_query_sorted(&idx, &q, 10, SortColumn::Size, SortDirection::Desc);
        assert_eq!(sorted.hits[0].id, b_id);
        assert_eq!(sorted.hits[1].id, a_id);

        // Delete & re-upsert
        assert!(idx.mark_deleted(v, 20));
        assert_eq!(idx.active_count, 1);
        idx.upsert(v, 20, FileId::NONE, "beta.log", 9000, 3000, 0);
        assert_eq!(idx.active_count, 2);

        // Snapshot roundtrip
        let snap = std::env::temp_dir().join("azurch_test_snap.idx");
        snapshot::save_snapshot(&idx, &snap).unwrap();
        let loaded = snapshot::load_snapshot(&snap).unwrap();
        let _ = std::fs::remove_file(&snap);
        assert_eq!(loaded.active_count, 2);
        assert_eq!(loaded.resolve_path(b_id), "C:\\beta.log");
    }

    #[test]
    fn regression_fixes_query_content_index_and_scanner() {
        let mut idx = FileIndex::with_capacity(16);
        let v = idx.add_volume("/ws".into(), "ws".into(), false);
        let dir_id = idx.upsert(v, 100, FileId::NONE, "Docs", 0, 1000, EntryFlags::DIR);
        let sub_id = idx.upsert(v, 101, dir_id, "Sub", 0, 1000, EntryFlags::DIR);
        let child_id = idx.upsert(v, 102, sub_id, "café_notes.md", 4096, 5555, 0);
        let alpha_id = idx.upsert(v, 103, FileId::NONE, "Alpha.rs", 1024, 2000, 0);
        let _beta_id = idx.upsert(v, 104, FileId::NONE, "beta.rs", 1024, 2000, 0);

        // Negated content: must not trigger a positive content search
        let q_neg_c = ParsedQuery::parse("!content:secret ext:rs", FilterPreset::All, false);
        assert!(q_neg_c.content_query.is_none());

        // Regex with alternation | must not split into broken OR clauses
        let q_re = ParsedQuery::parse("/(alpha|beta)\\.rs/", FilterPreset::All, false);
        let res_re = execute_query(&idx, &q_re, 10);
        assert_eq!(res_re.total_matched, 2);

        // Case-sensitive regex must respect case_sensitive flag
        let q_re_cs = ParsedQuery::parse("/^alpha\\.rs$/", FilterPreset::All, true);
        let res_re_cs = execute_query(&idx, &q_re_cs, 10);
        assert_eq!(res_re_cs.total_matched, 0);
        let q_re_cs2 = ParsedQuery::parse("/^Alpha\\.rs$/", FilterPreset::All, true);
        assert_eq!(execute_query(&idx, &q_re_cs2, 10).total_matched, 1);

        // Empty regex // must not become a match-all Term::Regex
        let q_empty_re = ParsedQuery::parse("//", FilterPreset::All, false);
        assert_eq!(execute_query(&idx, &q_empty_re, 10).total_matched, 0);

        // Invalid size range must not silently ignore invalid upper bound
        let q_bad_sz = ParsedQuery::parse("size:1kb..bogus", FilterPreset::All, false);
        assert_eq!(execute_query(&idx, &q_bad_sz, 10).total_matched, 0);

        // PathContains uses reusable scratch buffer and matches case-insensitively
        let mut scratch = String::new();
        assert!(idx.path_contains_lower(child_id, "/docs/sub/", &mut scratch));
        assert!(!idx.path_contains_lower(alpha_id, "/docs/", &mut scratch));

        // UTF-8 fuzzy match must yield valid UTF-8 char boundaries
        let q_fz_utf8 = ParsedQuery::parse("~é_n", FilterPreset::All, false);
        let res_fz = execute_query(&idx, &q_fz_utf8, 10);
        assert_eq!(res_fz.total_matched, 1);
        let (s, e) = res_fz.hits[0].match_ranges[0];
        let cname = idx.entry_name(&idx.entries[child_id.0 as usize]);
        assert!(cname.is_char_boundary(s) && cname.is_char_boundary(e));
        assert_eq!(&cname[s..e], "é_n");

        // upsert_preserving_stats retains size & modified_secs on rename
        idx.upsert_preserving_stats(v, 102, sub_id, "renamed_café.md", 0, 0, 0);
        let ce = &idx.entries[child_id.0 as usize];
        assert_eq!(ce.size, 4096);
        assert_eq!(ce.modified_secs, 5555);
        assert_eq!(idx.entry_name(ce), "renamed_café.md");

        // mark_subtree_deleted deletes directory + nested descendants, leaves siblings
        let removed = idx.mark_subtree_deleted(v, 100);
        assert_eq!(removed, 3);
        assert_eq!(idx.active_count, 2);

        // compact_arena reclaims dead name bytes while keeping live entries valid
        let before_len = idx.names_arena.len();
        idx.compact_arena();
        assert!(idx.names_arena.len() < before_len);
        assert_eq!(idx.resolve_path(alpha_id), "/ws/Alpha.rs");

        // content_search offsets match trimmed & clipped line_preview
        let tmp = std::env::temp_dir().join("azurch_test_content_offset.rs");
        let long_prefix = "a".repeat(260);
        let content = format!(
            "    let greeting = \"AzurchHit\";\n{long_prefix} NeedleHere end\n"
        );
        std::fs::write(&tmp, content).unwrap();
        let c1 = search_file_contents(
            &[(alpha_id, tmp.to_string_lossy().into_owned(), 0)],
            "azurchhit",
            10,
            5,
        );
        assert_eq!(c1.matches.len(), 1);
        let m1 = &c1.matches[0];
        assert_eq!(
            &m1.line_preview[m1.match_start..m1.match_end],
            "AzurchHit"
        );
        let c2 = search_file_contents(
            &[(alpha_id, tmp.to_string_lossy().into_owned(), 0)],
            "needlehere",
            10,
            5,
        );
        let _ = std::fs::remove_file(&tmp);
        assert_eq!(c2.matches.len(), 1);
        let m2 = &c2.matches[0];
        assert_eq!(
            &m2.line_preview[m2.match_start..m2.match_end],
            "NeedleHere"
        );

        // Concurrent-safe snapshot save leaves no temp files behind
        let snap_dir = std::env::temp_dir().join("azurch_snap_test_dir");
        let _ = std::fs::remove_dir_all(&snap_dir);
        std::fs::create_dir_all(&snap_dir).unwrap();
        let snap_path = snap_dir.join("test.idx");
        snapshot::save_snapshot(&idx, &snap_path).unwrap();
        snapshot::save_snapshot(&idx, &snap_path).unwrap();
        let entries: Vec<_> = std::fs::read_dir(&snap_dir)
            .unwrap()
            .filter_map(|e| e.ok())
            .collect();
        let _ = std::fs::remove_dir_all(&snap_dir);
        assert_eq!(entries.len(), 1);
    }

    #[test]
    fn query_filters_and_binary_content_search_edge_cases() {
        let now = chrono::Utc::now().timestamp();
        let mut idx = FileIndex::with_capacity(16);
        let v = idx.add_volume("/data".into(), "data".into(), false);
        let dir_id = idx.upsert(v, 1, FileId::NONE, "logs", 0, now - 60, EntryFlags::DIR);
        let empty_id = idx.upsert(v, 2, dir_id, "empty.txt", 0, now - 60, 0);
        let small_id = idx.upsert(v, 3, dir_id, "small.log", 512, now - 3600, 0);
        let med_id = idx.upsert(v, 4, dir_id, "med.log", 4096, now - 3 * 3600, 0);
        let old_id = idx.upsert(v, 5, dir_id, "old.log", 1024 * 1024, now - 5 * 86_400, 0);

        // file:, folder:, empty:
        assert_eq!(
            execute_query(&idx, &ParsedQuery::parse("folder:", FilterPreset::All, false), 10)
                .total_matched,
            1
        );
        assert_eq!(
            execute_query(&idx, &ParsedQuery::parse("file:", FilterPreset::All, false), 10)
                .total_matched,
            4
        );
        let q_empty = execute_query(&idx, &ParsedQuery::parse("empty:", FilterPreset::All, false), 10);
        assert_eq!(q_empty.total_matched, 1);
        assert_eq!(q_empty.hits[0].id, empty_id);

        // size ranges: <=, >=, open-ended ..
        let q_range = execute_query(
            &idx,
            &ParsedQuery::parse("size:512b..4kb", FilterPreset::All, false),
            10,
        );
        assert_eq!(q_range.total_matched, 2);
        assert!(q_range.hits.iter().any(|h| h.id == small_id));
        assert!(q_range.hits.iter().any(|h| h.id == med_id));

        let q_ge = execute_query(
            &idx,
            &ParsedQuery::parse("size:>=1mb", FilterPreset::All, false),
            10,
        );
        assert_eq!(q_ge.total_matched, 1);
        assert_eq!(q_ge.hits[0].id, old_id);

        // dm:2h
        let q_2h = execute_query(&idx, &ParsedQuery::parse("dm:2h", FilterPreset::All, false), 10);
        assert_eq!(q_2h.total_matched, 3); // dir, empty, small

        // Binary file (null byte in first 4KB) and empty file must be skipped by content search
        let tmp_dir = std::env::temp_dir().join("azurch_bin_test");
        let _ = std::fs::remove_dir_all(&tmp_dir);
        std::fs::create_dir_all(&tmp_dir).unwrap();
        let bin_path = tmp_dir.join("blob.bin");
        let empty_path = tmp_dir.join("empty.txt");
        let txt_path = tmp_dir.join("real.txt");
        std::fs::write(&bin_path, b"header\x00secret_needle_inside_binary").unwrap();
        std::fs::write(&empty_path, b"").unwrap();
        std::fs::write(&txt_path, b"line1\nsecret_needle_inside_text\n").unwrap();

        let res = search_file_contents(
            &[
                (small_id, bin_path.to_string_lossy().into_owned(), 0),
                (empty_id, empty_path.to_string_lossy().into_owned(), 0),
                (med_id, txt_path.to_string_lossy().into_owned(), 0),
                // Candidate declaring >32MB size must be skipped immediately
                (
                    old_id,
                    txt_path.to_string_lossy().into_owned(),
                    64 * 1024 * 1024,
                ),
            ],
            "secret_needle",
            10,
            5,
        );
        let _ = std::fs::remove_dir_all(&tmp_dir);
        assert_eq!(res.matches.len(), 1);
        assert_eq!(res.matches[0].file_id, med_id);
        assert_eq!(res.matches[0].line_number, 2);
    }

    #[test]
    fn windows_drive_scope_or_precedence_and_filter_pills() {
        let now = chrono::Utc::now().timestamp();
        let mut idx = FileIndex::with_capacity(32);
        let vc = idx.add_volume("C:\\".into(), "System (C:)".into(), true);
        let vd = idx.add_volume("D:\\".into(), "Data (D:)".into(), true);

        let users = idx.upsert(vc, 1, FileId::NONE, "Users", 0, now - 10, EntryFlags::DIR);
        let dl = idx.upsert(vc, 2, users, "Downloads", 0, now - 10, EntryFlags::DIR);
        let dl2 = idx.upsert(vc, 3, users, "Downloads2", 0, now - 10, EntryFlags::DIR);
        let dl_pdf = idx.upsert(vc, 4, dl, "report.pdf", 2 * 1024 * 1024, now - 3600, 0);
        let _dl2_pdf = idx.upsert(vc, 5, dl2, "decoy.pdf", 2 * 1024 * 1024, now - 3600, 0);
        let c_toml = idx.upsert(vc, 6, users, "Cargo.toml", 512, now - 100, 0);

        let d_proj = idx.upsert(vd, 10, FileId::NONE, "My Project", 0, now - 100, EntryFlags::DIR);
        let d_rs = idx.upsert(vd, 11, d_proj, "main.rs", 150 * 1024 * 1024, now - 2 * 86_400, 0);
        let d_toml = idx.upsert(vd, 12, d_proj, "Cargo.toml", 2 * 1024 * 1024, now - 10 * 86_400, 0);
        let d_target = idx.upsert(vd, 13, d_proj, "target", 0, now - 100, EntryFlags::DIR);
        let _d_target_rs = idx.upsert(vd, 14, d_target, "build.rs", 2 * 1024 * 1024, now - 100, 0);
        let d_old_gb = idx.upsert(vd, 15, d_proj, "archive.iso", 2 * 1024 * 1024 * 1024, now - 40 * 86_400, 0);
        let _d_bmp = idx.upsert(vd, 16, d_proj, "shot.bmp", 4096, now - 100, 0);
        let _d_webm = idx.upsert(vd, 17, d_proj, "clip.webm", 4096, now - 100, 0);

        // Drive filter with backslash or forward slash matches only D:\
        let q_d = ParsedQuery::parse("path:\"D:\\\"", FilterPreset::All, false);
        let res_d = execute_query(&idx, &q_d, 100);
        assert!(res_d.hits.iter().any(|h| h.id == d_rs));
        assert!(!res_d.hits.iter().any(|h| h.id == dl_pdf));
        assert!(!res_d.hits.iter().any(|h| h.id == c_toml));

        let q_d_fwd = ParsedQuery::parse("path:\"D:/My Project/\"", FilterPreset::All, false);
        let res_d_fwd = execute_query(&idx, &q_d_fwd, 100);
        assert!(res_d_fwd.hits.iter().any(|h| h.id == d_rs));
        assert!(res_d_fwd.hits.iter().any(|h| h.id == d_proj));

        // Segment-boundary scope_prefix must NOT leak into sibling "Downloads2"
        let q_scope = ParsedQuery::parse("", FilterPreset::All, false)
            .with_scope_prefix(Some("C:\\Users\\Downloads\\"));
        let res_scope = execute_query(&idx, &q_scope, 100);
        assert_eq!(res_scope.total_matched, 2); // Downloads dir + report.pdf
        assert!(res_scope.hits.iter().any(|h| h.id == dl));
        assert!(res_scope.hits.iter().any(|h| h.id == dl_pdf));

        // Mandatory UI filters MUST apply to ALL branches of OR queries
        let q_or_scoped = ParsedQuery::parse_with_exclusions(
            "ext:rs | ext:toml",
            FilterPreset::All,
            false,
            vec!["target".into()],
        )
        .with_required_filters("dm:30d size:>1mb")
        .with_scope_prefix(Some("D:\\"));
        let res_or_scoped = execute_query(&idx, &q_or_scoped, 100);
        assert_eq!(res_or_scoped.total_matched, 2); // d_rs + d_toml (NOT c_toml, NOT d_target_rs!)
        assert!(res_or_scoped.hits.iter().any(|h| h.id == d_rs));
        assert!(res_or_scoped.hits.iter().any(|h| h.id == d_toml));

        // Size filter pills: >100mb and >1gb
        let q_100m = ParsedQuery::parse("", FilterPreset::All, false)
            .with_required_filters("size:>100mb");
        assert_eq!(execute_query(&idx, &q_100m, 100).total_matched, 2); // d_rs + d_old_gb
        let q_1g = ParsedQuery::parse("", FilterPreset::All, false)
            .with_required_filters("size:>1gb");
        let r_1g = execute_query(&idx, &q_1g, 100);
        assert_eq!(r_1g.total_matched, 1);
        assert_eq!(r_1g.hits[0].id, d_old_gb);

        // Date aliases: dm:thisweek, dm:thismonth, dm:1w, dm:1m, dm:1y
        let q_week = ParsedQuery::parse("dm:thisweek file:", FilterPreset::All, false);
        assert!(execute_query(&idx, &q_week, 100).hits.iter().any(|h| h.id == d_rs));
        assert!(!execute_query(&idx, &q_week, 100).hits.iter().any(|h| h.id == d_toml));

        let q_month = ParsedQuery::parse("dm:thismonth file:", FilterPreset::All, false);
        assert!(execute_query(&idx, &q_month, 100).hits.iter().any(|h| h.id == d_toml));
        assert!(!execute_query(&idx, &q_month, 100).hits.iter().any(|h| h.id == d_old_gb));

        // Media preset includes bmp and webm
        let q_media = ParsedQuery::parse("", FilterPreset::Media, false);
        let r_media = execute_query(&idx, &q_media, 100);
        assert_eq!(r_media.total_matched, 2);

        // Exclusions apply with empty or_groups + non-empty required_clauses
        let q_req_excl = ParsedQuery::parse_with_exclusions(
            "",
            FilterPreset::All,
            false,
            vec!["target".into()],
        )
        .with_required_filters("dm:7d size:>1mb")
        .with_scope_prefix(Some("D:\\"));
        let r_req_excl = execute_query(&idx, &q_req_excl, 100);
        assert_eq!(r_req_excl.total_matched, 1);
        assert_eq!(r_req_excl.hits[0].id, d_rs);
    }
}
