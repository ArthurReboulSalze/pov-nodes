//! Panneau de droite : réglages de la brique choisie. Les champs sont
//! construits d'après le catalogue du moteur — une nouvelle brique y a les
//! siens sans une ligne ici.

use eframe::egui::{self, Color32, Pos2, Rect, Sense, Stroke, StrokeKind, Vec2};
use serde_json::{json, Value};

use super::canvas::{fit_image, paint_checker, Action, Selection, ORANGE, RED};
use super::model::{Doc, Node, NodeSpec, ParamSpec};
use super::text::{self, t};
use super::{FileStatus, FlowView, Mode};
use crate::i18n::Lang;

/// Grand aperçu : dessin d'un rectangle ou pipette en cours.
#[derive(Default)]
pub struct Tools {
    /// Pipette active pour cette brique.
    pub pick: Option<String>,
    /// Coin de départ du rectangle en cours, en pixels de l'image.
    anchor: Option<[i32; 2]>,
}

/// La brique telle qu'elle est maintenant (réglages changés compris).
fn node_now(doc: &Doc, id: &str, spec: &NodeSpec) -> Node {
    doc.node(id).cloned().unwrap_or_else(|| Node {
        id: id.into(),
        type_: spec.type_.clone(),
        params: Default::default(),
        links: Default::default(),
        pos: [0.0, 0.0],
    })
}

/// Mode d'emploi, en quelques lignes.
pub fn help(ui: &mut egui::Ui, lang: Lang) {
    for line in [t(lang, "help_1"), t(lang, "help_2"), t(lang, "help_3"), t(lang, "help_4")] {
        ui.add(egui::Label::new(egui::RichText::new(line).weak()).wrap());
        ui.add_space(4.0);
    }
}

fn rect_of(v: &Value) -> Option<[i32; 4]> {
    let a = v.as_array().filter(|a| a.len() == 4)?;
    let n = |i: usize| a[i].as_f64().map(|x| x as i32);
    Some([n(0)?, n(1)?, n(2)?, n(3)?])
}

/// Rectangle entre deux points, rangé et borné à l'image.
pub fn drag_rect(a: [i32; 2], b: [i32; 2], size: [i32; 2], square: bool) -> [i32; 4] {
    let mut b = [b[0].clamp(0, size[0]), b[1].clamp(0, size[1])];
    if square {
        let sign = [if b[0] < a[0] { -1 } else { 1 }, if b[1] < a[1] { -1 } else { 1 }];
        let room = |i: usize| if sign[i] < 0 { a[i] } else { size[i] - a[i] };
        let side = (b[0] - a[0])
            .abs()
            .max((b[1] - a[1]).abs())
            .min(room(0))
            .min(room(1));
        b = [a[0] + sign[0] * side, a[1] + sign[1] * side];
    }
    [a[0].min(b[0]), a[1].min(b[1]), a[0].max(b[0]), a[1].max(b[1])]
}

/// Couleur [r, g, b] d'une valeur de réglage (liste ou « RRGGBB »).
fn color_of(v: &Value) -> Option<[u8; 3]> {
    match v {
        Value::Array(a) if a.len() == 3 => {
            let c = |i: usize| a[i].as_u64().map(|x| x.min(255) as u8);
            Some([c(0)?, c(1)?, c(2)?])
        }
        Value::String(s) => {
            let s = s.trim().trim_start_matches('#');
            let c = |i: usize| u8::from_str_radix(s.get(i..i + 2)?, 16).ok();
            (s.len() == 6).then_some(())?;
            Some([c(0)?, c(2)?, c(4)?])
        }
        _ => None,
    }
}

