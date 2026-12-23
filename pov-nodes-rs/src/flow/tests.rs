//! La vue sans fenêtre ni moteur : vrais événements de souris et de clavier,
//! réponses du serveur simulées.

use base64::Engine as _;
use eframe::egui::{Event, Key, Modifiers, PointerButton, Pos2, RawInput, Rect, Vec2};

use super::model::tests::{catalog, chain};
use super::*;

const L: Lang = Lang::Fr;

struct Bench {
    ctx: egui::Context,
    flow: FlowView,
    time: f64,
    demands: Vec<Demand>,
    size: Vec2,
}

fn at(p: Pos2) -> Event {
    Event::PointerMoved(p)
}

fn button(pos: Pos2, button: PointerButton, pressed: bool) -> Event {
    Event::PointerButton { pos, button, pressed, modifiers: Modifiers::NONE }
}

impl Bench {
    /// Vue prête : catalogue reçu, chaîne src → crop → out affichée.
    fn new() -> Bench {
        let flow = FlowView::new(None, chain().to_json(&catalog()));
        let mut b = Bench {
            ctx: egui::Context::default(),
            flow,
            time: 0.0,
            demands: vec![],
            size: Vec2::new(1200.0, 700.0),
        };
        b.flow.catalog = catalog();
        let first = b.flow.initial.take().unwrap();
        b.flow.start_with(L, &first);
        b.flow.engine_up = true;
        b.frame(vec![]);
        b.frame(vec![]);
        b
    }

    fn frame(&mut self, events: Vec<Event>) {
        self.time += 0.05;
        let input = RawInput {
            screen_rect: Some(Rect::from_min_size(Pos2::ZERO, self.size)),
            time: Some(self.time),
            events,
            ..Default::default()
        };
        let (flow, demands) = (&mut self.flow, &mut self.demands);
        let out = self.ctx.run_ui(input, |ui| demands.extend(flow.ui(ui, L)));
        out.drop_without_applying_deltas();
    }

    fn key(&mut self, key: Key, modifiers: Modifiers) {
        for pressed in [true, false] {
            let e = Event::Key { key, physical_key: None, pressed, repeat: false, modifiers };
            self.frame(vec![e]);
        }
    }

    fn click(&mut self, p: Pos2, b: PointerButton) {
        self.time += 1.0; // jamais un double-clic
        self.frame(vec![at(p)]);
        self.frame(vec![button(p, b, true)]);
        self.frame(vec![button(p, b, false)]);
        self.frame(vec![]);
    }

    fn drag(&mut self, a: Pos2, b: Pos2) {
        self.frame(vec![at(a)]);
        self.frame(vec![button(a, PointerButton::Primary, true)]);
        for i in 1..=5 {
            self.frame(vec![at(a + (b - a) * (i as f32 / 5.0))]);
        }
        self.frame(vec![button(b, PointerButton::Primary, false)]);
        self.frame(vec![]);
        self.frame(vec![]);
    }

    fn wait(&mut self, seconds: f64) {
        let end = self.time + seconds;
        while self.time < end {
            self.frame(vec![]);
        }
    }

    /// Glisse de a vers b, attend au-dessus, puis lâche.
    fn drag_and_hold(&mut self, a: Pos2, b: Pos2, seconds: f64) {
        self.frame(vec![at(a)]);
        self.frame(vec![button(a, PointerButton::Primary, true)]);
        for i in 1..=4 {
            self.frame(vec![at(a + (b - a) * (i as f32 / 4.0))]);
        }
        self.wait(seconds);
        self.frame(vec![button(b, PointerButton::Primary, false)]);
        self.wait(0.15);
    }

    fn rect(&self, id: &str) -> Rect {
        let f = &self.flow;
        f.canvas.node_rect(&f.doc, &f.catalog, id).unwrap()
    }

    fn port(&self, id: &str, port: &str, output: bool) -> Pos2 {
        let f = &self.flow;
        f.canvas.port_pos(&f.doc, &f.catalog, id, port, output).unwrap()
    }

    fn head(&self, id: &str) -> Pos2 {
        let f = &self.flow;
        let r = f.canvas.node_rect(&f.doc, &f.catalog, id).unwrap();
        r.min + Vec2::new(r.width() / 2.0, 12.0 * f.canvas.zoom)
    }

    /// Laisse passer le délai de stabilité et rend les requêtes.
    fn poll(&mut self) -> Vec<Value> {
        let mut out = self.flow.poll(true);
        self.flow.changed_at = Instant::now() - Duration::from_secs(5);
        out.extend(self.flow.poll(true));
        out
    }

    fn reply(&mut self, to: &Value, mut v: Value) {
        v["id"] = to["id"].clone();
        assert!(self.flow.handle(&self.ctx, L, &v));
    }

    fn note(&self) -> &str {
        self.flow.note.as_ref().map_or("", |n| &n.0)
    }
}

fn op<'a>(all: &'a [Value], name: &str) -> &'a Value {
    all.iter().find(|v| v["op"] == name).unwrap_or_else(|| panic!("{name} absent de {all:?}"))
}

fn png() -> String {
    let mut bytes = std::io::Cursor::new(Vec::new());
    RgbaImage::new(8, 4).write_to(&mut bytes, image::ImageFormat::Png).unwrap();
    base64::engine::general_purpose::STANDARD.encode(bytes.into_inner())
}

#[test]
fn everything_is_visible_at_start() {
    let b = Bench::new();
    for id in ["src", "crop", "out"] {
        let r = b.flow.canvas.node_rect(&b.flow.doc, &b.flow.catalog, id).unwrap();
        assert!(b.flow.canvas.rect.contains_rect(r), "{id}");
    }
    assert!(!b.flow.canvas.active());
}

