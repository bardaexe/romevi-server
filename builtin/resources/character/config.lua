-- SPDX-License-Identifier: LGPL-3.0-or-later
-- From XEL's xel_character, config.luau (github.com/xel-framework/xel, commit 2d36c50f), by Xeltax;
-- adapted for ROME VI, December 2026.
--
-- Settings of the character screen. `restart character` after a change (in a copy made with
-- `export-resource character`). Players never receive this file.

Config = {
    -- A player who joins without a look gets the screen before their spawn.
    OnJoin = true,

    -- Pieces nobody may choose, by their hash: { [0xC83BAB95] = true }.
    Drop = {},

    -- Where the person shown stands while the player chooses: nil, in front of the player's
    -- camera; or a place and the way it faces, Vector4(x, y, z, heading in degrees).
    Spot = nil,
}

-- The words of the screen. English is used; the French words are XEL's, kept for later.
Config.Text = {
    en = {
        title = 'New character', ready = 'Enter the city', keep = 'Keep this look',
        saved = "It's you.", failed = "That didn't work. Try again in a moment.", command = 'Opens the character screen for a player',
        face = 'Face', skin = 'Skin', hair = 'Hair', haircolor = 'Hair colour', brows = 'Eyebrows', browscolor = 'Eyebrow colour', beard = 'Beard', beardcolor = 'Beard colour',
        makeup = 'Make-up', lips = 'Lips', liner = 'Eyeliner', shadow = 'Eyeshadow', blush = 'Blush', body = 'Body', weight = 'Weight', muscle = 'Muscle', arms = 'Arms', hips = 'Hips', thighs = 'Thighs',
        tattoos = 'Tattoos', tattooneck = 'Neck', tattooleft = 'Left arm', tattooright = 'Right arm', tattoochest = 'Chest', tattooback = 'Back', tattoolegl = 'Left leg', tattoolegr = 'Right leg',
        outfit = 'Outfit', top = 'Top', legs = 'Trousers', shoes = 'Shoes',
        male = 'Man', female = 'Woman',
        page = {},
    },
    fr = {
        title = 'Nouveau personnage', ready = 'Entrer en ville', keep = 'Garder ce visage',
        saved = "C'est bien toi.", failed = "Ça n'a pas marché. Réessaie dans un instant.", command = "Ouvre l'écran du personnage pour un joueur",
        face = 'Visage', skin = 'Peau', hair = 'Cheveux', haircolor = 'Couleur des cheveux', brows = 'Sourcils', browscolor = 'Couleur des sourcils', beard = 'Barbe', beardcolor = 'Couleur de la barbe',
        makeup = 'Maquillage', lips = 'Lèvres', liner = 'Eye-liner', shadow = 'Fard à paupières', blush = 'Blush', body = 'Corps', weight = 'Poids', muscle = 'Muscles', arms = 'Bras', hips = 'Hanches', thighs = 'Cuisses',
        tattoos = 'Tatouages', tattooneck = 'Cou', tattooleft = 'Bras gauche', tattooright = 'Bras droit', tattoochest = 'Torse', tattooback = 'Dos', tattoolegl = 'Jambe gauche', tattoolegr = 'Jambe droite',
        outfit = 'Tenue', top = 'Haut', legs = 'Bas', shoes = 'Chaussures',
        male = 'Homme', female = 'Femme',
        page = {
            all = 'Tous', none = 'Aucun', undo = 'Annuler', random = 'Au hasard', before = 'Avant', turn = 'Tourner', zoom = 'Zoomer', drag = 'Glisser', wheel = 'Molette',
            shaping = 'Le visage prend forme', coloring = 'La couleur prend', step = '{n} sur {max}', less = 'Moins', more = 'Plus', tag_young = 'Jeune', tag_adult = 'Adulte', tag_old = 'Âgé',
        },
    },
}
