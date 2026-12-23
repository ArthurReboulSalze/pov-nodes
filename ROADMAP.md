# Roadmap

[Back to the README](README.md)

## The idea

Nodes are a good way to think, buried under applications that got too big.
Pov'Nodes goes the other way: few nodes, readable at a glance, each doing one
clear thing.

Two rules follow:

- **Small, fast models run here.** Cut-out, upscaling and the like: a few
  seconds, on an ordinary machine.
- **Big models are someone else's job.** Solid tools already run them, with
  good MCP servers. Pov'Nodes will be their client, not their competitor: a
  "generate" node asks, the result comes back on the canvas, and the rest of
  the chain carries on.

Nothing below is promised for a date.

## Done

- Node canvas, live previews, presets with icons, notes
- Cut-out by colour or AI, resize, AI upscaling, crop
- PNG, JPEG, WebP; Windows, macOS and Linux icons
- MCP server, command line and JSONL engine for agents
- Windows and Linux

## Next: WanGP as a partner

[WanGP](https://github.com/deepbeepmeep/Wan2GP) runs open image, video, music
and speech models on ordinary graphics cards, and has its own MCP server.

- A **connection** node or setting: find a running WanGP, list its models
- **Generate an image** from a text, or from the image on the canvas
- **Generate a video** from a text or an image; video previews on nodes
- **Animated masks**: cut a subject out of a video, frame after frame

## Then: sound

- **Music** and **speech** through WanGP
- Other voice tools that speak MCP, such as VoiceStudio

## Also in mind

- More small nodes: colour, text, compositing two images
- Nodes contributed by others: one Python file each, already possible today
