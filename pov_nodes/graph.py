"""Graphe de traitement : briques déclaratives, document JSON, validation.

Un graphe est un document JSON — la source unique pour la fenêtre, le CLI et
les agents :

    {"version": 2,
     "nodes": {
       "src":  {"type": "load", "params": {"paths": ["logo.png"]}},
       "cut":  {"type": "matte", "params": {"method": "ai"}, "in": "src"},
       "crop": {"type": "crop", "in": "cut"},
       "out":  {"type": "save_icon", "params": {"formats": ["ico"]},
                "in": "crop"}}}

« in » relie l'entrée d'une brique à la sortie d'une autre : un identifiant
("cut"), ou un dictionnaire {port: "brique"} / {port: "brique.port"} pour les
briques à plusieurs entrées. Une sortie peut alimenter plusieurs briques
(branches). Les clés « ui » (position sur le canevas, etc.) sont ignorées par
le moteur.

Ce module ne connaît aucune brique : chacune se déclare par un `NodeSpec`
(voir le paquet `pov_nodes.nodes`).
"""

import copy
import re
from dataclasses import dataclass, field

from .compat import VERSION, upgrade

_ID = re.compile(r"^[\w-]+$")

# Erreurs qui n'empêchent pas de calculer un aperçu partiel : elles ne
# bloquent que l'exécution complète du graphe.
RUN_ONLY = frozenset({"no_source", "no_sink", "empty_paths", "no_formats",
                      "missing_input"})


# ------------------------------------------------------------------ constats

def issue(level, code, message, node=None, param=None):
    """Constat de validation : level « error » ou « warning », code stable
    (lisible par une machine), message (lisible par un humain)."""
    out = {"level": level, "code": code, "message": message}
    if node is not None:
        out["node"] = node
    if param is not None:
        out["param"] = param
    return out


def error(code, message, node=None, param=None):
    return issue("error", code, message, node, param)


def warning(code, message, node=None, param=None):
    return issue("warning", code, message, node, param)


def _fmt(i):
    return f"{i['node']} : {i['message']}" if i.get("node") else i["message"]


class GraphError(ValueError):
    """Graphe refusé. `issues` porte le détail (erreurs et avertissements)."""

    def __init__(self, issues):
        self.issues = issues
        errs = [i for i in issues if i["level"] == "error"]
        super().__init__(" ; ".join(_fmt(i) for i in errs) or "graphe invalide")


# ---------------------------------------------------------------- paramètres

