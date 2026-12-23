"""Anciens documents : remise au format courant.

Version 1 : une seule brique « save » écrivait tout (formats ico, icns,
hicolor, png, png_square). Version 2 : « save » écrit une image, « save_icon »
les icônes ; « matte_color » et « matte_ai » sont devenues les deux méthodes
de « matte ». Un ancien document reste accepté partout : il est converti à la
lecture, sans jamais être modifié sur le disque.
"""

VERSION = 2
_OLD_KEYS = ("formats", "size", "fit")
_NEW_KEYS = ("format", "quality")
_MATTES = {"matte_color": "simple", "matte_ai": "ai"}


def _old_matte(node):
    return isinstance(node, dict) and isinstance(node.get("type"), str) \
        and node["type"] in _MATTES


def _matte(node):
    params = node.get("params") or {}
    if isinstance(params, dict):
        params = dict({"method": _MATTES[node["type"]]}, **params)
    return dict(node, type="matte", params=params)


def _old_save(node, old_doc):
    if not isinstance(node, dict) or node.get("type") != "save":
        return False
    params = node.get("params", {})
    if not isinstance(params, dict):
        return False
    formats = params.get("formats", [])
    if isinstance(formats, str):
        formats = [formats]
    if not isinstance(formats, list) or \
            not all(isinstance(f, str) for f in formats):
        return False        # illisible : la validation le dira
    if any(k in params for k in _NEW_KEYS):
        return False        # déjà une brique d'aujourd'hui, quel que soit
                            # le numéro de version écrit dans le document
    return old_doc or any(k in params for k in _OLD_KEYS)


def upgrade(doc):
    """Document au format courant (le même objet s'il l'est déjà)."""
    if not isinstance(doc, dict) or not isinstance(doc.get("nodes"), dict):
        return doc
    old_doc = doc.get("version") == 1
    nodes = doc["nodes"]
    if not old_doc and not any(_old_save(n, False) or _old_matte(n)
                               for n in nodes.values()):
        return doc
    out = dict(doc, version=VERSION, nodes={})
    for node_id, node in nodes.items():
        if not _old_save(node, old_doc):
            out["nodes"][node_id] = _matte(node) if _old_matte(node) else node
            continue
        params = node.get("params", {})
        formats = params.get("formats", ["ico"])
        if isinstance(formats, str):
            formats = [formats]
        place = {k: params[k] for k in ("dir", "name") if k in params}
        icons = [f for f in formats if f != "png"]
        if icons or "png" not in formats:
            kept = {k: v for k, v in params.items() if k != "formats"}
            size = kept.get("size")
            if isinstance(size, (int, float)) and not isinstance(size, bool):
                kept["size"] = min(size, 1024)
            out["nodes"][node_id] = dict(node, type="save_icon",
                                         params=dict(kept, formats=icons))
        if "png" in formats:
            image_id = node_id
            while image_id in out["nodes"] or \
                    image_id != node_id and image_id in nodes:
                image_id += "-png"
            image = dict(node, type="save", params=dict(place, format="png"))
            pos = (node.get("ui") or {}).get("pos") \
                if isinstance(node.get("ui"), dict) else None
            if image_id != node_id and isinstance(pos, list) and len(pos) == 2:
                image["ui"] = dict(node["ui"], pos=[pos[0], pos[1] + 216])
            out["nodes"][image_id] = image
    return out
