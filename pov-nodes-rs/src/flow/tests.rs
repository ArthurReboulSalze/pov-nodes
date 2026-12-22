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
        let mut b = Bench { ctx: egui::Context::default(), flow, time: 0.0, demands: vec![] };
        b.flow.catalog = catalog();
        b.flow.first_document(L);
        b.flow.engine_up = true;
        b.frame(vec![]);
        b.frame(vec![]);
        b
    }

    fn frame(&mut self, events: Vec<Event>) {
        self.time += 0.05;
        let input = RawInput {
            screen_rect: Some(Rect::from_min_size(Pos2::ZERO, Vec2::new(1200.0, 700.0))),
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
    assert!((moved[0] - before.node("crop").unwrap().pos[0] - 60.0 / z).abs() < 1.0);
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
        f.first_document(L);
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

#[test]
fn the_toolbar_menu_adds_after_the_chosen_node() {
    let mut b = Bench::new();
    let p = b.head("src");
    b.click(p, PointerButton::Primary);
    b.click(Pos2::new(45.0, 17.0), PointerButton::Primary); // « Ajouter »
    b.frame(vec![]);
    b.frame(vec![]);
    // deuxième ligne du menu : la deuxième brique du catalogue
    b.click(Pos2::new(70.0, 68.0), PointerButton::Primary);
    assert_eq!(b.flow.doc.order(), ["src", "matte_ai", "crop", "out"]);
    assert_eq!(b.flow.selected, Some(Selection::Node("matte_ai".into())));
}