@dataclass(frozen=True)
class Param:
    """Réglage d'une brique.

    kind : int | float | bool | enum | color | rect | string | dir | paths
           | text (texte sur plusieurs lignes)
           | flags (liste de valeurs parmi `choices`)
    """
    name: str
    kind: str
    default: object = None
    help: str = ""
    min: float = None
    max: float = None
    soft_max: float = None        # borne conseillée pour un curseur
    choices: tuple = ()
    open: bool = False            # enum : valeurs hors liste acceptées
    auto: bool = False            # color : « auto » accepté
    extensions: tuple = ()        # paths : extensions prises en charge
    affects_output: bool = True   # False : ne change pas le résultat (ex. GPU)
    # (autre paramètre, valeurs) : n'agit que dans ces cas. Indicatif — sert à
    # masquer le réglage dans l'interface, jamais à refuser une valeur
    when: tuple = None
    # enum : fonction rendant les valeurs utilisables sur cette machine
    available: object = None

    def applies(self, params):
        """Le réglage agit-il avec ces valeurs-là ?"""
        return self.when is None or params.get(self.when[0]) in self.when[1]

    def _range(self, v):
        if self.min is not None and v < self.min or \
                self.max is not None and v > self.max:
            lo = "…" if self.min is None else self.min
            hi = "…" if self.max is None else self.max
            raise ValueError(f"{v} hors bornes [{lo}, {hi}]")
        return v

    def coerce(self, v):
        """Valeur normalisée, ou ValueError si elle est inacceptable."""
        k = self.kind
        if k in ("int", "float"):
            if isinstance(v, bool) or not isinstance(v, (int, float)):
                raise ValueError("nombre attendu")
            if k == "int":
                if isinstance(v, float) and not v.is_integer():
                    raise ValueError("entier attendu")
                v = int(v)
            return self._range(v)
        if k == "bool":
            if not isinstance(v, bool):
                raise ValueError("true ou false attendu")
            return v
        if k == "enum":
            if not isinstance(v, str) or not v:
                raise ValueError("texte attendu")
            if v not in self.choices and not self.open:
                raise ValueError(f"valeur inconnue {v!r} "
                                 f"(attendu : {', '.join(self.choices)})")
            return v
        if k == "color":
            if v == "auto" and self.auto:
                return "auto"
            if isinstance(v, str):
                text = v.strip().lstrip("#")
                if len(text) == 6:
                    try:
                        return [int(text[i:i + 2], 16) for i in (0, 2, 4)]
                    except ValueError:
                        pass
            elif isinstance(v, (list, tuple)) and len(v) == 3 and all(
                    isinstance(c, int) and not isinstance(c, bool)
                    and 0 <= c <= 255 for c in v):
                return list(v)
            raise ValueError("couleur attendue : [r, g, b] ou \"RRGGBB\""
                             + (" ou \"auto\"" if self.auto else ""))
        if k == "rect":
            if v is None:
                return None
            if isinstance(v, (list, tuple)) and len(v) == 4 and all(
                    isinstance(c, (int, float)) and not isinstance(c, bool)
                    for c in v):
                return [int(c) for c in v]
            raise ValueError("rectangle attendu : [x0, y0, x1, y1] ou null")
        if k in ("string", "dir", "text"):
            if not isinstance(v, str):
                raise ValueError("texte attendu")
            return v
        if k == "paths":
            if isinstance(v, str):
                v = [v]
            if not isinstance(v, (list, tuple)) or not all(
                    isinstance(p, str) and p for p in v):
                raise ValueError("liste de chemins attendue")
            return list(v)
        if k == "flags":
            if isinstance(v, str):
                v = [v]
            if not isinstance(v, (list, tuple)) or not all(
                    isinstance(f, str) for f in v):
                raise ValueError("liste de valeurs attendue")
            unknown = [f for f in v if f not in self.choices]
            if unknown:
                raise ValueError(f"valeur(s) inconnue(s) : {', '.join(unknown)} "
                                 f"(attendu : {', '.join(self.choices)})")
            return [c for c in self.choices if c in v]   # ordre canonique
        raise ValueError(f"type de paramètre inconnu : {k}")

    def clamp(self, v):
        """Ramène un nombre dans les bornes (anciens points d'entrée, qui
        toléraient les valeurs hors bornes)."""
        if self.kind in ("int", "float") and isinstance(v, (int, float)) \
                and not isinstance(v, bool):
            if self.kind == "int":
                v = int(round(v))
            if self.min is not None:
                v = max(self.min, v)
            if self.max is not None:
                v = min(self.max, v)
        return v

    def describe(self):
        out = {"name": self.name, "kind": self.kind,
               "default": copy.deepcopy(self.default), "help": self.help}
        for key in ("min", "max", "soft_max"):
            if getattr(self, key) is not None:
                out[key] = getattr(self, key)
        if self.choices:
            out["choices"] = list(self.choices)
        if self.open:
            out["open"] = True
        if self.auto:
            out["auto"] = True
        if self.extensions:
            out["extensions"] = list(self.extensions)
        if self.available is not None:
            out["available"] = list(self.available())
        if self.when:
            out["when"] = {self.when[0]: list(self.when[1])}
        return out


# -------------------------------------------------------------------- briques

