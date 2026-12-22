#!/bin/sh
# Lance Pov'Nodes : binaire à la racine (paquet release) ou build local.
cd "$(dirname "$0")" || exit 1
if [ -x ./pov-nodes ]; then
    exec ./pov-nodes
fi
exec ./pov-nodes-rs/target/release/pov-nodes
