//! Interface principale : aperçus, détourage, recadrage, export, thème.

use std::collections::HashSet;
use std::path::PathBuf;
use std::time::{Duration, Instant};

use base64::Engine as _;
use eframe::egui;
use egui::{Color32, Pos2, Rect, Sense, Stroke, StrokeKind, Vec2};
use image::RgbaImage;

use crate::engine::{self, Engine, PyMsg};
use crate::i18n::{self, Lang};
use crate::ico;
use crate::state::{Config, Params, BASE_SIZES, MODEL_IDS};
use crate::theme::ThemeChoice;

const ICO_SIZES: &[u32] = &[16, 24, 32, 48, 64, 128, 256];
const HICOLOR_SIZES: &[u32] = &[16, 22, 24, 32, 36, 48, 64, 72, 96, 128, 192, 256, 512];
const DEBOUNCE: Duration = Duration::from_millis(200);
const DIM_ALPHA: u8 = 110;
const ZONE_COLOR: Color32 = Color32::from_rgb(255, 212, 0);

#[derive(Clone, Copy, Debug, PartialEq)]
struct CropDrag {
    anchor: [i32; 2],
    cur: [i32; 2],
}

impl CropDrag {
    fn rect(&self) -> [i32; 4] {
        [
            self.cur[0].min(self.anchor[0]),
            self.cur[1].min(self.anchor[1]),
            self.cur[0].max(self.anchor[0]),
            self.cur[1].max(self.anchor[1]),
        ]
    }
}

/// Événements produits par le dessin de l'aperçu original.
#[derive(Default)]
struct PreviewEvents {
    pipette: Option<[i32; 2]>,
    drag: Option<CropDrag>,
    drag_done: Option<[i32; 4]>,
}

/// Statut d'une image dans la file de traitement.
#[derive(Clone, PartialEq)]
enum JobStatus {
    Pending,
    Working,
    Done(u16),
    Failed(String),
}

#[derive(Clone)]
struct QueueItem {
    path: String,
    name: String,
    status: JobStatus,
}

/// Nom d'export dérivé du fichier (même règle que le serveur).
fn stem_name(path: &std::path::Path) -> String {
    let stem = path
        .file_stem()
        .map(|s| s.to_string_lossy().to_string())
        .unwrap_or_default();
    let cleaned: String = stem
        .chars()
        .filter(|c| c.is_alphanumeric() || matches!(c, '-' | ' ' | '_'))
        .collect();
    let t = cleaned.trim();
    if t.is_empty() {
        "icone".into()
    } else {
        t.to_string()
    }
}

#[derive(Clone, Copy, PartialEq)]
enum PyState {
    Checking,
    Ok,
    Missing,
    Installing,
}

pub struct IcoToolApp {
    engine: Option<Engine>,
    params: Params,
    last_sent: Option<Params>,
    changed_at: Option<Instant>,

    original: Option<RgbaImage>,
    orig_path: Option<PathBuf>,
    orig_tex: Option<egui::TextureHandle>,
    result_tex: Option<egui::TextureHandle>,
    checker: Option<(usize, usize, egui::TextureHandle)>,

    zone: Option<[i32; 4]>,
    dims: [u32; 2],
    name: String,
    dest: String,
    fmt_ico: bool,
    fmt_icns: bool,
    fmt_png: bool,
    fmt_png_img: bool,
    fmt_png_sq: bool,

    status: String,
    theme: ThemeChoice,
    lang: Lang,
    pipette: bool,
    drag: Option<CropDrag>,
    ai_cache: HashSet<String>,
    ai_running: bool,
    ai_status: Option<String>,
    /// Dernier retour d'export / avertissement, affiché dans la barre du bas
    /// (texte court, détail optionnel en info-bulle, couleur).
    export_note: Option<(String, Option<String>, Color32)>,
    wants_open: Option<PathBuf>,
    queue: Vec<QueueItem>,
    batch_running: bool,
    batch_stopping: bool,
    batch_progress: Option<String>,

    python_state: PyState,
    python_error: Option<String>,
    py_rx: std::sync::mpsc::Receiver<PyMsg>,
    py_tx: std::sync::mpsc::Sender<PyMsg>,
}

impl IcoToolApp {
    pub fn new(cc: &eframe::CreationContext<'_>) -> Self {
        let config = Config::load();
        let theme = config.theme().unwrap_or(ThemeChoice::Fonce);
        theme.apply(&cc.egui_ctx);
        let lang = config
            .lang
            .as_deref()
            .and_then(Lang::from_code)
            .unwrap_or(Lang::Fr);
        let s = i18n::strings(lang);

        // vérification Python + dépendances en tâche de fond ; le moteur ne
        // sera lancé que si tout est présent (sinon bouton d'installation)
        let (py_tx, py_rx) = std::sync::mpsc::channel();
        engine::cleanup_orphans(); // tue les serveurs restés d'une session passée
        engine::spawn_check(py_tx.clone());

        let status = s.status_checking.to_string();

        IcoToolApp {
            dest: config.dest.unwrap_or_default(),
            theme,
            lang,
            engine: None,
            status,
            params: Params::default(),
            last_sent: None,
            changed_at: None,
            original: None,
            orig_path: None,
            orig_tex: None,
            result_tex: None,
            checker: None,
            zone: None,
            dims: [0, 0],
            name: String::new(),
            fmt_ico: true,
            fmt_icns: false,
            fmt_png: false,
            fmt_png_img: true,
            fmt_png_sq: false,
            pipette: false,
            drag: None,
            ai_cache: HashSet::new(),
            ai_running: false,
            ai_status: None,
            export_note: None,
            wants_open: None,
            queue: Vec::new(),
            batch_running: false,
            batch_stopping: false,
            batch_progress: None,
            python_state: PyState::Checking,
            python_error: None,
            py_rx,
            py_tx,
        }
    }

    // ------------------------------------------------------------ moteur

    fn mark_changed(&mut self) {
        self.changed_at = Some(Instant::now());
    }

    fn send_params_if_stable(&mut self) {
        let Some(engine) = self.engine.as_ref() else { return };
        if self.original.is_none() || self.last_sent.as_ref() == Some(&self.params) {
            return;
        }
        let Some(t) = self.changed_at else { return };
        if t.elapsed() < DEBOUNCE {
            return;
        }
        self.last_sent = Some(self.params.clone());
        let mut msg = serde_json::json!({"op": "params"});
        if let serde_json::Value::Object(m) = self.params.to_json() {
            for (k, v) in m {
                msg[k.as_str()] = v;
            }
        }
        engine.send(&msg);
    }

