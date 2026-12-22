//! Vue nodale : édition d'un workflow, aperçu de chaque brique, exécution et
//! presets.
//!
//! La vue ne touche ni au moteur ni aux fichiers de l'utilisateur : `poll`
//! rend les requêtes à envoyer, `handle` reçoit les réponses. Chaque requête
//! porte un « id », recopié par le serveur : c'est ce qui sépare ces
//! échanges de ceux de la vue simple.

mod canvas;
mod inspector;
pub mod model;
mod text;

use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

use eframe::egui::{self, Color32};
use image::RgbaImage;
use serde_json::{json, Value};

use self::canvas::{Action, Canvas, NodeView, Selection, BLUE, GREEN, ORANGE, RED};
use self::model::{Catalog, Doc, NodeSpec};
use self::text::t;
use crate::i18n::Lang;

const THUMB_SIDE: u32 = 360;
const LARGE_SIDE: u32 = 1000;
/// Un réglage doit être stable un instant avant de relancer les calculs.
const SETTLE: Duration = Duration::from_millis(150);
const AUTOSAVE: Duration = Duration::from_millis(800);
const UNDO_MAX: usize = 100;

#[derive(Clone, Debug)]
struct Issue {
    node: Option<String>,
    code: String,
    message: String,
    blocking: bool,
}

pub(crate) enum FileStatus {
    Done(usize),
    Failed(String),
}

/// Calcul long en cours (le serveur n'en accepte qu'un à la fois).
#[derive(PartialEq, Clone, Copy, Debug)]
pub(crate) enum Mode {
    Idle,
    Extracting,
    Running,
}

/// Requête en attente de réponse.
#[derive(Clone, Debug)]
enum Request {
    Nodes,
    Validate,
    /// Aperçu (brique, empreinte, grand format ?)
    Preview(String, String, bool),
    Extract(String),
    Run,
    Presets,
    Preset(String),
    PresetSave(String),
    PresetDelete(String),
}

struct Thumb {
    signature: String,
    state: ThumbState,
}

#[derive(PartialEq)]
enum ThumbState {
    Ready,
    /// Une extraction IA est nécessaire.
    Pending,
    /// Échec : (brique fautive, message)
    Failed(Option<String>, String),
}

pub(crate) struct Large {
    node: String,
    signature: String,
    tex: egui::TextureHandle,
    rgba: RgbaImage,
    /// Dimensions réelles (l'aperçu est réduit).
    size: [i32; 2],
}

struct Preset {
    name: String,
    description: String,
    builtin: bool,
}

struct SaveDialog {
    name: String,
    description: String,
}

/// Ce que la vue demande à l'application.
#[derive(PartialEq, Debug)]
pub enum Demand {
    /// Tuer et relancer le moteur (calcul qui ne rend pas la main).
    RestartEngine,
}

pub struct FlowView {
    pub(crate) catalog: Catalog,
    pub(crate) doc: Doc,
    pub(crate) selected: Option<Selection>,
    pub(crate) views: HashMap<String, NodeView>,
    pub(crate) mode: Mode,
    pub(crate) large: Option<Large>,
    pub(crate) tools: inspector::Tools,
    pub(crate) checker: Option<egui::TextureHandle>,
    pub(crate) file_status: HashMap<String, FileStatus>,
    /// Image montrée par les aperçus, par brique Charger (défaut : la
    /// première de sa liste).
    pub(crate) shown_files: HashMap<String, String>,
    issues: Vec<Issue>,
    valid: bool,
    canvas: Canvas,

    // annulation : le document est comparé au dernier état validé
    committed: Doc,
    undo: Vec<Doc>,
    redo: Vec<Doc>,

    // échanges avec le moteur
    next_id: u64,
    pending: HashMap<u64, Request>,
    outbox: Vec<Value>,
    engine_up: bool,
    seen: Doc,
    changed_at: Instant,
    validated: Option<Doc>,
    thumbs: HashMap<String, Thumb>,
    textures: HashMap<String, egui::TextureHandle>,

    // exécution
    busy_node: Option<String>,
    busy_text: Option<&'static str>,
    done_nodes: Vec<String>,
    run_errors: HashMap<String, String>,
    progress: (usize, usize),
    stopping: bool,

    presets: Vec<Preset>,
    save_dialog: Option<SaveDialog>,
    delete_dialog: Option<String>,

    session: Option<PathBuf>,
    session_doc: Doc,
    /// Document à ouvrir dès que le catalogue est connu.
    initial: Option<Value>,
    pub note: Option<(String, Option<String>, Color32)>,
}

impl FlowView {
    /// `session` : fichier où le travail en cours est gardé d'une fois sur
    /// l'autre. `fallback` : document de départ s'il n'existe pas.
    pub fn new(session: Option<PathBuf>, fallback: Value) -> Self {
        let saved = session
            .as_ref()
            .and_then(|p| std::fs::read_to_string(p).ok())
            .and_then(|s| serde_json::from_str(&s).ok());
        FlowView {
            catalog: Catalog::default(),
            doc: Doc::default(),
            selected: None,
            views: HashMap::new(),
            mode: Mode::Idle,
            large: None,
            tools: inspector::Tools::default(),
            checker: None,
            file_status: HashMap::new(),
            shown_files: HashMap::new(),
            issues: Vec::new(),
            valid: false,
            canvas: Canvas::default(),
            committed: Doc::default(),
            undo: Vec::new(),
            redo: Vec::new(),
            next_id: 1,
            pending: HashMap::new(),
            outbox: Vec::new(),
            engine_up: false,
            seen: Doc::default(),
            changed_at: Instant::now(),
            validated: None,
            thumbs: HashMap::new(),
            textures: HashMap::new(),
            busy_node: None,
            busy_text: None,
            done_nodes: Vec::new(),
            run_errors: HashMap::new(),
            progress: (0, 0),
            stopping: false,
            presets: Vec::new(),
            save_dialog: None,
            delete_dialog: None,
            session,
            session_doc: Doc::default(),
            initial: Some(saved.unwrap_or(fallback)),
            note: None,
        }
    }

