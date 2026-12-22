//! Canevas : zoom, déplacement, briques et liens. Tout est peint à la main ;
//! les réglages vivent dans le panneau de droite (`inspector.rs`).
//!
//! Le canevas modifie le document directement et rend les actions qui le
//! dépassent (lancer une extraction, afficher un message).

use std::collections::HashMap;

use eframe::egui::{
    self, epaint::CubicBezierShape, Align2, Color32, CornerRadius, FontId, Id, Pos2, Rect, Sense,
    Shape, Stroke, StrokeKind, Vec2,
};

use super::model::{Catalog, Doc, Link, NodeSpec, STEP_X, STEP_Y};
use super::text::{self, t};
use crate::i18n::Lang;

pub const NODE_W: f32 = 184.0;
const HEADER: f32 = 28.0;
const THUMB: f32 = 112.0;
const FOOTER: f32 = 24.0;
const PORT_R: f32 = 6.0;
const ZOOM: std::ops::RangeInclusive<f32> = 0.25..=2.5;

pub const RED: Color32 = Color32::from_rgb(235, 90, 90);
pub const ORANGE: Color32 = Color32::from_rgb(235, 170, 90);
pub const GREEN: Color32 = Color32::from_rgb(90, 200, 110);
pub const BLUE: Color32 = Color32::from_rgb(80, 160, 255);

#[derive(Clone, PartialEq, Debug)]
pub enum Selection {
    Node(String),
    /// Lien arrivant sur (brique, entrée).
    Link(String, String),
}

impl Selection {
    pub fn node(&self) -> Option<&str> {
        match self {
            Selection::Node(id) => Some(id),
            Selection::Link(..) => None,
        }
    }
}

/// Ce que le canevas doit savoir d'une brique en plus du document.
#[derive(Default, Clone)]
pub struct NodeView {
    pub image: Option<egui::TextureHandle>,
    /// Texte à la place (ou par-dessus) l'image.
    pub caption: Option<String>,
    /// Ligne du bas, à la place du réglage principal.
    pub summary: Option<String>,
    /// Propose le bouton « Extraire ».
    pub extract: bool,
    pub busy: bool,
    pub done: bool,
    pub error: Option<String>,
    /// (bloquant, message)
    pub issues: Vec<(bool, String)>,
}

