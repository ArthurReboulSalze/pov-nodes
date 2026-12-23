//! Document d'un workflow côté fenêtre : briques, liens, positions.
//!
//! Même format JSON que le moteur Python (`pov_nodes/graph.py`) : ce que la
//! fenêtre édite est exactement ce que le CLI et les agents exécutent. Rien
//! ici ne connaît une brique en particulier, tout vient du catalogue.

use std::collections::{BTreeMap, HashMap, HashSet};

use serde::Deserialize;
use serde_json::{json, Map, Value};

/// Version du format des documents que la fenêtre écrit. Les plus anciens
/// lui arrivent déjà convertis par le moteur.
pub const VERSION: u32 = 2;
/// Pas de la grille sur laquelle les briques se posent : la moitié de
/// l'écart entre deux points du fond.
pub const GRID: f32 = 12.0;
/// Écart entre deux briques posées automatiquement (unités du canevas).
pub const STEP_X: f32 = 240.0;
pub const STEP_Y: f32 = 216.0;

/// Position ramenée sur la grille.
pub fn snap(p: [f32; 2]) -> [f32; 2] {
    [(p[0] / GRID).round() * GRID, (p[1] / GRID).round() * GRID]
}

// ---------------------------------------------------------------- catalogue

#[derive(Deserialize, Clone, Debug)]
pub struct ParamSpec {
    pub name: String,
    pub kind: String,
    #[serde(default)]
    pub default: Value,
    #[serde(default)]
    pub help: String,
    pub min: Option<f64>,
    pub max: Option<f64>,
    pub soft_max: Option<f64>,
    #[serde(default)]
    pub choices: Vec<String>,
    #[serde(default)]
    pub open: bool,
    #[serde(default)]
    pub auto: bool,
    #[serde(default)]
    pub extensions: Vec<String>,
    /// {autre réglage: valeurs} : n'agit que dans ces cas.
    #[serde(default)]
    pub when: HashMap<String, Vec<String>>,
    /// Valeurs utilisables sur cette machine (modèles installés).
    pub available: Option<Vec<String>>,
}

#[derive(Deserialize, Clone, Debug)]
pub struct NodeSpec {
    #[serde(rename = "type")]
    pub type_: String,
    pub title: String,
    #[serde(default)]
    pub help: String,
    pub inputs: Map<String, Value>,
    pub outputs: Map<String, Value>,
    pub params: Vec<ParamSpec>,
    pub slow: bool,
    /// {réglage: valeurs} : longue seulement dans ces cas.
    #[serde(default)]
    pub slow_when: HashMap<String, Vec<String>>,
    pub writes_files: bool,
    /// Sait montrer une image (sa sortie, ou ce qu'elle écrirait).
    #[serde(default)]
    pub previews: bool,
    pub tags: Vec<String>,
}

impl NodeSpec {
    pub fn shows_image(&self) -> bool {
        self.previews || !self.outputs.is_empty()
    }

    pub fn is_source(&self) -> bool {
        self.tags.iter().any(|t| t == "source")
    }

    /// Simple texte sur le canevas : ni lien, ni image, ni calcul.
    pub fn is_note(&self) -> bool {
        self.tags.iter().any(|t| t == "note")
    }

    /// Calcul long avec les réglages actuels de la brique ?
    pub fn is_slow(&self, node: &Node) -> bool {
        self.slow && node.matches(self, &self.slow_when)
    }

    pub fn param(&self, name: &str) -> Option<&ParamSpec> {
        self.params.iter().find(|p| p.name == name)
    }

    /// Nom de la première entrée (ou sortie) du type voulu.
    fn port_of_type(ports: &Map<String, Value>, wanted: &Value) -> Option<String> {
        ports.iter().find(|(_, t)| *t == wanted).map(|(n, _)| n.clone())
    }
}

#[derive(Clone, Debug, Default)]
pub struct Catalog(pub Vec<NodeSpec>);

impl Catalog {
    pub fn from_value(v: &Value) -> Result<Catalog, String> {
        Vec::<NodeSpec>::deserialize(v)
            .map(Catalog)
            .map_err(|e| e.to_string())
    }

    pub fn get(&self, type_: &str) -> Option<&NodeSpec> {
        self.0.iter().find(|s| s.type_ == type_)
    }
}

// ----------------------------------------------------------------- document

/// Sortie d'une brique.
#[derive(Clone, PartialEq, Eq, Debug)]
pub struct Link {
    pub node: String,
    pub port: String,
}

#[derive(Clone, PartialEq, Debug)]
pub struct Node {
    pub id: String,
    pub type_: String,
    pub params: Map<String, Value>,
    /// entrée -> sortie qui l'alimente
    pub links: BTreeMap<String, Link>,
    pub pos: [f32; 2],
}

impl Node {
    /// Valeur d'un réglage (celle du catalogue si elle n'est pas donnée).
    pub fn value(&self, spec: &ParamSpec) -> Value {
        self.params
            .get(&spec.name)
            .cloned()
            .unwrap_or_else(|| spec.default.clone())
    }