    pub fn ready(&self) -> bool {
        !self.catalog.0.is_empty()
    }

    // ----------------------------------------------------------- documents

    /// Remplace le workflow affiché (l'ancien reste accessible par Annuler).
    fn open(&mut self, doc: Doc) {
        self.doc = doc;
        self.selected = None;
        self.tools = inspector::Tools::default();
        self.file_status.clear();
        self.canvas.fit();
    }

    /// Ouvre un document JSON en gardant les images déjà chargées.
    pub fn open_json(&mut self, lang: Lang, v: &Value, name: Option<&str>) {
        match Doc::from_json(v, &self.catalog) {
            Ok(mut doc) => {
                doc.adopt_files(&self.doc, &self.catalog);
                if let Some(name) = name {
                    doc.name = name.to_string();
                }
                self.say(format!("{}{}", t(lang, "preset_loaded"), doc.name), GREEN);
                self.open(doc);
            }
            Err(e) => self.say(format!("{}{e}", t(lang, "bad_workflow")), RED),
        }
    }

    fn open_file(&mut self, lang: Lang, path: &Path) {
        let read = std::fs::read_to_string(path)
            .map_err(|e| e.to_string())
            .and_then(|s| {
                serde_json::from_str::<Value>(s.trim_start_matches('\u{feff}'))
                    .map_err(|e| e.to_string())
            });
        let name = path.file_stem().map(|s| s.to_string_lossy().to_string());
        match read {
            Ok(v) => self.open_json(lang, &v, name.as_deref()),
            Err(e) => self.say(format!("{}{e}", t(lang, "bad_workflow")), RED),
        }
    }

    /// Fichiers déposés dans la fenêtre : les images vont dans la brique
    /// Charger visée (sous le pointeur, choisie, ou la première ; créée s'il
    /// n'y en a pas), un .json s'ouvre comme workflow.
    pub fn drop_files(&mut self, lang: Lang, files: &[PathBuf], at: Option<egui::Pos2>) {
        if !self.ready() {
            return;
        }
        let ext = |p: &Path| {
            p.extension()
                .map(|e| e.to_string_lossy().to_lowercase())
                .unwrap_or_default()
        };
        let known: Vec<String> = self
            .catalog
            .0
            .iter()
            .filter(|s| s.is_source())
            .flat_map(|s| s.params.iter().flat_map(|p| p.extensions.clone()))
            .collect();
        let mut images: Vec<String> = Vec::new();
        let mut ignored: Vec<String> = Vec::new();
        for f in files {
            if known.contains(&ext(f)) {
                let f = f.to_string_lossy().to_string();
                if !images.contains(&f) {
                    images.push(f);
                }
            } else if ext(f) != "json" {
                ignored.push(text::file_name(&f.to_string_lossy()));
            }
        }
        let workflow = files.iter().find(|f| ext(f) == "json");
        if let Some(w) = workflow {
            self.open_file(lang, w);
        }
        if images.is_empty() {
            if !ignored.is_empty() {
                let list = ignored.join(", ");
                self.say(format!("{}{list}", t(lang, "ignored")), ORANGE);
            }
            return;
        }
        let sources = self.doc.sources(&self.catalog);
        let chosen = self.selected.as_ref().and_then(Selection::node);
        let target = at
            .and_then(|p| self.canvas.source_at(&self.doc, &self.catalog, p))
            .or_else(|| sources.iter().find(|s| Some(s.as_str()) == chosen).cloned())
            .or_else(|| sources.first().cloned())
            .or_else(|| {
                let spec = self.catalog.0.iter().find(|s| s.is_source())?.type_.clone();
                let spot = at
                    .map(|p| self.canvas.to_world(p))
                    .unwrap_or_else(|| self.canvas.free_spot(&self.doc));
                Some(self.doc.add(&spec, spot))
            });
        let Some(id) = target else { return };
        if let Some(n) = self.doc.node_mut(&id) {
            n.set_paths(&images);
        }
        self.shown_files.remove(&id);
        self.file_status.clear();
        self.run_errors.clear();
        self.selected = Some(Selection::Node(id));
        let mut words = match images.as_slice() {
            [one] => format!("{}{}", t(lang, "loaded_one"), text::file_name(one)),
            many => format!("{}{}", t(lang, "loaded_many"), many.len()),
        };
        if !ignored.is_empty() {
            words += &format!(" — {}{}", t(lang, "ignored"), ignored.join(", "));
        }
        self.say(words, if ignored.is_empty() { GREEN } else { ORANGE });
    }

    fn say(&mut self, text: String, color: Color32) {
        self.note = Some((text, None, color));
    }

    // ---------------------------------------------------------- annulation

