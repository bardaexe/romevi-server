#!/usr/bin/env bash
# Prints the next release version of one product. The version in the project's files sets
# major.minor; the patch counts up from the newest <prefix><major>.<minor>.* tag, whichever of
# the given prefixes it has. Bump major or minor in the files to start a new series (its first
# release is that version itself). Every platform shares the count: a version can have one
# platform's build, or several.
#   scripts/next-version.sh <current version> <tag prefix> [older prefix...]
#   e.g. scripts/next-version.sh 0.1.0 server-v v
set -euo pipefail
current="$1"
shift
series="${current%.*}"
latest=$(for prefix in "$@"; do git tag -l "$prefix$series.*" | sed "s/^$prefix//"; done \
  | grep -E '^[0-9]+\.[0-9]+\.[0-9]+$' | sort -V | tail -n 1 || true)
if [ -z "$latest" ]; then
  echo "$current"
else
  echo "$series.$(( ${latest##*.} + 1 ))"
fi