@dataclass
class NodeSpec:
    """Déclaration d'une brique.

    run(ctx, inputs, params) -> {port de sortie: valeur}
    lint(node, graph)        -> constats propres à la brique (facultatif)
    cache_token(params)      -> état externe dont dépend le résultat, par
                                exemple la date de modification d'un fichier
    preview(ctx, inputs, params) -> {"image": …} : pour une brique d'écriture,
                                ce qu'elle écrirait, sans rien écrire
    """
    type: str
    title: str
    help: str
    run: object
    params: tuple = ()
    inputs: dict = field(default_factory=dict)    # port -> type de donnée
    outputs: dict = field(default_factory=dict)
    tags: frozenset = frozenset()
    # longue (IA) : jamais recalculée pour un aperçu. Ou (paramètre, valeurs) :
    # longue seulement dans ces cas
    slow: object = False
    side_effect: bool = False   # écrit des fichiers : jamais mise en cache
    lint: object = None
    cache_token: object = None
    preview: object = None
    order: int = 100            # rang dans le catalogue

    def is_slow(self, params):
        if isinstance(self.slow, tuple):
            return params.get(self.slow[0]) in self.slow[1]
        return bool(self.slow)

    def param(self, name):
        for p in self.params:
            if p.name == name:
                return p
        return None

    def normalise(self, raw):
        """Paramètres complets (défauts appliqués) + constats."""
        issues = []
        params = {p.name: copy.deepcopy(p.default) for p in self.params}
        if raw is None:
            raw = {}
        if not isinstance(raw, dict):
            return params, [error("bad_param", "« params » doit être un objet")]
        for name, value in raw.items():
            p = self.param(name)
            if p is None:
                known = ", ".join(q.name for q in self.params) or "aucun"
                issues.append(error(
                    "unknown_param",
                    f"paramètre inconnu « {name} » (connus : {known})",
                    param=name))
                continue
            try:
                params[name] = p.coerce(value)
            except ValueError as exc:
                issues.append(error("bad_param", f"{name} : {exc}", param=name))
        return params, issues

    def clamp(self, raw):
        """Paramètres connus, nombres ramenés dans les bornes."""
        return {k: self.param(k).clamp(v) for k, v in raw.items()
                if self.param(k) is not None}

    def describe(self):
        out = {"type": self.type, "title": self.title, "help": self.help,
                "inputs": dict(self.inputs), "outputs": dict(self.outputs),
                "params": [p.describe() for p in self.params],
                "slow": bool(self.slow), "writes_files": self.side_effect,
                "previews": bool(self.outputs) or self.preview is not None,
                "tags": sorted(self.tags)}
        if isinstance(self.slow, tuple):
            out["slow_when"] = {self.slow[0]: list(self.slow[1])}
        return out


class Registry:
    """Catalogue des briques disponibles."""

    def __init__(self):
        self._specs = {}

    def register(self, spec):
        if spec.type in self._specs:
            raise ValueError(f"brique déjà déclarée : {spec.type}")
        self._specs[spec.type] = spec
        return spec

    def get(self, type_):
        return self._specs[type_]

    def __contains__(self, type_):
        return isinstance(type_, str) and type_ in self._specs

    def __iter__(self):
        return iter(sorted(self._specs.values(),
                           key=lambda s: (s.order, s.type)))

    def catalog(self):
        """Description JSON de toutes les briques (interface, agents)."""
        return [spec.describe() for spec in self]


def default_registry():
    """Catalogue des briques fournies (import différé : les briques
    importent ce module)."""
    from . import nodes

    return nodes.REGISTRY


# --------------------------------------------------------------------- graphe

class Node:
    __slots__ = ("id", "spec", "params", "inputs")

    def __init__(self, id_, spec, params):
        self.id = id_
        self.spec = spec
        self.params = params
        self.inputs = {}        # port -> (brique source, port de sortie)

    @property
    def type(self):
        return self.spec.type

    def __repr__(self):
        return f"<Node {self.id}:{self.type}>"


