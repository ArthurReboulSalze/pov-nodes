# AGENTS.md — Pov'Icon for agents and scripts

Everything a script or AI agent needs to drive Pov'Icon without the GUI.
Two integrations are available:

1. **CLI** — `python -m ico_tool.cli` : one-shot conversions, batch of
   inputs, machine-readable `--json` report. **Start here.**
2. **JSONL engine** — `python -m ico_tool.server` : a long-lived stdio
   server with the same operations the GUI uses (live preview loop, AI
   extraction events, cancellable batch).

Both run fully locally. Nothing is uploaded anywhere; AI models only
download their weights once to the user cache (`~/.rembg`).

---

## Requirements

- Python ≥ 3.10 with `pip install -r requirements.txt`
  (pillow, numpy, scipy, rembg, onnxruntime)
- Works on Windows and Linux; accented / unicode paths are safe.

---

## CLI — `python -m ico_tool.cli`

```
usage: python -m ico_tool.cli INPUT [INPUT...] [options]

-o, --out DIR          output directory (default: each image's folder)
-f, --formats LIST     subset of ico,icns,png,img,sq (default: ico)
                       img = full-resolution PNG ; sq = square PNG at --base
-n, --name NAME        output basename (single input only; default: stem)
--bg RRGGBB|auto       remove a solid background (hex, or auto-detected)
--tol N                solid-background tolerance 0-100      (default 25)
--erode N              grow removal into the subject (halo) (default 1)
--feather N            alpha feathering radius px            (default 1)
--ai MODEL             AI cut-out instead of --bg:
                       ben3 | birefnet-general | isnet-general-use | u2net
--gpu                  with --ai: try DirectML GPU acceleration (clean CPU
                       fallback if the model/driver refuses it)
--crop auto|none       transparent-edge crop                 (default auto)
--rect X0,Y0,X1,Y1     manual crop rectangle (overrides --crop)
--trim-tol N           alpha tolerance of the auto-crop      (default 0)
--pad N                margin kept around the subject px     (default 0)
--base N               largest icon size / square side px    (default 256)
--fit fit|fill         letterbox vs centre-crop              (default fit)
--json                 machine-readable report on stdout
```

### Exit codes

| code | meaning |
|---|---|
| 0 | every input converted |
| 1 | partial failure (per-input errors in the report) |
| 2 | bad arguments |

### `--json` report

stdout is a single JSON document; notices, progress and library banners go
to stderr, so stdout stays parseable even during AI extraction.

```json
{
  "ok_count": 1,
  "failed_count": 0,
  "results": [
    {
      "input": "art/machine.png",
      "name": "machine",
      "status": "ok",
      "written": ["out/machine.ico", "out/machine.png"],
      "errors": [],
      "kept_zone": [0, 0, 1887, 1684],
      "final_square": 512
    }
  ]
}
```

`kept_zone` is the crop rectangle `[x0, y0, x1, y1]` kept, in pixels of the
original image; it is `null` when the image was used whole.

### Guarantees

- **Transparency**: every ICO size is written as a 32-bit DIB entry + AND
  mask (PNG only at 256) — Windows honours alpha at all sizes.
- **Aspect ratio**: images are letterboxed into the icon square, never
  stretched.
- **`--fit fill`** applies to every icon format, ICO included.
- **No upscaling in the ICO**: sizes larger than the (cropped) source are
  skipped, and listed on stderr. With `--fit fill` the shorter side is the
  limit. ICNS, hicolor and square PNGs always go up to `--base`.
- One failing input never stops the others; failures land in
  `results[].errors` and drive the exit code.

### Agent recipes

```sh
# cut out the subject with AI and emit one .ico per image (parallel-safe)
python -m ico_tool.cli "art/*.png" --ai ben3 -f ico -o out/ --json > report.json

# only report what would be written? no dry-run flag: use -f img to a
# scratch directory if you need to inspect full-res output first

# squares for a web/app manifest
python -m ico_tool.cli logo.png -f sq --base 512 -o site/icons/
```

Parse the report with your language of choice, e.g. jq:

```sh
jq -r '.results[] | select(.status=="ok") | .written[]' report.json
```

---

## JSONL engine — `python -m ico_tool.server`

Long-lived server: one JSON object per line on stdin → one JSON object per
line on stdout. UTF-8 is enforced on both ends by the app; if you spawn it
yourself, set `PYTHONIOENCODING=utf-8` and read stdout tolerantly.

| op | request (extras) | response / events |
|---|---|---|
| `ping` | — | `{"ok":true,"pong":true}` |
| `open` | `path` | `{"ok":true,"w","h","bg":[r,g,b],"name"}` |
| `params` | `mode:"aucun"\|"uni"\|"ia"`, `color`, `tol`, `erode`, `feather`, `crop:{mode,rect?}`, `trim_tol`, `pad`, `base`, `fit:"ajuster"\|"remplir"` | `{"ok":true,"zone":[x0,y0,x1,y1]\|null,"result_png_b64"}` (`null` while AI has no cache) |
| `ai` | `model` | `{"ok":true,"started":true}` then events: `ai_progress {phase:"download"\|"run"}` → `ai_done` / `ai_error {error}` |
| `export` | `dest`, `name`, `formats:[ico,icns,png,png_img,png_sq]`, same params as `params` | `{"ok":true,"written":N,"messages":[…],"trimmed_png_b64"?}` (`trimmed_png_b64` only when `"ico"` in formats — the ico itself is written by the Rust UI) |
| `batch` | `paths:[…]`, `dest`, `formats`, same params | `{"ok":true,"started":true,"total":N}` then `batch_item {index,path,name,status:"ok"\|"error",…}` × N then `batch_done {ok,failed,cancelled}` |
| `cancel` | — | `{"ok":true,"cancelled":true}` ; the running batch stops **between images**, `batch_done.cancelled:true` |
| `flush_ai` | — | drains queued AI events (if you poll instead of streaming) |

