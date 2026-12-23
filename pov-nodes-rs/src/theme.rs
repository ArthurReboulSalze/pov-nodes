//! Thème clair / foncé : choix commutable et mémorisé.

use eframe::egui;

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum ThemeChoice {
    Clair,
    Fonce,
}

impl ThemeChoice {
    /// Nom enregistré dans les réglages.
    pub fn code(self) -> &'static str {
        match self {
            ThemeChoice::Clair => "clair",
            ThemeChoice::Fonce => "fonce",
        }
    }

    pub fn apply(self, ctx: &egui::Context) {
        ctx.set_theme(match self {
            ThemeChoice::Clair => egui::ThemePreference::Light,
            ThemeChoice::Fonce => egui::ThemePreference::Dark,
        });
    }
}
