"""Serveur JSON-lines sur stdio : expose le moteur Python (détourage, IA,
exports) à l'interface Rust.

Chaque requête est une ligne JSON sur stdin, chaque réponse une ligne JSON sur
stdout. Les images circulent en PNG encodés base64 (Python -> Rust uniquement :
Rust ne passe jamais que des chemins et des paramètres).

Opérations :
  open    {path}                       -> dims, couleur de fond, nom
  params  {mode, ...réglages}          -> result_png_b64 + zone (bbox)
  ai      {model}                      -> (thread) events de progression
  export  {dir, name, formats, ...}    -> fichiers écrits + trimmed_png_b64
  batch   {paths, params, dest, ...}   -> (thread) événements batch_item/batch_done

Opérations sur les workflows (graphes de briques, voir api.py) :
  nodes                                -> catalogue des briques
  validate {workflow, ...}             -> errors + warnings
  run      {workflow, ...}             -> (thread) événements puis run_done
  preview  {workflow, node, ...}       -> png_b64 d'une brique
  presets, preset, preset_save, preset_delete

Un champ « id » dans une requête est recopié dans sa réponse et, pour run et
preview, dans ses événements.
"""

import base64
import io
import json
import os
import sys
import threading

from PIL import Image

from . import api, matting
from .executor import Cancelled, Executor, NodeFailure, NodeResult
from .graph import Graph, GraphError, default_registry
from .processing import load_image, prepare_base, stem_name
from .workflows import icon_workflow

Image.MAX_IMAGE_PIXELS = None

# stdout partagé entre le thread principal (réponses) et les threads de fond
# (événements IA / batch) : sérialisation obligatoire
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


# formats du protocole -> formats de la brique Enregistrer (l'ICO de la
# fenêtre est écrit par Rust : il ne passe pas par la brique)
SAVE_FORMATS = {"icns": "icns", "png": "hicolor", "png_img": "png",
                "png_sq": "png_square"}


def _matte(p):
    """Réglages de détourage du protocole -> brique (ou None)."""
    mode = p.get("mode", "aucun")
    if mode == "uni":
        spec = default_registry().get("matte_color")
        return "matte_color", spec.clamp({
            "color": p["color"], "tolerance": p["tol"],
            "erode": p["erode"], "feather": p["feather"]})
    if mode == "ia":
        return "matte_ai", {"model": p.get("model") or "ben3",
                            "gpu": bool(p.get("gpu", False))}
    return None


def _crop(p):
    """Réglages de recadrage du protocole -> paramètres de la brique."""
    crop = p.get("crop") or {}
    if crop.get("mode") == "auto":
        return default_registry().get("crop").clamp({
            "mode": "auto", "tolerance": p.get("trim_tol", 0),
            "padding": p.get("pad", 0)})
    if crop.get("mode") == "manuel" and crop.get("rect"):
        return {"mode": "manual", "rect": crop["rect"]}
    return {"mode": "none"}


def _save(p, name="{stem}"):
    """Réglages d'export du protocole -> paramètres de la brique, ou None si
    aucun format n'est à écrire côté Python."""
    formats = [SAVE_FORMATS[f] for f in p.get("formats", [])
               if f in SAVE_FORMATS]
    if not formats:
        return None
    return {"formats": formats, "dir": p["dest"], "name": name,
            "size": int(p.get("base", 256)),
            "fit": "fill" if p.get("fit") == "remplir" else "fit"}


def _empty_crop(exc):
    """Échec dû à un rectangle vide ? (seule erreur de valeur que lève la
    brique Recadrer)"""
    return exc.node_id == "crop" and isinstance(exc.original, ValueError)


class ItemFailed(Exception):
    """Échec rapporté par l'exécuteur, déjà sous la forme « Type: message »."""


def _describe(exc):
    if isinstance(exc, (ItemFailed, NodeFailure)):
        return str(exc)     # déjà sous la forme « Type: message »
    return f"{type(exc).__name__}: {exc}"


