#!/usr/bin/env python3
"""Draws BeatAI's icon: a vinyl record whose label is a swell of sound in the colours of the clips.
Writes BeatAI.icon, which Xcode's Icon Composer opens. make_icon.sh turns it into the icons for the Mac and for Windows."""
import json, math, os, shutil

HERE = os.path.dirname(os.path.abspath(__file__))
OUT = os.path.join(HERE, "BeatAI.icon")
WARM = ["ffca3a", "ff7a55"]  # behind the record
BANDS = ["ffca3a", "ff8c5f", "ff85b4", "9a84ff", "43b8ff"]  # its label
C, DISC, LABEL, HOLE = 512, 424, 168, 26


def svg(body):
    return f'<svg xmlns="http://www.w3.org/2000/svg" width="1024" height="1024" viewBox="0 0 1024 1024">{body}</svg>\n'


def ring(r, w, colour, a):
    return f'<circle cx="{C}" cy="{C}" r="{r}" fill="none" stroke="{colour}" stroke-width="{w}" stroke-opacity="{a}"/>'


def at(r, deg):
    return f"{C + r * math.cos(math.radians(deg)):.1f} {C + r * math.sin(math.radians(deg)):.1f}"


def wedge(a, b, alpha):
    """Light on the grooves."""
    r, q = DISC - 14, LABEL + 12
    return f'<path fill="#fff" fill-opacity="{alpha}" d="M{at(q, a)}L{at(r, a)}A{r} {r} 0 0 1 {at(r, b)}L{at(q, b)}A{q} {q} 0 0 0 {at(q, a)}Z"/>'


def record():
    out = f'<circle cx="{C}" cy="{C}" r="{DISC}" fill="#19191c"/>'
    for mid in (-52, 128):
        for half, a in ((25, 0.07), (16, 0.08), (7, 0.10)):
            out += wedge(mid - half, mid + half, a)
    for r in range(LABEL + 36, DISC - 20, 22):
        out += ring(r, 5, "#000", 0.5)
    for r in (LABEL + 95, LABEL + 183):  # the gaps between the songs
        out += ring(r, 7, "#fff", 0.13)
    return out + ring(DISC - 5, 8, "#fff", 0.16)


def label():
    """The bands lie inside the circle: each is the part of it below a wave."""
    out = f'<circle cx="{C}" cy="{C}" r="{LABEL}" fill="#{BANDS[0]}"/>'
    for i, h in enumerate(BANDS[1:], 1):
        f = lambda x: C - LABEL + 2 * LABEL / 5 * i + 20 * math.sin(2 * math.pi * x / 330 + 0.6 + 0.5 * i)
        xs = [C - LABEL + 2 * k for k in range(LABEL + 1)]
        inside = [x for x in xs if (x - C) ** 2 + (f(x) - C) ** 2 < LABEL**2]
        top = "L".join(f"{x} {f(x):.1f}" for x in inside)
        out += f'<path fill="#{h}" d="M{top}A{LABEL} {LABEL} 0 {1 if i < 3 else 0} 1 {inside[0]} {f(inside[0]):.1f}Z"/>'
    return out


def colour(h):
    return "extended-srgb:" + ",".join(f"{int(h[i:i + 2], 16) / 255:.5f}" for i in (0, 2, 4)) + ",1.00000"


shutil.rmtree(OUT, ignore_errors=True)
os.makedirs(os.path.join(OUT, "Assets"))
for name, body in (("record", record()), ("label", label()), ("hole", f'<circle cx="{C}" cy="{C}" r="{HOLE}" fill="#fff"/>')):
    with open(os.path.join(OUT, "Assets", f"{name}.svg"), "w") as o:
        o.write(svg(body))
layer = lambda n, glass: {"image-name": f"{n}.svg", "name": n, "glass": glass}
doc = {
    "fill-specializations": [
        {"value": {"linear-gradient": [colour(c) for c in WARM]}},
        {"appearance": "dark", "value": {"linear-gradient": [colour("4a4a50"), colour("28282b")]}},
    ],
    "groups": [
        {"layers": [layer("hole", False), layer("label", True)], "shadow": {"kind": "neutral", "opacity": 0.4}, "translucency": {"enabled": False, "value": 0.5}},
        {"layers": [layer("record", True)], "shadow": {"kind": "neutral", "opacity": 0.6}, "translucency": {"enabled": False, "value": 0.5}},
    ],
    "supported-platforms": {"squares": ["macOS"]},
}
with open(os.path.join(OUT, "icon.json"), "w") as o:
    json.dump(doc, o, indent=2)
    o.write("\n")
