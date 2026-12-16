// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! The game's bone tags and the body part each belongs to.
//!
//! A bone tag is the `joaat` hash of the bone's name in the game's ped skeleton (the game's own
//! defaults show it: the damage record's default bone is `0x8133DE19`, `SKEL_Pelvis`, and
//! `GET_PED_LAST_DAMAGE_BONE` answers `0x6686685C`, `SKEL_ROOT`, when it knows none). The tags
//! below are this game's: each was found as a constant in the executable, most of them in its
//! own lists of a ped's bones (`.rdata` `+0x633B968`, the chain from `SKEL_ROOT` to `SKEL_Head`;
//! `+0x6723618`, the spine, neck, arms and legs; `+0x65A8B60` and `+0x651F3C0`), and each name
//! is the one whose hash is that tag. `docs/framework/GAME.md` gives the evidence.
//!
//! The server names the part from the tag with [`part`]; it never takes a part from a game.

/// A part of the body, as scripts see it.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Part {
    Head,
    Neck,
    Torso,
    Pelvis,
    LeftArm,
    RightArm,
    LeftHand,
    RightHand,
    LeftLeg,
    RightLeg,
    LeftFoot,
    RightFoot,
}

impl Part {
    /// Every part, in the order of the scripts' list.
    pub const ALL: [Part; 12] = [
        Part::Head,
        Part::Neck,
        Part::Torso,
        Part::Pelvis,
        Part::LeftArm,
        Part::RightArm,
        Part::LeftHand,
        Part::RightHand,
        Part::LeftLeg,
        Part::RightLeg,
        Part::LeftFoot,
        Part::RightFoot,
    ];

    /// The name scripts see.
    pub const fn name(self) -> &'static str {
        match self {
            Part::Head => "head",
            Part::Neck => "neck",
            Part::Torso => "torso",
            Part::Pelvis => "pelvis",
            Part::LeftArm => "leftArm",
            Part::RightArm => "rightArm",
            Part::LeftHand => "leftHand",
            Part::RightHand => "rightHand",
            Part::LeftLeg => "leftLeg",
            Part::RightLeg => "rightLeg",
            Part::LeftFoot => "leftFoot",
            Part::RightFoot => "rightFoot",
        }
    }
}

use Part::*;

