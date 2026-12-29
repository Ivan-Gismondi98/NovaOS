"""Aggiunge a NotoSansMono.ttf i simboli che non ha, presi da altri caratteri Noto e ridotti a una casella.

Uso: python3 simboli.py NotoSansMono.ttf NotoSansSymbols2-Regular.ttf NotoSansSymbols-Regular.ttf
Richiede fontTools. Le versioni sono in README.md.
"""

import sys

from fontTools.pens.recordingPen import DecomposingRecordingPen
from fontTools.pens.transformPen import TransformPen
from fontTools.pens.ttGlyphPen import TTGlyphPen
from fontTools.ttLib import TTFont

# Simboli tecnici, figure, simboli vari, segni di spunta e stelle, Braille, frecce e forme.
RANGES = [(0x2300, 0x23FF), (0x25A0, 0x27BF), (0x2800, 0x28FF), (0x2B00, 0x2B5F)]


def main(target_path, *source_paths):
    # Le date nel file non devono dipendere da quando si esegue.
    target = TTFont(target_path, recalcTimestamp=False)
    known = target.getBestCmap()
    width = target["hmtx"][known[ord("a")]][0]
    glyphs = target["glyf"]
    order = target.getGlyphOrder()
    for path in source_paths:
        source = TTFont(path)
        assert source["head"].unitsPerEm == target["head"].unitsPerEm
        outlines = source.getGlyphSet()
        for code, name in sorted(source.getBestCmap().items()):
            if code in known or not any(first <= code <= last for first, last in RANGES):
                continue
            advance = source["hmtx"][name][0]
            shape = source["glyf"][name]
            if advance == 0:
                continue
            scale = min(1, width / advance)
            # Il centro resta alla stessa altezza.
            middle = (shape.yMin + shape.yMax) / 2 if shape.numberOfContours else 0
            place = (scale, 0, 0, scale, (width - advance * scale) / 2, middle * (1 - scale))
            drawing = DecomposingRecordingPen(outlines)
            outlines[name].draw(drawing)
            pen = TTGlyphPen(None)
            drawing.replay(TransformPen(pen, place))
            new = f"simbolo{code:04X}"
            order.append(new)
            glyphs.glyphs[new] = pen.glyph()
            glyphs.glyphs[new].recalcBounds(glyphs)
            target["hmtx"][new] = (width, getattr(glyphs.glyphs[new], "xMin", 0))
            for table in target["cmap"].tables:
                if table.isUnicode():
                    table.cmap[code] = new
            known[code] = new
    target.setGlyphOrder(order)
    # Tutte le lettere sono larghe uguale con ogni peso: qui non c'è nulla da variare.
    if "HVAR" in target:
        del target["HVAR"]
    target.save(target_path)
    print(f"{len(order)} segni")


main(*sys.argv[1:])
