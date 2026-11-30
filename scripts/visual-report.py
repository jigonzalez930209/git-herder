#!/usr/bin/env python3
"""Builds a side-by-side HTML gallery of screenshots for visual review.

Usage: visual-report.py OUT_DIR COLUMN=DIR [COLUMN=DIR ...]

Every COLUMN is a folder of PNGs (one platform or package). Images with the same file
name form one row. `<name>.diff.png` / `<name>.new.png` next to an image (a failed
snapshot comparison) are shown under it and the row is flagged. Images are copied into
OUT_DIR, so the report folder is self-contained (open OUT_DIR/index.html).
"""
import html
import shutil
import sys
from pathlib import Path


def main() -> int:
    if len(sys.argv) < 3:
        print(__doc__)
        return 2
    out = Path(sys.argv[1])
    out.mkdir(parents=True, exist_ok=True)
    columns = []
    for arg in sys.argv[2:]:
        name, _, folder = arg.partition("=")
        columns.append((name, Path(folder)))

    scenes = sorted(
        {
            p.name
            for _, d in columns
            if d.is_dir()
            for p in d.glob("*.png")
            if not p.name.endswith((".diff.png", ".new.png", ".old.png"))
        }
    )
    failed = 0
    rows = []
    for scene in scenes:
        cells = []
        row_failed = False
        for col, d in columns:
            parts = []
            for kind in ("", ".new", ".diff"):
                src = d / scene.replace(".png", f"{kind}.png")
                if not src.exists():
                    continue
                dst = Path(col) / src.name
                (out / col).mkdir(exist_ok=True)
                shutil.copyfile(src, out / dst)
                label = {"": "baseline" if (d / scene.replace(".png", ".new.png")).exists() else "", ".new": "now", ".diff": "diff"}[kind]
                row_failed |= kind == ".diff"
                parts.append(
                    f'<figure><a href="{html.escape(str(dst))}"><img loading="lazy" src="{html.escape(str(dst))}"></a>'
                    + (f"<figcaption>{label}</figcaption>" if label else "")
                    + "</figure>"
                )
            cells.append(f"<td>{''.join(parts) or '<span class=missing>missing</span>'}</td>")
        failed += row_failed
        cls = ' class="failed"' if row_failed else ""
        rows.append(f"<tr{cls}><th>{html.escape(scene[:-4])}</th>{''.join(cells)}</tr>")

    head = "".join(f"<th>{html.escape(c)}</th>" for c, _ in columns)
    summary = f"{len(scenes)} scenes · {len(columns)} columns · {failed} with differences"
    (out / "index.html").write_text(
        f"""<!doctype html><meta charset="utf-8"><title>Git Herder visual review</title>
<style>
:root{{color-scheme:light dark;font:14px system-ui,sans-serif}}
body{{margin:16px;background:Canvas;color:CanvasText}}
table{{border-collapse:collapse}} td,th{{border:1px solid #8884;padding:6px;vertical-align:top}}
thead th{{position:sticky;top:0;background:Canvas}} tbody th{{text-align:left;white-space:nowrap}}
img{{width:420px;display:block}} figure{{margin:0 0 6px}} figcaption{{font-size:12px;opacity:.7}}
tr.failed th{{color:#d33}} .missing{{opacity:.5}}
</style>
<h1>Git Herder visual review</h1><p>{summary}</p>
<table><thead><tr><th>scene</th>{head}</tr></thead><tbody>{''.join(rows)}</tbody></table>
""",
        encoding="utf-8",
    )
    print(f"{out / 'index.html'}: {summary}")
    return 0


if __name__ == "__main__":
    sys.exit(main())