impl FlowView {
    pub(super) fn inspector(&mut self, ui: &mut egui::Ui, lang: Lang) -> Vec<Action> {
        let mut actions = Vec::new();
        let chosen = self
            .inspected
            .as_ref()
            .and_then(|id| self.doc.node(id))
            .map(|n| (n.id.clone(), n.type_.clone()));
        let spec = chosen
            .as_ref()
            .and_then(|(_, ty)| self.catalog.get(ty).cloned());
        let (Some((id, _)), Some(spec)) = (chosen, spec) else {
            self.overview(ui, lang);
            return actions;
        };
        ui.heading(text::node_title(lang, &spec));
        ui.add(egui::Label::new(egui::RichText::new(text::node_help(lang, &spec)).weak()).wrap());
        ui.add_space(6.0);
        if !spec.is_note() {
            self.large_preview(ui, lang, &id);
            ui.add_space(6.0);
        }

        let Some(mut node) = self.doc.node(&id).cloned() else { return actions };
        for p in &spec.params {
            if !node.applies(&spec, p) {
                continue;
            }
            let before = node.value(p);
            let after = ui
                .push_id((&id, &p.name), |ui| self.field(ui, lang, &spec, p, before.clone(), &id))
                .inner;
            if after != before {
                node.params.insert(p.name.clone(), after);
            }
            ui.add_space(4.0);
        }
        if let Some(n) = self.doc.node_mut(&id) {
            if *n != node {
                *n = node;
            }
        }

        if spec.is_slow(&node_now(&self.doc, &id, &spec)) {
            let ready = self.doc.ready(&id, &self.catalog) && self.mode == Mode::Idle;
            let button = egui::Button::new(t(lang, "extract"));
            if ui
                .add_enabled(ready, button)
                .on_hover_text(t(lang, "extract_hint"))
                .clicked()
            {
                actions.push(Action::Extract(id.clone()));
            }
        }
        if let Some(view) = self.views.get(&id) {
            if let Some(e) = &view.error {
                ui.colored_label(RED, e);
            }
            for (blocking, message) in &view.issues {
                ui.colored_label(if *blocking { RED } else { ORANGE }, message);
            }
        }
        ui.add_space(8.0);
        ui.horizontal_wrapped(|ui| {
            if ui.button(t(lang, "duplicate")).clicked() {
                if let Some(new) = self.doc.duplicate(&id) {
                    self.selected = Some(Selection::Node(new));
                }
            }
            if ui.button(t(lang, "remove")).clicked() {
                self.doc.remove(&self.catalog, &id);
                self.selected = None;
            }
        });
        actions
    }

    /// Rien n'est choisi : état du workflow et mode d'emploi.
    fn overview(&mut self, ui: &mut egui::Ui, lang: Lang) {
        if self.doc.name.is_empty() {
            ui.heading(t(lang, "workflow"));
        } else {
            ui.heading(&self.doc.name);
        }
        if !self.doc.description.is_empty() {
            ui.add(egui::Label::new(egui::RichText::new(&self.doc.description).weak()).wrap());
        }
        ui.add_space(8.0);
        if self.issues.is_empty() {
            if self.valid {
                ui.colored_label(super::canvas::GREEN, t(lang, "all_good"));
            }
        } else {
            ui.strong(t(lang, "problems"));
            let mut go = None;
            for i in &self.issues {
                let label = egui::RichText::new(self.issue_text(lang, i))
                    .color(if i.blocking { RED } else { ORANGE });
                let resp = ui.add(egui::Label::new(label).wrap().sense(Sense::click()));
                if resp.on_hover_cursor(egui::CursorIcon::PointingHand).clicked() {
                    go = i.node.clone();
                }
            }
            if let Some(id) = go {
                self.selected = Some(Selection::Node(id));
            }
        }
        ui.add_space(12.0);
        help(ui, lang);
    }

