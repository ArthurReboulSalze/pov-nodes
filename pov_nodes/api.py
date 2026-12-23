"""Couche commune aux prises agentiques (CLI, serveur JSONL, serveur MCP).

Chaque fonction prend et rend des données sérialisables en JSON : les trois
prises ne font que transporter ces mêmes objets.

Un « workflow » se désigne de trois façons : un document (dict), le nom d'un
preset, ou le chemin d'un fichier .json.
"""

import base64
import copy
import glob
import json
import os

from PIL import Image

from . import workflows
from .compat import upgrade
from .executor import Executor
from .graph import Graph, GraphError, analyse, default_registry, validate

PREVIEW_MAX_SIDE = 768


# ----------------------------------------------------------- désignation

def expand_paths(paths):
    """Développe les motifs « *.png » (le shell de Windows ne le fait pas).
    Un motif sans correspondance est gardé tel quel : il échouera avec un
    message qui le cite."""
    out = []
    for path in paths:
        found = []
        if ("*" in path or "?" in path) and not os.path.exists(path):
            found = sorted(p for p in glob.glob(path, recursive=True)
                           if os.path.isfile(p))
        out += found or [path]
    return out


def load_workflow(ref):
    """Document désigné par `ref` (dict, nom de preset ou chemin .json),
    au format courant."""
    return upgrade(_read_workflow(ref))


def _read_workflow(ref):
    if isinstance(ref, dict):
        return copy.deepcopy(ref)
    if not isinstance(ref, str) or not ref:
        raise ValueError("workflow attendu : un graphe, un nom de preset ou "
                         "un chemin de fichier .json")
    if ref.lower().endswith(".json") or "/" in ref or "\\" in ref:
        try:
            with open(ref, encoding="utf-8-sig") as f:
                doc = json.load(f)
        except OSError as exc:
            raise ValueError(f"fichier de workflow illisible : {ref} "
                             f"({exc.strerror or exc})") from exc
        except ValueError as exc:
            raise ValueError(f"JSON invalide dans {ref} : {exc}") from exc
        if not isinstance(doc, dict):
            raise ValueError(f"{ref} : le graphe doit être un objet JSON")
        return doc
    try:
        return workflows.load_preset(ref)
    except ValueError as exc:
        names = ", ".join(p["name"] for p in workflows.list_presets())
        raise ValueError(f"{exc} (disponibles : {names})") from exc


def resolve(ref, files=None, source=None, settings=None, output_dir=None):
    """Workflow prêt à l'emploi : document + adaptations du moment.

    files      : fichiers à placer dans la brique Charger
    source     : laquelle, si le graphe en a plusieurs
    settings   : {"brique.parametre": valeur}
    output_dir : dossier de toutes les briques d'écriture
    """
    doc = load_workflow(ref)
    if files:
        if isinstance(files, str):
            files = [files]
        doc = workflows.bind_inputs(doc, expand_paths(files), source)
    nodes = doc.get("nodes")
    nodes = nodes if isinstance(nodes, dict) else {}
    if output_dir:
        registry = default_registry()
        for node_id, node in nodes.items():
            type_ = node.get("type") if isinstance(node, dict) else None
            if type_ in registry and registry.get(type_).side_effect:
                workflows.node_params(doc, node_id)["dir"] = output_dir
    for key, value in (settings or {}).items():
        node_id, dot, param = key.partition(".")
        if not dot or not param:
            raise ValueError(f"réglage « {key} » : écrire brique.parametre")
        if not isinstance(nodes.get(node_id), dict):
            raise ValueError(f"réglage « {key} » : brique inconnue "
                             f"« {node_id} » (briques : {', '.join(nodes)})")
        workflows.node_params(doc, node_id)[param] = value
    return doc


# ------------------------------------------------------------- opérations

def nodes():
    """Catalogue des briques."""
    return {"ok": True, "nodes": default_registry().catalog()}


def check(doc):
    """Validation : {"ok", "errors", "warnings"}."""
    return validate(doc)


def run(doc, executor=None, on_event=None, cancel=None, keep=None):
    """Exécution complète -> rapport de `Executor.run` + « warnings ».

    keep : fichiers dont les résultats restent en cache pour les aperçus
    (défaut : le premier de chaque brique Charger).

    Un graphe refusé n'est pas exécuté : le rapport porte alors
    "invalid": true et la liste « errors »."""
    graph, issues = analyse(doc)
    errors = [i for i in issues if i["level"] == "error"]
    warnings = [i for i in issues if i["level"] == "warning"]
    if errors:
        return {"ok": False, "invalid": True, "cancelled": False,
                "ok_count": 0, "failed_count": 0, "items": [],
                "errors": errors, "warnings": warnings}
    if keep is None:
        keep = [s.params["paths"][0] for s in graph.sources()
                if s.params.get("paths")]
    report = (executor or Executor()).run(graph, on_event=on_event,
                                          cancel=cancel, keep=keep)
    return dict(report, warnings=warnings)


