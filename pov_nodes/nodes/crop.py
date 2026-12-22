"""Brique Recadrer : bords transparents (auto) ou rectangle manuel."""

from ..graph import NodeSpec, Param, warning
from ..processing import alpha_bounds


def _run(ctx, inputs, params):
    img = inputs["image"]
    mode = params["mode"]
    zone, out = None, img
    if mode == "auto":
        pad = params["padding"]
        bbox = alpha_bounds(img, tolerance=params["tolerance"])
        if bbox:
            zone = [max(0, bbox[0] - pad), max(0, bbox[1] - pad),
                    min(img.width, bbox[2] + pad),
                    min(img.height, bbox[3] + pad)]
            out = img.crop(tuple(zone))
    elif mode == "manual" and params["rect"]:
        x0, y0, x1, y1 = params["rect"]
        x0 = max(0, min(x0, img.width))
        y0 = max(0, min(y0, img.height))
        x1 = max(0, min(x1, img.width))
        y1 = max(0, min(y1, img.height))
        if x1 <= x0 or y1 <= y0:
            raise ValueError("rectangle de recadrage vide")
        zone = [x0, y0, x1, y1]
        out = img.crop(tuple(zone))
    whole = zone is None or zone == [0, 0, img.width, img.height]
    # zone : rectangle conservé, en pixels de l'image reçue (None = rien à
    # rogner) ; whole : l'image est ressortie entière
    ctx.info.update(zone=zone, whole=whole, size=[out.width, out.height],
                    source_size=[img.width, img.height])
    if mode == "auto" and whole and img.getchannel("A").getextrema()[0] == 255:
        ctx.notice("crop_noop", "recadrage auto sans effet : l'image n'a "
                                "aucune zone transparente")
    return {"image": out}


def _lint(node, graph):
    mode = node.params["mode"]
    if mode == "manual":
        if not node.params["rect"]:
            yield warning("manual_without_rect", "recadrage manuel sans "
                          "rectangle : l'image reste entière", param="rect")
        elif any(len(graph.nodes[r].params.get("paths") or []) > 1
                 for r in graph.roots_of(node.id)):
            yield warning("manual_rect_multi",
                          "le même rectangle, en pixels, sera appliqué à "
                          "chaque fichier quelle que soit sa taille",
                          param="rect")
    if mode == "auto":
        tags = lambda nodes: {t for n in nodes for t in n.spec.tags}
        if "matte" in tags(graph.downstream(node.id)) and \
                "matte" not in tags(graph.upstream(node.id)):
            yield warning("crop_before_matte",
                          "recadrage auto placé avant le détourage : il ne "
                          "verra pas la transparence créée ensuite")


SPEC = NodeSpec(
    type="crop",
    title="Crop",
    help="Crop the image. auto: trim transparent edges (tiny specks are "
         "ignored); manual: keep a rectangle given in pixels of the incoming "
         "image; none: pass through.",
    run=_run,
    params=(
        Param("mode", "enum", default="auto",
              choices=("auto", "manual", "none"), help="Cropping mode."),
        Param("tolerance", "int", default=0, min=0, max=100,
              when=("mode", ("auto",)),
              help="Mode auto: alpha tolerance 0-100 (0 = only fully "
                   "transparent pixels are trimmed)."),
        Param("padding", "int", default=0, min=0, max=4096, soft_max=64,
              when=("mode", ("auto",)),
              help="Mode auto: margin kept around the subject in px."),
        Param("rect", "rect", default=None, when=("mode", ("manual",)),
              help="Mode manual: [x0, y0, x1, y1]."),
    ),
    inputs={"image": "image"},
    outputs={"image": "image"},
    tags=frozenset({"crop"}),
    lint=_lint,
    order=50,
)
