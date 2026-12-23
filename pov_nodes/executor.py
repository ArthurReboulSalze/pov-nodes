"""Exécution d'un graphe : calcul à la demande, cache par brique, événements.

Deux usages :

- `Executor.evaluate(graph, brique)` : sortie d'une brique (aperçu). Seul
  l'amont nécessaire est calculé, et ce qui l'a déjà été sort du cache —
  changer un réglage en bout de chaîne ne relance pas le détourage IA.
- `Executor.run(graph)` : exécution complète. Chaque fichier d'une brique
  Charger traverse le graphe jusqu'aux briques Enregistrer ; un fichier en
  échec n'arrête pas les autres.
"""

import hashlib
import json
import os
import threading
import time
from collections import OrderedDict

from .processing import stem_name


class Cancelled(Exception):
    """Arrêt demandé pendant l'exécution."""


class NodeFailure(Exception):
    """Échec d'une brique. `original` est l'exception d'origine ; le texte
    garde la forme « Type: message » des rapports existants."""

    def __init__(self, node_id, original):
        self.node_id = node_id
        self.original = original
        super().__init__(f"{type(original).__name__}: {original}")


class NodeResult:
    """Résultat d'une brique : sorties, informations (zone conservée,
    dimensions…) et remarques émises pendant le calcul."""

    __slots__ = ("outputs", "info", "notices")

    def __init__(self, outputs, info=None, notices=None):
        self.outputs = outputs
        self.info = info or {}
        self.notices = notices or []


def _weight(result):
    """Poids mémoire approximatif d'un résultat (images décompressées)."""
    total = 0
    for value in result.outputs.values():
        size = getattr(value, "size", None)
        bands = getattr(value, "getbands", None)
        if size and bands:
            total += size[0] * size[1] * len(bands())
    return total


class Cache:
    """Cache des résultats, borné en mémoire. Les résultats rapides sont
    évincés avant les résultats longs (IA), qui coûtent cher à refaire."""

    def __init__(self, max_bytes=1 << 30):
        self.max_bytes = max_bytes
        self._items = OrderedDict()     # clé -> (résultat, poids, long ?)
        self._lock = threading.RLock()

    def get(self, key):
        with self._lock:
            item = self._items.get(key)
            if item is None:
                return None
            self._items.move_to_end(key)
            return item[0]

    def put(self, key, result, slow=False):
        with self._lock:
            self._items[key] = (result, _weight(result), slow)
            self._items.move_to_end(key)
            self._evict(keep=key)

    def _evict(self, keep):
        total = sum(w for _, w, _ in self._items.values())
        for want_slow in (False, True):
            for key in list(self._items):
                if total <= self.max_bytes:
                    return
                _, weight, slow = self._items[key]
                if key != keep and slow == want_slow:
                    del self._items[key]
                    total -= weight

    def discard(self, keys):
        with self._lock:
            for key in keys:
                self._items.pop(key, None)

    def clear(self):
        with self._lock:
            self._items.clear()

    def __contains__(self, key):
        with self._lock:
            return key in self._items

    def __len__(self):
        with self._lock:
            return len(self._items)


class NodeContext:
    """Ce qu'une brique reçoit en plus de ses entrées et paramètres."""

    def __init__(self, node, item, run):
        self.node_id = node.id
        self.item = item            # {"path", "stem", "dir"} du fichier source
        self.info = {}
        self.notices = []
        self._run = run

    def progress(self, text, phase="run"):
        """Étape d'un calcul long (phase « download » ou « run »)."""
        self._run.emit({"event": "node_progress", "node": self.node_id,
                        "text": text, "phase": phase})

    def notice(self, code, message):
        """Remarque sans gravité, remontée dans le rapport."""
        self.notices.append({"code": code, "node": self.node_id,
                             "message": message})

    def wrote(self, path):
        """Déclare un fichier écrit (tout de suite : la liste survit à un
        échec survenant plus loin dans la même brique)."""
        self._run.written.append(path)

    def cancelled(self):
        return self._run.cancelled()


def _item(path):
    return {"path": path, "stem": stem_name(path),
            "dir": os.path.dirname(path) or "."}