    /// Range l'état précédent dans l'historique une fois le geste fini : un
    /// curseur glissé ou une brique déplacée ne fait qu'une étape.
    fn commit(&mut self) {
        if self.doc == self.committed {
            return;
        }
        let before = std::mem::replace(&mut self.committed, self.doc.clone());
        if !before.nodes.is_empty() {
            self.undo.push(before);
            if self.undo.len() > UNDO_MAX {
                self.undo.remove(0);
            }
        }
        self.redo.clear();
    }

    fn step(&mut self, back: bool) {
        self.commit();
        let (from, to) = if back {
            (&mut self.undo, &mut self.redo)
        } else {
            (&mut self.redo, &mut self.undo)
        };
        if let Some(doc) = from.pop() {
            to.push(std::mem::replace(&mut self.doc, doc));
            self.committed = self.doc.clone();
            let lost = match &self.selected {
                Some(Selection::Node(id)) => self.doc.node(id).is_none(),
                Some(Selection::Link(id, port)) => {
                    self.doc.node(id).is_none_or(|n| !n.links.contains_key(port))
                }
                None => false,
            };
            if lost {
                self.selected = None;
            }
        }
    }

    // -------------------------------------------------------------- moteur

    fn send(&mut self, request: Request, mut msg: Value) {
        let id = self.next_id;
        self.next_id += 1;
        msg["id"] = json!(id);
        self.pending.insert(id, request);
        self.outbox.push(msg);
    }

    fn waiting(&self, test: impl Fn(&Request) -> bool) -> bool {
        self.pending.values().any(test)
    }

    /// Requêtes à envoyer maintenant. `engine` : le moteur est-il là ?
    pub fn poll(&mut self, engine: bool) -> Vec<Value> {
        if engine != self.engine_up {
            self.engine_up = engine;
            // un moteur neuf ne sait rien des requêtes de l'ancien
            self.pending.clear();
            self.outbox.clear();
            self.mode = Mode::Idle;
            self.busy_node = None;
            self.stopping = false;
            self.validated = None;
            self.thumbs.retain(|_, t| t.state == ThumbState::Ready);
            if engine {
                self.send(Request::Nodes, json!({"op": "nodes"}));
                self.send(Request::Presets, json!({"op": "presets"}));
            }
        }
        if !engine {
            return Vec::new();
        }
        if self.ready() {
            self.autosave();
            if self.doc != self.seen {
                self.seen = self.doc.clone();
                self.changed_at = Instant::now();
            }
            if self.changed_at.elapsed() >= SETTLE {
                self.refresh();
            }
        }
        std::mem::take(&mut self.outbox)
    }

    /// Demande ce qui n'est plus à jour : validation, grand aperçu, puis une
    /// vignette à la fois — un réglage qui bouge ne crée pas d'embouteillage.
    fn refresh(&mut self) {
        if self.validated.as_ref() != Some(&self.doc)
            && !self.waiting(|r| matches!(r, Request::Validate))
        {
            self.validated = Some(self.doc.clone());
            let doc = self.doc.to_json(&self.catalog);
            self.send(Request::Validate, json!({"op": "validate", "workflow": doc}));
        }
        // les aperçus ne portent que sur l'image choisie
        let seen = self.preview_doc();
        let doc = seen.to_json(&self.catalog);
        if self.waiting(|r| matches!(r, Request::Preview(..))) {
            return;
        }
        let stale = |s: &Self, id: &str| {
            s.thumbs
                .get(id)
                .is_none_or(|t| t.signature != seen.signature(id))
        };
        let shown = self
            .selected
            .as_ref()
            .and_then(Selection::node)
            .and_then(|id| self.preview_node(id))
            .filter(|id| self.doc.ready(id, &self.catalog));
        let mut wanted = None;
        if let Some(id) = shown {
            let signature = seen.signature(&id);
            let blocked = self
                .thumbs
                .get(&id)
                .is_some_and(|t| t.signature == signature && t.state != ThumbState::Ready);
            let fresh = self
                .large
                .as_ref()
                .is_some_and(|l| l.node == id && l.signature == signature);
            if !blocked && !fresh {
                wanted = Some((id, signature, true));
            }
        }
        if wanted.is_none() {
            wanted = self
                .doc
                .order()
                .into_iter()
                .filter(|id| {
                    self.spec_of(id).is_some_and(|s| !s.outputs.is_empty())
                        && self.doc.ready(id, &self.catalog)
                })
                .find(|id| stale(self, id))
                .map(|id| {
                    let signature = seen.signature(&id);
                    (id, signature, false)
                });
        }
        if let Some((id, signature, large)) = wanted {
            let side = if large { LARGE_SIDE } else { THUMB_SIDE };
            let msg = json!({"op": "preview", "workflow": doc, "node": id, "max_side": side});
            self.send(Request::Preview(id, signature, large), msg);
        }
    }

    /// Image que montrent les aperçus d'une brique Charger.
    pub(crate) fn shown_file(&self, id: &str) -> Option<String> {
        let paths = self.doc.node(id)?.paths();
        self.shown_files
            .get(id)
            .filter(|p| paths.contains(p))
            .or(paths.first())
            .cloned()
    }

    /// Le document tel que le voient les aperçus : chaque brique Charger
    /// réduite à son image choisie. Ajouter des images à la liste ne
    /// recalcule donc rien.
    fn preview_doc(&self) -> Doc {
        let mut doc = self.doc.clone();
        for id in doc.sources(&self.catalog) {
            if let (Some(path), Some(n)) = (self.shown_file(&id), doc.node_mut(&id)) {
                n.set_paths(&[path]);
            }
        }
        doc
    }