    fn open_path(&mut self, ctx: &egui::Context, path: PathBuf) {
        let opened = image::ImageReader::open(&path)
            .map_err(|e| e.to_string())
            .and_then(|r| r.decode().map_err(|e| e.to_string()));
        match opened {
            Ok(img) => {
                let rgba = img.to_rgba8();
                self.dims = [rgba.width(), rgba.height()];
                self.orig_tex = Some(make_texture(ctx, "original", &rgba));
                self.original = Some(rgba);
            }
            Err(e) => {
                self.status = format!("{}{e}", i18n::strings(self.lang).status_open_pre);
                return;
            }
        }
        self.orig_path = Some(path.clone());
        self.zone = None;
        self.result_tex = None;
        self.drag = None;
        self.pipette = false;
        self.ai_cache.clear();
        self.ai_running = false;
        self.ai_status = None;
        self.last_sent = None;
        self.changed_at = Some(Instant::now());
        if let Some(engine) = self.engine.as_ref() {
            engine.send(&serde_json::json!({"op": "open", "path": path}));
        }
    }

    fn reset(&mut self) {
        let s = i18n::strings(self.lang);
        if let Some(p) = self.orig_path.clone() {
            self.status = s.status_reset.into();
            self.wants_open = Some(p);
        } else {
            self.status = s.status_no_image.into();
        }
    }

    /// Ajoute une image à la file (sans doublon). Retourne true si ajoutée.
    fn add_to_queue(&mut self, path: &std::path::Path) -> bool {
        let ps = path.to_string_lossy().to_string();
        if self.queue.iter().any(|q| q.path == ps) {
            return false;
        }
        self.queue.push(QueueItem {
            path: ps,
            name: stem_name(path),
            status: JobStatus::Pending,
        });
        true
    }

    /// Traite toute la file avec les réglages courants.
    fn run_batch(&mut self) {
        if self.engine.is_none() || self.queue.is_empty() || self.batch_running {
            return;
        }
        let dest = self.dest.trim().to_string();
        if dest.is_empty() {
            let s = i18n::strings(self.lang);
            self.set_note(
                s.popup_need_dest_batch.into(),
                None,
                Color32::from_rgb(235, 170, 90),
            );
            return;
        }
        let paths: Vec<String> = self.queue.iter().map(|q| q.path.clone()).collect();
        let formats = self.selected_formats();
        let mut msg = serde_json::json!({
            "op": "batch",
            "paths": paths,
            "dest": dest,
            "formats": formats,
        });
        if let serde_json::Value::Object(m) = self.params.to_json() {
            for (k, v) in m {
                msg[k.as_str()] = v;
            }
        }
        self.engine.as_ref().expect("moteur").send(&msg);
        self.batch_running = true;
        self.batch_progress = None;
        for q in &mut self.queue {
            q.status = JobStatus::Working;
        }
        self.status = format!(
            "{}{n}{}",
            i18n::strings(self.lang).batch_running_pre,
            i18n::strings(self.lang).batch_running_post,
            n = paths.len()
        );
    }

    fn run_ai(&mut self) {
        if self.engine.is_none() || self.original.is_none() || self.ai_running {
            return;
        }
        let model = self.params.model.clone();
        self.ai_running = true;
        self.ai_status = Some(i18n::strings(self.lang).ai_preparing.into());
        self.engine
            .as_ref()
            .expect("moteur")
            .send(&serde_json::json!({"op": "ai", "model": model, "gpu": self.params.gpu}));
    }

    /// Bouton Stop : premier clic pendant une file = arrêt propre (le
    /// serveur termine l'image en cours puis s'arrête) ; en cas de blocage,
    /// ou pendant une extraction IA, second comportement = arrêt forcé (le
    /// moteur est tué et relancé, l'image affichée est rouverte).
    fn stop_processing(&mut self) {
        let s = i18n::strings(self.lang);
        let force = self.ai_running || self.batch_stopping;
        if force {
            self.engine = None; // Drop : tue le serveur
            self.ai_running = false;
            self.ai_status = None;
            self.batch_running = false;
            self.batch_stopping = false;
            self.batch_progress = None;
            for q in &mut self.queue {
                if matches!(q.status, JobStatus::Working) {
                    q.status = JobStatus::Pending;
                }
            }
            self.last_sent = None;
            if let Some(p) = self.orig_path.clone() {
                self.wants_open = Some(p);
            }
            self.set_note(
                format!("⏹ {}", s.note_force_stopped),
                None,
                Color32::from_rgb(235, 170, 90),
            );
            self.mark_changed();
        } else if self.batch_running {
            if let Some(engine) = self.engine.as_ref() {
                engine.send(&serde_json::json!({"op": "cancel"}));
            }
            self.batch_stopping = true;
            self.set_note(
                format!("⏹ {}", s.note_stopping),
                None,
                Color32::from_rgb(235, 170, 90),
            );
        }
    }

    /// Note de retour (succès / avertissement / erreur) affichée dans la
    /// barre du bas ; `detail` passe en info-bulle au survol.
    fn set_note(&mut self, text: String, detail: Option<String>, color: Color32) {
        self.export_note = Some((text, detail, color));
    }

    fn export(&mut self) {
        let s = i18n::strings(self.lang);
        if self.engine.is_none() || self.original.is_none() {
            self.set_note(
                s.popup_nothing.into(),
                None,
                Color32::from_rgb(235, 170, 90),
            );
            return;
        }
        let dest = self.dest.trim().to_string();
        if dest.is_empty() {
            self.set_note(
                s.popup_need_dest.into(),
                None,
                Color32::from_rgb(235, 170, 90),
            );
            return;
        }
        let formats = self.selected_formats();
        if formats.is_empty() {
            self.set_note(
                s.popup_need_format.into(),
                None,
                Color32::from_rgb(235, 170, 90),
            );
            return;
        }
        let name = self.name.trim().to_string();
        let name = if name.is_empty() { "icone".to_string() } else { name };
        self.name = name.clone();
        let formats = self.selected_formats();
        let mut msg = serde_json::json!({
            "op": "export",
            "dest": dest,
            "name": name,
            "formats": formats,
        });
        if let serde_json::Value::Object(m) = self.params.to_json() {
            for (k, v) in m {
                msg[k.as_str()] = v;
            }
        }
        self.engine.as_ref().expect("moteur").send(&msg);
        self.status = s.exporting.into();
    }

    // ------------------------------------------------------------ messages

    fn poll_engine(&mut self, ctx: &egui::Context) {
        let lines: Vec<String> = {
            let Some(engine) = self.engine.as_ref() else { return };
            let mut out = Vec::new();
            while let Ok(line) = engine.rx.try_recv() {
                out.push(line);
            }
            out
        };
        for line in lines {
            let Ok(v) = serde_json::from_str::<serde_json::Value>(&line) else {
                continue; // bruit natif non-JSON : ignoré
            };
            self.handle_message(ctx, v);
        }
    }

