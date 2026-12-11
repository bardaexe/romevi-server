#!/usr/bin/env bash
# Prints the next release version: the version in the project's files sets major.minor, and the
# patch counts up from the newest v<major>.<minor>.* tag. Bump major or minor in the files to
# start a new series (its first release is that version itself).
#   scripts/next-version.sh <current version>
set -euo pipefail
current="$1"
series="${current%.*}"
latest=$(git tag -l "v$series.*" | sed 's/^v//' | grep -E '^[0-9]+\.[0-9]+\.[0-9]+$' | sort -V | tail -n 1 || true)
if [ -z "$latest" ]; then
  echo "$current"
else
  echo "$series.$(( ${latest##*.} + 1 ))"
fi