    /// Le réglage agit-il avec les autres valeurs actuelles ?
    pub fn applies(&self, spec: &NodeSpec, param: &ParamSpec) -> bool {
        self.matches(spec, &param.when)
    }

    /// Les réglages cités ont-ils une des valeurs données ?
    fn matches(&self, spec: &NodeSpec, wanted: &HashMap<String, Vec<String>>) -> bool {
        wanted.iter().all(|(other, values)| {
            spec.param(other).is_none_or(|o| {
                self.value(o)
                    .as_str()
                    .is_some_and(|v| values.iter().any(|x| x == v))
            })
        })
    }

    pub fn paths(&self) -> Vec<String> {
        match self.params.get("paths") {
            Some(Value::Array(a)) => a
                .iter()
                .filter_map(|p| p.as_str().map(str::to_string))
                .collect(),
            Some(Value::String(s)) => vec![s.clone()],
            _ => Vec::new(),
        }
    }

    pub fn set_paths(&mut self, paths: &[String]) {
        self.params.insert("paths".into(), json!(paths));
    }
}

/// Pourquoi une liaison est refusée (clé de texte, voir `text.rs`).
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Refusal {
    SameNode,
    Loop,
    Type,
}

impl Refusal {
    pub fn key(self) -> &'static str {
        match self {
            Refusal::SameNode => "refuse_same",
            Refusal::Loop => "refuse_loop",
            Refusal::Type => "refuse_type",
        }
    }
}

/// Ce qui prend la place d'une brique : une neuve, ou une déjà posée.
#[derive(Clone, PartialEq, Debug)]
pub enum With {
    New(String),
    Node(String),
}

/// Un réglage de l'ancienne brique a-t-il le même sens dans la nouvelle ?
/// Entre briques différentes, un nombre du même nom peut vouloir dire autre
/// chose (« tolérance » de couleur ou d'alpha) : il n'est pas repris.
fn same_meaning(old: &ParamSpec, new: &ParamSpec, value: &Value, same_type: bool) -> bool {
    old.kind == new.kind
        && match new.kind.as_str() {
            "enum" => new.open && same_type
                || value.as_str().is_some_and(|v| new.choices.iter().any(|c| c == v)),
            "string" | "dir" | "paths" | "bool" => true,
            _ => same_type,
        }
}

#[derive(Clone, PartialEq, Debug, Default)]
pub struct Doc {
    pub nodes: Vec<Node>,
    pub name: String,
    pub description: String,
    /// Pictogramme, pour un document enregistré comme preset.
    pub icon: String,
}

impl Doc {
    pub fn node(&self, id: &str) -> Option<&Node> {
        self.nodes.iter().find(|n| n.id == id)
    }

    pub fn node_mut(&mut self, id: &str) -> Option<&mut Node> {
        self.nodes.iter_mut().find(|n| n.id == id)
    }

    // ------------------------------------------------------------- JSON

    /// Lit un document. Ce que la fenêtre ne saurait pas montrer (brique
    /// inconnue, lien vers rien) est une erreur ; le reste est accepté tel
    /// quel et signalé par la validation du moteur.
    pub fn from_json(v: &Value, catalog: &Catalog) -> Result<Doc, String> {
        let raw = v
            .get("nodes")
            .and_then(Value::as_object)
            .filter(|n| !n.is_empty())
            .ok_or("« nodes » : objet non vide attendu")?;
        let text = |k: &str| v.get(k).and_then(Value::as_str).unwrap_or("").to_string();
        let mut doc = Doc {
            nodes: Vec::new(),
            name: text("name"),
            description: text("description"),
            icon: text("icon"),
        };
        let mut placed = 0;
        for (id, n) in raw {
            let type_ = n.get("type").and_then(Value::as_str).unwrap_or("");
            let spec = catalog
                .get(type_)
                .ok_or_else(|| format!("{id} : brique inconnue « {type_} »"))?;
            let mut links = BTreeMap::new();
            let mut link = |port: &str, target: &Value| -> Result<(), String> {
                let target = target
                    .as_str()
                    .ok_or_else(|| format!("{id} : lien illisible"))?;
                let (src, src_port) = match target.split_once('.') {
                    Some((a, b)) => (a, b.to_string()),
                    None => {
                        let outputs = raw
                            .get(target)
                            .and_then(|s| s.get("type"))
                            .and_then(Value::as_str)
                            .and_then(|t| catalog.get(t))
                            .map(|s| &s.outputs);
                        let first = outputs.and_then(|o| o.keys().next().cloned());
                        (target, first.unwrap_or_default())
                    }
                };
                let known = raw
                    .get(src)
                    .and_then(|s| s.get("type"))
                    .and_then(Value::as_str)
                    .and_then(|t| catalog.get(t))
                    .is_some_and(|s| s.outputs.contains_key(&src_port));
                if !known || !spec.inputs.contains_key(port) {
                    return Err(format!("{id} : lien impossible vers « {target} »"));
                }
                links.insert(port.to_string(), Link { node: src.into(), port: src_port });
                Ok(())
            };
            match n.get("in") {
                None | Some(Value::Null) => {}
                Some(Value::Object(ports)) => {
                    for (port, target) in ports {
                        link(port, target)?;
                    }
                }
                Some(target) => {
                    let port = spec.inputs.keys().next().cloned().unwrap_or_default();
                    link(&port, target)?;
                }
            }
            let pos = n
                .get("ui")
                .and_then(|u| u.get("pos"))
                .and_then(Value::as_array)
                .filter(|a| a.len() == 2)
                .and_then(|a| Some([a[0].as_f64()? as f32, a[1].as_f64()? as f32]))
                .filter(|p| p.iter().all(|c| c.is_finite()))
                .map(snap);
            placed += usize::from(pos.is_some());
            doc.nodes.push(Node {
                id: id.clone(),
                type_: type_.to_string(),
                params: n
                    .get("params")
                    .and_then(Value::as_object)
                    .cloned()
                    .unwrap_or_default(),
                links,
                pos: pos.unwrap_or_default(),
            });
        }
        if doc.order().len() < doc.nodes.len() {
            return Err("boucle entre les briques".into());
        }
        if placed < doc.nodes.len() {
            doc.arrange(catalog);
            // les notes, sous les briques
            let below = doc.nodes.iter().map(|n| n.pos[1]).fold(0.0, f32::max) + STEP_Y;
            for n in doc.nodes.iter_mut() {
                if catalog.get(&n.type_).is_some_and(NodeSpec::is_note) {
                    n.pos = [0.0, below];
                }
            }
        }
        Ok(doc)
    }

