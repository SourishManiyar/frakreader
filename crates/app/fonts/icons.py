#!/usr/bin/env python3
"""Makes icons.ttf, the icons of the app, from the strokes below.

    python3 crates/app/fonts/icons.py        (needs fontTools)

A font needs no image library, stays sharp at every size and takes the colour of the text.
Every icon is drawn on a square of 24 units with y downwards, like most icon sets.
`src/style.rs` names the characters.
"""
from math import cos, pi, sin
from pathlib import Path

from fontTools.fontBuilder import FontBuilder
from fontTools.pens.ttGlyphPen import TTGlyphPen

WIDTH = 1.7  # of a stroke
UNIT = 1000 / 24


def circle(x, y, r, n=32):
    return [(x + r * cos(2 * pi * i / n), y + r * sin(2 * pi * i / n)) for i in range(n)]


def arc(x, y, r, start, end, n=16):
    """In degrees, clockwise as seen."""
    angles = [(start + (end - start) * i / n) * pi / 180 for i in range(n + 1)]
    return [(x + r * cos(a), y + r * sin(a)) for a in angles]


def rounded(x, y, w, h, r):
    corners = [(x + w - r, y + r, -90), (x + w - r, y + h - r, 0), (x + r, y + h - r, 90), (x + r, y + r, 180)]
    return [p for cx, cy, a in corners for p in arc(cx, cy, r, a, a + 90, 6)]


def ring(x, y, r):
    return [circle(x, y, r + WIDTH / 2), circle(x, y, r - WIDTH / 2)[::-1]]


def box(x, y, w, h, r):
    d = WIDTH / 2
    outside = rounded(x - d, y - d, w + 2 * d, h + 2 * d, r + d)
    return [outside, rounded(x + d, y + d, w - 2 * d, h - 2 * d, max(r - d, 0.1))[::-1]]


def line(*points):
    """A stroke with round ends and corners: one capsule for each part. They overlap, and
    fonts are filled where they do."""
    capsules = []
    for (ax, ay), (bx, by) in zip(points, points[1:]):
        length = ((bx - ax) ** 2 + (by - ay) ** 2) ** 0.5
        ux, uy = (bx - ax) / length * WIDTH / 2, (by - ay) / length * WIDTH / 2
        end = lambda x, y, s: [
            (x + s * (ux * sin(t) - uy * cos(t)) , y + s * (uy * sin(t) + ux * cos(t)))
            for t in (pi * i / 8 for i in range(9))
        ]
        capsule = end(bx, by, 1)[::-1] + end(ax, ay, -1)[::-1]
        area = sum(a[0] * b[1] - b[0] * a[1] for a, b in zip(capsule, capsule[1:] + capsule[:1]))
        capsules.append(capsule if area > 0 else capsule[::-1])
    return capsules


def rays():
    ends = [(cos(pi * i / 4), sin(pi * i / 4)) for i in range(8)]
    return [c for x, y in ends for c in line((12 + 7 * x, 12 + 7 * y), (12 + 9 * x, 12 + 9 * y))]