class Graph:
    """Graphe analysé : briques normalisées, liaisons, ordre de calcul."""

    def __init__(self, nodes, order, issues=()):
        self.nodes = nodes
        self.order = order      # ordre topologique (sources d'abord)
        self.issues = list(issues)

    @classmethod
    def parse(cls, doc, registry=None, for_run=True):
        """Document -> Graph, ou GraphError. for_run=False tolère un graphe
        incomplet (aperçu d'une brique pendant l'édition)."""
        graph, issues = analyse(doc, registry)
        blocking = [i for i in issues if i["level"] == "error"
                    and (for_run or i["code"] not in RUN_ONLY)]
        if graph is None or blocking:
            raise GraphError(blocking or issues)
        return graph

    def parents(self, nid):
        return [src for src, _ in self.nodes[nid].inputs.values()]

    def children(self, nid):
        return [n.id for n in self.nodes.values()
                if any(src == nid for src, _ in n.inputs.values())]

    def _walk(self, nid, step):
        seen, queue, out = {nid}, list(step(nid)), []
        while queue:
            cur = queue.pop(0)
            if cur in seen:
                continue
            seen.add(cur)
            out.append(self.nodes[cur])
            queue.extend(step(cur))
        return out

    def upstream(self, nid):
        """Briques en amont, la plus proche d'abord."""
        return self._walk(nid, self.parents)

    def downstream(self, nid):
        """Briques en aval, la plus proche d'abord."""
        return self._walk(nid, self.children)

    def sources(self):
        return [self.nodes[i] for i in self.order
                if "source" in self.nodes[i].spec.tags]

    def sinks(self):
        return [self.nodes[i] for i in self.order
                if self.nodes[i].spec.side_effect]

    def roots_of(self, nid):
        """Briques sources dont dépend `nid` (elle-même si c'en est une)."""
        node = self.nodes[nid]
        if "source" in node.spec.tags:
            return [nid]
        return [n.id for n in self.upstream(nid) if "source" in n.spec.tags]


def _links(node, raw, nodes, raw_nodes, issues):
    ports = node.spec.inputs
    if raw is None:
        wanted = {}
    elif isinstance(raw, str):
        if len(ports) != 1:
            issues.append(error(
                "bad_link",
                "« in » : cette brique n'a pas d'entrée" if not ports else
                "« in » : préciser le port, {port: brique}", node.id))
            return {}
        wanted = {next(iter(ports)): raw}
    elif isinstance(raw, dict):
        wanted = raw
    else:
        issues.append(error("bad_link", "« in » : identifiant de brique ou "
                                        "objet {port: brique} attendu", node.id))
        return {}

    links, broken = {}, set()
    for port, ref in wanted.items():
        if port not in ports:
            known = ", ".join(ports) or "aucune"
            issues.append(error("bad_port", f"entrée inconnue « {port} » "
                                            f"(entrées : {known})", node.id))
            continue
        broken.add(port)
        if not isinstance(ref, str) or not ref:
            issues.append(error("bad_link", f"entrée « {port} » : identifiant "
                                            "de brique attendu", node.id))
            continue
        src_id, _, src_port = ref.partition(".")
        if src_id not in nodes:
            if src_id not in raw_nodes:     # sinon : déjà signalée en erreur
                issues.append(error("unknown_source",
                                    f"entrée « {port} » : brique inconnue "
                                    f"« {src_id} »", node.id))
            continue
        outs = nodes[src_id].spec.outputs
        if not src_port:
            if len(outs) != 1:
                issues.append(error(
                    "bad_port",
                    f"« {src_id} » n'a pas de sortie" if not outs else
                    f"« {src_id} » a plusieurs sorties : écrire "
                    f"« {src_id}.sortie »", node.id))
                continue
            src_port = next(iter(outs))
        elif src_port not in outs:
            issues.append(error("bad_port", f"« {src_id} » n'a pas de sortie "
                                            f"« {src_port} »", node.id))
            continue
        if outs[src_port] != ports[port]:
            issues.append(error(
                "type_mismatch",
                f"entrée « {port} » attend {ports[port]}, « {src_id}.{src_port} » "
                f"fournit {outs[src_port]}", node.id))
            continue
        broken.discard(port)
        links[port] = (src_id, src_port)
    for port in ports:
        if port not in links and port not in broken:
            issues.append(error("missing_input",
                                f"entrée « {port} » non reliée", node.id))
    return links