def default_preview_node(graph):
    """Brique montrée par défaut : celle qui alimente la première écriture,
    sinon la dernière du graphe."""
    for sink in graph.sinks():
        for parent in graph.parents(sink.id):
            return parent
    candidates = [i for i in graph.order
                  if graph.nodes[i].spec.outputs]
    if not candidates:
        raise ValueError("aucune brique à prévisualiser")
    return candidates[-1]


def preview(doc, node=None, executor=None, allow_slow=True, on_event=None,
            cancel=None):
    """Image produite par une brique -> (image ou None, description).

    N'écrit rien. L'image est None quand une extraction IA serait nécessaire
    et que allow_slow vaut False."""
    graph = Graph.parse(doc, for_run=False)
    node = node or default_preview_node(graph)
    if node not in graph.nodes:
        raise ValueError(f"brique inconnue « {node} » "
                         f"(briques : {', '.join(graph.nodes)})")
    result = (executor or Executor()).preview(
        graph, node, allow_slow=allow_slow, on_event=on_event, cancel=cancel)
    meta = {"node": node, "type": graph.nodes[node].type}
    for root in graph.roots_of(node):
        paths = graph.nodes[root].params.get("paths") or []
        meta["file"] = paths[0] if paths else None
        break
    if result is None:
        return None, dict(meta, pending=True)
    img = result.outputs["image"]
    meta.update(pending=False, size=[img.width, img.height],
                info=result.info, notices=result.notices)
    return img, meta


def render(img, max_side=None, background="transparent"):
    """Aperçu à montrer : réduit à max_side, sur fond transparent ou sur
    damier (la transparence se voit alors sans ambiguïté)."""
    if background not in ("transparent", "checker"):
        raise ValueError("background : transparent ou checker")
    if max_side is not None:
        if isinstance(max_side, bool) or not isinstance(max_side, int) \
                or max_side < 1:
            raise ValueError("max_side : entier positif attendu")
        scale = max_side / max(img.size)
        if scale < 1:
            img = img.resize((max(1, round(img.width * scale)),
                              max(1, round(img.height * scale))),
                             Image.LANCZOS)
    if background == "checker":
        tile = Image.new("RGBA", (32, 32), (255, 255, 255, 255))
        for box in ((0, 0, 16, 16), (16, 16, 32, 32)):
            tile.paste((204, 204, 204, 255), box)
        board = Image.new("RGBA", img.size)
        for y in range(0, img.height, 32):
            for x in range(0, img.width, 32):
                board.paste(tile, (x, y))
        img = Image.alpha_composite(board, img.convert("RGBA"))
    return img


# ---------------------------------------------------------------- presets

def presets():
    return {"ok": True, "presets": workflows.list_presets(),
            "user_dir": workflows.presets_dir(),
            "icon_names": sorted(_pictures("presets"))}


def preset(name):
    return {"ok": True, "name": name,
            "workflow": upgrade(workflows.load_preset(name))}


def icons():
    """Pictogrammes, en PNG base64 : ceux des briques par type (« _default »
    sert à celles qui n'ont pas le leur), et ceux qu'on peut donner à un
    preset, par nom."""
    return {"ok": True, "icons": _pictures("nodes"),
            "preset_icons": _pictures("presets")}


def _pictures(kind):
    folder = os.path.join(os.path.dirname(os.path.abspath(workflows.__file__)),
                          kind, "icons")
    out = {}
    for path in sorted(glob.glob(os.path.join(folder, "*.png"))):
        with open(path, "rb") as f:
            out[os.path.splitext(os.path.basename(path))[0]] = \
                base64.b64encode(f.read()).decode("ascii")
    return out


def preset_save(name, doc, description=None, overwrite=False, icon=None):
    """Enregistre un preset utilisateur. Un preset existant n'est remplacé
    que si on le demande. icon : nom d'un pictogramme (voir `icons`)."""
    if not overwrite:
        for known in workflows.list_presets():
            if not known["builtin"] and isinstance(name, str) \
                    and known["name"].lower() == name.lower():
                raise ValueError(f"le preset « {known['name']} » existe déjà : "
                                 "demander explicitement son remplacement "
                                 "(overwrite)")
    if icon:
        names = sorted(_pictures("presets"))
        if icon not in names:
            raise ValueError(f"icon inconnue : {icon!r} (au choix : "
                             f"{', '.join(names)})")
    path = workflows.save_preset(name, doc, description, icon=icon)
    return {"ok": True, "name": name, "path": path}


def preset_delete(name):
    workflows.delete_preset(name)
    return {"ok": True, "deleted": name}


def failure(exc):
    """Exception -> {"ok": false, "error", ["errors"]}."""
    out = {"ok": False, "error": str(exc) if isinstance(exc, ValueError)
           else f"{type(exc).__name__}: {exc}"}
    if isinstance(exc, GraphError):
        out["errors"] = [i for i in exc.issues if i["level"] == "error"]
    return out
