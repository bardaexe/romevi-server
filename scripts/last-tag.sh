#!/usr/bin/env bash
# Copyright (c) 2026 ROME VI and the ROME VI contributors.
# SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

# Prints a product's newest release tag (for the patch notes' commit range), or nothing.
#   scripts/last-tag.sh <tag prefix> [older prefix...]
set -euo pipefail
for prefix in "$@"; do
  git tag -l "$prefix*" | sed "s/^$prefix//" | grep -E '^[0-9]+\.[0-9]+\.[0-9]+$' | sed "s/^/$prefix /" || true
done | sort -k2 -V | tail -n 1 | tr -d ' '