#[derive(Debug, PartialEq)]
pub enum Action {
    Extract(String),
    Note(&'static str),
}

#[derive(Clone, PartialEq, Debug)]
enum Drag {
    Pan,
    /// Brique et décalage du pointeur par rapport à son coin.
    Node(String, Vec2),
    /// Depuis une sortie ; `detached` : lien décroché de son arrivée.
    FromOutput { link: Link, detached: bool },
    FromInput { node: String, port: String },
}

/// Menu d'ajout ouvert sur le canevas.
#[derive(Clone, PartialEq, Debug)]
struct AddMenu {
    screen: Pos2,
    world: [f32; 2],
    from: AddFrom,
}

#[derive(Clone, PartialEq, Debug)]
enum AddFrom {
    Nothing,
    Output(Link),
    Input(String, String),
    /// Dans le lien arrivant sur (brique, entrée).
    InLink(String, String),
}

pub struct Canvas {
    /// Coin haut-gauche du canevas, en coordonnées du document.
    pub origin: Vec2,
    pub zoom: f32,
    fit_wanted: bool,
    drag: Option<Drag>,
    menu: Option<AddMenu>,
    /// Le menu vient de s'ouvrir : le clic qui l'a ouvert ne le ferme pas.
    menu_fresh: bool,
    /// Place occupée au dernier affichage.
    pub rect: Rect,
    checker: Option<egui::TextureHandle>,
}

impl Default for Canvas {
    fn default() -> Self {
        Canvas {
            origin: Vec2::ZERO,
            zoom: 1.0,
            fit_wanted: true,
            drag: None,
            menu: None,
            menu_fresh: false,
            rect: Rect::NOTHING,
            checker: None,
        }
    }
}

// ----------------------------------------------------------------- géométrie

pub fn node_size(spec: &NodeSpec) -> Vec2 {
    let ports = spec.inputs.len().max(spec.outputs.len()) as f32;
    let body = if spec.outputs.is_empty() { 0.0 } else { THUMB };
    Vec2::new(NODE_W, (HEADER + body + FOOTER).max(HEADER + ports * 22.0 + 6.0))
}

/// Position d'un rond par rapport au coin de la brique.
fn port_offset(spec: &NodeSpec, port: &str, output: bool) -> Vec2 {
    let ports = if output { &spec.outputs } else { &spec.inputs };
    let i = ports.keys().position(|p| p == port).unwrap_or(0) as f32;
    Vec2::new(if output { NODE_W } else { 0.0 }, HEADER + 14.0 + i * 22.0)
}

fn tag_color(spec: &NodeSpec) -> Color32 {
    let has = |t: &str| spec.tags.iter().any(|x| x == t);
    if has("source") {
        Color32::from_rgb(66, 118, 190)
    } else if has("matte") {
        Color32::from_rgb(140, 92, 190)
    } else if has("crop") {
        Color32::from_rgb(184, 124, 44)
    } else if spec.writes_files {
        Color32::from_rgb(42, 132, 84)
    } else {
        Color32::from_rgb(40, 130, 140)
    }
}

fn curve(a: Pos2, b: Pos2, zoom: f32) -> [Pos2; 4] {
    let dx = ((b.x - a.x).abs() * 0.5).clamp(24.0 * zoom, 120.0 * zoom);
    [a, a + Vec2::new(dx, 0.0), b - Vec2::new(dx, 0.0), b]
}

fn distance_to_curve(p: Pos2, c: &[Pos2; 4]) -> f32 {
    let shape = CubicBezierShape::from_points_stroke(*c, false, Color32::TRANSPARENT, Stroke::NONE);
    let mut best = f32::INFINITY;
    let mut prev = c[0];
    for i in 1..=24 {
        let next = shape.sample(i as f32 / 24.0);
        let ab = next - prev;
        let k = ((p - prev).dot(ab) / ab.length_sq().max(1e-6)).clamp(0.0, 1.0);
        best = best.min(p.distance(prev + ab * k));
        prev = next;
    }
    best
}

/// Damier de transparence, répété à taille d'écran constante.
pub fn paint_checker(
    painter: &egui::Painter,
    slot: &mut Option<egui::TextureHandle>,
    rect: Rect,
) {
    let tex = slot.get_or_insert_with(|| {
        let (a, b) = (Color32::from_gray(255), Color32::from_gray(204));
        painter.ctx().load_texture(
            "flow-checker",
            egui::ColorImage::new([2, 2], vec![a, b, b, a]),
            egui::TextureOptions {
                wrap_mode: egui::TextureWrapMode::Repeat,
                ..egui::TextureOptions::NEAREST
            },
        )
    });
    let uv = Rect::from_min_size(Pos2::ZERO, rect.size() / 16.0);
    painter.image(tex.id(), rect, uv, Color32::WHITE);
}

/// Rect de l'image centrée dans `avail`, agrandie au plus de `max` fois.
pub fn fit_image(avail: Rect, size: Vec2, max: f32) -> Rect {
    let scale = (avail.width() / size.x).min(avail.height() / size.y).min(max);
    Rect::from_center_size(avail.center(), size * scale)
}

/// Texte sur une ligne, coupé par « … » s'il dépasse.
fn line(painter: &egui::Painter, rect: Rect, text: &str, size: f32, color: Color32, center: bool) {
    let mut job = egui::text::LayoutJob::simple_singleline(
        text.to_string(),
        FontId::proportional(size),
        color,
    );
    job.wrap = egui::text::TextWrapping::truncate_at_width(rect.width());
    let galley = painter.layout_job(job);
    let x = if center {
        rect.center().x - galley.size().x / 2.0
    } else {
        rect.left()
    };
    painter.galley(Pos2::new(x, rect.center().y - galley.size().y / 2.0), galley, color);
}

// ------------------------------------------------------------------- canevas

impl Canvas {
    pub fn to_screen(&self, p: [f32; 2]) -> Pos2 {
        self.rect.min + (Vec2::new(p[0], p[1]) - self.origin) * self.zoom
    }

    pub fn to_world(&self, p: Pos2) -> [f32; 2] {
        let v = (p - self.rect.min) / self.zoom + self.origin;
        [v.x, v.y]
    }

    pub fn fit(&mut self) {
        self.fit_wanted = true;
    }

    /// Un menu ou un geste est-il en cours ?
    pub fn active(&self) -> bool {
        self.drag.is_some() || self.menu.is_some()
    }

    fn apply_fit(&mut self, doc: &Doc, catalog: &Catalog) {
        let mut all = Rect::NOTHING;
        for n in &doc.nodes {
            if let Some(spec) = catalog.get(&n.type_) {
                let min = Pos2::new(n.pos[0], n.pos[1]);
                all = all.union(Rect::from_min_size(min, node_size(spec)));
            }
        }
        if !all.is_positive() {
            return;
        }
        let all = all.expand(36.0);
        self.zoom = (self.rect.width() / all.width())
            .min(self.rect.height() / all.height())
            .clamp(*ZOOM.start(), 1.25);
        self.origin = all.center().to_vec2() - self.rect.size() / self.zoom / 2.0;
    }

