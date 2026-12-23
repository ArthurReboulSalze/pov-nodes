"""CLI de Pov'Nodes : conversions PNG → icônes sans interface.

Même moteur que l'application (détourage, recadrage, exports), pilotable par
des scripts ou un agent. Sortie lisible par défaut, `--json` pour une sortie
machine ; codes de retour : 0 = tout ok, 1 = échecs partiels, 2 = arguments.

Exemples :
    python -m pov_nodes.cli image.png
    python -m pov_nodes.cli img1.png img2.png -f ico,img -o sortie/
    python -m pov_nodes.cli *.png --ai ben3 -f ico --base 512 --json

Workflows (graphes de briques, voir `cli_graph`) :
    python -m pov_nodes.cli nodes | validate | run | preview | presets
"""

import argparse
import contextlib
import json
import os
import re
import sys

from . import api, matting
from .executor import Executor
from .graph import Graph, GraphError, default_registry
from .processing import stem_name
from .workflows import icon_workflow

FORMATS = ("ico", "icns", "png", "img", "sq")

# formats du CLI -> formats de la brique Enregistrer
SAVE_FORMATS = {"ico": "ico", "icns": "icns", "png": "hicolor",
                "img": "png", "sq": "png_square"}


def utf8_output():
    """Sortie en UTF-8 même redirigée : sous Windows un tuyau est en cp1252
    par défaut, ce qui casse le JSON accentué et fait échouer « ✓ »."""
    for stream in (sys.stdout, sys.stderr):
        with contextlib.suppress(AttributeError, ValueError, OSError):
            stream.reconfigure(encoding="utf-8")


@contextlib.contextmanager
def native_output_to_stderr():
    """onnxruntime écrit sa bannière d'erreur (DirectML) sur la sortie
    standard, au niveau du descripteur C : on la redirige vers stderr le
    temps d'une extraction, puis on restaure avant d'imprimer le rapport
    (sinon --json n'est plus parsable)."""
    matting.shield_stdout()
    saved_fd = os.dup(1)
    os.dup2(2, 1)
    try:
        yield
    finally:
        # vider le tampon pendant que fd 1 pointe encore vers stderr :
        # sinon la bannière (bufferisée) serait relâchée sur le vrai
        # stdout après la restauration
        sys.stdout.flush()
        os.dup2(saved_fd, 1)
        os.close(saved_fd)


def parse_rect(text):
    parts = [int(v) for v in re.split(r"[ ,;]+", text.strip())]
    if len(parts) != 4:
        raise ValueError("rect attendu : X0,Y0,X1,Y1")
    return parts


def build_parser():
    ap = argparse.ArgumentParser(
        prog="python -m pov_nodes.cli",
        description="Convert PNG images into icons (ICO / ICNS / Linux sets / "
                    "full-res and square PNGs), with optional background "
                    "removal. Runs fully locally.",
        epilog="Workflow commands: nodes, validate, run, preview, presets "
               "(add --help to each). To convert a file bearing one of these "
               "names, write ./run",
    )
    ap.add_argument("inputs", nargs="+", help="input image path(s)")
    ap.add_argument("-o", "--out", metavar="DIR",
                    help="output directory (default: each image's folder)")
    ap.add_argument("-f", "--formats", default="ico",
                    help="comma-separated subset of: ico,icns,png,img,sq "
                         "(default: ico). img = full-resolution PNG, "
                         "sq = square PNG at --base")
    ap.add_argument("-n", "--name",
                    help="output basename (single input only; default: input "
                         "filename stem)")
    ap.add_argument("--bg", metavar="RRGGBB|auto",
                    help="remove a solid background of this colour (hex), or "
                         "auto-detect it from the image borders")
    ap.add_argument("--tol", type=int, default=25,
                    help="solid-background tolerance 0-100 (default: 25)")
    ap.add_argument("--erode", type=int, default=1,
                    help="grow the removal into the subject by N px to kill "
                         "haloed edges (default: 1)")
    ap.add_argument("--feather", type=int, default=1,
                    help="alpha feathering radius in px (default: 1)")
    ap.add_argument("--ai", metavar="MODEL",
                    help="AI subject extraction instead of --bg (rembg model: "
                         "ben3, birefnet-general, isnet-general-use, u2net)")
    ap.add_argument("--gpu", action="store_true",
                    help="with --ai: try DirectML GPU acceleration (falls "
                         "back to CPU if unavailable)")
    ap.add_argument("--crop", choices=("auto", "none"), default="auto",
                    help="auto-crop transparent edges (default: auto)")
    ap.add_argument("--rect", metavar="X0,Y0,X1,Y1",
                    help="manual crop rectangle (overrides --crop)")
    ap.add_argument("--trim-tol", type=int, default=0,
                    help="alpha tolerance for transparent-edge cropping "
                         "(default: 0)")
    ap.add_argument("--pad", type=int, default=0,
                    help="margin kept around the subject in px (default: 0)")
    ap.add_argument("--base", type=int, default=256,
                    help="base size in px: largest icon size and square PNG "
                         "side (default: 256)")
    ap.add_argument("--fit", choices=("fit", "fill"), default="fit",
                    help="fit: whole image inside the square (letterboxed) ; "
                         "fill: cover the square, centre-cropped "
                         "(default: fit)")
    ap.add_argument("--json", action="store_true",
                    help="machine-readable JSON report on stdout")
    return ap