class _Run:
    """État d'un passage dans le graphe pour un fichier source donné."""

    def __init__(self, executor, graph, binding, on_event=None, cancel=None,
                 allow_slow=True, index=None):
        self.ex = executor
        self.graph = graph
        self.binding = binding          # brique source -> fichier
        self.on_event = on_event
        self.cancel = cancel
        self.allow_slow = allow_slow
        self.index = index
        self.written = []
        self.seen = {}                  # brique -> NodeResult (ce passage)
        self.added = set()              # clés mises en cache par ce passage
        self._keys = {}

    def emit(self, event):
        if self.on_event is not None:
            if self.index is not None:
                event.setdefault("index", self.index)
            self.on_event(event)

    def cancelled(self):
        return self.cancel is not None and self.cancel.is_set()

    def params(self, node):
        if "source" in node.spec.tags:
            paths = node.params.get("paths") or []
            path = self.binding.get(node.id) or (paths[0] if paths else None)
            if path is None:
                raise NodeFailure(node.id, ValueError("aucun fichier à charger"))
            return dict(node.params, paths=[path])
        return node.params

    def item_of(self, node):
        for root in self.graph.roots_of(node.id):
            path = self.params(self.graph.nodes[root])["paths"][0]
            return _item(path)
        return None

    def key(self, nid):
        if nid in self._keys:
            return self._keys[nid]
        node = self.graph.nodes[nid]
        spec = node.spec
        params = self.params(node)
        # un réglage sans effet (celui d'un autre mode) ne relance rien
        relevant = {p.name: params[p.name] for p in spec.params
                    if p.affects_output and p.applies(params)}
        token = spec.cache_token(params) if spec.cache_token else None
        parts = [spec.type,
                 json.dumps(relevant, sort_keys=True, ensure_ascii=False),
                 repr(token)]
        for port in sorted(node.inputs):
            src, src_port = node.inputs[port]
            parts.append(f"{port}={self.key(src)}.{src_port}")
        key = hashlib.sha1("|".join(parts).encode("utf-8")).hexdigest()
        self._keys[nid] = key
        return key

    def inputs(self, node):
        """Entrées d'une brique, ou None si l'amont n'est pas disponible
        (brique longue pas encore calculée, en mode aperçu)."""
        for port in node.spec.inputs:
            if port not in node.inputs:
                raise NodeFailure(node.id, ValueError(
                    f"entrée « {port} » non reliée"))
        values = {}
        for port, (src, src_port) in node.inputs.items():
            result = self.result(src)
            if result is None:
                return None
            values[port] = result.outputs[src_port]
        return values

    def result(self, nid):
        """Résultat d'une brique (cache, sinon calcul), ou None."""
        node = self.graph.nodes[nid]
        key = self.key(nid)
        hit = self.ex.cache.get(key)
        if hit is not None:
            self.seen[nid] = hit
            self.emit({"event": "node_done", "node": nid, "cached": True,
                       "ms": 0})
            return hit
        values = self.inputs(node)
        if values is None or (not self.allow_slow
                              and node.spec.is_slow(node.params)):
            return None
        return self.compute(node, values, key)

    def compute(self, node, values, key=None):
        if self.cancelled():
            raise Cancelled()
        ctx = NodeContext(node, self.item_of(node), self)
        self.emit({"event": "node_start", "node": node.id, "type": node.type})
        started = time.perf_counter()
        try:
            outputs = node.spec.run(ctx, values, self.params(node))
        except (Cancelled, NodeFailure):
            raise
        except Exception as exc:
            self.emit({"event": "node_error", "node": node.id,
                       "error": f"{type(exc).__name__}: {exc}"})
            raise NodeFailure(node.id, exc) from exc
        result = NodeResult(outputs or {}, ctx.info, ctx.notices)
        if key is not None and not node.spec.side_effect:
            self.ex.cache.put(key, result, slow=node.spec.is_slow(node.params))
            self.added.add(key)
        self.seen[node.id] = result
        self.emit({"event": "node_done", "node": node.id, "cached": False,
                   "ms": round((time.perf_counter() - started) * 1000)})
        return result

    def execute(self, node):
        """Exécute une brique d'écriture (jamais mise en cache)."""
        values = self.inputs(node)
        if values is None:
            raise NodeFailure(node.id, ValueError(
                "amont indisponible (calcul long non lancé)"))
        return self.compute(node, values)


