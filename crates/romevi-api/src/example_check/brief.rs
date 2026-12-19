// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! What the brief allows (10.1, rule 5): the models, weapons, keys and other names an example
//! may use, the deleted API's names, the platforms an example may not name, and the closest name
//! to a slip.

/// The models, weapons, weathers, keys and animations rule 5 of the brief allows.
pub(super) const MODELS: [&str; 6] = [
    "airbus",
    "s_m_x_aa_securityguard_00",
    "s_m_x_mc_tacticalheavy_00",
    "prop_am_barrier_rope_01c",
    "prop_am_gate_compound_02b_l",
    "prop_am_com_bag_firstaid_01a",
];
/// The weapon, and a part it takes (the catalog's weapon attachments list it for that spec).
pub(super) const WEAPONS: [&str; 2] = [
    "WEAPONSPEC_PISTOL_SERVICE_DEFAULT",
    "weaponmod_pistol_service_muzzle_suppressor_01",
];
pub(super) const WEATHERS: [&str; 1] = ["CLEAR"];
pub(super) const KEYS: [&str; 2] = ["E", "F5"];
pub(super) const DICTIONARIES: [&str; 1] = ["your@dictionary"];
pub(super) const CLIPS: [&str; 1] = ["your_clip"];
/// The position rule 5 allows, and how far from it a point may be.
pub(super) const PLACE: [f64; 3] = [-990.0, -2700.0, 20.0];
pub(super) const NEAR: f64 = 30.0;
/// A vector longer than this, in metres, is a position in the world (not a direction or an
/// offset), so rule 5 applies to it.
pub(super) const POSITION_LENGTH: f64 = 100.0;

/// The game's weather names: any but `CLEAR` is one rule 5 does not allow.
pub(super) const WEATHER_NAMES: [&str; 27] = [
    "CLEAR",
    "EXTRASUNNY",
    "SUNNY",
    "CLOUDS",
    "CLOUDY",
    "OVERCAST",
    "OVERCASTDARK",
    "RAIN",
    "DRIZZLE",
    "SHOWER",
    "CLEARING",
    "THUNDER",
    "THUNDERSTORM",
    "HURRICANE",
    "SMOG",
    "FOG",
    "FOGGY",
    "MISTY",
    "XMAS",
    "SNOW",
    "SNOWLIGHT",
    "SNOWCLEARING",
    "BLIZZARD",
    "GROUNDBLIZZARD",
    "WHITEOUT",
    "SANDSTORM",
    "HALLOWEEN",
];

