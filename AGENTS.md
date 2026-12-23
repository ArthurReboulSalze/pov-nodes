# AGENTS.md — Pov'Nodes for AI agents

**What it is.** A small, local image tool built on nodes. A *workflow* is a
short JSON graph (`load → matte → crop → save_icon`); you preview any node as
an image, then run it on one or many files. The desktop app, the CLI and the
MCP server all execute the same graphs. Nothing is uploaded.

**Why it is easy to use.** Eight tools, seven node types, one JSON document.
Every error says what to fix, every node's settings are self-described, and
you can *look* at the result before writing anything.

## In one minute

**With MCP** (recommended). Add this server to your client; it needs Python
3.10+ and `pip install -r requirements.txt`:

```json
{"mcpServers": {"pov-nodes": {
  "command": "python", "args": ["-m", "pov_nodes.mcp_server"],
  "env": {"PYTHONPATH": "/absolute/path/to/pov-nodes"}}}}
```

Then: `list_presets` → `preview_workflow` (you get the picture) → adjust with
`set` → `run_workflow` (you get the file paths). Example arguments:

```json
{"workflow": "ai-cutout", "files": ["/abs/photo.png"], "output_dir": "/abs/out",
 "set": {"crop.padding": 8}}
```

On Linux, `command` is `python3`, or `~/.pov-nodes/venv/bin/python` if the app
installed its own environment (write the path in full).

**With a shell**, from the repository folder (`python3` on Linux):

```sh
python -m pov_nodes.cli run ai-cutout photo.png -o out/ --json
python -m pov_nodes.cli preview ai-cutout photo.png -o check.png --background checker
python -m pov_nodes.cli nodes --json        # every node, param, bound and default
```

## What it can do today

| I want to… | Use |
|---|---|
| remove a plain background | `matte`, `method: simple` |
| isolate the subject of a photo | `matte`, `method: ai` |
| trim transparent edges, or keep a rectangle | `crop` |
| shrink, enlarge, fit an exact size | `resize`, `method: filter` |
| enlarge with invented detail (Real-ESRGAN and the like) | `resize`, `method: ai` |
| write a PNG, JPEG or WebP | `save` |
| write `.ico`, `.icns`, a Linux icon set, a square PNG | `save_icon` |
| leave a remark in the graph | `note` |
| process many files at once | several paths in `files`, or `"art/*.png"` |
| see a result without writing it | `preview_workflow` / `preview` |
| check a graph before running it | `validate_workflow` / `validate` |
| reuse a graph, or hand it to the user's app | `save_preset`: it appears in their drawer |

**Not there yet** (do not look for it): generating images, video, music or
speech, video files, text or colour nodes. They are on the
[roadmap](ROADMAP.md): Pov'Nodes will drive tools such as WanGP through MCP for
the big models. Until then, use those tools directly and give their images to
Pov'Nodes.

## Good to know

- MCP only accepts **absolute paths**. The CLI resolves relative ones.
- The user's source images are never overwritten; earlier outputs with the
  same name are.
- AI steps take from a second to minutes, and cut-out models download their
  weights on first use. A preview's AI result is reused by the run.