def _topological(nodes):
    """Ordre de calcul (ordre du document conservé), ou None s'il y a une
    boucle -> (ordre, briques prises dans une boucle)."""
    pending = {nid: {src for src, _ in n.inputs.values()}
               for nid, n in nodes.items()}
    order = []
    while True:
        ready = [nid for nid, deps in pending.items() if not deps]
        if not ready:
            break
        for nid in ready:
            order.append(nid)
            del pending[nid]
        for deps in pending.values():
            deps.difference_update(ready)
    return order, list(pending)


def analyse(doc, registry=None):
    """Analyse un document -> (Graph ou None, constats).

    Le graphe est None quand le document n'est pas exploitable du tout
    (structure illisible, boucle). Sinon il est rendu même avec des erreurs,
    pour que l'interface puisse les afficher brique par brique."""
    registry = registry or default_registry()
    issues = []
    doc = upgrade(doc)      # anciens documents : toujours acceptés
    if not isinstance(doc, dict):
        return None, [error("bad_document", "le graphe doit être un objet JSON")]
    version = doc.get("version", VERSION)
    if version != VERSION:
        issues.append(error("bad_version", f"version {version!r} non prise en "
                                           f"charge (attendu : {VERSION})"))
    raw_nodes = doc.get("nodes")
    if not isinstance(raw_nodes, dict) or not raw_nodes:
        issues.append(error("bad_document", "« nodes » doit être un objet non "
                                            "vide {identifiant: brique}"))
        return None, issues

    nodes = {}
    for nid, raw in raw_nodes.items():
        if not isinstance(nid, str) or not _ID.match(nid):
            issues.append(error("bad_id", f"identifiant invalide {nid!r} "
                                          "(lettres, chiffres, _ et -)"))
            continue
        if not isinstance(raw, dict):
            issues.append(error("bad_node", "une brique doit être un objet", nid))
            continue
        type_ = raw.get("type")
        if type_ not in registry:
            known = ", ".join(s.type for s in registry)
            issues.append(error("unknown_type", f"brique inconnue {type_!r} "
                                                f"(connues : {known})", nid))
            continue
        spec = registry.get(type_)
        params, found = spec.normalise(raw.get("params"))
        for i in found:
            i["node"] = nid
        issues.extend(found)
        for key in raw:
            if key not in ("type", "params", "in", "ui"):
                issues.append(warning("unknown_key",
                                      f"clé ignorée « {key} »", nid))
        nodes[nid] = Node(nid, spec, params)

    for nid, node in nodes.items():
        node.inputs = _links(node, raw_nodes[nid].get("in"), nodes,
                             raw_nodes, issues)

    order, looped = _topological(nodes)
    if looped:
        issues.append(error("cycle", "boucle entre les briques : "
                                     + ", ".join(looped)))
        return None, issues
    graph = Graph(nodes, order, issues)

    if not graph.sources():
        issues.append(error("no_source", "aucune brique Charger"))
    if not graph.sinks():
        issues.append(error("no_sink", "aucune brique Enregistrer : rien ne "
                                       "serait écrit"))
    for nid in order:
        node = nodes[nid]
        if node.spec.outputs and not graph.children(nid):
            issues.append(warning("dead_end", "sortie inutilisée", nid))
        if node.spec.lint is not None:
            for i in node.spec.lint(node, graph) or ():
                i.setdefault("node", nid)
                issues.append(i)
    return graph, issues


def validate(doc, registry=None):
    """Rapport de validation pour une exécution complète :
    {"ok", "errors": [...], "warnings": [...]}."""
    _, issues = analyse(doc, registry)
    errors = [i for i in issues if i["level"] == "error"]
    return {"ok": not errors, "errors": errors,
            "warnings": [i for i in issues if i["level"] == "warning"]}
