> **🤖 AI agent? Start with [AGENTS.md](AGENTS.md)**: what Pov'Nodes does, how to drive it in one minute (MCP, CLI, JSONL), and everything it can do today.

<div align="center">

<img src="assets/icon.png" alt="Pov'Nodes" width="150">

# Pov'Nodes

**Image nodes, made simple.**

![platform](https://img.shields.io/badge/platform-Windows%20%7C%20Linux-blue)
![python](https://img.shields.io/badge/Python-3.10%2B-informational)
![rust](https://img.shields.io/badge/Rust-1.95-informational)
![license](https://img.shields.io/badge/license-MIT-green)

[User guide](docs/GUIDE.md) · [For AI agents](AGENTS.md) · [Roadmap](ROADMAP.md) · [Download](https://github.com/ArthurReboulSalze/pov-nodes/releases/latest)

</div>

![The node canvas: one picture cut out as an icon, and enlarged four times with AI](assets/screenshot-workflow.png)

Node editors are powerful, and usually a maze. Pov'Nodes keeps the good part,
a few blocks you link together, and drops the rest: drop an image, link two or
three nodes, see the result at every step, press **Run**.

- **Cut out** a background, by colour or with AI
- **Resize**, or enlarge with AI upscalers (Real-ESRGAN, UltraSharp…)
- **Crop**, by hand or to the subject
- **Save** as PNG, JPEG or WebP, or as real icons for Windows, macOS and Linux
- **Presets** you make yourself, **notes** on the canvas, **batches** of images
- **Everything runs on your machine.** No account, nothing uploaded

And anything you can do with the mouse, an AI agent can do too: the app ships
with an MCP server and a command line that use the very same workflows.

## Get it

**Windows**: download `pov-nodes-windows.zip` from the
[latest release](https://github.com/ArthurReboulSalze/pov-nodes/releases/latest),
unzip it, run `Lancer PovNodes.bat`.

**Linux** (x86-64): download `pov-nodes-linux.tar.gz`, then

```sh
tar xzf pov-nodes-linux.tar.gz && ./pov-nodes/lancer-pov-nodes.sh
```

Python 3.10 or newer is needed. On first launch the app offers to install what
it is missing, in one click. More in the [user guide](docs/GUIDE.md).

## Where it is going

Small, fast models run inside Pov'Nodes. For the big ones, it will drive tools
that already do them well through MCP, starting with
[WanGP](https://github.com/deepbeepmeep/Wan2GP) for images, video and sound,
instead of rebuilding them. See the [roadmap](ROADMAP.md).

<sub>[MIT](LICENSE) — © 2026 Arthur Reboul Salze. Formerly Pov'Icon.</sub>
