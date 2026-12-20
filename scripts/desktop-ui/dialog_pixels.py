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
    # A two-pixel outline also has wide horizontal runs. The footer has
    # a continuous band of background even underneath its contrasting text.
    consecutive = 0
    start = None
    for i, line in enumerate(lines):
        consecutive = consecutive + 1 if line.count(ink) >= width * 0.6 else 0
        if consecutive == 15:
            start = i - 14
    assert start is not None, (name, "missing mode footer")
    return lines[:start]


def selection(path, crop, ink, width, span):
    lines = above_footer(rows(path, crop), ink, width, path.name)
    edges = [i for i, line in enumerate(lines) if ink * span in line]
    assert len(edges) >= 4 and edges[-1] - edges[0] >= 24, (path.name, edges)
    return edges[0]


if __name__ == "__main__":
    path, colors, side = sys.argv[1:]
    ink = bytes.fromhex(json.loads(Path(colors).read_text())["whistle"].removeprefix("#"))
    body = above_footer(rows(path, "920x710+180+45"), ink, 916, path)
    # The sidebar's selected row and the first switch on Alerts are different
    # widths. Exactly one of the two panes should own the selection outline.
    sidebar = [i for i, line in enumerate(body) if ink * 100 in line[:185*3]]
    controls = [i for i, line in enumerate(body) if ink * 18 in line[190*3:]]
    active, other = (sidebar, controls) if side == "sidebar" else (controls, sidebar)
    sys.exit(not active or active[-1] - active[0] < 14 or bool(other))
