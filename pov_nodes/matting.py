"""Détourage : fond uni (couleur + tolérance + érosion) et extraction IA (rembg)."""

import threading

import numpy as np
from PIL import Image
from scipy import ndimage

# ---------------------------------------------------------------------------
# Conversion espace couleur : distance Lab (delta-E) entre le pixel et la
# couleur de fond choisie. Plus perceptuel qu'une distance RGB naïve : une
# tolérance se comporte à peu près pareil sur un fond noir, blanc ou rose.
# ---------------------------------------------------------------------------


def _rgb_to_lab(rgb):
    """rgb : tableau float 0-1 de forme (..., 3) sRGB -> Lab (D65)."""
    lin = np.where(rgb <= 0.04045, rgb / 12.92, ((rgb + 0.055) / 1.055) ** 2.4)
    m = np.array(
        [
            [0.4124564, 0.3575761, 0.1804375],
            [0.2126729, 0.7151522, 0.0721750],
            [0.0193339, 0.1191920, 0.9503041],
        ]
    )
    xyz = lin @ m.T
    xyz /= np.array([0.95047, 1.0, 1.08883])
    eps, kappa = 216 / 24389, 24389 / 27
    fx = np.where(xyz > eps, np.cbrt(xyz), (kappa * xyz + 16) / 116)
    l_star = 116 * fx[..., 1] - 16
    a_star = 500 * (fx[..., 0] - fx[..., 1])
    b_star = 200 * (fx[..., 1] - fx[..., 2])
    return np.stack([l_star, a_star, b_star], axis=-1)


def tolerance_to_delta_e(tolerance):
    """Tolérance UI 0-100 -> seuil delta-E (échelle légèrement non linéaire :
    les petites valeurs restent prudentes, les grandes deviennent agressives)."""
    t = max(0.0, min(100.0, float(tolerance)))
    return 100.0 * (t / 100.0) ** 1.3


def detect_bg_color(img):
    """Couleur dominante de la bande de bordure de l'image (auto-détection).

    Les pixels transparents sont ignorés. Retourne (r, g, b) ou None si tout
    le bord est déjà transparent."""
    w, h = img.size
    band = max(2, round(min(w, h) * 0.02))
    strips = [img.crop((0, 0, w, band)), img.crop((0, h - band, w, h)),
              img.crop((0, 0, band, h)), img.crop((w - band, 0, w, h))]
    pixels = np.concatenate(
        [np.asarray(s, dtype=np.uint8).reshape(-1, 4) for s in strips]
    )
    opaque = pixels[pixels[:, 3] >= 128]
    if opaque.size == 0:
        return None
    rgb = opaque[:, :3]
    colors, counts = np.unique(rgb, axis=0, return_counts=True)
    return tuple(int(c) for c in colors[counts.argmax()])


def remove_solid_background(img, color, tolerance=25, erode_px=0, feather_px=1):
    """Rend transparent le fond uni de couleur `color`.

    1. distance Lab au fond ; match si delta-E <= seuil(tolerance)
    2. seules les zones de couleur fond *connectées au bord* deviennent
       transparentes (scipy.ndimage.label) -> une couleur similaire à
       l'intérieur du sujet est préservée
    3. erode_px : dilate la zone de fond pour « rentrer dans l'objet » et
       effacer le liseré de contour
    4. feather_px : adoucit la transition alpha (contour net mais pas crénelé)
    """
    if img.mode != "RGBA":
        img = img.convert("RGBA")
    rgb = np.asarray(img.convert("RGB"), dtype=np.float64) / 255.0
    lab = _rgb_to_lab(rgb)
    ref = np.array(color, dtype=np.float64) / 255.0
    ref_lab = _rgb_to_lab(ref.reshape(1, 1, 3))[0, 0]
    dist = np.sqrt(((lab - ref_lab) ** 2).sum(axis=-1))
    match = dist <= tolerance_to_delta_e(tolerance)

    # les pixels déjà transparents font partie du fond
    alpha0 = np.asarray(img.getchannel("A")) == 0
    match |= alpha0
    if not match.any():
        return img.copy()

    labeled, _ = ndimage.label(match)
    border = np.concatenate(
        [labeled[0, :], labeled[-1, :], labeled[:, 0], labeled[:, -1]]
    )
    border_labels = np.unique(border[border > 0])
    if border_labels.size == 0:
        return img.copy()
    bg = np.isin(labeled, border_labels)

    if erode_px > 0:
        bg = ndimage.binary_dilation(bg, iterations=int(erode_px))

    obj_alpha = (~bg).astype(np.float64) * 255.0
    if feather_px > 0:
        obj_alpha = ndimage.gaussian_filter(obj_alpha, sigma=float(feather_px))
    orig_alpha = np.asarray(img.getchannel("A"), dtype=np.float64)
    final_alpha = np.clip(np.minimum(obj_alpha, orig_alpha), 0, 255).astype(np.uint8)

    out = img.copy()
    out.putalpha(Image.fromarray(final_alpha, mode="L"))
    return out


