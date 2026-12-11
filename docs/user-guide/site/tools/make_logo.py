#!/usr/bin/env python3
"""Maintainer tool: regenerate the logo files (mark + outlined wordmark).

The mark: three streamlines deflected by a body, drawn with one stroke width like the app's icon
set, in the app's accent/ink tokens. The wordmark is Inter SemiBold converted to outlines so it
renders identically everywhere (no font dependency). Outputs are committed.

    python3 docs/user-guide/site/tools/make_logo.py
"""
import pathlib

from fontTools.pens.svgPathPen import SVGPathPen
from fontTools.pens.transformPen import TransformPen
from fontTools.ttLib import TTFont

SITE = pathlib.Path(__file__).resolve().parents[1]
INTER = "/usr/share/fonts/opentype/inter/Inter-SemiBold.otf"

# app tokens (crates/app/src/theme.rs)
DARK = dict(paper="#15171A", ink="#E6E8EA", accent="#4FA8D8")
LIGHT = dict(paper="#F1F3F4", ink="#1B1E21", accent="#1E6FA3")

MARK_STREAMS = (
    '<path d="M6 17H22C32 17 33 12 40 12C47 12 49 17 58 17"/>'
    '<path d="M6 47H22C32 47 33 52 40 52C47 52 49 47 58 47"/>'
    '<path d="M6 32H20M52 32H58"/>'
)


def mark_svg(ink: str, accent: str, sw: float = 3.5) -> str:
    return (f'<g fill="none" stroke="{accent}" stroke-width="{sw}" stroke-linecap="round" '
            f'stroke-linejoin="round">{MARK_STREAMS}</g>'
            f'<circle cx="37" cy="32" r="8.5" fill="{ink}"/>')


def outline(text: str, size: float, tracking: float = 0.0):
    font = TTFont(INTER)
    gs, cmap, hmtx = font.getGlyphSet(), font.getBestCmap(), font["hmtx"]
    upm = font["head"].unitsPerEm
    k = size / upm
    x = 0.0
    paths = []
    for ch in text:
        name = cmap[ord(ch)]
        pen = SVGPathPen(gs, ntos=lambda v: f"{v:.2f}".rstrip("0").rstrip("."))
        gs[name].draw(TransformPen(pen, (k, 0, 0, -k, x, 0)))
        paths.append(pen.getCommands())
        x += hmtx[name][0] * k + tracking
    return " ".join(paths), x - tracking


def main() -> None:
    size = 40.0
    a_path, a_w = outline("Stokes", size, -0.4)
    b_path, b_w = outline("FOAM", size, -0.4)
    gap = 0.0
    total_w = a_w + gap + b_w
    cap_top = size * 0.73
    # wordmark viewBox: 0 -cap .. descender; keep a little room for 'k' ascender
    wm_vb = f"0 {-size * 0.80:.1f} {total_w:.1f} {size * 1.0:.1f}"
    (SITE / "templates/partials").mkdir(parents=True, exist_ok=True)

    # inline header logo: mark + wordmark, themed through CSS variables
    inline = (
        f'<svg class="logo" xmlns="http://www.w3.org/2000/svg" viewBox="0 0 {64 + 12 + total_w * 64 / 64:.1f} 64" '
        f'role="img" aria-label="StokesFOAM" focusable="false">'
        f'<g class="logo-mark" fill="none" stroke="var(--accent)" stroke-width="3.5" stroke-linecap="round" '
        f'stroke-linejoin="round">{MARK_STREAMS}</g><circle class="logo-body" cx="37" cy="32" r="8.5" fill="var(--ink)"/>'
        f'<g transform="translate(76 43.5)"><path class="logo-w1" fill="var(--ink)" d="{a_path}"/>'
        f'<path class="logo-w2" fill="var(--accent)" transform="translate({a_w + gap:.2f} 0)" d="{b_path}"/></g></svg>'
    )
    (SITE / "templates/partials/logo.svg.html").write_text(inline + "\n", encoding="utf-8")

    def standalone(c: dict, bg: bool) -> str:
        w = 76 + total_w
        rect = f'<rect width="{w:.1f}" height="64" rx="8" fill="{c["paper"]}"/>' if bg else ""
        return (f'<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 {w:.1f} 64" role="img" '
                f'aria-label="StokesFOAM">{rect}{mark_svg(c["ink"], c["accent"])}'
                f'<g transform="translate(76 43.5)"><path fill="{c["ink"]}" d="{a_path}"/>'
                f'<path fill="{c["accent"]}" transform="translate({a_w:.2f} 0)" d="{b_path}"/></g></svg>\n')

    img = SITE / "static/img"
    img.mkdir(parents=True, exist_ok=True)
    (img / "logo-light.svg").write_text(standalone(LIGHT, False), encoding="utf-8")
    (img / "logo-dark.svg").write_text(standalone(DARK, False), encoding="utf-8")
    fav = (f'<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 64 64"><title>StokesFOAM</title>'
           f'<rect width="64" height="64" rx="12" fill="{DARK["paper"]}"/>{mark_svg(DARK["ink"], DARK["accent"], 4)}</svg>\n')
    (img / "favicon.svg").write_text(fav, encoding="utf-8")
    print("logo files written; wordmark width", round(total_w, 1))


if __name__ == "__main__":
    main()