#[test]
fn moving_a_node_is_one_undo_step() {
    let mut b = Bench::new();
    let before = b.flow.doc.clone();
    let p = b.head("crop");
    b.drag(p, p + Vec2::new(60.0, 90.0));
    let moved = b.flow.doc.node("crop").unwrap().pos;
    let z = b.flow.canvas.zoom;
    // au plus près du geste, mais sur la grille
    let wanted = before.node("crop").unwrap().pos[0] + 60.0 / z;
    assert!((moved[0] - wanted).abs() <= model::GRID / 2.0 + 0.5);
    assert_eq!(model::snap(moved), moved);
    assert_eq!(b.flow.undo.len(), 1);
    assert_eq!(b.flow.selected, Some(Selection::Node("crop".into())));
    b.key(Key::Z, Modifiers::COMMAND);
    assert_eq!(b.flow.doc, before);
    b.key(Key::Y, Modifiers::COMMAND);
    assert_eq!(b.flow.doc.node("crop").unwrap().pos, moved);
}

#[test]
fn links_are_drawn_replaced_and_refused_with_the_mouse() {
    let mut b = Bench::new();
    // la sortie de src vers out : remplace crop → out
    let (from, to) = (b.port("src", "image", true), b.port("out", "image", false));
    b.drag(from, to);
    assert_eq!(b.flow.doc.node("out").unwrap().links["image"].node, "src");
    // boucle : crop → … → crop
    let cut = b.flow.doc.add_after(&catalog(), "matte_ai", "crop").unwrap();
    b.flow.canvas.fit();
    b.frame(vec![]);
    b.frame(vec![]);
    let before = b.flow.doc.clone();
    let (from, to) = (b.port(&cut, "image", true), b.port("crop", "image", false));
    b.drag(from, to);
    assert_eq!(b.flow.doc, before);
    assert!(b.note().contains("boucle"), "{}", b.note());
}

#[test]
fn a_link_is_unplugged_by_pulling_its_end() {
    let mut b = Bench::new();
    let end = b.port("out", "image", false);
    b.drag(end, end + Vec2::new(-10.0, 250.0));
    assert!(b.flow.doc.node("out").unwrap().links.is_empty());
    assert!(!b.flow.canvas.active(), "un lien décroché n'ouvre pas de menu");
    b.key(Key::Z, Modifiers::COMMAND);
    assert_eq!(b.flow.doc, chain());
}

#[test]
fn a_link_dropped_on_empty_space_offers_only_possible_nodes() {
    let mut b = Bench::new();
    let from = b.port("src", "image", true);
    let drop = from + Vec2::new(30.0, 230.0);
    b.drag(from, drop);
    assert!(b.flow.canvas.active());
    assert_eq!(b.flow.doc, chain(), "rien n'est ajouté sans choix");
    // premier choix possible : « load » n'a pas d'entrée, donc matte_ai
    b.click(drop + Vec2::new(40.0, 36.0), PointerButton::Primary);
    assert!(!b.flow.canvas.active());
    assert_eq!(b.flow.doc.nodes.len(), 4);
    let new = &b.flow.doc.nodes[3];
    assert_eq!((new.type_.as_str(), new.links["image"].node.as_str()), ("matte_ai", "src"));
    // Échap referme sans rien changer
    let doc = b.flow.doc.clone();
    let from = b.port("src", "image", true);
    b.drag(from, from + Vec2::new(-20.0, 200.0));
    assert!(b.flow.canvas.active());
    b.key(Key::Escape, Modifiers::NONE);
    assert!(!b.flow.canvas.active());
    assert_eq!(b.flow.doc, doc);
}

#[test]
fn links_can_be_selected_and_deleted() {
    let mut b = Bench::new();
    let (a, z) = (b.port("crop", "image", true), b.port("out", "image", false));
    b.click(a + (z - a) / 2.0, PointerButton::Primary);
    assert_eq!(b.flow.selected, Some(Selection::Link("out".into(), "image".into())));
    b.key(Key::Delete, Modifiers::NONE);
    assert!(b.flow.doc.node("out").unwrap().links.is_empty());
}

#[test]
fn deleting_and_duplicating_from_the_keyboard() {
    let mut b = Bench::new();
    let p = b.head("crop");
    b.click(p, PointerButton::Primary);
    b.key(Key::D, Modifiers::COMMAND);
    assert_eq!(b.flow.doc.nodes.len(), 4);
    b.click(p, PointerButton::Primary);
    b.key(Key::Delete, Modifiers::NONE);
    assert!(b.flow.doc.node("crop").is_none());
    assert_eq!(b.flow.doc.node("out").unwrap().links["image"].node, "src");
}

#[test]
fn a_loose_node_dropped_on_a_link_joins_the_chain() {
    let mut b = Bench::new();
    b.flow.doc.add("matte_ai", [0.0, 260.0]);
    b.flow.canvas.fit();
    b.frame(vec![]);
    b.frame(vec![]);
    let (a, z) = (b.port("src", "image", true), b.port("crop", "image", false));
    let grab = b.head("matte_ai");
    let r = b.flow.canvas.node_rect(&b.flow.doc, &b.flow.catalog, "matte_ai").unwrap();
    b.drag(grab, a + (z - a) / 2.0 + (grab - r.center()));
    assert_eq!(b.flow.doc.order(), ["src", "matte_ai", "crop", "out"]);
}

