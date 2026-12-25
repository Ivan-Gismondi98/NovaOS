#!/usr/bin/env python3
"""Genera gli sfondi provvisori dei tre temi come SVG originali e ripetibili."""

import random
from pathlib import Path

OUTPUT = Path(__file__).resolve().parents[2] / "docs/design/wallpapers"
WIDTH, HEIGHT = 1920, 1080


def ridge(rng, base, height, peaks, roughness=0.5):
    """Profilo montuoso per suddivisione del punto medio."""
    points = [(x * WIDTH, base - y * height) for x, y in peaks]
    offset = height * 0.11
    for _ in range(6):
        refined = [points[0]]
        for (x1, y1), (x2, y2) in zip(points, points[1:]):
            middle = ((x1 + x2) / 2, (y1 + y2) / 2 + rng.uniform(-offset, offset))
            refined += [middle, (x2, y2)]
        points, offset = refined, offset * roughness
    return points


def polygon(points, bottom, fill):
    body = " ".join(f"{x:.0f},{y:.0f}" for x, y in points)
    return f'<polygon fill="{fill}" points="0,{bottom} {body} {WIDTH},{bottom}"/>'


def facets(rng, points, light, shade, depth):
    """Versanti in luce e in ombra lungo la cresta."""
    result = []
    step = 2
    for i in range(0, len(points) - step, step):
        (x1, y1), (x2, y2) = points[i], points[i + step]
        fall = depth * rng.uniform(0.2, 1)
        color = light if y2 < y1 else shade
        x3 = (x1 + x2) / 2 + rng.uniform(-26, 26)
        result.append(
            f'<polygon fill="{color}" opacity="{rng.uniform(0.15, 0.6):.2f}" '
            f'points="{x1:.0f},{y1:.0f} {x2:.0f},{y2:.0f} {x3:.0f},{max(y1, y2) + fall:.0f}"/>'
        )
    return "".join(result)


def stars(rng, count, limit):
    return "".join(
        f'<circle cx="{rng.uniform(0, WIDTH):.0f}" cy="{rng.uniform(0, limit):.0f}" '
        f'r="{rng.choice((0.7, 0.7, 1, 1.5))}" fill="#DCEBFF" opacity="{rng.uniform(0.3, 1):.2f}"/>'
        for _ in range(count)
    )


def gradient(name, *stops):
    body = "".join(f'<stop offset="{o}" stop-color="{c}" stop-opacity="{a}"/>' for o, c, a in stops)
    return f'<linearGradient id="{name}" x1="0" y1="0" x2="0" y2="1">{body}</linearGradient>'


def planet(cx, cy, radius, rim, body):
    return (
        f'<circle cx="{cx}" cy="{cy}" r="{radius + 6}" fill="none" stroke="{rim}" stroke-width="26" '
        f'opacity=".55" filter="url(#soft)"/><circle cx="{cx}" cy="{cy}" r="{radius}" fill="{body}"/>'
        f'<circle cx="{cx}" cy="{cy}" r="{radius}" fill="url(#planet)"/>'
        f'<circle cx="{cx}" cy="{cy}" r="{radius}" fill="none" stroke="#BFE6FF" stroke-width="3" opacity=".8"/>'
    )


def towers(rng, center, base, color, glow):
    result = []
    for _ in range(26):
        x = rng.gauss(center, 95)
        height = max(40, 330 * (1 - abs(x - center) / 260)) * rng.uniform(0.5, 1)
        half = rng.uniform(5, 13)
        result.append(
            f'<polygon fill="{color}" points="{x - half:.0f},{base} {x - half * 0.7:.0f},{base - height * 0.7:.0f} '
            f'{x:.0f},{base - height:.0f} {x + half * 0.7:.0f},{base - height * 0.7:.0f} {x + half:.0f},{base}"/>'
        )
        for _ in range(4):
            y = base - rng.uniform(0.05, 0.65) * height
            result.append(f'<rect x="{x - 1:.0f}" y="{y:.0f}" width="2" height="4" fill="{glow}" opacity=".8"/>')
    return "".join(result)


