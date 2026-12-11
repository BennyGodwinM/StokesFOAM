"""Design tokens: parsed from the app's theme.rs (single source of truth) + derived web tokens.

`python3 docs/user-guide/build.py --check-contrast` prints the whole contrast table.
The build fails if any foreground/background pair misses its WCAG 2.2 threshold
(4.5:1 body text, 3:1 non-text UI) -- CLAUDE.md "Contrast".
"""
from __future__ import annotations

import re

from .common import THEME_RS, BuildError

Rgb = tuple[int, int, int]

TOKEN_FIELDS = ("paper", "fill", "line", "mid", "ink", "accent", "on_accent", "control", "error",
                "warn", "viewport_bg", "viewport_text", "mesh_surface", "mesh_highlight",
                "cut_plane", "pick_marker")


def parse_theme_rs() -> dict[str, dict[str, Rgb]]:
    if not THEME_RS.exists():
        raise BuildError(f"{THEME_RS} not found: the guide's colours come from the app's theme tokens")
    src = THEME_RS.read_text(encoding="utf-8")
    out: dict[str, dict[str, Rgb]] = {}
    for name in ("DARK", "LIGHT"):
        m = re.search(rf"pub const {name}: Tokens = Tokens \{{(.*?)\n\}};", src, re.S)
        if not m:
            raise BuildError(f"could not find `pub const {name}: Tokens` in theme.rs")
        body = re.sub(r"//[^\n]*", "", m.group(1))
        toks: dict[str, Rgb] = {}
        for fm in re.finditer(r"(\w+):\s*\(\s*0x([0-9A-Fa-f]{2}),\s*0x([0-9A-Fa-f]{2}),\s*0x([0-9A-Fa-f]{2})\s*\)",
                              body):
            toks[fm.group(1)] = (int(fm.group(2), 16), int(fm.group(3), 16), int(fm.group(4), 16))
        missing = [f for f in TOKEN_FIELDS if f not in toks]
        if missing:
            raise BuildError(f"theme.rs {name} is missing tokens {missing}; update the guide's token parser")
        out[name.lower()] = toks
    return out


def hexs(c: Rgb) -> str:
    return "#%02X%02X%02X" % c


def mix(a: Rgb, b: Rgb, t: float) -> Rgb:
    """t of `a` over `b` (t=0 gives b)."""
    return tuple(round(a[i] * t + b[i] * (1 - t)) for i in range(3))  # type: ignore[return-value]


def luminance(c: Rgb) -> float:
    def ch(v: int) -> float:
        v = v / 255.0
        return v / 12.92 if v <= 0.03928 else ((v + 0.055) / 1.055) ** 2.4
    return 0.2126 * ch(c[0]) + 0.7152 * ch(c[1]) + 0.0722 * ch(c[2])


def contrast(a: Rgb, b: Rgb) -> float:
    la, lb = luminance(a) + 0.05, luminance(b) + 0.05
    return la / lb if la > lb else lb / la


# Syntax-highlighting colours (not part of theme.rs; chosen to hold 4.5:1 on the code background).
SYNTAX = {
    "dark": {
        "kw": (0x6C, 0xB9, 0xE3), "str": (0x93, 0xD5, 0x93), "num": (0xFF, 0xB8, 0x4D),
        "com": (0x9B, 0xA3, 0xAA), "fn": (0xC8, 0xAE, 0xFF), "typ": (0x5E, 0xD3, 0xCB),
        "op": (0xE6, 0xE8, 0xEA), "err": (0xFF, 0x8A, 0x80), "pre": (0xE0, 0xA8, 0x8A),
    },
    "light": {
        "kw": (0x1E, 0x6F, 0xA3), "str": (0x1B, 0x69, 0x2C), "num": (0x8A, 0x4B, 0x00),
        "com": (0x5B, 0x63, 0x68), "fn": (0x6B, 0x3A, 0xA6), "typ": (0x0A, 0x69, 0x64),
        "op": (0x1B, 0x1E, 0x21), "err": (0xB0, 0x1E, 0x1E), "pre": (0x9A, 0x3C, 0x12),
    },
}


def derive(t: dict[str, Rgb], mode: str) -> dict[str, Rgb]:
    """Web tokens derived from the app tokens (only mixes of existing tokens + syntax colours)."""
    d = dict(t)
    d["hairline"] = mix(t["line"], t["fill"], 0.40)           # decorative dividers (not required 3:1)
    d["control_hover"] = mix(t["line"], t["control"], 0.18)
    d["tint_accent"] = mix(t["accent"], t["fill"], 0.10)
    d["tint_warn"] = mix(t["warn"], t["fill"], 0.10)
    d["tint_error"] = mix(t["error"], t["fill"], 0.10)
    d["tint_neutral"] = t["control"]
    d["code_bg"] = t["control"] if mode == "light" else mix(t["paper"], t["fill"], 0.55)
    for k, v in SYNTAX[mode].items():
        d[f"syn_{k}"] = v
    return d