    pub fn to_json(&self, catalog: &Catalog) -> Value {
        let mut nodes = Map::new();
        for n in &self.nodes {
            let mut out = Map::new();
            out.insert("type".into(), json!(n.type_));
            out.insert("params".into(), Value::Object(n.params.clone()));
            let single = |t: &str, f: fn(&NodeSpec) -> usize| {
                catalog.get(t).is_some_and(|s| f(s) == 1)
            };
            let target = |l: &Link| {
                let short = self
                    .node(&l.node)
                    .is_some_and(|s| single(&s.type_, |s| s.outputs.len()));
                if short {
                    json!(l.node)
                } else {
                    json!(format!("{}.{}", l.node, l.port))
                }
            };
            if let Some(first) = n.links.values().next() {
                let value = if single(&n.type_, |s| s.inputs.len()) {
                    target(first)
                } else {
                    Value::Object(
                        n.links.iter().map(|(p, l)| (p.clone(), target(l))).collect(),
                    )
                };
                out.insert("in".into(), value);
            }
            out.insert(
                "ui".into(),
                json!({"pos": [n.pos[0].round() as i64, n.pos[1].round() as i64]}),
            );
            nodes.insert(n.id.clone(), Value::Object(out));
        }
        let mut doc = Map::new();
        doc.insert("version".into(), json!(VERSION));
        let about = [
            ("name", &self.name),
            ("description", &self.description),
            ("icon", &self.icon),
        ];
        for (key, value) in about {
            if !value.is_empty() {
                doc.insert(key.into(), json!(value));
            }
        }
        doc.insert("nodes".into(), Value::Object(nodes));
        Value::Object(doc)
    }

    // --------------------------------------------------------- parcours

    /// Briques, sources d'abord. Une boucle laisse ses briques de côté.
    pub fn order(&self) -> Vec<String> {
        let mut done: HashSet<&str> = HashSet::new();
        let mut out = Vec::new();
        loop {
            let ready: Vec<&Node> = self
                .nodes
                .iter()
                .filter(|n| {
                    !done.contains(n.id.as_str())
                        && n.links.values().all(|l| done.contains(l.node.as_str()))
                })
                .collect();
            if ready.is_empty() {
                return out;
            }
            for n in ready {
                done.insert(&n.id);
                out.push(n.id.clone());
            }
        }
    }

    /// `id` et tout ce dont elle dépend.
    pub fn upstream(&self, id: &str) -> Vec<String> {
        let mut out = vec![id.to_string()];
        let mut i = 0;
        while i < out.len() {
            if let Some(n) = self.node(&out[i]) {
                for l in n.links.values() {
                    if !out.contains(&l.node) {
                        out.push(l.node.clone());
                    }
                }
            }
            i += 1;
        }
        out
    }

    /// Entrées alimentées par une brique : (brique, entrée).
    pub fn children(&self, id: &str) -> Vec<(String, String)> {
        self.nodes
            .iter()
            .flat_map(|n| {
                n.links
                    .iter()
                    .filter(|(_, l)| l.node == id)
                    .map(|(p, _)| (n.id.clone(), p.clone()))
            })
            .collect()
    }

    pub fn sources(&self, catalog: &Catalog) -> Vec<String> {
        self.nodes
            .iter()
            .filter(|n| catalog.get(&n.type_).is_some_and(NodeSpec::is_source))
            .map(|n| n.id.clone())
            .collect()
    }

    /// Tout l'amont est-il relié, avec un fichier au départ ?
    pub fn ready(&self, id: &str, catalog: &Catalog) -> bool {
        self.upstream(id).iter().all(|u| {
            let Some(n) = self.node(u) else { return false };
            let Some(spec) = catalog.get(&n.type_) else { return false };
            spec.inputs.keys().all(|p| n.links.contains_key(p))
                && (!spec.is_source() || !n.paths().is_empty())
        })
    }

