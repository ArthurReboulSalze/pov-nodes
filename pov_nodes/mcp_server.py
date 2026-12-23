"""Serveur MCP (Model Context Protocol) : Pov'Nodes comme outils d'un agent.

    python -m pov_nodes.mcp_server

Transport stdio : un message JSON-RPC 2.0 par ligne. Le serveur parle les
deux générations du protocole :

- récente (2026-07-28) : pas de poignée de main, chaque requête porte sa
  version dans `_meta`, `server/discover` décrit le serveur ;
- antérieures (2024-11-05 à 2025-11-25) : `initialize` d'abord.

Écrit sans SDK pour ne pas ajouter de dépendance à l'application : seuls les
outils (`tools/*`) sont exposés, le reste du protocole est facultatif.
"""

import base64
import io
import json
import os
import sys
import threading

from . import __version__, api, matting
from .executor import Cancelled, Executor, NodeFailure

SERVER_INFO = {"name": "pov-nodes", "title": "Pov'Nodes", "version": __version__}
MODERN = ("2026-07-28",)
LEGACY = ("2025-11-25", "2025-06-18", "2025-03-26", "2024-11-05")
_META = "io.modelcontextprotocol/"

PARSE_ERROR, INVALID_REQUEST = -32700, -32600
METHOD_NOT_FOUND, INVALID_PARAMS, INTERNAL = -32601, -32602, -32603
UNSUPPORTED_VERSION = -32022

INSTRUCTIONS = """\
Pov'Nodes turns images into icons (Windows .ico, macOS .icns, Linux hicolor, \
PNG), with background removal, cropping and resizing. Everything runs locally.

A workflow is a small graph of nodes: load -> matte (cut out) -> \
crop -> save_icon (icons) or save (PNG / JPEG / WebP image), with optional \
resize and branches. Pass it as an object, a \
preset name, or a path to a .json file. Typical use:
1. list_presets, or list_nodes to build your own graph;
2. preview_workflow and look at the image (a save node shows what it would \
write);
3. adjust with "set" (e.g. {"crop.padding": 8}) and preview again;
4. run_workflow to write the files.
Use absolute file paths. AI steps (matte or resize with method "ai") can take from seconds to \
minutes, and downloads the model weights on first use; its result is cached, \
so later previews and the run do not recompute it."""


# ---------------------------------------------------------------- outils

_WORKFLOW = {
    "workflow": {
        "type": ["object", "string"],
        "description": "Graph object {\"version\": 1, \"nodes\": {id: "
                       "{\"type\", \"params\", \"in\"}}}, or a preset name, or "
                       "an absolute path to a .json workflow file."},
    "files": {
        "type": "array", "items": {"type": "string"},
        "description": "Absolute path(s) of the input image(s), placed in the "
                       "load node. Wildcards accepted."},
    "source": {
        "type": "string",
        "description": "Id of the load node that gets the files, when the "
                       "graph has several."},
    "set": {
        "type": "object",
        "description": "Param overrides, e.g. {\"crop.padding\": 8, "
                       "\"matte.model\": \"u2net\"}."},
}


def _tool(name, title, description, properties=None, required=(), **hints):
    return {"name": name, "title": title, "description": description,
            "inputSchema": {"type": "object", "properties": properties or {},
                            "required": list(required),
                            "additionalProperties": False},
            "annotations": dict({"openWorldHint": False}, **hints)}


_NAME = {"type": "string", "description": "Preset name."}