    fn large_preview(&mut self, ui: &mut egui::Ui, lang: Lang, id: &str) {
        let width = ui.available_width();
        let size = Vec2::new(width, (width * 0.8).clamp(220.0, 560.0));
        let (area, resp) = ui.allocate_exact_size(size, Sense::click_and_drag());
        let painter = ui.painter().with_clip_rect(area);
        painter.rect_filled(area, 4.0, ui.visuals().extreme_bg_color);
        let shown = self.preview_node(id);
        let Some(large) = self.large.as_ref().filter(|l| Some(&l.node) == shown.as_ref()) else {
            let words = match shown.as_ref().and_then(|s| self.views.get(s)) {
                Some(v) if v.busy => t(lang, "working"),
                Some(v) if v.extract || v.caption.is_some() => {
                    v.caption.as_deref().unwrap_or(t(lang, "waiting"))
                }
                _ if shown.as_ref().is_some_and(|s| self.doc.ready(s, &self.catalog)) => {
                    t(lang, "working")
                }
                _ => t(lang, "no_input"),
            };
            painter.text(
                area.center(),
                egui::Align2::CENTER_CENTER,
                words,
                egui::TextStyle::Body.resolve(ui.style()),
                ui.visuals().weak_text_color(),
            );
            return;
        };
        let img = fit_image(area.shrink(4.0), large.tex.resolution_vec2(), 1.0);
        paint_checker(&painter, &mut self.checker, img);
        let uv = Rect::from_min_max(Pos2::ZERO, Pos2::new(1.0, 1.0));
        painter.image(large.tex.id(), img, uv, Color32::WHITE);
        let full = large.size;
        let scale = img.width() / full[0] as f32;
        let pixel = |p: Pos2| -> [i32; 2] {
            let v = (p - img.min) / scale;
            [v.x.round() as i32, v.y.round() as i32]
        };

        let node = self.doc.node(id).cloned();
        let picking = self.tools.pick.as_deref() == Some(id);
        if picking {
            if resp.clicked() {
                if let Some(p) = resp.interact_pointer_pos().filter(|p| img.contains(*p)) {
                    let rgba = &large.rgba;
                    let v = (p - img.min) / img.width() * rgba.width() as f32;
                    let x = (v.x as u32).min(rgba.width() - 1);
                    let y = (v.y as u32).min(rgba.height() - 1);
                    let c = rgba.get_pixel(x, y).0;
                    if let Some(n) = self.doc.node_mut(id) {
                        n.params.insert("color".into(), json!([c[0], c[1], c[2]]));
                    }
                    self.tools.pick = None;
                }
            }
            resp.on_hover_cursor(egui::CursorIcon::Crosshair);
        } else if self.draws_rect(id) {
            let mut rect = node
                .as_ref()
                .and_then(|n| n.params.get("rect"))
                .and_then(rect_of);
            if resp.drag_started() {
                self.tools.anchor = ui.input(|i| i.pointer.press_origin()).map(|p| {
                    let [x, y] = pixel(p);
                    [x.clamp(0, full[0]), y.clamp(0, full[1])]
                });
            }
            if let (Some(a), Some(p)) = (self.tools.anchor, resp.interact_pointer_pos()) {
                let square = ui.input(|i| i.modifiers.shift);
                let r = drag_rect(a, pixel(p), full, square);
                if r[2] - r[0] >= 2 && r[3] - r[1] >= 2 {
                    rect = Some(r);
                    if let Some(n) = self.doc.node_mut(id) {
                        n.params.insert("rect".into(), json!(r));
                    }
                }
            }
            if resp.drag_stopped() {
                self.tools.anchor = None;
            }
            if let Some(r) = rect {
                let at = |x: i32, y: i32| img.min + Vec2::new(x as f32, y as f32) * scale;
                let kept = Rect::from_two_pos(at(r[0], r[1]), at(r[2], r[3]));
                let shade = Color32::from_black_alpha(130);
                for dark in [
                    Rect::from_min_max(img.min, Pos2::new(img.right(), kept.top())),
                    Rect::from_min_max(Pos2::new(img.left(), kept.bottom()), img.max),
                    Rect::from_min_max(
                        Pos2::new(img.left(), kept.top()),
                        Pos2::new(kept.left(), kept.bottom()),
                    ),
                    Rect::from_min_max(
                        Pos2::new(kept.right(), kept.top()),
                        Pos2::new(img.right(), kept.bottom()),
                    ),
                ] {
                    if dark.is_positive() {
                        painter.rect_filled(dark, 0.0, shade);
                    }
                }
                let yellow = Stroke::new(1.5, Color32::from_rgb(255, 212, 0));
                painter.rect_stroke(kept, 0.0, yellow, StrokeKind::Inside);
            }
            resp.on_hover_cursor(egui::CursorIcon::Crosshair);
        }
        ui.weak(format!("{} × {} px", full[0], full[1]));
        if picking {
            ui.label(t(lang, "pick_hint"));
        } else if self.draws_rect(id) {
            ui.label(t(lang, "rect_hint"));
        }
    }

