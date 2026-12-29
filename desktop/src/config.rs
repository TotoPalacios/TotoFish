use std::env;
use std::fs;
use std::path::PathBuf;

use serde::{Deserialize, Serialize};

pub const STARTING_FEN: &str = "rnbqkbnr/pppppppp/8/8/8/8/PPPPPPPP/RNBQKBNR w KQkq - 0 1";

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum ReviewMode {
    Ultra,
    Fast,
    Strong,
    Exact,
}

impl Default for ReviewMode {
    fn default() -> Self {
        Self::Fast
    }
}

#[derive(Debug, Clone, Copy)]
pub struct ReviewPreset {
    pub depth: u32,
    pub node_limit: Option<u64>,
    pub pass2_depth: u32,
    pub pass2_nodes: u64,
}

impl ReviewMode {
    pub const ALL: [ReviewMode; 4] = [Self::Ultra, Self::Fast, Self::Strong, Self::Exact];

    pub fn as_str(self) -> &'static str {
        match self {
            Self::Ultra => "ultra",
            Self::Fast => "fast",
            Self::Strong => "strong",
            Self::Exact => "exact",
        }
    }

    pub fn label(self) -> &'static str {
        match self {
            Self::Ultra => "Ultra",
            Self::Fast => "Fast",
            Self::Strong => "Strong",
            Self::Exact => "Exact",
        }
    }

    pub fn hint(self) -> &'static str {
        match self {
            Self::Ultra => "d16, 25k nodes (~1s)",
            Self::Fast => "d18, 50k nodes (recommended)",
            Self::Strong => "d22, 180k nodes",
            Self::Exact => "Uncapped exact depth",
        }
    }

    pub fn from_str_lossy(s: &str) -> Self {
        match s.trim().to_ascii_lowercase().as_str() {
            "ultra" => Self::Ultra,
            "strong" => Self::Strong,
            "exact" => Self::Exact,
            _ => Self::Fast,
        }
    }

    pub fn preset(self) -> ReviewPreset {
        match self {
            Self::Ultra => ReviewPreset {
                depth: 16,
                node_limit: Some(25_000),
                pass2_depth: 14,
                pass2_nodes: 20_000,
            },
            Self::Fast => ReviewPreset {
                depth: 18,
                node_limit: Some(50_000),
                pass2_depth: 16,
                pass2_nodes: 30_000,
            },
            Self::Strong => ReviewPreset {
                depth: 22,
                node_limit: Some(180_000),
                pass2_depth: 18,
                pass2_nodes: 50_000,
            },
            Self::Exact => ReviewPreset {
                depth: 22,
                node_limit: None,
                pass2_depth: 18,
                pass2_nodes: 120_000,
            },
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
#[serde(rename_all = "lowercase")]
pub enum BoardTheme {
    #[default]
    Slate,
    Graphite,
    Emerald,
}

impl BoardTheme {
    pub const ALL: [BoardTheme; 3] = [Self::Slate, Self::Graphite, Self::Emerald];

    pub fn as_str(self) -> &'static str {
        match self {
            Self::Slate => "slate",
            Self::Graphite => "graphite",
            Self::Emerald => "emerald",
        }
    }

    pub fn label(self) -> &'static str {
        match self {
            Self::Slate => "Slate (default)",
            Self::Graphite => "Graphite",
            Self::Emerald => "Emerald",
        }
    }

    pub fn from_str_lossy(s: &str) -> Self {
        match s.trim().to_ascii_lowercase().as_str() {
            "graphite" => Self::Graphite,
            "emerald" => Self::Emerald,
            _ => Self::Slate,
        }
    }
}

#[derive(Debug, Clone)]
pub struct AppPaths {
    pub data_dir: PathBuf,
    pub db_path: PathBuf,
    pub bin_dir: PathBuf,
}

impl AppPaths {
    pub fn default_paths() -> Self {
        let data_dir = resolve_data_dir();
        Self {
            db_path: data_dir.join("totofish.db"),
            bin_dir: data_dir.join("bin"),
            data_dir,
        }
    }

    pub fn ensure_dirs(&self) -> std::io::Result<()> {
        fs::create_dir_all(&self.data_dir)?;
        fs::create_dir_all(&self.bin_dir)?;
        Ok(())
    }
}