#[test]
fn wheel_zooms_around_the_pointer() {
    let mut b = Bench::new();
    let p = b.head("out");
    b.frame(vec![at(p)]);
    let (zoom, world) = (b.flow.canvas.zoom, b.flow.canvas.to_world(p));
    b.frame(vec![Event::MouseWheel {
        unit: egui::MouseWheelUnit::Line,
        source: egui::MouseWheelSource::Wheel,
        delta: Vec2::new(0.0, 3.0),
        phase: egui::TouchPhase::Move,
        modifiers: Modifiers::NONE,
    }]);
    for _ in 0..10 {
        b.frame(vec![]);
    }
    assert!(b.flow.canvas.zoom > zoom);
    let after = b.flow.canvas.to_world(p);
    assert!((after[0] - world[0]).abs() < 0.5 && (after[1] - world[1]).abs() < 0.5);
}

#[test]
fn dropped_files_become_the_source() {
    let mut b = Bench::new();
    let files = |f: &[&str]| f.iter().map(PathBuf::from).collect::<Vec<_>>();
    b.flow.drop_files(L, &files(&["x/été.PNG", "notes.txt", "x/b.jpg"]), None);
    assert_eq!(b.flow.doc.node("src").unwrap().paths(), ["x/été.PNG", "x/b.jpg"]);
    assert!(b.note().contains("notes.txt"));
    // que des fichiers inconnus : rien ne change
    let doc = b.flow.doc.clone();
    b.flow.drop_files(L, &files(&["notes.txt", "dossier"]), None);
    assert_eq!(b.flow.doc, doc);
    // plusieurs sources : celle sous le pointeur, sinon la brique choisie
    let two = b.flow.doc.add("load", [0.0, 300.0]);
    b.flow.canvas.fit();
    b.frame(vec![]);
    let over = b.head(&two);
    b.flow.drop_files(L, &files(&["c.png"]), Some(over));
    assert_eq!(b.flow.doc.node(&two).unwrap().paths(), ["c.png"]);
    b.flow.drop_files(L, &files(&["d.png"]), None);
    assert_eq!(b.flow.doc.node(&two).unwrap().paths(), ["d.png"]);
    assert_eq!(b.flow.doc.node("src").unwrap().paths().len(), 2);
    // aucune source : elle est créée
    b.flow.doc = Doc::default();
    b.flow.selected = None;
    b.flow.drop_files(L, &files(&["e.png"]), None);
    assert_eq!(b.flow.doc.nodes[0].paths(), ["e.png"]);
}

#[test]
fn only_what_changed_is_asked_again() {
    let mut b = Bench::new();
    let all = b.poll();
    op(&all, "validate");
    assert_eq!(op(&all, "preview")["node"], "src");
    assert_eq!(all.iter().filter(|v| v["op"] == "preview").count(), 1);
    assert!(b.poll().is_empty(), "une seule demande à la fois");
    let image = json!({"ok": true, "node": "x", "pending": false, "size": [8, 4], "png_b64": png()});
    b.reply(op(&all, "preview"), image.clone());
    let all = b.poll();
    assert_eq!(op(&all, "preview")["node"], "crop");
    b.reply(op(&all, "preview"), image.clone());
    assert!(b.poll().is_empty(), "une brique d'écriture n'a pas d'aperçu");

    // réglage changé pendant le calcul : la réponse arrivée est périmée
    let pad = |b: &mut Bench, n: i32| {
        let node = b.flow.doc.node_mut("crop").unwrap();
        node.params.insert("padding".into(), json!(n));
    };
    pad(&mut b, 1);
    let first = b.poll();
    pad(&mut b, 2);
    assert!(b.poll().iter().all(|v| v["op"] != "preview"));
    b.reply(op(&first, "preview"), image.clone());
    let again = b.poll();
    assert_eq!(op(&again, "preview")["workflow"]["nodes"]["crop"]["params"]["padding"], 2);
    b.reply(op(&again, "preview"), image);
    assert!(b.poll().iter().all(|v| v["op"] != "preview"));
}

#[test]
fn ai_waits_for_a_click_then_the_chain_follows() {
    let mut b = Bench::new();
    b.flow.doc.add_after(&catalog(), "matte_ai", "src").unwrap();
    let image = json!({"ok": true, "size": [8, 4], "pending": false, "png_b64": png()});
    let all = b.poll();
    b.reply(op(&all, "preview"), image.clone());
    for _ in 0..2 {
        let all = b.poll();
        b.reply(op(&all, "preview"), json!({"ok": true, "pending": true, "png_b64": null}));
    }
    assert!(b.poll().iter().all(|v| v["op"] != "preview"), "l'IA n'est jamais lancée seule");
    b.flow.canvas.fit();
    b.frame(vec![]);
    b.frame(vec![]);
    assert!(b.flow.views["matte_ai"].extract);
    assert!(b.flow.views["crop"].caption.is_some());

    let r = b.flow.canvas.node_rect(&b.flow.doc, &b.flow.catalog, "matte_ai").unwrap();
    let z = b.flow.canvas.zoom;
    b.click(r.min + Vec2::new(92.0, 84.0) * z, PointerButton::Primary);
    let all = b.poll();
    let ask = op(&all, "preview").clone();
    assert_eq!((&ask["allow_slow"], &ask["node"]), (&json!(true), &json!("matte_ai")));
    b.reply(&ask, json!({"ok": true, "started": true}));
    assert_eq!(b.flow.mode, Mode::Extracting);
    b.reply(&ask, json!({"event": "node_start", "node": "matte_ai"}));
    let mut done = image;
    done["event"] = json!("preview_done");
    b.reply(&ask, done);
    assert_eq!(b.flow.mode, Mode::Idle);
    assert_eq!(op(&b.poll(), "preview")["node"], "matte_ai");
}

