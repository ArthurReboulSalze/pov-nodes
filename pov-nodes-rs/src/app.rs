//! Fenêtre : moteur Python, barre du bas (retours, langue, thème) et vue
//! nodale. Toute l'édition vit dans `flow`.

use std::path::PathBuf;
use std::sync::mpsc::{Receiver, Sender};
use std::time::Duration;

use base64::Engine as _;
use eframe::egui;
use egui::Color32;
use image::RgbaImage;
use serde_json::json;

use crate::engine::{self, Engine, PyMsg};
use crate::flow::{self, t, Demand, FlowView};
use crate::i18n::{self, Lang};
use crate::state::{session_path, Config};
use crate::theme::ThemeChoice;

#[derive(Clone, Copy, PartialEq)]
enum PyState {
    Checking,
    Ok,
    Missing,
    Installing,
}

pub struct PovNodesApp {
    flow: FlowView,
    /// Disposition telle qu'elle est enregistrée.
    layout_saved: Layout,
    engine: Option<Engine>,
    theme: ThemeChoice,
    lang: Lang,
    python_state: PyState,
    python_error: Option<String>,
    py_rx: Receiver<PyMsg>,
    py_tx: Sender<PyMsg>,
}

/// Ce qui se règle à la main dans la vue et se retrouve à la réouverture :
/// volet déplié, sa hauteur, panneau de droite automatique.
type Layout = (bool, Option<f32>, bool);

fn layout(flow: &FlowView) -> Layout {
    (flow.palette_open, flow.palette_height, flow.panel_auto)
}

/// Workflow d'une première ouverture : image déjà détourée -> icône + PNG.
fn default_workflow(dir: &str) -> serde_json::Value {
    json!({"version": 2, "nodes": {
        "load": {"type": "load", "params": {"paths": []}},
        "crop": {"type": "crop", "params": {"mode": "auto"}, "in": "load"},
        "icon": {"type": "save_icon", "in": "crop",
                 "params": {"formats": ["ico"], "dir": dir}},
        "save": {"type": "save", "in": "crop", "params": {"dir": dir}},
    }})
}

impl PovNodesApp {
    pub fn new(cc: &eframe::CreationContext<'_>) -> Self {
        let config = Config::load();
        let theme = config.theme().unwrap_or(ThemeChoice::Fonce);
        theme.apply(&cc.egui_ctx);
        let lang = config
            .lang
            .as_deref()
            .and_then(Lang::from_code)
            .unwrap_or(Lang::Fr);

        // vérification Python + dépendances en tâche de fond ; le moteur ne
        // sera lancé que si tout est présent (sinon bouton d'installation)
        let (py_tx, py_rx) = std::sync::mpsc::channel();
        engine::cleanup_orphans(); // tue les serveurs restés d'une session passée
        engine::spawn_check(py_tx.clone());

        // le dossier d'export choisi avec les versions précédentes reste
        // celui des fichiers écrits
        let start = default_workflow(config.dest.as_deref().unwrap_or(""));
        let mut flow = FlowView::new(Some(session_path()), start);
        flow.palette_open = config.palette.unwrap_or(true);
        flow.palette_height = config.palette_height.filter(|h| h.is_finite());
        flow.panel_auto = config.panel.as_deref() != Some("fixe");
        PovNodesApp {
            layout_saved: layout(&flow),
            flow,
            engine: None,
            theme,
            lang,
            python_state: PyState::Checking,
            python_error: None,
            py_rx,
            py_tx,
        }
    }

    // ------------------------------------------------------------ moteur

    /// Résultats asynchrones : vérification / installation des dépendances.
    fn poll_python(&mut self) {
        while let Ok(msg) = self.py_rx.try_recv() {
            match msg {
                PyMsg::Checked(Ok(())) | PyMsg::Installed(Ok(())) => {
                    self.python_state = PyState::Ok;
                    self.python_error = None;
                }
                PyMsg::Checked(Err(e)) | PyMsg::Installed(Err(e)) => {
                    self.python_error = Some(e);
                    self.python_state = PyState::Missing;
                }
            }
        }
    }

