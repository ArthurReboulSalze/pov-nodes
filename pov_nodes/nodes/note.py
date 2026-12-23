"""Brique Note : un texte posé sur le canevas. Elle ne se relie à rien et
n'est jamais exécutée."""

from ..graph import NodeSpec, Param

SPEC = NodeSpec(
    type="note",
    title="Note",
    help="A text on the canvas, to document a workflow. Not linked to "
         "anything, never run.",
    run=lambda ctx, inputs, params: {},
    params=(Param("text", "text", default="", help="What the note says."),),
    tags=frozenset({"note"}),
    order=95,
)
