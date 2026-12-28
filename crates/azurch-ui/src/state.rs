use azurch_core::index::ResolvedEntry;
use azurch_core::query::{FilterPreset, SortColumn, SortDirection};
use std::fs::File;
use std::io::Read;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Page {
    Search,
    LargestFiles,
    RecentToday,
    Pinned,
    Settings,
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
    pub folder_scope: Option<String>,
    pub sort_col: SortColumn,
    pub sort_dir: SortDirection,
}

impl Default for SearchTab {
    fn default() -> Self {
        Self {
            title: "All Files".to_string(),
            query: String::new(),
            preset: FilterPreset::All,
            folder_scope: None,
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

pub fn icon_for_entry(entry: &ResolvedEntry) -> &'static str {
    if entry.is_dir {
        return "folder";
    }
    match entry.extension.to_ascii_lowercase().as_str() {
        "rs" | "ts" | "tsx" | "js" | "jsx" | "py" | "go" | "c" | "cpp" | "h" | "hpp" | "cs"
        | "java" | "kt" | "swift" | "zig" | "toml" | "json" | "yaml" | "yml" | "sql" | "sh"
        | "ps1" | "html" | "css" => "file-code",
        "md" | "txt" | "pdf" | "doc" | "docx" | "rtf" | "csv" => "file-text",
        "zip" | "7z" | "tar" | "gz" | "xz" | "zst" | "rar" => "archive",
        "png" | "jpg" | "jpeg" | "svg" | "webp" | "mp4" | "mkv" | "mov" | "gif" | "bmp" => "image",
        _ => "file",
    }
}

pub fn is_image_ext(ext: &str) -> bool {
    matches!(
        ext.to_ascii_lowercase().as_str(),
        "png" | "jpg" | "jpeg" | "webp" | "gif" | "bmp"
    )
}

pub fn read_text_preview(path: &str) -> Option<String> {
    let mut f = File::open(path).ok()?;
    let mut buf = vec![0u8; 8192];
    let n = f.read(&mut buf).ok()?;
    buf.truncate(n);
    if buf.contains(&0) {
        return None;
    }
    let text = String::from_utf8_lossy(&buf);
    let lines: Vec<&str> = text.lines().take(60).collect();
    Some(lines.join("\n"))
}
