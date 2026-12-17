#!/usr/bin/env python3
"""Generate crates/dnafx/catalog.json from the official editor's effect tables.

Usage: tools/gen-catalog.py "/path/to/DNAfx GiT.app" > crates/dnafx/catalog.json

Only facts are kept (effect names, parameter names, ranges, units, slot
positions), in this project's own schema.
"""
import json
import sys
from pathlib import Path

BLOCKS = ["FX/COMP", "DS/OD", "AMP", "CAB", "NS GATE", "EQ", "MOD", "DELAY", "REVERB"]
SLOTS = [4, 3, 6, 5, 3, 9, 7, 7, 4]  # u16 parameter slots per block on the wire


def param(q, slot):
    p = {"name": q["typeName"], "slot": slot}
    if "item" in q:
        p["options"] = q["item"]
        p["min"], p["max"] = 0, len(q["item"]) - 1
    else:
        p["min"], p["max"] = int(q["minValue"]), int(q["maxValue"])
    if "unit" in q:
        p["unit"] = q["unit"].lower() if q["unit"] == "HZ" else q["unit"]
    if "per_unit" in q:
        p["step"] = float(q["per_unit"])
    if "control" in q:
        p["syncs"] = q["control"]
    return p


def params(qs, block, slot_names):
    out = []
    for i, q in enumerate(qs):
        slot = int(q.get("parmaIndex", i))
        assert slot < SLOTS[BLOCKS.index(block)], (block, q)
        if q["typeName"] not in slot_names[slot]:
            print(f"note: {block} {q['typeName']} at slot {slot}, not in the editor's slot hints", file=sys.stderr)
        out.append(param(q, slot))
    return out


def main(app):
    res = Path(app) / "Contents/Resources"
    table = json.loads((res / "preset.json").read_text())
    slots = json.loads((res / "effects.json").read_text())
    blocks = []
    for block in BLOCKS:
        slot_names = [s["names"] for s in slots[block]]
        src = table[block]
        if isinstance(src, list):
            shared = params(src[1:], block, slot_names)
            effects = [(n, shared) for n in src[0]]
        else:
            effects = [(n, params(qs, block, slot_names)) for n, qs in src.items()]
        blocks.append({
            "name": block,
            "slots": SLOTS[BLOCKS.index(block)],
            "effects": [
                {"id": i, "name": n.split(":", 1)[1].strip(), "params": ps}
                for i, (n, ps) in enumerate(effects)
            ],
        })
    json.dump({"blocks": blocks}, sys.stdout, indent=1)
    print()


main(sys.argv[1])