    /// Empreinte de ce qui détermine l'image d'une brique : tant qu'elle ne
    /// change pas, l'aperçu affiché est à jour.
    pub fn signature(&self, id: &str) -> String {
        let mut out = String::new();
        for u in self.upstream(id) {
            if let Some(n) = self.node(&u) {
                out += &format!(
                    "{}|{}|{}|{:?};",
                    n.id,
                    n.type_,
                    Value::Object(n.params.clone()),
                    n.links
                );
            }
        }
        out
    }

    // ---------------------------------------------------------- édition

    fn free_id(&self, base: &str) -> String {
        if self.node(base).is_none() {
            return base.to_string();
        }
        (2..)
            .map(|i| format!("{base}-{i}"))
            .find(|id| self.node(id).is_none())
            .expect("identifiant libre")
    }

    pub fn add(&mut self, type_: &str, pos: [f32; 2]) -> String {
        let id = self.free_id(type_);
        self.nodes.push(Node {
            id: id.clone(),
            type_: type_.to_string(),
            params: Map::new(),
            links: BTreeMap::new(),
            pos: snap(pos),
        });
        id
    }

    /// Copie d'une brique, avec les mêmes entrées.
    pub fn duplicate(&mut self, id: &str) -> Option<String> {
        let mut copy = self.node(id)?.clone();
        copy.id = self.free_id(&copy.type_);
        copy.pos = snap([copy.pos[0] + 2.0 * GRID, copy.pos[1] + 4.0 * GRID]);
        let new = copy.id.clone();
        self.nodes.push(copy);
        Some(new)
    }

    /// La sortie `from` peut-elle alimenter l'entrée `port` de `to` ?
    pub fn can_connect(
        &self,
        catalog: &Catalog,
        from: &Link,
        to: &str,
        port: &str,
    ) -> Result<(), Refusal> {
        if from.node == to {
            return Err(Refusal::SameNode);
        }
        let ty = |id: &str, name: &str, out: bool| {
            let spec = catalog.get(&self.node(id)?.type_)?;
            if out { &spec.outputs } else { &spec.inputs }.get(name).cloned()
        };
        match (ty(&from.node, &from.port, true), ty(to, port, false)) {
            (Some(a), Some(b)) if a == b => {}
            _ => return Err(Refusal::Type),
        }
        if self.upstream(&from.node).iter().any(|u| u == to) {
            return Err(Refusal::Loop);
        }
        Ok(())
    }

    /// Relie (une entrée n'a qu'une source : l'ancienne est remplacée).
    pub fn connect(
        &mut self,
        catalog: &Catalog,
        from: Link,
        to: &str,
        port: &str,
    ) -> Result<(), Refusal> {
        self.can_connect(catalog, &from, to, port)?;
        if let Some(n) = self.node_mut(to) {
            n.links.insert(port.to_string(), from);
        }
        Ok(())
    }

    pub fn disconnect(&mut self, node: &str, port: &str) -> Option<Link> {
        self.node_mut(node)?.links.remove(port)
    }

    /// Supprime une brique en refermant la chaîne derrière elle.
    pub fn remove(&mut self, catalog: &Catalog, id: &str) {
        let Some(gone) = self.node(id).cloned() else { return };
        let children = self.children(id);
        self.nodes.retain(|n| n.id != id);
        for (child, port) in children {
            self.disconnect(&child, &port);
            for link in gone.links.values() {
                if self.connect(catalog, link.clone(), &child, &port).is_ok() {
                    break;
                }
            }
        }
    }

    /// Glisse une brique dans un lien existant (celui qui arrive sur
    /// `port` de `to`).
    pub fn insert_in_link(&mut self, catalog: &Catalog, id: &str, to: &str, port: &str) -> bool {
        let Some(link) = self.node(to).and_then(|n| n.links.get(port).cloned()) else {
            return false;
        };
        if id == to || id == link.node {
            return false;
        }
        let mut next = self.clone();
        if next.link_any(catalog, &link, id)
            && next.link_from(catalog, id, to, port)
        {
            *self = next;
            return true;
        }
        false
    }

