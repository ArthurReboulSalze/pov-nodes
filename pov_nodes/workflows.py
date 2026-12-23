"""Workflows : la chaîne d'icône standard, la liaison des fichiers sources
et les presets (graphes enregistrés, réutilisables).

Un preset est un graphe sans ses fichiers d'entrée :

    {"version": 1, "name": "ai-cutout", "description": "…", "nodes": {…}}

Les presets fournis vivent dans `pov_nodes/presets/` ; ceux de l'utilisateur
dans son dossier de configuration (`%APPDATA%\\PovNodes\\presets` sous
Windows, `~/.config/PovNodes/presets` ailleurs), ou dans le dossier donné par
la variable d'environnement POV_NODES_PRESETS. Un preset utilisateur masque
un preset fourni du même nom.
"""

import copy
import json
import os
import re
import shutil

from .compat import upgrade
from .graph import RUN_ONLY, GraphError, analyse, default_registry
from .nodes.load import accepts

BUILTIN_DIR = os.path.join(os.path.dirname(os.path.abspath(__file__)), "presets")
# le nom devient un nom de fichier, sur tous les systèmes : ni séparateur, ni
# caractère réservé par Windows, ni point ou espace à la fin
_NAME = re.compile(r"^\w(?:[\w \-'’().,+&×#!]{0,62}[\w\-'’)+×#!])?$")
_RESERVED = re.compile(r"^(con|prn|aux|nul|com\d|lpt\d)(\..*)?$", re.I)


# ------------------------------------------------------------ chaîne standard

def icon_workflow(paths=(), matte=None, crop=None, save=None, resize=None):
    """Chaîne standard : load → [resize] → [matte] → [crop] → [save].

    resize, matte, crop, save : paramètres de la brique, ou None pour
    l'omettre

    Document de la version 1 (une seule brique « save », avec « formats ») :
    c'est la forme que le CLI historique a toujours produite ; elle est
    convertie à la lecture comme tout ancien document."""
    nodes = {"load": {"type": "load", "params": {"paths": list(paths)}}}
    last = "load"

    def add(node_id, type_, params):
        nonlocal last
        nodes[node_id] = {"type": type_, "params": dict(params), "in": last}
        last = node_id

    if resize is not None:
        add("resize", "resize", resize)
    if matte is not None:
        add("matte", "matte", matte)
    if crop is not None:
        add("crop", "crop", crop)
    if save is not None:
        add("save", "save", save)
    return {"version": 1, "nodes": nodes}


# ------------------------------------------------------------ fichiers source

def source_ids(doc, registry=None):
    """Identifiants des briques Charger d'un document."""
    registry = registry or default_registry()
    nodes = doc.get("nodes") if isinstance(doc, dict) else None
    out = []
    for node_id, node in (nodes if isinstance(nodes, dict) else {}).items():
        type_ = node.get("type") if isinstance(node, dict) else None
        if type_ in registry and "source" in registry.get(type_).tags:
            out.append(node_id)
    return out


def node_params(doc, node_id):
    """Dictionnaire « params » d'une brique du document, créé au besoin."""
    params = doc["nodes"][node_id].setdefault("params", {})
    if not isinstance(params, dict):
        raise ValueError(f"« {node_id} » : « params » doit être un objet")
    return params


def supported(paths):
    """Ne garde que les fichiers pris en charge (extension)."""
    return [p for p in paths if accepts(p)]


def bind_inputs(doc, paths, node=None, registry=None):
    """Copie du document dont une brique Charger reçoit `paths`.

    C'est ce que fait la fenêtre quand on y glisse des fichiers, et le CLI
    quand on lui donne des fichiers pour un preset. `node` désigne la brique
    quand le graphe en a plusieurs."""
    if isinstance(paths, str):
        paths = [paths]
    ids = source_ids(doc, registry)
    if node is None:
        if not ids:
            raise ValueError("aucune brique Charger dans ce graphe")
        if len(ids) > 1:
            raise ValueError("plusieurs briques Charger : préciser laquelle "
                             f"({', '.join(ids)})")
        node = ids[0]
    elif node not in ids:
        raise ValueError(f"« {node} » n'est pas une brique Charger")
    out = copy.deepcopy(doc)
    node_params(out, node)["paths"] = list(paths)
    return out


# -------------------------------------------------------------------- presets

