"""Commandes de workflow du CLI : nodes, validate, run, preview, presets.

WORKFLOW désigne un preset (par son nom), un fichier .json, ou « - » pour
lire le graphe sur l'entrée standard.

Codes de retour : 0 = tout ok, 1 = au moins une image en échec, 2 = graphe
refusé ou arguments incorrects.
"""

import argparse
import json
import sys

from . import api
from .cli import native_output_to_stderr
from .executor import NodeFailure

WORKFLOW_HELP = "preset name, .json file, or - to read the graph on stdin"


def _setting(text):
    """« brique.parametre=valeur » ; la valeur est lue comme du JSON, sinon
    comme du texte."""
    key, eq, raw = text.partition("=")
    if not eq:
        raise argparse.ArgumentTypeError("expected NODE.PARAM=VALUE")
    try:
        return key.strip(), json.loads(raw)
    except ValueError:
        return key.strip(), raw


def build_parser():
    ap = argparse.ArgumentParser(prog="python -m pov_nodes.cli")
    sub = ap.add_subparsers(dest="command", required=True)

    def command(name, help_, func, workflow=False):
        p = sub.add_parser(name, help=help_, description=help_)
        p.set_defaults(func=func)
        p.add_argument("--json", action="store_true",
                       help="machine-readable JSON on stdout")
        if workflow:
            p.add_argument("workflow", metavar="WORKFLOW", help=WORKFLOW_HELP)
            p.add_argument("files", nargs="*", metavar="FILE",
                           help="input image(s), placed in the load node "
                                "(wildcards accepted)")
            p.add_argument("--source", metavar="NODE",
                           help="which load node gets the files, when the "
                                "graph has several")
            p.add_argument("--set", dest="settings", type=_setting,
                           action="append", default=[],
                           metavar="NODE.PARAM=VALUE",
                           help="override a param, e.g. crop.padding=8 "
                                "(repeatable; VALUE is JSON or plain text)")
        return p

    command("nodes", "list the available nodes and their params", cmd_nodes)
    command("validate", "check a workflow without running it", cmd_validate,
            workflow=True)
    p = command("run", "run a workflow and write its files", cmd_run,
                workflow=True)
    p.add_argument("-o", "--out", metavar="DIR",
                   help="output directory of every save node")
    p = command("preview", "write the image produced by one node to a PNG, "
                           "without running the save nodes", cmd_preview,
                workflow=True)
    p.add_argument("--node", help="node to look at (default: the one feeding "
                                  "the first save node)")
    p.add_argument("-o", "--out", metavar="PNG", required=True,
                   help="PNG file to write")
    p.add_argument("--max-side", type=int, metavar="N",
                   help="shrink the preview to N px (default: full size)")
    p.add_argument("--background", choices=("transparent", "checker"),
                   default="transparent",
                   help="checker makes the transparency visible")

    p = sub.add_parser("presets", help="list, show, save or delete presets",
                       description="Saved workflows, without their input "
                                   "files. Without action: list them.")
    p.add_argument("--json", action="store_true",
                   help="machine-readable JSON on stdout")
    p.set_defaults(func=cmd_presets)
    acts = p.add_subparsers(dest="action")
    a = acts.add_parser("show", help="print the workflow of a preset")
    a.add_argument("name")
    a = acts.add_parser("save", help="save a workflow as a preset")
    a.add_argument("name")
    a.add_argument("workflow", metavar="WORKFLOW", help=WORKFLOW_HELP)
    a.add_argument("--description")
    a.add_argument("--icon", help="picture shown in the app (names: "
                                  "icon_names of `presets --json`)")
    a.add_argument("--overwrite", action="store_true",
                   help="replace an existing user preset")
    a = acts.add_parser("delete", help="delete a user preset")
    a.add_argument("name")
    return ap


def _workflow(ref):
    if ref != "-":
        return ref
    try:
        sys.stdin.reconfigure(encoding="utf-8-sig")
    except AttributeError:
        pass
    try:
        return json.loads(sys.stdin.read())
    except ValueError as exc:
        raise ValueError(f"JSON invalide sur l'entrée standard : {exc}") from exc


