use serde::{Deserialize, Serialize};
use std::path::PathBuf;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum ThemeKind {
    AzureDark,
    Obsidian,
    Nord,
    FluentLight,
}

impl ThemeKind {
    pub const ALL: [Self; 4] = [
        Self::AzureDark,
        Self::Obsidian,
        Self::Nord,
        Self::FluentLight,
    ];

    pub fn label(self) -> &'static str {
        match self {
            Self::AzureDark => "Azure Dark",
            Self::Obsidian => "Obsidian",
            Self::Nord => "Nord Slate",
            Self::FluentLight => "Fluent Light",
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum RowDensity {
    Compact,
    Default,
    Relaxed,
}

impl RowDensity {
    pub const ALL: [Self; 3] = [Self::Compact, Self::Default, Self::Relaxed];

    pub fn label(self) -> &'static str {
        match self {
            Self::Compact => "Compact",
            Self::Default => "Default",
            Self::Relaxed => "Relaxed",
        }
    }

    pub fn row_height_px(self) -> f32 {
        match self {
            Self::Compact => 26.0,
            Self::Default => 30.0,
            Self::Relaxed => 36.0,
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(default)]
pub struct AzurchSettings {
    pub theme: ThemeKind,
    pub density: RowDensity,
    /// UI zoom percent (80..=150), applied via `window.set_content_zoom`.
    pub ui_scale: u32,
    pub show_preview: bool,
    pub preview_width: f32,
    pub case_sensitive: bool,
    pub max_results: usize,
    pub recent_queries: Vec<String>,
    pub custom_roots: Vec<String>,
}

impl Default for AzurchSettings {
    fn default() -> Self {
        Self {
            theme: ThemeKind::AzureDark,
            density: RowDensity::Default,
            ui_scale: 100,
            show_preview: true,
            preview_width: 380.0,
            case_sensitive: false,
            max_results: 5000,
            recent_queries: Vec::new(),
            custom_roots: Vec::new(),
        }
    }
}

impl AzurchSettings {
    pub fn config_path() -> PathBuf {
        let base = dirs::config_dir()
            .or_else(dirs::data_local_dir)
            .unwrap_or_else(|| PathBuf::from("."));
        base.join("Azurch").join("settings.json")
    }

    pub fn load() -> Self {
        let path = Self::config_path();
        let Ok(raw) = std::fs::read_to_string(&path) else {
            return Self::default();
        };
        serde_json::from_str(&raw).unwrap_or_default()
    }

    pub fn save(&self) {
        let path = Self::config_path();
        if let Some(parent) = path.parent() {
            let _ = std::fs::create_dir_all(parent);
        }
        if let Ok(json) = serde_json::to_string_pretty(self) {
            let _ = std::fs::write(path, json);
        }
    }

    pub fn push_recent_query(&mut self, query: &str) {
        let q = query.trim();
        if q.len() < 2 {
            return;
        }
        self.recent_queries.retain(|existing| existing != q);
        self.recent_queries.insert(0, q.to_string());
        self.recent_queries.truncate(12);
    }
}