class Executor:
    """Calcule les briques d'un graphe en réutilisant son cache."""

    def __init__(self, cache=None):
        self.cache = cache if cache is not None else Cache()

    def _binding(self, graph, node_id, item):
        if item is None:
            return {}
        return {root: item for root in graph.roots_of(node_id)}

    def evaluate(self, graph, node_id, *, item=None, allow_slow=True,
                 on_event=None, cancel=None):
        """Résultat (`NodeResult`) d'une brique, pour un aperçu.

        item       : fichier source à utiliser (défaut : le premier)
        allow_slow : False = ne lance aucun calcul long ; rend None si une
                     brique longue en amont n'est pas déjà en cache

        Lève NodeFailure si une brique échoue, Cancelled sur arrêt."""
        if graph.nodes[node_id].spec.side_effect:
            raise ValueError("une brique d'écriture n'a pas d'aperçu : "
                             "utiliser run()")
        run = _Run(self, graph, self._binding(graph, node_id, item),
                   on_event, cancel, allow_slow)
        return run.result(node_id)

    def preview(self, graph, node_id, *, item=None, allow_slow=True,
                on_event=None, cancel=None):
        """Comme `evaluate`, mais accepte aussi une brique d'écriture qui
        sait montrer ce qu'elle écrirait (rien n'est écrit)."""
        node = graph.nodes[node_id]
        if not node.spec.outputs and node.spec.preview is None:
            raise ValueError(f"« {node_id} » n'a pas d'image à montrer")
        if not node.spec.side_effect:
            return self.evaluate(graph, node_id, item=item,
                                 allow_slow=allow_slow, on_event=on_event,
                                 cancel=cancel)
        run = _Run(self, graph, self._binding(graph, node_id, item),
                   on_event, cancel, allow_slow)
        values = run.inputs(node)
        if values is None:
            return None
        ctx = NodeContext(node, run.item_of(node), run)
        try:
            outputs = node.spec.preview(ctx, values, run.params(node))
        except Exception as exc:
            raise NodeFailure(node.id, exc) from exc
        return NodeResult(outputs, ctx.info, ctx.notices)

    def run(self, graph, *, on_event=None, cancel=None, keep=()):
        """Exécution complète -> rapport.

        keep : fichiers dont les résultats restent en cache, ceux que
        montrent les aperçus (l'extraction IA faite ici n'est alors pas à
        refaire pour les afficher).

        {"ok", "cancelled", "ok_count", "failed_count",
         "items": [{"index", "source", "path", "name", "status",
                    "written", "errors": [{"node", "error"}], "notices",
                    "nodes": {brique: infos}}]}

        status : « ok », « error » ou « cancelled ». on_event reçoit les
        événements item_start, node_start, node_progress, node_done,
        node_error, item_done."""
        sinks = graph.sinks()
        plan = []
        for source in graph.sources():
            targets = [s for s in sinks if source.id in graph.roots_of(s.id)]
            if targets:
                plan += [(source.id, path, targets)
                         for path in source.params.get("paths") or []]
        items, cancelled = [], False
        for index, (source_id, path, targets) in enumerate(plan):
            if cancel is not None and cancel.is_set():
                cancelled = True
                break
            item = self._run_item(graph, source_id, path, targets, index,
                                  len(plan), on_event, cancel, keep=path in keep)
            items.append(item)
            if item["status"] == "cancelled":
                cancelled = True
                break
        ok = sum(1 for i in items if i["status"] == "ok")
        failed = sum(1 for i in items if i["status"] == "error")
        return {"ok": not failed and not cancelled, "cancelled": cancelled,
                "ok_count": ok, "failed_count": failed, "items": items}

    def _run_item(self, graph, source_id, path, targets, index, total,
                  on_event, cancel, keep=False):
        run = _Run(self, graph, {source_id: path}, on_event, cancel,
                   True, index)
        run.emit({"event": "item_start", "total": total, "path": path,
                  "source": source_id})
        status, errors = "ok", []
        for sink in targets:
            try:
                run.execute(sink)
            except Cancelled:
                status = "cancelled"
                break
            except NodeFailure as exc:
                status = "error"
                errors.append({"node": exc.node_id, "error": str(exc)})
        item = {"index": index, "source": source_id, "path": path,
                "name": stem_name(path), "status": status,
                "written": run.written, "errors": errors,
                "notices": [n for r in run.seen.values() for n in r.notices],
                "nodes": {nid: r.info for nid, r in run.seen.items()}}
        # ce que ce fichier a ajouté ne resservira pas ; le reste du cache
        # (aperçu, extraction IA d'un autre thread) n'est pas touché
        if not keep:
            self.cache.discard(run.added)
        run.emit({"event": "item_done", "total": total, "path": path,
                  "status": status, "written": list(run.written),
                  "errors": errors})
        return item