    pub fn node_rect(&self, doc: &Doc, catalog: &Catalog, id: &str) -> Option<Rect> {
        let n = doc.node(id)?;
        let size = node_size(catalog.get(&n.type_)?);
        Some(Rect::from_min_size(self.to_screen(n.pos), size * self.zoom))
    }

    pub fn port_pos(
        &self,
        doc: &Doc,
        catalog: &Catalog,
        id: &str,
        port: &str,
        output: bool,
    ) -> Option<Pos2> {
        let n = doc.node(id)?;
        let off = port_offset(catalog.get(&n.type_)?, port, output);
        Some(self.to_screen([n.pos[0] + off.x, n.pos[1] + off.y]))
    }

    /// Brique Charger sous le pointeur (fichier déposé dessus).
    pub fn source_at(&self, doc: &Doc, catalog: &Catalog, p: Pos2) -> Option<String> {
        doc.sources(catalog)
            .into_iter()
            .find(|id| self.node_rect(doc, catalog, id).is_some_and(|r| r.contains(p)))
    }

    /// Tous les liens : (brique d'arrivée, entrée, courbe à l'écran).
    fn curves(&self, doc: &Doc, catalog: &Catalog) -> Vec<(String, String, [Pos2; 4])> {
        let mut out = Vec::new();
        for n in &doc.nodes {
            for (port, l) in &n.links {
                if let (Some(a), Some(b)) = (
                    self.port_pos(doc, catalog, &l.node, &l.port, true),
                    self.port_pos(doc, catalog, &n.id, port, false),
                ) {
                    out.push((n.id.clone(), port.clone(), curve(a, b, self.zoom)));
                }
            }
        }
        out
    }

    fn link_at(&self, doc: &Doc, catalog: &Catalog, p: Pos2, skip: &str) -> Option<(String, String)> {
        self.curves(doc, catalog)
            .into_iter()
            .filter(|(to, port, _)| {
                to != skip
                    && doc
                        .node(to)
                        .and_then(|n| n.links.get(port))
                        .is_some_and(|l| l.node != skip)
            })
            .map(|(to, port, c)| (distance_to_curve(p, &c), to, port))
            .filter(|(d, ..)| *d < 9.0)
            .min_by(|a, b| a.0.total_cmp(&b.0))
            .map(|(_, to, port)| (to, port))
    }

    /// Rond d'arrivée possible le plus proche du pointeur.
    fn port_at(&self, doc: &Doc, catalog: &Catalog, p: Pos2, output: bool) -> Option<(String, String)> {
        let mut best: Option<(f32, String, String)> = None;
        for n in &doc.nodes {
            let Some(spec) = catalog.get(&n.type_) else { continue };
            for port in (if output { &spec.outputs } else { &spec.inputs }).keys() {
                let Some(q) = self.port_pos(doc, catalog, &n.id, port, output) else { continue };
                let d = p.distance(q);
                if d < 18.0 && best.as_ref().is_none_or(|b| d < b.0) {
                    best = Some((d, n.id.clone(), port.clone()));
                }
            }
        }
        // lâché sur la brique elle-même : son unique rond de ce côté
        let on_node = || {
            doc.nodes.iter().rev().find_map(|n| {
                let spec = catalog.get(&n.type_)?;
                let ports = if output { &spec.outputs } else { &spec.inputs };
                let hit = self.node_rect(doc, catalog, &n.id)?.contains(p);
                (hit && ports.len() == 1)
                    .then(|| (n.id.clone(), ports.keys().next().cloned().unwrap_or_default()))
            })
        };
        best.map(|(_, n, p)| (n, p)).or_else(on_node)
    }