    fn field(
        &mut self,
        ui: &mut egui::Ui,
        lang: Lang,
        spec: &NodeSpec,
        p: &ParamSpec,
        value: Value,
        id: &str,
    ) -> Value {
        let label = text::param_label(lang, &spec.type_, &p.name);
        // l'aide du catalogue est en anglais
        let help = if lang == Lang::En { p.help.as_str() } else { "" };
        let hint = |r: egui::Response| if help.is_empty() { r } else { r.on_hover_text(help) };
        match p.kind.as_str() {
            "int" | "float" => {
                let v = value.as_f64().or(p.default.as_f64()).unwrap_or(0.0);
                let lo = p.min.unwrap_or(0.0);
                let hi = p.max.unwrap_or(f64::MAX);
                let soft = p.soft_max.or(p.max).unwrap_or(100.0);
                hint(ui.label(label));
                let whole = p.kind == "int";
                let mut x = v;
                ui.spacing_mut().slider_width = (ui.available_width() - 80.0).max(80.0);
                let mut slider = egui::Slider::new(&mut x, lo..=soft)
                    .clamping(egui::SliderClamping::Never)
                    .logarithmic(soft - lo > 500.0);
                if whole {
                    slider = slider.integer();
                }
                ui.add(slider);
                let x = x.clamp(lo, hi);
                if x == v {
                    value
                } else if whole {
                    json!(x.round() as i64)
                } else {
                    json!(x)
                }
            }
            "bool" => {
                let mut on = value.as_bool().unwrap_or(false);
                hint(ui.checkbox(&mut on, label));
                json!(on)
            }
            "enum" => {
                let mut now = value.as_str().unwrap_or("").to_string();
                hint(ui.label(label));
                // modèles : seulement ceux qui sont sur cette machine
                let choices = p.available.as_ref().unwrap_or(&p.choices);
                if choices.is_empty() {
                    let words = egui::RichText::new(t(lang, "no_model")).color(ORANGE);
                    ui.add(egui::Label::new(words).wrap());
                    return value;
                }
                egui::ComboBox::from_id_salt("enum")
                    .width(ui.available_width() - 8.0)
                    .selected_text(text::choice_label(lang, &spec.type_, &now))
                    .show_ui(ui, |ui| {
                        for c in choices {
                            let name = text::choice_label(lang, &spec.type_, c);
                            ui.selectable_value(&mut now, c.clone(), name);
                        }
                        let free = p.open && p.available.is_none() && choices.contains(&now);
                        if free && ui.selectable_label(false, t(lang, "other")).clicked() {
                            now.clear();
                        }
                    });
                // liste ouverte : une valeur hors catalogue se tape à la main
                if p.open && p.available.is_none() && !choices.contains(&now) {
                    ui.add(egui::TextEdit::singleline(&mut now).desired_width(f32::INFINITY));
                }
                json!(now)
            }
            "flags" => {
                hint(ui.label(label));
                let on: Vec<&str> = value
                    .as_array()
                    .map(|a| a.iter().filter_map(Value::as_str).collect())
                    .unwrap_or_default();
                let mut out = Vec::new();
                for c in &p.choices {
                    let mut x = on.contains(&c.as_str());
                    ui.checkbox(&mut x, text::choice_label(lang, &spec.type_, c));
                    if x {
                        out.push(c.clone());
                    }
                }
                if out.iter().map(String::as_str).eq(on) {
                    value
                } else {
                    json!(out)
                }
            }
            "color" => {
                hint(ui.label(label));
                let mut out = value.clone();
                ui.horizontal_wrapped(|ui| {
                    let mut auto = value == json!("auto");
                    if p.auto && ui.checkbox(&mut auto, t(lang, "auto")).changed() {
                        out = if auto { json!("auto") } else { json!([255, 255, 255]) };
                    }
                    if !auto {
                        let mut c = color_of(&value).unwrap_or([255; 3]);
                        if ui.color_edit_button_srgb(&mut c).changed() {
                            out = json!(c);
                        }
                    }
                    let active = self.tools.pick.as_deref() == Some(id);
                    if ui.selectable_label(active, t(lang, "pick")).clicked() {
                        self.tools.pick = (!active).then(|| id.to_string());
                    }
                });
                out
            }
            "rect" => {
                hint(ui.label(label));
                let mut out = value.clone();
                match rect_of(&value) {
                    None => {
                        ui.weak(t(lang, "no_rect"));
                    }
                    Some(r) => {
                        let mut r = r;
                        ui.horizontal_wrapped(|ui| {
                            for (i, prefix) in ["x ", "y ", "→ ", "↓ "].iter().enumerate() {
                                ui.add(egui::DragValue::new(&mut r[i]).prefix(*prefix));
                            }
                            if Some(r) != rect_of(&value) {
                                out = json!(r);
                            }
                            if ui.button(t(lang, "clear")).clicked() {
                                out = Value::Null;
                            }
                        });
                    }
                }
                out
            }
            "dir" => {
                let mut s = value.as_str().unwrap_or("").to_string();
                hint(ui.label(label));
                // le bouton d'abord, le champ prend ce qui reste : une rangée
                // plus large que le panneau le ferait grandir à chaque image
                let row = egui::Layout::right_to_left(egui::Align::Center);
                let size = Vec2::new(ui.available_width(), ui.spacing().interact_size.y);
                ui.allocate_ui_with_layout(size, row, |ui| {
                    if ui.button("…").clicked() {
                        if let Some(d) = rfd::FileDialog::new().pick_folder() {
                            s = d.display().to_string();
                        }
                    }
                    ui.add(
                        egui::TextEdit::singleline(&mut s)
                            .hint_text(t(lang, "next_to_source"))
                            .desired_width(f32::INFINITY),
                    );
                });
                json!(s)
            }
            "text" => {
                let mut s = value.as_str().unwrap_or("").to_string();
                let edit = egui::TextEdit::multiline(&mut s)
                    .hint_text(t(lang, "note_empty"))
                    .desired_rows(8)
                    .desired_width(f32::INFINITY);
                let resp = ui.add(edit);
                if self.write_in.as_deref() == Some(id) {
                    resp.request_focus();
                    self.write_in = None;
                }
                json!(s)
            }
            "paths" => self.files(ui, lang, p, value, id),
            // « string », et tout genre qu'un futur moteur ajouterait
            _ => match value.as_str() {
                Some(s) => {
                    let mut s = s.to_string();
                    hint(ui.label(label));
                    ui.add(egui::TextEdit::singleline(&mut s).desired_width(f32::INFINITY));
                    json!(s)
                }
                None => {
                    ui.weak(format!("{label} : {value}"));
                    value
                }
            },
        }
    }

