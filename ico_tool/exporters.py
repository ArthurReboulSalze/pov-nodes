"""Exports : ICO multi-tailles (Windows), ICNS (macOS), set PNG hicolor (Linux)."""

import io
import os
import struct

from PIL import Image

from .processing import prepare_base

ICO_SIZES = [16, 24, 32, 48, 64, 128, 256]
ICNS_SIZES = [16, 32, 64, 128, 256, 512]
HICOLOR_SIZES = [16, 22, 24, 32, 36, 48, 64, 72, 96, 128, 192, 256, 512]

# tailles conventionnelles embarquées dans un .ico


def _letterbox(img, size):
    """Canevas size×size : l'image tient dedans, centrée, proportions
    préservées (une icône ne doit jamais être déformée)."""
    scale = min(size / img.width, size / img.height)
    w = max(1, round(img.width * scale))
    h = max(1, round(img.height * scale))
    small = img.resize((w, h), Image.LANCZOS)
    canvas = Image.new("RGBA", (size, size), (0, 0, 0, 0))
    canvas.paste(small, ((size - w) // 2, (size - h) // 2))
    return canvas


def _dib_entry(img):
    """Entrée DIB 32 bits : BITMAPINFOHEADER (40 o, hauteur doublée), XOR
    BGRA rangées du bas vers le haut, masque AND 1 bpp (bit à 1 si alpha 0,
    rangées alignées sur 4 octets). Le shell Windows respecte l'alpha sur
    ces entrées, contrairement aux PNG embarqués de Pillow (< 256 px)."""
    w, h = img.size
    px = img.load()
    xor = bytearray(w * h * 4)
    i = 0
    for y in range(h - 1, -1, -1):
        for x in range(w):
            r, g, b, a = px[x, y][:4]
            xor[i:i + 4] = bytes((b, g, r, a))
            i += 4
    row = (w + 31) // 32 * 4
    mask = bytearray(row * h)
    for y in range(h):
        src_y = h - 1 - y
        base = y * row
        for x in range(w):
            if px[x, src_y][3] == 0:
                mask[base + x // 8] |= 0x80 >> (x % 8)
    head = struct.pack("<IiiHHII", 40, w, h * 2, 1, 32, 0, len(xor) + len(mask))
    return head + bytes(16) + bytes(xor) + bytes(mask)


def ico_sizes(img, base_size=256, mode="ajuster"):
    """Tailles d'un .ico pour cette image -> (écrites, écartées).

    Pas d'agrandissement : une taille plus grande que la source est écartée
    (même règle que l'écrivain Rust de l'interface). En « remplir » c'est le
    petit côté qui compte, puisque c'est lui qui doit couvrir le carré."""
    limit = min(img.size) if mode == "remplir" else max(img.size)
    wanted = [s for s in ICO_SIZES if s <= base_size]
    return ([s for s in wanted if s <= limit],
            [s for s in wanted if s > limit])


def _square(img, size, mode):
    """Carré d'icône : « ajuster » (bandes transparentes) ou « remplir »
    (recadrage centré)."""
    if mode == "remplir":
        return prepare_base(img, size, "remplir")
    return _letterbox(img, size)


def export_ico(trimmed, path, base_size=256, mode="ajuster"):
    """Un seul .ico, toutes les tailles <= base_size (max 256) et <= à la
    source, transparence garantie : toutes les entrées sont des DIB 32 bits
    + masque AND. Le PNG embarqué à 256 (convention Pillow/Microsoft) n'est
    pas lu par tous les extracteurs — le shell peut alors croire l'icône
    limitée à 128 px."""
    sizes, _ = ico_sizes(trimmed, base_size, mode)
    if not sizes:
        raise ValueError("aucune taille valide pour l'ICO")
    frames = [(s, _dib_entry(_square(trimmed, s, mode))) for s in sizes]
    out = io.BytesIO()
    out.write(b"\x00\x00\x01\x00")  # ICONDIR : reserved, type 1
    out.write(struct.pack("<H", len(frames)))
    offset = 6 + 16 * len(frames)
    for s, data in frames:
        out.write(bytes((s % 256, s % 256, 0, 0)))
        out.write(struct.pack("<HHII", 1, 32, len(data), offset))
        offset += len(data)
    for _, data in frames:
        out.write(data)
    with open(path, "wb") as f:
        f.write(out.getvalue())
    return [path]


def export_icns(trimmed, path, base_size=512, mode="ajuster"):
    """Un seul .icns ; chaque taille est pré-rendue en LANCZOS et fournie
    au plugin Pillow (qui sinon redimensionne avec sa valeur par défaut)."""
    sizes = [s for s in ICNS_SIZES if s <= base_size]
    if not sizes:
        raise ValueError("aucune taille valide pour l'ICNS")
    frames = [prepare_base(trimmed, s, mode) for s in sizes]
    main = frames[-1]  # la plus grande
    main.save(path, format="ICNS", append_images=frames)
    return [path]


def export_png_set(trimmed, dest_dir, name, base_size=256, mode="ajuster"):
    """Arborescence freedesktop : <dest>/<name>/hicolor/<s>x<s>/apps/<name>.png"""
    sizes = [s for s in HICOLOR_SIZES if s <= base_size]
    if not sizes:
        raise ValueError("aucune taille valide pour le set PNG")
    written = []
    for s in sizes:
        folder = os.path.join(dest_dir, name, "hicolor", f"{s}x{s}", "apps")
        os.makedirs(folder, exist_ok=True)
        path = os.path.join(folder, f"{name}.png")
        prepare_base(trimmed, s, mode).save(path, format="PNG")
        written.append(path)
    return written


def export_all(trimmed, dest_dir, name, base_size, mode, formats):
    """formats : sous-ensemble de {'ico', 'icns', 'png'}. Retourne (écrits, messages)."""
    written, messages = [], []
    os.makedirs(dest_dir, exist_ok=True)
    if "ico" in formats:
        paths = export_ico(trimmed, os.path.join(dest_dir, f"{name}.ico"), base_size, mode)
        written += paths
        messages.append(f"ICO : {os.path.basename(paths[0])} (16→{min(base_size, 256)} px)")
    if "icns" in formats:
        paths = export_icns(trimmed, os.path.join(dest_dir, f"{name}.icns"), base_size, mode)
        written += paths
        messages.append(f"ICNS : {os.path.basename(paths[0])}")
    if "png" in formats:
        paths = export_png_set(trimmed, dest_dir, name, base_size, mode)
        written += paths
        sizes = [s for s in HICOLOR_SIZES if s <= base_size]
        messages.append(f"Set PNG : {len(paths)} fichiers hicolor ({sizes[0]}→{sizes[-1]} px)")
    return written, messages
