#!/usr/bin/env python3
"""Makes logo.ttf from assets/logo.png: one character for each of its flat colours, to be
drawn on top of each other. `src/brand.rs` does that and has the colours.

    python3 crates/app/fonts/logo.py        (needs fontTools, numpy, Pillow, matplotlib, scipy)

Iced would keep a texture of 16 MB for a single image. This takes a few kB.
"""
from pathlib import Path

import numpy as np
from fontTools.fontBuilder import FontBuilder
from fontTools.pens.ttGlyphPen import TTGlyphPen
from matplotlib.figure import Figure
from PIL import Image
from scipy import ndimage

HERE = Path(__file__).parent
GREEN, SAGE, CREAM = range(3)
COLOURS = [(28, 75, 67), (141, 169, 154), (240, 240, 231)]

image = np.array(Image.open(HERE / "../../../assets/logo.png").convert("RGBA")).astype(float)
solid = image[..., 3] > 127
distance = np.stack([((image[..., :3] - colour) ** 2).sum(-1) for colour in COLOURS])
nearest = np.where(solid, distance.argmin(0), -1)
# The letter is the green part in the middle. The cover is the other one.
parts, _ = ndimage.label(nearest == GREEN)
stems = parts[300:700, 350:700]
letter = parts == np.bincount(stems[stems > 0]).argmax()


def tidy(mask):
    """Without specks and pinholes from the edges between two colours."""
    for value in (True, False):
        labels, count = ndimage.label(mask == value)
        sizes = np.bincount(labels.ravel())
        for part in range(1, count + 1):
            if sizes[part] < 150:
                mask = np.where(labels == part, not value, mask)
    return mask


def only(colour):
    """Without the thin lines where two other colours meet, which have a colour between these."""
    return ndimage.binary_opening(nearest == colour, iterations=1)


# Each one lies on those before it, and reaches a little below the next, so that nothing shines through.
below = ndimage.binary_dilation(letter, iterations=3)
pages = only(CREAM) | below & ~ndimage.binary_dilation(only(SAGE), iterations=2) | letter
book = only(SAGE) | ndimage.binary_dilation(pages, iterations=2)
# Where a page ends the logo, its edge reaches to the very end. Else the cover shines through.
rim = solid & ~ndimage.binary_erosion(solid, iterations=4)
book |= rim & ndimage.binary_dilation(book, iterations=4)
LAYERS = {
    "cover": tidy(solid),
    "edges": tidy(book & solid),
    "pages": tidy(pages),
    "letter": tidy(letter),
}


def simplify(points, tolerance=0.2):
    """Douglas and Peucker's way of leaving out points that make no difference."""
    if len(points) < 3:
        return points
    a, b = points[0], points[-1]
    d = b - a
    offset = points - a
    length = np.hypot(*d)
    away = np.abs(d[0] * offset[:, 1] - d[1] * offset[:, 0]) / length if length else np.hypot(*offset.T)
    worst = away.argmax()
    if away[worst] <= tolerance:
        return np.array([a, b])
    return np.vstack([simplify(points[: worst + 1])[:-1], simplify(points[worst:])])


glyphs = {".notdef": TTGlyphPen(None).glyph()}
axes = Figure().subplots()
for name, mask in LAYERS.items():
    pen = TTGlyphPen(None)
    smooth = ndimage.gaussian_filter(np.pad(mask, 2).astype(float), 1.2)
    contours = axes.contour(smooth, [0.5]).allsegs[0]
    for contour in contours:
        half = len(contour) // 2
        points = np.vstack([simplify(contour[: half + 1])[:-1], simplify(contour[half:])[:-1]])
        points = [(round((x - 1.5) * 2000 / 1024), round((1024 - (y - 1.5)) * 2000 / 1024) - 400) for x, y in points]
        pen.moveTo(points[0])
        for point in points[1:]:
            pen.lineTo(point)
        pen.closePath()
    glyphs[name] = pen.glyph()
    print(name, len(contours), "contours")

font = FontBuilder(2000, isTTF=True)
font.setupGlyphOrder(list(glyphs))
font.setupCharacterMap({0xE000 + i: name for i, name in enumerate(LAYERS)})
font.setupGlyf(glyphs)
table = font.font["glyf"]
font.setupHorizontalMetrics({name: (2000, table[name].xMin if table[name].numberOfContours else 0) for name in glyphs})
font.setupHorizontalHeader(ascent=1600, descent=-400)
font.setupNameTable({"familyName": "frakreader Logo", "styleName": "Regular", "psName": "frakreaderLogo"})
font.setupOS2(sTypoAscender=1600, sTypoDescender=-400, usWinAscent=1600, usWinDescent=400)
font.setupPost()
font.font["head"].created = font.font["head"].modified = 0  # the same file every time
font.font.recalcTimestamp = False
font.save(HERE / "logo.ttf")
