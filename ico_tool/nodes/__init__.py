"""Catalogue des briques.

Chaque module de ce paquet déclare une brique dans une variable `SPEC` (ou
plusieurs dans `SPECS`). Ajouter une brique = ajouter un fichier ici : elle
apparaît d'elle-même dans le catalogue, donc dans le CLI, le serveur et
l'interface. Les modules dont le nom commence par « _ » sont ignorés.
"""

import importlib
import pkgutil

from ..graph import Registry

REGISTRY = Registry()

for _info in sorted(pkgutil.iter_modules(__path__), key=lambda m: m.name):
    if _info.name.startswith("_"):
        continue
    _module = importlib.import_module(f"{__name__}.{_info.name}")
    _specs = getattr(_module, "SPECS", None)
    if _specs is None and hasattr(_module, "SPEC"):
        _specs = [_module.SPEC]
    for _spec in _specs or ():
        REGISTRY.register(_spec)