# ---------------------------------------------------------------------------
# Extraction IA via rembg (onnxruntime, sans PyTorch). Le premier appel d'un
# modèle télécharge ses poids (~40-800 Mo selon le modèle) dans le cache
# utilisateur ; les sessions sont réutilisées d'un appel à l'autre.
# ---------------------------------------------------------------------------

REMBG_MODELS = [
    ("ben3", "BEN3 (recommandé)"),
    ("birefnet-general", "BiRefNet général"),
    ("isnet-general-use", "ISNet général"),
    ("u2net", "U2-Net (léger)"),
]
OPTIONAL_BACKENDS = [("inspyrenet", "InSPyReNet (transparent-background)")]

_sessions = {}
_lock = threading.Lock()


def shield_stdout():
    """Redirige le handle Win32 STD_OUTPUT_HANDLE vers stderr AVANT tout
    chargement natif : onnxruntime (DirectML) écrit sa bannière d'erreur via
    GetStdHandle et polluerait autrement le canal stdout du serveur/CLI."""
    try:
        import ctypes

        k32 = ctypes.windll.kernel32
        err = k32.GetStdHandle(-12)          # STD_ERROR_HANDLE
        k32.SetStdHandle(-11, err)           # STD_OUTPUT_HANDLE = stderr
    except Exception:
        pass


def ai_backends():
    """Liste (id, libellé) des modèles réellement disponibles."""
    out = []
    try:
        import rembg  # noqa: F401

        out.extend(REMBG_MODELS)
    except ImportError:
        pass
    try:
        import transparent_background  # noqa: F401

        out.extend(OPTIONAL_BACKENDS)
    except ImportError:
        pass
    return out


def ai_extract(img, model, progress_cb=None, use_gpu=False):
    """Extrait le sujet de l'image via un modèle IA. Bloquant : à appeler
    hors de l'interface (thread). progress_cb(texte, phase) signale l'étape.

    use_gpu : tente l'accélération DirectML (onnxruntime-directml requis) ;
    en cas d'échec d'initialisation, repli CPU annoncé par progress_cb."""
    with _lock:
        if model == "inspyrenet":
            from transparent_background import Remover

            remover = Remover()
            result = remover.process(img, type="rgba")
            return result.convert("RGBA") if result.mode != "RGBA" else result

        from rembg import new_session, remove

        providers = None
        if use_gpu:
            try:
                import onnxruntime as ort

                if "DmlExecutionProvider" in ort.get_available_providers():
                    # accélération GPU (DirectML) sans installation CUDA ;
                    # certaines combinaisons modèle/pilote échouent à
                    # l'initialisation : repli CPU annoncé ci-dessous
                    providers = ["DmlExecutionProvider", "CPUExecutionProvider"]
            except ImportError:
                pass

        key = (model, bool(providers))
        session = _sessions.get(key)
        if session is None:
            if progress_cb:
                progress_cb(f"Téléchargement du modèle « {model} » (première utilisation)…",
                            phase="download")
            try:
                session = new_session(model, providers=providers) if providers                     else new_session(model)
            except Exception as exc:
                if not providers:
                    raise
                if progress_cb:
                    progress_cb(f"GPU indisponible ({exc}) — repli CPU",
                                phase="run")
                session = new_session(model)
            _sessions[key] = session
        if progress_cb:
            progress_cb("Extraction en cours…", phase="run")
        result = remove(img, session=session)
        return result.convert("RGBA") if result.mode != "RGBA" else result