    fn handle_message(&mut self, ctx: &egui::Context, v: serde_json::Value) {
        let s = i18n::strings(self.lang);
        if let Some(event) = v.get("event").and_then(|e| e.as_str()) {
            match event {
                "ai_progress" => {
                    let phase = v.get("phase").and_then(|p| p.as_str()).unwrap_or("run");
                    let model = v.get("model").and_then(|m| m.as_str()).unwrap_or("");
                    self.ai_status = Some(if phase == "download" {
                        format!("{}{model}{}", s.ai_downloading_pre, s.ai_downloading_post)
                    } else {
                        s.ai_extracting.into()
                    });
                }
                "ai_done" => {
                    let model = v.get("model").and_then(|m| m.as_str()).unwrap_or("");
                    self.ai_cache.insert(model.to_string());
                    self.ai_running = false;
                    self.ai_status = Some(s.ai_done_lbl.into());
                    self.status = s.ai_done.into();
                    self.last_sent = None; // re-demande le résultat
                    self.changed_at = Some(Instant::now());
                }
                "ai_error" => {
                    self.ai_running = false;
                    let err = v.get("error").and_then(|e| e.as_str()).unwrap_or("?");
                    self.ai_status = Some(s.ai_failed_lbl.into());
                    self.status = format!("{}{err}", s.ai_err_pre);
                }
                "batch_ai_progress" => {
                    let phase = v.get("phase").and_then(|p| p.as_str()).unwrap_or("run");
                    self.batch_progress = Some(if phase == "download" {
                        s.ai_preparing.into()
                    } else {
                        s.ai_extracting.into()
                    });
                }
                "batch_item" => {
                    let ico_sizes = self.ico_sizes();
                    let fill = self.params.fit == "remplir";
                    let path = v
                        .get("path")
                        .and_then(|p| p.as_str())
                        .unwrap_or("")
                        .to_string();
                    let status = v.get("status").and_then(|s| s.as_str()).unwrap_or("");
                    let Some(item) = self.queue.iter_mut().find(|q| q.path == path)
                    else {
                        return; // item retiré de la file pendant le traitement
                    };
                    match status {
                        "ok" => {
                            let written =
                                v.get("written").and_then(|w| w.as_u64()).unwrap_or(0)
                                    as u16;
                            let trimmed_res = match v
                                .get("trimmed_png_b64")
                                .and_then(|s| s.as_str())
                            {
                                Some(b) => Some(decode_rgba(b)),
                                None => None,
                            };
                            match trimmed_res {
                                None => item.status = JobStatus::Done(written),
                                Some(Err(e)) => {
                                    item.status =
                                        JobStatus::Failed(format!("ICO : {e}"))
                                }
                                Some(Ok(trimmed)) => {
                                    let dest = PathBuf::from(self.dest.trim());
                                    let ico_path =
                                        dest.join(format!("{}.ico", item.name));
                                    match ico::write_ico(
                                        &ico_path,
                                        &trimmed,
                                        &ico_sizes,
                                        fill,
                                    ) {
                                        Ok(()) => {
                                            item.status =
                                                JobStatus::Done(written + 1)
                                        }
                                        Err(e) => item.status = JobStatus::Failed(
                                            format!("ICO : {e}"),
                                        ),
                                    }
                                }
                            }
                        }
                        "error" => {
                            let err = v
                                .get("error")
                                .and_then(|e| e.as_str())
                                .unwrap_or("?")
                                .to_string();
                            item.status = JobStatus::Failed(err);
                        }
                        _ => {}
                    }
                }
                "batch_done" => {
                    let cancelled =
                        v.get("cancelled").and_then(|c| c.as_bool()).unwrap_or(false);
                    self.batch_running = false;
                    self.batch_stopping = false;
                    self.batch_progress = None;
                    // items jamais traités (arrêt demandé) : de retour en attente
                    if cancelled {
                        for q in &mut self.queue {
                            if matches!(q.status, JobStatus::Working) {
                                q.status = JobStatus::Pending;
                            }
                        }
                    }
                    let ok = v.get("ok").and_then(|o| o.as_u64()).unwrap_or(0);
                    let failed = v.get("failed").and_then(|f| f.as_u64()).unwrap_or(0);
                    if cancelled {
                        self.set_note(
                            format!("⏹ {}", s.note_stopped),
                            None,
                            Color32::from_rgb(235, 170, 90),
                        );
                        return;
                    }
                    self.status = format!(
                        "{}{ok}{}{failed}{}",
                        s.batch_done_pre, s.batch_done_mid, s.batch_done_post
                    );
                    let (sym, color) = if failed == 0 {
                        ("✓", Color32::from_rgb(90, 200, 110))
                    } else {
                        ("✗", Color32::from_rgb(235, 90, 90))
                    };
                    self.set_note(
                        format!(
                            "{sym} {}{ok}{}{failed}{}{}",
                            s.batch_popup_pre,
                            s.batch_popup_mid,
                            s.batch_popup_post,
                            self.dest.trim()
                        ),
                        None,
                        color,
                    );
                }
                _ => {}
            }
            return;
        }
        if !v.get("ok").and_then(|o| o.as_bool()).unwrap_or(false) {
            let err = v.get("error").and_then(|e| e.as_str()).unwrap_or("?");
            self.status = format!("{}{err}", s.engine_err_pre);
            return;
        }
        let s = i18n::strings(self.lang);
        // réponse à `open`
        if let Some(w) = v.get("w").and_then(|w| w.as_u64()) {
            let bg: Vec<u8> = v
                .get("bg")
                .and_then(|b| b.as_array())
                .map(|a| {
                    a.iter()
                        .filter_map(|x| x.as_u64().map(|x| x as u8))
                        .collect()
                })
                .unwrap_or_else(|| vec![255, 255, 255]);
            if bg.len() == 3 {
                self.params.color = [bg[0], bg[1], bg[2]];
            }
            self.name = v
                .get("name")
                .and_then(|n| n.as_str())
                .unwrap_or("icone")
                .to_string();
            self.dims[0] = w as u32;
            self.dims[1] = v.get("h").and_then(|h| h.as_u64()).unwrap_or(0) as u32;
            if self.dest.is_empty() {
                self.dest = self
                    .orig_path
                    .as_ref()
                    .and_then(|p| p.parent())
                    .map(|p| p.display().to_string())
                    .unwrap_or_default();
            }
            let fname = self
                .orig_path
                .as_ref()
                .and_then(|p| p.file_name())
                .map(|f| f.to_string_lossy().to_string())
                .unwrap_or_default();
            self.status = format!(
                "{fname} — {}×{}px {}",
                self.dims[0],
                self.dims[1],
                s.loaded
            );
            self.last_sent = None;
            self.changed_at = Some(Instant::now());
            return;
        }
        // réponse à `params`
        if v.get("result_png_b64").is_some() || v.get("zone").is_some() {
            self.zone = v
                .get("zone")
                .and_then(|z| z.as_array())
                .filter(|a| a.len() == 4)
                .map(|a| {
                    let v4: Vec<i32> = a
                        .iter()
                        .filter_map(|x| x.as_i64().map(|x| x as i32))
                        .collect();
                    [v4[0], v4[1], v4[2], v4[3]]
                });
            self.result_tex = match v.get("result_png_b64").and_then(|s| s.as_str()) {
                Some(b64) => match decode_texture(ctx, "result", b64) {
                    Ok(tex) => Some(tex),
                    Err(e) => {
                        self.status = format!("{}{e}", s.preview_err_pre);
                        None
                    }
                },
                None => None, // extraction IA en cours
            };
            return;
        }
        // réponse à `export`
        if let Some(written) = v.get("written").and_then(|w| w.as_u64()) {
            let trimmed = v
                .get("trimmed_png_b64")
                .and_then(|s| s.as_str())
                .and_then(|s| base64::engine::general_purpose::STANDARD.decode(s).ok())
                .and_then(|bytes| image::load_from_memory(&bytes).ok())
                .map(|d| d.to_rgba8());
            let dest = PathBuf::from(self.dest.trim());
            let name = self.name.trim().to_string();
            let mut total = written;
            let mut messages: Vec<String> = Vec::new();
            if self.fmt_ico {
                match trimmed
                    .as_ref()
                    .ok_or_else(|| "données manquantes".to_string())
                    .and_then(|t| {
                        ico::write_ico(
                            &dest.join(format!("{name}.ico")),
                            t,
                            &self.ico_sizes(),
                            self.params.fit == "remplir",
                        )
                        .map_err(|e| e.to_string())
                    }) {
                    Ok(()) => {
                        let max = self.ico_sizes().last().copied().unwrap_or(256);
                        messages.push(format!(
                            "{}{}.ico (16→{max} px{})",
                            s.ico_pre, name, s.ico_post
                        ));
                        total += 1;
                    }
                    Err(e) => messages.push(format!("ICO : {e}")),
                }
            }
            if self.fmt_icns {
                messages.push(format!("{}{}.icns", s.icns_pre, name));
            }
            if self.fmt_png {
                let hicolor: Vec<u32> = HICOLOR_SIZES
                    .iter()
                    .copied()
                    .filter(|&x| (x as i32) <= self.params.base)
                    .collect();
                let hmax = *hicolor.last().unwrap_or(&256);
                messages.push(format!(
                    "{}{}{}{}{}",
                    s.pngset_pre,
                    hicolor.len(),
                    s.pngset_mid,
                    hmax,
                    s.pngset_post
                ));
            }
            if self.fmt_png_img {
                if let Some(t) = trimmed.as_ref() {
                    messages.push(format!(
                        "{}{}.png ({}×{}{})",
                        s.png_line_pre,
                        name,
                        t.width(),
                        t.height(),
                        s.png_img_post
                    ));
                }
            }
            if self.fmt_png_sq {
                messages.push(format!(
                    "{}{}_{}px.png",
                    s.png_line_pre, name, self.params.base
                ));
            }
            self.status = format!(
                "{}{total}{}{}",
                s.export_ok_pre, s.export_ok_mid, self.dest.trim()
            );
            let any_error = messages.iter().any(|m| m.contains(" : "));
            let (sym, color) = if any_error {
                ("✗", Color32::from_rgb(235, 90, 90))
            } else {
                ("✓", Color32::from_rgb(90, 200, 110))
            };
            self.set_note(
                format!(
                    "{sym} {total}{} {}",
                    s.files_written_to,
                    self.dest.trim()
                ),
                Some(messages.join("\n")),
                color,
            );
        }
    }
}

