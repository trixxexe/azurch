use serde::{Deserialize, Serialize};
use std::collections::HashMap;
use std::path::Path;

/// Compact 32-bit index into `FileIndex::entries`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub struct FileId(pub u32);

impl FileId {
    pub const NONE: Self = Self(u32::MAX);

    #[inline]
    pub fn is_none(self) -> bool {
        self.0 == u32::MAX
    }
}

/// Metadata for a single volume / root being indexed (e.g., `C:\` or `/home/user`).
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct VolumeInfo {
    pub id: u16,
    pub root_path: String,
    pub label: String,
    pub is_ntfs: bool,
    pub usn_journal_id: u64,
    pub next_usn: i64,
    pub entry_count: usize,
}

/// Bitflags for `FileEntry` to keep struct size minimal (~32 bytes).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct EntryFlags(pub u8);

impl EntryFlags {
    pub const DIR: u8 = 1 << 0;
    pub const HIDDEN: u8 = 1 << 1;
    pub const SYSTEM: u8 = 1 << 2;
    pub const DELETED: u8 = 1 << 3;

    #[inline]
    pub fn is_dir(self) -> bool {
        self.0 & Self::DIR != 0
    }
    #[inline]
    pub fn is_hidden(self) -> bool {
        self.0 & Self::HIDDEN != 0
    }
    #[inline]
    pub fn is_system(self) -> bool {
        self.0 & Self::SYSTEM != 0
    }
    #[inline]
    pub fn is_deleted(self) -> bool {
        self.0 & Self::DELETED != 0
    }
}

/// Compact, cache-friendly file/folder record.
#[derive(Debug, Clone, Copy, Serialize, Deserialize)]
pub struct FileEntry {
    pub parent: FileId,
    pub frn: u64,
    pub size: u64,
    pub modified_secs: i64,
    pub name_offset: u32,
    pub name_len: u16,
    /// Byte offset from `name_offset` to the extension (after '.'), or `u16::MAX` if none.
    pub ext_offset: u16,
    pub volume_idx: u16,
    pub flags: EntryFlags,
}

/// Resolved view of a file entry for UI display and search results.
#[derive(Debug, Clone)]
pub struct ResolvedEntry {
    pub id: FileId,
    pub name: String,
    pub full_path: String,
    pub parent_path: String,
    pub extension: String,
    pub size: u64,
    pub modified_secs: i64,
    pub is_dir: bool,
    pub is_hidden: bool,
    pub volume_idx: u16,
    pub frn: u64,
}

/// In-memory arena-backed file index.
///
/// Stores millions of entries with zero per-file heap allocations.
#[derive(Debug, Default, Serialize, Deserialize)]
pub struct FileIndex {
    pub volumes: Vec<VolumeInfo>,
    pub entries: Vec<FileEntry>,
    pub names_arena: String,
    /// Maps `(volume_idx, frn)` -> `FileId` for O(1) USN Journal updates & parent linking.
    pub frn_map: HashMap<(u16, u64), FileId>,
    pub active_count: usize,
    pub deleted_count: usize,
}

impl FileIndex {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn with_capacity(estimated_files: usize) -> Self {
        Self {
            volumes: Vec::new(),
            entries: Vec::with_capacity(estimated_files),
            names_arena: String::with_capacity(estimated_files * 24),
            frn_map: HashMap::with_capacity(estimated_files),
            active_count: 0,
            deleted_count: 0,
        }
    }

    pub fn add_volume(&mut self, root_path: String, label: String, is_ntfs: bool) -> u16 {
        if let Some(existing) = self
            .volumes
            .iter_mut()
            .find(|v| v.root_path.eq_ignore_ascii_case(&root_path))
        {
            existing.label = label;
            existing.is_ntfs = is_ntfs;
            return existing.id;
        }
        let id = u16::try_from(self.volumes.len()).expect("Azurch volume limit (u16::MAX) exceeded");
        self.volumes.push(VolumeInfo {
            id,
            root_path,
            label,
            is_ntfs,
            usn_journal_id: 0,
            next_usn: 0,
            entry_count: 0,
        });
        id
    }

    #[inline]
    pub fn entry_name(&self, entry: &FileEntry) -> &str {
        let start = entry.name_offset as usize;
        let end = start + entry.name_len as usize;
        &self.names_arena[start..end]
    }

    #[inline]
    pub fn entry_ext(&self, entry: &FileEntry) -> &str {
        if entry.ext_offset == u16::MAX {
            return "";
        }
        let start = entry.name_offset as usize + entry.ext_offset as usize;
        let end = entry.name_offset as usize + entry.name_len as usize;
        &self.names_arena[start..end]
    }

