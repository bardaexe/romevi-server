#!/usr/bin/env bash
# Prints the next release version of one product. The version in the project's files sets
# major.minor; the patch counts up from the newest <prefix><major>.<minor>.* tag, whichever of
# the given prefixes it has. Bump major or minor in the files to start a new series (its first
# release is that version itself). Every platform shares the count: a version can have one
# platform's build, or several.
# With PORTAL_PRODUCT set (launcher, client, server, build), the newest version of that product
# on the portal's Downloads counts too, so a release that was published but never tagged is
# never published again under the same version. PORTAL_API_ORIGIN defaults to
# https://api.romevi.net; an unreachable portal leaves the tags alone to decide.
#   scripts/next-version.sh <current version> <tag prefix> [older prefix...]
#   e.g. PORTAL_PRODUCT=server scripts/next-version.sh 0.1.0 server-v v
set -euo pipefail
current="$1"
shift
series="${current%.*}"
published() {
  [ -n "${PORTAL_PRODUCT:-}" ] || return 0
  local list
  list=$(curl -fsS --max-time 20 "${PORTAL_API_ORIGIN:-https://api.romevi.net}/api/v1/downloads" 2>/dev/null) \
    && python3 -c 'import json, sys; [print(r["version"]) for r in json.load(sys.stdin) if r.get("product") == sys.argv[1]]' \
      "$PORTAL_PRODUCT" <<<"$list" 2>/dev/null \
    || echo "next-version: the portal's Downloads could not be read; the tags decide" >&2
}
latest=$( { for prefix in "$@"; do git tag -l "$prefix$series.*" | sed "s/^$prefix//"; done; published; } \
  | grep -E "^${series//./\\.}\.[0-9]+$" | sort -V | tail -n 1 || true)
if [ -z "$latest" ]; then
  echo "$current"
else
  echo "$series.$(( ${latest##*.} + 1 ))"
fi