// ------------------------------------------------------------------ frame

impl eframe::App for IcoToolApp {
    fn ui(&mut self, ui: &mut egui::Ui, _frame: &mut eframe::Frame) {
        let ctx = ui.ctx().clone();
        let s = i18n::strings(self.lang);

        // résultats asynchrones : vérif / installation des dépendances Python
        while let Ok(msg) = self.py_rx.try_recv() {
            match msg {
                PyMsg::Checked(result) | PyMsg::Installed(result) => match result {
                    Ok(()) => {
                        self.python_state = PyState::Ok;
                        self.python_error = None;
                        if self.engine.is_none() {
                            match Engine::spawn() {
                                Ok(e) => {
                                    self.engine = Some(e);
                                    self.status =
                                        i18n::strings(self.lang).status_ready.into();
                                }
                                Err(err) => {
                                    self.python_error =
                                        Some(format!("moteur : {err}"));
                                    self.python_state = PyState::Missing;
                                }
                            }
                        }
                    }
                    Err(e) => {
                        self.python_error = Some(e);
                        self.python_state = PyState::Missing;
                    }
                },
            }
        }

        if self.engine.is_none() {
            if self.python_state == PyState::Ok {
                if let Ok(e) = Engine::spawn() {
                    self.engine = Some(e);
                }
            }
        } else if !self.engine.as_mut().expect("moteur").alive() {
            // mort du moteur : on ne demande plus de redémarrer l'application.
            // La file interrompue est marquée échouée, le moteur est relancé
            // immédiatement (le bloc ci-dessus s'en charge à la frame suivante
            // si le spawn échoue maintenant).
            self.engine = None;
            self.batch_running = false;
            self.batch_stopping = false;
            self.batch_progress = None;
            // une extraction IA en cours est perdue avec le serveur :
            // ne pas laisser le badge « extraction… » collé à l'écran
            self.ai_running = false;
            self.ai_status = None;
            for q in &mut self.queue {
                if matches!(q.status, JobStatus::Working) {
                    q.status = JobStatus::Failed(s.status_server_dead.into());
                }
            }
            self.set_note(
                format!("⚠ {}", s.status_server_dead),
                None,
                Color32::from_rgb(235, 170, 90),
            );
            self.last_sent = None;
            // le serveur relancé n'a aucune image ouverte : rouvrir celle
            // qui était affichée avant de renvoyer des params
            if let Some(p) = self.orig_path.clone() {
                self.wants_open = Some(p);
            }
        }

        // réouverture différée (reset, glisser-déposer)
        if let Some(path) = self.wants_open.take() {
            self.open_path(&ctx, path);
        }

        self.poll_engine(&ctx);

        // glisser-déposer : toutes les images vont dans la file, la première
        // est ouverte pour le réglage
        let dropped: Vec<PathBuf> = ui.ctx().input(|i| {
            i.raw
                .dropped_files
                .iter()
                .filter_map(|f| Some(f.path().to_path_buf()))
                .collect()
        });
        if !dropped.is_empty() {
            for path in &dropped {
                self.add_to_queue(path);
            }
            self.open_path(&ctx, dropped[0].clone());
        }

        self.send_params_if_stable();
        if self.params.mode == "ia"
            && !self.ai_running
            && !self.ai_cache.contains(&self.params.model)
            && self.original.is_some()
        {
            self.run_ai();
        }

        // barre de statut + thème + langue
        egui::Panel::bottom("status").show(ui, |ui| {
            ui.add_space(4.0);
            ui.horizontal(|ui| {
                ui.label(&self.status);
                // retour d'export : court dans la barre, détail au survol
                if let Some((note, detail, color)) = self.export_note.as_ref() {
                    let note = egui::RichText::new(note).color(*color).strong();
                    let resp = ui.label(note);
                    if let Some(detail) = detail {
                        resp.on_hover_text(detail.clone());
                    }
                }
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    let theme_label = match self.theme {
                        ThemeChoice::Clair => s.theme_to_light,
                        ThemeChoice::Fonce => s.theme_to_dark,
                    };
                    if ui.button(theme_label).clicked() {
                        self.theme = self.theme.toggle();
                        self.theme.apply(&ctx);
                        let mut config = Config::load();
                        config.theme = Some(match self.theme {
                            ThemeChoice::Clair => "clair".into(),
                            ThemeChoice::Fonce => "fonce".into(),
                        });
                        config.save();
                    }
                    let lang_before = self.lang;
                    egui::ComboBox::from_id_salt("lang")
                        .selected_text(self.lang.display())
                        .width(118.0)
                        .show_ui(ui, |ui| {
                            for l in Lang::ALL {
                                ui.selectable_value(&mut self.lang, l, l.display());
                            }
                        });
                    if self.lang != lang_before {
                        let st = i18n::strings(self.lang);
                        ctx.send_viewport_cmd(egui::ViewportCommand::Title(
                            st.title.to_string(),
                        ));
                        let mut config = Config::load();
                        config.lang = Some(self.lang.code().into());
                        config.save();
                        self.status = st.status_ready.into();
                    }
                });
            });
            ui.add_space(4.0);
        });

        // ---- bandeau de file d'attente (au-dessus de la barre de statut) ----
        if !self.queue.is_empty() {
            let items = self.queue.clone();
            let active_path = self
                .orig_path
                .as_ref()
                .map(|p| p.to_string_lossy().to_string());
            let batch_running = self.batch_running;
            let ai_stuck = self.ai_running;
            let progress = self.batch_progress.clone();
            egui::Panel::bottom("queue").show(ui, |ui| {
                ui.add_space(2.0);
                ui.horizontal(|ui| {
                    let n = items.len();
                    if batch_running {
                        ui.label(progress.unwrap_or_else(|| {
                            format!(
                                "{}{n}{}",
                                s.batch_running_pre, s.batch_running_post
                            )
                        }));
                    } else {
                        ui.label(format!(
                            "{}{n}{}",
                            s.queue_label_pre, s.queue_label_mid
                        ));
                    }
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        // Stop : arrêt propre de la file (re-clic = forcer) ou
                        // arrêt immédiat d'une extraction IA récalcitrante.
                        if batch_running || ai_stuck {
                            let label = if self.batch_stopping {
                                s.btn_force_stop
                            } else {
                                s.btn_stop
                            };
                            if ui
                                .button(
                                    egui::RichText::new(label)
                                        .color(Color32::from_rgb(235, 120, 110)),
                                )
                                .on_hover_text(s.btn_stop_hint)
                                .clicked()
                            {
                                self.stop_processing();
                            }
                        }
                        if ui
                            .add_enabled(!batch_running, egui::Button::new(s.clear))
                            .clicked()
                        {
                            self.queue.clear();
                        }
                        if ui
                            .add_enabled(
                                !batch_running && n > 0,
                                egui::Button::new(format!(
                                    "{}{n}{}",
                                    s.batch_btn_pre, s.batch_btn_post
                                )),
                            )
                            .clicked()
                        {
                            self.run_batch();
                        }
                    });
                });
                egui::ScrollArea::horizontal().show(ui, |ui| {
                    ui.horizontal(|ui| {
                        for item in &items {
                            let is_active =
                                active_path.as_deref() == Some(item.path.as_str());
                            let (icon, color) = match &item.status {
                                JobStatus::Pending => {
                                    ("⏳".to_string(), Color32::from_gray(150))
                                }
                                JobStatus::Working => {
                                    ("⟳".to_string(), Color32::from_rgb(80, 160, 255))
                                }
                                JobStatus::Done(k) => {
                                    (format!("✓+{k}"), Color32::from_rgb(90, 200, 110))
                                }
                                JobStatus::Failed(_) => {
                                    ("✗".to_string(), Color32::from_rgb(235, 90, 90))
                                }
                            };
                            let resp = ui.selectable_label(
                                is_active,
                                egui::RichText::new(format!("{icon} {}", item.name))
                                    .color(color),
                            );
                            let clicked = resp.clicked();
                            let resp = match &item.status {
                                JobStatus::Failed(e) => {
                                    let e = e.clone();
                                    resp.on_hover_text(e)
                                }
                                _ => resp,
                            };
                            let _ = resp;
                            if clicked {
                                self.wants_open =
                                    Some(PathBuf::from(item.path.clone()));
                            }
                        }
                    });
                });
                ui.add_space(2.0);
            });
        }

        self.controls_panel(ui);
        self.previews_panel(ui);

        ctx.request_repaint_after(Duration::from_millis(100));
    }
}