    #[allow(clippy::too_many_arguments)]
    pub fn show(
        &mut self,
        ui: &mut egui::Ui,
        lang: Lang,
        catalog: &Catalog,
        doc: &mut Doc,
        selected: &mut Option<Selection>,
        views: &HashMap<String, NodeView>,
        busy: bool,
    ) -> Vec<Action> {
        let mut actions = Vec::new();
        let rect = ui.available_rect_before_wrap();
        ui.advance_cursor_after_rect(rect);
        self.rect = rect;
        if self.fit_wanted && rect.width() > 50.0 {
            self.fit_wanted = false;
            self.apply_fit(doc, catalog);
        }
        let base = ui.scope_id().with("canvas");
        let back = ui.interact(rect, base, Sense::click_and_drag());
        self.navigate(ui, &back);

        let painter = ui.painter().with_clip_rect(rect);
        self.paint_background(ui, &painter);

        // ordre d'affichage : la brique choisie passe devant
        let mut ids: Vec<String> = doc.nodes.iter().map(|n| n.id.clone()).collect();
        if let Some(Selection::Node(top)) = selected.as_ref() {
            ids.sort_by_key(|id| id == top);
        }

        // liens (sous les briques)
        let insert = match &self.drag {
            Some(Drag::Node(id, _)) if doc.node(id).is_some_and(|n| n.links.is_empty())
                && doc.children(id).is_empty() =>
            {
                self.node_rect(doc, catalog, id)
                    .and_then(|r| self.link_at(doc, catalog, r.center(), id))
                    .filter(|(to, port)| doc.clone().insert_in_link(catalog, id, to, port))
            }
            _ => None,
        };
        let weak = ui.visuals().weak_text_color();
        for (to, port, c) in self.curves(doc, catalog) {
            let here = Some(&(to.clone(), port.clone())) == insert.as_ref();
            let chosen = *selected == Some(Selection::Link(to, port));
            let (width, color) = match (here, chosen) {
                (true, _) => (4.0, GREEN),
                (_, true) => (3.5, ui.visuals().selection.stroke.color),
                _ => (2.5, weak),
            };
            painter.add(CubicBezierShape::from_points_stroke(
                c,
                false,
                Color32::TRANSPARENT,
                Stroke::new((width * self.zoom).max(1.5), color),
            ));
        }

        // briques
        let mut removed: Option<String> = None;
        let mut copied: Option<String> = None;
        for id in &ids {
            let (Some(node), Some(r)) = (doc.node(id), self.node_rect(doc, catalog, id)) else {
                continue;
            };
            let Some(spec) = catalog.get(&node.type_) else { continue };
            let view = views.get(id).cloned().unwrap_or_default();
            let resp = ui.interact(r.intersect(rect), base.with(("node", id)), Sense::click_and_drag());
            if resp.clicked() || resp.drag_started() || resp.secondary_clicked() {
                *selected = Some(Selection::Node(id.clone()));
                self.menu = None;
            }
            if resp.drag_started_by(egui::PointerButton::Primary) {
                if let Some(p) = ui.input(|i| i.pointer.press_origin()) {
                    self.drag = Some(Drag::Node(id.clone(), p - r.min));
                }
            }
            resp.context_menu(|ui| {
                if ui.button(t(lang, "duplicate")).clicked() {
                    copied = Some(id.clone());
                    ui.close();
                }
                if ui.button(t(lang, "remove")).clicked() {
                    removed = Some(id.clone());
                    ui.close();
                }
            });
            let chosen = selected.as_ref().and_then(Selection::node) == Some(id);
            let title = text::node_title(lang, spec);
            let summary = view
                .summary
                .clone()
                .unwrap_or_else(|| text::summary(lang, node, spec));
            self.paint_node(ui, &painter, r, spec, &title, &summary, &view, chosen, resp.hovered());
            if let Some((_, first)) = view.issues.iter().find(|i| i.0).or(view.issues.first()) {
                let more = view.issues.iter().filter(|i| i.1 != *first);
                let all = more.fold(first.clone(), |a, (_, m)| format!("{a}\n{m}"));
                let mark = Rect::from_center_size(
                    r.right_top() + Vec2::new(-14.0, HEADER / 2.0) * self.zoom,
                    Vec2::splat(20.0 * self.zoom),
                );
                ui.interact(mark.intersect(rect), base.with(("issue", id)), Sense::hover())
                    .on_hover_text(all);
            }
            if view.extract && !busy && self.zoom > 0.4 {
                let b = Rect::from_center_size(
                    r.min + Vec2::new(NODE_W / 2.0, HEADER + THUMB / 2.0) * self.zoom,
                    Vec2::new(104.0, 28.0) * self.zoom,
                );
                let resp = ui
                    .interact(b.intersect(rect), base.with(("extract", id)), Sense::click())
                    .on_hover_text(t(lang, "extract_hint"));
                let fill = if resp.hovered() { 1.15 } else { 1.0 };
                painter.rect_filled(b, 6.0 * self.zoom, tag_color(spec).gamma_multiply(fill));
                line(&painter, b, t(lang, "extract"), self.font(13.0), Color32::WHITE, true);
                if resp.clicked() {
                    actions.push(Action::Extract(id.clone()));
                }
            }
            for (output, ports) in [(false, &spec.inputs), (true, &spec.outputs)] {
                for port in ports.keys() {
                    let Some(p) = self.port_pos(doc, catalog, id, port, output) else { continue };
                    self.port(ui, &painter, base, doc, catalog, id, port, output, p);
                }
            }
        }
        // un lien décroché l'est pour de bon dès le début du geste
        if let Some(Drag::FromInput { node, port }) = self.drag.clone() {
            if let Some(link) = doc.disconnect(&node, &port) {
                self.drag = Some(Drag::FromOutput { link, detached: true });
            }
        }

        self.follow_drag(ui, &painter, lang, catalog, doc, selected, insert, &mut actions);

        // fond : sélection, menu d'ajout
        if back.clicked() {
            let hit = back
                .interact_pointer_pos()
                .and_then(|p| self.link_at(doc, catalog, p, ""));
            *selected = hit.map(|(n, p)| Selection::Link(n, p));
            self.menu = None;
        }
        if back.secondary_clicked() || back.double_clicked() {
            if let Some(p) = back.interact_pointer_pos() {
                let from = match self.link_at(doc, catalog, p, "") {
                    Some((n, port)) => AddFrom::InLink(n, port),
                    None => AddFrom::Nothing,
                };
                self.open_menu(p, from);
            }
        }
        self.add_menu(ui, lang, catalog, doc, selected);

        if let Some(id) = removed {
            doc.remove(catalog, &id);
            *selected = None;
        }
        if let Some(new) = copied.and_then(|id| doc.duplicate(&id)) {
            *selected = Some(Selection::Node(new));
        }
        actions
    }