pub fn resolve_data_dir() -> PathBuf {
    if let Some(override_dir) = env::var_os("TOTOFISH_DATA_DIR")
        .or_else(|| env::var_os("TOTO_FISH_DATA_DIR"))
        .filter(|v| !v.is_empty())
    {
        return PathBuf::from(override_dir);
    }

    #[cfg(target_os = "windows")]
    {
        if let Some(local) = env::var_os("LOCALAPPDATA").filter(|v| !v.is_empty()) {
            return PathBuf::from(local).join("TotoFish");
        }
        if let Some(base) = directories::BaseDirs::new() {
            return base.home_dir().join("AppData").join("Local").join("TotoFish");
        }
    }

    #[cfg(target_os = "macos")]
    {
        if let Some(base) = directories::BaseDirs::new() {
            return base
                .home_dir()
                .join("Library")
                .join("Application Support")
                .join("TotoFish");
        }
    }

    #[cfg(all(not(target_os = "windows"), not(target_os = "macos")))]
    {
        if let Some(xdg) = env::var_os("XDG_DATA_HOME").filter(|v| !v.is_empty()) {
            return PathBuf::from(xdg).join("totofish");
        }
        if let Some(base) = directories::BaseDirs::new() {
            return base.home_dir().join(".local").join("share").join("totofish");
        }
    }

    PathBuf::from(".").join(".totofish")
}

pub fn cpu_count() -> usize {
    std::thread::available_parallelism()
        .map(|n| n.get())
        .unwrap_or(2)
}

pub fn default_threads() -> usize {
    // leave one core free on larger machines so the UI stays responsive
    let cores = cpu_count();
    if cores <= 2 {
        cores
    } else {
        (cores - 1).clamp(2, 12)
    }
}