def hex_color(text):
    text = text.strip().lstrip("#")
    if len(text) != 6:
        raise ValueError("couleur attendue : RRGGBB")
    return [int(text[i:i + 2], 16) for i in (0, 2, 4)]


def build_workflow(args, formats):
    """Options du CLI -> graphe (chaîne standard : charger, détourer,
    recadrer, enregistrer). Les nombres hors bornes sont ramenés dans les
    bornes des briques, comme le CLI l'a toujours toléré."""
    spec = default_registry().get
    if args.ai:
        matte = {"method": "ai", "model": args.ai, "gpu": bool(args.gpu)}
    elif args.bg:
        matte = spec("matte").clamp({
            "method": "simple", "color": "auto" if args.bg == "auto" else hex_color(args.bg),
            "tolerance": args.tol, "erode": args.erode,
            "feather": args.feather})
    else:
        matte = None
    if args.rect:
        crop = {"mode": "manual", "rect": parse_rect(args.rect)}
    elif args.crop == "auto":
        crop = spec("crop").clamp({"mode": "auto", "tolerance": args.trim_tol,
                                   "padding": args.pad})
    else:
        crop = {"mode": "none"}
    save = {"formats": [SAVE_FORMATS[f] for f in FORMATS if f in formats],
            "dir": args.out or "", "name": args.name or "{stem}",
            "size": args.base, "fit": args.fit}
    return icon_workflow(args.inputs, matte=matte, crop=crop, save=save)


def convert(args):
    """Traite toutes les entrées -> liste de résultats (un par image)."""
    def all_failed(message):
        return [{"input": p, "name": args.name or stem_name(p),
                 "status": "error", "written": [], "errors": [message],
                 "kept_zone": None}
                for p in args.inputs]

    fmts = {f.strip().lower() for f in args.formats.split(",")}
    unknown = fmts - set(FORMATS)
    if unknown:
        return all_failed(
            f"ValueError: formats inconnus : {', '.join(sorted(unknown))}")
    try:
        graph = Graph.parse(build_workflow(args, fmts))
    except GraphError as exc:
        return all_failed(f"{type(exc).__name__}: {exc}")

    def on_event(event):
        if event["event"] == "node_progress":
            print(event["text"], file=sys.stderr)

    results = []
    for item in Executor().run(graph, on_event=on_event)["items"]:
        # ordre historique du rapport : le PNG carré vient en dernier
        written = sorted(item["written"], key=lambda p: p.endswith("px.png"))
        res = {"input": item["path"], "name": args.name or item["name"],
               "status": "ok", "written": written, "errors": []}
        for notice in item["notices"]:
            if notice["code"] in ("ico_sizes_skipped", "icon_downscaled",
                                  "source_kept"):
                print(f"{item['path']} : {notice['message']}", file=sys.stderr)
        crop = item["nodes"].get("crop")
        if crop is not None:
            # zone conservée, en pixels de l'image d'origine ; None = entière
            whole = crop["zone"] is None or (not args.rect and crop["whole"])
            res["kept_zone"] = None if whole else crop["zone"]
        if item["status"] == "ok":
            res["final_square"] = args.base
        else:   # une image en échec n'arrête pas les autres
            res["status"] = "error"
            res["errors"] = [e["error"] for e in item["errors"]]
        results.append(res)
    return results


def main(argv=None):
    argv = sys.argv[1:] if argv is None else list(argv)
    utf8_output()
    if argv and argv[0] in ("nodes", "validate", "run", "preview", "presets"):
        from . import cli_graph

        return cli_graph.main(argv)
    args = build_parser().parse_args(argv)
    args.inputs = api.expand_paths(args.inputs)

    if args.name and len(args.inputs) > 1:
        print("--name only applies to a single input", file=sys.stderr)
        return 2
    try:
        if args.rect:
            parse_rect(args.rect)
        if args.bg and args.bg != "auto":
            hex_color(args.bg)
    except ValueError as exc:
        print(f"error: {exc}", file=sys.stderr)
        return 2

    if args.base > 1024:
        print("--base : une icône ne dépasse pas 1024 px, valeur ramenée à "
              "1024", file=sys.stderr)
        args.base = 1024
    with native_output_to_stderr() if args.ai else contextlib.nullcontext():
        results = convert(args)

    if args.json:
        ok = sum(1 for r in results if r["status"] == "ok")
        print(json.dumps({
            "ok_count": ok,
            "failed_count": len(results) - ok,
            "results": results,
        }, ensure_ascii=False, indent=2))
    else:
        for r in results:
            if r["status"] == "ok":
                print(f"✓ {r['input']}  →  {len(r['written'])} fichier(s)")
                for w in r["written"]:
                    print(f"    {w}")
                if r["errors"]:
                    print(f"    (avertissements : {'; '.join(r['errors'])})")
            else:
                print(f"✗ {r['input']}  →  {'; '.join(r['errors'])}")

    failed = sum(1 for r in results if r["status"] != "ok")
    return 1 if failed else 0


if __name__ == "__main__":
    sys.exit(main())
