//! Préférences persistantes (fichier JSON dans le dossier de configuration de l'utilisateur).

use serde::{Deserialize, Serialize};
use std::path::{Path, PathBuf};

const MAX_RECENT: usize = 8;

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(default)]
pub struct Settings {
    /// Projets récents (le plus récent en premier).
    pub recent: Vec<PathBuf>,
    pub analyze_model: String,
    pub analyze_language: String,
    pub analyze_gpu: bool,
    pub analyze_align: bool,
    pub analyze_cuts: bool,
    pub analyze_speakers: bool,
    pub analyze_isolate: bool,
    pub export_burned: bool,
    pub export_band: bool,
    /// Cadence d'export (images/s) ; 0 = celle de la source.
    pub export_fps: f64,
    pub export_without_voices: bool,
    pub export_dir: Option<PathBuf>,
    pub volume: f32,
}

impl Default for Settings {
    fn default() -> Self {
        Settings {
            recent: Vec::new(),
            analyze_model: "large-v3-turbo".into(),
            analyze_language: "fr".into(),
            analyze_gpu: true,
            analyze_align: true,
            analyze_cuts: true,
            analyze_speakers: true,
            analyze_isolate: false,
            export_burned: true,
            export_band: true,
            export_fps: 60.0,
            export_without_voices: false,
            export_dir: None,
            volume: 1.0,
        }
    }
}

pub fn config_dir() -> PathBuf {
    dirs::config_dir().unwrap_or_else(std::env::temp_dir).join("RythmoCreate")
}

/// Copie de secours du projet en cours (restaurable au prochain lancement).
pub fn autosave_path() -> PathBuf {
    config_dir().join("autosave.rythmo.json")
}

impl Settings {
    fn path() -> PathBuf {
        config_dir().join("settings.json")
    }

    pub fn load() -> Settings {
        std::fs::read_to_string(Self::path()).ok().and_then(|s| serde_json::from_str(&s).ok()).unwrap_or_default()
    }

    pub fn save(&self) {
        let _ = std::fs::create_dir_all(config_dir());
        if let Ok(s) = serde_json::to_string_pretty(self) {
            let _ = std::fs::write(Self::path(), s);
        }
    }

    pub fn add_recent(&mut self, path: &Path) {
        let p = path.canonicalize().unwrap_or_else(|_| path.to_path_buf());
        self.recent.retain(|r| r != &p);
        self.recent.insert(0, p);
        self.recent.truncate(MAX_RECENT);
    }
}