    fn spec_of(&self, id: &str) -> Option<&NodeSpec> {
        self.catalog.get(&self.doc.node(id)?.type_)
    }

    /// Le rectangle à garder se trace-t-il sur le grand aperçu ?
    pub(crate) fn draws_rect(&self, id: &str) -> bool {
        let (Some(n), Some(spec)) = (self.doc.node(id), self.spec_of(id)) else {
            return false;
        };
        spec.params
            .iter()
            .any(|p| p.kind == "rect" && n.applies(spec, p))
    }

    /// Brique dont le grand aperçu montre l'image : la brique choisie, ou
    /// celle qui l'alimente quand on trace un rectangle, prend une couleur,
    /// ou regarde une brique d'écriture.
    pub(crate) fn preview_node(&self, id: &str) -> Option<String> {
        let n = self.doc.node(id)?;
        let incoming = self.spec_of(id)?.outputs.is_empty()
            || self.tools.pick.as_deref() == Some(id)
            || self.draws_rect(id);
        if incoming {
            n.links.values().next().map(|l| l.node.clone())
        } else {
            Some(id.to_string())
        }
    }

    fn autosave(&mut self) {
        if self.doc == self.session_doc
            || self.changed_at.elapsed() < AUTOSAVE
            || self.canvas.active()
        {
            return;
        }
        self.save_session();
    }

    /// Garde le travail en cours (aussi appelé à la fermeture).
    pub fn save_session(&mut self) {
        if !self.ready() || self.doc.nodes.is_empty() || self.doc == self.session_doc {
            return;
        }
        self.session_doc = self.doc.clone();
        if let Some(path) = &self.session {
            let _ = write_json(path, &self.doc.to_json(&self.catalog));
        }
    }

    fn extract(&mut self, id: String) {
        if self.mode != Mode::Idle || !self.engine_up {
            return;
        }
        let doc = self.preview_doc().to_json(&self.catalog);
        self.mode = Mode::Extracting;
        self.busy_node = Some(id.clone());
        self.busy_text = None;
        self.run_errors.clear();
        self.done_nodes.clear();
        self.send(
            Request::Extract(id.clone()),
            json!({"op": "preview", "workflow": doc, "node": id,
                   "max_side": THUMB_SIDE, "allow_slow": true}),
        );
    }

    fn run(&mut self) {
        if !self.can_run() {
            return;
        }
        self.mode = Mode::Running;
        self.stopping = false;
        self.busy_node = None;
        self.busy_text = None;
        self.done_nodes.clear();
        self.run_errors.clear();
        self.file_status.clear();
        self.progress = (0, 0);
        self.note = None;
        let doc = self.doc.to_json(&self.catalog);
        // l'image montrée reste en cache : ses aperçus sont à jour d'office
        let keep: Vec<String> = self
            .doc
            .sources(&self.catalog)
            .iter()
            .filter_map(|id| self.shown_file(id))
            .collect();
        self.send(Request::Run, json!({"op": "run", "workflow": doc, "keep": keep}));
    }

    fn can_run(&self) -> bool {
        self.engine_up
            && self.mode == Mode::Idle
            && self.valid
            && self.validated.as_ref() == Some(&self.doc)
    }

    /// Premier appel : arrêt propre entre deux briques. Second : le moteur
    /// doit être relancé (rend true).
    fn stop(&mut self, lang: Lang) -> bool {
        if self.stopping {
            return true;
        }
        self.stopping = true;
        self.outbox.push(json!({"op": "cancel", "id": 0}));
        self.say(t(lang, "stopping").into(), ORANGE);
        false
    }

    /// Le moteur a été relancé : le dire.
    pub fn engine_restarted(&mut self, lang: Lang) {
        self.engine_up = false;
        self.pending.clear();
        self.mode = Mode::Idle;
        self.busy_node = None;
        self.stopping = false;
        self.say(t(lang, "engine_reset").into(), ORANGE);
    }

    /// Traite un message du moteur ; false s'il ne concerne pas cette vue.
    pub fn handle(&mut self, ctx: &egui::Context, lang: Lang, v: &Value) -> bool {
        let Some(id) = v.get("id").and_then(Value::as_u64) else { return false };
        let Some(request) = self.pending.get(&id).cloned() else { return true };
        let event = v.get("event").and_then(Value::as_str);
        let ok = v.get("ok").and_then(Value::as_bool).unwrap_or(false);
        let error = || v.get("error").and_then(Value::as_str).unwrap_or("?").to_string();
        let started = v.get("started").and_then(Value::as_bool).unwrap_or(false);
        if !started && matches!(event, None | Some("run_done" | "preview_done" | "preview_error")) {
            self.pending.remove(&id);
        }
        if let Some(event) = event {
            self.on_event(ctx, lang, &request, event, v);
            return true;
        }
        match request {
            Request::Nodes if ok => match Catalog::from_value(&v["nodes"]) {
                Ok(c) => {
                    self.catalog = c;
                    self.first_document(lang);
                }
                Err(e) => self.say(e, RED),
            },
            Request::Validate if ok => {
                self.valid = v["valid"] == json!(true);
                self.issues = ["errors", "warnings"]
                    .iter()
                    .flat_map(|k| v[*k].as_array().cloned().unwrap_or_default())
                    .map(|i| {
                        let text = |k: &str| i[k].as_str().unwrap_or("").to_string();
                        Issue {
                            node: i["node"].as_str().map(str::to_string),
                            code: text("code"),
                            message: text("message"),
                            blocking: i["level"] == "error",
                        }
                    })
                    .collect();
            }
            Request::Preview(node, signature, large) => {
                self.on_preview(ctx, node, signature, large, ok, v);
            }
            Request::Extract(_) | Request::Run if !ok => {
                self.mode = Mode::Idle;
                self.busy_node = None;
                self.say(error(), RED);
            }
            Request::Presets if ok => {
                let list = v["presets"].as_array().cloned().unwrap_or_default();
                self.presets = list
                    .iter()
                    .map(|p| Preset {
                        name: p["name"].as_str().unwrap_or("").into(),
                        description: p["description"].as_str().unwrap_or("").into(),
                        builtin: p["builtin"] == json!(true),
                    })
                    .collect();
            }
            Request::Preset(name) if ok => self.open_json(lang, &v["workflow"], Some(&name)),
            Request::PresetSave(name) if ok => {
                self.say(format!("{}{name}", t(lang, "preset_saved")), GREEN);
                self.send(Request::Presets, json!({"op": "presets"}));
            }
            Request::PresetDelete(name) if ok => {
                self.say(format!("{}{name}", t(lang, "preset_deleted")), GREEN);
                self.send(Request::Presets, json!({"op": "presets"}));
            }
            Request::Extract(_) | Request::Run => {} // « started »
            _ => self.say(error(), RED),
        }
        true
    }

