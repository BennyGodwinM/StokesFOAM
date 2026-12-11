#!/usr/bin/env python3
"""Maintainer tool: regenerate the web fonts in site/static/fonts from system OTF/TTF files.

The generated .woff2 files are committed, so a normal build never runs this script.
Needs: pip install fonttools brotli; fonts-inter, fonts-jetbrains-mono and TeX Live's lm-math.

    python3 docs/user-guide/site/tools/make_fonts.py
"""
import pathlib
import subprocess
import sys

OUT = pathlib.Path(__file__).resolve().parents[1] / "static" / "fonts"
INTER = pathlib.Path("/usr/share/fonts/opentype/inter")
JB = pathlib.Path("/usr/share/fonts/truetype/jetbrains-mono")
LMM = pathlib.Path("/usr/share/texmf/fonts/opentype/public/lm-math/latinmodern-math.otf")

# Latin, Latin-1, Latin Extended-A, Greek, general punctuation, super/subscripts, currency,
# letterlike, arrows, math operators, box drawing, geometric shapes, check marks.
TEXT_RANGES = (
    "U+0020-007E,U+00A0-017F,U+0192,U+02C6,U+02DA,U+02DC,U+0370-03FF,U+2010-2027,U+2030-205E,"
    "U+2070-209F,U+20AC,U+2100-214F,U+2190-21FF,U+2200-22FF,U+2300-23FF,U+2500-259F,"
    "U+25A0-25FF,U+2713,U+2714,U+2715,U+2717,U+FEFF"
)
MATH_RANGES = (
    "U+0020-007E,U+00A0-00FF,U+0131,U+0237,U+02C6-02DC,U+0300-036F,U+0370-03FF,U+2010-205F,"
    "U+2070-209F,U+20D0-20FF,U+2100-214F,U+2190-23FF,U+25A0-25FF,U+27C0-27EF,U+27F0-27FF,"
    "U+2900-297F,U+2980-29FF,U+2A00-2AFF,U+1D400-1D7FF"
)

JOBS = [
    (INTER / "Inter-Regular.otf", "inter-400.woff2", TEXT_RANGES, "*"),
    (INTER / "Inter-Italic.otf", "inter-400i.woff2", TEXT_RANGES, "*"),
    (INTER / "Inter-SemiBold.otf", "inter-600.woff2", TEXT_RANGES, "*"),
    (INTER / "Inter-SemiBoldItalic.otf", "inter-600i.woff2", TEXT_RANGES, "*"),
    (JB / "JetBrainsMono-Regular.ttf", "jetbrains-mono-400.woff2", TEXT_RANGES, "calt,liga"),
    (JB / "JetBrainsMono-Italic.ttf", "jetbrains-mono-400i.woff2", TEXT_RANGES, "calt,liga"),
    (JB / "JetBrainsMono-Bold.ttf", "jetbrains-mono-700.woff2", TEXT_RANGES, "calt,liga"),
    (LMM, "latinmodern-math.woff2", MATH_RANGES, "*"),
]


def main() -> int:
    OUT.mkdir(parents=True, exist_ok=True)
    for src, name, ranges, features in JOBS:
        if not src.exists():
            print(f"missing source font: {src}", file=sys.stderr)
            return 1
        cmd = [
            sys.executable, "-m", "fontTools.subset", str(src),
            f"--unicodes={ranges}", f"--output-file={OUT / name}", "--flavor=woff2",
            f"--layout-features={features}", "--no-hinting", "--drop-tables+=DSIG",
            "--notdef-outline", "--no-glyph-names",
        ]
        subprocess.run(cmd, check=True)
        print(f"{name}: {(OUT / name).stat().st_size / 1024:.0f} KiB")
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