def _resolve(args, output_dir=None):
    return api.resolve(_workflow(args.workflow), args.files, args.source,
                       dict(args.settings), output_dir)


def _print_json(obj):
    print(json.dumps(obj, ensure_ascii=False, indent=2))


def _print_issues(report):
    for level, mark in (("errors", "✗"), ("warnings", "!")):
        for i in report.get(level, ()):
            where = f"{i['node']} : " if i.get("node") else ""
            print(f"{mark} {where}{i['message']}  [{i['code']}]")


def _progress(event):
    if event["event"] == "node_progress":
        print(f"{event['node']} : {event['text']}", file=sys.stderr)


def cmd_nodes(args):
    out = api.nodes()
    if args.json:
        _print_json(out)
        return 0
    for n in out["nodes"]:
        print(f"{n['type']}  —  {n['help']}")
        for p in n["params"]:
            extra = "|".join(map(str, p.get("choices", ()))) or p["kind"]
            print(f"    {p['name']} ({extra}) = "
                  f"{json.dumps(p['default'], ensure_ascii=False)}")
    return 0


def cmd_validate(args):
    report = api.check(_resolve(args))
    if args.json:
        _print_json(report)
    else:
        _print_issues(report)
        print("✓ graphe valide" if report["ok"] else "✗ graphe refusé")
    return 0 if report["ok"] else 2


def cmd_run(args):
    doc = _resolve(args, args.out)
    with native_output_to_stderr():
        report = api.run(doc, on_event=_progress)
    if args.json:
        _print_json(report)
    else:
        _print_issues(report)
        for item in report["items"]:
            mark = "✓" if item["status"] == "ok" else "✗"
            print(f"{mark} {item['path']}  →  {len(item['written'])} fichier(s)")
            for path in item["written"]:
                print(f"    {path}")
            for e in item["errors"]:
                print(f"    {e['node']} : {e['error']}")
    if report.get("invalid"):
        return 2
    return 0 if report["ok"] else 1


def cmd_preview(args):
    doc = _resolve(args)
    try:
        with native_output_to_stderr():
            img, meta = api.preview(doc, args.node, on_event=_progress)
    except NodeFailure as exc:
        out = {"ok": False, "node": exc.node_id, "error": str(exc)}
        if args.json:
            _print_json(out)
        else:
            print(f"✗ {exc.node_id} : {exc}", file=sys.stderr)
        return 1
    api.render(img, args.max_side, args.background).save(args.out, format="PNG")
    if args.json:
        _print_json(dict(meta, ok=True, preview=args.out))
    else:
        w, h = meta["size"]
        print(f"✓ {meta['node']} ({w}×{h})  →  {args.out}")
    return 0


def cmd_presets(args):
    if args.action == "show":
        # toujours du JSON : la sortie est un fichier de workflow valable
        _print_json(api.preset(args.name)["workflow"])
        return 0
    if args.action == "save":
        out = api.preset_save(args.name, api.load_workflow(
            _workflow(args.workflow)), args.description, args.overwrite,
            args.icon)
        text = f"✓ {out['name']}  →  {out['path']}"
    elif args.action == "delete":
        out = api.preset_delete(args.name)
        text = f"✓ supprimé : {args.name}"
    else:
        out = api.presets()
        text = "\n".join(
            f"{p['name']}{'' if p['builtin'] else ' (utilisateur)'}  —  "
            f"{p['description']}" for p in out["presets"])
    if args.json:
        _print_json(out)
    else:
        print(text)
    return 0


def main(argv):
    parser = build_parser()
    args, extra = parser.parse_known_args(argv)
    if extra:
        # argparse n'accepte pas des fichiers placés après une option
        # (« run icon -o out x.png ») : on les rattache nous-mêmes
        if not hasattr(args, "files") or any(e.startswith("-") for e in extra):
            parser.error("unrecognized arguments: " + " ".join(extra))
        args.files += extra
    try:
        return args.func(args)
    except (ValueError, OSError) as exc:
        if args.json:
            _print_json(api.failure(exc))
        else:
            print(f"error: {exc}", file=sys.stderr)
        return 2
