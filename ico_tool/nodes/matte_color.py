"""Brique Détourer (fond uni) : rend transparent un fond de couleur unie."""

from .. import matting
from ..graph import NodeSpec, Param
from ._rules import matte_after_downscale


def _run(ctx, inputs, params):
    img = inputs["image"]
    color = params["color"]
    if color == "auto":
        color = matting.detect_bg_color(img) or (255, 255, 255)
    ctx.info["color"] = [int(c) for c in color]
    out = matting.remove_solid_background(
        img, color, tolerance=params["tolerance"],
        erode_px=params["erode"], feather_px=params["feather"])
    return {"image": out}


SPEC = NodeSpec(
    type="matte_color",
    title="Cut out: solid background",
    help="Make a solid-colour background transparent. Only areas connected "
         "to the image border are removed, so the same colour inside the "
         "subject is kept.",
    run=_run,
    params=(
        Param("color", "color", default="auto", auto=True,
              help="Background colour [r, g, b] or \"RRGGBB\"; \"auto\" "
                   "detects it from the image border."),
        Param("tolerance", "int", default=25, min=0, max=100,
              help="Colour tolerance 0-100."),
        Param("erode", "int", default=1, min=0, max=256, soft_max=20,
              help="Grow the removal into the subject by N px (kills "
                   "haloed edges)."),
        Param("feather", "int", default=1, min=0, max=64, soft_max=10,
              help="Alpha feathering radius in px."),
    ),
    inputs={"image": "image"},
    outputs={"image": "image"},
    tags=frozenset({"matte"}),
    lint=matte_after_downscale,
    order=30,
)
