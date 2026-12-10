//! What mangos's C++ does for class quests that the data and Thistle
//! Tea's scripts leave out.
//!
//! Plundering the Plunderers (2381), the Horde rogue's at 16: the lock of
//! The Jewel of the Southsea picked, Polly comes, a beast of level 50; fed
//! the E.C.A.C., she is gone and leaves the Polly of level 18 that has the
//! Southsea Treasure (mangos's `EffectDummy` for Polly Eats the E.C.A.C.).
//!
//! Mission: Possible But Not Probable (2478), the Horde rogue's at 20: the
//! Venture Co. of the tower by the Sludge Fen each fall to one of a
//! rogue's moves, by a spell cast on themselves when it lands (vmangos's
//! `npc_mission_possible_but_not_probable`, its `SpellHit`).

use wow_world_messages::Guid;

use crate::game::data::GameData;
use crate::game::data::spells::SpellTemplate;
use crate::game::map::Map;

const POLLY: u32 = 7167;
const POLLY_EATS_THE_ECAC: u32 = 9976;
const SUMMON_POLLY_JR: u32 = 9998;

const FAMILY_ROGUE: u32 = 8;
/// A rogue's moves, by the bit of their family flags vmangos asks for
/// (`CF_ROGUE_GARROTE`, `_AMBUSH`, `_EVISCERATE`, `_RUPTURE`).
const GARROTE: u64 = 1 << 8;
const AMBUSH: u64 = 1 << 9;
const EVISCERATE: u64 = 1 << 17;
const RUPTURE: u64 = 1 << 20;

const GALLYWIX: u32 = 7288;
const LOOKOUT: u32 = 7307;
const PATROLLER: u32 = 7308;
const MUTATED_DRONE: u32 = 7310;

/// The tower's Venture Co., the moves that undo each, and what it casts on
/// itself when one lands: Juggler Vein Rupture kills the drone, Lung
/// Puncture costs the patroller 260 two seconds on, Slush costs the
/// lookout 150 and its shape, and Decimate costs Gallywix 800 and half
/// his attack speed.
const UNDONE: [(u32, u64, u32); 4] = [
    (MUTATED_DRONE, GARROTE | AMBUSH, 10265),
    (PATROLLER, RUPTURE, 10266),
    (LOOKOUT, EVISCERATE, 10267),
    (GALLYWIX, AMBUSH, 10268),
];

/// The world's data as these quests need it: Polly has no events. Her
/// rows (Stealth out of combat, Summon Polly Jr. on aggro) are dead in
/// vmangos, whose template names no AI for her, and the second would
/// bring a Polly besides the one the E.C.A.C. leaves.
pub fn install(data: &mut GameData) {
    data.scripts.ai_events.remove(&POLLY);
}

/// The dummy of a class quest's spell, cast at `target`: whether it was
/// one. Polly Eats the E.C.A.C.: she summons the Polly a rogue can fight
/// and is gone.
pub fn dummy(map: &mut Map, target: Guid, s: &SpellTemplate) -> bool {
    if s.id != POLLY_EATS_THE_ECAC {
        return false;
    }
    if map
        .creature(target)
        .is_some_and(|c| c.entry == POLLY && c.alive())
    {
        crate::game::map::spells::cast_triggered(map, target, SUMMON_POLLY_JR, Some(target));
        crate::game::map::scripts::despawn(map, target);
    }
    true
}

/// `s` landed on `target`: one of the tower's Venture Co. hit by the move
/// that undoes it casts its spell on itself, as a creature casts (not
/// while it casts another, nor dead of the blow).
pub fn spell_hit(map: &mut Map, target: Guid, s: &SpellTemplate) {
    if s.family_name != FAMILY_ROGUE {
        return;
    }
    let Some(entry) = map.creature(target).filter(|c| c.alive()).map(|c| c.entry) else {
        return;
    };
    if let Some((_, _, spell)) = UNDONE
        .iter()
        .find(|(e, moves, _)| *e == entry && s.family_flags & moves != 0)
    {
        crate::game::map::scripts::cast(map, target, target, *spell, 0);
    }
}