    /// Le catalogue vient d'arriver : ouvre le travail gardé.
    fn first_document(&mut self, lang: Lang) {
        let Some(v) = self.initial.take() else { return };
        match Doc::from_json(&v, &self.catalog) {
            Ok(doc) => {
                self.committed = doc.clone();
                self.session_doc = doc.clone();
                self.open(doc);
            }
            Err(e) => self.say(format!("{}{e}", t(lang, "bad_workflow")), RED),
        }
    }

    fn on_preview(
        &mut self,
        ctx: &egui::Context,
        node: String,
        signature: String,
        large: bool,
        ok: bool,
        v: &Value,
    ) {
        let image = v["png_b64"].as_str().map(crate::app::decode_rgba);
        let state = match image {
            _ if !ok => ThumbState::Failed(
                v["node"].as_str().map(str::to_string),
                v["error"].as_str().unwrap_or("?").to_string(),
            ),
            None => ThumbState::Pending,
            Some(Err(e)) => ThumbState::Failed(Some(node.clone()), e),
            Some(Ok(rgba)) => {
                if large {
                    let dim = |i: usize, d: u32| v["size"][i].as_i64().map_or(d as i32, |x| x as i32);
                    self.large = Some(Large {
                        tex: crate::app::make_texture(ctx, "flow-large", &rgba),
                        size: [dim(0, rgba.width()), dim(1, rgba.height())],
                        rgba,
                        node,
                        signature,
                    });
                    return; // la vignette a sa propre taille
                }
                let tex = crate::app::make_texture(ctx, &format!("flow-{node}"), &rgba);
                self.textures.insert(node.clone(), tex);
                ThumbState::Ready
            }
        };
        self.thumbs.insert(node, Thumb { signature, state });
    }

    fn on_event(
        &mut self,
        ctx: &egui::Context,
        lang: Lang,
        request: &Request,
        event: &str,
        v: &Value,
    ) {
        let node = v["node"].as_str().map(str::to_string);
        match event {
            "item_start" => {
                let n = |k: &str| v[k].as_u64().unwrap_or(0) as usize;
                self.progress = (n("index") + 1, n("total"));
                self.done_nodes.clear();
            }
            "node_start" => {
                self.busy_node = node;
                self.busy_text = None;
            }
            "node_progress" => {
                let download = v["phase"] == "download";
                self.busy_text = Some(t(lang, if download { "downloading" } else { "working" }));
            }
            "node_done" => {
                if matches!(request, Request::Run) {
                    self.done_nodes.extend(node);
                }
                self.busy_node = None;
            }
            "node_error" => {
                if let Some(n) = node {
                    let e = v["error"].as_str().unwrap_or("?").to_string();
                    self.run_errors.insert(n, e);
                }
                self.busy_node = None;
            }
            "item_done" => {
                let path = v["path"].as_str().unwrap_or("").to_string();
                let written = v["written"].as_array().map_or(0, Vec::len);
                let failed: Vec<&str> = v["errors"]
                    .as_array()
                    .map(|a| a.iter().filter_map(|e| e["error"].as_str()).collect())
                    .unwrap_or_default();
                if v["status"] == "ok" {
                    self.file_status.insert(path, FileStatus::Done(written));
                } else if v["status"] == "error" {
                    self.file_status.insert(path, FileStatus::Failed(failed.join("\n")));
                }
            }
            "preview_done" => {
                self.finish_long();
                if let Request::Extract(id) = request {
                    let signature = self.preview_doc().signature(id);
                    self.on_preview(ctx, id.clone(), signature, false, true, v);
                    // le réglage a pu changer entre-temps : à revérifier
                    self.thumbs.remove(id);
                }
            }
            "preview_error" => {
                self.finish_long();
                if v["cancelled"] == json!(true) {
                    self.say(t(lang, "stopped").into(), ORANGE);
                } else {
                    let e = v["error"].as_str().unwrap_or("?").to_string();
                    self.say(e, RED);
                }
            }
            "run_done" => {
                self.finish_long();
                self.on_report(lang, &v["report"]);
            }
            _ => {}
        }
    }

