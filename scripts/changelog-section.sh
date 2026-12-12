#!/usr/bin/env bash
# Print one version's section of CHANGELOG.md (the body under "## [X.Y.Z] ...", without the
# heading, up to the next "## [" heading or the link-reference block). Used as release notes.
#
# Usage: scripts/changelog-section.sh X.Y.Z [CHANGELOG.md]
# Exit 0 = printed, 1 = section missing or empty, 2 = bad invocation.
set -euo pipefail

if [ $# -lt 1 ] || [ $# -gt 2 ]; then
  echo "Usage: scripts/changelog-section.sh X.Y.Z [CHANGELOG.md]" >&2
  exit 2
fi
version="${1#v}"
root="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
changelog="${2:-$root/CHANGELOG.md}"

body="$(tr -d '\r' < "$changelog" | awk -v ver="$version" '
  index($0, "## [" ver "]") == 1 { on = 1; next }
  on && (/^## \[/ || /^\[[^]]+\]: /) { exit }
  on { print }
' | sed -e '/^---$/d' | sed -e :a -e '/^\n*$/{$d;N;ba' -e '}' | sed -e '/./,$!d')"

if [ -z "${body//[[:space:]]/}" ]; then
  echo "Error: CHANGELOG.md has no content under '## [$version]'. Write the section first." >&2
  exit 1
fi
printf '%s\n' "$body"