pub fn default_review_workers() -> usize {
    let cores = cpu_count();
    if cores <= 4 {
        cores.max(1)
    } else {
        (cores - 1).clamp(2, 16)
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct EngineSettings {
    pub stockfish_path: Option<String>,
    pub threads: usize,
    pub review_workers: usize,
    pub review_mode: ReviewMode,
    pub hash_mb: usize,
    pub review_depth: u32,
    pub deep_depth: u32,
    pub deep_multipv: usize,
    pub syzygy_path: Option<String>,
    pub default_chesscom_user: String,
    pub default_lichess_user: String,
    pub llm_enabled: bool,
    pub llm_provider: String,
    pub llm_base_url: String,
    pub llm_model: String,
    pub llm_api_key: Option<String>,
    pub llm_auto_key_moments: bool,
    pub sparring_elo: u32,
    pub sparring_engine_cmd: Option<String>,
    pub board_theme: BoardTheme,
    pub sound_muted: bool,
}

impl Default for EngineSettings {
    fn default() -> Self {
        Self {
            stockfish_path: None,
            threads: default_threads(),
            review_workers: default_review_workers(),
            review_mode: ReviewMode::Fast,
            hash_mb: 256,
            review_depth: 18,
            deep_depth: 26,
            deep_multipv: 3,
            syzygy_path: None,
            default_chesscom_user: "palaci0s".to_string(),
            default_lichess_user: String::new(),
            llm_enabled: false,
            llm_provider: "ollama".to_string(),
            llm_base_url: "http://127.0.0.1:11434".to_string(),
            llm_model: "llama3.2:3b".to_string(),
            llm_api_key: None,
            llm_auto_key_moments: false,
            sparring_elo: 1600,
            sparring_engine_cmd: None,
            board_theme: BoardTheme::Slate,
            sound_muted: false,
        }
    }
}

impl EngineSettings {
    pub fn normalized(mut self) -> Self {
        if self.threads == 0 {
            self.threads = default_threads();
        }
        self.threads = self.threads.clamp(1, 128);
        if self.review_workers == 0 {
            self.review_workers = default_review_workers();
        }
        self.review_workers = self.review_workers.clamp(1, 32);
        self.hash_mb = self.hash_mb.clamp(16, 65_536);
        self.review_depth = self.review_depth.clamp(6, 36);
        self.deep_depth = self.deep_depth.clamp(10, 50);
        self.deep_multipv = self.deep_multipv.clamp(1, 5);
        self.sparring_elo = self.sparring_elo.clamp(1320, 3190);
        self.llm_provider = match self.llm_provider.trim().to_ascii_lowercase().as_str() {
            "openai" => "openai".to_string(),
            _ => "ollama".to_string(),
        };
        self.llm_base_url = self.llm_base_url.trim().trim_end_matches('/').to_string();
        if self.llm_base_url.is_empty() {
            self.llm_base_url = if self.llm_provider == "openai" {
                "https://api.openai.com/v1".to_string()
            } else {
                "http://127.0.0.1:11434".to_string()
            };
        }
        self.stockfish_path = self.stockfish_path.and_then(non_empty);
        self.syzygy_path = self.syzygy_path.and_then(non_empty);
        self.llm_api_key = self.llm_api_key.and_then(non_empty);
        self.sparring_engine_cmd = self.sparring_engine_cmd.and_then(non_empty);
        self
    }

    pub fn from_settings_map(map: &std::collections::HashMap<String, serde_json::Value>) -> Self {
        let mut s = Self::default();
        if let Some(v) = map.get("stockfish_path").and_then(|v| v.as_str()) {
            s.stockfish_path = non_empty(v.to_string());
        }
        if let Some(v) = map.get("threads").and_then(|v| v.as_u64()) {
            s.threads = v as usize;
        }
        if let Some(v) = map.get("review_workers").and_then(|v| v.as_u64()) {
            s.review_workers = v as usize;
        }
        if let Some(v) = map.get("review_mode").and_then(|v| v.as_str()) {
            s.review_mode = ReviewMode::from_str_lossy(v);
        }
        if let Some(v) = map.get("hash_mb").and_then(|v| v.as_u64()) {
            s.hash_mb = v as usize;
        }
        if let Some(v) = map.get("review_depth").and_then(|v| v.as_u64()) {
            s.review_depth = v as u32;
        }
        if let Some(v) = map.get("deep_depth").and_then(|v| v.as_u64()) {
            s.deep_depth = v as u32;
        }
        if let Some(v) = map.get("deep_multipv").and_then(|v| v.as_u64()) {
            s.deep_multipv = v as usize;
        }
        if let Some(v) = map.get("syzygy_path").and_then(|v| v.as_str()) {
            s.syzygy_path = non_empty(v.to_string());
        }
        if let Some(v) = map.get("default_chesscom_user").and_then(|v| v.as_str()) {
            s.default_chesscom_user = v.to_string();
        }
        if let Some(v) = map.get("default_lichess_user").and_then(|v| v.as_str()) {
            s.default_lichess_user = v.to_string();
        }
        if let Some(v) = map.get("llm_enabled").and_then(|v| v.as_bool()) {
            s.llm_enabled = v;
        }
        if let Some(v) = map.get("llm_provider").and_then(|v| v.as_str()) {
            s.llm_provider = v.to_string();
        }
        if let Some(v) = map.get("llm_base_url").and_then(|v| v.as_str()) {
            s.llm_base_url = v.to_string();
        }
        if let Some(v) = map.get("llm_model").and_then(|v| v.as_str()) {
            s.llm_model = v.to_string();
        }
        if let Some(v) = map.get("llm_api_key").and_then(|v| v.as_str()) {
            s.llm_api_key = non_empty(v.to_string());
        }
        if let Some(v) = map.get("llm_auto_key_moments").and_then(|v| v.as_bool()) {
            s.llm_auto_key_moments = v;
        }
        if let Some(v) = map.get("sparring_elo").and_then(|v| v.as_u64()) {
            s.sparring_elo = v as u32;
        }
        if let Some(v) = map.get("sparring_engine_cmd").and_then(|v| v.as_str()) {
            s.sparring_engine_cmd = non_empty(v.to_string());
        }
        if let Some(v) = map.get("board_theme").and_then(|v| v.as_str()) {
            s.board_theme = BoardTheme::from_str_lossy(v);
        }
        if let Some(v) = map.get("sound_muted").and_then(|v| v.as_bool()) {
            s.sound_muted = v;
        }
        s.normalized()
    }

    pub fn to_settings_map(&self) -> std::collections::HashMap<String, serde_json::Value> {
        let mut map = std::collections::HashMap::new();
        map.insert("stockfish_path".into(), serde_json::json!(self.stockfish_path));
        map.insert("threads".into(), serde_json::json!(self.threads));
        map.insert("review_workers".into(), serde_json::json!(self.review_workers));
        map.insert("review_mode".into(), serde_json::json!(self.review_mode.as_str()));
        map.insert("hash_mb".into(), serde_json::json!(self.hash_mb));
        map.insert("review_depth".into(), serde_json::json!(self.review_depth));
        map.insert("deep_depth".into(), serde_json::json!(self.deep_depth));
        map.insert("deep_multipv".into(), serde_json::json!(self.deep_multipv));
        map.insert("syzygy_path".into(), serde_json::json!(self.syzygy_path));
        map.insert("default_chesscom_user".into(), serde_json::json!(self.default_chesscom_user));
        map.insert("default_lichess_user".into(), serde_json::json!(self.default_lichess_user));
        map.insert("llm_enabled".into(), serde_json::json!(self.llm_enabled));
        map.insert("llm_provider".into(), serde_json::json!(self.llm_provider));
        map.insert("llm_base_url".into(), serde_json::json!(self.llm_base_url));
        map.insert("llm_model".into(), serde_json::json!(self.llm_model));
        map.insert("llm_api_key".into(), serde_json::json!(self.llm_api_key));
        map.insert("llm_auto_key_moments".into(), serde_json::json!(self.llm_auto_key_moments));
        map.insert("sparring_elo".into(), serde_json::json!(self.sparring_elo));
        map.insert("sparring_engine_cmd".into(), serde_json::json!(self.sparring_engine_cmd));
        map.insert("board_theme".into(), serde_json::json!(self.board_theme.as_str()));
        map.insert("sound_muted".into(), serde_json::json!(self.sound_muted));
        map
    }
}

fn non_empty(s: String) -> Option<String> {
    let trimmed = s.trim();
    if trimmed.is_empty() {
        None
    } else {
        Some(trimmed.to_string())
    }
}
