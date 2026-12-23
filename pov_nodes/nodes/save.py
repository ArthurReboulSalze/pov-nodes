"""Brique Enregistrer (image) : écrit l'image dans un format courant."""

import os

from PIL import Image

from ..graph import NodeSpec, Param, error, warning

FORMATS = ("auto", "png", "jpeg", "webp")
EXTENSIONS = {"png": ".png", "jpeg": ".jpg", "webp": ".webp"}


def output_name(template, stem):
    """Nom de base des fichiers : « {stem} » = nom du fichier source."""
    return template.replace("{stem}", stem).strip() or "image"


def has_transparency(img):
    return "A" in img.getbands() and img.getchannel("A").getextrema()[0] < 255


def _prepare(ctx, img, params):
    """-> (format retenu, image telle qu'elle sera écrite)."""
    fmt = params["format"]
    transparent = has_transparency(img)
    if fmt == "auto":
        fmt = "png" if transparent else "jpeg"
    if fmt == "jpeg":
        if transparent:
            ctx.notice("jpeg_flattened", "le JPEG n'a pas de transparence : "
                       "les zones transparentes deviennent blanches")
            white = Image.new("RGBA", img.size, (255, 255, 255, 255))
            img = Image.alpha_composite(white, img.convert("RGBA"))
        img = img.convert("RGB")
    ctx.info.update(format=fmt, size=[img.width, img.height])
    return fmt, img


def _target(ctx, params, fmt):
    """Chemin du fichier à écrire. L'image source n'est jamais remplacée :
    si le nom tombe sur elle, « -2 » est ajouté."""
    dest = params["dir"] or ctx.item["dir"]
    name = output_name(params["name"], ctx.item["stem"])
    path = os.path.join(dest, name + EXTENSIONS[fmt])
    source = ctx.item["path"]
    if os.path.exists(path) and os.path.exists(source) and \
            os.path.samefile(path, source):
        name += "-2"
        path = os.path.join(dest, name + EXTENSIONS[fmt])
        ctx.notice("source_kept", "l'image d'origine n'est pas remplacée : "
                   f"fichier écrit sous le nom {os.path.basename(path)}")
    return dest, name, path


def _run(ctx, inputs, params):
    fmt, img = _prepare(ctx, inputs["image"], params)
    dest, name, path = _target(ctx, params, fmt)
    os.makedirs(dest, exist_ok=True)
    if fmt == "png":
        img.save(path, format="PNG")
    else:
        img.save(path, format=fmt.upper(), quality=params["quality"])
    ctx.wrote(path)
    ctx.info.update(dir=dest, name=name)
    ctx.info.setdefault("messages", []).append(
        f"{fmt.upper()} : {os.path.basename(path)} ({img.width}×{img.height})")
    return {}


def _preview(ctx, inputs, params):
    """L'image telle qu'elle serait écrite, sans rien écrire."""
    _, img = _prepare(ctx, inputs["image"], params)
    return {"image": img}


def _lint(node, graph):
    p = node.params
    if any(sep in p["name"] for sep in ("/", "\\")):
        yield error("bad_param", "name : pas de séparateur de dossier dans "
                                 "le nom (utiliser « dir »)", param="name")
    for other in graph.sinks():
        if other.id == node.id:
            break
        q = other.params
        if other.type == "save" and (q["dir"], q["name"]) == \
                (p["dir"], p["name"]) and \
                "auto" in (p["format"], q["format"]) or \
                other.type == "save" and (q["dir"], q["name"], q["format"]) \
                == (p["dir"], p["name"], p["format"]):
            yield warning("same_output",
                          f"peut écrire le même fichier que « {other.id} » : "
                          "le dernier écrase l'autre")


SPEC = NodeSpec(
    type="save",
    title="Save image",
    help="Write the image to a file. auto: PNG when the image has "
         "transparency, JPEG otherwise. The source image is never "
         "overwritten. For .ico / .icns / Linux icon sets, use save_icon.",
    run=_run,
    preview=_preview,
    params=(
        Param("format", "enum", default="auto", choices=FORMATS,
              help="File format; auto picks PNG or JPEG from the image."),
        Param("quality", "int", default=90, min=1, max=100,
              when=("format", ("auto", "jpeg", "webp")),
              help="JPEG / WebP quality 1-100."),
        Param("dir", "dir", default="",
              help="Output folder; empty = next to the source file."),
        Param("name", "string", default="{stem}",
              help="Output base name; {stem} is the source file name."),
    ),
    inputs={"image": "image"},
    side_effect=True,
    lint=_lint,
    order=90,
)