/// The deleted API's names (section 2.1, "Today"), which no example may use as a name.
pub(super) const OLD_NAMES: &[&str] = &[
    "source",
    "Citizen",
    "AddEventHandler",
    "CancelEvent",
    "CreateThread",
    "GetConvar",
    "GetConvarInt",
    "GetCurrentResourceName",
    "GetGameTimer",
    "LoadResourceFile",
    "RegisterNetEvent",
    "SetTimeout",
    "TriggerClientEvent",
    "TriggerEvent",
    "TriggerServerEvent",
    "Wait",
    "WasEventCanceled",
    "exports",
    "json",
    "norm",
    "promise",
    "quat",
    "vec",
    "vec2",
    "vec3",
    "vec4",
    "vector2",
    "vector3",
    "vector4",
    "AwaitNative",
    "InvokeNative",
    "NativeOut",
    "GetHashKey",
    "GetModelKey",
    "MySQL",
    "RegisterCommand",
    "ExecuteCommand",
    "GetPlayerName",
    "GetPlayers",
    "GetPlayerPed",
    "GetPlayerIdentifier",
    "GetPlayerIdentifiers",
    "GetNumPlayerIdentifiers",
    "GetPlayerHealth",
    "GetEntityCoords",
    "SetEntityCoords",
    "SpawnPlayer",
    "DespawnPlayer",
    "DropPlayer",
    "IsPlayerAdmin",
    "IsPlayerDead",
    "IsAceAllowed",
    "IsPlayerAceAllowed",
    "IsPrincipalAceAllowed",
    "SetPlayerTeam",
    "AddSafeZone",
    "RemoveSafeZone",
    "SetFriendlyFire",
    "SetWeaponDamage",
    "AddExplosion",
    "AddNoBlastZone",
    "RemoveNoBlastZone",
    "SetExplosionAllowed",
    "SetExplosionDamage",
    "SetFireAllowed",
    "SetPlayerOnFire",
    "SetProjectileAllowed",
    "StartFire",
    "AddDoorToSystem",
    "CreateObject",
    "CreateObjectNoOffset",
    "CreatePickup",
    "DoorSystemGetDoorState",
    "DoorSystemSetDoorState",
    "FreezeEntityPosition",
    "GetAllObjects",
    "IsDoorRegisteredWithSystem",
    "IsEntityPositionFrozen",
    "IsPickupAvailable",
    "RemoveDoorFromSystem",
    "AddRelationshipGroup",
    "ClearPedSecondaryTask",
    "ClearPedTasks",
    "ClearPedTasksImmediately",
    "ClearRelationshipBetweenGroups",
    "CreatePed",
    "CreatePedInsideVehicle",
    "GetAllPeds",
    "GetEntityHealth",
    "GetEntityInvincible",
    "GetEntityMaxHealth",
    "GetPedArmour",
    "GetPedRelationshipGroupHash",
    "GetPedTask",
    "GetRelationshipBetweenGroups",
    "GetSelectedPedWeapon",
    "GiveWeaponToPed",
    "IsEntityDead",
    "IsPedDeadOrDying",
    "RemoveAllPedWeapons",
    "RemoveWeaponFromPed",
    "SetEntityHealth",
    "SetEntityInvincible",
    "SetPedArmour",
    "SetPedMaxHealth",
    "SetPedRelationshipGroupHash",
    "SetPlayerHealth",
    "SetRelationshipBetweenGroups",
    "TaskCombatPed",
    "TaskEnterVehicle",
    "TaskFollowNavMeshToCoord",
    "TaskFollowToOffsetOfEntity",
    "TaskGoStraightToCoord",
    "TaskGoToCoordAnyMeans",
    "TaskGoToEntity",
    "TaskPlayAnim",
    "TaskStandStill",
    "TaskWanderStandard",
    "ClearDiscordRichPresence",
    "SetDiscordAppId",
    "SetDiscordRichPresenceAction",
    "SetDiscordRichPresenceAsset",
    "SetDiscordRichPresenceAssetSmall",
    "SetDiscordRichPresenceAssetSmallText",
    "SetDiscordRichPresenceAssetText",
    "SetDiscordRichPresenceDetails",
    "SetRichPresence",
    "CreateVehicle",
    "DeleteEntity",
    "DoesEntityExist",
    "GetAllVehicles",
    "GetEntityCreator",
    "GetEntityHeading",
    "GetEntityModel",
    "GetEntityPopulationType",
    "GetEntitySpeed",
    "GetEntityType",
    "GetEntityVelocity",
    "GetIsVehicleEngineRunning",
    "GetPedInVehicleSeat",
    "GetPedVehicleSeat",
    "GetVehicleBodyHealth",
    "GetVehicleDoorLockStatus",
    "GetVehicleEngineHealth",
    "GetVehiclePedIsIn",
    "IsVehicleDestroyed",
    "NetworkGetEntityOwner",
    "SetEntityHeading",
    "SetEntityOrphanMode",
    "SetEntityVelocity",
    "SetPedIntoVehicle",
    "SetStreetModelAllowed",
    "SetVehicleBodyHealth",
    "SetVehicleDoorsLocked",
    "SetVehicleEngineHealth",
    "SetVehicleEngineOn",
    "TaskLeaveVehicle",
    "WreckVehicle",
    "DeleteRoutingBucket",
    "FreezeRoutingBucketTime",
    "GetEntityRoutingBucket",
    "GetPlayerRoutingBucket",
    "GetPlayersInRoutingBucket",
    "GetRoutingBucketTime",
    "GetRoutingBucketWeather",
    "GetRoutingBuckets",
    "SetEntityRoutingBucket",
    "SetPlayerRoutingBucket",
    "SetRoutingBucketEntityLockdownMode",
    "SetRoutingBucketPopulationEnabled",
    "SetRoutingBucketTime",
    "SetRoutingBucketWeather",
    "DisableControls",
    "Preload",
    "RegisterKeyMapping",
    "GetGameMode",
    "GetResourceKvp",
    "SetResourceKvp",
    "GetPlayerProfile",
    "PerformHttpRequest",
    "PerformHttpRequestAwait",
    "RegisterNUICallback",
    "RegisterNuiCallback",
    "SendNUIMessage",
    "SetNuiFocus",
    "IsKeyDown",
    "IsKeyJustPressed",
    "IsKeyJustReleased",
    "OnMessage",
    "Report",
    "PLAYER_PED_ID",
];

/// Words that name another platform, matched in lower case on word boundaries: the words test
/// of `romevi-script` (`tests/words.rs`) has the same platforms, and these besides, for an
/// example only (GTA V, which the docs may name). Spelt in pieces so that this file passes that
/// test.
pub(super) const PLATFORMS: [&str; 23] = [
    concat!("fiv", "e m"),
    concat!("fi", "vem"),
    concat!("c", "fx"),
    concat!("citi", "zenfx"),
    concat!("re", "dm"),
    concat!("al", "t:v"),
    concat!("al", "tv"),
    concat!("al", "t-v"),
    concat!("rag", "emp"),
    concat!("rag", "e mp"),
    concat!("rag", "e:mp"),
    concat!("sa", "-mp"),
    concat!("ope", "n.mp"),
    concat!("multi th", "eft auto"),
    concat!("txa", "dmin"),
    concat!("fxman", "ifest"),
    concat!("gt", "a v"),
    concat!("gt", "av"),
    concat!("gt", "a 5"),
    concat!("gt", "a5"),
    concat!("grand the", "ft auto v"),
    concat!("scrip", "thook"),
    concat!("no", "va"),
];

/// What a page's JavaScript may not use: only the page's `Nui` object talks to the server.
pub(super) const OLD_PAGE: [&str; 3] = [
    "GetParentResourceName",
    "fetch(",
    "addEventListener('message'",
];

