# Read RGB bytes using ImageMagick; find and verify all four sides independently.
# Middle scan lines avoid the native corner radius and top/bottom chrome.
import json
from pathlib import Path
import subprocess
import sys

root = Path(sys.argv[1])
width, height = 1280, 800
colors = json.loads(Path(sys.argv[2]).read_text())
type_color = bytes.fromhex(colors["type"].removeprefix("#"))
whistle_color = bytes.fromhex(colors["whistle"].removeprefix("#"))
resize_color = bytes.fromhex(colors["resize"].removeprefix("#"))


def pixels(name):
    rgb = subprocess.check_output(["magick", str(root / (name + ".png")), "-depth", "8", "rgb:-"])
    assert len(rgb) == width * height * 3, name

    def pixel(x, y):
        start = (y * width + x) * 3
        return rgb[start : start + 3]

    return pixel


def edges(name, color, stroke=2):
    pixel = pixels(name)

    def matches(x, y):
        return pixel(x, y) == color

    xs = [x for x in range(width) if matches(x, height // 2)]
    if not xs:
        return None
    a, b = xs[0], xs[-1]
    assert xs == [*range(a, a + stroke), *range(b + 1 - stroke, b + 1)] and b - a > 300, (name, xs)
    ys = [y for y in range(40, height - 23) if matches((a + b) // 2, y)]
    assert len(ys) == stroke * 2, (name, ys)
    assert ys == [*range(ys[0], ys[0] + stroke), *range(ys[-1] + 1 - stroke, ys[-1] + 1)], (name, ys)
    for x in range(a + 20, b - 20):
        assert all(matches(x, y) for y in ys), (name, x, ys)
    for y in range(ys[0] + 20, ys[-1] - 20):
        assert all(matches(x, y) for x in xs), (name, xs, y)
    print(name, "full outline at", a, ys[0], b, ys[-1])
    return a, ys[0], b, ys[-1]


if (root / "empty-type.png").exists():
    empty = edges("empty-type", type_color)
    assert empty and empty == edges("empty-whistle", whistle_color)
    assert edges("first-pane", whistle_color)
    sys.exit(0)

left = edges("01-type-left", type_color)
right = edges("03-whistle-right", whistle_color)
assert left and right and left[2] < right[0]
assert left == edges("02-whistle-left", whistle_color)
assert left == edges("pane-skipped", bytes.fromhex("c6a0f6"))
assert edges("pane-skipped", whistle_color) is None
assert left == edges("pane-visual", bytes.fromhex("c6a0f6"))
assert right == edges("pane-visual", bytes.fromhex("9079b2"))
assert edges("pane-visual", whistle_color) is None
assert right == edges("type-right", type_color)
assert right == edges("pane-resize", resize_color)
assert right == edges("pane-normal-restored", whistle_color)
whole = (*left[:2], *right[2:])
assert edges("single-type", type_color) == whole
assert edges("single-whistle", whistle_color) == edges("zoom-whistle", whistle_color) == whole
for name, color in [
    ("single-type", type_color), ("single-whistle", whistle_color), ("spaces-whistle", whistle_color),
    ("pane-resize", resize_color), ("spaces-resize", resize_color), ("pane-normal-restored", whistle_color),
]:
    pixel = pixels(name)
    y = height - 19  # Inside the 22px status row, above its text.
    assert all(pixel(x, y) == color for x in range(whole[0], width)), name
    assert pixel(100, y) != color, name  # Leave the sidebar alone.
assert edges("anchor-hidden", type_color) == right
assert edges("anchor-hidden", whistle_color) is None
for name in ("native-type", "native-whistle"):
    assert edges(name, type_color) is None and edges(name, whistle_color) is None, name

for name, color in [("spaces-whistle", whistle_color), ("spaces-resize", resize_color)]:
    spaces = pixels(name)
    # The new mode strip below Spaces must not satisfy the row outline check.
    assert any(spaces(x, y) == color for x in range(left[0]) for y in range(50, 380)), name
    assert spaces(100, 750) != color, "Agents must not have a second strip"
    assert not any(spaces(x, y) in (type_color, whistle_color, resize_color) for x in range(right[0], right[2] + 1)
                   for y in (right[1], right[-1])), "pane outline must leave Panes"

# The native dialog scrim is 35% black. Probe both pixels of each edge
# outside the dialog and its shadow, allowing for renderer rounding.
for name, color in [("04-dialog-type", type_color), ("05-dialog-from-whistle", whistle_color)]:
    pixel = pixels(name)
    x0, y0, x1, y1 = right
    dimmed = [round(channel * 0.65) for channel in color]

    def is_dimmed(x, y):
        return all(abs(a - b) <= 2 for a, b in zip(pixel(x, y), dimmed))

    for y in [y0 + 30, y1 - 30]:
        assert all(is_dimmed(x, y) for x in [x0, x0 + 1, x1 - 1, x1]), (name, y)
    for x in range(x0 + 20, x1 - 20):
        assert all(is_dimmed(x, y) for y in [y0, y0 + 1, y1 - 1, y1]), (name, x)
    assert not is_dimmed(left[0], y0 + 30), name
    print(name, "selected outline preserved under the dialog scrim")
native_accent = bytes.fromhex("96b2d7")  # graphite
assert edges("native-type", native_accent, stroke=1) == right
assert edges("native-whistle", native_accent) is None