/// The ped skeleton's bones: tag, name, part. `SKEL_ROOT` (the whole body, and the game's "no
/// bone") is left out on purpose: it names no part.
pub const BONES: &[(u32, &str, Part)] = &[
    (0x34C5_3E77, "SKEL_Head", Head),
    (0x6FFC_153C, "SKEL_Jaw", Head),
    (0x216B_0232, "SKEL_Neck0", Neck),
    (0x5F05_7D66, "SKEL_Neck1", Neck),
    (0x4F97_DE8B, "SKEL_Neck2", Neck),
    (0x7A87_3469, "SKEL_Neck3", Neck),
    (0x6914_9184, "SKEL_Neck4", Neck),
    (0x8D1B_D996, "SKEL_Neck5", Neck),
    (0x9E0F_B7AF, "SKEL_Spine_Root", Torso),
    (0x41E5_D6A1, "SKEL_Spine0", Torso),
    (0xE072_93B0, "SKEL_Spine1", Torso),
    (0xF242_374F, "SKEL_Spine2", Torso),
    (0x2B3F_A955, "SKEL_Spine3", Torso),
    (0xFA0C_C6E4, "SKEL_Spine4", Torso),
    (0xA54D_1D66, "SKEL_Spine5", Torso),
    (0xA78F_21EA, "SKEL_Spine6", Torso),
    (0xFB61_FBB5, "SKEL_L_Clavicle", Torso),
    (0xB130_45DC, "SKEL_R_Clavicle", Torso),
    (0x8133_DE19, "SKEL_Pelvis", Pelvis),
    (0x3363_E579, "SKEL_L_UpperArm", LeftArm),
    (0x0018_0D63, "RB_L_ArmRoll", LeftArm),
    (0x052E_A8FA, "SKEL_L_ForeArm", LeftArm),
    (0x01F5_9E40, "RB_L_ForeArmRoll", LeftArm),
    (0x0295_D8F8, "SKEL_R_UpperArm", RightArm),
    (0x1C4C_0081, "RB_R_ArmRoll", RightArm),
    (0xB409_B89D, "SKEL_R_ForeArm", RightArm),
    (0xE20B_1327, "RB_R_ForeArmRoll", RightArm),
    (0xA49B_BD43, "SKEL_L_Hand", LeftHand),
    (0x30B6_971A, "SKEL_L_FingerBase", LeftHand),
    (0xDCDE_B1D9, "SKEL_L_Finger00", LeftHand),
    (0xCB05_8E27, "SKEL_L_Finger01", LeftHand),
    (0x369B_6551, "SKEL_L_Finger02", LeftHand),
    (0x2778_C70C, "SKEL_L_Finger03", LeftHand),
    (0x089A_8C20, "SKEL_L_Finger10", LeftHand),
    (0x19E2_2EAB, "SKEL_L_Finger11", LeftHand),
    (0x0528_0537, "SKEL_L_Finger12", LeftHand),
    (0x3684_E7F0, "SKEL_L_Finger13", LeftHand),
    (0x9869_AA6C, "SKEL_L_Finger20", LeftHand),
    (0x8EA4_96E2, "SKEL_L_Finger21", LeftHand),
    (0x9643_261B, "SKEL_L_Finger22", LeftHand),
    (0x8A01_0D97, "SKEL_L_Finger23", LeftHand),
    (0x9807_2D43, "SKEL_L_Finger30", LeftHand),
    (0x8663_89FC, "SKEL_L_Finger31", LeftHand),
    (0x4A58_11E6, "SKEL_L_Finger32", LeftHand),
    (0x6882_4E3A, "SKEL_L_Finger33", LeftHand),
    (0x3AB7_7135, "SKEL_L_Finger40", LeftHand),
    (0x297A_4EBB, "SKEL_L_Finger41", LeftHand),
    (0xD69A_28FC, "SKEL_L_Finger42", LeftHand),
    (0xC454_0470, "SKEL_L_Finger43", LeftHand),
    (0xB35A_BA83, "SKEL_R_Hand", RightHand),
    (0x8467_7E50, "SKEL_R_FingerBase", RightHand),
    (0xD70D_3104, "SKEL_R_Finger00", RightHand),
    (0xF3D5_6A94, "SKEL_R_Finger01", RightHand),
    (0xE197_4618, "SKEL_R_Finger02", RightHand),
    (0x1065_23B3, "SKEL_R_Finger03", RightHand),
    (0x74A5_E8AF, "SKEL_R_Finger10", RightHand),
    (0x664F_4C02, "SKEL_R_Finger11", RightHand),
    (0x4850_9005, "SKEL_R_Finger12", RightHand),
    (0x3F3E_7DE1, "SKEL_R_Finger13", RightHand),
    (0x2010_3C31, "SKEL_R_Finger20", RightHand),
    (0xF60D_682C, "SKEL_R_Finger21", RightHand),
    (0xC863_8CD9, "SKEL_R_Finger22", RightHand),
    (0xD992_2F36, "SKEL_R_Finger23", RightHand),
    (0xB5A0_6CFF, "SKEL_R_Finger30", RightHand),
    (0xBFA6_810B, "SKEL_R_Finger31", RightHand),
    (0xD21B_25F4, "SKEL_R_Finger32", RightHand),
    (0xFC3C_7A36, "SKEL_R_Finger33", RightHand),
    (0xD2B3_2788, "SKEL_R_Finger40", RightHand),
    (0xBD22_FC68, "SKEL_R_Finger41", RightHand),
    (0x8B55_18CD, "SKEL_R_Finger42", RightHand),
    (0x998A_3537, "SKEL_R_Finger43", RightHand),
    (0x3314_F242, "SKEL_L_Thigh", LeftLeg),
    (0x5F09_7801, "RB_L_ThighRoll", LeftLeg),
    (0xAF6F_89C0, "SKEL_L_Calf", LeftLeg),
    (0x364E_7F26, "SKEL_R_Thigh", RightLeg),
    (0x3A4C_DB89, "RB_R_ThighRoll", RightLeg),
    (0xD1BD_2D01, "SKEL_R_Calf", RightLeg),
    (0x3EC3_BB37, "SKEL_L_Foot", LeftFoot),
    (0xF1CA_EE9F, "SKEL_L_ToeBase", LeftFoot),
    (0x7E92_B994, "SKEL_L_Toe0", LeftFoot),
    (0x52CA_6204, "SKEL_L_Toe1", LeftFoot),
    (0xAFCE_3373, "SKEL_R_Foot", RightFoot),
    (0x5824_70DE, "SKEL_R_ToeBase", RightFoot),
    (0xC5AE_0503, "SKEL_R_Toe0", RightFoot),
    (0x3400_61A6, "SKEL_R_Toe1", RightFoot),
];