/// Lua's string methods, which `text:upper()` reaches.
pub(super) const STRING_METHODS: [&str; 17] = [
    "byte", "char", "dump", "find", "format", "gmatch", "gsub", "len", "lower", "match", "rep",
    "reverse", "sub", "upper", "pack", "packsize", "unpack",
];

pub(super) const KEYWORDS: [&str; 22] = [
    "and", "break", "do", "else", "elseif", "end", "false", "for", "function", "goto", "if", "in",
    "local", "nil", "not", "or", "repeat", "return", "then", "true", "until", "while",
];

/// A slip is at most one edit for every this many letters of the name, counting short names as
/// this long.
const LETTERS_PER_EDIT: usize = 3;
const SHORTEST_COUNTED: usize = 4;

/// The closest of `names` to `name`, when close enough to be a slip.
pub(super) fn closest<'n>(name: &str, names: impl IntoIterator<Item = &'n str>) -> Option<&'n str> {
    let distance = |a: &str, b: &str| {
        let (a, b): (Vec<char>, Vec<char>) = (
            a.to_lowercase().chars().collect(),
            b.to_lowercase().chars().collect(),
        );
        let mut row: Vec<usize> = (0..=b.len()).collect();
        for (i, ca) in a.iter().enumerate() {
            let mut previous = row[0];
            row[0] = i + 1;
            for (j, cb) in b.iter().enumerate() {
                let here = row[j + 1];
                row[j + 1] = (row[j + 1] + 1)
                    .min(row[j] + 1)
                    .min(previous + usize::from(ca != cb));
                previous = here;
            }
        }
        row[b.len()]
    };
    names
        .into_iter()
        .map(|n| (distance(name, n), n))
        .filter(|(edits, _)| {
            *edits <= name.chars().count().max(SHORTEST_COUNTED) / LETTERS_PER_EDIT
        })
        .min()
        .map(|(_, n)| n)
}

pub(super) fn did_you_mean(found: Option<&str>) -> String {
    found
        .map(|n| format!(" (did you mean `{n}`?)"))
        .unwrap_or_default()
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Name {
    Model,
    Weapon,
    Weather,
    Key,
    Dictionary,
    Clip,
}

impl Name {
    pub(super) fn allowed(self) -> &'static [&'static str] {
        match self {
            Self::Model => &MODELS,
            Self::Weapon => &WEAPONS,
            Self::Weather => &WEATHERS,
            Self::Key => &KEYS,
            Self::Dictionary => &DICTIONARIES,
            Self::Clip => &CLIPS,
        }
    }
    pub(super) fn word(self) -> &'static str {
        match self {
            Self::Model => "model",
            Self::Weapon => "weapon",
            Self::Weather => "weather",
            Self::Key => "key",
            Self::Dictionary => "animation dictionary",
            Self::Clip => "animation",
        }
    }
}

/// What kind of name a parameter or a table field takes, by its name (and type).
pub(super) fn name_kind(name: &str, kind: &str, member: &str) -> Option<Name> {
    let lower = name.to_ascii_lowercase();
    if lower.contains("weapon") {
        Some(Name::Weapon)
    } else if lower.contains("model") {
        Some(Name::Model)
    } else if lower.contains("weather") {
        Some(Name::Weather)
    } else if lower == "key" && kind.contains("integer") {
        Some(Name::Key)
    } else if lower.contains("dict")
        && (lower.contains("anim") || member.to_ascii_lowercase().contains("anim"))
    {
        Some(Name::Dictionary)
    } else if lower.contains("clip")
        || (lower.contains("anim") && lower.contains("name"))
        || (lower == "name" && member.to_ascii_lowercase().contains("anim"))
    {
        Some(Name::Clip)
    } else if member == "Hash.Model" {
        Some(Name::Model)
    } else {
        None
    }
}

/// A ped model's name has at least this many parts, the first of 1 to this many letters
/// (`s_m_y_...`, `a_f_m_...`).
const PED_MODEL_PARTS: usize = 3;

/// A model's name, by its look: `prop_...`, `s_m_y_...`.
pub(super) fn model_like(text: &str) -> bool {
    let simple = |s: &str| {
        !s.is_empty()
            && s.chars()
                .all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || c == '_')
    };
    if !simple(text) {
        return false;
    }
    if text.starts_with("prop_") {
        return true;
    }
    let parts: Vec<&str> = text.split('_').collect();
    parts.len() >= PED_MODEL_PARTS
        && (1..=PED_MODEL_PARTS).contains(&parts[0].len())
        && matches!(parts[1], "m" | "f")
}

/// Whether `text` names another platform.
pub(super) fn names_platform(text: &str) -> Option<&'static str> {
    let lower = text.to_lowercase();
    PLATFORMS.into_iter().find(|word| {
        lower.match_indices(word).any(|(at, _)| {
            let before = lower[..at].chars().next_back();
            let after = lower[at + word.len()..].chars().next();
            !before.is_some_and(char::is_alphanumeric) && !after.is_some_and(char::is_alphanumeric)
        })
    })
}
