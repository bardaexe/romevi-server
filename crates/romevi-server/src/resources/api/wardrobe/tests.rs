// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! `Wardrobe` from scripts: the shipped table's lists, as a resource reads them.

use crate::resources::tests::{Fixture, seen};

/// A resource lists a street body's categories, pieces, outfits and colours: a word and its hash
/// give the same list, `own` leaves the styles of others out, unknown models and categories give empty
/// lists, an unknown piece no category, and the lists are the same on a second call.
#[test]
fn resources_list_a_models_wardrobe() {
    let fixture = Fixture::new();
    fixture.resource(
        "menu",
        "scripts = ['server.lua']",
        r#"
        local BODY = 0xF696E2E66386F821
        local categories = Wardrobe.GetCategories(BODY)
        local hair
        for _, category in ipairs(categories) do
            assert(category.own <= category.count)
            assert(type(category.everyBody) == 'boolean' and type(category.several) == 'boolean')
            if category.name == 'hair' then hair = category end
        end
        assert(hair and hair.category == Hash.Of('hair') and hair.group == 'hair' and hair.everyBody)
        local byWord = Wardrobe.GetPieces(BODY, 'hair')
        local byHash = Wardrobe.GetPieces(BODY, Hash.Of('hair'))
        assert(#byWord == hair.count and #byHash == #byWord and byWord[1] == byHash[1])
        local own = Wardrobe.GetPieces(BODY, 'hair', { own = true })
        assert(#own == hair.own and #own < #byWord)
        assert(Wardrobe.GetCategory(byWord[#byWord]) == hair.category)
        local again = Wardrobe.GetPieces(BODY, 'hair')
        for index, piece in ipairs(byWord) do assert(again[index] == piece) end
        local outfit = Wardrobe.GetOutfits(BODY)[1]
        assert(outfit and #outfit.pieces > 0 and type(outfit.picked) == 'boolean')
        assert(#Wardrobe.GetCategories('no_such_model_here') == 0)
        assert(#Wardrobe.GetPieces(BODY, 'no_such_category_here') == 0)
        assert(#Wardrobe.GetOutfits(1) == 0)
        assert(Wardrobe.GetCategory(1) == nil)
        local coloured
        for _, outfit in ipairs(Wardrobe.GetOutfits(BODY)) do
            if outfit.variants then coloured = outfit end
        end
        assert(coloured, 'an outfit with colours')
        for piece, key in pairs(coloured.variants) do
            local found = false
            for _, other in ipairs(Wardrobe.GetVariants(BODY, piece)) do found = found or other == key end
            assert(found, 'an outfit wears a colour the piece has')
        end
        assert(#Wardrobe.GetVariants(BODY, 1) == 0)
        assert(not pcall(Wardrobe.GetPieces, BODY, {}))
        assert(not pcall(Wardrobe.GetPieces, BODY, 'hair', { mine = true }))
        assert(not pcall(Wardrobe.GetCategories, 0))
        seen('listed', #categories, #byWord, #own, #Wardrobe.GetOutfits(BODY))
        "#,
    );
    let mut host = fixture.host(&["menu"]);
    assert!(host.failed.is_empty(), "{:?}", host.failed);
    host.outgoing();
    assert!(host.runtime.errors.is_empty(), "{:?}", host.runtime.errors);
    let reported = seen(&mut host);
    assert_eq!(reported.len(), 1, "{reported:?}");
    assert!(reported[0][1].as_u64().unwrap() > 0);
}