TOOLS = (
    _tool("list_nodes", "List nodes",
          "List the nodes a workflow can use, with their params, types, "
          "bounds and defaults.", readOnlyHint=True),
    _tool("list_presets", "List presets",
          "List the ready-made workflows (built-in and user presets).",
          readOnlyHint=True),
    _tool("get_preset", "Get a preset",
          "Return the graph of a preset, e.g. to use it as a starting point.",
          {"name": _NAME}, ["name"], readOnlyHint=True),
    _tool("validate_workflow", "Validate a workflow",
          "Check a workflow without running it. Errors block a run, warnings "
          "point at questionable combinations.",
          _WORKFLOW, ["workflow"], readOnlyHint=True),
    _tool("preview_workflow", "Preview a node",
          "Compute one node and return its image, without writing any file. "
          "Use it to check a cut-out or a crop before running the workflow. "
          "With several files, the first one is used.",
          dict(_WORKFLOW, node={
              "type": "string",
              "description": "Id of the node to look at (default: the one "
                             "feeding the first save node)."},
              max_side={
                  "type": "integer", "minimum": 16, "maximum": 2048,
                  "default": api.PREVIEW_MAX_SIDE,
                  "description": "Longest side of the returned image, in px."},
              background={
                  "type": "string", "enum": ["checker", "transparent"],
                  "default": "checker",
                  "description": "checker draws transparent areas as a grey "
                                 "and white checkerboard."}),
          ["workflow"], readOnlyHint=True),
    _tool("run_workflow", "Run a workflow",
          "Run a workflow on every input file and write the results. Existing "
          "files with the same name are overwritten. Returns the written "
          "paths, and the errors per file.",
          dict(_WORKFLOW, output_dir={
              "type": "string",
              "description": "Absolute output folder for every save node "
                             "(default: next to each source file)."}),
          ["workflow"], readOnlyHint=False, destructiveHint=True,
          idempotentHint=True),
    _tool("save_preset", "Save a preset",
          "Save a workflow as a user preset. Input files are not stored.",
          {"name": _NAME, "workflow": _WORKFLOW["workflow"],
           "description": {"type": "string", "description": "What it is for."},
           "icon": {"type": "string",
                    "description": "Picture shown in the app; list_presets "
                                   "gives the possible names in icon_names."},
           "overwrite": {"type": "boolean", "default": False,
                         "description": "Replace an existing user preset."}},
          ["name", "workflow"], readOnlyHint=False, destructiveHint=True,
          idempotentHint=True),
    _tool("delete_preset", "Delete a preset",
          "Delete a user preset. Built-in presets cannot be deleted.",
          {"name": _NAME}, ["name"], readOnlyHint=False, destructiveHint=True,
          idempotentHint=False),
)
_BY_NAME = {t["name"]: t for t in TOOLS}

_PY_TYPES = {"string": str, "object": dict, "array": list, "boolean": bool}


def _check_arguments(tool, args):
    """Contrôle des arguments (types simples du schéma ci-dessus)."""
    schema = tool["inputSchema"]
    known = schema["properties"]
    for name in schema["required"]:
        if name not in args:
            raise ValueError(f"argument manquant : {name}")
    for name, value in args.items():
        if name not in known:
            raise ValueError(f"argument inconnu : {name} "
                             f"(connus : {', '.join(known) or 'aucun'})")
        rule = known[name]
        types = rule["type"] if isinstance(rule["type"], list) else [rule["type"]]
        if types == ["integer"]:
            good = isinstance(value, int) and not isinstance(value, bool) \
                and rule["minimum"] <= value <= rule["maximum"]
            wanted = f"entier de {rule['minimum']} à {rule['maximum']}"
        else:
            good = isinstance(value, tuple(_PY_TYPES[t] for t in types))
            wanted = " ou ".join(types)
            if good and "enum" in rule:
                good, wanted = value in rule["enum"], " ou ".join(rule["enum"])
            if good and types == ["array"]:
                good = all(isinstance(v, str) and v for v in value)
                wanted = "liste de chemins"
        if not good:
            raise ValueError(f"{name} : {wanted} attendu")


def _absolute(path, what):
    """Le dossier courant du serveur est choisi par le client MCP : un chemin
    relatif lirait ou écrirait à un endroit imprévisible."""
    if path and not os.path.isabs(path):
        raise ValueError(f"{what} : chemin absolu attendu, reçu « {path} »")


def _resolve(args):
    ref = args["workflow"]
    if isinstance(ref, str) and (ref.lower().endswith(".json")
                                 or "/" in ref or "\\" in ref):
        _absolute(ref, "workflow")
    _absolute(args.get("output_dir"), "output_dir")
    doc = api.resolve(ref, args.get("files"), args.get("source"),
                      args.get("set"), args.get("output_dir"))
    nodes = doc.get("nodes")
    for node_id, node in (nodes if isinstance(nodes, dict) else {}).items():
        params = node.get("params") if isinstance(node, dict) else None
        if not isinstance(params, dict):
            continue
        paths = params.get("paths")
        for path in [paths] if isinstance(paths, str) else paths or ():
            if isinstance(path, str):
                _absolute(path, f"{node_id}.paths")
        if isinstance(params.get("dir"), str):
            _absolute(params["dir"], f"{node_id}.dir")
    return doc


def _text(obj, is_error=False):
    return {"content": [{"type": "text",
                         "text": json.dumps(obj, ensure_ascii=False)}],
            "isError": is_error}


# --------------------------------------------------------------- serveur

class RpcError(Exception):
    def __init__(self, code, message, data=None):
        super().__init__(message)
        self.code, self.data = code, data


