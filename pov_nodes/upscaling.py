"""Agrandissement par IA : modèles ONNX exécutés par onnxruntime, sans PyTorch.

Les modèles sont des fichiers .onnx rangés dans un dossier de l'utilisateur
(`~/.pov-nodes/upscalers`, ou celui de la variable POV_NODES_UPSCALERS). On les
obtient à partir des fichiers .pth / .safetensors habituels avec
`tools/convert_upscaler.py`. Aucun n'est fourni : leurs licences diffèrent.
"""

import json
import os
import threading

import numpy as np
from PIL import Image
from scipy import ndimage

# modèles proposés d'office : ceux qui tournent vite partout une fois convertis
KNOWN = ("4x-ClearRealityV1", "RealESRGAN_x4", "RealESRGAN_x2plus",
         "4x-UltraSharp", "4x_foolhardy_Remacri", "4x-AnimeSharp",
         "4xNomosWebPhoto_RealPLKSR")
DEFAULT = KNOWN[0]

TILE = 256          # côté d'un carreau, en pixels de l'image de départ
OVERLAP = 16        # débord calculé autour du carreau, puis jeté
MAX_PIXELS = 1 << 28

_sessions = {}
_lock = threading.Lock()


def folder():
    return os.environ.get("POV_NODES_UPSCALERS") or os.path.join(
        os.path.expanduser("~"), ".pov-nodes", "upscalers")


def available():
    """Modèles installés : ceux proposés d'office d'abord, dans leur ordre."""
    try:
        found = {f[:-5] for f in os.listdir(folder())
                 if f.lower().endswith(".onnx")}
    except OSError:
        found = set()
    return [m for m in KNOWN if m in found] + sorted(found - set(KNOWN))


class MissingModel(ValueError):
    pass


def _path(model):
    if os.path.basename(model) != model or model not in available():
        raise MissingModel(f"modèle d'agrandissement « {model} » absent de "
                           f"{folder()} (voir tools/convert_upscaler.py)")
    return os.path.join(folder(), model + ".onnx")


class _Model:
    def __init__(self, path, gpu):
        import onnxruntime as ort

        options = ort.SessionOptions()
        options.log_severity_level = 3
        if gpu:     # exigé par DirectML
            options.enable_mem_pattern = False
            options.execution_mode = ort.ExecutionMode.ORT_SEQUENTIAL
        self.session = ort.InferenceSession(path, options, providers=[
            "DmlExecutionProvider" if gpu else "CPUExecutionProvider"])
        self.input = self.session.get_inputs()[0].name
        meta = self.session.get_modelmeta().custom_metadata_map.get("pov_nodes")
        meta = json.loads(meta) if meta else {}
        self.multiple = int(meta.get("multiple", 1))
        self.scale = int(meta["scale"]) if "scale" in meta else self._measure()

    def _measure(self):
        side = 64
        return self(np.zeros((side, side, 3), "float32")).shape[0] // side

    def __call__(self, rgb):
        x = rgb.transpose(2, 0, 1)[None].astype("float32")
        return self.session.run(None, {self.input: x})[0][0].transpose(1, 2, 0)


def _load(model, gpu, say):
    """Modèle prêt à servir ; le GPU est abandonné s'il refuse le modèle."""
    path = _path(model)
    stamp = os.stat(path).st_mtime_ns
    if gpu:
        import onnxruntime as ort

        gpu = "DmlExecutionProvider" in ort.get_available_providers()
    key = (path, stamp, gpu)
    if key not in _sessions:
        # un seul modèle gardé : ils pèsent lourd une fois chargés
        _sessions.clear()
        try:
            _sessions[key] = _Model(path, gpu)
        except Exception as exc:
            if not gpu:
                raise
            say(f"GPU indisponible ({type(exc).__name__}) — repli CPU")
            key = (path, stamp, False)
            _sessions[key] = _Model(path, False)
    return _sessions[key]


def _tiles(length):
    return [(a, min(a + TILE, length)) for a in range(0, length, TILE)]


