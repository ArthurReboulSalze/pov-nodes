//! Thème clair / foncé : choix commutable et mémorisé.

use eframe::egui;

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum ThemeChoice {
    Clair,
    Fonce,
}

impl ThemeChoice {
    pub fn toggle(self) -> Self {
        match self {
            ThemeChoice::Clair => ThemeChoice::Fonce,
            ThemeChoice::Fonce => ThemeChoice::Clair,
        }
    }

    pub fn apply(self, ctx: &egui::Context) {
        ctx.set_theme(match self {
            ThemeChoice::Clair => egui::ThemePreference::Light,
            ThemeChoice::Fonce => egui::ThemePreference::Dark,
        });
    }
}