    fn font(&self, size: f32) -> f32 {
        // demi-points : l'atlas de polices ne grossit pas à chaque cran
        ((size * self.zoom * 2.0).round() / 2.0).max(4.0)
    }

    fn navigate(&mut self, ui: &egui::Ui, back: &egui::Response) {
        let hover = ui.input(|i| i.pointer.hover_pos()).filter(|p| self.rect.contains(*p));
        if let Some(p) = hover.filter(|_| ui.ui_contains_pointer() && self.menu.is_none()) {
            let (scroll, pinch) = ui.input(|i| (i.smooth_scroll_delta().y, i.zoom_delta()));
            let factor = pinch * (scroll * 0.0025).exp();
            if (factor - 1.0).abs() > 1e-4 {
                let before = self.to_world(p);
                self.zoom = (self.zoom * factor).clamp(*ZOOM.start(), *ZOOM.end());
                let after = self.to_world(p);
                self.origin += Vec2::new(before[0] - after[0], before[1] - after[1]);
            }
            if ui.input(|i| i.pointer.button_down(egui::PointerButton::Middle)) {
                self.origin -= ui.input(|i| i.pointer.delta()) / self.zoom;
            }
        }
        if back.drag_started_by(egui::PointerButton::Primary) {
            self.drag = Some(Drag::Pan);
            self.menu = None;
        }
    }

    fn paint_background(&self, ui: &egui::Ui, painter: &egui::Painter) {
        painter.rect_filled(self.rect, 0.0, ui.visuals().extreme_bg_color);
        let mut step = 24.0 * self.zoom;
        while step < 16.0 {
            step *= 2.0;
        }
        let dot = ui.visuals().weak_text_color().gamma_multiply(0.35);
        let shift = |o: f32| -(o * self.zoom).rem_euclid(step);
        let mut y = self.rect.top() + shift(self.origin.y);
        while y < self.rect.bottom() {
            let mut x = self.rect.left() + shift(self.origin.x);
            while x < self.rect.right() {
                painter.rect_filled(
                    Rect::from_center_size(Pos2::new(x, y), Vec2::splat(1.5)),
                    0.0,
                    dot,
                );
                x += step;
            }
            y += step;
        }
    }

