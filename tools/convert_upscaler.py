"""Convert upscale models (.pth, .pt, .safetensors) to the ONNX files that
Pov'Nodes runs.

    python tools/convert_upscaler.py MODEL [MODEL...] [-o FOLDER]

Pov'Nodes itself needs neither PyTorch nor this script. Run it with a Python
that has `torch`, `spandrel` and `onnx`; a ComfyUI environment usually does.
Default folder: the one where Pov'Nodes looks for upscale models.

Architectures that run well once converted: ESRGAN / Real-ESRGAN, SPAN,
Compact, PLKSR. Transformers (DAT, SwinIR, OmniSR...) are refused: they do not
accept every image size once exported, and are far too slow without CUDA.
"""

import argparse
import json
import os
import sys

REFUSED = ("DAT", "SwinIR", "Swin2SR", "HAT", "OmniSR", "GRL", "ATD", "SRFormer",
           "DRCT", "CRAFT", "RGT", "MoSR")


def default_folder():
    return os.environ.get("POV_NODES_UPSCALERS") or os.path.join(
        os.path.expanduser("~"), ".pov-nodes", "upscalers")


def convert(path, folder):
    import torch
    from spandrel import ImageModelDescriptor, ModelLoader

    model = ModelLoader(device="cpu").load_from_file(path)
    if not isinstance(model, ImageModelDescriptor):
        raise ValueError("not a plain image model")
    arch = model.architecture.id
    if any(arch.lower().startswith(r.lower()) for r in REFUSED):
        raise ValueError(f"{arch}: architecture not supported once converted")
    if model.input_channels != 3 or model.output_channels != 3:
        raise ValueError("RGB models only")
    net = model.model.eval().float()
    if arch == "SPAN":      # fold the training branches first
        net(torch.zeros(1, 3, 16, 16))
    multiple = max(1, model.size_requirements.multiple_of or 1)
    name = os.path.splitext(os.path.basename(path))[0]
    out = os.path.join(folder, name + ".onnx")
    side = 64 // multiple * multiple
    sample = torch.rand(1, 3, side, side)
    axes = {2: "height", 3: "width"}
    tmp = out + ".tmp"
    with torch.no_grad():
        torch.onnx.export(net, sample, tmp, input_names=["image"],
                          output_names=["upscaled"], opset_version=17,
                          dynamic_axes={"image": axes, "upscaled": axes},
                          dynamo=False)
    import onnx
    proto = onnx.load(tmp)
    onnx.checker.check_model(proto)
    # read back by Pov'Nodes (see pov_nodes/upscaling.py)
    onnx.helper.set_model_props(proto, {"pov_nodes": json.dumps({
        "scale": model.scale, "multiple": multiple, "architecture": arch})})
    onnx.save(proto, tmp)
    os.replace(tmp, out)
    return out, arch, model.scale


def main():
    ap = argparse.ArgumentParser(description=__doc__,
                                 formatter_class=argparse.RawDescriptionHelpFormatter)
    ap.add_argument("models", nargs="+")
    ap.add_argument("-o", "--out", default=default_folder())
    args = ap.parse_args()
    os.makedirs(args.out, exist_ok=True)
    failed = 0
    for path in args.models:
        try:
            out, arch, scale = convert(path, args.out)
            print(f"ok      {os.path.basename(out)}  ({arch}, x{scale}, "
                  f"{os.path.getsize(out) / 1e6:.0f} MB)", flush=True)
        except Exception as exc:
            failed += 1
            print(f"refused {os.path.basename(path)}: {exc}", file=sys.stderr, flush=True)
    return 1 if failed else 0


if __name__ == "__main__":
    sys.exit(main())