Events can arrive interleaved with responses; the server serialises writes
with a lock. Unknown ops return `{"ok":false,"error":…}`.

Minimal agent session:

```
→ {"op":"ping"}
← {"ok":true,"pong":true}
→ {"op":"open","path":"C:/img/cartouche.png"}
← {"ok":true,"w":1254,"h":1254,"bg":[17,17,17],"name":"cartouche"}
→ {"op":"params","mode":"uni","color":[17,17,17],"tol":25,"erode":1,
   "feather":1,"crop":{"mode":"auto"},"trim_tol":0,"pad":0,
   "base":256,"fit":"ajuster"}
← {"ok":true,"zone":[12,8,1240,1246],"result_png_b64":"iVBOR…"}
```

Use `batch` (not a loop of `export`) for many files: it caches nothing but
keeps one server and reports per-item status.

---

## Failure handling

- If the engine dies mid-run, the GUI restarts it automatically; a script
  can simply respawn the process (state is per-session, nothing to
  restore).
- Native-library stderr is logged to
  `%LOCALAPPDATA%\IcoTool\moteur.log` (Windows) or
  `~/.local/share/IcoTool/moteur.log` (Linux) — check there if a run
  crashes without a Python traceback.
- Orphaned servers from a killed session are cleared on the next app start;
  a script should `kill` its own server after use (`stdin.close()` then
  `wait()`).

---

## Workflow graphs (Python API)

The CLI and the server both run on the same engine: a graph of nodes
described by a JSON document. From Python you can build any chain, branches
included. (Running a graph file from the CLI or the JSONL server is not
available yet.)

```json
{
  "version": 1,
  "nodes": {
    "src":   {"type": "load",     "params": {"paths": ["art/logo.png"]}},
    "cut":   {"type": "matte_ai", "params": {"model": "ben3"}, "in": "src"},
    "crop":  {"type": "crop",     "params": {"mode": "auto", "padding": 4}, "in": "cut"},
    "icon":  {"type": "save",     "params": {"formats": ["ico"], "dir": "out"}, "in": "crop"},
    "half":  {"type": "resize",   "params": {"percent": 50}, "in": "crop"},
    "small": {"type": "save",     "params": {"formats": ["png"], "dir": "out", "name": "{stem}-small"}, "in": "half"}
  }
}
```

| node | what it does | main params |
|---|---|---|
| `load` | one or several files; the graph runs once per file | `paths` |
| `resize` | shrink or enlarge | `mode: percent\|max_side\|exact`, `percent`, `max_side`, `width`, `height`, `fit`, `filter` |
| `matte_color` | remove a solid background | `color: "auto"\|"RRGGBB"\|[r,g,b]`, `tolerance`, `erode`, `feather` |
| `matte_ai` | AI subject extraction | `model`, `gpu` |
| `crop` | trim transparent edges, or keep a rectangle | `mode: auto\|manual\|none`, `tolerance`, `padding`, `rect` |
| `save` | write files | `formats: [ico, icns, hicolor, png, png_square]`, `dir`, `name`, `size`, `fit` |

`default_registry().catalog()` returns every node with its params, types,
bounds and defaults.

```python
from ico_tool.executor import Executor
from ico_tool.graph import Graph, default_registry, validate
from ico_tool import workflows

report = validate(doc)      # {"ok", "errors": [{code, message, node}], "warnings": […]}
result = Executor().run(Graph.parse(doc), on_event=print)
result["items"][0]["written"]

# presets: saved graphs without their input files
workflows.list_presets()    # built-in: icon, ai-cutout, solid-background, app-icons
doc = workflows.bind_inputs(workflows.load_preset("ai-cutout"), ["photo.png"])
workflows.save_preset("my icons", doc, "what it is for")
```

- **Errors block a run** (missing input, cycle, no `load` or `save`, unknown
  node or param, value out of bounds); **warnings do not** (auto crop before
  the cut-out, cut-out after a downscale, two `save` nodes writing the same
  files…). Each issue has a stable `code`.
- User presets are JSON files in `%APPDATA%\IcoTool\presets` (Windows) or
  `~/.config/IcoTool/presets`; set `ICO_TOOL_PRESETS` to use another folder.
- To add a node, drop a module exposing a `SPEC` in `ico_tool/nodes/`: it
  shows up in the catalogue on its own.

---

## Python API (alternative)

For in-process use, import the engine modules directly:

```python
from ico_tool.processing import load_image, trim_transparent, prepare_base
from ico_tool.matting import remove_solid_background, ai_extract, detect_bg_color
from ico_tool import exporters

img = load_image("photo.png")
bg = detect_bg_color(img) or (255, 255, 255)
matted = remove_solid_background(img, bg, tolerance=25, erode_px=1, feather_px=1)
trimmed = trim_transparent(matted)
exporters.export_ico(trimmed, "out/photo.ico")          # transparency-safe
exporters.export_icns(trimmed, "out/photo.icns")
exporters.export_png_set(trimmed, "out", "photo")
```

---

## Repo layout

```
ico_tool/     Python engine (graph, executor, workflows, server, CLI,
              processing, matting, exporters)
  nodes/      one module per node
  presets/    built-in workflow presets
ico-tool-rs/  Rust UI (egui/eframe) + ICO writer (DIB 32-bit + AND mask)
assets/       README media
Lancer PovIcon.bat / lancer-pov-icon.sh   launchers (repo build or release)
tests…        kept out of the public repo
```

The Rust side is only the desktop UI and the Windows `.ico` writer; every
image operation lives in the Python engine, which is what the CLI drives.
