// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: MIT

export const PINNED: string;
export const PATCHES: string;
export const BUILT: string;
export function patchFiles(): string[];
export function applyPatch(text: string, patch: string, name?: string): string;
export function patchedGrammar(): string;
export function writeGrammar(): void;
