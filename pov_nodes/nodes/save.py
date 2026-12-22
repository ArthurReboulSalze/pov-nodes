"""Brique Enregistrer : écrit l'image dans un ou plusieurs formats."""

import os

from .. import exporters
from ..graph import NodeSpec, Param, error, warning
from ..processing import prepare_base

FORMATS = ("ico", "icns", "hicolor", "png", "png_square")

# formats dont la taille dépend du paramètre « size »
_SIZED_BEYOND_ICO = {"icns", "hicolor", "png_square"}


def output_name(template, stem):
    """Nom de base des fichiers : « {stem} » = nom du fichier source."""
    return template.replace("{stem}", stem).strip() or "icone"


def _run(ctx, inputs, params):
    img = inputs["image"]
    dest = params["dir"] or ctx.item["dir"]
    name = output_name(params["name"], ctx.item["stem"])
    size = params["size"]
    mode = "remplir" if params["fit"] == "fill" else "ajuster"
    formats = params["formats"]
    messages = ctx.info.setdefault("messages", [])
    os.makedirs(dest, exist_ok=True)

    if "ico" in formats:
        kept, skipped = exporters.ico_sizes(img, size, mode)
        for path in exporters.export_ico(
                img, os.path.join(dest, f"{name}.ico"), size, mode):
            ctx.wrote(path)
        messages.append(f"ICO : {name}.ico ({kept[0]}→{kept[-1]} px)")
        if skipped:
            ctx.notice("ico_sizes_skipped",
                       "tailles ICO plus grandes que l'image, non écrites : "
                       + ", ".join(str(s) for s in skipped))
    if "icns" in formats:
        written = exporters.export_icns(
            img, os.path.join(dest, f"{name}.icns"), size, mode)
        for path in written:
            ctx.wrote(path)
        messages.append(f"ICNS : {os.path.basename(written[0])}")
    if "hicolor" in formats:
        written = exporters.export_png_set(img, dest, name, size, mode)
        for path in written:
            ctx.wrote(path)
        sizes = [s for s in exporters.HICOLOR_SIZES if s <= size]
        messages.append(f"Set PNG : {len(written)} fichiers hicolor "
                        f"({sizes[0]}→{sizes[-1]} px)")
    if "png" in formats:
        path = os.path.join(dest, f"{name}.png")
        img.save(path, format="PNG")
        ctx.wrote(path)
        messages.append(f"PNG : {name}.png ({img.width}×{img.height}, "
                        "pleine résolution)")
    if "png_square" in formats:
        path = os.path.join(dest, f"{name}_{size}px.png")
        prepare_base(img, size, mode).save(path, format="PNG")
        ctx.wrote(path)
        messages.append(f"PNG : {os.path.basename(path)}")
    ctx.info.update(dir=dest, name=name)
    return {}


def _lint(node, graph):
    p = node.params
    formats = set(p["formats"])
    if not formats:
        yield error("no_formats", "aucun format à écrire", param="formats")
    if any(sep in p["name"] for sep in ("/", "\\")):
        yield error("bad_param", "name : pas de séparateur de dossier dans "
                                 "le nom (utiliser « dir »)", param="name")
    if "ico" in formats and p["size"] > 256 and not formats & _SIZED_BEYOND_ICO:
        yield warning("ico_size_capped", "un ICO s'arrête à 256 px : "
                      f"la taille {p['size']} n'apporte rien ici", param="size")
    for other in graph.sinks():
        if other.id == node.id:
            break
        q = other.params
        if other.type == "save" and (q["dir"], q["name"]) == \
                (p["dir"], p["name"]):
            shared = formats & set(q["formats"])
            if q["size"] != p["size"]:
                shared.discard("png_square")    # la taille est dans le nom
            if shared:
                yield warning(
                    "same_output",
                    f"écrit les mêmes fichiers que « {other.id} » "
                    f"({', '.join(sorted(shared))}) : le dernier écrase "
                    "l'autre")


SPEC = NodeSpec(
    type="save",
    title="Save",
    help="Write the image. ico: Windows icon, transparency-safe at every "
         "size; icns: macOS icon; hicolor: Linux icon set; png: the image "
         "at full resolution; png_square: one square PNG at `size`.",
    run=_run,
    params=(
        Param("formats", "flags", default=["ico"], choices=FORMATS,
              help="Formats to write."),
        Param("dir", "dir", default="",
              help="Output folder; empty = next to the source file."),
        Param("name", "string", default="{stem}",
              help="Output base name; {stem} is the source file name."),
        Param("size", "int", default=256, min=1, max=16384, soft_max=1024,
              help="Largest icon size and square PNG side, in px."),
        Param("fit", "enum", default="fit", choices=("fit", "fill"),
              help="Icons and square PNG: fit keeps the whole image "
                   "(transparent bands), fill covers the square (centre "
                   "crop). Never distorted."),
    ),
    inputs={"image": "image"},
    side_effect=True,
    lint=_lint,
    order=90,
)
