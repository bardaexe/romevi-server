#!/usr/bin/env bash
# Prints a product's newest release tag (for the patch notes' commit range), or nothing.
#   scripts/last-tag.sh <tag prefix> [older prefix...]
set -euo pipefail
for prefix in "$@"; do
  git tag -l "$prefix*" | sed "s/^$prefix//" | grep -E '^[0-9]+\.[0-9]+\.[0-9]+$' | sed "s/^/$prefix /" || true
done | sort -k2 -V | tail -n 1 | tr -d ' '