    fn files(
        &mut self,
        ui: &mut egui::Ui,
        lang: Lang,
        p: &ParamSpec,
        value: Value,
        id: &str,
    ) -> Value {
        let mut paths: Vec<String> = value
            .as_array()
            .map(|a| a.iter().filter_map(|x| x.as_str().map(str::to_string)).collect())
            .unwrap_or_default();
        let before = paths.clone();
        ui.horizontal_wrapped(|ui| {
            if ui.button(t(lang, "add_files")).clicked() {
                let picked = rfd::FileDialog::new()
                    .add_filter("Images", &p.extensions)
                    .pick_files();
                for f in picked.unwrap_or_default() {
                    let f = f.to_string_lossy().to_string();
                    if !paths.contains(&f) {
                        paths.push(f);
                    }
                }
            }
            if !paths.is_empty() && ui.button(t(lang, "clear")).clicked() {
                paths.clear();
            }
        });
        let mut gone = None;
        let shown = self.shown_file(id);
        let mut choice = None;
        egui::ScrollArea::vertical().max_height(180.0).show(ui, |ui| {
            for (i, path) in paths.iter().enumerate() {
                ui.horizontal(|ui| {
                    if ui.small_button("✖").on_hover_text(t(lang, "remove_file")).clicked() {
                        gone = Some(i);
                    }
                    let (mark, color) = match self.file_status.get(path) {
                        Some(FileStatus::Done(n)) => (format!("✓+{n} "), super::canvas::GREEN),
                        Some(FileStatus::Failed(_)) => ("✗ ".into(), RED),
                        None => (String::new(), ui.visuals().text_color()),
                    };
                    let name = format!("{mark}{}", text::file_name(path));
                    let label = egui::RichText::new(name).color(color);
                    // l'image choisie est celle des aperçus
                    let chosen = shown.as_ref() == Some(path);
                    let mut resp = ui
                        .add(egui::Button::selectable(chosen, label).truncate())
                        .on_hover_text(format!("{path}\n{}", t(lang, "shown_file")));
                    if let Some(FileStatus::Failed(e)) = self.file_status.get(path) {
                        resp = resp.on_hover_text(e);
                    }
                    if resp.clicked() {
                        choice = Some(path.clone());
                    }
                });
            }
        });
        if let Some(path) = choice {
            self.shown_files.insert(id.to_string(), path);
        }
        if let Some(i) = gone {
            paths.remove(i);
        }
        if paths == before {
            value
        } else {
            json!(paths)
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn rectangles_stay_inside_the_image() {
        let size = [100, 60];
        assert_eq!(drag_rect([10, 10], [50, 30], size, false), [10, 10, 50, 30]);
        assert_eq!(drag_rect([50, 30], [10, 10], size, false), [10, 10, 50, 30]);
        assert_eq!(drag_rect([10, 10], [500, -5], size, false), [10, 0, 100, 10]);
        // carré : le plus grand côté, sans sortir de l'image
        assert_eq!(drag_rect([10, 10], [40, 20], size, true), [10, 10, 40, 40]);
        assert_eq!(drag_rect([10, 10], [100, 20], size, true), [10, 10, 60, 60]);
        assert_eq!(drag_rect([50, 50], [0, 45], size, true), [0, 0, 50, 50]);
    }

    #[test]
    fn colours_in_both_notations() {
        assert_eq!(color_of(&json!([1, 2, 3])), Some([1, 2, 3]));
        assert_eq!(color_of(&json!("#0a0B0c")), Some([10, 11, 12]));
        for bad in [json!("auto"), json!([1, 2]), json!("é12345"), json!(null)] {
            assert_eq!(color_of(&bad), None);
        }
    }
}
