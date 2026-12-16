"""Vendors the icons a seat may pick: every Lucide icon and every mono LobeHub logo.

Usage: python scripts/icons.py <lucide-icons-zip folder> <@lobehub/icons-static-svg package folder>
The first is the unpacked `lucide-icons-<version>.zip` from Lucide's GitHub release (it holds
`icons/*.svg` and `icons/*.json`), the second the unpacked npm tarball (`package/`). Writes
`tauri/ui/icons/lucide/`, `tauri/ui/icons/brands/` and `tauri/ui/icons/index.js`.
"""

import json
import re
import shutil
import sys
from pathlib import Path

UI = Path(__file__).resolve().parent.parent / "tauri" / "ui" / "icons"
# LobeHub's coloured, worded and alternative logos: a seat's icon is drawn in its own colour.
VARIANT = re.compile(r"-(color|text|text-cn|text-color|brand|brand-color)$")
NAME = re.compile(r"^[a-z0-9-]+$")


def lucide(source: Path) -> list:
    out = UI / "lucide"
    shutil.rmtree(out, ignore_errors=True)
    out.mkdir(parents=True)
    found = []
    for svg in sorted((source / "icons").glob("*.svg")):
        name = svg.stem
        if not NAME.match(name):
            continue
        shutil.copyfile(svg, out / svg.name)
        meta = svg.with_suffix(".json")
        tags = json.loads(meta.read_text("utf-8")).get("tags", []) if meta.exists() else []
        found.append([name, " ".join(tags)])
    return found


def brands(package: Path) -> list:
    out = UI / "brands"
    shutil.rmtree(out, ignore_errors=True)
    out.mkdir(parents=True)
    version = json.loads((package / "package.json").read_text("utf-8"))["version"]
    found = []
    for svg in sorted((package / "icons").glob("*.svg")):
        name = svg.stem
        if VARIANT.search(name) or not NAME.match(name):
            continue
        text = svg.read_text("utf-8")
        title = re.search(r"<title>(.*?)</title>", text)
        licence = f"<!-- @license @lobehub/icons-static-svg v{version} - MIT -->\n"
        (out / svg.name).write_text(licence + text, "utf-8", newline="\n")
        found.append([name, title.group(1) if title else name])
    return found


def main() -> None:
    if len(sys.argv) != 3:
        sys.exit(__doc__)
    index = {"brands": brands(Path(sys.argv[2])), "lucide": lucide(Path(sys.argv[1]))}
    body = json.dumps(index, separators=(",", ":"), ensure_ascii=False)
    (UI / "index.js").write_text(
        "// The icons a seat may pick, as [file name, words to find it by]. Made by scripts/icons.py.\n"
        f"window.ICONS = {body};\n",
        "utf-8",
        newline="\n",
    )
    print(f"{len(index['brands'])} brands, {len(index['lucide'])} Lucide icons")


main()
