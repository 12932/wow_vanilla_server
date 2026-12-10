//! What vmangos's C++ does for event quests (`SpecialFlags` 0x2) that
//! the data and Thistle Tea's scripts leave out.
//!
//! Honoring a Hero (8149, 8150): Uther's and Grom's Tributes, used at the
//! statue, offer the tribute of the user's race, a spell that sets out its
//! wreath and completes the quest (vmangos's `EffectScriptEffect`).
//!
//! Vorsha the Lasher (6641): Muglash walks to the Naga Brazier and waits
//! there, his AI in phase 1, for it to be put out; his waves come in phase
//! 2, and no script row sets it. The brazier is a button whose trap casts
//! Muglash's Brazier Trap, a dummy at him alone: it is what puts him on.

use wow_world_messages::Guid;

use crate::game::data::spells::SpellTemplate;
use crate::game::map::Map;

const EFFECT_DUMMY: u32 = 3;
const EFFECT_SCRIPT_EFFECT: u32 = 77;

const UTHERS_TRIBUTE: u32 = 24194;
const GROMS_TRIBUTE: u32 = 24195;

const MUGLASHS_BRAZIER_TRAP: u32 = 20863;
const MUGLASH: u32 = 12717;
/// Muglash's AI phases: waiting at the brazier, and the brazier out.
const WAITING: u32 = 1;
const BRAZIER_OUT: u32 = 2;

/// Each tribute's offering, by race (`Race` numbers: 1 human, 2 orc, 3
/// dwarf, 4 night elf, 5 undead, 6 tauren, 7 gnome, 8 troll).
const OFFERINGS: &[(u32, u8, u32)] = &[
    (UTHERS_TRIBUTE, 1, 24105),
    (UTHERS_TRIBUTE, 7, 24106),
    (UTHERS_TRIBUTE, 3, 24107),
    (UTHERS_TRIBUTE, 4, 24108),
    (GROMS_TRIBUTE, 8, 24101),
    (GROMS_TRIBUTE, 6, 24102),
    (GROMS_TRIBUTE, 5, 24103),
    (GROMS_TRIBUTE, 2, 24104),
];

/// Effect `index` of `s`, cast by `caster` at `target`, if it is one of
/// these: whether it was.
pub fn effect(map: &mut Map, caster: Guid, target: Guid, s: &SpellTemplate, index: usize) -> bool {
    match (s.id, s.effects[index].effect) {
        (UTHERS_TRIBUTE | GROMS_TRIBUTE, EFFECT_SCRIPT_EFFECT) => tribute(map, caster, s.id),
        (MUGLASHS_BRAZIER_TRAP, EFFECT_DUMMY) => brazier_out(map, target),
        _ => return false,
    }
    true
}

fn tribute(map: &mut Map, caster: Guid, tribute: u32) {
    let Some(race) = map.players.get(&caster).map(|p| p.row.race) else {
        return;
    };
    if let Some((_, _, offering)) = OFFERINGS
        .iter()
        .find(|(t, r, _)| *t == tribute && *r == race)
    {
        crate::game::map::spells::cast_triggered(map, caster, *offering, Some(caster));
    }
}

/// The brazier put out beside Muglash: only while he waits at it, so that
/// a second hand on it mid-fight doesn't start his waves again.
fn brazier_out(map: &mut Map, target: Guid) {
    let waits = map
        .creature(target)
        .is_some_and(|c| c.entry == MUGLASH && c.alive())
        && crate::game::map::event_ai::phase(map, target) == WAITING;
    if waits {
        crate::game::map::event_ai::set_phase(map, target, BRAZIER_OUT);
    }
}
