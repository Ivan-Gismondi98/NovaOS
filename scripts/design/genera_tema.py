#!/usr/bin/env python3
"""Genera le costanti Rust di nova-theme dai token del Design System.

Uso: genera_tema.py [--check]. Con --check non scrive nulla ed esce con codice 1
se il file generato non corrisponde ai token. Richiede rustfmt.
"""

import json
import subprocess
import sys
from pathlib import Path

from verifica_token import TOKEN_DIR, leaves, rgb

OUTPUT = Path(__file__).resolve().parents[2] / "graphics/nova-theme/src/generated.rs"
THEMES = ("pure", "cosmic", "deep-blue")
DOCK = {"bottom": "Bottom", "side": "Side"}
INDICATOR = {"dot": "Dot", "line": "Line"}
QUICK_TILE = {
    "tile-outside": "TileOutside",
    "circle-outside": "CircleOutside",
    "tile-inside": "TileInside",
}


def ident(path):
    return path.replace(".", "_").replace("-", "_")


def number(value):
    return repr(float(value))


def color(value):
    alpha = round(value.get("alpha", 1) * 255)
    return "Color::rgba({}, {}, {}, {})".format(*rgb(value), alpha)


def shadow(value):
    fields = (("offset_x", "offsetX"), ("offset_y", "offsetY"), ("blur", "blur"), ("spread", "spread"))
    lengths = "".join(f"{name}: {number(value[key]['value'])}, " for name, key in fields)
    return f"Shadow {{ color: {color(value['color'])}, {lengths} }}"


def group(tokens, prefix, write):
    return "".join(
        f"{ident(path.removeprefix(prefix))}: {write(value)}, "
        for path, value in tokens.items()
        if path.startswith(prefix)
    )


def base_constants(base):
    for path, kind, value in leaves(base):
        name = ident(path).upper()
        if kind == "dimension":
            yield f"pub const {name}: f32 = {number(value['value'])};"
        elif kind == "color":
            yield f"pub const {name}: Color = {color(value)};"
        elif kind == "duration":
            yield f"pub const {name}: Milliseconds = Milliseconds({value['value']});"
        elif kind == "cubicBezier":
            yield f"pub const {name}: CubicBezier = CubicBezier::new({', '.join(map(number, value))});"
        elif kind == "number":
            yield f"pub const {name}: f32 = {number(value)};"
        elif kind == "fontFamily":
            yield f"pub const {name}: &[&str] = &{json.dumps(value)};"
        elif kind == "typography":
            size = value["fontSize"]["value"]
            family = ident(value["fontFamily"].strip("{}")).upper()
            yield (
                f"pub const {name}: TextStyle = TextStyle {{ family: {family}, size: {number(size)}, "
                f"line_height: {number(round(size * value['lineHeight']))}, weight: {value['fontWeight']} }};"
            )
        else:
            raise ValueError(f"tipo di token non gestito: {path} ({kind})")


def theme_constant(theme):
    meta = theme["$extensions"]["os.nova.theme"]
    tokens = {path: value for path, _, value in leaves(theme)}
    backdrop = meta["contrast-backdrop"]
    materials = {k: v for k, v in tokens.items() if k != "material.solid"}
    return f"""
        pub const {ident(meta['id']).upper()}: Theme = Theme {{
            id: ThemeId({json.dumps(meta['id'])}),
            name: {json.dumps(meta['name'])},
            mode: Mode::{meta['mode'].capitalize()},
            suggested_dock: DockPlacement::{DOCK[meta['dock-suggested']]},
            running_indicator: RunningIndicator::{INDICATOR[meta['running-indicator']]},
            quick_tile: QuickTile::{QUICK_TILE[meta['quick-tile']]},
            colors: Colors {{ {group(tokens, 'color.', color)} }},
            folder: FolderColors {{ {group(tokens, 'icon.folder-', color)} }},
            materials: Materials {{ {group(materials, 'material.', number)} }},
            shadows: Shadows {{ {group(tokens, 'shadow.', shadow)} }},
            dock_radius: {number(tokens['radius.dock']['value'])},
            glow: {number(tokens['glow.strength'])},
            contrast_backdrop: {color({'hex': backdrop})},
        }};"""


def linear_table():
    """Da sRGB a luce lineare: `powf` non è disponibile senza libreria standard."""
    values = (c / 12.92 if c <= 0.04045 else ((c + 0.055) / 1.055) ** 2.4 for c in (i / 255 for i in range(256)))
    return ", ".join(f"{value:.6f}" for value in values)


def generate():
    base = json.loads((TOKEN_DIR / "base.tokens.json").read_text(encoding="utf-8"))
    themes = [
        json.loads((TOKEN_DIR / f"{name}.theme.tokens.json").read_text(encoding="utf-8"))
        for name in THEMES
    ]
    names = ", ".join(ident(name).upper() for name in THEMES)
    source = f"""//! Generato da `scripts/design/genera_tema.py`: non modificare a mano.

        /// Misure, caratteri e movimento comuni ai temi. Le lunghezze sono in pixel logici.
        pub mod base {{
            use crate::{{Color, CubicBezier, Milliseconds, TextStyle}};
            {chr(10).join(base_constants(base))}
        }}

        /// Temi ufficiali.
        pub mod themes {{
            use crate::{{
                Color, Colors, DockPlacement, FolderColors, Materials, Mode, QuickTile,
                RunningIndicator, Shadow, Shadows, Theme, ThemeId,
            }};
            {"".join(map(theme_constant, themes))}

            pub const ALL: &[Theme] = &[{names}];
        }}

        #[rustfmt::skip]
        pub(crate) const SRGB_TO_LINEAR: [f32; 256] = [{linear_table()}];
    """
    command = ["rustfmt", "--edition", "2024"]
    return subprocess.run(command, input=source, text=True, capture_output=True, check=True).stdout


def main():
    source = generate()
    if "--check" not in sys.argv[1:]:
        OUTPUT.write_text(source, encoding="utf-8")
        return 0
    if OUTPUT.read_text(encoding="utf-8") == source:
        print("nova-theme è allineato ai token.")
        return 0
    print("ERRORE nova-theme non corrisponde ai token: eseguire genera_tema.py", file=sys.stderr)
    return 1


if __name__ == "__main__":
    sys.exit(main())