    /// Fin d'un calcul long : ce qui attendait l'IA est redemandé.
    fn finish_long(&mut self) {
        self.mode = Mode::Idle;
        self.busy_node = None;
        self.busy_text = None;
        self.stopping = false;
        self.thumbs.retain(|_, t| t.state == ThumbState::Ready);
    }

    fn on_report(&mut self, lang: Lang, report: &Value) {
        let items = report["items"].as_array().cloned().unwrap_or_default();
        let list = |k: &str, f: fn(&Value) -> Option<String>| -> Vec<String> {
            items
                .iter()
                .flat_map(|i| i[k].as_array().cloned().unwrap_or_default())
                .filter_map(|x| f(&x))
                .collect()
        };
        let written = list("written", |w| w.as_str().map(str::to_string));
        let mut detail = written.clone();
        detail.extend(list("notices", |n| n["message"].as_str().map(str::to_string)));
        detail.extend(list("errors", |e| {
            Some(format!("✗ {} : {}", e["node"].as_str()?, e["error"].as_str()?))
        }));
        let failed = report["failed_count"].as_u64().unwrap_or(0);
        let mut words = format!("{} {}", written.len(), t(lang, "written"));
        let (sign, color) = if report["cancelled"] == json!(true) {
            words = format!("{} {words}", t(lang, "stopped"));
            ("⏹", ORANGE)
        } else if report["ok"] == json!(true) {
            ("✓", GREEN)
        } else {
            if failed > 0 {
                words += &format!(", {failed} {}", t(lang, "images_failed"));
            } else if let Some(e) = report["error"].as_str() {
                words = e.to_string();
            }
            ("✗", RED)
        };
        self.note = Some((
            format!("{sign} {words}"),
            (!detail.is_empty()).then(|| detail.join("\n")),
            color,
        ));
    }

    // ------------------------------------------------------------ affichage

    /// Traduit l'état des échanges en ce que montre chaque brique.
    fn update_views(&mut self, lang: Lang) {
        let mut views = HashMap::new();
        for n in &self.doc.nodes {
            let Some(spec) = self.catalog.get(&n.type_) else { continue };
            let mut view = NodeView {
                busy: self.busy_node.as_ref() == Some(&n.id),
                done: self.done_nodes.contains(&n.id),
                error: self.run_errors.get(&n.id).cloned(),
                ..NodeView::default()
            };
            let paths = n.paths();
            if let Some(path) = self.shown_file(&n.id).filter(|_| paths.len() > 1) {
                let at = paths.iter().position(|p| *p == path).unwrap_or(0) + 1;
                let name = text::file_name(&path);
                view.summary = Some(format!("{at}/{} · {name}", paths.len()));
            }
            view.issues = self
                .issues
                .iter()
                .filter(|i| i.node.as_ref() == Some(&n.id))
                .map(|i| (i.blocking, text::issue(lang, &i.code, &i.message)))
                .collect();
            if self.doc.ready(&n.id, &self.catalog) {
                match self.thumbs.get(&n.id).map(|t| &t.state) {
                    Some(ThumbState::Pending) if spec.slow => view.extract = !view.busy,
                    Some(ThumbState::Pending) => view.caption = Some(t(lang, "waiting").into()),
                    Some(ThumbState::Failed(who, e)) => {
                        // le message va sur la brique fautive, pas sur la suite
                        if who.as_ref().is_none_or(|w| *w == n.id) {
                            view.error.get_or_insert(e.clone());
                        } else {
                            view.caption = Some(t(lang, "no_input").into());
                        }
                    }
                    Some(ThumbState::Ready) => view.image = self.textures.get(&n.id).cloned(),
                    None => {
                        view.image = self.textures.get(&n.id).cloned();
                        if view.image.is_none() {
                            view.caption = Some(t(lang, "working").into());
                        }
                    }
                }
                if view.busy && spec.slow {
                    view.caption = Some(self.busy_text.unwrap_or(t(lang, "working")).into());
                }
            } else {
                let source = spec.is_source();
                let words = if source { t(lang, "drop_here") } else { t(lang, "no_input") };
                view.caption = Some(words.into());
            }
            views.insert(n.id.clone(), view);
        }
        self.views = views;
    }

    pub fn ui(&mut self, ui: &mut egui::Ui, lang: Lang) -> Vec<Demand> {
        let mut demands = Vec::new();
        if !self.ready() {
            egui::CentralPanel::default().show(ui, |ui| {
                ui.centered_and_justified(|ui| ui.label(t(lang, "engine_wait")));
            });
            return demands;
        }
        self.update_views(lang);
        self.toolbar(ui, lang, &mut demands);
        self.dialogs(ui.ctx(), lang);

        let mut actions = egui::Panel::right("flow-inspector")
            .resizable(true)
            .default_size(340.0)
            .size_range(300.0..=720.0)
            .show(ui, |ui| {
                egui::ScrollArea::vertical()
                    .auto_shrink(false)
                    .show(ui, |ui| self.inspector(ui, lang))
                    .inner
            })
            .inner;
        let frame = egui::Frame::NONE;
        egui::CentralPanel::default().frame(frame).show(ui, |ui| {
            actions.extend(self.canvas.show(
                ui,
                lang,
                &self.catalog,
                &mut self.doc,
                &mut self.selected,
                &self.views,
                self.mode != Mode::Idle,
            ));
        });
        for a in actions {
            match a {
                Action::Extract(id) => self.extract(id),
                Action::Note(words) => self.say(words.into(), ORANGE),
            }
        }
        if self.save_dialog.is_none() && self.delete_dialog.is_none() {
            self.keys(ui.ctx());
        }
        let (down, typing) = (
            ui.input(|i| i.pointer.any_down()),
            ui.ctx().text_edit_focused(),
        );
        if !down && !typing && !self.canvas.active() {
            self.commit();
        }
        demands
    }

