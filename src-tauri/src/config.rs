use pliw_hop_core::generate_pin;
use serde::{Deserialize, Serialize};
use std::collections::HashMap;
use std::fs;
use std::path::{Path, PathBuf};
use uuid::Uuid;

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct PersistedConfig {
    pub device_id: String,
    pub active_pin: String,
    pub require_pin: bool,
    pub last_connected_pin: Option<String>,
    pub swap_cmd_ctrl: bool,
    pub peer_positions: HashMap<String, (f32, f32)>,
    pub trusted_peers: Vec<String>,
}

impl Default for PersistedConfig {
    fn default() -> Self {
        Self {
            device_id: format!("pliw-hop-{}", Uuid::new_v4()),
            active_pin: generate_pin(),
            require_pin: true,
            last_connected_pin: None,
            swap_cmd_ctrl: true,
            peer_positions: HashMap::new(),
            trusted_peers: Vec::new(),
        }
    }
}

pub fn load_config(path: &Path) -> PersistedConfig {
    if let Ok(raw) = fs::read_to_string(path) {
        if let Ok(cfg) = serde_json::from_str::<PersistedConfig>(&raw) {
            if !cfg.device_id.is_empty() {
                return cfg;
            }
        }
    }
    let cfg = PersistedConfig::default();
    let _ = save_config(path, &cfg);
    cfg
}

pub fn save_config(path: &Path, cfg: &PersistedConfig) -> Result<(), String> {
    if let Some(parent) = path.parent() {
        fs::create_dir_all(parent).map_err(|e| e.to_string())?;
    }
    let json = serde_json::to_string_pretty(cfg).map_err(|e| e.to_string())?;
    fs::write(path, json).map_err(|e| e.to_string())
}

pub fn fallback_config_path() -> PathBuf {
    let base = std::env::var("HOME")
        .or_else(|_| std::env::var("APPDATA"))
        .map(PathBuf::from)
        .unwrap_or_else(|_| std::env::temp_dir());
    base.join(".pliw-hop").join("settings.json")
}