    /// Document où une brique en remplace une autre : même place, mêmes
    /// liens, réglages communs repris. None si un des liens n'irait plus.
    /// Une brique déjà posée quitte d'abord sa chaîne, qui se referme.
    pub fn replace(&self, catalog: &Catalog, target: &str, with: &With) -> Option<(Doc, String)> {
        let mut next = self.clone();
        let id = match with {
            With::New(type_) => next.add(type_, [0.0, 0.0]),
            With::Node(id) => {
                let mut node = next.node(id).filter(|_| id != target)?.clone();
                next.remove(catalog, id);
                node.links.clear();
                next.nodes.push(node);
                id.clone()
            }
        };
        let old = next.node(target)?.clone();
        let old_spec = catalog.get(&old.type_)?;
        let spec = catalog.get(&next.node(&id)?.type_)?;
        if old_spec.inputs.is_empty() && !spec.inputs.is_empty() {
            return None; // une source ne peut céder sa place qu'à une source
        }
        for (port, link) in &old.links {
            let ty = old_spec.inputs.get(port)?;
            let taken = &next.node(&id)?.links;
            let free = |p: &&String| spec.inputs.get(*p) == Some(ty) && !taken.contains_key(*p);
            let to = Some(port).filter(free).or_else(|| spec.inputs.keys().find(free))?.clone();
            next.connect(catalog, link.clone(), &id, &to).ok()?;
        }
        for (child, port) in next.children(target) {
            if !next.link_from(catalog, &id, &child, &port) {
                return None;
            }
        }
        if matches!(with, With::New(_)) {
            let same = old.type_ == spec.type_;
            for p in &spec.params {
                let value = old.params.get(&p.name).zip(old_spec.param(&p.name));
                if let Some((v, _)) = value.filter(|(v, o)| same_meaning(o, p, v, same)) {
                    next.node_mut(&id)?.params.insert(p.name.clone(), v.clone());
                }
            }
        }
        // même rang dans le document : l'ordre d'exécution ne bouge pas
        let mut node = next.nodes.remove(next.nodes.iter().position(|n| n.id == id)?);
        node.pos = old.pos;
        let rank = next.nodes.iter().position(|n| n.id == target)?;
        next.nodes[rank] = node;
        Some((next, id))
    }

    /// Relie `from` à la première entrée compatible de `to`.
    pub fn link_any(&mut self, catalog: &Catalog, from: &Link, to: &str) -> bool {
        let port = (|| {
            let out = catalog.get(&self.node(&from.node)?.type_)?;
            let ty = out.outputs.get(&from.port)?;
            NodeSpec::port_of_type(&catalog.get(&self.node(to)?.type_)?.inputs, ty)
        })();
        port.is_some_and(|p| self.connect(catalog, from.clone(), to, &p).is_ok())
    }

    /// Relie la première sortie compatible de `from` à une entrée.
    pub fn link_from(&mut self, catalog: &Catalog, from: &str, to: &str, port: &str) -> bool {
        let out = (|| {
            let ty = catalog.get(&self.node(to)?.type_)?.inputs.get(port)?;
            NodeSpec::port_of_type(&catalog.get(&self.node(from)?.type_)?.outputs, ty)
        })();
        out.is_some_and(|port_out| {
            let link = Link { node: from.to_string(), port: port_out };
            self.connect(catalog, link, to, port).is_ok()
        })
    }

    /// Ajoute une brique à la suite d'une autre. Au milieu d'une chaîne elle
    /// s'insère (la suite est décalée) ; ailleurs elle ouvre une branche.
    pub fn add_after(&mut self, catalog: &Catalog, type_: &str, after: &str) -> Option<String> {
        let prev = self.node(after)?.clone();
        let port = catalog.get(&prev.type_)?.outputs.keys().next()?.clone();
        let children = self.children(after);
        let mut next = self.clone();
        let id = next.add(type_, [prev.pos[0] + STEP_X, prev.pos[1]]);
        if !next.link_any(catalog, &Link { node: after.into(), port }, &id) {
            return None;
        }
        let inserted = match children.as_slice() {
            [(child, child_port)] => next.link_from(catalog, &id, child, child_port),
            _ => false,
        };
        if inserted {
            let mut moved: Vec<String> = vec![id.clone()];
            let mut i = 0;
            while i < moved.len() {
                for (c, _) in next.children(&moved[i].clone()) {
                    if !moved.contains(&c) {
                        moved.push(c);
                    }
                }
                i += 1;
            }
            for m in &moved[1..] {
                if let Some(n) = next.node_mut(m) {
                    n.pos[0] += STEP_X;
                }
            }
        } else {
            // branche : sous les briques déjà posées à cet endroit
            let taken: Vec<[f32; 2]> = next
                .nodes
                .iter()
                .filter(|n| n.id != id)
                .map(|n| n.pos)
                .collect();
            let n = next.node_mut(&id)?;
            while taken.iter().any(|p| {
                (p[0] - n.pos[0]).abs() < STEP_X * 0.8 && (p[1] - n.pos[1]).abs() < STEP_Y * 0.8
            }) {
                n.pos[1] += STEP_Y;
            }
        }
        *self = next;
        Some(id)
    }

    /// Range les briques en colonnes, de la source vers les sorties. Les notes
    /// restent où on les a mises.
    pub fn arrange(&mut self, catalog: &Catalog) {
        let mut depth: HashMap<String, usize> = HashMap::new();
        let mut rows: HashMap<usize, usize> = HashMap::new();
        for id in self.order() {
            let Some(n) = self.node(&id) else { continue };
            if catalog.get(&n.type_).is_some_and(NodeSpec::is_note) {
                continue;
            }
            let d = n
                .links
                .values()
                .filter_map(|l| depth.get(&l.node))
                .max()
                .map_or(0, |d| d + 1);
            let row = rows.entry(d).or_insert(0);
            let pos = [d as f32 * STEP_X, *row as f32 * STEP_Y];
            *row += 1;
            depth.insert(id.clone(), d);
            if let Some(n) = self.node_mut(&id) {
                n.pos = pos;
            }
        }
    }

