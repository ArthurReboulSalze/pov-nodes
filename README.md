<div align="center">

<img src="assets/icon.png" alt="Pov'Nodes" width="160">

# Pov'Nodes

![platform](https://img.shields.io/badge/platform-Windows%20%7C%20Linux-blue)
![python](https://img.shields.io/badge/Python-3.10%2B-informational)
![rust](https://img.shields.io/badge/Rust-1.95-informational)
![license](https://img.shields.io/badge/license-MIT-green)

> **🤖 Agent or script? → [AGENTS.md](AGENTS.md)** — full documentation of
> the CLI (`python -m pov_nodes.cli`, JSON report), the MCP server
> (`python -m pov_nodes.mcp_server`) and the JSONL engine: workflows, flags,
> protocol, guarantees, recipes.

**Pov'Nodes** turns your PNGs into clean icons: **Windows ICO** (transparency
guaranteed at every size), **macOS ICNS**, **Linux hicolor sets**, plus
full-resolution and square PNGs — with background removal, cropping,
resizing and batches, on a small **node canvas**: link the steps you need,
see the result of each one, save the chain as a preset.

<sub>Formerly Pov'Icon.</sub>

</div>

![The node canvas: load, AI cut-out, crop, save](assets/screenshot-workflow.png)

- **Background removal**: solid colour (colour + tolerance, colour picker,
  contour erosion, feathering) or **AI** (rembg: BEN3, BiRefNet, ISNet,
  U2-Net)
- **Cropping**: automatic on transparent edges, or a rectangle you draw
- **Workflows**: a chain of nodes (load, size, cut out, crop, save) with
  branches — one image can be saved as an icon *and* as a half-size PNG.
  Impossible links are refused, doubtful ones are flagged
- **Presets**: save a workflow and reuse it; four are built in
- **Batches**: drop several images, the workflow runs once per image
- **Aspect ratio always preserved**: the image fits inside the icon's square,
  centred — icons are never distorted
- Light **Rust** UI (egui): light/dark themes, English / French / Spanish /
  Italian
- **100% local**: your images never leave the machine (the AI only downloads
  its model weights once, to the user cache)

## How it works

Two layers: a light **Rust** GUI (egui/eframe) and a **Python engine**
(`pov_nodes`, JSON-lines over stdio) doing the image work with Pillow / numpy /
scipy / rembg. The GUI edits a workflow (a small JSON graph) and the engine
runs it — the very same document the CLI and AI agents use. Every `.ico`
entry is written as a 32-bit DIB + AND mask, so Windows honours alpha at
**every** size — where Pillow-written ICOs break transparency below 256 px.

## Install

### Windows

1. Download `pov-nodes-windows.zip` from
   [Releases](https://github.com/ArthurReboulSalze/pov-nodes/releases) and
   unzip it wherever you like.
2. Run `Lancer PovNodes.bat` (or `pov-nodes.exe`).
3. You need **Python 3.10+** on the machine; on first launch the app checks
   the dependencies and offers to install them with one click (`pip`).
   Otherwise: `pip install -r requirements.txt`.

> The executable is unsigned, so SmartScreen may warn you: pick
> "More info" → "Run anyway".

### Linux

1. Download `pov-nodes-linux.tar.gz` from the Releases page, then:

   ```sh
   tar xzf pov-nodes-linux.tar.gz
   cd pov-nodes
   chmod +x pov-nodes
   ./lancer-pov-nodes.sh        # or ./pov-nodes
   ```

2. Python side: `python3 -m pip install -r requirements.txt`
   (the app checks and tells you what is missing).

Python ≥ 3.10 required. Binaries are built for x86_64 (glibc ≥ 2.17).

### From source

```sh
git clone https://github.com/ArthurReboulSalze/pov-nodes
cd pov-nodes/pov-nodes-rs
cargo build --release          # Rust 1.95, pinned via rust-toolchain.toml
../Lancer\ PovNodes.bat         # or ./lancer-pov-nodes.sh
```

## Usage

1. Drop one (or several) images onto the window: they go into the **Load**
   node
2. Pick a preset, or build the chain yourself: **Add** a node, drag a link
   from one dot to another (or to empty space to add the next node)
3. Click a node to change its settings; each node shows its result. With
   several images, the one picked in the Load list is the one previewed
4. **Run** — every image goes through the workflow and the files are written

Mouse wheel zooms, dragging the background pans, Ctrl+Z undoes. Your
workflow is kept from one session to the next.

The interface ships in English, French, Spanish and Italian (switch language
in the bottom-right corner; French is the default on first launch).

## AI models

The first use of a model downloads its weights (~40–800 MB) to the user
cache. **BEN3** is recommended; models run on CPU (GPU acceleration depends
on the optional `onnxruntime-directml` package).

## CLI

The Python engine ships a command-line interface — handy for scripts and
agents. Same pipeline as the GUI (background removal, cropping, all formats),
fully local.

```sh
# convert one image, ICO only, written next to the input
python -m pov_nodes.cli image.png

# batch: several inputs, solid-colour background auto-detected, ICO + PNG
python -m pov_nodes.cli img1.png img2.png --bg auto -f ico,img -o out/

# AI cut-out (BEN3), square PNG at 512 px, machine-readable report
python -m pov_nodes.cli art/*.png --ai ben3 -f ico,sq --base 512 --json
```

Formats: `ico`, `icns`, `png` (Linux hicolor set), `img` (full-resolution
PNG), `sq` (square PNG at `--base`). The files are written by the same code
as the GUI's, so transparency holds at every size, and
non-square images are letterboxed — never stretched. With `--json` the CLI
prints a machine-readable report (`ok_count`, `results[].written`, …) and
exits 0 on success, 1 on partial failure, 2 on bad arguments. Progress and
library notices go to stderr, so stdout stays parseable.

## License

[MIT](LICENSE) — © 2026 Arthur Reboul Salze