    fn keys(&mut self, ctx: &egui::Context) {
        use egui::{Key, Modifiers};
        let run = ctx.input_mut(|i| i.consume_key(Modifiers::COMMAND, Key::Enter));
        if run {
            self.run();
        }
        if ctx.text_edit_focused() {
            return;
        }
        let key = |m: Modifiers, k: Key| ctx.input_mut(|i| i.consume_key(m, k));
        if key(Modifiers::COMMAND | Modifiers::SHIFT, Key::Z) || key(Modifiers::COMMAND, Key::Y) {
            self.step(false);
        } else if key(Modifiers::COMMAND, Key::Z) {
            self.step(true);
        }
        if key(Modifiers::COMMAND, Key::D) {
            let new = self
                .selected
                .as_ref()
                .and_then(Selection::node)
                .map(str::to_string)
                .and_then(|id| self.doc.duplicate(&id));
            if let Some(new) = new {
                self.selected = Some(Selection::Node(new));
            }
        }
        if key(Modifiers::NONE, Key::Delete) || key(Modifiers::NONE, Key::Backspace) {
            match self.selected.take() {
                Some(Selection::Node(id)) => self.doc.remove(&self.catalog, &id),
                Some(Selection::Link(id, port)) => {
                    self.doc.disconnect(&id, &port);
                }
                None => {}
            }
        }
        if key(Modifiers::NONE, Key::F) {
            self.canvas.fit();
        }
        if !self.canvas.active() && key(Modifiers::NONE, Key::Escape) {
            self.selected = None;
            self.tools.pick = None;
        }
    }

    /// Ajout depuis la barre : à la suite de la brique choisie si possible.
    fn add_node(&mut self, type_: &str) {
        let chosen = self
            .selected
            .as_ref()
            .and_then(Selection::node)
            .map(str::to_string);
        let id = chosen
            .and_then(|after| self.doc.add_after(&self.catalog, type_, &after))
            .unwrap_or_else(|| {
                let spot = self.canvas.free_spot(&self.doc);
                self.doc.add(type_, spot)
            });
        self.canvas.reveal(&self.doc, &self.catalog, &id);
        self.selected = Some(Selection::Node(id));
    }