#[test]
fn a_run_reports_node_by_node() {
    let mut b = Bench::new();
    assert!(!b.flow.can_run(), "pas avant la validation");
    let all = b.poll();
    b.reply(op(&all, "validate"), json!({"ok": true, "valid": true, "errors": [], "warnings": []}));
    b.key(Key::Enter, Modifiers::COMMAND);
    let ask = op(&b.poll(), "run").clone();
    b.reply(&ask, json!({"ok": true, "started": true}));
    b.reply(&ask, json!({"event": "item_start", "index": 0, "total": 1, "path": "a.png"}));
    b.reply(&ask, json!({"event": "node_start", "node": "crop"}));
    b.frame(vec![]);
    assert!(b.flow.views["crop"].busy);
    b.reply(&ask, json!({"event": "node_error", "node": "crop", "error": "ValueError: vide"}));
    b.reply(&ask, json!({"event": "item_done", "path": "a.png", "status": "error",
                         "written": [], "errors": [{"node": "crop", "error": "vide"}]}));
    b.reply(&ask, json!({"event": "run_done", "report": {
        "ok": false, "cancelled": false, "failed_count": 1,
        "items": [{"written": [], "notices": [], "errors": [{"node": "crop", "error": "vide"}]}]}}));
    b.frame(vec![]);
    assert_eq!(b.flow.views["crop"].error.as_deref(), Some("ValueError: vide"));
    assert!(b.note().contains("1 image(s) en échec"), "{}", b.note());
    assert_eq!(b.flow.mode, Mode::Idle);
    // un document modifié n'est plus exécutable avant d'être revérifié
    b.flow.doc.node_mut("crop").unwrap().params.insert("padding".into(), json!(3));
    assert!(!b.flow.can_run());
}

#[test]
fn stopping_twice_restarts_the_engine() {
    let mut b = Bench::new();
    b.flow.valid = true;
    b.flow.validated = Some(b.flow.doc.clone());
    b.flow.run();
    assert!(!b.flow.stop(L));
    op(&b.poll(), "cancel");
    assert!(b.flow.stop(L));
    b.flow.engine_restarted(L);
    assert_eq!(b.flow.mode, Mode::Idle);
    let all = b.flow.poll(true);
    op(&all, "nodes");
    // la réponse d'un moteur disparu est ignorée, sans panique
    assert!(b.flow.handle(&b.ctx, L, &json!({"id": 1, "ok": false})));
    assert!(!b.flow.handle(&b.ctx, L, &json!({"ok": true, "w": 3})), "vue simple");
}

#[test]
fn work_is_kept_between_two_sessions() {
    let dir = std::env::temp_dir().join(format!("povnodes-test-{}", std::process::id()));
    let path = dir.join("workflow.json");
    let open = || {
        let mut f = FlowView::new(Some(path.clone()), chain().to_json(&catalog()));
        f.catalog = catalog();
        let first = f.initial.take().unwrap();
        f.start_with(L, &first);
        f
    };
    let mut f = open();
    f.save_session();
    assert!(!path.exists(), "rien à garder tant que rien n'a changé");
    f.doc.node_mut("src").unwrap().set_paths(&["é.png".into()]);
    f.save_session();
    assert_eq!(open().doc, f.doc);
    std::fs::write(&path, "{abîmé").unwrap();
    assert_eq!(open().doc, chain());
    std::fs::remove_dir_all(&dir).unwrap();
}

#[test]
fn opening_a_preset_can_be_undone() {
    let mut b = Bench::new();
    let before = b.flow.doc.clone();
    let mut preset = chain();
    preset.remove(&catalog(), "crop");
    preset.node_mut("src").unwrap().set_paths(&[]);
    b.flow.open_json(L, &preset.to_json(&catalog()), Some("mien"));
    b.frame(vec![]);
    b.frame(vec![]);
    assert_eq!(b.flow.doc.name, "mien");
    assert_eq!(b.flow.doc.node("src").unwrap().paths(), ["a.png"]);
    b.flow.open_json(L, &json!({"nodes": {"a": {"type": "zzz"}}}), None);
    assert!(b.note().contains("zzz"));
    b.key(Key::Z, Modifiers::COMMAND);
    assert_eq!(b.flow.doc, before);
}

#[test]
fn previews_follow_the_chosen_file_and_runs_take_them_all() {
    let mut b = Bench::new();
    let image = json!({"ok": true, "pending": false, "size": [8, 4], "png_b64": png()});
    let paths = |v: &Value| v["workflow"]["nodes"]["src"]["params"]["paths"].clone();
    let settle = |b: &mut Bench, seen: &mut Vec<Value>| loop {
        let all = b.poll();
        let Some(ask) = all.iter().find(|v| v["op"] == "preview") else { break };
        seen.push(paths(ask));
        b.reply(ask, image.clone());
    };
    b.flow.doc.node_mut("src").unwrap().set_paths(&["a.png".into(), "b.png".into()]);
    let mut seen = Vec::new();
    settle(&mut b, &mut seen);
    assert_eq!(seen, [json!(["a.png"]), json!(["a.png"])]);
    // une image de plus dans la liste : rien à recalculer
    b.flow.doc.node_mut("src").unwrap().set_paths(&["a.png".into(), "b.png".into(), "c.png".into()]);
    settle(&mut b, &mut seen);
    assert_eq!(seen.len(), 2);
    // autre image choisie : toute la chaîne la montre
    b.flow.shown_files.insert("src".into(), "b.png".into());
    settle(&mut b, &mut seen);
    assert_eq!(seen[2..], [json!(["b.png"]), json!(["b.png"])]);
    b.frame(vec![]);
    assert_eq!(b.flow.views["src"].summary.as_deref(), Some("2/3 · b.png"));
    // l'exécution prend tout, et garde l'image montrée en cache
    b.flow.valid = true;
    b.flow.validated = Some(b.flow.doc.clone());
    b.flow.run();
    let run = op(&b.poll(), "run").clone();
    assert_eq!(paths(&run), json!(["a.png", "b.png", "c.png"]));
    assert_eq!(run["keep"], json!(["b.png"]));
    // l'image choisie retirée de la liste : retour à la première
    b.flow.doc.node_mut("src").unwrap().set_paths(&["a.png".into()]);
    assert_eq!(b.flow.shown_file("src").as_deref(), Some("a.png"));
}

