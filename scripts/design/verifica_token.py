#!/usr/bin/env python3
"""Verifica i token del Design System: struttura, completezza e contrasto.

Usa solo la libreria standard. Esce con codice 1 se trova errori.
"""

import json
import re
import sys
from pathlib import Path

TOKEN_DIR = Path(__file__).resolve().parents[2] / "docs/design/design-system"

# (primo piano, sfondo, soglia, verificare anche dietro al vetro)
CONTRAST_RULES = [
    ("text", "surface", 4.5, True),
    ("text-secondary", "surface", 4.5, True),
    ("link", "surface", 4.5, True),
    ("success", "surface", 4.5, True),
    ("warning", "surface", 4.5, True),
    ("danger", "surface", 4.5, True),
    ("control-border", "surface", 3.0, True),
    ("text", "surface-raised", 4.5, False),
    ("text-secondary", "surface-raised", 4.5, False),
    ("success", "surface-raised", 4.5, False),
    ("text", "field", 4.5, False),
    ("text-secondary", "field", 4.5, False),
    ("text", "selection", 4.5, False),
    ("text", "bar", 4.5, True),
    ("accent-on", "accent", 4.5, False),
]
# Colore e materiale di ogni superficie che sta sopra lo sfondo.
MATERIALS = {"surface": (("surface", "window"), ("panel", "panel")), "bar": (("bar", "bar"),)}
MODES = {"light", "dark"}
ALIAS = re.compile(r"^\{([^{}]+)\}$")


def leaves(node, path=(), kind=None):
    """Restituisce (percorso, tipo, valore) per ogni token."""
    kind = node.get("$type", kind)
    if "$value" in node:
        yield ".".join(path), kind, node["$value"]
        return
    for key, child in node.items():
        if not key.startswith("$"):
            yield from leaves(child, (*path, key), kind)


def rgb(value):
    text = value["hex"]
    return tuple(int(text[i : i + 2], 16) for i in (1, 3, 5))


def luminance(color):
    def linear(channel):
        channel /= 255
        return channel / 12.92 if channel <= 0.04045 else ((channel + 0.055) / 1.055) ** 2.4

    red, green, blue = map(linear, color)
    return 0.2126 * red + 0.7152 * green + 0.0722 * blue


def contrast(first, second):
    high, low = sorted((luminance(first), luminance(second)), reverse=True)
    return (high + 0.05) / (low + 0.05)


def blend(front, back, alpha):
    return tuple(f * alpha + b * (1 - alpha) for f, b in zip(front, back))


def check_color(name, value, errors):
    if not re.fullmatch(r"#[0-9a-f]{6}", value.get("hex", "")):
        errors.append(f"{name}: hex mancante o non valido")
        return
    if any(abs(c * 255 - h) > 0.6 for c, h in zip(value["components"], rgb(value))):
        errors.append(f"{name}: components e hex non coincidono")


def check_theme(theme, tokens, errors):
    meta = theme["$extensions"]["os.nova.theme"]
    name = meta["id"]
    if meta["mode"] not in MODES:
        errors.append(f"{name}: modalità sconosciuta {meta['mode']!r}")
    text = meta["contrast-backdrop"]
    backdrop = tuple(int(text[i : i + 2], 16) for i in (1, 3, 5))
    lowest = None
    for front, back, minimum, over_glass in CONTRAST_RULES:
        front_rgb, back_rgb = rgb(tokens[f"color.{front}"]), rgb(tokens[f"color.{back}"])
        cases = {"solido": back_rgb}
        if over_glass:
            for source, material in MATERIALS[back]:
                glass = blend(rgb(tokens[f"color.{source}"]), backdrop, tokens[f"material.{material}"])
                cases[f"vetro {source}"] = glass
                if source == "surface":
                    # Titolo e barra laterale sono velature sopra alla finestra.
                    for region in ("titlebar", "sidebar"):
                        tint = rgb(tokens[f"color.{region}"])
                        alpha = tokens["material.tint"]
                        cases[region] = blend(tint, back_rgb, alpha)
                        cases[f"vetro {region}"] = blend(tint, glass, alpha)
                if source == "panel":
                    cases[source] = rgb(tokens["color.panel"])
        for case, surface in cases.items():
            ratio = contrast(front_rgb, surface)
            margin = ratio / minimum
            lowest = min(lowest or (margin,), (margin, f"{front} su {back}, {case}: {ratio:.2f}"))
            if ratio < minimum:
                errors.append(
                    f"{name}: {front} su {back} ({case}) {ratio:.2f}:1, minimo {minimum}:1"
                )
    print(f"{meta['name']}: {len(tokens)} token; margine minore: {lowest[1]}")


def main():
    errors = []
    base = json.loads((TOKEN_DIR / "base.tokens.json").read_text(encoding="utf-8"))
    base_tokens = {path: value for path, _, value in leaves(base)}
    themes = [
        json.loads(path.read_text(encoding="utf-8"))
        for path in sorted(TOKEN_DIR.glob("*.theme.tokens.json"))
    ]
    if not themes:
        errors.append("nessun tema trovato")

    expected = None
    for document in [base, *themes]:
        for path, kind, value in leaves(document):
            if kind is None:
                errors.append(f"{path}: tipo mancante")
            if kind == "color":
                check_color(path, value, errors)
            if isinstance(value, dict):
                for item in value.values():
                    match = ALIAS.match(item) if isinstance(item, str) else None
                    if match and match[1] not in base_tokens:
                        errors.append(f"{path}: riferimento inesistente {match[1]}")

    for theme in themes:
        name = theme["$extensions"]["os.nova.theme"]["id"]
        tokens = {path: value for path, _, value in leaves(theme)}
        if expected is None:
            expected = set(tokens)
        difference = expected ^ set(tokens)
        if difference:
            errors.append(f"{name}: token non allineati agli altri temi: {sorted(difference)}")
            continue
        check_theme(theme, tokens, errors)

    for error in errors:
        print(f"ERRORE {error}", file=sys.stderr)
    return 1 if errors else 0


if __name__ == "__main__":
    sys.exit(main())