// ------------------------------------------------------------------ UI

impl IcoToolApp {
    fn previews_panel(&mut self, ui: &mut egui::Ui) {
        let s = i18n::strings(self.lang);
        // instantané immuable : les closures de dessin ne captent pas self
        let orig_tex = self.orig_tex.clone();
        let result_tex = self.result_tex.clone();
        let zone = self.zone;
        let drag = self.drag;
        let crop_rect = self.params.crop_rect;
        let crop_mode = self.params.crop_mode.clone();
        let pipette = self.pipette;
        let dims = self.dims;
        let base = self.params.base as u32;
        let ai_waiting = self.ai_running
            || (self.params.mode == "ia" && !self.ai_cache.contains(&self.params.model));

        let mut events = PreviewEvents::default();
        // le cache damier traverse la closure de dessin via RefCell
        let checker_slot = std::cell::RefCell::new(self.checker.take());

        egui::CentralPanel::default().show(ui, |ui| {
            let avail = ui.available_size();
            let w = ((avail.x - 40.0) / 2.0).max(120.0);
            let h = (avail.y - 30.0).max(120.0);
            let size = Vec2::new(w, h);

            ui.horizontal(|ui| {
                // ---- original (interactif) ----
                ui.vertical(|ui| {
                    ui.strong(s.preview_orig);
                    let (rect, response) = ui.allocate_exact_size(size, Sense::click_and_drag());
                    let painter = ui.painter();
                    let checker = {
                        let mut slot = checker_slot.borrow_mut();
                        checker_texture(ui, &mut slot, size)
                    };
                    painter.image(checker.id(), rect, uv_full(), Color32::WHITE);
                    if let Some(tex) = orig_tex.as_ref() {
                        let (img_rect, scale) = fit_rect(rect, tex.resolution_vec2(), None);
                        painter.image(tex.id(), img_rect, uv_full(), Color32::WHITE);

                        // zone conservée : auto (du moteur) ou manuelle (tracée)
                        let zone_rect = match crop_mode.as_str() {
                            "auto" => zone,
                            "manuel" => drag.map(|d| d.rect()).or(crop_rect),
                            _ => None,
                        };
                        if let Some(z) = zone_rect {
                            dim_outside(painter, img_rect, scale, z);
                            stroke_zone(painter, img_rect, scale, z);
                        }

                        // interaction : pointeur -> coordonnées image
                        let to_img = |pos: Pos2| -> Option<[i32; 2]> {
                            let x = ((pos.x - img_rect.min.x) / scale) as i32;
                            let y = ((pos.y - img_rect.min.y) / scale) as i32;
                            if x >= 0
                                && y >= 0
                                && (x as u32) < dims[0]
                                && (y as u32) < dims[1]
                            {
                                Some([x, y])
                            } else {
                                None
                            }
                        };
                        if pipette && response.clicked() {
                            if let Some(p) = response.interact_pointer_pos() {
                                events.pipette = to_img(p);
                            }
                        }
                        if crop_mode == "manuel" {
                            if response.drag_started() {
                                if let Some(p) = response.interact_pointer_pos() {
                                    events.drag = to_img(p).map(|a| CropDrag {
                                        anchor: a,
                                        cur: a,
                                    });
                                }
                            } else if response.dragged() {
                                if let (Some(p), Some(d)) = (
                                    response.interact_pointer_pos(),
                                    drag.map(|d| d.anchor),
                                ) {
                                    if let Some(c) = to_img(p) {
                                        events.drag = Some(square_drag(d, c, dims));
                                    }
                                }
                            } else if response.drag_stopped() {
                                if let Some(d) = drag {
                                    let r = d.rect();
                                    events.drag_done = Some(if r[2] - r[0] >= 8
                                        && r[3] - r[1] >= 8
                                    {
                                        r
                                    } else {
                                        [-1, -1, -1, -1] // trop petit = annule
                                    });
                                }
                            }
                        }
                    } else {
                        painter.rect_filled(rect, 4.0, Color32::from_gray(70));
                        painter.text(
                            rect.center(),
                            egui::Align2::CENTER_CENTER,
                            s.preview_empty,
                            egui::TextStyle::Body.resolve(ui.style()),
                            Color32::from_gray(150),
                        );
                    }
                    ui.label(format!("{}×{}", dims[0], dims[1]));
                });

                ui.add_space(12.0);

                // ---- résultat ----
                ui.vertical(|ui| {
                    ui.strong(s.preview_result);
                    let (rect, response) = ui.allocate_exact_size(size, Sense::hover());
                    let painter = ui.painter();
                    let checker = {
                        let mut slot = checker_slot.borrow_mut();
                        checker_texture(ui, &mut slot, size)
                    };
                    painter.image(checker.id(), rect, uv_full(), Color32::WHITE);
                    let mut text = "—".to_string();
                    if let Some(tex) = result_tex.as_ref() {
                        let (r, _) = fit_rect(rect, tex.resolution_vec2(), None);
                        painter.image(tex.id(), r, uv_full(), Color32::WHITE);
                        text = format!("{base}×{base}");
                    } else if ai_waiting {
                        text = s.ai_waiting.into();
                    }
                    let _ = response;
                ui.label(text);
                });
            });
        });
        // restitution du cache damier
        self.checker = checker_slot.into_inner();

        // application des événements d'aperçu
        let s = i18n::strings(self.lang);
        if let Some([x, y]) = events.pipette {
            if let Some(img) = self.original.as_ref() {
                let p = img.get_pixel(x as u32, y as u32).0;
                self.params.color = [p[0], p[1], p[2]];
                self.params.mode = "uni".to_string();
                self.pipette = false;
                self.status = format!(
                    "{}{:02x}{:02x}{:02x}",
                    s.pipette_pre, p[0], p[1], p[2]
                );
                self.mark_changed();
            }
        }
        if let Some(d) = events.drag {
            self.drag = Some(d);
            self.mark_changed();
        }
        if let Some(r) = events.drag_done {
            self.params.crop_rect = if r[0] >= 0 { Some(r) } else { None };
            self.drag = None;
            if let Some(rect) = self.params.crop_rect {
                self.status = format!(
                    "{}{}×{}{}",
                    s.manual_zone_pre,
                    rect[2] - rect[0],
                    rect[3] - rect[1],
                    s.manual_zone_post
                );
            }
            self.mark_changed();
        }
    }

