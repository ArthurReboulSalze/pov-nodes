//! Préférences gardées d'une ouverture à l'autre (thème, langue) et
//! emplacement du workflow en cours.

use serde::{Deserialize, Serialize};
use std::path::PathBuf;

use crate::theme::ThemeChoice;

#[derive(Serialize, Deserialize, Default)]
pub struct Config {
    pub theme: Option<String>,
    pub lang: Option<String>,
    /// Dossier d'export des versions précédentes : dossier de départ de la
    /// brique Enregistrer.
    pub dest: Option<String>,
}

pub fn config_path() -> PathBuf {
    let dir = std::env::var("APPDATA")
        .map(PathBuf::from)
        .unwrap_or_else(|_| PathBuf::from("."));
    dir.join("IcoTool").join("config.json")
}

/// Workflow en cours, gardé d'une ouverture à l'autre.
pub fn session_path() -> PathBuf {
    config_path().with_file_name("workflow.json")
}

impl Config {
    pub fn load() -> Config {
        std::fs::read_to_string(config_path())
            .ok()
            .and_then(|s| serde_json::from_str(&s).ok())
            .unwrap_or_default()
    }

    pub fn save(&self) {
        if let Ok(dir) = config_path().parent().map(|p| p.to_path_buf()).ok_or(()) {
            let _ = std::fs::create_dir_all(&dir);
            if let Ok(json) = serde_json::to_string_pretty(self) {
                let _ = std::fs::write(config_path(), json);
            }
        }
    }

    pub fn theme(&self) -> Option<ThemeChoice> {
        match self.theme.as_deref() {
            Some("clair") => Some(ThemeChoice::Clair),
            Some("fonce") => Some(ThemeChoice::Fonce),
            _ => None,
        }
    }
}