    fn push_name(&mut self, name: &str, is_dir: bool) -> (u32, u16, u16) {
        if self.names_arena.len() + name.len() > u32::MAX as usize {
            self.compact_arena();
        }
        let offset =
            u32::try_from(self.names_arena.len()).expect("Azurch names arena limit (4 GB) exceeded");
        let max_len = name.floor_char_boundary(u16::MAX as usize);
        let safe_name = &name[..max_len];
        self.names_arena.push_str(safe_name);
        let len = safe_name.len() as u16;

        let ext_offset = if is_dir {
            u16::MAX
        } else if let Some(dot_pos) = safe_name.rfind('.') {
            if dot_pos > 0 && dot_pos + 1 < safe_name.len() && dot_pos + 1 < u16::MAX as usize {
                (dot_pos + 1) as u16
            } else {
                u16::MAX
            }
        } else {
            u16::MAX
        };

        (offset, len, ext_offset)
    }

    /// Rebuilds `names_arena` keeping only live (non-deleted) entries' names to reclaim space
    /// left behind by repeated renames and deletions.
    pub fn compact_arena(&mut self) {
        let mut new_arena = String::with_capacity(self.active_count.saturating_mul(24));
        for entry in &mut self.entries {
            if entry.flags.is_deleted() {
                entry.name_offset = 0;
                entry.name_len = 0;
                entry.ext_offset = u16::MAX;
                continue;
            }
            let start = entry.name_offset as usize;
            let end = start + entry.name_len as usize;
            let name = &self.names_arena[start..end];
            let new_offset = u32::try_from(new_arena.len())
                .expect("Azurch names arena limit (4 GB) exceeded after compaction");
            new_arena.push_str(name);
            entry.name_offset = new_offset;
        }
        self.names_arena = new_arena;
    }

    /// Inserts or updates a file entry by `(volume_idx, frn)`.
    #[allow(clippy::too_many_arguments)]
    pub fn upsert(
        &mut self,
        volume_idx: u16,
        frn: u64,
        parent: FileId,
        name: &str,
        size: u64,
        modified_secs: i64,
        flags: u8,
    ) -> FileId {
        self.upsert_inner(volume_idx, frn, parent, name, size, modified_secs, flags, false)
    }

    /// Inserts or updates a file entry while preserving existing `size` and `modified_secs`
    /// if the entry already exists (used for NTFS USN rename/create events that lack stats).
    #[allow(clippy::too_many_arguments)]
    pub fn upsert_preserving_stats(
        &mut self,
        volume_idx: u16,
        frn: u64,
        parent: FileId,
        name: &str,
        size: u64,
        modified_secs: i64,
        flags: u8,
    ) -> FileId {
        self.upsert_inner(volume_idx, frn, parent, name, size, modified_secs, flags, true)
    }

    #[allow(clippy::too_many_arguments)]
    fn upsert_inner(
        &mut self,
        volume_idx: u16,
        frn: u64,
        parent: FileId,
        name: &str,
        size: u64,
        modified_secs: i64,
        flags: u8,
        preserve_stats: bool,
    ) -> FileId {
        let is_dir = (flags & EntryFlags::DIR) != 0;

        if let Some(&existing_id) = self.frn_map.get(&(volume_idx, frn)) {
            let existing = &self.entries[existing_id.0 as usize];
            let was_deleted = existing.flags.is_deleted();
            let same_name = self.entry_name(existing) == name;
            let keep_size = if preserve_stats && !was_deleted && size == 0 {
                existing.size
            } else {
                size
            };
            let keep_mtime = if preserve_stats && !was_deleted && modified_secs == 0 {
                existing.modified_secs
            } else {
                modified_secs
            };

            let (name_offset, name_len, ext_offset) = if same_name {
                (existing.name_offset, existing.name_len, existing.ext_offset)
            } else {
                self.push_name(name, is_dir)
            };

            let entry = &mut self.entries[existing_id.0 as usize];
            entry.parent = parent;
            entry.size = keep_size;
            entry.modified_secs = keep_mtime;
            entry.name_offset = name_offset;
            entry.name_len = name_len;
            entry.ext_offset = ext_offset;
            entry.flags = EntryFlags(flags & !EntryFlags::DELETED);

            if was_deleted {
                self.deleted_count = self.deleted_count.saturating_sub(1);
                self.active_count += 1;
                if let Some(vol) = self.volumes.get_mut(volume_idx as usize) {
                    vol.entry_count += 1;
                }
            }
            return existing_id;
        }

        let (name_offset, name_len, ext_offset) = self.push_name(name, is_dir);
        let id = FileId(
            u32::try_from(self.entries.len()).expect("Azurch entry limit (u32::MAX) exceeded"),
        );
        self.entries.push(FileEntry {
            parent,
            frn,
            size,
            modified_secs,
            name_offset,
            name_len,
            ext_offset,
            volume_idx,
            flags: EntryFlags(flags & !EntryFlags::DELETED),
        });
        self.frn_map.insert((volume_idx, frn), id);
        self.active_count += 1;
        if let Some(vol) = self.volumes.get_mut(volume_idx as usize) {
            vol.entry_count += 1;
        }
        id
    }