    fn controls_panel(&mut self, ui: &mut egui::Ui) {
        let s = i18n::strings(self.lang);
        egui::Panel::right("controls").exact_size(370.0).show(ui, |ui| {
            egui::ScrollArea::vertical().show(ui, |ui| {
                let before = self.params.clone();

                // ---- image ----
                ui.heading(s.sec_image);
                match &self.python_state {
                    PyState::Checking => {
                        ui.label(s.py_checking);
                    }
                    PyState::Ok => {}
                    PyState::Installing => {
                        ui.label(s.py_installing);
                    }
                    PyState::Missing => {
                        let err = self.python_error.clone().unwrap_or_default();
                        if err.starts_with("PYTHON:") {
                            ui.label(
                                egui::RichText::new(
                                    err.trim_start_matches("PYTHON:").to_string(),
                                )
                                .color(Color32::from_rgb(235, 120, 90)),
                            );
                        } else {
                            ui.label(
                                egui::RichText::new(format!("{}{err}", s.py_missing_pre))
                                    .color(Color32::from_rgb(235, 170, 90)),
                            );
                            ui.horizontal(|ui| {
                                if ui
                                    .button(format!(
                                        "{}{}{}",
                                        s.btn_install_pre,
                                        engine::PYTHON_DEPS.join(" "),
                                        s.btn_install_post
                                    ))
                                    .clicked()
                                {
                                    self.python_state = PyState::Installing;
                                    engine::spawn_install(self.py_tx.clone());
                                }
                            });
                        }
                    }
                }
                ui.horizontal(|ui| {
                    if ui.button(s.btn_open).clicked() {
                        let ctx = ui.ctx().clone();
                        if let Some(paths) = rfd::FileDialog::new()
                            .add_filter(
                                "Images",
                                &["png", "jpg", "jpeg", "bmp", "webp", "tif", "tiff"],
                            )
                            .pick_files()
                        {
                            for path in &paths {
                                self.add_to_queue(path);
                            }
                            if let Some(first) = paths.first() {
                                self.open_path(&ctx, first.clone());
                            }
                        }
                    }
                    if ui.button(s.btn_reset).clicked() {
                        self.reset();
                    }
                });
                if let Some(p) = self.orig_path.as_ref() {
                    ui.label(
                        p.file_name()
                            .map(|f| f.to_string_lossy().to_string())
                            .unwrap_or_default(),
                    );
                }
                ui.add_space(8.0);

                // ---- détourage ----
                // Les rangées sont en horizontal_wrapped : une rangée plus large que
                // le panneau (libellés longs selon la langue) passe à la ligne. Sans
                // cela elle déborde et egui 0.38 rétrécit le panneau par la gauche,
                // que le panneau central recouvre alors.
                ui.heading(s.sec_matting);
                ui.horizontal_wrapped(|ui| {
                    ui.radio_value(&mut self.params.mode, "aucun".to_string(), s.mat_none);
                    ui.radio_value(&mut self.params.mode, "uni".to_string(), s.mat_solid);
                    ui.radio_value(&mut self.params.mode, "ia".to_string(), s.mat_ai);
                });
                if self.params.mode == "uni" {
                    ui.horizontal(|ui| {
                        ui.label(s.bg_color);
                        swatch(ui, self.params.color);
                        if ui.selectable_label(self.pipette, s.btn_pipette).clicked() {
                            self.pipette = !self.pipette;
                        }
                    });
                    if self.pipette {
                        ui.label(s.pipette_hint);
                    }
                    slider(ui, &mut self.params.tol, 0..=100, s.tol);
                    slider(ui, &mut self.params.erode, 0..=20, s.erode);
                    slider(ui, &mut self.params.feather, 0..=10, s.feather);
                }
                if self.params.mode == "ia" {
                    ui.horizontal_wrapped(|ui| {
                        ui.label(s.model_label);
                        egui::ComboBox::from_id_salt("model")
                            .selected_text(i18n::model_label(s, &self.params.model))
                            .show_ui(ui, |ui| {
                                for id in MODEL_IDS {
                                    ui.selectable_value(
                                        &mut self.params.model,
                                        (*id).to_string(),
                                        i18n::model_label(s, id),
                                    );
                                }
                            });
                        if ui
                            .add_enabled(!self.ai_running, egui::Button::new(s.btn_extract))
                            .clicked()
                        {
                            self.run_ai();
                        }
                        ui.checkbox(&mut self.params.gpu, s.chk_gpu)
                            .on_hover_text(s.chk_gpu_hint);
                    });
                    if let Some(st) = self.ai_status.as_ref() {
                        ui.label(st.clone());
                    }
                }
                ui.add_space(8.0);

                // ---- recadrage ----
                ui.heading(s.sec_crop);
                ui.horizontal_wrapped(|ui| {
                    ui.radio_value(
                        &mut self.params.crop_mode,
                        "aucun".to_string(),
                        s.crop_none,
                    );
                    ui.radio_value(
                        &mut self.params.crop_mode,
                        "auto".to_string(),
                        s.crop_auto,
                    );
                    ui.radio_value(
                        &mut self.params.crop_mode,
                        "manuel".to_string(),
                        s.crop_manual,
                    );
                });
                match self.params.crop_mode.as_str() {
                    "auto" => {
                        match self.zone {
                            Some(z) => ui.label(format!(
                                "{}{}×{}{}",
                                s.zone_kept_pre,
                                z[2] - z[0],
                                z[3] - z[1],
                                s.zone_kept_post
                            )),
                            None => ui.label(s.zone_full),
                        };
                        slider(ui, &mut self.params.trim_tol, 0..=100, s.trim_tol);
                        slider(ui, &mut self.params.pad, 0..=64, s.pad);
                    }
                    "manuel" => {
                        let rect_desc =
                            self.drag.map(|d| d.rect()).or(self.params.crop_rect);
                        ui.label(s.manual_hint);
                        if let Some(r) = rect_desc {
                            ui.label(format!(
                                "{}{}×{}{}",
                                s.zone_kept_pre,
                                r[2] - r[0],
                                r[3] - r[1],
                                s.zone_kept_post
                            ));
                        }
                        if ui.button(s.btn_clear_zone).clicked() {
                            self.params.crop_rect = None;
                            self.drag = None;
                        }
                    }
                    _ => {
                        ui.label(s.zone_full);
                    }
                }
                ui.add_space(8.0);

                // ---- taille de base ----
                ui.heading(s.sec_base);
                ui.horizontal_wrapped(|ui| {
                    ui.label(s.base_label);
                    egui::ComboBox::from_id_salt("base")
                        .selected_text(format!("{} px", self.params.base))
                        .width(70.0)
                        .show_ui(ui, |ui| {
                            for size in BASE_SIZES {
                                ui.selectable_value(
                                    &mut self.params.base,
                                    *size,
                                    format!("{size}"),
                                );
                            }
                        });
                    ui.radio_value(&mut self.params.fit, "ajuster".to_string(), s.fit_fit);
                    ui.radio_value(&mut self.params.fit, "remplir".to_string(), s.fit_fill);
                });
                ui.add_space(8.0);

                // ---- export ----
                ui.heading(s.sec_export);
                ui.horizontal_wrapped(|ui| {
                    ui.checkbox(&mut self.fmt_ico, s.chk_ico);
                    ui.checkbox(&mut self.fmt_png_img, s.chk_png_img);
                    ui.checkbox(&mut self.fmt_png_sq, s.chk_png_sq);
                });
                ui.horizontal_wrapped(|ui| {
                    ui.checkbox(&mut self.fmt_icns, s.chk_icns);
                    ui.checkbox(&mut self.fmt_png, s.chk_png_linux);
                });
                ui.horizontal(|ui| {
                    ui.label(s.name_label);
                    ui.text_edit_singleline(&mut self.name);
                });
                ui.horizontal(|ui| {
                    ui.text_edit_singleline(&mut self.dest);
                    if ui.button("…").clicked() {
                        if let Some(d) = rfd::FileDialog::new().pick_folder() {
                            self.dest = d.display().to_string();
                            let mut config = Config::load();
                            config.dest = Some(self.dest.clone());
                            config.save();
                        }
                    }
                });
                // Bouton principal : pleine largeur, grand, fond vert quand
                // une image est chargée (grisé automatiquement sinon).
                let enabled = self.original.is_some();
                let btn = egui::Button::new(
                    egui::RichText::new(s.btn_export).size(17.0).strong(),
                )
                .min_size(egui::Vec2::new(ui.available_width(), 34.0))
                .fill(if enabled {
                    Color32::from_rgb(42, 132, 84)
                } else {
                    ui.visuals().widgets.inactive.bg_fill
                })
                .corner_radius(6.0);
                if ui.add_enabled(enabled, btn).clicked() {
                    self.export();
                }

                if self.params != before {
                    self.mark_changed();
                }
            });
        });
    }
}

