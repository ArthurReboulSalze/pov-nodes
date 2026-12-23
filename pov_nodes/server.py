"""Serveur JSON-lines sur stdio : le moteur des workflows, pour la fenêtre et
les agents.

Chaque requête est une ligne JSON sur stdin, chaque réponse une ligne JSON sur
stdout. Les images d'aperçu circulent en PNG encodés base64, toujours du
moteur vers l'extérieur : une requête ne porte que des chemins et des
réglages.

Opérations (voir api.py) :
  nodes                                -> catalogue des briques
  validate {workflow, ...}             -> errors + warnings
  run      {workflow, ...}             -> (thread) événements puis run_done
  preview  {workflow, node, ...}       -> png_b64 d'une brique
  cancel                               -> arrête le workflow en cours
  upgrade  {workflow}                  -> le document au format courant
  icons                                -> pictogrammes (briques, presets)
  presets, preset, preset_save, preset_delete, ping

Un champ « id » dans une requête est recopié dans sa réponse et, pour run et
preview, dans ses événements.
"""

import base64
import io
import json
import sys
import threading

from PIL import Image

from . import api, matting
from .executor import Cancelled, Executor, NodeFailure
from .graph import GraphError

Image.MAX_IMAGE_PIXELS = None

# stdout partagé entre le thread principal (réponses) et les threads de fond
# (événements d'un workflow) : sérialisation obligatoire
_SEND_LOCK = threading.Lock()

# « id » de la requête traitée par le thread courant (absent = rien à recopier)
_REQUEST = threading.local()


def _send(obj):
    request_id = getattr(_REQUEST, "id", None)
    if request_id is not None:
        obj = dict(obj, id=request_id)
    with _SEND_LOCK:
        sys.stdout.write(json.dumps(obj, ensure_ascii=False) + "\n")
        sys.stdout.flush()


def _png_b64(img):
    buf = io.BytesIO()
    img.save(buf, format="PNG")
    return base64.b64encode(buf.getvalue()).decode("ascii")


def _describe(exc):
    if isinstance(exc, NodeFailure):
        return str(exc)     # déjà sous la forme « Type: message »
    return f"{type(exc).__name__}: {exc}"


class Engine:
    """État du moteur : cache des briques et workflow en cours."""

    def __init__(self):
        self.executor = Executor()
        self.cancel = threading.Event()
        self.thread = None

    @staticmethod
    def _workflow(msg):
        return api.resolve(msg.get("workflow"), msg.get("files"),
                           msg.get("source"), msg.get("set"),
                           msg.get("output_dir"))

    def _in_background(self, work):
        """Lance `work` dans un thread, un seul à la fois."""
        if self.thread is not None and self.thread.is_alive():
            raise ValueError("un workflow est déjà en cours (« cancel » pour "
                             "l'arrêter)")
        self.cancel = cancel = threading.Event()
        request_id = getattr(_REQUEST, "id", None)
        started = threading.Event()

        def target():
            _REQUEST.id = request_id
            started.wait()      # la réponse « started » part en premier
            work(cancel)

        self.thread = threading.Thread(target=target, daemon=True)
        self.thread.start()
        try:
            _send({"ok": True, "started": True})
        finally:
            started.set()

    def op_cancel(self, msg):
        """Demande l'arrêt du workflow en cours (effectif entre deux
        briques)."""
        self.cancel.set()
        _send({"ok": True, "cancelled": True})

    def op_nodes(self, msg):
        _send(api.nodes())

    def op_validate(self, msg):
        report = api.check(self._workflow(msg))
        # « ok » dit que la requête a été traitée, « valid » que le graphe
        # peut être exécuté
        _send({"ok": True, "valid": report["ok"], "errors": report["errors"],
               "warnings": report["warnings"]})

    def op_run(self, msg):
        doc = self._workflow(msg)
        report = api.check(doc)
        if not report["ok"]:
            _send({"ok": False, "error": "graphe refusé",
                   "errors": report["errors"], "warnings": report["warnings"]})
            return

        keep = msg.get("keep")
        if keep is not None and not (isinstance(keep, list) and all(
                isinstance(p, str) for p in keep)):
            raise ValueError("keep : liste de chemins attendue")

        def work(cancel):
            try:
                result = api.run(doc, self.executor, on_event=_send,
                                 cancel=cancel, keep=keep)
            except Exception as exc:
                result = api.failure(exc)
            _send({"event": "run_done", "report": result})

        self._in_background(work)

    def op_preview(self, msg):
        doc = self._workflow(msg)
        node, allow_slow = msg.get("node"), bool(msg.get("allow_slow", False))

        def compute(cancel=None):
            img, meta = api.preview(
                doc, node, self.executor, allow_slow,
                on_event=_send if allow_slow else None, cancel=cancel)
            png = None if img is None else _png_b64(api.render(
                img, msg.get("max_side"),
                msg.get("background", "transparent")))
            return dict(meta, png_b64=png)

        if not allow_slow:      # rapide : réponse directe
            _send(dict(compute(), ok=True))
            return

        def work(cancel):
            try:
                _send(dict(compute(cancel), event="preview_done"))
            except Cancelled:
                _send({"event": "preview_error", "cancelled": True,
                       "error": "arrêté"})
            except Exception as exc:
                _send({"event": "preview_error", "cancelled": False,
                       "node": getattr(exc, "node_id", None),
                       "error": _describe(exc)})

        self._in_background(work)

    def op_upgrade(self, msg):
        _send({"ok": True, "workflow": api.load_workflow(msg.get("workflow"))})

    def op_icons(self, msg):
        _send(api.icons())

    def op_presets(self, msg):
        _send(api.presets())

    def op_preset(self, msg):
        _send(api.preset(msg.get("name")))

    def op_preset_save(self, msg):
        _send(api.preset_save(msg.get("name"),
                              api.load_workflow(msg.get("workflow")),
                              msg.get("description"),
                              bool(msg.get("overwrite", False)),
                              msg.get("icon")))

    def op_preset_delete(self, msg):
        _send(api.preset_delete(msg.get("name")))

    def op_ping(self, msg):
        _send({"ok": True, "pong": True})


OPS = ("ping", "cancel", "nodes", "validate", "run", "preview", "upgrade",
       "icons", "presets", "preset", "preset_save", "preset_delete")


def main():
    matting.shield_stdout()
    # L'encodage par défaut d'un tuyau Windows est le cp1252 local : le côté
    # Rust lit de l'UTF-8, tout caractère accentué casserait donc le canal.
    try:
        sys.stdout.reconfigure(encoding="utf-8")
        sys.stdin.reconfigure(encoding="utf-8")
    except Exception:
        pass
    engine = Engine()
    for line in sys.stdin:
        line = line.strip()
        if not line:
            continue
        _REQUEST.id = None
        try:
            msg = json.loads(line)
            op = msg.get("op")
            _REQUEST.id = msg.get("id")
            if op in OPS:
                getattr(engine, f"op_{op}")(msg)
            else:
                _send({"ok": False, "error": f"opération inconnue : {op!r}"})
        except GraphError as exc:
            _send(api.failure(exc))
        except NodeFailure as exc:
            _send({"ok": False, "error": _describe(exc), "node": exc.node_id})
        except Exception as exc:
            _send({"ok": False, "error": _describe(exc)})


if __name__ == "__main__":
    main()