class Server:
    """Traite les messages ; `send` écrit un objet JSON vers le client."""

    def __init__(self, send):
        self._send = send
        self.executor = Executor()      # cache partagé : aperçus puis run
        self.legacy = False             # « initialize » reçu
        self.pending = {}               # id -> Event d'annulation
        self.threads = set()
        self._lock = threading.Lock()

    # ------------------------------------------------------------ messages

    def handle_line(self, line):
        try:
            msg = json.loads(line)
        except ValueError:
            self._error(None, RpcError(PARSE_ERROR, "Parse error"))
            return
        self.handle(msg)

    def handle(self, msg):
        if not isinstance(msg, dict) or msg.get("jsonrpc") != "2.0" \
                or not isinstance(msg.get("method"), str):
            # une réponse du client (jamais sollicitée) est ignorée
            if not (isinstance(msg, dict) and ("result" in msg or "error" in msg)):
                self._error(None, RpcError(INVALID_REQUEST, "Invalid Request"))
            return
        method, params = msg["method"], msg.get("params", {})
        if "id" not in msg:
            self._notification(method, params)
            return
        rid = msg["id"]
        if isinstance(rid, bool) or not isinstance(rid, (str, int)):
            self._error(None, RpcError(INVALID_REQUEST, "Invalid request id"))
            return
        try:
            if not isinstance(params, dict):
                raise RpcError(INVALID_PARAMS, "params must be an object")
            modern = self._era(method, params)
            if method == "tools/call":
                self._start_call(rid, params, modern)
                return
            self._result(rid, self._request(method, params, modern), modern)
        except RpcError as exc:
            self._error(rid, exc)
        except Exception as exc:
            self._error(rid, RpcError(INTERNAL, f"{type(exc).__name__}: {exc}"))

    def _era(self, method, params):
        """True pour une requête récente (version dans `_meta`)."""
        meta = params.get("_meta")
        meta = meta if isinstance(meta, dict) else {}
        version = meta.get(_META + "protocolVersion")
        if version is None:
            if self.legacy or method in ("initialize", "ping"):
                return False
            raise RpcError(INVALID_PARAMS,
                           f"Missing _meta[\"{_META}protocolVersion\"] "
                           "(or send initialize first)")
        if version not in MODERN:
            raise RpcError(UNSUPPORTED_VERSION, "Unsupported protocol version",
                           {"supported": list(MODERN + LEGACY),
                            "requested": str(version)})
        if not isinstance(meta.get(_META + "clientCapabilities"), dict):
            raise RpcError(INVALID_PARAMS,
                           f"Missing _meta[\"{_META}clientCapabilities\"]")
        return True

    def _request(self, method, params, modern):
        if method == "tools/list":
            out = {"tools": list(TOOLS)}
            return dict(out, ttlMs=3600000, cacheScope="public") if modern \
                else out
        if modern and method == "server/discover":
            return {"supportedVersions": list(MODERN + LEGACY),
                    "capabilities": {"tools": {}},
                    "instructions": INSTRUCTIONS,
                    "ttlMs": 3600000, "cacheScope": "public"}
        if not modern and method == "initialize":
            self.legacy = True
            wanted = params.get("protocolVersion")
            return {"protocolVersion": wanted if wanted in LEGACY else LEGACY[0],
                    "capabilities": {"tools": {}}, "serverInfo": SERVER_INFO,
                    "instructions": INSTRUCTIONS}
        if not modern and method == "ping":
            return {}
        raise RpcError(METHOD_NOT_FOUND, f"Method not found: {method}")

    def _notification(self, method, params):
        if method == "notifications/cancelled" and isinstance(params, dict):
            rid = params.get("requestId")
            with self._lock:
                cancel = self.pending.get(rid) \
                    if isinstance(rid, (str, int)) else None
            if cancel is not None:
                cancel.set()

    def _result(self, rid, result, modern):
        if modern:
            result = dict(result, resultType="complete",
                          _meta={_META + "serverInfo": SERVER_INFO})
        self._send({"jsonrpc": "2.0", "id": rid, "result": result})

    def _error(self, rid, exc):
        error = {"code": exc.code, "message": str(exc)}
        if exc.data is not None:
            error["data"] = exc.data
        out = {"jsonrpc": "2.0", "error": error}
        if rid is not None:     # inconnu : le schéma MCP veut « id » absent
            out["id"] = rid
        self._send(out)

    # -------------------------------------------------------------- outils

    def _start_call(self, rid, params, modern):
        """Un appel d'outil par thread : le serveur reste à l'écoute (et
        annulable) pendant une extraction IA."""
        tool = _BY_NAME.get(params.get("name")) \
            if isinstance(params.get("name"), str) else None
        if tool is None:
            raise RpcError(INVALID_PARAMS, f"Unknown tool: {params.get('name')}")
        args = params.get("arguments", {})
        if not isinstance(args, dict):
            raise RpcError(INVALID_PARAMS, "arguments must be an object")
        cancel = threading.Event()
        with self._lock:
            if rid in self.pending:
                raise RpcError(INVALID_REQUEST, f"Request id in use: {rid}")
            self.pending[rid] = cancel
        meta = params.get("_meta")
        token = meta.get("progressToken") if isinstance(meta, dict) else None

        def work():
            try:
                result = self._call(tool, args, cancel,
                                    self._progress(token, cancel))
            except Cancelled:
                result = None
            except NodeFailure as exc:
                result = _text({"ok": False, "node": exc.node_id,
                                "error": str(exc)}, True)
            except Exception as exc:
                # erreur d'exécution : rendue à l'agent, qui peut corriger
                result = _text(api.failure(exc), True)
            with self._lock:
                self.pending.pop(rid, None)
                self.threads.discard(threading.current_thread())
            # requête annulée : la spécification interdit d'y répondre
            if result is not None and not cancel.is_set():
                self._result(rid, result, modern)

        thread = threading.Thread(target=work, daemon=True)
        with self._lock:
            self.threads.add(thread)
        thread.start()

    def _progress(self, token, cancel):
        """Événements de l'exécuteur -> notifications/progress."""
        if isinstance(token, bool) or not isinstance(token, (str, int)):
            return None
        count = 0

        def on_event(event):
            nonlocal count
            kind = event["event"]
            if kind == "item_start":
                message = f"{event['index'] + 1}/{event['total']} {event['path']}"
            elif kind == "node_start":
                message = f"{event['node']} ({event['type']})"
            elif kind == "node_progress":
                message = f"{event['node']} : {event['text']}"
            else:
                return
            if cancel.is_set():
                return
            count += 1
            self._send({"jsonrpc": "2.0", "method": "notifications/progress",
                        "params": {"progressToken": token, "progress": count,
                                   "message": message}})
        return on_event

    def _call(self, tool, args, cancel, on_event):
        _check_arguments(tool, args)
        name = tool["name"]
        if name == "list_nodes":
            return _text(api.nodes())
        if name == "list_presets":
            return _text(api.presets())
        if name == "get_preset":
            return _text(api.preset(args["name"]))
        if name == "save_preset":
            return _text(api.preset_save(
                args["name"], _resolve({"workflow": args["workflow"]}),
                args.get("description"), args.get("overwrite", False),
                args.get("icon")))
        if name == "delete_preset":
            return _text(api.preset_delete(args["name"]))
        doc = _resolve(args)
        if name == "validate_workflow":
            return _text(api.check(doc))
        if name == "run_workflow":
            report = api.run(doc, self.executor, on_event, cancel)
            return _text(report, not report["ok"])
        # preview_workflow
        img, meta = api.preview(doc, args.get("node"), self.executor,
                                on_event=on_event, cancel=cancel)
        buf = io.BytesIO()
        api.render(img, args.get("max_side", api.PREVIEW_MAX_SIDE),
                   args.get("background", "checker")).save(buf, format="PNG")
        out = _text(dict(meta, ok=True))
        out["content"].append({
            "type": "image", "mimeType": "image/png",
            "data": base64.b64encode(buf.getvalue()).decode("ascii")})
        return out

    def close(self, timeout=2.0):
        """Fin de l'entrée : arrêter le travail en cours."""
        with self._lock:
            threads = list(self.threads)
            for cancel in self.pending.values():
                cancel.set()
        for thread in threads:
            thread.join(timeout)


def main():
    # le canal du protocole est mis à l'abri : tout ce qui écrirait sur la
    # sortie standard (print, bannière d'une bibliothèque native) part sur
    # stderr au lieu de corrompre un message
    matting.shield_stdout()
    sys.stdout.flush()
    channel = os.fdopen(os.dup(1), "w", encoding="utf-8", newline="\n")
    os.dup2(2, 1)
    sys.stdout = sys.stderr
    lock = threading.Lock()

    def send(obj):
        line = json.dumps(obj, ensure_ascii=False)
        with lock:
            channel.write(line + "\n")
            channel.flush()

    server = Server(send)
    for raw in sys.stdin.buffer:
        line = raw.decode("utf-8", "replace").strip()
        if line:
            server.handle_line(line)
    server.close()


if __name__ == "__main__":
    main()
