use serde::{Deserialize, Serialize};
use std::collections::HashMap;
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
pub enum BackdropMode {
    Solid,
    Mica,
    Acrylic,
}

impl BackdropMode {
    pub const ALL: [Self; 3] = [Self::Solid, Self::Mica, Self::Acrylic];

    pub fn label(self) -> &'static str {
        match self {
            Self::Solid => "Solid",
            Self::Mica => "Mica",
            Self::Acrylic => "Acrylic",
        }
    }

    pub fn dwm_code(self) -> u32 {
        match self {
            Self::Solid => 0,
            Self::Mica => 1,
            Self::Acrylic => 2,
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
            Self::Compact => 24.0,
            Self::Default => 28.0,
            Self::Relaxed => 36.0,
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(default)]
pub struct AzurchSettings {
    pub theme: ThemeKind,
    pub backdrop: BackdropMode,
    pub use_system_accent: bool,
    pub close_to_tray: bool,
    pub sidebar_collapsed: bool,
    pub onboarding_done: bool,
    pub auto_check_updates: bool,
    pub last_update_check: i64,
    pub density: RowDensity,
    /// UI zoom percent (80..=140), applied via `window.set_rem_size`.
    pub ui_scale: u32,
    pub show_preview: bool,
    pub preview_width: f32,
    pub case_sensitive: bool,
    pub exclude_noisy: bool,
    pub exclude_patterns: Vec<String>,
    pub max_results: usize,
    pub recent_queries: Vec<String>,
    pub pinned_paths: Vec<String>,
    pub frecency: HashMap<String, u32>,
    pub custom_roots: Vec<String>,
}

impl Default for AzurchSettings {
    fn default() -> Self {
        Self {
            theme: ThemeKind::AzureDark,
            backdrop: BackdropMode::Mica,
            use_system_accent: false,
            close_to_tray: true,
            sidebar_collapsed: false,
            onboarding_done: false,
            auto_check_updates: true,
            last_update_check: 0,
            density: RowDensity::Default,
            ui_scale: 100,
            show_preview: true,
            preview_width: 360.0,
            case_sensitive: false,
            exclude_noisy: true,
            exclude_patterns: vec![
                "node_modules".into(),
                ".git".into(),
                "target".into(),
                "$Recycle.Bin".into(),
            ],
            max_results: 5000,
            recent_queries: Vec::new(),
            pinned_paths: Vec::new(),
            frecency: HashMap::new(),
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
        use std::io::Write;
        use std::sync::atomic::{AtomicU64, Ordering};
        static SAVE_SEQ: AtomicU64 = AtomicU64::new(0);

        let path = Self::config_path();
        if let Some(parent) = path.parent() {
            let _ = std::fs::create_dir_all(parent);
        }
        let Ok(json) = serde_json::to_string_pretty(self) else {
            return;
        };
        let seq = SAVE_SEQ.fetch_add(1, Ordering::Relaxed);
        let tmp = path.with_file_name(format!("settings.json.{}.{seq}.tmp", std::process::id()));
        let write_ok = std::fs::File::create(&tmp).and_then(|mut f| {
            f.write_all(json.as_bytes())?;
            f.sync_all()
        });
        if write_ok.is_ok() {
            if std::fs::rename(&tmp, &path).is_err() {
                let _ = std::fs::remove_file(&tmp);
            }
        } else {
            let _ = std::fs::remove_file(&tmp);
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

    pub fn toggle_pin(&mut self, path: &str) -> bool {
        if let Some(pos) = self.pinned_paths.iter().position(|p| p == path) {
            self.pinned_paths.remove(pos);
            false
        } else {
            self.pinned_paths.insert(0, path.to_string());
            true
        }
    }

    pub fn is_pinned(&self, path: &str) -> bool {
        self.pinned_paths.iter().any(|p| p == path)
    }

    pub fn bump_frecency(&mut self, path: &str) {
        let entry = self.frecency.entry(path.to_string()).or_insert(0);
        *entry = entry.saturating_add(1);
        if self.frecency.len() > 2000 {
            self.frecency.retain(|k, v| *v > 1 || k == path);
            if self.frecency.len() > 2000 {
                // If still over budget, drop lowest-count entries other than the just-bumped path.
                let mut pairs: Vec<(String, u32)> = self
                    .frecency
                    .iter()
                    .filter(|(k, _)| k.as_str() != path)
                    .map(|(k, &v)| (k.clone(), v))
                    .collect();
                pairs.sort_by_key(|(_, v)| *v);
                let to_drop = self.frecency.len().saturating_sub(2000);
                for (k, _) in pairs.into_iter().take(to_drop) {
                    self.frecency.remove(&k);
                }
            }
        }
    }
}