fn tile(b: &Bench, type_: &str) -> Pos2 {
    b.ctx.read_response(tile_id(type_)).unwrap().rect.center()
}

#[test]
fn the_palette_adds_by_click_or_by_drag() {
    let mut b = Bench::new();
    let p = b.head("src");
    b.click(p, PointerButton::Primary);
    // clic : à la suite de la brique choisie
    let p = tile(&b, "matte_ai");
    b.click(p, PointerButton::Primary);
    assert_eq!(b.flow.doc.order(), ["src", "matte_ai", "crop", "out"]);
    assert_eq!(b.flow.selected, Some(Selection::Node("matte_ai".into())));
    // glisser dans le vide : posée là, sur la grille, sans lien
    b.flow.canvas.fit();
    b.frame(vec![]);
    b.frame(vec![]);
    let empty = b.flow.canvas.rect.left_top() + Vec2::new(120.0, 60.0);
    let from = tile(&b, "save");
    b.drag(from, empty);
    let new = b.flow.doc.node("save").expect("brique posée");
    assert!(new.links.is_empty());
    assert_eq!(model::snap(new.pos), new.pos);
    let at = b.flow.canvas.to_screen(new.pos);
    assert!(at.distance(empty) < 130.0, "{at:?}");
    assert_eq!(b.flow.selected, Some(Selection::Node("save".into())));
    // glisser sur un lien : elle s'y insère
    let (a, z) = (b.port("crop", "image", true), b.port("out", "image", false));
    let from = tile(&b, "matte_ai");
    b.drag(from, a + (z - a) / 2.0);
    assert_eq!(b.flow.doc.node("out").unwrap().links["image"].node, "matte_ai-2");
    // lâchée hors du canevas : rien
    let count = b.flow.doc.nodes.len();
    let from = tile(&b, "crop");
    b.drag(from, tile(&b, "load"));
    assert_eq!(b.flow.doc.nodes.len(), count);
    // volet replié : plus de cases
    b.flow.palette_open = false;
    b.wait(0.4);
    assert!(b.ctx.read_response(tile_id("crop")).is_none());
}

/// Le vrai catalogue du moteur (tenu à jour par un test Python).
fn real_catalog() -> Catalog {
    let v: Value = serde_json::from_str(include_str!("catalog.json")).unwrap();
    Catalog::from_value(&v["nodes"]).unwrap()
}

#[test]
fn the_side_panel_keeps_its_width_whatever_is_selected() {
    let mut b = Bench::new();
    b.flow.catalog = real_catalog();
    b.flow.doc = Doc::default();
    let types: Vec<String> = b.flow.catalog.0.iter().map(|s| s.type_.clone()).collect();
    for (i, t) in types.iter().enumerate() {
        b.flow.doc.add(t, [i as f32 * 240.0, 0.0]);
    }
    b.flow.selected = None;
    b.flow.panel_auto = false;
    for _ in 0..10 {
        b.frame(vec![]);
    }
    let width = b.flow.inspector_width;
    assert!(width > 250.0);
    for t in &types {
        b.flow.selected = Some(Selection::Node(t.clone()));
        for _ in 0..30 {
            b.frame(vec![]);
        }
        assert_eq!(b.flow.inspector_width, width, "brique {t}");
        // et le contenu ne s'étire pas avec la hauteur de la fenêtre
        let height = b.flow.inspector_height;
        b.size.y = 1500.0;
        b.frame(vec![]);
        b.frame(vec![]);
        assert_eq!(b.flow.inspector_height, height, "brique {t}");
        b.size.y = 700.0;
    }
}

#[test]
fn saving_nodes_show_what_they_would_write() {
    let mut b = Bench::new();
    b.flow.catalog = real_catalog();
    let doc = json!({"version": 2, "nodes": {
        "load": {"type": "load", "params": {"paths": ["a.png"]}},
        "icon": {"type": "save_icon", "in": "load"}}});
    b.flow.doc = Doc::from_json(&doc, &b.flow.catalog).unwrap();
    let image = json!({"ok": true, "pending": false, "size": [8, 4], "png_b64": png()});
    let all = b.poll();
    b.reply(op(&all, "preview"), image.clone());
    let all = b.poll();
    let ask = op(&all, "preview").clone();
    assert_eq!(ask["node"], "icon");
    let mut said = image;
    said["notices"] = json!([{"code": "icon_downscaled", "node": "icon", "message": "réduite"}]);
    b.reply(&ask, said);
    b.frame(vec![]);
    assert_eq!(ask["workflow"]["version"], 2, "sinon le moteur le reprendrait comme ancien");
    let view = &b.flow.views["icon"];
    assert!(view.image.is_some());
    assert_eq!(view.issues, [(false, "réduite".to_string())]);
    // un graphe refusé : l'erreur va sur la brique que la validation nomme
    b.flow.doc.node_mut("icon").unwrap().params.insert("size".into(), json!(9999));
    let all = b.poll();
    let refused = json!({"ok": false, "error": "icon : size hors bornes",
                         "errors": [{"node": "icon", "code": "bad_param"}]});
    b.reply(op(&all, "preview"), refused);
    b.frame(vec![]);
    assert!(b.flow.views["load"].error.is_none());
    assert!(b.flow.views["icon"].error.is_some());
    // choisie, elle montre sa propre image en grand
    assert_eq!(b.flow.preview_node("icon").as_deref(), Some("icon"));
}