/// The part bone `tag` belongs to; `None` for 0 and any tag not in [`BONES`].
pub fn part(tag: u32) -> Option<Part> {
    BONES
        .iter()
        .find(|(bone, _, _)| *bone == tag)
        .map(|(_, _, part)| *part)
}

/// The part's name for bone `tag`, as scripts see it.
pub fn part_name(tag: u32) -> Option<&'static str> {
    part(tag).map(Part::name)
}

#[cfg(test)]
mod tests {
    use super::*;
    use romevi_natives::joaat;

    #[test]
    fn every_tag_is_the_hash_of_its_name_and_appears_once() {
        for (i, (tag, name, _)) in BONES.iter().enumerate() {
            assert_eq!(joaat(name), *tag, "{name}");
            assert!(
                BONES[..i]
                    .iter()
                    .all(|(other, n, _)| other != tag && n != name),
                "{name} twice"
            );
        }
    }

    #[test]
    fn the_game_s_own_defaults_are_these_names() {
        // The damage record's default bone, and the last-damage native's "none".
        assert_eq!(joaat("SKEL_Pelvis"), 0x8133_DE19);
        assert_eq!(joaat("SKEL_ROOT"), 0x6686_685C);
    }

    #[test]
    fn tags_name_their_part_and_others_name_none() {
        assert_eq!(part(joaat("SKEL_Head")), Some(Head));
        assert_eq!(part_name(0x34C5_3E77), Some("head"));
        assert_eq!(part_name(joaat("SKEL_Neck3")), Some("neck"));
        assert_eq!(part_name(joaat("SKEL_Spine6")), Some("torso"));
        assert_eq!(part_name(joaat("SKEL_Pelvis")), Some("pelvis"));
        assert_eq!(part_name(joaat("SKEL_L_ForeArm")), Some("leftArm"));
        assert_eq!(part_name(joaat("SKEL_R_UpperArm")), Some("rightArm"));
        assert_eq!(part_name(joaat("SKEL_L_Finger42")), Some("leftHand"));
        assert_eq!(part_name(joaat("SKEL_R_Hand")), Some("rightHand"));
        assert_eq!(part_name(joaat("SKEL_L_Calf")), Some("leftLeg"));
        assert_eq!(part_name(joaat("SKEL_R_Thigh")), Some("rightLeg"));
        assert_eq!(part_name(joaat("SKEL_L_Toe0")), Some("leftFoot"));
        assert_eq!(part_name(joaat("SKEL_R_Foot")), Some("rightFoot"));
        // Unknown: nothing, the root (no part), and a number that is no bone of this game's.
        assert_eq!(part(0), None);
        assert_eq!(part(joaat("SKEL_ROOT")), None);
        assert_eq!(part(31086), None);
    }

    #[test]
    fn every_part_has_a_bone_and_a_distinct_name() {
        for (i, part) in Part::ALL.iter().enumerate() {
            assert!(BONES.iter().any(|(_, _, p)| p == part), "{part:?}");
            assert!(Part::ALL[..i].iter().all(|p| p.name() != part.name()));
        }
    }

    #[test]
    fn sides_match_names() {
        // A sided part's bones are that side's; the clavicles are the only sided bones of the
        // torso.
        for (_, name, part) in BONES {
            let named = part.name();
            if named.starts_with("left") {
                assert!(name.contains("_L_"), "{name}");
            } else if named.starts_with("right") {
                assert!(name.contains("_R_"), "{name}");
            } else {
                assert!(
                    !name.contains("_L_") && !name.contains("_R_") || name.ends_with("Clavicle"),
                    "{name}"
                );
            }
        }
    }
}
