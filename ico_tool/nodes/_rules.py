"""Règles de validation partagées par plusieurs briques."""

from ..graph import warning
from .resize import reduces


def matte_after_downscale(node, graph):
    """Détourer une image déjà réduite donne un contour moins précis."""
    if any(reduces(n) for n in graph.upstream(node.id)):
        yield warning("matte_after_downscale",
                      "détourage placé après une réduction : le contour sera "
                      "plus précis en détourant d'abord")