def water(rng, top, color, count=90):
    result = []
    for _ in range(count):
        y = top + (HEIGHT - top) * rng.random() ** 1.3
        width = rng.uniform(30, 220) * (0.4 + (y - top) / (HEIGHT - top))
        result.append(
            f'<rect x="{rng.uniform(-50, WIDTH):.0f}" y="{y:.0f}" width="{width:.0f}" height="1.5" '
            f'rx="1" fill="{color}" opacity="{rng.uniform(0.08, 0.35):.2f}"/>'
        )
    return "".join(result)


def document(title, definitions, body):
    return (
        f'<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 {WIDTH} {HEIGHT}" '
        f'preserveAspectRatio="xMidYMid slice">\n<title>{title}</title>\n<defs>{definitions}'
        '<filter id="soft" x="-50%" y="-50%" width="200%" height="200%"><feGaussianBlur stdDeviation="26"/></filter>'
        '<filter id="mist" x="-50%" y="-50%" width="200%" height="200%"><feGaussianBlur stdDeviation="60"/></filter>'
        f"</defs>\n{body}\n</svg>\n"
    )


def pure():
    rng = random.Random(7)
    far = ridge(rng, 640, 300, [(0, 0.45), (0.12, 0.62), (0.25, 0.5), (0.42, 0.72), (0.6, 0.55), (0.78, 0.7), (1, 0.5)])
    main = ridge(rng, 680, 560, [(0, 0.34), (0.13, 0.55), (0.24, 0.4), (0.36, 0.62), (0.47, 0.96), (0.56, 0.66), (0.64, 0.76), (0.78, 0.42), (0.9, 0.5), (1, 0.3)])
    near = ridge(rng, 730, 150, [(0, 0.7), (0.2, 0.45), (0.45, 0.6), (0.7, 0.35), (1, 0.8)])
    lake = 700
    scene = (
        polygon(far, lake, "#A9BCE6")
        + polygon(main, lake, "url(#rock)")
        + facets(rng, main, "#FFF3F2", "#6E8AC4", 95)
        + polygon(near, lake, "url(#forest)")
    )
    body = (
        f'<rect width="{WIDTH}" height="{HEIGHT}" fill="url(#sky)"/>'
        '<g filter="url(#mist)" opacity=".7"><ellipse cx="1500" cy="430" rx="620" ry="90" fill="#FFD9D2"/>'
        '<ellipse cx="380" cy="330" rx="520" ry="60" fill="#FFF"/></g>'
        f"{scene}"
        f'<g transform="translate(0 {2 * lake}) scale(1 -1)" opacity=".5">{scene}</g>'
        f'<rect y="{lake}" width="{WIDTH}" height="{HEIGHT - lake}" fill="url(#lake)"/>{water(rng, lake, "#FFFFFF")}'
    )
    definitions = (
        gradient("sky", (0, "#6E9CF0", 1), (0.35, "#B9D0FA", 1), (0.6, "#FBE3E4", 1), (1, "#F6D9DC", 1))
        + gradient("rock", (0, "#E9EDFB", 1), (0.45, "#8FA6D6", 1), (1, "#4F6AA6", 1))
        + gradient("forest", (0, "#4A6391", 1), (1, "#2D4570", 1))
        + gradient("lake", (0, "#A9C1F2", 0.45), (1, "#7E9FDE", 0.85))
    )
    return document("NOVA Pure, sfondo provvisorio", definitions, body)