def _pass(net, rgb, step):
    """Un passage du modèle, carreau par carreau, sans couture visible."""
    h, w = rgb.shape[:2]
    s, m = net.scale, net.multiple
    # bord en miroir : le modèle voit de la matière au-delà de l'image, et le
    # carreau du bout garde des dimensions acceptées par le modèle
    pad = OVERLAP
    big = np.pad(rgb, ((pad, pad + TILE), (pad, pad + TILE), (0, 0)),
                 mode="symmetric")
    out = np.empty((h * s, w * s, 3), "uint8")
    for y0, y1 in _tiles(h):
        for x0, x1 in _tiles(w):
            step()
            th = -(-(y1 - y0 + 2 * pad) // m) * m
            tw = -(-(x1 - x0 + 2 * pad) // m) * m
            tile = big[y0:y0 + th, x0:x0 + tw]
            up = net(tile.astype("float32") / 255)
            cut = up[pad * s:(pad + y1 - y0) * s, pad * s:(pad + x1 - x0) * s]
            out[y0 * s:y1 * s, x0 * s:x1 * s] = \
                np.clip(cut * 255 + .5, 0, 255).astype("uint8")
    return out


def _bleed(rgb, alpha):
    """Prolonge les couleurs du sujet sous les zones transparentes : sans
    cela le modèle ferait un liseré avec ce qui s'y cache."""
    solid = alpha > 0
    if solid.all() or not solid.any():
        return rgb
    index = ndimage.distance_transform_edt(~solid, return_distances=False,
                                           return_indices=True)
    return rgb[tuple(index)]


def passes_for(factor, scale):
    """Nombre de passages pour atteindre au moins `factor`."""
    count, reached = 0, 1
    while reached < factor - 1e-6:
        reached *= scale
        count += 1
    return count


def upscale(img, width, height, model, gpu=True, progress=None, cancelled=None):
    """Image agrandie à width × height (les proportions sont celles que
    l'appelant a choisies). Le modèle dépasse la cible, puis l'image est
    ramenée à la taille exacte."""
    say = progress or (lambda text: None)
    with _lock:
        net = _load(model, gpu, say)
        rgba = np.asarray(img.convert("RGBA"))
        rgb, alpha = rgba[..., :3], rgba[..., 3]
        count = passes_for(max(width / img.width, height / img.height), net.scale)
        reached = net.scale ** count
        if img.width * img.height * reached ** 2 > MAX_PIXELS:
            raise ValueError("agrandissement trop grand pour ce modèle : "
                             f"{img.width * reached}×{img.height * reached} px "
                             "à calculer")
        opaque = alpha.min() == 255
        layers = [rgb if opaque else _bleed(rgb, alpha)]
        if not opaque:
            layers.append(np.repeat(alpha[..., None], 3, axis=2))
        todo = len(layers) * sum(
            len(_tiles(img.height * net.scale ** i)) *
            len(_tiles(img.width * net.scale ** i)) for i in range(count))
        done = 0

        def step():
            nonlocal done
            if cancelled is not None and cancelled():
                from .executor import Cancelled

                raise Cancelled()
            done += 1
            say(f"Agrandissement {done}/{todo}")

        def run(layer, net):
            for _ in range(count):
                layer = _pass(net, layer, step)
            return layer

        try:
            layers = [run(layer, net) for layer in layers]
        except Exception as exc:
            from .executor import Cancelled

            used_gpu = "DmlExecutionProvider" in net.session.get_providers()
            if isinstance(exc, Cancelled) or not used_gpu:
                raise
            # mémoire vidéo insuffisante, pilote… : tout refaire au processeur
            say(f"GPU indisponible ({type(exc).__name__}) — repli CPU")
            _sessions.clear()
            net, done = _load(model, False, say), 0
            layers = [run(layer, net) for layer in layers]
        out = Image.fromarray(layers[0], "RGB").convert("RGBA")
        if not opaque:
            out.putalpha(Image.fromarray(layers[1]).convert("L"))
    if out.size != (width, height):
        out = out.resize((width, height), Image.LANCZOS)
    return out
