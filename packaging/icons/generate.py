#!/usr/bin/env python3
"""Generate every Git Herder icon from one geometry definition.

The mark: a shepherd's crook (the "herder") that is also the main line of a Git graph,
with a branch that leaves and merges back. Two levels of detail:
  * full  (>= 48 px): crook, branch curve, three ring nodes
  * small (<= 32 px): thicker strokes, filled nodes, no inner rings (pixel-clean)

Outputs (relative to the repository root):
  packaging/icons/git-herder.svg            master vector (Linux scalable, docs)
  packaging/icons/git-herder-small.svg      reduced-detail vector (in-app title bar, <= 32 px)
  packaging/icons/png/git-herder-<N>.png    16 … 1024
  packaging/icons/git-herder.ico            Windows (16 … 256)
  packaging/icons/git-herder.icns           macOS (16 … 1024)
Run: python3 packaging/icons/generate.py   (needs Pillow)
"""
import math
from pathlib import Path

from PIL import Image, ImageDraw

OUT = Path(__file__).resolve().parent
TOP = (79, 70, 229)  # indigo-600
BOTTOM = (13, 148, 136)  # teal-600
WHITE = (255, 255, 255, 255)

# Geometry on a 1024 canvas. The tile follows the macOS grid (824 px, 100 px margin),
# which also reads well on Windows and Linux.
TILE = (100, 100, 924, 924)
RADIUS = 186
STAFF_X = 528
STAFF_BOTTOM = 830
CROOK_C = (636, 296)  # centre of the hook arc
CROOK_R = 108
HOOK_END_Y = 368
NODE_MAIN_LOW = (STAFF_X, 740)
NODE_MAIN_HIGH = (STAFF_X, 585)
NODE_BRANCH = (300, 585)
BRANCH_FORK_Y = 740  # leaves the staff here...
BRANCH_MERGE_Y = 420  # ...and merges back here


def cubic(p0, p1, p2, p3, n=64):
    pts = []
    for i in range(n + 1):
        t = i / n
        a = (1 - t) ** 3
        b = 3 * (1 - t) ** 2 * t
        c = 3 * (1 - t) * t**2
        d = t**3
        pts.append((a * p0[0] + b * p1[0] + c * p2[0] + d * p3[0], a * p0[1] + b * p1[1] + c * p2[1] + d * p3[1]))
    return pts


def arc(c, r, a0, a1, n=64):
    return [(c[0] + r * math.cos(a0 + (a1 - a0) * i / n), c[1] + r * math.sin(a0 + (a1 - a0) * i / n)) for i in range(n + 1)]


def paths():
    """Polylines (in 1024 space) of the white strokes."""
    staff = [(STAFF_X, STAFF_BOTTOM), (STAFF_X, CROOK_C[1])]
    hook = arc(CROOK_C, CROOK_R, math.pi, 2 * math.pi)  # over the top, left -> right
    hook_tail = [(CROOK_C[0] + CROOK_R, CROOK_C[1]), (CROOK_C[0] + CROOK_R, HOOK_END_Y)]
    # Git-lane shape: vertical, smooth S-curve across, vertical.
    bx = NODE_BRANCH[0]
    out = cubic((STAFF_X, BRANCH_FORK_Y), (STAFF_X, 690), (bx, 705), (bx, 655))
    lane = [(bx, 655), NODE_BRANCH, (bx, 515)]
    back = cubic((bx, 515), (bx, 465), (STAFF_X, 470), (STAFF_X, BRANCH_MERGE_Y))
    return [staff, hook, hook_tail, out, lane, back]


def tile_mask(size, scale):
    m = Image.new("L", (size, size), 0)
    x0, y0, x1, y1 = (v * scale for v in TILE)
    ImageDraw.Draw(m).rounded_rectangle((x0, y0, x1, y1), RADIUS * scale, fill=255)
    return m


def gradient(size):
    g = Image.new("RGBA", (size, size))
    px = g.load()
    for y in range(size):
        for x in range(size):
            t = min(1.0, max(0.0, (x * 0.35 + y * 0.65) / size))
            px[x, y] = tuple(round(TOP[i] + (BOTTOM[i] - TOP[i]) * t) for i in range(3)) + (255,)
    return g