// ------------------------------------------------------------------ helpers

fn swatch(ui: &mut egui::Ui, color: [u8; 3]) {
    let (rect, _) = ui.allocate_exact_size(Vec2::new(30.0, 18.0), Sense::hover());
    ui.painter()
        .rect_filled(rect, 3.0, Color32::from_rgb(color[0], color[1], color[2]));
}

fn slider(ui: &mut egui::Ui, val: &mut i32, range: std::ops::RangeInclusive<i32>, label: &str) {
    ui.add(egui::Slider::new(val, range).text(label));
}

fn make_texture(ctx: &egui::Context, name: &str, img: &RgbaImage) -> egui::TextureHandle {
    let (w, h) = (img.width() as usize, img.height() as usize);
    let color = egui::ColorImage::from_rgba_unmultiplied([w, h], img.as_raw());
    ctx.load_texture(name, color, egui::TextureOptions::LINEAR)
}

fn decode_texture(
    ctx: &egui::Context,
    name: &str,
    b64: &str,
) -> Result<egui::TextureHandle, String> {
    let img = decode_rgba(b64)?;
    Ok(make_texture(ctx, name, &img))
}

/// PNG base64 -> image RGBA (pour l'écriture ICO du batch).
fn decode_rgba(b64: &str) -> Result<RgbaImage, String> {
    let bytes = base64::engine::general_purpose::STANDARD
        .decode(b64)
        .map_err(|e| e.to_string())?;
    image::load_from_memory(&bytes)
        .map(|d| d.to_rgba8())
        .map_err(|e| e.to_string())
}

