// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

// A problem found in a file, by offsets, before it becomes a VS Code diagnostic.

export type Severity = 'error' | 'warning' | 'information' | 'hint';

export interface Finding {
  start: number;
  end: number;
  severity: Severity;
  message: string;
  /** A short name for the rule, shown with the message. */
  code: string;
  /** Shown faded: the text does nothing. */
  unnecessary?: boolean;
}

/** The files of a folder, as paths relative to it with `/`. */
export interface FolderListing {
  files: string[];
}

/** A path as it is in the listing: exactly, or only with other capitals. */
export function lookup(listing: FolderListing, path: string): 'exact' | { other: string } | undefined {
  if (listing.files.includes(path)) return 'exact';
  const lower = path.toLowerCase();
  const other = listing.files.find((f) => f.toLowerCase() === lower);
  return other ? { other } : undefined;
}