#[test]
fn documents_are_opened_through_the_engine() {
    let old = json!({"version": 1, "nodes": {"load": {"type": "load"},
        "save": {"type": "save", "in": "load", "params": {"formats": ["ico"]}}}});
    let mut flow = FlowView::new(None, old.clone());
    let ctx = egui::Context::default();
    let all = flow.poll(true);
    for name in ["nodes", "presets", "icons"] {
        op(&all, name);
    }
    let catalog: Value = serde_json::from_str(include_str!("catalog.json")).unwrap();
    let mut nodes = catalog.clone();
    nodes["id"] = op(&all, "nodes")["id"].clone();
    assert!(flow.handle(&ctx, L, &nodes));
    let ask = op(&flow.poll(true), "upgrade").clone();
    assert_eq!(ask["workflow"], old);
    assert!(flow.doc.nodes.is_empty(), "rien n'est ouvert avant la réponse");
    let new = json!({"version": 2, "nodes": {"load": {"type": "load"},
        "save": {"type": "save_icon", "in": "load", "params": {"formats": ["ico"]}}}});
    flow.handle(&ctx, L, &json!({"ok": true, "workflow": new, "id": ask["id"]}));
    assert_eq!(flow.doc.node("save").unwrap().type_, "save_icon");
    assert!(flow.undo.is_empty(), "le premier document n'est pas une étape à annuler");
    // un pictogramme abîmé est ignoré, les autres sont gardés
    let icons = json!({"ok": true, "id": op(&all, "icons")["id"],
                       "icons": {"load": png(), "crop": "zzz", "x": 3},
                       "preset_icons": {"star": png()}});
    assert!(flow.handle(&ctx, L, &icons));
    assert_eq!((flow.icons.len(), flow.preset_icons.len()), (1, 1));
}

#[test]
fn holding_a_node_over_another_replaces_it() {
    let mut b = Bench::new();
    let before = b.flow.doc.clone();
    // trop court : la brique est posée, rien n'est remplacé
    let (from, over) = (tile(&b, "matte_ai"), b.rect("crop").center());
    b.drag_and_hold(from, over, 0.1);
    assert_eq!(b.flow.doc.nodes.len(), 4);
    assert!(b.flow.doc.node("crop").is_some());
    b.key(Key::Z, Modifiers::COMMAND);
    assert_eq!(b.flow.doc, before);
    // assez long : elle prend sa place et ses liens
    let (from, over) = (tile(&b, "matte_ai"), b.rect("crop").center());
    b.drag_and_hold(from, over, 0.7);
    assert_eq!(b.flow.doc.order(), ["src", "matte_ai", "out"]);
    assert_eq!(b.flow.doc.node("matte_ai").unwrap().pos, before.node("crop").unwrap().pos);
    assert_eq!(b.flow.selected, Some(Selection::Node("matte_ai".into())));
    b.key(Key::Z, Modifiers::COMMAND);
    assert_eq!(b.flow.doc, before, "un seul Annuler suffit");
    // remplacement impossible : la source reste, même en attendant
    let (from, over) = (tile(&b, "crop"), b.rect("src").center());
    b.drag_and_hold(from, over, 0.7);
    assert!(b.flow.doc.node("src").is_some());
    assert_eq!(b.flow.doc.node("crop").unwrap().links["image"].node, "src");
}

#[test]
fn a_node_already_on_the_canvas_can_replace_another() {
    let mut b = Bench::new();
    b.flow.doc.add("matte_ai", [0.0, 300.0]);
    b.flow.canvas.fit();
    b.wait(0.2);
    let (from, over) = (b.head("matte_ai"), b.rect("crop").center());
    b.drag_and_hold(from, over, 0.7);
    assert_eq!(b.flow.doc.order(), ["src", "matte_ai", "out"]);
    // passer au-dessus sans s'arrêter ne remplace rien
    let before = b.flow.doc.nodes.len();
    let from = b.head("matte_ai");
    b.drag(from, from + Vec2::new(0.0, 200.0));
    assert_eq!(b.flow.doc.nodes.len(), before);
}

#[test]
fn the_side_panel_follows_clicks() {
    let mut b = Bench::new();
    b.wait(0.4);
    assert_eq!(b.flow.inspector_width, 0.0, "rangé au départ");
    // déplacer une brique ne le fait pas surgir
    let p = b.head("crop");
    b.drag(p, p + Vec2::new(0.0, 60.0));
    b.wait(0.4);
    assert_eq!(b.flow.inspector_width, 0.0);
    // clic sur la brique la plus à droite : il sort, sans la recouvrir
    let p = b.head("out");
    let origin = b.flow.canvas.origin;
    b.click(p, PointerButton::Primary);
    b.wait(0.7);
    assert_eq!(b.flow.inspector_width, 340.0);
    assert!(b.rect("out").right() <= b.flow.canvas.rect.right());
    assert_eq!(b.flow.palette_rect.width(), 1200.0, "le volet ne bouge pas");
    assert!(b.flow.canvas.origin.x > origin.x + 10.0);
    // rangé, le canevas reprend sa place
    let empty = b.flow.canvas.rect.left_bottom() + Vec2::new(20.0, -20.0);
    b.click(empty, PointerButton::Primary);
    b.wait(0.4);
    assert!((b.flow.canvas.origin - origin).length() < 0.5);
    let p = b.head("out");
    b.click(p, PointerButton::Primary);
    b.wait(0.7);
    // clic sur une autre brique : il reste ; à côté : il se range
    let p = b.head("crop");
    b.click(p, PointerButton::Primary);
    b.wait(0.4);
    assert_eq!(b.flow.inspector_width, 340.0);
    let empty = b.flow.canvas.rect.left_top() + Vec2::new(20.0, 20.0);
    b.click(empty, PointerButton::Primary);
    b.wait(0.4);
    assert_eq!(b.flow.inspector_width, 0.0);
    // supprimer la brique réglée le range aussi
    let p = b.head("crop");
    b.click(p, PointerButton::Primary);
    b.wait(0.4);
    b.key(Key::Delete, Modifiers::NONE);
    b.wait(0.4);
    assert_eq!(b.flow.inspector_width, 0.0);
    // option « toujours visible »
    b.flow.panel_auto = false;
    b.wait(0.4);
    let empty = b.flow.canvas.rect.left_top() + Vec2::new(20.0, 20.0);
    b.click(empty, PointerButton::Primary);
    b.wait(0.4);
    assert_eq!(b.flow.inspector_width, 340.0);
}