    #[allow(clippy::too_many_arguments)]
    fn paint_node(
        &mut self,
        ui: &egui::Ui,
        painter: &egui::Painter,
        r: Rect,
        spec: &NodeSpec,
        title: &str,
        summary: &str,
        view: &NodeView,
        chosen: bool,
        hovered: bool,
    ) {
        if !r.intersects(self.rect) {
            return;
        }
        let z = self.zoom;
        let v = ui.visuals();
        let round = 8.0 * z;
        painter.rect_filled(r.translate(Vec2::splat(3.0 * z)), round, Color32::from_black_alpha(50));
        painter.rect_filled(r, round, v.window_fill);
        let head = Rect::from_min_size(r.min, Vec2::new(r.width(), HEADER * z));
        let top = CornerRadius { nw: round as u8, ne: round as u8, sw: 0, se: 0 };
        painter.rect_filled(head, top, tag_color(spec));
        let marked = view.error.is_some() || !view.issues.is_empty() || view.busy || view.done;
        let mut text_rect = head.shrink2(Vec2::new(10.0 * z, 0.0));
        if marked {
            text_rect.max.x -= 18.0 * z;
        }
        line(painter, text_rect, title, self.font(13.5), Color32::WHITE, false);
        let mark = head.right_center() - Vec2::new(14.0 * z, 0.0);
        let blocking = view.issues.iter().any(|i| i.0);
        if view.busy {
            let angle = ui.input(|i| i.time) as f32 * 4.0;
            let arc = |k: f32| mark + Vec2::angled(angle + k * 0.45) * 6.0 * z;
            painter.add(Shape::line(
                (0..10).map(|k| arc(k as f32)).collect(),
                Stroke::new(2.0 * z, Color32::WHITE),
            ));
            ui.ctx().request_repaint();
        } else if marked {
            let (sign, color) = match (view.error.is_some() || blocking, view.done) {
                (true, _) => ("!", RED),
                (_, true) if view.issues.is_empty() => ("✓", GREEN),
                _ => ("!", ORANGE),
            };
            painter.circle(mark, 8.0 * z, color, Stroke::new(1.0, Color32::WHITE));
            painter.text(
                mark,
                Align2::CENTER_CENTER,
                sign,
                FontId::proportional(self.font(12.0)),
                Color32::WHITE,
            );
        }
        if !spec.outputs.is_empty() {
            let area = Rect::from_min_size(
                r.min + Vec2::new(0.0, HEADER * z),
                Vec2::new(r.width(), THUMB * z),
            );
            painter.rect_filled(area, 0.0, v.faint_bg_color);
            if let Some(tex) = &view.image {
                let img = fit_image(area.shrink(6.0 * z), tex.resolution_vec2(), z);
                paint_checker(painter, &mut self.checker, img);
                painter.image(
                    tex.id(),
                    img,
                    Rect::from_min_max(Pos2::ZERO, Pos2::new(1.0, 1.0)),
                    Color32::WHITE,
                );
            }
            let words = view.error.as_ref().or(view.caption.as_ref());
            if let Some(words) = words.filter(|_| z > 0.4 && !view.extract) {
                let color = if view.error.is_some() { RED } else { v.weak_text_color() };
                if view.image.is_some() {
                    let band = Rect::from_min_max(
                        Pos2::new(area.left(), area.bottom() - 20.0 * z),
                        area.max,
                    );
                    painter.rect_filled(band, 0.0, v.window_fill.gamma_multiply(0.88));
                    line(painter, band.shrink(4.0 * z), words, self.font(11.5), color, true);
                } else {
                    line(painter, area.shrink(10.0 * z), words, self.font(12.5), color, true);
                }
            }
        }
        if z > 0.4 {
            let foot = Rect::from_min_max(
                Pos2::new(r.left() + 12.0 * z, r.bottom() - FOOTER * z),
                Pos2::new(r.right() - 10.0 * z, r.bottom()),
            );
            line(painter, foot, summary, self.font(12.0), v.text_color(), false);
        }
        let border = if chosen {
            Stroke::new(2.5, v.selection.stroke.color)
        } else if view.error.is_some() || blocking {
            Stroke::new(1.5, RED)
        } else if view.busy {
            Stroke::new(2.0, BLUE)
        } else if hovered {
            Stroke::new(1.5, v.strong_text_color())
        } else {
            Stroke::new(1.0, v.window_stroke.color)
        };
        painter.rect_stroke(r, round, border, StrokeKind::Outside);
    }

    #[allow(clippy::too_many_arguments)]
    fn port(
        &mut self,
        ui: &egui::Ui,
        painter: &egui::Painter,
        base: Id,
        doc: &Doc,
        catalog: &Catalog,
        id: &str,
        port: &str,
        output: bool,
        p: Pos2,
    ) {
        let hit = Rect::from_center_size(p, Vec2::splat((22.0 * self.zoom).max(14.0)));
        let resp = ui.interact(
            hit.intersect(self.rect),
            base.with(("port", id, port, output)),
            Sense::click_and_drag(),
        );
        if resp.drag_started_by(egui::PointerButton::Primary) {
            self.menu = None;
            self.drag = Some(if output {
                Drag::FromOutput {
                    link: Link { node: id.into(), port: port.into() },
                    detached: false,
                }
            } else {
                Drag::FromInput { node: id.into(), port: port.into() }
            });
        }
        // pendant un geste : vert = possible, effacé = impossible
        let possible = match &self.drag {
            Some(Drag::FromOutput { link, .. }) => {
                Some(!output && doc.can_connect(catalog, link, id, port).is_ok())
            }
            Some(Drag::FromInput { node, port: to }) => Some(
                output
                    && doc
                        .can_connect(
                            catalog,
                            &Link { node: id.into(), port: port.into() },
                            node,
                            to,
                        )
                        .is_ok(),
            ),
            _ => None,
        };
        let v = ui.visuals();
        let (radius, fill) = match possible {
            Some(true) => (PORT_R + 2.0, GREEN),
            Some(false) => (PORT_R - 1.0, v.weak_text_color().gamma_multiply(0.4)),
            None if resp.hovered() => (PORT_R + 2.0, v.strong_text_color()),
            None => (PORT_R, v.text_color()),
        };
        painter.circle(p, radius * self.zoom, fill, Stroke::new(1.5, v.window_fill));
    }

