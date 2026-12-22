"""Brique Détourer (IA) : extraction du sujet par un modèle (rembg)."""

from .. import matting
from ..graph import NodeSpec, Param, warning
from ._rules import matte_after_downscale

MODELS = tuple(m for m, _ in matting.REMBG_MODELS + matting.OPTIONAL_BACKENDS)


def _run(ctx, inputs, params):
    out = matting.ai_extract(inputs["image"], params["model"],
                             progress_cb=ctx.progress,
                             use_gpu=params["gpu"])
    return {"image": out}


def _lint(node, graph):
    if node.params["model"] not in MODELS:
        yield warning("unknown_model",
                      f"modèle hors catalogue « {node.params['model']} » : "
                      "il sera demandé tel quel à rembg", param="model")
    yield from matte_after_downscale(node, graph)


SPEC = NodeSpec(
    type="matte_ai",
    title="Cut out: AI",
    help="Extract the subject with an AI model (rembg, runs locally). The "
         "first use of a model downloads its weights. Slow: never recomputed "
         "for a live preview, only on an explicit run.",
    run=_run,
    params=(
        Param("model", "enum", default="ben3", choices=MODELS, open=True,
              help="rembg model id."),
        Param("gpu", "bool", default=False, affects_output=False,
              help="Try DirectML GPU acceleration (clean CPU fallback)."),
    ),
    inputs={"image": "image"},
    outputs={"image": "image"},
    tags=frozenset({"matte"}),
    slow=True,
    lint=_lint,
    order=40,
)
