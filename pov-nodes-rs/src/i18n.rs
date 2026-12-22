//! Traductions de l'interface : français, anglais, espagnol, italien.
//!
//! Chaque langue est une table statique de fragments ; les messages avec
//! valeurs sont composés côté appelant (préfixe/suffixe) pour éviter les
//! gabarits dynamiques.

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Lang {
    Fr,
    En,
    Es,
    It,
}

impl Lang {
    pub const ALL: [Lang; 4] = [Lang::Fr, Lang::En, Lang::Es, Lang::It];

    pub fn from_code(code: &str) -> Option<Lang> {
        match code {
            "fr" => Some(Lang::Fr),
            "en" => Some(Lang::En),
            "es" => Some(Lang::Es),
            "it" => Some(Lang::It),
            _ => None,
        }
    }

    pub fn code(self) -> &'static str {
        match self {
            Lang::Fr => "fr",
            Lang::En => "en",
            Lang::Es => "es",
            Lang::It => "it",
        }
    }

    pub fn display(self) -> &'static str {
        match self {
            Lang::Fr => "🇫🇷 Français",
            Lang::En => "🇬🇧 English",
            Lang::Es => "🇪🇸 Español",
            Lang::It => "🇮🇹 Italiano",
        }
    }
}

pub struct S {
    pub title: &'static str,
    pub model_ben3: &'static str,
    pub model_birefnet: &'static str,
    pub model_isnet: &'static str,
    pub model_u2net: &'static str,
    pub py_checking: &'static str,
    pub py_installing: &'static str,
    pub py_missing_pre: &'static str,
    pub btn_install_pre: &'static str,
    pub btn_install_post: &'static str,
    pub theme_to_dark: &'static str,
    pub theme_to_light: &'static str,
}

pub const FR: S = S {
    title: "Pov'Nodes",
    model_ben3: "BEN3 (recommandé)",
    model_birefnet: "BiRefNet général",
    model_isnet: "ISNet général",
    model_u2net: "U2-Net (léger)",
    py_checking: "Vérification du moteur Python…",
    py_installing: "Installation des dépendances (pip) en cours — ça peut prendre quelques minutes…",
    py_missing_pre: "Dépendance moteur manquante :\n",
    btn_install_pre: "Installer via pip (",
    btn_install_post: ")",
    theme_to_dark: "🌙 Foncé — passer en clair",
    theme_to_light: "☀ Clair — passer en foncé",
};

pub const EN: S = S {
    title: "Pov'Nodes",
    model_ben3: "BEN3 (recommended)",
    model_birefnet: "BiRefNet general",
    model_isnet: "ISNet general",
    model_u2net: "U2-Net (light)",
    py_checking: "Checking the Python engine…",
    py_installing: "Installing dependencies (pip) — this may take a few minutes…",
    py_missing_pre: "Missing engine dependency:\n",
    btn_install_pre: "Install via pip (",
    btn_install_post: ")",
    theme_to_dark: "🌙 Dark — switch to light",
    theme_to_light: "☀ Light — switch to dark",
};

pub const ES: S = S {
    title: "Pov'Nodes",
    model_ben3: "BEN3 (recomendado)",
    model_birefnet: "BiRefNet general",
    model_isnet: "ISNet general",
    model_u2net: "U2-Net (ligero)",
    py_checking: "Comprobando el motor Python…",
    py_installing: "Instalando dependencias (pip) — puede tardar unos minutos…",
    py_missing_pre: "Falta una dependencia del motor:\n",
    btn_install_pre: "Instalar vía pip (",
    btn_install_post: ")",
    theme_to_dark: "🌙 Oscuro — cambiar a claro",
    theme_to_light: "☀ Claro — cambiar a oscuro",
};

pub const IT: S = S {
    title: "Pov'Nodes",
    model_ben3: "BEN3 (consigliato)",
    model_birefnet: "BiRefNet generale",
    model_isnet: "ISNet generale",
    model_u2net: "U2-Net (leggero)",
    py_checking: "Verifica del motore Python…",
    py_installing: "Installazione delle dipendenze (pip) — può richiedere alcuni minuti…",
    py_missing_pre: "Dipendenza del motore mancante:\n",
    btn_install_pre: "Installa via pip (",
    btn_install_post: ")",
    theme_to_dark: "🌙 Scuro — passa a chiaro",
    theme_to_light: "☀ Chiaro — passa a scuro",
};

pub fn strings(lang: Lang) -> &'static S {
    match lang {
        Lang::Fr => &FR,
        Lang::En => &EN,
        Lang::Es => &ES,
        Lang::It => &IT,
    }
}

/// Libellé d'un modèle IA dans la langue courante.
pub fn model_label<'a>(s: &'a S, id: &'a str) -> &'a str {
    match id {
        "ben3" => s.model_ben3,
        "birefnet-general" => s.model_birefnet,
        "isnet-general-use" => s.model_isnet,
        "u2net" => s.model_u2net,
        other => other,
    }
}