    /// Lance le moteur dès que Python est prêt, et le relance s'il meurt :
    /// la vue redemande alors ce qui lui manque.
    fn keep_engine(&mut self) {
        match self.engine.as_mut().map(Engine::alive) {
            Some(true) => {}
            Some(false) => {
                self.engine = None;
                self.flow.engine_restarted(self.lang);
            }
            None if self.python_state == PyState::Ok => match Engine::spawn() {
                Ok(e) => self.engine = Some(e),
                Err(err) => {
                    self.python_error = Some(format!("moteur : {err}"));
                    self.python_state = PyState::Missing;
                }
            },
            None => {}
        }
    }

    fn poll_engine(&mut self, ctx: &egui::Context) {
        let Some(engine) = self.engine.as_ref() else { return };
        let lines: Vec<String> = engine.rx.try_iter().collect();
        for line in lines {
            // bruit natif non-JSON : ignoré
            if let Ok(v) = serde_json::from_str::<serde_json::Value>(&line) {
                self.flow.handle(ctx, self.lang, &v);
            }
        }
    }

    // ---------------------------------------------------------- affichage

    /// État de Python et de ses dépendances, avec le bouton d'installation.
    fn python_notice(&mut self, ui: &mut egui::Ui) {
        let s = i18n::strings(self.lang);
        match self.python_state {
            PyState::Ok => {}
            PyState::Checking => {
                ui.label(s.py_checking);
            }
            PyState::Installing => {
                ui.label(s.py_installing);
            }
            PyState::Missing => {
                let err = self.python_error.clone().unwrap_or_default();
                if let Some(message) = err.strip_prefix("PYTHON:") {
                    ui.colored_label(Color32::from_rgb(235, 120, 90), message);
                    return;
                }
                let orange = Color32::from_rgb(235, 170, 90);
                ui.colored_label(orange, format!("{}{err}", s.py_missing_pre));
                let label = format!(
                    "{}{}{}",
                    s.btn_install_pre,
                    engine::PYTHON_DEPS.join(" "),
                    s.btn_install_post
                );
                if ui.button(label).clicked() {
                    self.python_state = PyState::Installing;
                    engine::spawn_install(self.py_tx.clone());
                }
            }
        }
    }

    /// Barre du bas : dernier retour de la vue, et état du workflow.
    fn status_bar(&mut self, ui: &mut egui::Ui) {
        egui::Panel::bottom("status").show(ui, |ui| {
            ui.add_space(4.0);
            ui.horizontal(|ui| {
                // court dans la barre, détail au survol
                let say = |ui: &mut egui::Ui, (note, detail, color): &(String, Option<String>, Color32)| {
                    let resp = ui.label(egui::RichText::new(note).color(*color).strong());
                    if let Some(detail) = detail {
                        resp.on_hover_text(detail.clone());
                    }
                };
                ui.set_min_height(ui.spacing().interact_size.y);
                if let Some(note) = self.flow.note.as_ref() {
                    say(ui, note);
                }
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    if let Some(status) = self.flow.status(self.lang) {
                        say(ui, &status);
                    }
                });
            });
            ui.add_space(4.0);
        });
    }

    /// Panneau d'options : langue, thème, panneau de réglages, mode d'emploi.
    fn options(&mut self, ctx: &egui::Context) {
        if !self.flow.options_open {
            return;
        }
        let lang = self.lang;
        let (before_lang, before_theme) = (self.lang, self.theme);
        let modal = egui::Modal::new(egui::Id::unique("options")).show(ctx, |ui| {
            ui.set_width(400.0);
            ui.heading(t(lang, "options"));
            ui.add_space(8.0);
            ui.strong(t(lang, "language"));
            ui.horizontal_wrapped(|ui| {
                for l in Lang::ALL {
                    ui.selectable_value(&mut self.lang, l, l.display());
                }
            });
            ui.add_space(8.0);
            ui.strong(t(lang, "theme"));
            ui.horizontal(|ui| {
                ui.selectable_value(&mut self.theme, ThemeChoice::Fonce, t(lang, "dark"));
                ui.selectable_value(&mut self.theme, ThemeChoice::Clair, t(lang, "light"));
            });
            ui.add_space(8.0);
            ui.strong(t(lang, "side_panel"));
            ui.radio_value(&mut self.flow.panel_auto, true, t(lang, "panel_auto"));
            ui.radio_value(&mut self.flow.panel_auto, false, t(lang, "panel_fixed"));
            ui.add_space(12.0);
            ui.strong(t(lang, "how_to"));
            flow::help(ui, lang);
            ui.add_space(8.0);
            ui.button(t(lang, "close")).clicked()
        });
        if modal.inner || modal.should_close() {
            self.flow.options_open = false;
        }
        if (self.lang, self.theme) == (before_lang, before_theme) {
            return;
        }
        self.theme.apply(ctx);
        let title = i18n::strings(self.lang).title.to_string();
        ctx.send_viewport_cmd(egui::ViewportCommand::Title(title));
        let mut config = Config::load();
        config.lang = Some(self.lang.code().into());
        config.theme = Some(self.theme.code().into());
        config.save();
    }
}