class Engine:
    """État du moteur : image ouverte, cache des briques, file en cours."""

    def __init__(self):
        self.path = None
        self.original = None
        self.source_key = None
        self.executor = Executor()
        self.ai_thread = None
        self.ai_queue = []
        self._ai_lock = threading.Lock()
        self.batch_cancel = threading.Event()
        # workflows : cache à part, « open » ne le vide pas
        self.graph_executor = Executor()
        self.graph_cancel = threading.Event()
        self.graph_thread = None

    # ------------------------------------------------------------- pipeline

    def _opened(self):
        """L'image ouverte, imposée à la brique Charger : elle n'est pas
        relue sur le disque à chaque réglage."""
        return {"load": (repr(self.source_key),
                         NodeResult({"image": self.original}))}

    def _preview(self, p):
        """Image détourée et recadrée -> (image, zone), ou (None, None) si
        l'extraction IA n'a pas été lancée ou si le recadrage est vide."""
        graph = Graph.parse(icon_workflow([self.path], matte=_matte(p),
                                          crop=_crop(p)), for_run=False)
        try:
            result = self.executor.evaluate(
                graph, "crop", allow_slow=False, inject=self._opened())
        except NodeFailure as exc:
            if _empty_crop(exc):
                return None, None
            raise exc.original
        if result is None:
            return None, None
        return result.outputs["image"], result.info["zone"]

    # ------------------------------------------------------------- opérations

    def op_open(self, msg):
        path = msg["path"]
        img = load_image(path)
        self.path = path
        self.original = img
        self.source_key = (path, os.path.getmtime(path))
        self.executor.cache.clear()
        bg = matting.detect_bg_color(img) or (255, 255, 255)
        _send({"ok": True, "w": img.width, "h": img.height,
               "bg": list(bg), "name": stem_name(path)})

    def op_params(self, msg):
        if self.original is None:
            _send({"ok": False, "error": "aucune image ouverte"})
            return
        p = msg
        trimmed, zone = self._preview(p)
        if trimmed is None:
            _send({"ok": True, "zone": None, "result_png_b64": None})
            return
        result = prepare_base(trimmed, int(p.get("base", 256)), p.get("fit", "ajuster"))
        _send({"ok": True, "zone": zone, "result_png_b64": _png_b64(result)})

    def op_ai(self, msg):
        model = msg["model"]
        if self.original is None:
            _send({"ok": False, "error": "aucune image ouverte"})
            return

        gpu = bool(msg.get("gpu", False))

        def progress(text, phase="run"):
            self.ai_queue.append({"event": "ai_progress", "model": model,
                                  "text": text, "phase": phase})

        done_evt = threading.Event()

        graph = Graph.parse(icon_workflow(
            [self.path], matte=("matte_ai", {"model": model, "gpu": gpu})),
            for_run=False)
        opened = self._opened()     # image visée, même si on en ouvre une autre

        def on_event(event):
            if event["event"] == "node_progress":
                progress(event["text"], event["phase"])

        def worker():
            try:
                self.executor.evaluate(graph, "matte", inject=opened,
                                       on_event=on_event)
                self.ai_queue.append({"event": "ai_done", "model": model})
            except Exception as exc:
                cause = exc.original if isinstance(exc, NodeFailure) else exc
                self.ai_queue.append({"event": "ai_error", "model": model,
                                      "error": str(cause)})
            finally:
                done_evt.set()  # posé après le dernier append

        self.ai_thread = threading.Thread(target=worker, daemon=True)
        self.ai_thread.start()

        def drainer():
            # pousse les événements au fil de l'eau ; un dernier drain après
            # le set de done_evt garantit l'envoi du message final
            while not done_evt.is_set():
                with self._ai_lock:
                    events, self.ai_queue[:] = list(self.ai_queue), []
                for ev in events:
                    _send(ev)
                done_evt.wait(0.15)
            with self._ai_lock:
                events, self.ai_queue[:] = list(self.ai_queue), []
            for ev in events:
                _send(ev)

        threading.Thread(target=drainer, daemon=True).start()
        _send({"ok": True, "started": True})

    def op_export(self, msg):
        if self.original is None:
            _send({"ok": False, "error": "aucune image ouverte"})
            return
        p = msg
        trimmed, _ = self._preview(p)
        if trimmed is None:
            _send({"ok": False, "error": "recadrage vide"})
            return
        os.makedirs(p["dest"], exist_ok=True)
        written, messages = 0, []
        save = _save(p, p["name"])
        if save is not None:
            graph = Graph.parse(icon_workflow([self.path], matte=_matte(p),
                                              crop=_crop(p), save=save))
            item = self.executor.run(graph, inject=self._opened())["items"][0]
            if item["errors"]:
                raise ItemFailed(item["errors"][0]["error"])
            written = len(item["written"])
            messages = item["nodes"]["save"]["messages"]
        # l'ICO est écrit par Rust (DIB + masque AND) depuis l'image rognée ;
        # l'image rognée ne circule que si l'ICO est demandé
        out = {"ok": True, "written": written, "messages": messages}
        if "ico" in p.get("formats", []):
            out["trimmed_png_b64"] = _png_b64(trimmed)
        _send(out)

    def op_batch(self, msg):
        """Traite une file d'images avec les mêmes réglages.

        Chaque image utilise son propre nom (stem du fichier). Événements :
        batch_item {index, total, path, name, status, ...} et batch_done.
        L'ICO reste écrit par Rust : chaque batch_item « ok » porte
        trimmed_png_b64 quand « ico » est demandé."""
        paths = msg.get("paths", [])
        p = msg
        dest = p.get("dest", "")
        self.batch_cancel.clear()
        want_ico = "ico" in p.get("formats", [])
        total = len(paths)
        if not paths or not dest:
            _send({"ok": False, "error": "batch : paths ou dest manquants"})
            return

        def process(index, path, executor):
            """Un fichier -> champs propres à l'événement batch_item."""
            def on_event(event):
                if event["event"] == "node_progress":
                    _send({"event": "batch_ai_progress", "index": index,
                           "path": path, "text": event["text"],
                           "phase": event["phase"]})

            save = _save(p)
            graph = Graph.parse(icon_workflow([path], matte=_matte(p),
                                              crop=_crop(p), save=save),
                                for_run=False)
            try:
                trimmed = executor.evaluate(
                    graph, "crop", on_event=on_event).outputs["image"]
            except NodeFailure as exc:
                if _empty_crop(exc):
                    raise ValueError("recadrage vide") from exc
                raise exc.original
            os.makedirs(dest, exist_ok=True)
            out = {"written": 0, "messages": []}
            if save is not None:
                item = executor.run(graph)["items"][0]
                if item["errors"]:
                    raise ItemFailed(item["errors"][0]["error"])
                out = {"written": len(item["written"]),
                       "messages": item["nodes"]["save"]["messages"]}
            if want_ico:
                out["trimmed_png_b64"] = _png_b64(trimmed)
            return out

        def worker():
            ok = failed = 0
            for i, path in enumerate(paths):
                if self.batch_cancel.is_set():
                    break
                item = {"event": "batch_item", "index": i, "total": total,
                        "path": path, "name": stem_name(path)}
                try:
                    # un cache par fichier : la file n'évince pas l'aperçu
                    item.update(status="ok", **process(i, path, Executor()))
                    ok += 1
                except Exception as exc:
                    failed += 1
                    item.update(status="error", error=_describe(exc))
                _send(item)
            _send({"event": "batch_done", "ok": ok, "failed": failed,
                   "cancelled": self.batch_cancel.is_set()})

        threading.Thread(target=worker, daemon=True).start()
        _send({"ok": True, "started": True, "total": total})

    def op_cancel(self, msg):
        """Demande l'arrêt de la file (effectif entre deux images) et du
        workflow en cours (effectif entre deux briques)."""
        self.batch_cancel.set()
        self.graph_cancel.set()
        _send({"ok": True, "cancelled": True})

    def op_flush_ai(self, msg):
        """Événements IA accumulés (progression, fin, erreur)."""
        with self._ai_lock:
            events, self.ai_queue[:] = list(self.ai_queue), []
        for ev in events:
            ev["ok"] = True
            _send(ev)
        if not events:
            _send({"ok": True, "events": 0})

    # ------------------------------------------------------------- workflows

    @staticmethod
    def _workflow(msg):
        return api.resolve(msg.get("workflow"), msg.get("files"),
                           msg.get("source"), msg.get("set"),
                           msg.get("output_dir"))

    def _in_background(self, work):
        """Lance `work` dans un thread, un seul à la fois."""
        if self.graph_thread is not None and self.graph_thread.is_alive():
            raise ValueError("un workflow est déjà en cours (« cancel » pour "
                             "l'arrêter)")
        self.graph_cancel = cancel = threading.Event()
        request_id = getattr(_REQUEST, "id", None)
        started = threading.Event()

        def target():
            _REQUEST.id = request_id
            started.wait()      # la réponse « started » part en premier
            work(cancel)

        self.graph_thread = threading.Thread(target=target, daemon=True)
        self.graph_thread.start()
        try:
            _send({"ok": True, "started": True})
        finally:
            started.set()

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

        def work(cancel):
            try:
                result = api.run(doc, self.graph_executor, on_event=_send,
                                 cancel=cancel)
            except Exception as exc:
                result = api.failure(exc)
            _send({"event": "run_done", "report": result})

        self._in_background(work)

    def op_preview(self, msg):
        doc = self._workflow(msg)
        node, allow_slow = msg.get("node"), bool(msg.get("allow_slow", False))

        def compute(cancel=None):
            img, meta = api.preview(
                doc, node, self.graph_executor, allow_slow,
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

    def op_presets(self, msg):
        _send(api.presets())

    def op_preset(self, msg):
        _send(api.preset(msg.get("name")))

    def op_preset_save(self, msg):
        _send(api.preset_save(msg.get("name"),
                              api.load_workflow(msg.get("workflow")),
                              msg.get("description"),
                              bool(msg.get("overwrite", False))))

    def op_preset_delete(self, msg):
        _send(api.preset_delete(msg.get("name")))

    def op_ping(self, msg):
        _send({"ok": True, "pong": True})


OPS = ("open", "params", "ai", "export", "batch", "flush_ai", "cancel", "ping",
       "nodes", "validate", "run", "preview", "presets", "preset",
       "preset_save", "preset_delete")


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
        except Exception as exc:
            _send({"ok": False, "error": _describe(exc)})


if __name__ == "__main__":
    main()
