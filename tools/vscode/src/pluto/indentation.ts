// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: MIT

// The two indentation patterns of Pluto's own language-config.json.

export interface IndentationPatterns {
  increaseIndentPattern: string;
  decreaseIndentPattern: string;
}

/** The two patterns of a language-config.json text (it has `//` comments, JSON does not). */
export function indentationPatterns(text: string): IndentationPatterns {
  const json = JSON.parse(text.replace(/^\s*\/\/.*$/gm, '')) as { indentationRules: IndentationPatterns };
  const { increaseIndentPattern, decreaseIndentPattern } = json.indentationRules;
  return { increaseIndentPattern, decreaseIndentPattern };
}