    #[allow(clippy::too_many_arguments)]
    fn follow_drag(
        &mut self,
        ui: &egui::Ui,
        painter: &egui::Painter,
        lang: Lang,
        catalog: &Catalog,
        doc: &mut Doc,
        selected: &mut Option<Selection>,
        insert: Option<(String, String)>,
        actions: &mut Vec<Action>,
    ) {
        let Some(drag) = self.drag.clone() else { return };
        let (pos, released, abort) = ui.input(|i| {
            (
                i.pointer.latest_pos(),
                i.pointer.primary_released() || !i.pointer.primary_down(),
                i.key_pressed(egui::Key::Escape),
            )
        });
        let Some(p) = pos else {
            self.drag = None;
            return;
        };
        match &drag {
            Drag::Pan => self.origin -= ui.input(|i| i.pointer.delta()) / self.zoom,
            Drag::Node(id, grab) => {
                let to = self.to_world(p - *grab);
                if let Some(n) = doc.node_mut(id) {
                    n.pos = to;
                }
                if released {
                    if let Some((to, port)) = insert {
                        doc.insert_in_link(catalog, id, &to, &port);
                    }
                }
            }
            Drag::FromOutput { link, detached } => {
                let target = self.port_at(doc, catalog, p, false);
                let fine = target
                    .as_ref()
                    .map(|(n, port)| doc.can_connect(catalog, link, n, port));
                if let Some(a) = self.port_pos(doc, catalog, &link.node, &link.port, true) {
                    let end = match (&target, &fine) {
                        (Some((n, port)), Some(Ok(()))) => {
                            self.port_pos(doc, catalog, n, port, false).unwrap_or(p)
                        }
                        _ => p,
                    };
                    self.paint_drag(painter, curve(a, end, self.zoom), fine);
                }
                if released && !abort {
                    match (target, fine) {
                        (Some((n, port)), Some(Ok(()))) => {
                            let _ = doc.connect(catalog, link.clone(), &n, &port);
                            *selected = Some(Selection::Node(n));
                        }
                        (Some(_), Some(Err(why))) => {
                            actions.push(Action::Note(t(lang, why.key())));
                        }
                        _ if !detached && self.rect.contains(p) => {
                            self.open_menu(p, AddFrom::Output(link.clone()));
                        }
                        _ => {}
                    }
                }
            }
            Drag::FromInput { node, port } => {
                let source = self.port_at(doc, catalog, p, true);
                let from = source.map(|(n, o)| Link { node: n, port: o });
                let fine = from.as_ref().map(|l| doc.can_connect(catalog, l, node, port));
                if let Some(b) = self.port_pos(doc, catalog, node, port, false) {
                    let start = match (&from, &fine) {
                        (Some(l), Some(Ok(()))) => {
                            self.port_pos(doc, catalog, &l.node, &l.port, true).unwrap_or(p)
                        }
                        _ => p,
                    };
                    self.paint_drag(painter, curve(start, b, self.zoom), fine);
                }
                if released && !abort {
                    match (from, fine) {
                        (Some(l), Some(Ok(()))) => {
                            let _ = doc.connect(catalog, l, node, port);
                        }
                        (Some(_), Some(Err(why))) => {
                            actions.push(Action::Note(t(lang, why.key())));
                        }
                        _ if self.rect.contains(p) => {
                            self.open_menu(p, AddFrom::Input(node.clone(), port.clone()));
                        }
                        _ => {}
                    }
                }
            }
        }
        if released || abort {
            self.drag = None;
        }
    }

    fn paint_drag(
        &self,
        painter: &egui::Painter,
        c: [Pos2; 4],
        fine: Option<Result<(), super::model::Refusal>>,
    ) {
        let color = match fine {
            Some(Ok(())) => GREEN,
            Some(Err(_)) => RED,
            None => BLUE,
        };
        painter.add(CubicBezierShape::from_points_stroke(
            c,
            false,
            Color32::TRANSPARENT,
            Stroke::new((3.0 * self.zoom).max(1.5), color),
        ));
    }

