"""Chargement, recadrage des bords transparents et mise à l'échelle de l'image."""

import os
import re

import numpy as np
from PIL import Image
from scipy import ndimage

Image.MAX_IMAGE_PIXELS = None

LOAD_FORMATS = ("PNG", "JPEG", "BMP", "WEBP", "TIFF")
LOAD_EXTENSIONS = ("png", "jpg", "jpeg", "bmp", "webp", "tif", "tiff")

RESAMPLE = {
    "lanczos": Image.LANCZOS,
    "bicubic": Image.BICUBIC,
    "bilinear": Image.BILINEAR,
    "nearest": Image.NEAREST,
}


def stem_name(path):
    """Nom de base nettoyé dérivé du fichier (nom d'export par défaut)."""
    stem = os.path.splitext(os.path.basename(path))[0]
    return re.sub(r"[^\w\- ]", "", stem).strip() or "icone"


def load_image(path):
    """Ouvre une image et la convertit en RGBA (canal alpha toujours présent)."""
    img = Image.open(path)
    img.load()
    if img.mode != "RGBA":
        img = img.convert("RGBA")
    return img


def alpha_bounds(img, tolerance=0, ignore_specks=True):
    """Bbox du contenu visible : tout pixel d'alpha > seuil compte.

    tolerance : 0-100. 0 = seuls les pixels 100% transparents sont ignorés,
    100 = presque tout devient « transparent » (recadrage agressif).

    ignore_specks : les composantes minuscules (poussières résiduelles d'un
    détourage) sont exclues, pour que la zone ne s'étende pas à cause d'un
    pixel isolé perdu au coin de l'image.
    """
    threshold = round(tolerance * 255 / 100)
    alpha = np.asarray(img.getchannel("A"))
    mask = alpha > threshold
    if not mask.any():
        return None
    if ignore_specks:
        labeled, n = ndimage.label(mask)
        if n > 1:
            areas = np.bincount(labeled.ravel())
            areas[0] = 0
            # une composante est une « poussière » si elle fait moins de
            # 0,1 % du sujet principal (et jamais moins de 16 pixels)
            min_area = max(16, int(areas.max() / 1000))
            keep = areas >= min_area
            keep[0] = False
            mask = keep[labeled]
            if not mask.any():
                return None
    ys, xs = np.nonzero(mask)
    return int(xs.min()), int(ys.min()), int(xs.max()) + 1, int(ys.max()) + 1


def trim_transparent(img, tolerance=0, padding=0):
    """Recadre les bords transparents. padding = marge conservée en px."""
    bbox = alpha_bounds(img, tolerance)
    if bbox is None:
        return img.copy()
    left, top, right, bottom = bbox
    if padding:
        left = max(0, left - padding)
        top = max(0, top - padding)
        right = min(img.width, right + padding)
        bottom = min(img.height, bottom + padding)
    return img.crop((left, top, right, bottom))


def fit_canvas(img, width, height, mode="ajuster", resample=Image.LANCZOS):
    """Amène l'image dans un canevas `width` × `height` sans la déformer.

    - « ajuster » : l'image entière tient dans le canevas, centrée, le reste
      est transparent.
    - « remplir » : mise à l'échelle pour couvrir le canevas puis recadrage
      centré (le débord est perdu).
    """
    width, height = int(width), int(height)
    if width <= 0 or height <= 0:
        raise ValueError("taille invalide")
    w, h = img.size
    if mode == "remplir":
        scale = max(width / w, height / h)
        new_w = max(width, round(w * scale))
        new_h = max(height, round(h * scale))
        resized = img.resize((new_w, new_h), resample)
        left = (new_w - width) // 2
        top = (new_h - height) // 2
        return resized.crop((left, top, left + width, top + height))
    scale = min(width / w, height / h)
    new_w = max(1, min(width, round(w * scale)))
    new_h = max(1, min(height, round(h * scale)))
    resized = img.resize((new_w, new_h), resample)
    canvas = Image.new("RGBA", (width, height), (0, 0, 0, 0))
    # collage sans masque : les pixels semi-transparents gardent leur
    # couleur et leur alpha tels quels
    canvas.paste(resized, ((width - new_w) // 2, (height - new_h) // 2))
    return canvas


def prepare_base(img, size, mode="ajuster"):
    """Amène l'image à un carré `size` x `size` avant export.

    - « ajuster » : l'image entière tient dans le carré, centrée,
      le reste est transparent (aucune déformation).
    - « remplir » : mise à l'échelle pour couvrir le carré puis
      recadrage centré (le débord est perdu).
    """
    size = int(size)
    if size <= 0:
        raise ValueError("taille invalide")
    w, h = img.size
    if mode == "remplir":
        scale = max(size / w, size / h)
        new_w, new_h = max(1, round(w * scale)), max(1, round(h * scale))
        resized = img.resize((new_w, new_h), Image.LANCZOS)
        left = (new_w - size) // 2
        top = (new_h - size) // 2
        return resized.crop((left, top, left + size, top + size))
    # mode « ajuster »
    scale = min(size / w, size / h)
    new_w, new_h = max(1, round(w * scale)), max(1, round(h * scale))
    resized = img.resize((new_w, new_h), Image.LANCZOS)
    canvas = Image.new("RGBA", (size, size), (0, 0, 0, 0))
    canvas.paste(resized, ((size - new_w) // 2, (size - new_h) // 2), resized)
    return canvas