def cosmic():
    rng = random.Random(21)
    far = ridge(rng, 700, 260, [(0, 0.75), (0.1, 0.9), (0.2, 0.5), (0.4, 0.35), (0.6, 0.3), (0.8, 0.5), (1, 0.7)])
    near = ridge(rng, 900, 210, [(0, 0.9), (0.15, 0.6), (0.35, 0.3), (0.6, 0.2), (0.8, 0.5), (1, 0.85)])
    body = (
        f'<rect width="{WIDTH}" height="{HEIGHT}" fill="url(#sky)"/>{stars(rng, 260, 620)}'
        '<g filter="url(#mist)"><ellipse cx="620" cy="210" rx="430" ry="70" fill="#A03BE0" opacity=".6" transform="rotate(24 620 210)"/>'
        '<ellipse cx="830" cy="330" rx="330" ry="46" fill="#FF6FC8" opacity=".5" transform="rotate(24 830 330)"/>'
        '<ellipse cx="380" cy="120" rx="330" ry="60" fill="#2B5BFF" opacity=".5" transform="rotate(24 380 120)"/></g>'
        + planet(1540, 640, 560, "#1E7BFF", "#07163F")
        + polygon(far, 760, "#1B1E55")
        + towers(rng, 1370, 760, "#0B1030", "#9CC8FF")
        + f'<rect y="745" width="{WIDTH}" height="{HEIGHT - 745}" fill="url(#lake)"/>'
        + water(rng, 750, "#B58CFF", 120)
        + '<path d="M640 1080C700 960 900 940 860 870S1080 800 1180 752" fill="none" stroke="#3AA0FF" stroke-width="16" filter="url(#soft)"/>'
        '<path d="M640 1080C700 960 900 940 860 870S1080 800 1180 752" fill="none" stroke="#9FD8FF" stroke-width="2.5" opacity=".8"/>'
        + polygon(near, HEIGHT, "url(#shore)")
    )
    definitions = (
        gradient("sky", (0, "#030A24", 1), (0.45, "#0C1650", 1), (0.7, "#3A2A86", 1), (1, "#5A2F8E", 1))
        + gradient("lake", (0, "#3B2A84", 1), (0.5, "#1A1550", 1), (1, "#070B26", 1))
        + gradient("shore", (0, "#0A0E2C", 0.95), (1, "#03050F", 1))
        + gradient("planet", (0, "#2E86FF", 0.55), (0.25, "#0B2C86", 0.35), (1, "#030A22", 0.9))
    )
    return document("NOVA Cosmic, sfondo provvisorio", definitions, body)


def deep_blue():
    rng = random.Random(33)
    main = ridge(rng, 720, 560, [(0, 0.5), (0.1, 0.62), (0.24, 0.97), (0.34, 0.6), (0.46, 0.4), (0.6, 0.22), (0.8, 0.2), (1, 0.32)])
    near = ridge(rng, 880, 230, [(0, 0.95), (0.18, 0.6), (0.4, 0.2), (0.62, 0.12), (0.82, 0.4), (1, 0.7)])
    body = (
        f'<rect width="{WIDTH}" height="{HEIGHT}" fill="url(#sky)"/>{stars(rng, 320, 640)}'
        '<g filter="url(#mist)"><ellipse cx="560" cy="190" rx="60" ry="330" fill="#1E6BFF" opacity=".45" transform="rotate(28 560 190)"/>'
        '<ellipse cx="1650" cy="620" rx="420" ry="60" fill="#E2A5B8" opacity=".45"/></g>'
        + planet(1060, 480, 400, "#1B74FF", "#061A44")
        + polygon(main, 740, "url(#rock)")
        + facets(rng, main, "#8FB4EE", "#0A1C46", 100)
        + towers(rng, 1430, 742, "#0A1A40", "#FFD9A8")
        + f'<rect y="735" width="{WIDTH}" height="{HEIGHT - 735}" fill="url(#lake)"/>'
        + water(rng, 740, "#7FB2FF", 130)
        + polygon(near, HEIGHT, "url(#shore)")
    )
    definitions = (
        gradient("sky", (0, "#020B26", 1), (0.4, "#0A2A6B", 1), (0.7, "#3E62AE", 1), (1, "#9C93B8", 1))
        + gradient("rock", (0, "#5B82C6", 1), (0.4, "#1D3B78", 1), (1, "#0A1B43", 1))
        + gradient("lake", (0, "#3C5FA6", 1), (0.4, "#12306D", 1), (1, "#051233", 1))
        + gradient("shore", (0, "#071638", 0.95), (1, "#020714", 1))
        + gradient("planet", (0, "#2C7DFF", 0.45), (0.4, "#0A2A72", 0.4), (1, "#04102E", 0.85))
    )
    return document("NOVA Deep Blue, sfondo provvisorio", definitions, body)


for name, build in (("pure", pure), ("cosmic", cosmic), ("deep-blue", deep_blue)):
    (OUTPUT / f"{name}-provvisorio.svg").write_text(build(), encoding="utf-8")
