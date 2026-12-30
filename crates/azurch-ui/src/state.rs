use azurch_core::index::ResolvedEntry;
use azurch_core::query::{FilterPreset, SortColumn, SortDirection};
use std::fs::File;
use std::io::Read;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Page {
    Search,
    Files,
    LargestFiles,
    RecentToday,
    Pinned,
    Settings,
}

#[derive(Debug, Clone)]
pub struct FileClipboard {
    pub paths: Vec<String>,
    pub is_cut: bool,
}

#[derive(Debug, Clone)]
pub enum FileOpModalKind {
    NewFolder,
    NewFile,
    Rename {
        target_path: String,
        orig_name: String,
    },
    BulkRename {
        targets: Vec<(String, String)>, // (full_path, orig_name)
    },
}

/// Computes the renamed filename for a Bulk Rename rule.
pub fn apply_bulk_rename_rule(
    orig: &str,
    find: &str,
    replace: &str,
    prefix: &str,
    suffix: &str,
    seq_idx: Option<usize>,
) -> String {
    let p = std::path::Path::new(orig);
    let stem = p
        .file_stem()
        .map(|s| s.to_string_lossy().into_owned())
        .unwrap_or_else(|| orig.to_string());
    let ext = p.extension().map(|e| e.to_string_lossy().into_owned());

    let mut new_stem = if !find.is_empty() {
        stem.replace(find, replace)
    } else {
        stem
    };
    if !prefix.is_empty() {
        new_stem = format!("{prefix}{new_stem}");
    }
    if !suffix.is_empty() {
        new_stem.push_str(suffix);
    }
    if let Some(n) = seq_idx {
        new_stem = format!("{new_stem}_{n:02}");
    }
    match ext {
        Some(e) if !e.is_empty() => format!("{new_stem}.{e}"),
        _ => new_stem,
    }
}

#[derive(Debug, Clone)]
pub struct ToastMessage {
    pub text: String,
    pub is_error: bool,
    pub expires_at: std::time::Instant,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum DateFilter {
    Any,
    Today,
    ThisWeek,
    ThisMonth,
}

impl DateFilter {
    pub const ALL: [Self; 4] = [Self::Any, Self::Today, Self::ThisWeek, Self::ThisMonth];

    pub fn label(self) -> &'static str {
        match self {
            Self::Any => "Any",
            Self::Today => "Today",
            Self::ThisWeek => "7d",
            Self::ThisMonth => "30d",
        }
    }

    pub fn query_token(self) -> Option<&'static str> {
        match self {
            Self::Any => None,
            Self::Today => Some("dm:today"),
            Self::ThisWeek => Some("dm:7d"),
            Self::ThisMonth => Some("dm:30d"),
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SizeFilter {
    Any,
    Gt1Mb,
    Gt100Mb,
    Gt1Gb,
}

impl SizeFilter {
    pub const ALL: [Self; 4] = [Self::Any, Self::Gt1Mb, Self::Gt100Mb, Self::Gt1Gb];

    pub fn label(self) -> &'static str {
        match self {
            Self::Any => "Any",
            Self::Gt1Mb => ">1MB",
            Self::Gt100Mb => ">100MB",
            Self::Gt1Gb => ">1GB",
        }
    }

    pub fn query_token(self) -> Option<&'static str> {
        match self {
            Self::Any => None,
            Self::Gt1Mb => Some("size:>1mb"),
            Self::Gt100Mb => Some("size:>100mb"),
            Self::Gt1Gb => Some("size:>1gb"),
        }
    }
}

#[derive(Debug, Clone)]
pub enum UndoAction {
    Rename {
        old_path: String,
        new_path: String,
    },
    Move {
        old_parent: String,
        new_path: String,
    },
}

#[derive(Debug, Clone)]
pub struct UpdateInfo {
    pub tag: String,
    pub html_url: String,
}

#[derive(Debug, Clone)]
pub struct QuickAccessItem {
    pub label: &'static str,
    pub icon: &'static str,
    pub path: String,
}

#[derive(Debug, Clone)]
pub struct ContextMenuState {
    pub x: f32,
    pub y: f32,
    pub path: String,
    pub name: String,
    pub parent_path: String,
    pub is_dir: bool,
    pub from_fm: bool,
}

#[derive(Debug, Clone)]
pub struct DriveStat {
    pub root: String,
    pub free_bytes: u64,
    pub total_bytes: u64,
}

pub struct FmPane {
    pub current_dir: String,
    pub entries: Vec<azurch_core::file_ops::DirEntryInfo>,
    pub selected_idx: Option<usize>,
    pub selected_set: std::collections::BTreeSet<usize>,
    pub selection_anchor: Option<usize>,
    pub history_back: Vec<String>,
    pub history_fwd: Vec<String>,
    pub show_hidden: bool,
    pub sort_col: SortColumn,
    pub sort_dir: SortDirection,
    pub load_gen: u64,
    pub error: Option<String>,
    pub scroll: gpui_kit::UniformListScrollHandle,
}

