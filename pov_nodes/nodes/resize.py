"""Brique Taille : réduire ou agrandir l'image, au besoin avec un modèle IA."""

from .. import upscaling
from ..graph import NodeSpec, Param, error, warning
from ..processing import RESAMPLE, fit_canvas

# garde-fou mémoire : 16 384 × 16 384 px
MAX_PIXELS = 1 << 28


def reduces(node):
    """La brique réduit-elle l'image à coup sûr ?"""
    return (node.type == "resize" and node.params["mode"] == "percent"
            and node.params["percent"] < 100)


def enlarges(node):
    """La brique agrandit-elle l'image à coup sûr ?"""
    return (node.type == "resize" and node.params["mode"] == "percent"
            and node.params["percent"] > 100)


def _target(size, params):
    w, h = size
    if params["mode"] == "percent":
        scale = params["percent"] / 100
    elif params["mode"] == "max_side":
        scale = params["max_side"] / max(w, h)
    else:
        return params["width"], params["height"]
    return max(1, round(w * scale)), max(1, round(h * scale))


def _run(ctx, inputs, params):
    img = inputs["image"]
    source = [img.width, img.height]
    width, height = _target(img.size, params)
    if width * height > MAX_PIXELS:
        raise ValueError(f"résultat trop grand : {width}×{height} px")
    resample = RESAMPLE[params["filter"]]
    if params["method"] == "ai":
        img = _upscaled(ctx, img, width, height, params)
        resample = RESAMPLE["lanczos"]
    if params["mode"] == "exact":
        mode = "remplir" if params["fit"] == "fill" else "ajuster"
        out = fit_canvas(img, width, height, mode, resample)
    elif (width, height) == img.size:
        out = img
    else:
        out = img.resize((width, height), resample)
    ctx.info.update(size=[out.width, out.height], source_size=source)
    return {"image": out}


def _upscaled(ctx, img, width, height, params):
    """Image agrandie par le modèle jusqu'à la taille voulue, proportions
    gardées ; telle quelle si elle est déjà assez grande."""
    pick = max if params["mode"] == "exact" and params["fit"] == "fill" else min
    factor = pick(width / img.width, height / img.height)
    if factor <= 1:
        ctx.notice("upscale_not_needed", "l'image est déjà assez grande : "
                                         "le modèle IA n'a pas servi")
        return img
    return upscaling.upscale(
        img, max(1, round(img.width * factor)),
        max(1, round(img.height * factor)), params["model"], params["gpu"],
        progress=ctx.progress, cancelled=ctx.cancelled)


def _lint(node, graph):
    p = node.params
    if p["method"] == "ai" and p["model"] not in upscaling.available():
        yield error("missing_model", f"modèle d'agrandissement « {p['model']} » "
                    f"non installé (dossier : {upscaling.folder()})",
                    param="model")
    if enlarges(node) and any(reduces(n) for n in graph.upstream(node.id)):
        yield warning("downscale_then_upscale",
                      "agrandissement après une réduction : les détails "
                      "perdus ne reviennent pas")


SPEC = NodeSpec(
    type="resize",
    title="Size",
    help="Shrink or enlarge the image. percent: scale factor; max_side: "
         "longest side in px; exact: width x height canvas, never distorted "
         "(fit = letterboxed, fill = centre-cropped). method ai: enlarge "
         "with an upscale model (Real-ESRGAN and the like), then reach the "
         "exact size; ignored when the image is already large enough.",
    run=_run,
    params=(
        Param("mode", "enum", default="percent",
              choices=("percent", "max_side", "exact"),
              help="How the target size is given."),
        Param("percent", "int", default=100, min=1, max=1600, soft_max=400,
              when=("mode", ("percent",)),
              help="Scale in % (mode percent). 50 halves, 200 doubles."),
        Param("max_side", "int", default=1024, min=1, max=16384,
              soft_max=4096, when=("mode", ("max_side",)),
              help="Longest side in px (mode max_side)."),
        Param("width", "int", default=512, min=1, max=16384, soft_max=4096,
              when=("mode", ("exact",)), help="Canvas width in px (mode exact)."),
        Param("height", "int", default=512, min=1, max=16384, soft_max=4096,
              when=("mode", ("exact",)), help="Canvas height in px (mode exact)."),
        Param("fit", "enum", default="fit", choices=("fit", "fill"),
              when=("mode", ("exact",)),
              help="Mode exact: fit keeps the whole image (transparent "
                   "bands), fill covers the canvas (centre crop)."),
        Param("method", "enum", default="filter", choices=("filter", "ai"),
              help="filter: classic resampling; ai: upscale model."),
        Param("model", "enum", default=upscaling.DEFAULT,
              choices=upscaling.KNOWN, open=True, available=upscaling.available,
              when=("method", ("ai",)),
              help="Upscale model, without .onnx; `available` lists the "
                   "installed ones."),
        Param("gpu", "bool", default=True, affects_output=False,
              when=("method", ("ai",)),
              help="Use the graphics card (DirectML); clean CPU fallback."),
        Param("filter", "enum", default="lanczos",
              choices=("lanczos", "bicubic", "bilinear", "nearest"),
              when=("method", ("filter",)),
              help="Resampling filter; nearest keeps pixel art crisp."),
    ),
    inputs={"image": "image"},
    outputs={"image": "image"},
    tags=frozenset({"resize"}),
    slow=("method", ("ai",)),
    lint=_lint,
    order=20,
)