moon = arc(12, 12, 8.2, 20, 250, 24) + arc(16.4, 7.6, 6.6, 188, 82, 14)
ICONS = {
    "sidebar": box(3, 4, 18, 16, 3) + line((9, 4), (9, 20)),
    "back": line((19, 12), (5, 12)) + line((11, 6), (5, 12), (11, 18)),
    "forward": line((5, 12), (19, 12)) + line((13, 6), (19, 12), (13, 18)),
    "minus": line((6, 12), (18, 12)),
    "plus": line((6, 12), (18, 12)) + line((12, 6), (12, 18)),
    "close": line((6.5, 6.5), (17.5, 17.5)) + line((17.5, 6.5), (6.5, 17.5)),
    "maximize": box(6, 6, 12, 12, 2),
    "restore": box(5, 8, 11, 11, 2) + line((9, 5), (17, 5), (19, 7), (19, 15)),
    "sun": ring(12, 12, 3.8) + rays(),
    "moon": line(*moon, moon[0]),
    "book": line((12, 7), (9, 5), (3, 5), (3, 18), (9, 18), (12, 20), (15, 18), (21, 18), (21, 5), (15, 5), (12, 7))
    + line((12, 7), (12, 20)),
    "sliders": line((4, 7), (12.6, 7)) + line((17.4, 7), (20, 7)) + ring(15, 7, 2.3)
    + line((4, 17), (6.6, 17)) + line((11.4, 17), (20, 17)) + ring(9, 17, 2.3),
    "down": line((7, 10), (12, 15), (17, 10)),
    "right": line((10, 7), (15, 12), (10, 17)),
    "check": line((5, 12.5), (10, 17), (19, 7.5)),
    "search": ring(11, 11, 6.2) + line((15.7, 15.7), (20, 20)),
    "up": line((7, 14), (12, 9), (17, 14)),
    "more": [circle(5.5, 12, 1.6), circle(12, 12, 1.6), circle(18.5, 12, 1.6)],
    "list": line((9, 6), (20, 6)) + line((9, 12), (20, 12)) + line((9, 18), (20, 18))
    + [circle(4.8, y, 1.3) for y in (6, 12, 18)],
    "grid": [c for x in (4, 13.5) for y in (4, 13.5) for c in box(x, y, 6.5, 6.5, 1.5)],
    "rotate": line(*arc(12, 12.5, 7.5, -45, 225, 32)) + line((17.6, 2.8), (17.6, 7.4), (13, 7.4)),
    "pages": box(3, 5, 8, 14, 1.5) + box(13, 5, 8, 14, 1.5),
    "split": box(3, 4, 18, 16, 3) + line((12, 4), (12, 20))
    + [c for x in (5.9, 14.9) for y in (8.5, 12) for c in line((x, y), (x + 3.2, y))],
    "print": line((7, 9), (7, 4), (17, 4), (17, 9)) + box(3.5, 9, 17, 7.5, 2) + line((7, 13.5), (17, 13.5), (17, 20), (7, 20), (7, 13.5)),
    "pin": line((9, 4), (15, 4), (14, 10), (17, 13), (7, 13), (10, 10), (9, 4)) + line((12, 13), (12, 20)),
    "panel": box(3, 4, 18, 16, 3) + line((15, 4), (15, 20)),
    "trash": line((4.5, 7), (19.5, 7)) + line((9, 7), (9, 4), (15, 4), (15, 7))
    + line((6.5, 7), (7.4, 20), (16.6, 20), (17.5, 7)) + line((10.2, 11), (10.2, 16)) + line((13.8, 11), (13.8, 16)),
    "save": line((12, 3.5), (12, 14)) + line((7.5, 10), (12, 14.5), (16.5, 10)) + line((4, 15), (4, 20), (20, 20), (20, 15)),
    "marker": line((14.5, 4.5), (19.5, 9.5), (11, 18), (6, 13), (14.5, 4.5)) + line((6, 13), (5, 19), (11, 18)) + line((4, 21.2), (20, 21.2)),
    "uses": line((20, 12), (10.5, 12)) + line((14.5, 8), (10.5, 12), (14.5, 16)) + ring(5.5, 12, 2.3),
    "needs": ring(6, 5.8, 2.2) + ring(17.5, 12, 2.2) + ring(17.5, 19, 2.2) + line((6, 8.2), (6, 19), (15.1, 19)) + line((6, 12), (15.1, 12)),
    "graph": box(8.5, 3.5, 7, 5, 1.2) + box(3, 15.5, 7, 5, 1.2) + box(14, 15.5, 7, 5, 1.2)
    + line((11, 8.5), (6.5, 15.5)) + line((13, 8.5), (17.5, 15.5)),
    "whole": line((4, 9), (4, 4), (9, 4)) + line((15, 4), (20, 4), (20, 9)) + line((20, 15), (20, 20), (15, 20))
    + line((9, 20), (4, 20), (4, 15)) + box(9, 9, 6, 6, 1),
    "enlarge": line((14, 4.5), (19.5, 4.5), (19.5, 10)) + line((19.5, 4.5), (13.5, 10.5))
    + line((10, 19.5), (4.5, 19.5), (4.5, 14)) + line((4.5, 19.5), (10.5, 13.5)),
    "key": ring(12, 12, 8.2) + line((12, 11), (12, 16.3)) + [circle(12, 7.9, 1.15)],
    "pencil": line((4.5, 19.5), (5.5, 15.2), (15.8, 4.9), (19.1, 8.2), (8.8, 18.5), (4.5, 19.5)) + line((13.4, 7.3), (16.7, 10.6)),
    "cover": box(13, 3, 6.5, 8, 1.2) + box(4.5, 13, 6.5, 8, 1.2) + box(13, 13, 6.5, 8, 1.2),
    "join": box(3, 4, 8, 16, 2.5) + line((21, 12), (14.5, 12)) + line((17.7, 8.8), (14.5, 12), (17.7, 15.2)),
    "below": box(3, 4, 18, 16, 3) + line((3, 12), (21, 12)),
    "folder": line((3.5, 19), (3.5, 5), (9.2, 5), (11.5, 7.8), (20.5, 7.8), (20.5, 19), (3.5, 19)),
    "left": line((14, 7), (9, 12), (14, 17)),
    "undo": line((8.5, 5), (4.5, 9), (8.5, 13)) + line((4.5, 9), *arc(14.5, 14, 5, -90, 90, 20), (9, 19)),
    "redo": line((15.5, 5), (19.5, 9), (15.5, 13)) + line((19.5, 9), *arc(9.5, 14, 5, -90, -270, 20), (15, 19)),
    "handle": line((6, 8), (18, 8)) + line((6, 12), (18, 12)) + line((6, 16), (18, 16)),
}

glyphs, advances = {}, {}
for name, contours in {".notdef": [], **ICONS}.items():
    pen = TTGlyphPen(None)
    for contour in contours:
        # y goes upwards in a font, with the baseline at 0.
        points = [(round(x * UNIT), round((24 - y) * UNIT) - 200) for x, y in contour]
        pen.moveTo(points[0])
        for point in points[1:]:
            pen.lineTo(point)
        pen.closePath()
    glyphs[name] = pen.glyph()
    advances[name] = (1000, 0)

font = FontBuilder(1000, isTTF=True)
font.setupGlyphOrder(list(glyphs))
font.setupCharacterMap({0xE000 + i: name for i, name in enumerate(ICONS)})
font.setupGlyf(glyphs)
table = font.font["glyf"]
font.setupHorizontalMetrics({name: (width, table[name].xMin if table[name].numberOfContours else 0) for name, (width, _) in advances.items()})
font.setupHorizontalHeader(ascent=800, descent=-200)
font.setupNameTable({"familyName": "frakreader Icons", "styleName": "Regular", "psName": "frakreaderIcons"})
font.setupOS2(sTypoAscender=800, sTypoDescender=-200, usWinAscent=800, usWinDescent=200)
font.setupPost()
font.font["head"].created = font.font["head"].modified = 0  # the same file every time
font.font.recalcTimestamp = False
font.save(Path(__file__).with_name("icons.ttf"))
print({name: hex(0xE000 + i) for i, name in enumerate(ICONS)})