#[test]
fn the_palette_is_pulled_by_hand_and_follows_the_window() {
    let mut b = Bench::new();
    b.wait(0.3);
    let one_row = b.flow.palette_shown;
    let edge = |b: &Bench| Pos2::new(200.0, b.flow.canvas.rect.bottom());
    // tirée vers le haut, puis relâchée : la hauteur reste
    let from = edge(&b);
    b.drag(from, from - Vec2::new(0.0, 120.0));
    b.wait(0.3);
    assert!((b.flow.palette_shown - one_row - 120.0).abs() < 8.0, "{}", b.flow.palette_shown);
    // double-clic : de nouveau ajustée
    let p = edge(&b);
    b.time += 1.0;
    for _ in 0..2 {
        b.frame(vec![at(p), button(p, PointerButton::Primary, true)]);
        b.frame(vec![button(p, PointerButton::Primary, false)]);
    }
    b.wait(0.3);
    assert_eq!((b.flow.palette_height, b.flow.palette_shown), (None, one_row));
    // fenêtre étroite : les cases passent à la ligne et le volet suit
    b.size.x = 420.0;
    b.wait(0.4);
    assert!(b.flow.palette_shown > one_row + 80.0);
    let bottom = b.flow.canvas.rect.bottom();
    for t in ["load", "matte_ai", "crop", "save", "blend"] {
        let r = b.ctx.read_response(tile_id(t)).unwrap().rect;
        assert!(r.right() <= 420.0 && r.top() >= bottom, "{t} {r:?}");
    }
    b.size.x = 1200.0;
    b.wait(0.4);
    assert_eq!(b.flow.palette_shown, one_row);
    // tirée tout en bas : repliée ; tirée vers le haut : rouverte
    let from = edge(&b);
    b.drag(from, from + Vec2::new(0.0, 110.0));
    b.wait(0.4);
    assert!(!b.flow.palette_open);
    assert_eq!(b.flow.palette_shown, PALETTE_CLOSED);
    let from = edge(&b);
    b.drag(from, from - Vec2::new(0.0, 200.0));
    b.wait(0.4);
    assert!(b.flow.palette_open && b.flow.palette_shown > one_row);
}

#[test]
fn links_attach_at_the_middle_of_the_sides() {
    let mut b = Bench::new();
    for id in ["src", "crop"] {
        assert!((b.port(id, "image", true).y - b.rect(id).center().y).abs() < 0.01, "{id}");
    }
    // plusieurs entrées : réparties autour du milieu, dans la brique
    let id = b.flow.doc.add("blend", [0.0, 300.0]);
    let (r, z) = (b.rect(&id), b.flow.canvas.zoom);
    let ys: Vec<f32> = ["a", "b", "m"].iter().map(|p| b.port(&id, p, false).y).collect();
    assert!((ys[1] - r.center().y).abs() < 0.01);
    assert!((ys[1] - ys[0] - 22.0 * z).abs() < 0.01 && (ys[2] - ys[1] - 22.0 * z).abs() < 0.01);
    assert!(ys[0] > r.top() && ys[2] < r.bottom());
    b.frame(vec![]);
}

/// Vue avec le vrai catalogue, deux presets et deux pictogrammes.
fn real_bench(doc: Value) -> Bench {
    let mut b = Bench::new();
    b.flow.catalog = real_catalog();
    b.flow.doc = Doc::from_json(&doc, &b.flow.catalog).unwrap();
    b.flow.presets = [("à moi", false), ("icon", true)]
        .map(|(n, builtin)| Preset {
            name: n.into(),
            description: String::new(),
            icon: "star".into(),
            builtin,
        })
        .into();
    let rgba = RgbaImage::new(8, 8);
    for name in ["heart", "star"] {
        let tex = crate::app::make_texture(&b.ctx, name, &rgba);
        b.flow.preset_icons.insert(name.into(), tex);
    }
    b.flow.canvas.fit();
    b.wait(0.3);
    b
}

