-- SPDX-License-Identifier: LGPL-3.0-or-later
-- From XEL's xel_character, sheets.luau (github.com/xel-framework/xel, commit 2d36c50f), by Xeltax;
-- adapted for ROME VI, December 2026.
--
-- The pictures of looks.lua: one sheet for each part, a grid of `cols` by `rows` tiles, in the
-- order of its list (a tile's place is the option's place in the full list).

Sheets = {
    m = {
        face = { src = 'sheets/m_face.webp', cols = 10, rows = 12 },
        hair = { src = 'sheets/m_hair.webp', cols = 10, rows = 6 },
        brows = { src = 'sheets/m_brows.webp', cols = 10, rows = 1 },
        beard = { src = 'sheets/m_beard.webp', cols = 10, rows = 4 },
        blush = { src = 'sheets/m_blush.webp', cols = 10, rows = 1 },
        tattooneck = { src = 'sheets/m_tattooneck.webp', cols = 10, rows = 1 },
        tattooleft = { src = 'sheets/m_tattooleft.webp', cols = 10, rows = 2 },
        tattooright = { src = 'sheets/m_tattooright.webp', cols = 10, rows = 1 },
        tattoochest = { src = 'sheets/m_tattoochest.webp', cols = 10, rows = 2 },
        top = { src = 'sheets/m_top.webp', cols = 10, rows = 6 },
        legs = { src = 'sheets/m_legs.webp', cols = 10, rows = 8 },
        shoes = { src = 'sheets/m_shoes.webp', cols = 10, rows = 3 },
    },
    f = {
        face = { src = 'sheets/f_face.webp', cols = 10, rows = 10 },
        hair = { src = 'sheets/f_hair.webp', cols = 10, rows = 7 },
        brows = { src = 'sheets/f_brows.webp', cols = 10, rows = 2 },
        lips = { src = 'sheets/f_lips.webp', cols = 10, rows = 4 },
        liner = { src = 'sheets/f_liner.webp', cols = 10, rows = 2 },
        shadow = { src = 'sheets/f_shadow.webp', cols = 10, rows = 2 },
        blush = { src = 'sheets/f_blush.webp', cols = 10, rows = 1 },
        top = { src = 'sheets/f_top.webp', cols = 10, rows = 2 },
        legs = { src = 'sheets/f_legs.webp', cols = 10, rows = 2 },
        shoes = { src = 'sheets/f_shoes.webp', cols = 10, rows = 4 },
    },
}