    /// Reprend les fichiers d'un autre document (changement de preset : on
    /// garde les images sur lesquelles on travaillait).
    pub fn adopt_files(&mut self, old: &Doc, catalog: &Catalog) {
        let files: Vec<Vec<String>> = old
            .sources(catalog)
            .iter()
            .filter_map(|id| old.node(id).map(Node::paths))
            .filter(|p| !p.is_empty())
            .collect();
        let empty: Vec<String> = self
            .sources(catalog)
            .into_iter()
            .filter(|id| self.node(id).is_some_and(|n| n.paths().is_empty()))
            .collect();
        for (id, paths) in empty.iter().zip(files) {
            if let Some(n) = self.node_mut(id) {
                n.set_paths(&paths);
            }
        }
    }
}

#[cfg(test)]
pub mod tests {
    use super::*;

    /// Extrait fidèle du catalogue du moteur.
    pub fn catalog() -> Catalog {
        let image = json!({"image": "image"});
        let node = |t: &str, i: &Value, o: &Value, p: Value, slow: bool, w: bool, tags: Value| {
            json!({"type": t, "title": t, "help": "", "inputs": i, "outputs": o,
                   "params": p, "slow": slow, "writes_files": w, "tags": tags})
        };
        let none = json!({});
        Catalog::from_value(&json!([
            node("load", &none, &image,
                 json!([{"name": "paths", "kind": "paths", "default": [],
                         "extensions": ["png", "jpg"]}]),
                 false, false, json!(["source"])),
            node("matte_ai", &image, &image,
                 json!([{"name": "model", "kind": "enum", "default": "ben3",
                         "choices": ["ben3", "u2net"], "open": true}]),
                 true, false, json!(["matte"])),
            node("crop", &image, &image,
                 json!([{"name": "mode", "kind": "enum", "default": "auto",
                         "choices": ["auto", "manual", "none"]},
                        {"name": "padding", "kind": "int", "default": 0, "min": 0,
                         "max": 4096, "soft_max": 64, "when": {"mode": ["auto"]}},
                        {"name": "rect", "kind": "rect", "default": null,
                         "when": {"mode": ["manual"]}}]),
                 false, false, json!(["crop"])),
            node("save", &image, &none,
                 json!([{"name": "formats", "kind": "flags", "default": ["ico"],
                         "choices": ["ico", "png"]}]),
                 false, true, json!([])),
            // brique imaginaire à deux entrées, dont une d'un autre type
            node("blend", &json!({"a": "image", "b": "image", "m": "mask"}),
                 &json!({"image": "image", "mask": "mask"}), json!([]),
                 false, false, json!([])),
        ]))
        .unwrap()
    }

    pub fn chain() -> Doc {
        Doc::from_json(
            &json!({"version": 1, "nodes": {
                "src": {"type": "load", "params": {"paths": ["a.png"]}},
                "crop": {"type": "crop", "in": "src"},
                "out": {"type": "save", "in": "crop"}}}),
            &catalog(),
        )
        .unwrap()
    }

    fn out(node: &str) -> Link {
        Link { node: node.into(), port: "image".into() }
    }

    #[test]
    fn json_round_trip_keeps_order_links_and_positions() {
        let c = catalog();
        let doc = chain();
        assert_eq!(doc.order(), ["src", "crop", "out"]);
        assert_eq!(doc.node("out").unwrap().pos, [2.0 * STEP_X, 0.0]);
        let v = doc.to_json(&c);
        assert_eq!(v["nodes"]["crop"]["in"], "src");
        assert_eq!(v["version"], 2);
        let keys: Vec<_> = v["nodes"].as_object().unwrap().keys().collect();
        assert_eq!(keys, ["src", "crop", "out"]);
        assert_eq!(Doc::from_json(&v, &c).unwrap(), doc);
        // plusieurs entrées / sorties : forme longue
        let mut doc = doc;
        let b = doc.add("blend", [0.0, 0.0]);
        doc.connect(&c, out("src"), &b, "b").unwrap();
        let s = doc.add("save", [0.0, 0.0]);
        doc.connect(&c, out(&b), &s, "image").unwrap();
        let v = doc.to_json(&c);
        assert_eq!(v["nodes"]["blend"]["in"], json!({"b": "src"}));
        assert_eq!(v["nodes"]["save"]["in"], "blend.image");
        assert_eq!(Doc::from_json(&v, &c).unwrap(), doc);
    }

    #[test]
    fn unusable_documents_are_refused_without_panic() {
        let c = catalog();
        for v in [
            json!(null),
            json!({"nodes": {}}),
            json!({"nodes": {"a": 1}}),
            json!({"nodes": {"a": {"type": "zzz"}}}),
            json!({"nodes": {"a": {"type": "crop", "in": "zzz"}}}),
            json!({"nodes": {"a": {"type": "crop", "in": 3}}}),
            json!({"nodes": {"a": {"type": "load", "in": "a"}}}),
            json!({"nodes": {"a": {"type": "crop", "in": "b"},
                             "b": {"type": "crop", "in": "a"}}}),
        ] {
            assert!(Doc::from_json(&v, &c).is_err(), "{v}");
        }
    }