#[test]
fn a_note_is_written_by_clicking_it() {
    let mut b = real_bench(json!({"version": 2, "nodes": {
        "a": {"type": "load", "ui": {"pos": [0, 0]}},
        "n": {"type": "note", "ui": {"pos": [240, 0]}}}}));
    let empty = b.rect("n").height();
    let p = b.head("n");
    b.click(p, PointerButton::Primary);
    b.wait(0.4);
    let long = "Une longue remarque qui ne tient pas sur une seule ligne. ".repeat(3);
    b.frame(vec![Event::Text(long.clone())]);
    b.wait(0.1);
    assert_eq!(b.flow.doc.node("n").unwrap().params["text"], long);
    let h = b.rect("n").height() / b.flow.canvas.zoom;
    assert!(b.rect("n").height() > empty * 1.3, "la note grandit avec son texte");
    assert!((h % model::GRID).abs() < 0.01 || (model::GRID - h % model::GRID).abs() < 0.01);
    // lettre par lettre, y compris celles qui sont des raccourcis ailleurs
    for (c, k) in [("a", Key::A), ("f", Key::F), ("d", Key::D), ("f", Key::F), ("z", Key::Z)] {
        let press = |pressed| Event::Key {
            key: k,
            physical_key: None,
            pressed,
            repeat: false,
            modifiers: Modifiers::NONE,
        };
        b.frame(vec![press(true), Event::Text(c.into())]);
        b.frame(vec![press(false)]);
    }
    assert_eq!(b.flow.doc.node("n").unwrap().params["text"], format!("{long}afdfz"));
    // Retour arrière corrige le texte, il ne supprime pas la brique
    b.key(Key::Backspace, Modifiers::NONE);
    assert_eq!(b.flow.doc.node("n").unwrap().params["text"], format!("{long}afdf"));
    assert_eq!(b.flow.doc.nodes.len(), 2);
    // ni point d'accroche, ni aperçu demandé ; « Ranger » la laisse en place
    assert!(b.flow.catalog.get("note").unwrap().inputs.is_empty());
    assert!(b.poll().iter().all(|v| v["node"] != "n"));
    let c = b.flow.catalog.clone();
    let mut doc = b.flow.doc.clone();
    doc.arrange(&c);
    assert_eq!(doc.node("n").unwrap().pos, [240.0, 0.0]);
}

#[test]
fn presets_are_loaded_and_saved_from_the_drawer() {
    let mut b = real_bench(json!({"version": 2, "nodes": {"a": {"type": "load"}}}));
    b.poll();
    let at = |b: &Bench, id: egui::Id| b.ctx.read_response(id).unwrap().rect.center();
    // les presets sont à droite des briques
    let last = b.flow.catalog.0.iter().map(|s| tile(&b, &s.type_).x).fold(0.0, f32::max);
    let p = at(&b, preset_id("icon"));
    assert!(p.x > last);
    b.click(p, PointerButton::Primary);
    assert_eq!(op(&b.poll(), "preset")["name"], "icon");
    // enregistrer le sien, avec une icône choisie
    let p = at(&b, egui::Id::unique("preset-new"));
    b.click(p, PointerButton::Primary);
    b.wait(0.3);
    let d = b.flow.save_dialog.as_mut().unwrap();
    d.name = "neuf".into();
    assert_eq!(d.icon, "heart", "une icône est toujours choisie");
    let p = at(&b, egui::Id::unique(("preset-icon", "star")));
    b.click(p, PointerButton::Primary);
    assert_eq!(b.flow.save_dialog.as_ref().unwrap().icon, "star");
    // le clic n'atteint pas les briques cachées derrière
    assert_eq!(b.flow.selected, None);
    assert!(!b.flow.panel_open);
    // refus du moteur : la saisie revient, avec l'explication
    let save = |b: &mut Bench| {
        let d = b.flow.save_dialog.take().unwrap();
        b.flow.saving = Some(d);
        b.flow.send(Request::PresetSave("neuf".into()), json!({"op": "preset_save"}));
        op(&b.poll(), "preset_save").clone()
    };
    let ask = save(&mut b);
    b.reply(&ask, json!({"ok": false, "error": "nom refusé"}));
    b.wait(0.2);
    let d = b.flow.save_dialog.as_ref().unwrap();
    assert_eq!((d.name.as_str(), d.refused.as_deref()), ("neuf", Some("nom refusé")));
    let ask = save(&mut b);
    b.reply(&ask, json!({"ok": true}));
    assert!(b.flow.save_dialog.is_none() && b.flow.saving.is_none());
}

#[test]
fn the_drawer_shares_its_width_between_nodes_and_presets() {
    let b = real_bench(json!({"version": 2, "nodes": {"a": {"type": "load"}}}));
    let nodes = b.flow.catalog.0.len();
    for width in [150.0, 300.0, 500.0, 800.0, 1100.0, 2000.0] {
        let (a, c, rows) = b.flow.palette_split(width);
        assert!(a >= 1 && c >= 1 && a * rows >= nodes && c * rows >= 3, "{width}");
        if width >= 300.0 {
            let used = (a + c) as f32 * (TILE.x + TILE_GAP) + SECTION_GAP;
            assert!(used <= width + TILE_GAP, "{width} : {used}");
        }
    }
    assert_eq!(b.flow.palette_split(2000.0), (nodes, 3, 1));
}

#[test]
fn only_the_ai_method_waits_for_a_click() {
    let c = real_catalog();
    for (type_, ai, other) in [("matte", "ai", "simple"), ("resize", "ai", "filter")] {
        let mut doc = Doc::default();
        let id = doc.add(type_, [0.0, 0.0]);
        let spec = c.get(type_).unwrap();
        assert!(!spec.is_slow(doc.node(&id).unwrap()), "{type_}");
        for (method, slow) in [(ai, true), (other, false)] {
            doc.node_mut(&id).unwrap().params.insert("method".into(), json!(method));
            let n = doc.node(&id).unwrap();
            assert_eq!(spec.is_slow(n), slow, "{type_} {method}");
            let model = spec.param("model").unwrap();
            assert_eq!(n.applies(spec, model), slow);
        }
    }
    let models = c.get("resize").unwrap().param("model").unwrap().available.clone();
    assert_eq!(models.unwrap(), ["4x-ClearRealityV1", "perso"]);
}
