#!/usr/bin/env bash
# Regenerates the User Guide screenshots from the real application (docs/user-guide/screenshots/README.md).
#
#   scripts/capture-screens.sh [--out DIR] [--themes "dark light"] [--scales "1 2"] [--only a,b,c]
#                              [--window WxH] [--no-build]
#
# Builds the debug binary, then runs it once per theme and scale under Xvfb with a software Vulkan
# adapter (lavapipe); `stokesfoam --capture-screens` writes one PNG per screen state. Linux only.
# --window runs the window at another size in points (default 1600x1000, the guide's; for the
# layout-floor check, e.g. 1024x768) and cuts no close-ups.
# Environment: CARGO_TARGET_DIR (where the binary is built), SCREENS_OUT (same as --out).
set -euo pipefail

root="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
out="${SCREENS_OUT:-$root/docs/user-guide/src/img/screens}"
themes="dark light"
scales="1 2"
only=""
window=""
build=1

while [ $# -gt 0 ]; do
  case "$1" in
    --out) out="$2"; shift 2 ;;
    --themes) themes="$2"; shift 2 ;;
    --scales) scales="$2"; shift 2 ;;
    --only) only="$2"; shift 2 ;;
    --window) window="$2"; shift 2 ;;
    --no-build) build=0; shift ;;
    -h|--help) sed -n '2,12p' "$0"; exit 0 ;;
    *) echo "Unknown option '$1'. Run $0 --help." >&2; exit 2 ;;
  esac
done

for tool in xvfb-run; do
  command -v "$tool" >/dev/null || { echo "$tool is missing. Install it: apt-get install -y xvfb" >&2; exit 1; }
done
if ! ls /usr/share/vulkan/icd.d/lvp_icd*.json >/dev/null 2>&1; then
  echo "No software Vulkan driver (lavapipe) found. Install it: apt-get install -y mesa-vulkan-drivers libvulkan1" >&2
  exit 1
fi

target="${CARGO_TARGET_DIR:-$root/target}"
if [ "$build" = 1 ]; then
  (cd "$root" && CARGO_TARGET_DIR="$target" cargo build -p app)
fi
bin="$target/debug/stokesfoam"
[ -x "$bin" ] || { echo "$bin was not built. Run without --no-build." >&2; exit 1; }

# A runtime dir for the display, and no desktop scale factor: the window is 1600 x 1000 points at scale 1.
runtime="$(mktemp -d)"
trap 'rm -rf "$runtime"' EXIT
chmod 700 "$runtime"
export XDG_RUNTIME_DIR="$runtime" WINIT_X11_SCALE_FACTOR=1 WGPU_BACKEND=vulkan
export VK_ICD_FILENAMES="$(ls /usr/share/vulkan/icd.d/lvp_icd*.json | head -n 1)"
# The window's own (scratch) paths and the log's startup line are all it shows; no user data is read.
unset HOME_OVERRIDE

failed=0
for scale in $scales; do
  for theme in $themes; do
    echo "== theme $theme, scale $scale =="
    args=(--capture-screens "$out" --capture-theme "$theme" --capture-scale "$scale")
    [ -n "$only" ] && args+=(--capture-only "$only")
    [ -n "$window" ] && args+=(--capture-window "$window")
    # 3200 x 2000 (3840 x 2160 for --window 1920x1080) needs a display at least that big at scale 2.
    xvfb-run -a -s "-screen 0 4000x2400x24" "$bin" "${args[@]}" || failed=1
  done
done

if command -v oxipng >/dev/null; then
  find "$out" -name '*.png' -print0 | xargs -0 -r oxipng -q --strip safe -o 4
elif command -v pngquant >/dev/null; then
  echo "oxipng not found; PNGs are left as written (pngquant would lose colours, so it is not used)."
fi

exit "$failed"