    // -------------------------------------------------------- menu d'ajout

    fn open_menu(&mut self, p: Pos2, from: AddFrom) {
        self.menu = Some(AddMenu { screen: p, world: self.to_world(p), from });
        self.menu_fresh = true;
    }

    /// Document obtenu en ajoutant une brique depuis le menu, ou None si
    /// elle n'a rien à faire là : le menu ne propose que le possible.
    fn added(
        &self,
        catalog: &Catalog,
        doc: &Doc,
        menu: &AddMenu,
        spec: &NodeSpec,
    ) -> Option<(Doc, String)> {
        let mut next = doc.clone();
        let [x, y] = menu.world;
        let port_y = HEADER + 14.0;
        let pos = match menu.from {
            AddFrom::Nothing => [x - NODE_W / 2.0, y - HEADER / 2.0],
            AddFrom::Output(_) => [x, y - port_y],
            AddFrom::Input(..) => [x - NODE_W, y - port_y],
            AddFrom::InLink(..) => [x - NODE_W / 2.0, y - port_y],
        };
        let id = next.add(&spec.type_, pos);
        let ok = match &menu.from {
            AddFrom::Nothing => true,
            AddFrom::Output(link) => next.link_any(catalog, link, &id),
            AddFrom::Input(node, port) => next.link_from(catalog, &id, node, port),
            AddFrom::InLink(node, port) => next.insert_in_link(catalog, &id, node, port),
        };
        ok.then_some((next, id))
    }

    fn add_menu(
        &mut self,
        ui: &egui::Ui,
        lang: Lang,
        catalog: &Catalog,
        doc: &mut Doc,
        selected: &mut Option<Selection>,
    ) {
        let Some(menu) = self.menu.clone() else { return };
        let mut chosen = None;
        let shown = egui::Area::new(ui.scope_id().with("add-menu"))
            .order(egui::Order::Foreground)
            .fixed_pos(menu.screen)
            .constrain_to(ui.ctx().content_rect())
            .show(ui.ctx(), |ui| {
                egui::Frame::menu(ui.style()).show(ui, |ui| {
                    ui.set_min_width(170.0);
                    ui.with_layout(egui::Layout::top_down_justified(egui::Align::Min), |ui| {
                        ui.weak(t(lang, "add"));
                        for spec in &catalog.0 {
                            let Some(result) = self.added(catalog, doc, &menu, spec) else {
                                continue;
                            };
                            if node_button(ui, lang, spec).clicked() {
                                chosen = Some(result);
                            }
                        }
                    });
                });
            });
        let outside = ui.input(|i| {
            i.key_pressed(egui::Key::Escape)
                || i.pointer.any_pressed()
                    && i.pointer
                        .interact_pos()
                        .is_some_and(|p| !shown.response.rect.contains(p))
        });
        if let Some((next, id)) = chosen {
            *doc = next;
            *selected = Some(Selection::Node(id));
            self.menu = None;
        } else if outside && !self.menu_fresh {
            self.menu = None;
        }
        self.menu_fresh = false;
    }

    /// Amène une brique dans le champ si elle en est sortie.
    pub fn reveal(&mut self, doc: &Doc, catalog: &Catalog, id: &str) {
        let Some(r) = self.node_rect(doc, catalog, id) else { return };
        if !self.rect.shrink(8.0).contains_rect(r) {
            self.fit();
        }
    }

    /// Position libre pour une brique ajoutée sans lien.
    pub fn free_spot(&self, doc: &Doc) -> [f32; 2] {
        let [x, y] = self.to_world(self.rect.center());
        let mut pos = [x - NODE_W / 2.0, y - 80.0];
        while doc.nodes.iter().any(|n| {
            (n.pos[0] - pos[0]).abs() < STEP_X * 0.8 && (n.pos[1] - pos[1]).abs() < STEP_Y * 0.8
        }) {
            pos[1] += STEP_Y / 2.0;
        }
        pos
    }
}

/// Bouton d'une brique dans un menu, avec sa pastille de couleur.
pub fn node_button(ui: &mut egui::Ui, lang: Lang, spec: &NodeSpec) -> egui::Response {
    let resp = ui
        .button(format!("      {}", text::node_title(lang, spec)))
        .on_hover_text(text::node_help(lang, spec));
    let dot = Rect::from_center_size(
        resp.rect.left_center() + Vec2::new(12.0, 0.0),
        Vec2::splat(9.0),
    );
    ui.painter().rect_filled(dot, 3.0, tag_color(spec));
    resp
}