    pub fn mark_deleted(&mut self, volume_idx: u16, frn: u64) -> bool {
        if let Some(&id) = self.frn_map.get(&(volume_idx, frn)) {
            return self.mark_deleted_by_id(id);
        }
        false
    }

    pub fn mark_deleted_by_id(&mut self, id: FileId) -> bool {
        if let Some(entry) = self.entries.get_mut(id.0 as usize)
            && !entry.flags.is_deleted()
        {
            let volume_idx = entry.volume_idx;
            entry.flags.0 |= EntryFlags::DELETED;
            self.active_count = self.active_count.saturating_sub(1);
            self.deleted_count += 1;
            if let Some(vol) = self.volumes.get_mut(volume_idx as usize) {
                vol.entry_count = vol.entry_count.saturating_sub(1);
            }
            return true;
        }
        false
    }

    /// Marks an entry and all active descendants on the same volume as deleted.
    /// Useful when a directory is renamed or removed on non-NTFS filesystems where
    /// child FRNs are path-hashed.
    pub fn mark_subtree_deleted(&mut self, volume_idx: u16, root_frn: u64) -> usize {
        let Some(&root_id) = self.frn_map.get(&(volume_idx, root_frn)) else {
            return 0;
        };
        let is_dir = self
            .entries
            .get(root_id.0 as usize)
            .is_some_and(|e| e.flags.is_dir());
        let mut count = usize::from(self.mark_deleted_by_id(root_id));
        if !is_dir {
            return count;
        }
        let mut to_delete = Vec::new();
        for (idx, entry) in self.entries.iter().enumerate() {
            if entry.volume_idx != volume_idx || entry.flags.is_deleted() {
                continue;
            }
            let mut cur = entry.parent;
            let mut guard = 0usize;
            while !cur.is_none() && (cur.0 as usize) < self.entries.len() && guard < 128 {
                if cur == root_id {
                    to_delete.push(FileId(idx as u32));
                    break;
                }
                let parent_entry = &self.entries[cur.0 as usize];
                if parent_entry.parent == cur {
                    break;
                }
                cur = parent_entry.parent;
                guard += 1;
            }
        }
        for id in to_delete {
            if self.mark_deleted_by_id(id) {
                count += 1;
            }
        }
        count
    }

    /// Reconstructs the full path by walking parent pointers up to the volume root.
    pub fn resolve_path(&self, id: FileId) -> String {
        if id.is_none() || (id.0 as usize) >= self.entries.len() {
            return String::new();
        }

        let mut parts: Vec<&str> = Vec::with_capacity(8);
        let mut current = id;
        let mut volume_idx = 0u16;
        let mut guard = 0usize;

        while !current.is_none() && (current.0 as usize) < self.entries.len() && guard < 128 {
            let entry = &self.entries[current.0 as usize];
            volume_idx = entry.volume_idx;
            let name = self.entry_name(entry);
            if !name.is_empty() {
                parts.push(name);
            }
            if entry.parent == current {
                break;
            }
            current = entry.parent;
            guard += 1;
        }

        let root = self
            .volumes
            .get(volume_idx as usize)
            .map(|v| v.root_path.as_str())
            .unwrap_or("");

        let sep = if root.contains('\\') { '\\' } else { '/' };
        let total_len = root.len() + parts.iter().map(|p| p.len() + 1).sum::<usize>();
        let mut out = String::with_capacity(total_len);
        out.push_str(root.trim_end_matches(['/', '\\']));

        for part in parts.iter().rev() {
            if !out.ends_with(sep) {
                out.push(sep);
            }
            out.push_str(part);
        }

        if out.is_empty() && !root.is_empty() {
            out.push_str(root);
        }
        out
    }

