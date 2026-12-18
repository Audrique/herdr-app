import json
from pathlib import Path
import subprocess
import sys

root = Path(sys.argv[1])
colors = json.loads(Path(sys.argv[2]).read_text())


def outline(name, mode, span=440):
    # Exclude window chrome and the main mode bar. The selection's top and
    # bottom must be separated by a control height, not just a filled badge.
    find = name.startswith("find-")
    crop = "460x60+300+75" if find else "680x680+300+50"
    stride = int(crop.split("x")[0]) * 3
    raw = subprocess.check_output(["magick", str(root / (name + ".png")), "-crop", crop, "-depth", "8", "rgb:-"])
    rgb = bytes.fromhex(colors[mode].lstrip("#"))
    lines = [raw[i:i+stride] for i in range(0, len(raw), stride)]
    edges = [i for i, line in enumerate(lines) if rgb * span in line]
    assert len(edges) >= 4 and edges[-1] - edges[0] >= 24, (name, edges)
    badge = [line[:75*3] for line in lines] if find else lines
    assert sum(line.count(rgb) >= 25 for line in badge) >= 12, (name, "missing mode badge")
    return edges[0]


top = outline("palette-type", "type")
first = outline("palette-first", "whistle")
second = outline("palette-next", "whistle")
assert top < first < second
assert second < outline("palette-last", "whistle") == outline("palette-end", "whistle")
assert top < outline("palette-top", "whistle") == outline("palette-start", "whistle") < second
assert top == outline("palette-empty", "whistle") == outline("palette-edit", "type")
assert outline("help-filtered", "whistle") == outline("help-first", "whistle") < outline("help-last", "whistle")
assert outline("picker-type", "type") < outline("picker-row", "whistle")
assert outline("picker-empty-type", "type") == outline("picker-empty-normal", "whistle")
outline("confirm-cancel", "whistle", 45)
assert outline("find-type", "type", 200) == outline("find-edit", "type", 200)
outline("find-arrow", "whistle", 16)
menu = subprocess.check_output(["magick", str(root / "pane-menu.png"), "-crop", "75x50+1195+680", "-depth", "8", "rgb:-"])
assert menu.count(bytes.fromhex(colors["whistle"].lstrip("#"))) > 500, "missing menu badge"
print("Popup mode badges, selection outlines and input isolation passed")
