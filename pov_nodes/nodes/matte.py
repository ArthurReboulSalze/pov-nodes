"""Brique Détourer : rend le fond transparent, par la couleur (simple) ou en
isolant le sujet avec un modèle IA (rembg)."""

from .. import matting
from ..graph import NodeSpec, Param, warning
from .resize import reduces

MODELS = tuple(m for m, _ in matting.REMBG_MODELS + matting.OPTIONAL_BACKENDS)
_SIMPLE = ("method", ("simple",))
_AI = ("method", ("ai",))


def _run(ctx, inputs, params):
    img = inputs["image"]
    if params["method"] == "ai":
        return {"image": matting.ai_extract(
            img, params["model"], progress_cb=ctx.progress,
            use_gpu=params["gpu"])}
    color = params["color"]
    if color == "auto":
        color = matting.detect_bg_color(img) or (255, 255, 255)
    ctx.info["color"] = [int(c) for c in color]
    return {"image": matting.remove_solid_background(
        img, color, tolerance=params["tolerance"],
        erode_px=params["erode"], feather_px=params["feather"])}


def _lint(node, graph):
    p = node.params
    if p["method"] == "ai" and p["model"] not in MODELS:
        yield warning("unknown_model",
                      f"modèle hors catalogue « {p['model']} » : "
                      "il sera demandé tel quel à rembg", param="model")
    if any(reduces(n) for n in graph.upstream(node.id)):
        yield warning("matte_after_downscale",
                      "détourage placé après une réduction : le contour sera "
                      "plus précis en détourant d'abord")


SPEC = NodeSpec(
    type="matte",
    title="Cut out",
    help="Make the background transparent. simple: remove a solid-colour "
         "background (only areas connected to the image border, so the same "
         "colour inside the subject is kept); ai: extract the subject with an "
         "AI model (rembg, runs locally; the first use of a model downloads "
         "its weights).",
    run=_run,
    params=(
        Param("method", "enum", default="simple", choices=("simple", "ai"),
              help="simple: solid background; ai: any background."),
        Param("color", "color", default="auto", auto=True, when=_SIMPLE,
              help="Background colour [r, g, b] or \"RRGGBB\"; \"auto\" "
                   "detects it from the image border."),
        Param("tolerance", "int", default=25, min=0, max=100, when=_SIMPLE,
              help="Colour tolerance 0-100."),
        Param("erode", "int", default=1, min=0, max=256, soft_max=20,
              when=_SIMPLE, help="Grow the removal into the subject by N px "
                                 "(kills haloed edges)."),
        Param("feather", "int", default=1, min=0, max=64, soft_max=10,
              when=_SIMPLE, help="Alpha feathering radius in px."),
        Param("model", "enum", default="ben3", choices=MODELS, open=True,
              when=_AI, help="rembg model id."),
        Param("gpu", "bool", default=False, affects_output=False, when=_AI,
              help="Try DirectML GPU acceleration (clean CPU fallback)."),
    ),
    inputs={"image": "image"},
    outputs={"image": "image"},
    tags=frozenset({"matte"}),
    slow=_AI,
    lint=_lint,
    order=30,
)