def stroke(draw, pts, width, scale, fill):
    """Stamp discs densely along the polyline: seamless joins and round caps."""
    r = width * scale / 2
    pts = [(x * scale, y * scale) for x, y in pts]
    for (x0, y0), (x1, y1) in zip(pts, pts[1:]):
        n = max(1, int(math.hypot(x1 - x0, y1 - y0) / max(1.0, r / 4)))
        for i in range(n + 1):
            x, y = x0 + (x1 - x0) * i / n, y0 + (y1 - y0) * i / n
            draw.ellipse((x - r, y - r, x + r, y + r), fill=fill)


def render(px, small=False):
    """Render one size with 4x supersampling."""
    ss = 4
    size = px * ss
    scale = size / 1024
    img = Image.new("RGBA", (size, size), (0, 0, 0, 0))
    img.paste(gradient(256).resize((size, size), Image.BILINEAR), (0, 0), tile_mask(size, scale))
    d = ImageDraw.Draw(img)
    w = 84 if small else 48
    node_r = 0 if small else 58
    for p in paths():
        stroke(d, p, w, scale, WHITE)
    # Small sizes: one solid branch node only, so the mark stays legible at 16 px.
    nodes = (NODE_BRANCH,) if small else (NODE_MAIN_LOW, NODE_MAIN_HIGH, NODE_BRANCH)
    node_r = 76 if small else node_r
    for cx, cy in nodes:
        r = node_r * scale
        d.ellipse((cx * scale - r, cy * scale - r, cx * scale + r, cy * scale + r), fill=WHITE)
        if not small:
            ri = 24 * scale
            t = (cx * 0.35 + cy * 0.65) / 1024
            col = tuple(round(TOP[i] + (BOTTOM[i] - TOP[i]) * t) for i in range(3)) + (255,)
            d.ellipse((cx * scale - ri, cy * scale - ri, cx * scale + ri, cy * scale + ri), fill=col)
    return img.resize((px, px), Image.LANCZOS)


def svg_path(pts):
    return "M" + " L".join(f"{x:.1f} {y:.1f}" for x, y in pts)


def write_svg(small=False):
    """Full-colour SVG. `small` mirrors the <= 32 px raster (thick strokes, one node)."""
    width = 84 if small else 48
    strokes = "\n".join(
        f'  <path d="{svg_path(p)}" fill="none" stroke="#fff" stroke-width="{width}" '
        'stroke-linecap="round" stroke-linejoin="round"/>'
        for p in paths()
    )
    if small:
        x, y = NODE_BRANCH
        dots = f'  <circle cx="{x}" cy="{y}" r="76" fill="#fff"/>'
    else:
        dots = "\n".join(
            f'  <circle cx="{x}" cy="{y}" r="58" fill="#fff"/>\n  <circle cx="{x}" cy="{y}" r="24" fill="url(#g)"/>'
            for x, y in (NODE_MAIN_LOW, NODE_MAIN_HIGH, NODE_BRANCH)
        )
    x0, y0, x1, y1 = TILE
    # Gradient direction matches the raster: weight 0.35 on x, 0.65 on y.
    return (
        '<svg xmlns="http://www.w3.org/2000/svg" width="1024" height="1024" viewBox="0 0 1024 1024">\n'
        '  <defs><linearGradient id="g" gradientUnits="userSpaceOnUse" x1="0" y1="0" x2="531" y2="986">\n'
        f'    <stop offset="0" stop-color="rgb{TOP}"/><stop offset="1" stop-color="rgb{BOTTOM}"/>\n'
        "  </linearGradient></defs>\n"
        f'  <rect x="{x0}" y="{y0}" width="{x1 - x0}" height="{y1 - y0}" rx="{RADIUS}" fill="url(#g)"/>\n'
        f"{strokes}\n{dots}\n</svg>\n"
    )


def main():
    png = OUT / "png"
    png.mkdir(parents=True, exist_ok=True)
    (OUT / "git-herder.svg").write_text(write_svg())
    (OUT / "git-herder-small.svg").write_text(write_svg(small=True))
    sizes = [16, 24, 32, 48, 64, 128, 256, 512, 1024]
    imgs = {}
    for s in sizes:
        imgs[s] = render(s, small=s <= 32)
        imgs[s].save(png / f"git-herder-{s}.png", optimize=True)
    ico = [imgs[s] for s in (16, 24, 32, 48, 64, 128, 256)]
    ico[-1].save(OUT / "git-herder.ico", sizes=[(i.width, i.height) for i in ico], append_images=ico[:-1])
    imgs[1024].save(OUT / "git-herder.icns", append_images=[imgs[s] for s in (16, 32, 64, 128, 256, 512)])
    print("icons written to", OUT)


if __name__ == "__main__":
    main()