def config_dir():
    """Dossier de configuration de l'utilisateur.

    L'application s'appelait Pov'Icon : au premier appel, son dossier
    « IcoTool » est recopié (l'original reste en place). La fenêtre fait la
    même chose, voir state.rs."""
    if os.name == "nt":
        base = os.environ.get("APPDATA") or os.path.expanduser("~")
    else:
        base = os.environ.get("XDG_CONFIG_HOME") or \
            os.path.join(os.path.expanduser("~"), ".config")
    folder, old = os.path.join(base, "PovNodes"), os.path.join(base, "IcoTool")
    if not os.path.exists(folder) and os.path.isdir(old):
        tmp = f"{folder}.{os.getpid()}.tmp"
        try:
            shutil.copytree(old, tmp)
            os.rename(tmp, folder)      # d'un coup : jamais à moitié recopié
        except OSError:
            shutil.rmtree(tmp, ignore_errors=True)
    return folder


def presets_dir():
    """Dossier des presets de l'utilisateur."""
    override = os.environ.get("POV_NODES_PRESETS")
    if override:
        return override
    return os.path.join(config_dir(), "presets")


def _check_name(name):
    if not isinstance(name, str) or not _NAME.match(name) \
            or _RESERVED.match(name):
        raise ValueError("nom de preset invalide : lettres, chiffres, "
                         "espaces et ponctuation courante (- _ ' . , + ( )), "
                         "64 caractères au plus")
    return name


def _read(path):
    with open(path, encoding="utf-8") as f:
        doc = json.load(f)
    if not isinstance(doc, dict):
        raise ValueError("preset illisible")
    return doc


def _scan(folder, builtin):
    out = {}
    if not os.path.isdir(folder):
        return out
    for filename in sorted(os.listdir(folder)):
        if not filename.lower().endswith(".json"):
            continue
        path = os.path.join(folder, filename)
        name = os.path.splitext(filename)[0]
        try:
            doc = _read(path)
        except (OSError, ValueError):
            continue    # fichier abîmé : ignoré plutôt que de tout bloquer
        out[name.lower()] = {
            "name": name, "description": str(doc.get("description", "")),
            "icon": str(doc.get("icon") or ""),
            "builtin": builtin, "path": path}
    return out


def list_presets():
    """Presets disponibles, triés par nom :
    [{"name", "description", "icon", "builtin", "path"}]."""
    found = _scan(BUILTIN_DIR, True)
    found.update(_scan(presets_dir(), False))
    return sorted(found.values(), key=lambda p: p["name"].lower())


def load_preset(name):
    """Document d'un preset (prêt pour bind_inputs)."""
    for preset in list_presets():
        if preset["name"].lower() == str(name).lower():
            return _read(preset["path"])
    raise ValueError(f"preset inconnu : {name}")


def save_preset(name, doc, description=None, keep_inputs=False, icon=None):
    """Enregistre un graphe comme preset utilisateur -> chemin du fichier.

    Les fichiers d'entrée sont retirés (sauf keep_inputs) : un preset est une
    recette, pas un travail en cours. Un graphe incomplet est accepté, un
    graphe incohérent (brique ou réglage inconnu, boucle) est refusé."""
    _check_name(name)
    out = upgrade(copy.deepcopy(doc))
    if not keep_inputs:
        for node_id in source_ids(out):
            node_params(out, node_id)["paths"] = []
    graph, issues = analyse(out)
    blocking = [i for i in issues if i["level"] == "error"
                and i["code"] not in RUN_ONLY]
    if graph is None or blocking:
        raise GraphError(blocking or issues)
    saved = {"version": out.get("version", 2), "name": name,
             "description": description if description is not None
             else str(out.get("description", ""))}
    if icon is not None:
        if not isinstance(icon, str) or not re.fullmatch(r"[\w-]{0,32}", icon):
            raise ValueError("icon : nom d'un pictogramme attendu")
        saved["icon"] = icon
    saved.update({k: v for k, v in out.items() if k not in saved})
    folder = presets_dir()
    os.makedirs(folder, exist_ok=True)
    path = os.path.join(folder, f"{name}.json")
    tmp = path + ".tmp"
    with open(tmp, "w", encoding="utf-8") as f:
        json.dump(saved, f, ensure_ascii=False, indent=2)
        f.write("\n")
    os.replace(tmp, path)   # écriture atomique : jamais de preset à moitié écrit
    return path


def delete_preset(name):
    """Supprime un preset utilisateur (les presets fournis ne se suppriment
    pas)."""
    _check_name(name)
    for preset in _scan(presets_dir(), False).values():
        if preset["name"].lower() == name.lower():
            os.remove(preset["path"])
            return
    if any(p["name"].lower() == name.lower()
           for p in _scan(BUILTIN_DIR, True).values()):
        raise ValueError(f"« {name} » est un preset fourni : il ne peut pas "
                         "être supprimé")
    raise ValueError(f"preset inconnu : {name}")