impl FmPane {
    pub fn new(initial_dir: String) -> Self {
        Self {
            current_dir: initial_dir,
            entries: Vec::new(),
            selected_idx: None,
            selected_set: std::collections::BTreeSet::new(),
            selection_anchor: None,
            history_back: Vec::new(),
            history_fwd: Vec::new(),
            show_hidden: false,
            sort_col: SortColumn::Name,
            sort_dir: SortDirection::Asc,
            load_gen: 0,
            error: None,
            scroll: gpui_kit::UniformListScrollHandle::new(),
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ViewMode {
    List,
    MediaGrid,
}

#[derive(Clone)]
pub struct SearchTab {
    pub title: String,
    pub query: String,
    pub preset: FilterPreset,
    pub date_filter: DateFilter,
    pub size_filter: SizeFilter,
    pub folder_scope: Option<String>,
    pub drive_filter: Option<String>,
    pub sort_col: SortColumn,
    pub sort_dir: SortDirection,
}

impl Default for SearchTab {
    fn default() -> Self {
        Self {
            title: "All Files".to_string(),
            query: String::new(),
            preset: FilterPreset::All,
            date_filter: DateFilter::Any,
            size_filter: SizeFilter::Any,
            folder_scope: None,
            drive_filter: None,
            sort_col: SortColumn::Relevance,
            sort_dir: SortDirection::Desc,
        }
    }
}

pub struct ResultRow {
    pub entry: ResolvedEntry,
    pub match_ranges: Vec<(usize, usize)>,
}

pub const SYNTAX_HINTS: [(&str, &str); 9] = [
    ("ext:rs;toml", "Extensions"),
    ("size:>10mb", "Size"),
    ("dm:today", "24h"),
    ("dm:7d", "7 days"),
    ("path:src", "Parent path"),
    ("content:\"TODO\"", "Content"),
    ("~mainrs", "Fuzzy"),
    ("folder:", "Folders"),
    ("!/target/", "Exclude"),
];

pub fn icon_for_name_ext(is_dir: bool, ext: &str) -> &'static str {
    if is_dir {
        return "folder";
    }
    match ext.to_ascii_lowercase().as_str() {
        "rs" | "ts" | "tsx" | "js" | "jsx" | "py" | "go" | "c" | "cpp" | "h" | "hpp" | "cs"
        | "java" | "kt" | "swift" | "zig" | "toml" | "json" | "yaml" | "yml" | "sql" | "sh"
        | "ps1" | "html" | "css" => "file-code",
        "csv" | "xlsx" | "xls" | "ods" => "file-spreadsheet",
        "md" | "txt" | "pdf" | "doc" | "docx" | "rtf" => "file-text",
        "zip" | "7z" | "tar" | "gz" | "xz" | "zst" | "rar" => "archive",
        "png" | "jpg" | "jpeg" | "svg" | "webp" | "gif" | "bmp" | "ico" => "image",
        "mp4" | "mkv" | "mov" | "avi" | "webm" | "wmv" => "video",
        "mp3" | "wav" | "flac" | "ogg" | "m4a" | "aac" => "music",
        "exe" | "msi" | "appx" | "msix" | "dll" | "bat" | "cmd" => "box",
        _ => "file",
    }
}

pub fn icon_for_entry(entry: &ResolvedEntry) -> &'static str {
    icon_for_name_ext(entry.is_dir, &entry.extension)
}

pub fn is_image_ext(ext: &str) -> bool {
    matches!(
        ext.to_ascii_lowercase().as_str(),
        "png" | "jpg" | "jpeg" | "webp" | "gif" | "bmp"
    )
}

pub fn read_text_preview(path: &str) -> Option<String> {
    let mut f = File::open(path).ok()?;
    let mut buf = vec![0u8; 16 * 1024];
    let n = f.read(&mut buf).ok()?;
    buf.truncate(n);
    if buf.is_empty() {
        return Some("(empty file)".to_string());
    }
    if buf.contains(&0) {
        // Hex + ASCII dump fallback (first 512 bytes)
        let slice = &buf[..buf.len().min(512)];
        let mut out = String::with_capacity(slice.len() * 4);
        for (i, chunk) in slice.chunks(16).enumerate() {
            out.push_str(&format!("{:04X}  ", i * 16));
            for j in 0..16 {
                if let Some(b) = chunk.get(j) {
                    out.push_str(&format!("{b:02X} "));
                } else {
                    out.push_str("   ");
                }
                if j == 7 {
                    out.push(' ');
                }
            }
            out.push_str(" |");
            for &b in chunk {
                let ch = if (0x20..=0x7E).contains(&b) {
                    b as char
                } else {
                    '.'
                };
                out.push(ch);
            }
            out.push_str("|\n");
        }
        return Some(out);
    }
    let text = String::from_utf8_lossy(&buf);
    let numbered: Vec<String> = text
        .lines()
        .take(120)
        .enumerate()
        .map(|(i, line)| format!("{:>3} │ {}", i + 1, line))
        .collect();
    Some(numbered.join("\n"))
}
