#!/usr/bin/env bash
# Check that the version in Cargo.toml ([workspace.package] version) has a matching
# "## [X.Y.Z]" heading in CHANGELOG.md, and optionally that a release tag agrees.
#
# Usage:
#   scripts/check-version.sh              # Cargo.toml vs CHANGELOG.md
#   scripts/check-version.sh v0.1.0       # also: tag == Cargo.toml version
#   scripts/check-version.sh --release v0.1.0
#                                         # also: the heading is dated, not UNDER DEVELOPMENT
#
# Prints the version on stdout. Exit 0 = consistent, 1 = mismatch, 2 = bad invocation.
set -euo pipefail

root="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
cargo_toml="$root/Cargo.toml"
changelog="$root/CHANGELOG.md"

release=0
tag=""
while [ $# -gt 0 ]; do
  case "$1" in
    --release) release=1 ;;
    -h|--help) sed -n '2,11p' "$0"; exit 0 ;;
    v*) tag="$1" ;;
    *) echo "Error: unknown argument '$1'. Run 'scripts/check-version.sh --help'." >&2; exit 2 ;;
  esac
  shift
done

# version = "X.Y.Z" inside the [workspace.package] table.
# Strip CR so a CRLF checkout (Windows runners) reads the same.
version="$(tr -d '\r' < "$cargo_toml" | awk '
  /^\[/ { in_ws = ($0 == "[workspace.package]") ; next }
  in_ws && /^[[:space:]]*version[[:space:]]*=/ {
    match($0, /"[^"]+"/); print substr($0, RSTART + 1, RLENGTH - 2); exit
  }')"

if [ -z "$version" ]; then
  echo "Error: no version in Cargo.toml [workspace.package]. Add 'version = \"X.Y.Z\"' there." >&2
  exit 1
fi
if ! [[ "$version" =~ ^[0-9]+\.[0-9]+\.[0-9]+$ ]]; then
  echo "Error: Cargo.toml version '$version' is not X.Y.Z semver." >&2
  exit 1
fi

status=0

if [ -n "$tag" ] && [ "$tag" != "v$version" ]; then
  echo "Error: tag '$tag' does not match Cargo.toml version 'v$version'. Bump Cargo.toml or re-tag." >&2
  status=1
fi

heading="$(tr -d '\r' < "$changelog" | grep -E "^## \[${version//./\\.}\]" || true)"
if [ -z "$heading" ]; then
  echo "Error: CHANGELOG.md has no '## [$version]' heading. Add the section for this version." >&2
  status=1
elif [ "$release" -eq 1 ]; then
  if ! [[ "$heading" =~ ^##\ \[$version\]\ (—|-)\ [0-9]{4}-[0-9]{2}-[0-9]{2}$ ]]; then
    echo "Error: CHANGELOG.md heading '$heading' is not dated. Change it to '## [$version] — YYYY-MM-DD'." >&2
    status=1
  fi
fi

if ! grep -qE '^## \[Unreleased\]' "$changelog"; then
  echo "Error: CHANGELOG.md has no '## [Unreleased]' section. Keep it at the top." >&2
  status=1
fi

[ "$status" -eq 0 ] && echo "$version"
exit "$status"