    #[test]
    fn impossible_links_are_refused() {
        let c = catalog();
        let mut doc = chain();
        assert_eq!(doc.can_connect(&c, &out("crop"), "crop", "image"), Err(Refusal::SameNode));
        let b = doc.add("blend", [0.0, 0.0]);
        assert_eq!(doc.can_connect(&c, &out("src"), &b, "m"), Err(Refusal::Type));
        assert_eq!(doc.can_connect(&c, &out("out"), &b, "a"), Err(Refusal::Type));
        doc.connect(&c, out("crop"), &b, "a").unwrap();
        assert_eq!(doc.connect(&c, out(&b), "crop", "image"), Err(Refusal::Loop));
        assert_eq!(doc.node("crop").unwrap().links["image"], out("src"));
    }

    #[test]
    fn removing_a_node_closes_the_chain() {
        let c = catalog();
        let mut doc = chain();
        doc.remove(&c, "crop");
        assert_eq!(doc.node("out").unwrap().links["image"], out("src"));
        doc.remove(&c, "src");
        assert!(doc.node("out").unwrap().links.is_empty());
    }

    #[test]
    fn adding_after_inserts_or_branches() {
        let c = catalog();
        let mut doc = chain();
        let cut = doc.add_after(&c, "matte_ai", "src").unwrap();
        assert_eq!(doc.order(), ["src", "matte_ai", "crop", "out"]);
        assert_eq!(doc.node("out").unwrap().pos[0], 3.0 * STEP_X);
        assert_eq!(doc.node(&cut).unwrap().pos[0], STEP_X);
        // une brique sans sortie ne peut pas s'insérer : nouvelle branche
        let save = doc.add_after(&c, "save", "crop").unwrap();
        assert_eq!(save, "save");
        assert_eq!(doc.children("crop").len(), 2);
        assert_ne!(doc.node(&save).unwrap().pos, doc.node("out").unwrap().pos);
        // rien à la suite d'un enregistrement, ni de source après une brique
        let before = doc.clone();
        assert!(doc.add_after(&c, "crop", "out").is_none());
        assert!(doc.add_after(&c, "load", "src").is_none());
        assert_eq!(doc, before);
    }

    #[test]
    fn inserting_in_a_link() {
        let c = catalog();
        let mut doc = chain();
        let cut = doc.add("matte_ai", [0.0, 0.0]);
        assert!(doc.insert_in_link(&c, &cut, "crop", "image"));
        assert_eq!(doc.order(), ["src", "matte_ai", "crop", "out"]);
        let before = doc.clone();
        let mut doc2 = doc.clone();
        assert!(!doc2.insert_in_link(&c, "crop", "crop", "image"));
        assert!(!doc2.insert_in_link(&c, "out", "crop", "image"));
        assert_eq!(doc2, before);
    }

    #[test]
    fn signature_follows_upstream_only() {
        let c = catalog();
        let mut doc = chain();
        let (crop, src) = (doc.signature("crop"), doc.signature("src"));
        doc.node_mut("out").unwrap().params.insert("size".into(), json!(64));
        doc.node_mut("crop").unwrap().pos = [9.0, 9.0];
        assert_eq!(doc.signature("crop"), crop);
        doc.node_mut("crop").unwrap().params.insert("padding".into(), json!(4));
        assert_ne!(doc.signature("crop"), crop);
        assert_eq!(doc.signature("src"), src);
        assert!(doc.ready("out", &c));
        doc.node_mut("src").unwrap().set_paths(&[]);
        assert!(!doc.ready("out", &c));
    }

    #[test]
    fn presets_keep_current_files_and_conditions_hide_params() {
        let c = catalog();
        let mut preset = chain();
        preset.node_mut("src").unwrap().set_paths(&[]);
        preset.adopt_files(&chain(), &c);
        assert_eq!(preset.node("src").unwrap().paths(), ["a.png"]);
        let spec = c.get("crop").unwrap();
        let n = preset.node_mut("crop").unwrap();
        let shown = |n: &Node| -> Vec<String> {
            spec.params.iter().filter(|p| n.applies(spec, p)).map(|p| p.name.clone()).collect()
        };
        assert_eq!(shown(n), ["mode", "padding"]);
        n.params.insert("mode".into(), json!("manual"));
        assert_eq!(shown(n), ["mode", "rect"]);
    }

    #[test]
    fn nodes_sit_on_the_grid() {
        assert_eq!(snap([5.0, 7.0]), [0.0, 12.0]);
        assert_eq!(snap([-17.0, 18.5]), [-12.0, 24.0]);
        let c = catalog();
        let mut doc = Doc::from_json(
            &json!({"nodes": {"a": {"type": "load", "ui": {"pos": [247, -6]}}}}),
            &c,
        )
        .unwrap();
        assert_eq!(doc.node("a").unwrap().pos, [252.0, -12.0]);
        let id = doc.add("crop", [100.0, 31.0]);
        assert_eq!(doc.node(&id).unwrap().pos, [96.0, 36.0]);
        let copy = doc.duplicate(&id).unwrap();
        assert_eq!(doc.node(&copy).unwrap().pos, [120.0, 84.0]);
        doc.arrange(&c);
        assert!(doc.nodes.iter().all(|n| snap(n.pos) == n.pos));
    }