    #[inline]
    fn write_normalized_path_lower(&self, id: FileId, scratch: &mut String) -> bool {
        if id.is_none() || (id.0 as usize) >= self.entries.len() {
            return false;
        }
        scratch.clear();
        let mut parts: [FileId; 128] = [FileId::NONE; 128];
        let mut depth = 0usize;
        let mut current = id;
        let mut volume_idx = 0u16;

        while !current.is_none() && (current.0 as usize) < self.entries.len() && depth < parts.len()
        {
            let entry = &self.entries[current.0 as usize];
            volume_idx = entry.volume_idx;
            parts[depth] = current;
            depth += 1;
            if entry.parent == current {
                break;
            }
            current = entry.parent;
        }

        let root = self
            .volumes
            .get(volume_idx as usize)
            .map(|v| v.root_path.as_str())
            .unwrap_or("");
        let trimmed_root = root.trim_end_matches(['/', '\\']);
        for ch in trimmed_root.chars() {
            scratch.push(if ch == '\\' {
                '/'
            } else {
                ch.to_ascii_lowercase()
            });
        }
        for &part_id in parts[..depth].iter().rev() {
            let name = self.entry_name(&self.entries[part_id.0 as usize]);
            if name.is_empty() {
                continue;
            }
            if !scratch.ends_with('/') {
                scratch.push('/');
            }
            for ch in name.chars() {
                scratch.push(if ch == '\\' {
                    '/'
                } else {
                    ch.to_ascii_lowercase()
                });
            }
        }
        if scratch.is_empty() && !root.is_empty() {
            for ch in root.chars() {
                scratch.push(if ch == '\\' {
                    '/'
                } else {
                    ch.to_ascii_lowercase()
                });
            }
        }
        true
    }

    /// Checks whether the resolved path of `id` contains `needle_lower` (ASCII case-insensitive,
    /// normalizing `\` and `/` separators) reusing `scratch` to avoid per-entry heap allocations.
    #[inline]
    pub fn path_contains_lower(&self, id: FileId, needle_lower: &str, scratch: &mut String) -> bool {
        if !self.write_normalized_path_lower(id, scratch) {
            return false;
        }
        if needle_lower.contains('\\') {
            let norm = needle_lower.replace('\\', "/");
            scratch.contains(&norm)
        } else {
            scratch.contains(needle_lower)
        }
    }

    /// Checks whether the resolved path of `id` equals or lies inside `prefix_lower_slash`
    /// on a path-segment boundary (e.g. `c:/users/a/docs` matches `c:/users/a/docs/file.txt`
    /// but NOT `c:/users/a/docs2/file.txt`).
    #[inline]
    pub fn path_has_prefix_lower(
        &self,
        id: FileId,
        prefix_lower_slash: &str,
        scratch: &mut String,
    ) -> bool {
        if !self.write_normalized_path_lower(id, scratch) {
            return false;
        }
        if scratch == prefix_lower_slash {
            return true;
        }
        if !scratch.starts_with(prefix_lower_slash) {
            return false;
        }
        prefix_lower_slash.ends_with('/')
            || scratch.as_bytes().get(prefix_lower_slash.len()) == Some(&b'/')
    }

    /// Allocation-free check whether this entry or any ancestor directory name
    /// matches one of the lowercase exclusion needles.
    #[inline]
    pub fn is_excluded(&self, id: FileId, exclusions_lower: &[String]) -> bool {
        if exclusions_lower.is_empty() {
            return false;
        }
        let mut current = id;
        let mut guard = 0usize;
        while !current.is_none() && (current.0 as usize) < self.entries.len() && guard < 128 {
            let entry = &self.entries[current.0 as usize];
            let name = self.entry_name(entry);
            for ex in exclusions_lower {
                if name.eq_ignore_ascii_case(ex) {
                    return true;
                }
            }
            if entry.parent == current {
                break;
            }
            current = entry.parent;
            guard += 1;
        }
        false
    }

    pub fn resolve(&self, id: FileId) -> Option<ResolvedEntry> {
        let entry = self.entries.get(id.0 as usize)?;
        if entry.flags.is_deleted() {
            return None;
        }
        let name = self.entry_name(entry).to_string();
        let full_path = self.resolve_path(id);
        let parent_path = Path::new(&full_path)
            .parent()
            .map(|p| p.to_string_lossy().into_owned())
            .unwrap_or_default();
        let extension = self.entry_ext(entry).to_string();

        Some(ResolvedEntry {
            id,
            name,
            full_path,
            parent_path,
            extension,
            size: entry.size,
            modified_secs: entry.modified_secs,
            is_dir: entry.flags.is_dir(),
            is_hidden: entry.flags.is_hidden(),
            volume_idx: entry.volume_idx,
            frn: entry.frn,
        })
    }

    /// Estimated RAM footprint in bytes.
    pub fn estimated_memory_bytes(&self) -> usize {
        self.entries.capacity() * std::mem::size_of::<FileEntry>()
            + self.names_arena.capacity()
            + self.frn_map.capacity() * (std::mem::size_of::<(u16, u64, FileId)>() + 8)
    }
}

/// Helper to compute a deterministic 64-bit FRN for non-NTFS paths.
#[inline]
pub fn hash_path_frn(path: &str) -> u64 {
    // FNV-1a 64-bit hash
    let mut hash: u64 = 0xcbf29ce484222325;
    for &b in path.as_bytes() {
        hash ^= b as u64;
        hash = hash.wrapping_mul(0x100000001b3);
    }
    hash
}
