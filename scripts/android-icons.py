"""Write the Android app's own icons from the page's: Lucide's SVG files as vector drawables.

    python scripts/android-icons.py

Seats' icons are not among them: those are read from the SVG files, which are in the app (`Icons.kt`).
Run it after adding a name to ICONS or taking in a new Lucide version.
"""

import re
import xml.etree.ElementTree as ET
from pathlib import Path

ROOT = Path(__file__).resolve().parent.parent
FROM = ROOT / "tauri/ui/icons/lucide"
TO = ROOT / "android/app/src/main/res/drawable"

ICONS = """archive archive-arrow-up arrow-down arrow-left arrow-up bluetooth chevron-down chevron-right copy copy-plus dices download ear
ellipsis-vertical face-slightly-smiling-plus folder headphones lock messages-square mic mic-off monitor octagon-x paperclip pencil phone phone-off pin pin-off play plus reply
rotate-ccw scroll-text search send-horizontal server settings smartphone square tag text-quote trash unplug user user-plus users volume-2
volume-x x""".split()


def number(node, name, default=0.0):
    return float(node.get(name, default))


def path_of(node):
    """The node's outline as path data: Android's vectors have paths alone."""
    kind = node.tag.split("}")[-1]
    if kind == "path":
        return node.get("d")
    if kind == "line":
        return f"M{node.get('x1')} {node.get('y1')}L{node.get('x2')} {node.get('y2')}"
    if kind in ("polyline", "polygon"):
        points = re.findall(r"-?[\d.]+", node.get("points"))
        pairs = [f"{x} {y}" for x, y in zip(points[::2], points[1::2])]
        return "M" + "L".join(pairs) + ("Z" if kind == "polygon" else "")
    if kind == "circle":
        x, y, r = number(node, "cx"), number(node, "cy"), number(node, "r")
        return f"M{x - r:g} {y:g}a{r:g} {r:g} 0 1 0 {2 * r:g} 0a{r:g} {r:g} 0 1 0 {-2 * r:g} 0Z"
    if kind == "rect":
        x, y, w, h = (number(node, name) for name in ("x", "y", "width", "height"))
        r = number(node, "rx", node.get("ry", 0))
        turn = lambda dx, dy: f"a{r:g} {r:g} 0 0 1 {dx:g} {dy:g}" if r else ""
        return (
            f"M{x + r:g} {y:g}h{w - 2 * r:g}{turn(r, r)}v{h - 2 * r:g}{turn(-r, r)}"
            f"h{2 * r - w:g}{turn(-r, -r)}v{2 * r - h:g}{turn(r, -r)}Z"
        )
    raise SystemExit(f"no path for <{kind}>")


def main():
    TO.mkdir(parents=True, exist_ok=True)
    for name in ICONS:
        nodes = list(ET.parse(FROM / f"{name}.svg").getroot())
        paths = "".join(
            f"""
    <path
        android:pathData="{path_of(node)}"
        android:strokeColor="#FFFFFFFF"
        android:strokeLineCap="round"
        android:strokeLineJoin="round"
        android:strokeWidth="2" />"""
            for node in nodes
        )
        text = f"""<!-- Lucide "{name}" (ISC), written by scripts/android-icons.py -->
<vector xmlns:android="http://schemas.android.com/apk/res/android"
    android:width="24dp"
    android:height="24dp"
    android:viewportWidth="24"
    android:viewportHeight="24">{paths}
</vector>
"""
        file = TO / f"ic_{name.replace('-', '_')}.xml"
        file.write_text(text, encoding="utf-8", newline="\n")
    print(f"{len(ICONS)} icons in {TO.relative_to(ROOT)}")


if __name__ == "__main__":
    main()
