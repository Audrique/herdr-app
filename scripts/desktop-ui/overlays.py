import json
from pathlib import Path
import sys

from dialog_pixels import above_footer, rows, selection

root = Path(sys.argv[1])
colors = json.loads(Path(sys.argv[2]).read_text())


def outline(name, mode, span=440):
    # Keep both the selected row and footer, excluding the main mode bar.
    find = name.startswith("find-")
    crop = "460x85+300+75" if find else "680x690+300+50"
    rgb = bytes.fromhex(colors[mode].lstrip("#"))
    width = 450 if find else 380 if name.startswith("confirm") else 580
    return selection(root / (name + ".png"), crop, rgb, width, span)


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
menu = rows(root / "pane-menu.png", "490x550+790+220")
above_footer(menu, bytes.fromhex(colors["whistle"].lstrip("#")), 460, "pane-menu")
print("Popup mode footers, selection outlines and input isolation passed")
