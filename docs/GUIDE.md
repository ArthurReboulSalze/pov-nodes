# Pov'Nodes — user guide

[Back to the README](../README.md) · [For AI agents](../AGENTS.md) · [Roadmap](../ROADMAP.md)

## Install

### Windows

1. Download `pov-nodes-windows.zip` from the
   [latest release](https://github.com/ArthurReboulSalze/pov-nodes/releases/latest)
   and unzip it wherever you like.
2. Run `Lancer PovNodes.bat` (or `pov-nodes.exe`).
3. You need **Python 3.10+**. On first launch the app checks its dependencies
   and offers to install them in one click. By hand:
   `pip install -r requirements.txt`.

The executable is not signed, so SmartScreen may warn you: "More info", then
"Run anyway".

### Linux

```sh
tar xzf pov-nodes-linux.tar.gz
./pov-nodes/lancer-pov-nodes.sh
```

The binary is built for x86-64 (glibc 2.17 or newer). Python 3.10+ is needed;
on Debian and Ubuntu, also `sudo apt install python3-venv`. The app then
installs its dependencies in its own environment, `~/.pov-nodes/venv`, so your
system's Python is left alone. To use another Python, set `POV_NODES_PYTHON`.

On a very bare system the window may ask for `libxkbcommon-x11`
(`sudo apt install libxkbcommon-x11-0`); ordinary desktops have it.

### From source

```sh
git clone https://github.com/ArthurReboulSalze/pov-nodes
cd pov-nodes/pov-nodes-rs
cargo build --release          # Rust 1.95, pinned by rust-toolchain.toml
```

Then start it with `Lancer PovNodes.bat` or `lancer-pov-nodes.sh`.

## First steps

1. **Drop images** on the window: they go into the Load node.
2. **Pick a preset** in the drawer at the bottom, or build your own chain:
   click a node to add it, or drag it onto the canvas.
3. **Click a node** to open its settings. Every node shows its result.
4. Press **Run**: each image goes through the workflow, and the files are
   written. Your original images are never overwritten.

## The canvas

| To… | Do this |
|---|---|
| zoom, move around | mouse wheel; drag the background |
| link two nodes | drag from one dot to another |
| add the next node | drag a link into empty space |
| put a node in the middle of a chain | drop it on the link |
| replace a node | hold another one over it for half a second, release |
| remove a node | select it, Delete; the chain closes behind it |
| undo, redo | Ctrl+Z, Ctrl+Y |
| see everything | F |
| run | Ctrl+Enter |

Links that make no sense are refused. An orange mark on a node is a remark, a
red one has to be fixed before running.

The drawer can be pulled higher or folded, and **Options** holds the language
(English, French, Spanish, Italian), the theme and the settings panel. Your
workflow is kept from one session to the next.

## The nodes

- **Load**: one or several images. The one picked in the list is shown in the
  previews; all of them are processed on Run.
- **Size**: a percentage, a longest side, or an exact size. The image is never
  distorted. Method "AI" enlarges with an upscale model.
- **Cut out**: "Simple" removes a plain background (pick its colour or let the
  app find it), "AI" isolates the subject from any background.
- **Crop**: trims transparent edges, or keeps a rectangle you draw.
- **Save: image**: PNG, JPEG or WebP. Automatic means PNG when there is
  transparency, JPEG otherwise.
- **Save: icon**: Windows `.ico`, macOS `.icns`, Linux icon set, square PNG.
  Images larger than 1024 px are reduced first, and the node says so.
- **Note**: a text on the canvas. Click it to write.

AI steps only start when you press "Run AI" on the node, or on Run.

## Presets

The drawer shows them next to the nodes. The dashed "+" tile saves your
current workflow with a name and an icon; saving under the same name replaces
it, after asking. Right-click one of yours to delete it. Images are not stored
in a preset. The **File** menu opens and saves workflows as `.json` files.

## AI models

Cut-out models download their weights on first use (roughly 40 to 800 MB) to
`~/.rembg` or `~/.u2net`. They run on the processor; on Windows, the graphics
card can help if `onnxruntime-directml` is installed instead of `onnxruntime`.

### Upscale models

None is shipped, because their licences differ. If you have the usual `.pth`
or `.safetensors` files (ComfyUI's `models/upscale_models`, for instance),
convert them once, with a Python that has PyTorch and spandrel, such as
ComfyUI's own:

```sh
path/to/comfyui/python tools/convert_upscaler.py 4x-UltraSharp.pth RealESRGAN_x4.pth
```

The converted files land in `~/.pov-nodes/upscalers` and appear in the Size
node. ESRGAN, Real-ESRGAN, SPAN, Compact and PLKSR models work. Heavy
transformers (DAT, SwinIR…) are refused: too slow for a quick tool.

## Command line

```sh
python -m pov_nodes.cli image.png                          # an .ico next to it
python -m pov_nodes.cli *.png --ai ben3 -f ico,img -o out/  # AI cut-out, icon and PNG
python -m pov_nodes.cli run ai-cutout photo.png -o out/     # a preset
```

Everything else, with the MCP server, is in [AGENTS.md](../AGENTS.md).

## If something goes wrong

The engine writes a log: `%LOCALAPPDATA%\PovNodes\moteur.log` on Windows,
`~/.local/share/PovNodes/moteur.log` on Linux. Settings and presets are in
`%APPDATA%\PovNodes` and `~/.config/PovNodes`.