    #[test]
    fn replacing_keeps_place_links_and_common_settings() {
        let c = catalog();
        let mut doc = chain();
        let extra = doc.add("save", [480.0, 216.0]);
        doc.connect(&c, out("crop"), &extra, "image").unwrap();
        let (next, id) = doc.replace(&c, "crop", &With::New("matte_ai".into())).unwrap();
        assert_eq!(id, "matte_ai");
        assert!(next.node("crop").is_none());
        assert_eq!(next.node(&id).unwrap().pos, doc.node("crop").unwrap().pos);
        assert_eq!(next.node(&id).unwrap().links["image"], out("src"));
        assert_eq!(next.children(&id).len(), 2);
        let ids: Vec<_> = next.nodes.iter().map(|n| n.id.as_str()).collect();
        assert_eq!(ids, ["src", "matte_ai", "out", "save"]);
        // une source garde ses images ; rien d'autre ne peut la remplacer
        let (next, id) = doc.replace(&c, "src", &With::New("load".into())).unwrap();
        assert_eq!(next.node(&id).unwrap().paths(), ["a.png"]);
        assert!(doc.replace(&c, "src", &With::New("crop".into())).is_none());
        // liens impossibles à reprendre
        assert!(doc.replace(&c, "crop", &With::New("save".into())).is_none());
        assert!(doc.replace(&c, "crop", &With::New("load".into())).is_none());
        assert!(doc.replace(&c, "crop", &With::New("zzz".into())).is_none());
        assert!(doc.replace(&c, "zzz", &With::New("crop".into())).is_none());
        // plusieurs entrées : chaque lien garde le port du même nom
        let mut two = doc.clone();
        let b = two.add("blend", [0.0, 0.0]);
        two.connect(&c, out("src"), &b, "b").unwrap();
        let (next, id) = two.replace(&c, &b, &With::New("blend".into())).unwrap();
        assert_eq!(next.node(&id).unwrap().links["b"], out("src"));
    }

    #[test]
    fn replacing_with_a_node_already_there() {
        let c = catalog();
        // libre, avec ses propres réglages
        let mut doc = chain();
        let cut = doc.add("matte_ai", [0.0, 300.0]);
        doc.node_mut(&cut).unwrap().params.insert("model".into(), json!("u2net"));
        let (next, id) = doc.replace(&c, "crop", &With::Node(cut.clone())).unwrap();
        assert_eq!(id, cut);
        assert_eq!(next.order(), ["src", "matte_ai", "out"]);
        assert_eq!(next.node(&cut).unwrap().params["model"], "u2net");
        // prise ailleurs dans la même chaîne : la chaîne se referme
        let mut doc = chain();
        doc.add_after(&c, "matte_ai", "src").unwrap();
        doc.add_after(&c, "crop", "crop").unwrap();
        assert_eq!(doc.order(), ["src", "matte_ai", "crop", "crop-2", "out"]);
        let (next, _) = doc.replace(&c, "crop-2", &With::Node("matte_ai".into())).unwrap();
        assert_eq!(next.order(), ["src", "crop", "matte_ai", "out"]);
        assert!(doc.replace(&c, "crop", &With::Node("crop".into())).is_none());
        // refus : l'original n'a pas bougé
        let before = doc.clone();
        assert!(doc.replace(&c, "crop", &With::Node("out".into())).is_none());
        assert_eq!(doc, before);
    }

    #[test]
    fn numbers_are_not_carried_between_different_nodes() {
        let v: Value = serde_json::from_str(include_str!("catalog.json")).unwrap();
        let c = Catalog::from_value(&v["nodes"]).unwrap();
        let mut doc = Doc::default();
        let a = doc.add("matte", [0.0, 0.0]);
        doc.node_mut(&a).unwrap().params.insert("tolerance".into(), json!(60));
        let (next, id) = doc.replace(&c, &a, &With::New("crop".into())).unwrap();
        assert!(next.node(&id).unwrap().params.is_empty());
        let (next, id) = doc.replace(&c, &a, &With::New("matte".into())).unwrap();
        assert_eq!(next.node(&id).unwrap().params["tolerance"], 60);
        let s = doc.add("save", [0.0, 0.0]);
        for (k, v) in [("dir", json!("d")), ("name", json!("n")), ("format", json!("png"))] {
            doc.node_mut(&s).unwrap().params.insert(k.into(), v);
        }
        let (next, id) = doc.replace(&c, &s, &With::New("save_icon".into())).unwrap();
        let p = &next.node(&id).unwrap().params;
        assert_eq!((p.len(), &p["dir"], &p["name"]), (2, &json!("d"), &json!("n")));
    }
}