# (foreground, background, minimum ratio, what it is)
def checks(mode: str) -> list[tuple[str, str, float, str]]:
    body, ui = 4.5, 3.0
    c = [
        ("ink", "paper", body, "body text on page background"),
        ("ink", "fill", body, "body text on reading surface"),
        ("mid", "paper", body, "secondary text on page background"),
        ("mid", "fill", body, "secondary text on reading surface"),
        ("mid", "control", body, "secondary text on control"),
        ("ink", "control", body, "text on control"),
        ("accent", "fill", body, "link text on reading surface"),
        ("accent", "paper", body, "link text / current item on page background"),
        ("accent", "control", ui, "focus ring against control"),
        ("on_accent", "accent", body, "text on accent fill (selected item, primary button)"),
        ("error", "fill", body, "error text"), ("error", "paper", body, "error text on paper"),
        ("warn", "fill", body, "warning text"), ("warn", "paper", body, "warning text on paper"),
        ("line", "fill", ui, "control boundary on reading surface"),
        ("line", "paper", ui, "control boundary on page background"),
        ("accent", "fill", ui, "focus ring / current marker on reading surface"),
        ("accent", "paper", ui, "focus ring on page background"),
        ("accent", "tint_accent", body, "note title on its tint"),
        ("ink", "tint_accent", body, "note text on its tint"),
        ("warn", "tint_warn", body, "warning title on its tint"),
        ("ink", "tint_warn", body, "warning text on its tint"),
        ("error", "tint_error", body, "danger title on its tint"),
        ("ink", "tint_error", body, "danger text on its tint"),
        ("ink", "code_bg", body, "code text"), ("mid", "code_bg", body, "code secondary text"),
        ("accent", "code_bg", body, "link in code surface"),
        ("viewport_text", "viewport_bg", body, "text on the viewport canvas"),
    ]
    for k in SYNTAX["dark"]:
        c.append((f"syn_{k}", "code_bg", body, f"syntax colour {k} on code background"))
    c.append(("line", "code_bg", ui, "code block boundary"))
    return c


def check_all(toks: dict[str, dict[str, Rgb]]) -> tuple[list[str], list[str]]:
    """Returns (report lines, failures)."""
    lines, failures = [], []
    for mode in ("light", "dark"):
        d = derive(toks[mode], mode)
        lines.append(f"-- {mode} theme")
        for fg, bg, need, what in checks(mode):
            r = contrast(d[fg], d[bg])
            ok = r >= need
            lines.append(f"  {'ok  ' if ok else 'FAIL'} {r:5.2f}:1 (need {need}) {fg} {hexs(d[fg])} on {bg} "
                         f"{hexs(d[bg])} - {what}")
            if not ok:
                failures.append(f"{mode}: {fg} on {bg} is {r:.2f}:1, needs {need}:1 ({what})")
    return lines, failures


def css_block(d: dict[str, Rgb], mode: str) -> str:
    names = {
        "paper": "paper", "fill": "fill", "line": "line", "mid": "mid", "ink": "ink",
        "accent": "accent", "on_accent": "on-accent", "control": "control", "error": "error",
        "warn": "warn", "viewport_bg": "viewport-bg", "viewport_text": "viewport-text",
        "mesh_surface": "mesh-surface", "mesh_highlight": "mesh-highlight", "cut_plane": "cut-plane",
        "pick_marker": "pick-marker", "hairline": "hairline", "control_hover": "control-hover",
        "tint_accent": "tint-accent", "tint_warn": "tint-warn", "tint_error": "tint-error",
        "tint_neutral": "tint-neutral", "code_bg": "code-bg",
    }
    rows = [f"  --{css}: {hexs(d[key])};" for key, css in names.items()]
    rows += [f"  --syn-{k}: {hexs(d[f'syn_{k}'])};" for k in SYNTAX[mode]]
    rows.append(f"  color-scheme: {mode};")
    return "\n".join(rows)


def tokens_css(toks: dict[str, dict[str, Rgb]]) -> str:
    light = derive(toks["light"], "light")
    dark = derive(toks["dark"], "dark")
    return (
        "/* GENERATED by the guide build from crates/app/src/theme.rs (DARK/LIGHT). Do not edit. */\n"
        ":root {\n" + css_block(light, "light") + "\n}\n"
        "@media (prefers-color-scheme: dark) {\n  :root:not([data-theme=\"light\"]) {\n"
        + css_block(dark, "dark").replace("\n  ", "\n    ").replace("  --paper", "    --paper", 1)
        + "\n  }\n}\n"
        ":root[data-theme=\"dark\"] {\n" + css_block(dark, "dark") + "\n}\n"
        "@media print {\n  :root, :root[data-theme] {\n"
        + css_block(light, "light").replace("\n  ", "\n    ").replace("  --paper", "    --paper", 1)
        + "\n  }\n}\n"
    )