impl IcoToolApp {
    /// Tailles ICO demandées (≤ taille de base), pour l'écrivain Rust.
    fn ico_sizes(&self) -> Vec<u32> {
        ICO_SIZES
            .iter()
            .copied()
            .filter(|&s| (s as i32) <= self.params.base)
            .collect()
    }

    /// Formats d'export cochés, dans l'ordre du protocole.
    fn selected_formats(&self) -> Vec<String> {
        let mut formats = Vec::new();
        if self.fmt_ico {
            formats.push("ico".into());
        }
        if self.fmt_icns {
            formats.push("icns".into());
        }
        if self.fmt_png {
            formats.push("png".into());
        }
        if self.fmt_png_img {
            formats.push("png_img".into());
        }
        if self.fmt_png_sq {
            formats.push("png_sq".into());
        }
        formats
    }
}

fn uv_full() -> Rect {
    Rect::from_min_max(Pos2::ZERO, Pos2::new(1.0, 1.0))
}

/// Damier de transparence : regénéré uniquement quand la taille change.
/// `slot` est le cache de l'app (None → créé).
fn checker_texture(
    ui: &egui::Ui,
    slot: &mut Option<(usize, usize, egui::TextureHandle)>,
    size: Vec2,
) -> egui::TextureHandle {
    let w = ((size.x as usize) / 16 + 1) * 16;
    let h = ((size.y as usize) / 16 + 1) * 16;
    if let Some((cw, ch, tex)) = slot {
        if *cw == w && *ch == h {
            return tex.clone();
        }
    }
    let mut pixels = Vec::with_capacity(w * h);
    for y in 0..h {
        for x in 0..w {
            let on = (x / 16 + y / 16) % 2 == 0;
            pixels.push(if on {
                Color32::from_gray(255)
            } else {
                Color32::from_gray(204)
            });
        }
    }
    let tex = ui.ctx().load_texture(
        "checker",
        egui::ColorImage::new([w, h], pixels),
        egui::TextureOptions::NEAREST,
    );
    *slot = Some((w, h, tex.clone()));
    tex
}

/// Rect de l'image ajustée dans le rect disponible (sans agrandissement),
/// centré. Retourne (rect_écran, échelle).
fn fit_rect(avail: Rect, img_size: Vec2, square: Option<[u32; 2]>) -> (Rect, f32) {
    let (iw, ih) = square
        .map(|s| (s[0] as f32, s[1] as f32))
        .unwrap_or((img_size.x, img_size.y));
    let scale = (avail.width() / iw).min(avail.height() / ih).min(1.0);
    let tw = iw * scale;
    let th = ih * scale;
    let rect = Rect::from_min_size(
        avail.min + Vec2::new((avail.width() - tw) / 2.0, (avail.height() - th) / 2.0),
        Vec2::new(tw, th),
    );
    (rect, scale)
}

/// Assombrit l'extérieur de la zone (borné à l'image) et trace son contour.
fn dim_outside(painter: &egui::Painter, img_rect: Rect, scale: f32, z: [i32; 4]) {
    let to_screen = |x: f32, y: f32| {
        Pos2::new(img_rect.min.x + x * scale, img_rect.min.y + y * scale)
    };
    let inner = Rect::from_min_max(
        to_screen(z[0] as f32, z[1] as f32),
        to_screen(z[2] as f32, z[3] as f32),
    );
    let dim = Color32::from_black_alpha(DIM_ALPHA);
    let pairs = [
        (img_rect.min, Pos2::new(img_rect.max.x, inner.top())),
        (Pos2::new(img_rect.min.x, inner.bottom()), img_rect.max),
        (
            Pos2::new(img_rect.min.x, inner.top()),
            Pos2::new(inner.left(), inner.bottom()),
        ),
        (
            Pos2::new(inner.right(), inner.top()),
            Pos2::new(img_rect.max.x, inner.bottom()),
        ),
    ];
    for (a, b) in pairs {
        let r = Rect::from_two_pos(a, b);
        if r.is_positive() {
            painter.rect_filled(r, 0.0, dim);
        }
    }
}

fn stroke_zone(painter: &egui::Painter, img_rect: Rect, scale: f32, z: [i32; 4]) {
    let to_screen = |x: f32, y: f32| {
        Pos2::new(img_rect.min.x + x * scale, img_rect.min.y + y * scale)
    };
    let inner = Rect::from_min_max(
        to_screen(z[0] as f32, z[1] as f32),
        to_screen(z[2] as f32, z[3] as f32),
    );
    painter.rect_stroke(inner, 0.0, Stroke::new(2.0, ZONE_COLOR), StrokeKind::Inside);
}

/// Tracé carré borné à l'image (comme l'option Python).
fn square_drag(anchor: [i32; 2], cur: [i32; 2], dims: [u32; 2]) -> CropDrag {
    let dx = cur[0] - anchor[0];
    let dy = cur[1] - anchor[1];
    let sx = if dx >= 0 { 1 } else { -1 };
    let sy = if dy >= 0 { 1 } else { -1 };
    let max_right = if sx > 0 {
        dims[0] as i32 - anchor[0]
    } else {
        anchor[0]
    };
    let max_down = if sy > 0 {
        dims[1] as i32 - anchor[1]
    } else {
        anchor[1]
    };
    let span = dx
        .abs()
        .max(dy.abs())
        .min(max_right)
        .min(max_down)
        .max(0);
    CropDrag {
        anchor,
        cur: [anchor[0] + span * sx, anchor[1] + span * sy],
    }
}
