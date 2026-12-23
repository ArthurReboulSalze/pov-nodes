"""Brique Enregistrer (icône) : .ico Windows, .icns macOS, jeu hicolor Linux,
PNG carré."""

import os

from PIL import Image

from .. import exporters
from ..graph import NodeSpec, Param, error, warning
from ..processing import prepare_base
from .save import output_name

FORMATS = ("ico", "icns", "hicolor", "png_square")
# une icône ne dépasse jamais 1024 px : au-delà l'image est réduite d'office
MAX_SIDE = 1024

# formats dont la taille dépend du paramètre « size »
_SIZED_BEYOND_ICO = {"icns", "hicolor", "png_square"}


def _source(ctx, img):
    """Image ramenée à 1024 px au plus, en le signalant."""
    if max(img.size) <= MAX_SIDE:
        return img
    scale = MAX_SIDE / max(img.size)
    small = img.resize((max(1, round(img.width * scale)),
                        max(1, round(img.height * scale))), Image.LANCZOS)
    ctx.notice("icon_downscaled",
               f"image de {img.width}×{img.height} px réduite à "
               f"{small.width}×{small.height} px : une icône ne dépasse pas "
               f"{MAX_SIDE} px")
    return small


def _mode(params):
    return "remplir" if params["fit"] == "fill" else "ajuster"


def _skipped(ctx, img, params):
    if "ico" in params["formats"]:
        skipped = exporters.ico_sizes(img, params["size"], _mode(params))[1]
        if skipped:
            ctx.notice("ico_sizes_skipped",
                       "tailles ICO plus grandes que l'image, non écrites : "
                       + ", ".join(str(s) for s in skipped))


def _run(ctx, inputs, params):
    img = _source(ctx, inputs["image"])
    dest = params["dir"] or ctx.item["dir"]
    name = output_name(params["name"], ctx.item["stem"])
    size, mode, formats = params["size"], _mode(params), params["formats"]
    messages = ctx.info.setdefault("messages", [])
    os.makedirs(dest, exist_ok=True)

    if "ico" in formats:
        kept, _ = exporters.ico_sizes(img, size, mode)
        for path in exporters.export_ico(
                img, os.path.join(dest, f"{name}.ico"), size, mode):
            ctx.wrote(path)
        messages.append(f"ICO : {name}.ico ({kept[0]}→{kept[-1]} px)")
        _skipped(ctx, img, params)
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
    if "png_square" in formats:
        path = os.path.join(dest, f"{name}_{size}px.png")
        prepare_base(img, size, mode).save(path, format="PNG")
        ctx.wrote(path)
        messages.append(f"PNG : {os.path.basename(path)}")
    ctx.info.update(dir=dest, name=name)
    return {}


def _preview(ctx, inputs, params):
    """Le carré de l'icône à sa plus grande taille, sans rien écrire."""
    img = _source(ctx, inputs["image"])
    _skipped(ctx, img, params)
    out = prepare_base(img, params["size"], _mode(params))
    ctx.info.update(size=[out.width, out.height])
    return {"image": out}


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
        if other.type == "save_icon" and (q["dir"], q["name"]) == \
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
    type="save_icon",
    title="Save icon",
    help="Write icons. ico: Windows icon, transparency-safe at every size; "
         "icns: macOS icon; hicolor: Linux icon set; png_square: one square "
         f"PNG at `size`. Images larger than {MAX_SIDE} px are downscaled "
         "first (a notice says so).",
    run=_run,
    preview=_preview,
    params=(
        Param("formats", "flags", default=["ico"], choices=FORMATS,
              help="Icon formats to write."),
        Param("size", "int", default=256, min=1, max=MAX_SIDE,
              help="Largest icon size and square PNG side, in px."),
        Param("fit", "enum", default="fit", choices=("fit", "fill"),
              help="fit keeps the whole image (transparent bands), fill "
                   "covers the square (centre crop). Never distorted."),
        Param("dir", "dir", default="",
              help="Output folder; empty = next to the source file."),
        Param("name", "string", default="{stem}",
              help="Output base name; {stem} is the source file name."),
    ),
    inputs={"image": "image"},
    side_effect=True,
    lint=_lint,
    order=91,
)