    fn toolbar(&mut self, ui: &mut egui::Ui, lang: Lang, demands: &mut Vec<Demand>) {
        egui::Panel::top("flow-bar").show(ui, |ui| {
            ui.add_space(4.0);
            ui.horizontal(|ui| {
                ui.menu_button(t(lang, "add"), |ui| {
                    let mut wanted = None;
                    for spec in &self.catalog.0 {
                        if canvas::node_button(ui, lang, spec).clicked() {
                            wanted = Some(spec.type_.clone());
                            ui.close();
                        }
                    }
                    if let Some(w) = wanted {
                        self.add_node(&w);
                    }
                });
                ui.menu_button(t(lang, "presets"), |ui| self.preset_menu(ui, lang));
                ui.separator();
                let can = !self.undo.is_empty() || self.doc != self.committed;
                if ui
                    .add_enabled(can, egui::Button::new("⟲"))
                    .on_hover_text(t(lang, "undo"))
                    .clicked()
                {
                    self.step(true);
                }
                if ui
                    .add_enabled(!self.redo.is_empty(), egui::Button::new("⟳"))
                    .on_hover_text(t(lang, "redo"))
                    .clicked()
                {
                    self.step(false);
                }
                if ui.button(t(lang, "fit_short")).on_hover_text(t(lang, "fit")).clicked() {
                    self.canvas.fit();
                }
                if ui.button(t(lang, "arrange")).clicked() {
                    self.doc.arrange();
                    self.canvas.fit();
                }
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    if self.mode == Mode::Idle {
                        let blocking: Vec<String> = self
                            .issues
                            .iter()
                            .filter(|i| i.blocking)
                            .map(|i| text::issue(lang, &i.code, &i.message))
                            .collect();
                        let on = self.can_run();
                        let words = egui::RichText::new(t(lang, "run")).strong();
                        let mut button = egui::Button::new(words);
                        if on {
                            button = egui::Button::new(
                                egui::RichText::new(t(lang, "run")).strong().color(Color32::WHITE),
                            )
                            .fill(Color32::from_rgb(42, 132, 84));
                        }
                        let resp = ui
                            .add_enabled(on, button)
                            .on_hover_text(t(lang, "run_hint"))
                            .on_disabled_hover_text(blocking.join("\n"));
                        if resp.clicked() {
                            self.run();
                        }
                    } else {
                        let label = t(lang, if self.stopping { "force" } else { "stop" });
                        let words = egui::RichText::new(label).color(RED);
                        if ui.button(words).clicked() && self.stop(lang) {
                            demands.push(Demand::RestartEngine);
                        }
                        let words = match (self.mode, self.progress) {
                            (Mode::Running, (i, n)) if n > 0 => {
                                format!("{} {i}/{n}", t(lang, "running"))
                            }
                            _ => self.busy_text.unwrap_or(t(lang, "working")).to_string(),
                        };
                        ui.colored_label(BLUE, words);
                    }
                });
            });
            ui.add_space(4.0);
        });
    }

    // ------------------------------------------------------------- presets

    fn preset_menu(&mut self, ui: &mut egui::Ui, lang: Lang) {
        ui.set_min_width(230.0);
        let mut load = None;
        let mut delete = None;
        for (title, builtin) in [(t(lang, "builtin"), true), (t(lang, "mine"), false)] {
            ui.weak(title);
            let mut any = false;
            for p in self.presets.iter().filter(|p| p.builtin == builtin) {
                any = true;
                ui.horizontal(|ui| {
                    if !builtin
                        && ui.small_button("🗑").on_hover_text(t(lang, "delete")).clicked()
                    {
                        delete = Some(p.name.clone());
                        ui.close();
                    }
                    let mut resp = ui.button(&p.name);
                    if !p.description.is_empty() {
                        resp = resp.on_hover_text(&p.description);
                    }
                    if resp.clicked() {
                        load = Some(p.name.clone());
                        ui.close();
                    }
                });
            }
            if !any {
                ui.weak(t(lang, "none_mine"));
            }
            ui.separator();
        }
        if ui.button(t(lang, "save_as")).clicked() {
            let taken = self
                .presets
                .iter()
                .any(|p| p.builtin && p.name == self.doc.name);
            self.save_dialog = Some(SaveDialog {
                name: if taken { String::new() } else { self.doc.name.clone() },
                description: if taken { String::new() } else { self.doc.description.clone() },
            });
            ui.close();
        }
        ui.separator();
        if ui.button(t(lang, "open_file")).clicked() {
            ui.close();
            if let Some(p) = rfd::FileDialog::new().add_filter("JSON", &["json"]).pick_file() {
                self.open_file(lang, &p);
            }
        }
        if ui.button(t(lang, "save_file")).clicked() {
            ui.close();
            let picked = rfd::FileDialog::new()
                .add_filter("JSON", &["json"])
                .set_file_name("workflow.json")
                .save_file();
            if let Some(p) = picked {
                match write_json(&p, &self.doc.to_json(&self.catalog)) {
                    Ok(()) => self.say(format!("{}{}", t(lang, "file_saved"), p.display()), GREEN),
                    Err(e) => self.say(e.to_string(), RED),
                }
            }
        }
        if let Some(name) = load {
            self.send(
                Request::Preset(name.clone()),
                json!({"op": "preset", "name": name}),
            );
        }
        if delete.is_some() {
            self.delete_dialog = delete;
        }
    }

    fn dialogs(&mut self, ctx: &egui::Context, lang: Lang) {
        if let Some(mut d) = self.save_dialog.take() {
            let exists = self
                .presets
                .iter()
                .any(|p| !p.builtin && p.name.to_lowercase() == d.name.trim().to_lowercase());
            let mut save = false;
            let modal = egui::Modal::new(egui::Id::unique("flow-save")).show(ctx, |ui| {
                ui.set_width(320.0);
                ui.heading(t(lang, "save_as"));
                ui.label(t(lang, "name"));
                ui.add(egui::TextEdit::singleline(&mut d.name).desired_width(f32::INFINITY));
                ui.label(t(lang, "description"));
                ui.add(egui::TextEdit::singleline(&mut d.description).desired_width(f32::INFINITY));
                ui.weak(t(lang, "save_note"));
                if exists {
                    ui.colored_label(ORANGE, t(lang, "exists"));
                }
                ui.add_space(6.0);
                ui.horizontal(|ui| {
                    let label = t(lang, if exists { "replace" } else { "save" });
                    let named = !d.name.trim().is_empty();
                    save = ui.add_enabled(named, egui::Button::new(label)).clicked();
                    ui.button(t(lang, "cancel")).clicked()
                })
                .inner
            });
            if save {
                let name = d.name.trim().to_string();
                self.doc.name = name.clone();
                self.doc.description = d.description.trim().to_string();
                let msg = json!({"op": "preset_save", "name": name,
                                 "description": self.doc.description, "overwrite": exists,
                                 "workflow": self.doc.to_json(&self.catalog)});
                self.send(Request::PresetSave(name), msg);
            } else if !modal.inner && !modal.should_close() {
                self.save_dialog = Some(d);
            }
        }
        if let Some(name) = self.delete_dialog.take() {
            let mut delete = false;
            let modal = egui::Modal::new(egui::Id::unique("flow-delete")).show(ctx, |ui| {
                ui.set_width(300.0);
                ui.heading(&name);
                ui.label(t(lang, "delete_preset"));
                ui.add_space(6.0);
                ui.horizontal(|ui| {
                    delete = ui.button(t(lang, "delete")).clicked();
                    ui.button(t(lang, "cancel")).clicked()
                })
                .inner
            });
            if delete {
                let msg = json!({"op": "preset_delete", "name": name});
                self.send(Request::PresetDelete(name), msg);
            } else if !modal.inner && !modal.should_close() {
                self.delete_dialog = Some(name);
            }
        }
    }
}

fn write_json(path: &Path, v: &Value) -> std::io::Result<()> {
    if let Some(dir) = path.parent() {
        std::fs::create_dir_all(dir)?;
    }
    let mut text = serde_json::to_string_pretty(v).map_err(std::io::Error::other)?;
    text.push('\n');
    // jamais de fichier à moitié écrit
    let tmp = path.with_extension("json.tmp");
    std::fs::write(&tmp, text)?;
    std::fs::rename(&tmp, path)
}

#[cfg(test)]
mod tests;