impl eframe::App for PovNodesApp {
    fn ui(&mut self, ui: &mut egui::Ui, _frame: &mut eframe::Frame) {
        let ctx = ui.ctx().clone();
        self.poll_python();
        self.keep_engine();
        self.poll_engine(&ctx);

        // fichiers glissés dans la fenêtre : ils deviennent la source
        let dropped: Vec<PathBuf> = ctx.input(|i| {
            i.raw
                .dropped_files
                .iter()
                .map(|f| f.path().to_path_buf())
                .collect()
        });
        if !dropped.is_empty() {
            let at = ctx.input(|i| i.pointer.latest_pos());
            self.flow.drop_files(self.lang, &dropped, at);
        }

        let requests = self.flow.poll(self.engine.is_some());
        if let Some(engine) = self.engine.as_ref() {
            for r in &requests {
                engine.send(r);
            }
        }

        self.status_bar(ui);
        self.options(&ctx);
        let python_ok = self.python_state == PyState::Ok;
        if !python_ok && !self.flow.ready() {
            // rien à montrer tant que le moteur n'a pas donné ses briques
            egui::CentralPanel::default().show(ui, |ui| self.python_notice(ui));
        } else {
            if !python_ok {
                egui::Panel::top("python").show(ui, |ui| self.python_notice(ui));
            }
            for demand in self.flow.ui(ui, self.lang) {
                match demand {
                    Demand::RestartEngine => {
                        self.engine = None; // Drop : tue le serveur, relancé ensuite
                        self.flow.engine_restarted(self.lang);
                    }
                }
            }
        }
        let now = layout(&self.flow);
        if now != self.layout_saved && !ctx.input(|i| i.pointer.any_down()) {
            self.layout_saved = now;
            let mut config = Config::load();
            config.palette = Some(now.0);
            config.palette_height = now.1;
            config.panel = Some(if now.2 { "auto" } else { "fixe" }.into());
            config.save();
        }
        ctx.request_repaint_after(Duration::from_millis(100));
    }

    fn on_exit(&mut self) {
        self.flow.save_session();
    }
}

// ------------------------------------------------------------------ images

pub fn make_texture(ctx: &egui::Context, name: &str, img: &RgbaImage) -> egui::TextureHandle {
    let (w, h) = (img.width() as usize, img.height() as usize);
    let color = egui::ColorImage::from_rgba_unmultiplied([w, h], img.as_raw());
    ctx.load_texture(name, color, egui::TextureOptions::LINEAR)
}

/// PNG base64 -> image RGBA.
pub fn decode_rgba(b64: &str) -> Result<RgbaImage, String> {
    let bytes = base64::engine::general_purpose::STANDARD
        .decode(b64)
        .map_err(|e| e.to_string())?;
    image::load_from_memory(&bytes)
        .map(|d| d.to_rgba8())
        .map_err(|e| e.to_string())
}
