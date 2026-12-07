#!/usr/bin/env python3
"""Cuts the official Lucide font (npm package `lucide-static`, pinned version) down to the glyphs Planora uses.

Usage:  python tools/subset_lucide.py <folder with lucide.ttf and codepoints.json from lucide-static/font>
Writes assets/fonts/lucide-subset.ttf. The glyph names must match the `Icon` list in src/icons.rs.
"""
import json, os, sys
from fontTools.ttLib import TTFont
from fontTools import subset

src = sys.argv[1]
names = ("settings plus search chevron-left chevron-right chevron-down x flag link trash-2 check calendar calendar-check "
         "inbox repeat clock grip-vertical circle-dashed circle circle-dot circle-check circle-x").split()
cp = json.load(open(os.path.join(src, "codepoints.json")))
f = TTFont(os.path.join(src, "lucide.ttf"), lazy=True)
for t in ("GSUB", "GPOS", "GDEF", "kern"):
    if t in f:
        del f[t]
tmp = os.path.join(src, "stripped.ttf")
f.save(tmp)
opts = subset.Options()
opts.hinting = False
opts.layout_features = []
opts.notdef_outline = True
opts.name_IDs = [1, 2, 3, 4, 6]
ft = TTFont(tmp)
s = subset.Subsetter(opts)
s.populate(unicodes=[cp[n] for n in names])
s.subset(ft)
# The left side bearing in hmtx must equal the outline's xMin, or renderers shift every glyph to the left.
glyf = ft["glyf"]
for g in ft.getGlyphOrder():
    adv, _ = ft["hmtx"][g]
    gl = glyf[g]
    gl.recalcBounds(glyf)
    ft["hmtx"][g] = (adv, getattr(gl, "xMin", 0))
ft.save(os.path.join(os.path.dirname(__file__), "..", "assets", "fonts", "lucide-subset.ttf"))
os.remove(tmp)
