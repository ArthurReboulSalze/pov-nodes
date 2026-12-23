//! Préférences gardées d'une ouverture à l'autre (thème, langue) et
//! emplacement du workflow en cours.

use serde::{Deserialize, Serialize};
use std::path::{Path, PathBuf};

use crate::theme::ThemeChoice;

#[derive(Serialize, Deserialize, Default)]
pub struct Config {
    pub theme: Option<String>,
    pub lang: Option<String>,
    /// Dossier d'export des versions précédentes : dossier de départ de la
    /// brique Enregistrer.
    pub dest: Option<String>,
    /// Volet des briques déplié (oui par défaut).
    pub palette: Option<bool>,
    /// Hauteur du volet choisie à la main (absente : ajustée aux rangées).
    pub palette_height: Option<f32>,
    /// Panneau de droite : « auto » (sort au clic, par défaut) ou « fixe ».
    pub panel: Option<String>,
}

/// Dossier des réglages de toutes les applications : le même que celui où le
/// moteur Python range les presets.
fn config_base() -> PathBuf {
    let var = |name: &str| std::env::var_os(name).filter(|v| !v.is_empty()).map(PathBuf::from);
    let base = if cfg!(windows) {
        var("APPDATA")
    } else {
        var("XDG_CONFIG_HOME").or_else(|| var("HOME").map(|h| h.join(".config")))
    };
    base.unwrap_or_else(|| PathBuf::from("."))
}

pub fn config_path() -> PathBuf {
    config_base().join("PovNodes").join("config.json")
}

/// L'application s'appelait Pov'Icon : ses réglages, presets et workflow en
/// cours sont recopiés une fois (les originaux restent en place).
pub fn adopt_old_settings() {
    adopt(&config_base());
}

fn adopt(base: &Path) {
    let (old, new) = (base.join("IcoTool"), base.join("PovNodes"));
    if new.exists() || !old.is_dir() {
        return;
    }
    // recopie à côté puis renommage : jamais de dossier à moitié rempli
    let tmp = base.join(format!("PovNodes.{}.tmp", std::process::id()));
    let done = copy_dir(&old, &tmp).and_then(|()| std::fs::rename(&tmp, &new));
    if done.is_err() {
        let _ = std::fs::remove_dir_all(&tmp);
    }
}

fn copy_dir(from: &Path, to: &Path) -> std::io::Result<()> {
    std::fs::create_dir_all(to)?;
    for entry in std::fs::read_dir(from)? {
        let entry = entry?;
        let target = to.join(entry.file_name());
        if entry.file_type()?.is_dir() {
            copy_dir(&entry.path(), &target)?;
        } else {
            std::fs::copy(entry.path(), target)?;
        }
    }
    Ok(())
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

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn old_settings_are_copied_once() {
        let base = std::env::temp_dir().join(format!("povnodes-adopt-{}", std::process::id()));
        let write = |p: &str, text: &str| {
            let p = base.join(p);
            std::fs::create_dir_all(p.parent().unwrap()).unwrap();
            std::fs::write(p, text).unwrap();
        };
        let read = |p: &str| std::fs::read_to_string(base.join(p)).ok();
        adopt(&base); // rien à reprendre : rien n'est créé
        assert!(!base.join("PovNodes").exists());
        write("IcoTool/config.json", "a");
        write("IcoTool/presets/mien.json", "b");
        adopt(&base);
        assert_eq!(read("PovNodes/config.json").as_deref(), Some("a"));
        assert_eq!(read("PovNodes/presets/mien.json").as_deref(), Some("b"));
        assert_eq!(read("IcoTool/config.json").as_deref(), Some("a"));
        // ensuite, les nouveaux réglages font foi
        write("PovNodes/config.json", "c");
        adopt(&base);
        assert_eq!(read("PovNodes/config.json").as_deref(), Some("c"));
        std::fs::remove_dir_all(&base).unwrap();
    }
}
