"""Read the pop-up selection separately from its full-width mode footer."""

import json
from pathlib import Path
import subprocess
import sys


def rows(path, crop):
    stride = int(crop.split("x")[0]) * 3
    raw = subprocess.check_output(["magick", str(path), "-crop", crop, "-depth", "8", "rgb:-"])
    return [raw[i:i+stride] for i in range(0, len(raw), stride)]


def above_footer(lines, ink, width, name):
    # The shipped mode bar is 22px high. Its top and bottom padding are
    # solid, while the contrasting text can cover half a narrow dialog.
    # Work up from the bottom so a touching two-pixel outline stays in the body.
    counts = [line.count(ink) for line in lines]
    for end in range(len(counts), 21, -1):
        band = counts[end-22:end]
        if min(band[:4] + band[-4:]) >= width * 0.9 and min(band) >= width * 0.25:
            return lines[:end-22]
    raise AssertionError((name, "missing mode footer"))


def selection(path, crop, ink, width, span):
    lines = above_footer(rows(path, crop), ink, width, path.name)
    edges = [i for i, line in enumerate(lines) if ink * span in line]
    assert len(edges) >= 4 and edges[-1] - edges[0] >= 24, (path.name, edges)
    return edges[0]


if __name__ == "__main__":
    path, colors, side = sys.argv[1:]
    mode = side.removeprefix("peek-") if side.startswith("peek-") else "whistle"
    ink = bytes.fromhex(json.loads(Path(colors).read_text())[mode].removeprefix("#"))
    if side.startswith("peek-"):
        # A centered 80% peek on a 1280x800 client ends at y=720.
        body = above_footer(rows(path, "1000x32+140+688"), ink, 1000, path)
        sys.exit(len(body) < 8)
    body = above_footer(rows(path, "920x710+180+45"), ink, 916, path)
    # The sidebar's selected row and the first switch on Alerts are different
    # widths. Exactly one of the two panes should own the selection outline.
    sidebar = [i for i, line in enumerate(body) if ink * 100 in line[:185*3]]
    controls = [i for i, line in enumerate(body) if ink * 18 in line[190*3:]]
    active, other = (sidebar, controls) if side == "sidebar" else (controls, sidebar)
    sys.exit(not active or active[-1] - active[0] < 14 or bool(other))