- Upscale models are not shipped: `list_nodes` gives the installed ones in
  `available` (param `model` of `resize`). If the list is empty, use
  `method: filter`, or see [below](#workflows).
- `gpu` uses DirectML on Windows and falls back to the processor elsewhere.

## Three ways in

1. **MCP server** — `python -m pov_nodes.mcp_server` : for AI assistants.
2. **CLI** — `python -m pov_nodes.cli` : one-shot conversions, batches,
   workflows, with a machine-readable `--json` report.
3. **JSONL engine** — `python -m pov_nodes.server` : a long-lived stdio
   server, the one the desktop app runs on.

The rest of this file is the reference.

---

## Requirements

- Python ≥ 3.10 with `pip install -r requirements.txt`
  (pillow, numpy, scipy, rembg, onnxruntime)
- Works on Windows and Linux; accented / unicode paths are safe.

---

## CLI — `python -m pov_nodes.cli`

```
usage: python -m pov_nodes.cli INPUT [INPUT...] [options]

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
--base N               largest icon size / square side, max 1024 (default 256)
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
to stderr, so stdout stays parseable even during AI extraction. Output is
always UTF-8, redirected or not.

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
  mask, 256 included — Windows honours alpha at all sizes.
- **Aspect ratio**: images are letterboxed into the icon square, never
  stretched.
- **`--fit fill`** applies to every icon format, ICO included.
- **The source image is never overwritten**: `-f img` next to a PNG input
  writes `name-2.png` and says so on stderr.
- `--base` is capped at 1024 (an icon never goes beyond).
- **No upscaling in the ICO**: sizes larger than the (cropped) source are
  skipped, and listed on stderr. With `--fit fill` the shorter side is the
  limit. ICNS, hicolor and square PNGs always go up to `--base`.
- One failing input never stops the others; failures land in
  `results[].errors` and drive the exit code.

### Agent recipes

```sh
# cut out the subject with AI and emit one .ico per image (parallel-safe)
python -m pov_nodes.cli "art/*.png" --ai ben3 -f ico -o out/ --json > report.json

# check a cut-out before writing icons (see "Workflows" below)
python -m pov_nodes.cli preview ai-cutout photo.png -o check.png --background checker

# squares for a web/app manifest
python -m pov_nodes.cli logo.png -f sq --base 512 -o site/icons/
```

Wildcards are expanded by the CLI itself, so they also work where the shell
does not do it (Windows).

Parse the report with your language of choice, e.g. jq:

```sh
jq -r '.results[] | select(.status=="ok") | .written[]' report.json
```

---

## JSONL engine — `python -m pov_nodes.server`

Long-lived server: one JSON object per line on stdin → one JSON object per
line on stdout. UTF-8 is enforced on both ends by the app; if you spawn it
yourself, set `PYTHONIOENCODING=utf-8` and read stdout tolerantly.

| op | request (extras) | response / events |
|---|---|---|
| `ping` | — | `{"ok":true,"pong":true}` |
| `cancel` | — | `{"ok":true,"cancelled":true}` ; the running workflow stops **between nodes** (`report.cancelled:true`) |
| `nodes` | — | `{"ok":true,"nodes":[…]}` |
| `validate` | `workflow` + *common* | `{"ok":true,"valid":bool,"errors":[…],"warnings":[…]}` |
| `run` | `workflow` + *common*, `keep:[paths]` | `{"ok":true,"started":true}`, then `item_start`, `node_start`, `node_progress`, `node_done`, `node_error`, `item_done`, and last `run_done {report}` |
| `preview` | `workflow` + *common*, `node`, `max_side`, `background:"transparent"\|"checker"`, `allow_slow` | `{"ok":true,"node","size","info","pending","png_b64"}` ; `pending:true` and `png_b64:null` when an AI cut-out would be needed. With `allow_slow:true` it is computed: `{"started":true}`, then `preview_done` or `preview_error` |
| `presets` / `preset` / `preset_save` / `preset_delete` | — / `name` / `name`, `workflow`, `description`, `icon`, `overwrite` / `name` | see "Workflows" |
| `upgrade` | `workflow` | `{"ok":true,"workflow":{…}}` : the document in the current version |
| `icons` | — | `{"ok":true,"icons":{type: png_b64},"preset_icons":{name: png_b64}}` : the nodes' pictograms (`_default` for the others), and those a preset can carry in `icon` |

*common* = the optional fields `files`, `source`, `set`, `output_dir` (see
"Workflows"). One `run` or slow `preview` at a time. Add an `id` to any
request to get it back in the response, and in the events of `run` and
`preview`. `keep` lists the files whose results stay cached after a `run`,
so their previews are instant (default: the first file of each `load`). A
preview with several files shows the first one. When a node fails, the error
response carries its id in `node`.

Events can arrive interleaved with responses; the server serialises writes
with a lock. Unknown ops return `{"ok":false,"error":…}`.

Minimal agent session:

```
→ {"op":"ping"}
← {"ok":true,"pong":true}
→ {"op":"preview","id":1,"workflow":"icon","files":["C:/img/logo.png"],
   "max_side":512}
← {"ok":true,"node":"crop","type":"crop","file":"C:/img/logo.png",
   "pending":false,"size":[1228,1238],"info":{"zone":[12,8,1240,1246],…},
   "notices":[],"png_b64":"iVBOR…","id":1}
→ {"op":"run","id":2,"workflow":"icon","files":["C:/img/logo.png"],
   "output_dir":"C:/out"}
← {"ok":true,"started":true,"id":2}
← {"event":"item_start",…,"id":2} … {"event":"run_done","report":{"ok":true,…},"id":2}
```

For many files, give them all to one `run`: the graph runs once per file and
a failing file does not stop the others.

---

## Failure handling

- If the engine dies mid-run, the GUI restarts it automatically; a script
  can simply respawn the process (state is per-session, nothing to
  restore).
- Native-library stderr is logged to
  `%LOCALAPPDATA%\PovNodes\moteur.log` (Windows) or
  `~/.local/share/PovNodes/moteur.log` (Linux) — check there if a run
  crashes without a Python traceback.
- Orphaned servers from a killed session are cleared on the next app start;
  a script should `kill` its own server after use (`stdin.close()` then
  `wait()`).

---

## Workflows

A workflow is a graph of nodes described by a JSON document: any chain,
branches included. Everywhere, `WORKFLOW` is a preset name, the path of a
`.json` file, or the graph itself (`-` = stdin in the CLI).

```json
{
  "version": 2,
  "nodes": {
    "src":   {"type": "load",      "params": {"paths": ["art/logo.png"]}},
    "cut":   {"type": "matte",     "params": {"method": "ai", "model": "ben3"}, "in": "src"},
    "crop":  {"type": "crop",      "params": {"mode": "auto", "padding": 4}, "in": "cut"},
    "icon":  {"type": "save_icon", "params": {"formats": ["ico"], "dir": "out"}, "in": "crop"},
    "half":  {"type": "resize",    "params": {"percent": 50}, "in": "crop"},
    "small": {"type": "save",      "params": {"format": "png", "dir": "out", "name": "{stem}-small"}, "in": "half"}
  }
}
```

| node | what it does | main params |
|---|---|---|
| `load` | one or several files; the graph runs once per file | `paths` |
| `resize` | shrink or enlarge | `mode: percent\|max_side\|exact`, `percent`, `max_side`, `width`, `height`, `fit`, `method: filter\|ai` ; filter: `filter` ; ai: `model`, `gpu` |
| `matte` | make the background transparent | `method: simple\|ai` ; simple: `color: "auto"\|"RRGGBB"\|[r,g,b]`, `tolerance`, `erode`, `feather` ; ai: `model`, `gpu` |
| `crop` | trim transparent edges, or keep a rectangle | `mode: auto\|manual\|none`, `tolerance`, `padding`, `rect` |
| `save` | write the image | `format: auto\|png\|jpeg\|webp`, `quality`, `dir`, `name` |
| `save_icon` | write icons | `formats: [ico, icns, hicolor, png_square]`, `size` (≤ 1024), `fit`, `dir`, `name` |
| `note` | a text on the GUI canvas, never run | `text` |

- `save` with `format: auto` writes a PNG when the image has transparency,
  a JPEG otherwise. It never overwrites the source image: if the name falls
  on it, `-2` is appended (notice `source_kept`).
- `save_icon` downscales images larger than 1024 px first (notice
  `icon_downscaled`).
- **Version 1 documents still work everywhere**: their single `save` node
  (`formats: [ico, icns, hicolor, png, png_square]`) is converted on read
  into `save_icon`, plus a `save` node named `<id>-png` when `png` was asked.
  So are `matte_color` and `matte_ai` (now the two methods of `matte`).
- `resize` with `method: ai` enlarges with an upscale model (Real-ESRGAN and
  the like), then reaches the exact size. `model` is the name of an `.onnx`
  file in `~/.pov-nodes/upscalers` (or `POV_NODES_UPSCALERS`); the catalogue
  lists the installed ones in `available`. None is shipped: convert the usual
  `.pth` / `.safetensors` files with `tools/convert_upscaler.py`, run by a
  Python that has torch and spandrel (a ComfyUI environment does). An absent
  model is a `missing_model` error; an image already large enough is resized
  without AI (notice `upscale_not_needed`).
- AI steps (`slow_when` in the catalogue) are never run by a plain `preview`
  op: it answers `pending: true` unless `allow_slow` is set.

Relative paths are resolved from the current directory (the MCP server only
accepts absolute ones). A node may carry a `ui` key (`{"pos": [x, y]}`, its
place on the GUI canvas): the engine ignores it. In the catalogue, a param
with `"when": {"mode": ["auto"]}` only has an effect in those cases.

The GUI edits this same document: what you build on its canvas can be saved
to a file or as a preset and run as is from the CLI, and the other way
round. Its current workflow is kept in `%APPDATA%\PovNodes\workflow.json`.

### From the CLI

```sh
python -m pov_nodes.cli nodes --json              # catalogue: params, types, bounds, defaults
python -m pov_nodes.cli presets                   # list ; show|save|delete NAME
python -m pov_nodes.cli validate graph.json art/*.png --json
python -m pov_nodes.cli preview ai-cutout photo.png --node matte -o check.png --background checker
python -m pov_nodes.cli run ai-cutout art/*.png -o out/ --set crop.padding=8 --json
python -m pov_nodes.cli presets show ai-cutout > mine.json     # a starting point to edit
python -m pov_nodes.cli presets save "my icons" mine.json --icon star --description "what it is for"
```

- Files go to the `load` node (`--source NODE` if there are several), `-o`
  sets the folder of every `save` node, `--set NODE.PARAM=VALUE` overrides
  one param (repeatable).
- `run --json` prints `{"ok", "ok_count", "failed_count", "items": [{"path",
  "status", "written", "errors": [{"node", "error"}], "notices", "nodes"}],
  "warnings"}`; a refused graph gives `"invalid": true` and `errors`.
- Exit codes: 0 all done, 1 at least one image failed, 2 graph refused or
  bad arguments.

### From an MCP client

Stdio server, no extra dependency. It needs `PYTHONPATH` to point at the
folder that contains `pov_nodes`:

```json
{
  "mcpServers": {
    "pov-nodes": {
      "command": "python",
      "args": ["-m", "pov_nodes.mcp_server"],
      "env": {"PYTHONPATH": "C:/path/to/pov-nodes"}
    }
  }
}
```

| tool | what it does |
|---|---|
| `list_nodes`, `list_presets`, `get_preset` | what is available |
| `validate_workflow` | errors and warnings, nothing is run |
| `preview_workflow` | returns the image of one node (for a save node: what it would write), writes nothing |
| `run_workflow` | writes the files, returns their paths |
| `save_preset`, `delete_preset` | user presets; replacing one needs `overwrite: true`; `icon` picks its picture (`icon_names` in `list_presets`) |

Protocol versions 2026-07-28 (stateless) and 2024-11-05 to 2025-11-25
(`initialize`) are both supported. Progress and cancellation (between nodes)
work. An AI cut-out done for a preview is reused by the run.

### From Python

```python
from pov_nodes import api

doc = api.resolve("ai-cutout", ["photo.png"], settings={"crop.padding": 8})
api.check(doc)              # {"ok", "errors": [{code, message, node}], "warnings": […]}
image, info = api.preview(doc, "matte")
report = api.run(doc, on_event=print)
```

### Rules

- **Errors block a run** (missing input, cycle, no `load` or `save`, unknown
  node or param, value out of bounds); **warnings do not** (auto crop before
  the cut-out, cut-out after a downscale, two `save` nodes writing the same
  files…). Each issue has a stable `code`.
- Presets are saved graphs without their input files. Built-in: `icon`,
  `ai-cutout`, `solid-background`, `app-icons`. A user preset hides the
  built-in one of the same name.
- User presets are JSON files in `%APPDATA%\PovNodes\presets` (Windows) or
  `~/.config/PovNodes/presets`; set `POV_NODES_PRESETS` to use another folder.
- The app used to be called Pov'Icon (`ico_tool`): on first use, its old
  `IcoTool` settings folder is copied to `PovNodes`; the original is kept.
- To add a node, drop a module exposing a `SPEC` in `pov_nodes/nodes/`: it
  shows up in the catalogue, and in the GUI's node drawer, on its own. Its
  pictogram is `pov_nodes/nodes/icons/<type>.png` (96 × 96, transparent).

---

## Python API (alternative)

For in-process use, import the engine modules directly:

```python
from pov_nodes.processing import load_image, trim_transparent, prepare_base
from pov_nodes.matting import remove_solid_background, ai_extract, detect_bg_color
from pov_nodes import exporters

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
pov_nodes/     Python engine (graph, executor, workflows, processing, matting,
              exporters) and its entry points (cli, server, mcp_server),
              which share api.py
  nodes/      one module per node
  presets/    built-in workflow presets, and the icons a preset can use
tools/        convert_upscaler.py (upscale models to ONNX; needs torch)
docs/         user guide (GUIDE.md); ROADMAP.md is at the root
pov-nodes-rs/  Rust UI (egui/eframe): the node canvas, in src/flow
assets/       README media
Lancer PovNodes.bat / lancer-pov-nodes.sh   launchers (repo build or release)
tests…        kept out of the public repo
```

The Rust side is only the desktop UI: it edits a workflow and asks the
engine for everything else. Every image operation, `.ico` writing included,
lives in the Python engine, which is what the CLI drives.
