#!/usr/bin/env python3
"""Draws BeatAI's icon: a swell of sound in the colours of the clips, under a drop of glass.
Writes BeatAI.icon, which Xcode's Icon Composer opens. make_icon.sh turns it into the icons for the Mac and for Windows."""
import json, math, os, shutil

HERE = os.path.dirname(os.path.abspath(__file__))
OUT = os.path.join(HERE, "BeatAI.icon")
BANDS = ["ffca3a", "ff8c5f", "ff85b4", "9a84ff", "43b8ff"]
TOP, STEP = 40, 200


def edge(i):
    """The upper edge of a band."""
    return lambda x: TOP + STEP * i + 92 * (1 - 0.07 * i) * math.sin(2 * math.pi * x / 1150 + 0.5 + 0.3 * i)


def curve(f, xs):
    out = []
    for a, b in zip(xs, xs[1:]):
        h = b - a
        slope = lambda x: f(x + 0.5) - f(x - 0.5)
        out.append(f"C{a + h / 3:.1f} {f(a) + slope(a) * h / 3:.1f} {b - h / 3:.1f} {f(b) - slope(b) * h / 3:.1f} {b:.1f} {f(b):.1f}")
    return "".join(out)


def svg(body):
    return f'<svg xmlns="http://www.w3.org/2000/svg" width="1024" height="1024" viewBox="0 0 1024 1024">{body}</svg>\n'


def colour(h):
    return "extended-srgb:" + ",".join(f"{int(h[i:i + 2], 16) / 255:.5f}" for i in (0, 2, 4)) + ",1.00000"


shutil.rmtree(OUT, ignore_errors=True)
os.makedirs(os.path.join(OUT, "Assets"))
xs = [-20 + 1064 * i / 16 for i in range(17)]
layers = []
for i, h in enumerate(BANDS[1:], 1):
    f = edge(i)
    d = f"M{xs[0]:.1f} {f(xs[0]):.1f}{curve(f, xs)}L1044 1060L-20 1060Z"  # the next band lies over the rest of it
    with open(os.path.join(OUT, "Assets", f"band{i}.svg"), "w") as o:
        o.write(svg(f'<path fill="#{h}" d="{d}"/>'))
    layers.append({"image-name": f"band{i}.svg", "name": f"band{i}", "glass": True})
with open(os.path.join(OUT, "Assets", "drop.svg"), "w") as o:
    o.write(svg('<circle cx="512" cy="512" r="240" fill="#fff"/>'))
doc = {
    "fill-specializations": [
        {"value": {"solid": colour(BANDS[0])}},
        {"appearance": "dark", "value": {"linear-gradient": [colour("333338"), colour("1c1c1e")]}},
    ],
    "groups": [
        {"layers": [{"image-name": "drop.svg", "name": "drop", "glass": True, "fill": {"solid": colour("ffffff")}}], "shadow": {"kind": "neutral", "opacity": 0.5}, "translucency": {"enabled": True, "value": 0.85}},
        {"layers": layers[::-1], "shadow": {"kind": "layer-color", "opacity": 0.35}, "translucency": {"enabled": False, "value": 0.5}},
    ],
    "supported-platforms": {"squares": ["macOS"]},
}
with open(os.path.join(OUT, "icon.json"), "w") as o:
    json.dump(doc, o, indent=2)
    o.write("\n")
