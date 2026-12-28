use crate::index::FileId;
use memchr::memmem;
use memmap2::Mmap;
use rayon::prelude::*;
use std::fs::File;
use std::path::Path;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::time::Instant;

#[derive(Debug, Clone)]
pub struct ContentMatch {
    pub file_id: FileId,
    pub path: String,
    pub line_number: usize,
    pub line_preview: String,
    pub match_start: usize,
    pub match_end: usize,
}

#[derive(Debug, Clone)]
pub struct ContentSearchResult {
    pub matches: Vec<ContentMatch>,
    pub files_scanned: usize,
    pub elapsed_ms: u64,
}

const MAX_SCAN_FILE_BYTES: u64 = 32 * 1024 * 1024; // 32 MB safety cap per file
const BINARY_CHECK_BYTES: usize = 4096;

/// Searches file contents in parallel using `rayon` + `memmap2` + SIMD `memchr::memmem`.
pub fn search_file_contents(
    candidates: &[(FileId, String, u64)],
    needle: &str,
    max_total_matches: usize,
    max_matches_per_file: usize,
) -> ContentSearchResult {
    let start = Instant::now();
    if needle.is_empty() || candidates.is_empty() {
        return ContentSearchResult {
            matches: Vec::new(),
            files_scanned: 0,
            elapsed_ms: 0,
        };
    }

    let needle_lower = needle.to_ascii_lowercase();
    let needle_bytes = needle_lower.as_bytes();
    let found_total = AtomicUsize::new(0);
    let scanned = AtomicUsize::new(0);

    let per_file_matches: Vec<Vec<ContentMatch>> = candidates
        .par_iter()
        .filter_map(|(file_id, path, size)| {
            if found_total.load(Ordering::Relaxed) >= max_total_matches {
                return None;
            }
            if *size > MAX_SCAN_FILE_BYTES {
                return None;
            }
            scanned.fetch_add(1, Ordering::Relaxed);
            let hits = scan_single_file(*file_id, path, needle_bytes, max_matches_per_file);
            if hits.is_empty() {
                None
            } else {
                found_total.fetch_add(hits.len(), Ordering::Relaxed);
                Some(hits)
            }
        })
        .collect();

    let mut matches: Vec<ContentMatch> = per_file_matches.into_iter().flatten().collect();
    if matches.len() > max_total_matches {
        matches.truncate(max_total_matches);
    }

    ContentSearchResult {
        matches,
        files_scanned: scanned.load(Ordering::Relaxed),
        elapsed_ms: start.elapsed().as_millis() as u64,
    }
}

fn scan_single_file(
    file_id: FileId,
    path: &str,
    needle_lower: &[u8],
    max_matches: usize,
) -> Vec<ContentMatch> {
    use std::io::Read;

    let p = Path::new(path);
    let Ok(mut file) = File::open(p) else {
        return Vec::new();
    };
    let Ok(meta) = file.metadata() else {
        return Vec::new();
    };
    let len = meta.len();
    if len == 0 || len > MAX_SCAN_FILE_BYTES {
        return Vec::new();
    }

    // Use mmap for larger files, direct read from the open handle for small files.
    let owned_buf;
    let mmap_guard;
    let bytes: &[u8] = if len >= 16 * 1024 {
        let Ok(mmap) = (unsafe { Mmap::map(&file) }) else {
            return Vec::new();
        };
        mmap_guard = mmap;
        &mmap_guard[..]
    } else {
        let mut buf = Vec::with_capacity(len as usize);
        if file.read_to_end(&mut buf).is_err() {
            return Vec::new();
        }
        owned_buf = buf;
        &owned_buf[..]
    };

    // Fast binary file heuristic: null byte in first 4KB.
    let probe = &bytes[..bytes.len().min(BINARY_CHECK_BYTES)];
    if memchr::memchr(0, probe).is_some() {
        return Vec::new();
    }

    // Case-insensitive line-by-line scan using SIMD memmem on lowercased chunks.
    let finder = memmem::Finder::new(needle_lower);
    let mut results = Vec::new();
    let mut line_num = 1usize;
    let mut offset = 0usize;

    while offset < bytes.len() && results.len() < max_matches {
        let rel_nl = memchr::memchr(b'\n', &bytes[offset..]);
        let line_end = match rel_nl {
            Some(pos) => offset + pos,
            None => bytes.len(),
        };
        let line_bytes = &bytes[offset..line_end];

        if line_bytes.len() >= needle_lower.len() && line_bytes.len() <= 8192 {
            let line_str = String::from_utf8_lossy(line_bytes);
            let untrimmed = line_str.trim_end_matches('\r');
            let preview = untrimmed.trim();
            let preview_low = preview.to_ascii_lowercase();
            let (target_col, target_end, source_str) =
                if let Some(col) = finder.find(preview_low.as_bytes()) {
                    (col, col + needle_lower.len(), preview)
                } else {
                    let full_low = untrimmed.to_ascii_lowercase();
                    let Some(col) = finder.find(full_low.as_bytes()) else {
                        offset = line_end + 1;
                        line_num += 1;
                        continue;
                    };
                    (col, col + needle_lower.len(), untrimmed)
                };

            let max_preview = 220usize;
            let (clipped, match_start, match_end) = if source_str.len() > max_preview {
                // Center the preview window around the match when possible.
                let desired_start = target_col.saturating_sub(max_preview / 3);
                let win_start = source_str.floor_char_boundary(desired_start);
                let win_end = source_str.floor_char_boundary((win_start + max_preview).min(source_str.len()));
                let slice = &source_str[win_start..win_end];
                let prefix = if win_start > 0 { "..." } else { "" };
                let suffix = if win_end < source_str.len() { "..." } else { "" };
                let adj_start = target_col.saturating_sub(win_start) + prefix.len();
                let adj_end = target_end
                    .saturating_sub(win_start)
                    .min(slice.len())
                    + prefix.len();
                (
                    format!("{prefix}{slice}{suffix}"),
                    adj_start.min(prefix.len() + slice.len()),
                    adj_end.min(prefix.len() + slice.len()),
                )
            } else {
                (
                    source_str.to_string(),
                    target_col.min(source_str.len()),
                    target_end.min(source_str.len()),
                )
            };

            results.push(ContentMatch {
                file_id,
                path: path.to_string(),
                line_number: line_num,
                line_preview: clipped,
                match_start,
                match_end,
            });
        }

        offset = line_end + 1;
        line_num += 1;
    }

    results
}
