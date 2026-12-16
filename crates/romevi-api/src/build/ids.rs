// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! The kinds of id the reference has.

use std::collections::BTreeMap;

/// The kinds of id, and what each names.
pub fn id_kinds() -> BTreeMap<&'static str, &'static str> {
    BTreeMap::from([
        (
            "class",
            "A class, a group or a value type: ref:class/Player, ref:class/Thread, ref:class/Vector3",
        ),
        (
            "function",
            "A function of a class or a group, called with a dot: ref:function/Player.Get, ref:function/Thread.Wait",
        ),
        (
            "method",
            "A method of a class's objects, called with a colon: ref:method/Promise:Await",
        ),
        (
            "property",
            "A property of an object or of a group, read without a call: ref:property/Resource.Name",
        ),
        ("hook", "A hook of a class: ref:hook/Server.OnTick"),
        (
            "shape",
            "A plain table with named fields: ref:shape/CommandOptions",
        ),
        (
            "reason",
            "A word a method gives with `false`: ref:reason/gone",
        ),
        (
            "global",
            "One of Lua's own names whose behaviour ROME VI defines: ref:global/print",
        ),
        ("page", "A member of a page's `Nui` object: ref:page/call"),
        (
            "event",
            "A message between the server and players' games, or one the server hands the resources' hooks: ref:event/romevi:playerDied",
        ),
        (
            "command",
            "A console command or a server.cfg line: ref:command/sv_maxclients, ref:command/ensure",
        ),
        (
            "setting",
            "A `set <name> <value>` setting of the server's own: ref:setting/population_crowd",
        ),
        (
            "convar",
            "A setting resources read with Server.GetSetting that the server itself uses: ref:convar/hit_rewind_ms",
        ),
        ("manifest", "A manifest.lua key: ref:manifest/ui_page"),
        (
            "ace",
            "An ACE object the server checks: ref:ace/command.kick",
        ),
        (
            "principal",
            "A kind of ACE principal: ref:principal/group.admin",
        ),
        ("native", "A game native: ref:native/SET_ENTITY_HEALTH"),
    ])
}
