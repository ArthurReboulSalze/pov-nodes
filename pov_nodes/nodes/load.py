"""Brique Charger : un ou plusieurs fichiers image. Avec plusieurs fichiers,
le graphe est exécuté une fois par fichier (c'est la file de traitement)."""

import os

from ..graph import NodeSpec, Param, error, warning
from ..processing import LOAD_EXTENSIONS, load_image


def accepts(path):
    """Le fichier a-t-il une extension prise en charge ? (fichier glissé
    dans la fenêtre, filtre du sélecteur)."""
    return os.path.splitext(path)[1].lstrip(".").lower() in LOAD_EXTENSIONS


def _run(ctx, inputs, params):
    path = params["paths"][0]
    img = load_image(path)
    ctx.info.update(path=path, size=[img.width, img.height])
    return {"image": img}


def _token(params):
    # un fichier modifié sur le disque doit être rechargé ; un fichier
    # introuvable est signalé par le chargement lui-même, pas ici
    try:
        st = os.stat(params["paths"][0])
        return (os.path.abspath(params["paths"][0]), st.st_mtime_ns, st.st_size)
    except OSError:
        return None


def _lint(node, graph):
    paths = node.params["paths"]
    if not paths:
        yield error("empty_paths", "aucun fichier à charger", param="paths")
    for path in paths:
        if not os.path.isfile(path):
            yield warning("missing_file", f"fichier introuvable : {path} "
                                          "(cet élément échouera)", param="paths")


SPEC = NodeSpec(
    type="load",
    title="Load",
    help="Load one or several image files. With several files the graph "
         "runs once per file (batch queue).",
    run=_run,
    params=(
        Param("paths", "paths", default=[], extensions=LOAD_EXTENSIONS,
              help="Image file path(s)."),
    ),
    outputs={"image": "image"},
    tags=frozenset({"source"}),
    lint=_lint,
    cache_token=_token,
    order=10,
)
