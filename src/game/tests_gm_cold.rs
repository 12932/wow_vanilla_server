//! The GM commands a character is made by as it would stand partway
//! through its quests, with none of them played (peon's cold checkpoints),
//! through the protocol: `.quest reward`, `.quest complete`, `.debug taxi
//! <node>`, `.bind` and `.modify xp`; and that a player has none of them.

use std::sync::Arc;

use wow_world_messages::vanilla::opcodes::ServerOpcodeMessage;
use wow_world_messages::vanilla::*;

use crate::game::Realm;
use crate::game::data::npc::*;
use crate::game::data::spells::{SpellEffect, SpellTemplate};
use crate::game::data::*;
use crate::game::fields::*;
use crate::game::harness::{self, Client};
use crate::game::map::{Map, MapKey};

const START: (f32, f32, f32) = (-8949.95, -132.493, 83.5312);
const WOLF: u32 = 3000;
/// Eight wolves and four pelts, and a place seen: two things to choose
/// from, two potions, a silver and a half and a lesson.
const HUNT: u32 = 700;
/// What follows it, with nothing asked.
const NEXT: u32 = 701;
const PELT: u32 = 9200;
const BOOTS: u32 = 9201;
const GLOVES: u32 = 9202;
const POTION: u32 = 9203;
const HEARTHSTONE: u32 = 6948;
const LESSON: u32 = 21010;
const TAUGHT: u32 = 21011;
const NEAR_NODE: u32 = 2;
const FAR_NODE: u32 = 3;

fn item(entry: u32, name: &str, stackable: u32) -> ItemTemplate {
    ItemTemplate {
        entry,
        name: name.into(),
        allowable_class: -1,
        allowable_race: -1,
        stackable,
        ..Default::default()
    }
}

fn data() -> GameData {
    let mut d = GameData::empty();
    for (entry, name, stackable) in [
        (PELT, "Wolf Pelt", 20),
        (BOOTS, "Boots", 1),
        (GLOVES, "Gloves", 1),
        (POTION, "Potion", 5),
        (HEARTHSTONE, "Hearthstone", 1),
    ] {
        d.items.insert(entry, item(entry, name, stackable));
    }
    let mut lesson = SpellTemplate {
        id: LESSON,
        name: "Lesson".into(),
        equipped_item_class: -1,
        ..Default::default()
    };
    lesson.effects[0] = SpellEffect {
        effect: crate::game::map::spells::EFFECT_LEARN_SPELL,
        trigger_spell: TAUGHT,
        ..Default::default()
    };
    d.spells.spells.insert(LESSON, lesson);
    d.spells.spells.insert(
        TAUGHT,
        SpellTemplate {
            id: TAUGHT,
            name: "Taught".into(),
            equipped_item_class: -1,
            ..Default::default()
        },
    );
    d.npc.quests.insert(
        HUNT,
        Quest {
            id: HUNT,
            level: 5,
            min_level: 1,
            title: "The Hunt".into(),
            required_kills: [(WOLF as i32, 8), (0, 0), (0, 0), (0, 0)],
            required_items: [(PELT, 4), (0, 0), (0, 0), (0, 0)],
            special_flags: QUEST_SPECIAL_EXPLORATION_OR_EVENT,
            choice_rewards: [(BOOTS, 1), (GLOVES, 1), (0, 0), (0, 0), (0, 0), (0, 0)],
            rewards: [(POTION, 2), (0, 0), (0, 0), (0, 0)],
            reward_money: 150,
            reward_xp: 400,
            reward_spell_cast: LESSON,
            next_in_chain: NEXT,
            ..Default::default()
        },
    );
    d.npc.quests.insert(
        NEXT,
        Quest {
            id: NEXT,
            level: 6,
            min_level: 1,
            title: "The Feast".into(),
            prev_quest: HUNT as i32,
            ..Default::default()
        },
    );
    for (id, dx) in [(NEAR_NODE, 4.0f32), (FAR_NODE, 64.0)] {
        d.npc.taxi_nodes.insert(
            id,
            TaxiNode {
                id,
                map: 0,
                x: START.0 + dx,
                y: START.1,
                z: START.2,
                name: format!("Node {id}"),
                mounts: [0, 0],
            },
        );
    }
    d
}

async fn setup() -> (Arc<Realm>, Client) {
    let realm = harness::realm_with(data());
    let mut a = Client::connect(&realm, "A");
    a.enter("Alice", Race::Human, Class::Warrior).await;
    (realm, a)
}

async fn on_map<T: Send + 'static>(
    realm: &Arc<Realm>,
    f: impl FnOnce(&mut Map) -> T + Send + 'static,
) -> T {
    realm
        .maps
        .get(realm, MapKey::world(0))
        .query(f)
        .await
        .expect("the map answers")
}

async fn say(a: &mut Client, line: &str, reply: &str) -> String {
    a.say(line).await;
    a.system_message(reply).await
}

/// A quest in the log, its pelts carried: rewarded, it is out of the log
/// and among those done, the pelts taken, its potions and the second of
/// its choices had (not the first), its money and its lesson's spell too,
/// and no experience; a second time nothing more comes of it.
#[tokio::test]
async fn quest_reward_turns_a_quest_in_with_no_one_to_turn_it_in_to() {
    let (realm, mut a) = setup().await;
    let g = a.guid;
    say(&mut a, &format!(".addquest {HUNT}"), "Added The Hunt").await;
    say(&mut a, &format!(".additem {PELT} 4"), "Added 4").await;
    let (level, money) = on_map(&realm, move |m| {
        let p = &m.players[&g];
        (p.level(), p.money())
    })
    .await;
    say(&mut a, &format!(".quest reward {HUNT} 2"), "Rewarded The Hunt").await;
    let after = on_map(&realm, move |m| {
        let p = &m.players[&g];
        (
            p.journal.has(HUNT),
            p.journal.rewarded.contains(&HUNT),
            [PELT, POTION, BOOTS, GLOVES].map(|i| p.count_of(i)),
            p.money(),
            p.spells.contains(&TAUGHT),
            p.level(),
            p.fields.get_u32(PLAYER_XP),
        )
    })
    .await;
    assert_eq!(
        after,
        (false, true, [0, 2, 0, 1], money + 150, true, level, 0)
    );
    say(&mut a, &format!(".quest reward {HUNT} 1"), "Already rewarded").await;
    let again = on_map(&realm, move |m| {
        let p = &m.players[&g];
        (p.count_of(BOOTS), p.count_of(POTION), p.money())
    })
    .await;
    assert_eq!(again, (0, 2, money + 150));
}

/// A quest never taken is rewarded as well, and what follows it may then
/// be taken; with no choice named, none of its choices is given.
#[tokio::test]
async fn quest_reward_does_a_quest_never_taken_and_opens_what_follows() {
    let (realm, mut a) = setup().await;
    let g = a.guid;
    let may = move |m: &mut Map| {
        let data = m.realm.data.clone();
        crate::game::map::quests::can_take(&m.players[&g], &data.npc.quests[&NEXT], &data)
    };
    assert!(!on_map(&realm, may).await);
    say(&mut a, &format!(".quest reward {HUNT}"), "Rewarded The Hunt").await;
    assert!(on_map(&realm, may).await);
    let had = on_map(&realm, move |m| {
        let p = &m.players[&g];
        [POTION, BOOTS, GLOVES].map(|i| p.count_of(i))
    })
    .await;
    assert_eq!(had, [2, 0, 0]);
}

/// A choice the quest hasn't, a quest there isn't and words that aren't
/// the command's are said, and nothing is rewarded.
#[tokio::test]
async fn quest_reward_refuses_a_choice_or_a_quest_there_isnt() {
    let (realm, mut a) = setup().await;
    let g = a.guid;
    say(&mut a, &format!(".quest reward {HUNT} 3"), "has 2 to choose from").await;
    say(&mut a, ".quest reward 999", "No quest 999").await;
    say(&mut a, &format!(".quest reward {HUNT} 0"), "Usage: .quest").await;
    say(&mut a, &format!(".quest forget {HUNT}"), "Usage: .quest").await;
    say(&mut a, ".quest reward", "Usage: .quest").await;
    let untouched = on_map(&realm, move |m| {
        let p = &m.players[&g];
        p.journal.rewarded.is_empty() && p.count_of(POTION) == 0
    })
    .await;
    assert!(untouched);
}

/// With no room for its items a quest isn't rewarded; with `none` it is,
/// without them: its money and its lesson's spell all the same, and what
/// follows it open.
#[tokio::test]
async fn quest_reward_none_rewards_without_the_items_there_is_no_room_for() {
    let (realm, mut a) = setup().await;
    let g = a.guid;
    let mut full = false;
    for _ in 0..40 {
        if say(&mut a, &format!(".additem {GLOVES} 1"), "Gloves")
            .await
            .starts_with("No room")
        {
            full = true;
            break;
        }
    }
    assert!(full, "the bags never filled");
    let state = move |m: &mut Map| {
        let p = &m.players[&g];
        (
            p.journal.rewarded.contains(&HUNT),
            [POTION, BOOTS].map(|i| p.count_of(i)),
            p.money(),
            p.spells.contains(&TAUGHT),
        )
    };
    let (_, _, money, _) = on_map(&realm, state).await;
    say(
        &mut a,
        &format!(".quest reward {HUNT} 1"),
        "No room for the rewards of The Hunt",
    )
    .await;
    assert_eq!(on_map(&realm, state).await, (false, [0, 0], money, false));
    say(
        &mut a,
        &format!(".quest reward {HUNT} none"),
        "Rewarded The Hunt",
    )
    .await;
    assert_eq!(
        on_map(&realm, state).await,
        (true, [0, 0], money + 150, true)
    );
    say(&mut a, &format!(".quest reward {HUNT} some"), "Usage: .quest").await;
}

/// One counted objective is set, to no more than the quest asks; the
/// whole quest has every count, its items and its place, and the client
/// is told it is complete. A quest not in the log has nothing to set.
#[tokio::test]
async fn quest_complete_meets_a_logged_quests_objectives() {
    let (realm, mut a) = setup().await;
    let g = a.guid;
    say(&mut a, &format!(".quest complete {HUNT}"), "Not in the log").await;
    say(&mut a, &format!(".addquest {HUNT}"), "Added The Hunt").await;
    let state = move |m: &mut Map| {
        let data = m.realm.data.clone();
        let p = &m.players[&g];
        let l = &p.journal.log[p.journal.slot_of(HUNT).unwrap()];
        (
            l.kills[0],
            p.count_of(PELT),
            l.explored,
            crate::game::map::quests::complete(p, &data.npc.quests[&HUNT], l),
        )
    };
    say(
        &mut a,
        &format!(".quest complete {HUNT} 1 3"),
        "objective 1 at 3 of 8",
    )
    .await;
    assert_eq!(on_map(&realm, state).await, (3, 0, false, false));
    say(
        &mut a,
        &format!(".quest complete {HUNT} 1 99"),
        "objective 1 at 8 of 8",
    )
    .await;
    assert_eq!(on_map(&realm, state).await, (8, 0, false, false));
    say(
        &mut a,
        &format!(".quest complete {HUNT} 2 1"),
        "counts nothing as objective 2",
    )
    .await;
    say(&mut a, &format!(".quest complete {HUNT} 5 1"), "Usage: .quest").await;
    say(&mut a, &format!(".quest complete {HUNT} 1 0"), "objective 1 at 0 of 8").await;
    a.say(&format!(".quest complete {HUNT}")).await;
    a.wait_for("SMSG_QUESTUPDATE_COMPLETE", |m| {
        matches!(m, ServerOpcodeMessage::SMSG_QUESTUPDATE_COMPLETE(c) if c.quest_id == HUNT)
            .then_some(())
    })
    .await;
    assert_eq!(on_map(&realm, state).await, (8, 4, true, true));
}

/// One flight master's node is known, the others not; a node there isn't
/// is refused.
#[tokio::test]
async fn debug_taxi_with_a_node_teaches_that_one() {
    let (realm, mut a) = setup().await;
    let g = a.guid;
    say(
        &mut a,
        &format!(".debug taxi {FAR_NODE}"),
        "Flight path 3 known: Node 3",
    )
    .await;
    let knows = move |m: &mut Map| {
        let mask = &m.players[&g].row.state.taxi_mask;
        [NEAR_NODE, FAR_NODE].map(|n| crate::game::map::npc::knows_node(mask, n))
    };
    assert_eq!(on_map(&realm, knows).await, [false, true]);
    say(&mut a, ".debug taxi 99", "Usage: .debug taxi").await;
    say(&mut a, ".debug taxi here", "Usage: .debug taxi").await;
    assert_eq!(on_map(&realm, knows).await, [false, true]);
}

/// Bound where they stand, on their map, with a Hearthstone if they had
/// none and no second one after.
#[tokio::test]
async fn bind_binds_where_the_player_stands_and_gives_a_hearthstone() {
    let (realm, mut a) = setup().await;
    let g = a.guid;
    let stones = move |m: &mut Map| m.players[&g].count_of(HEARTHSTONE);
    let before = on_map(&realm, stones).await;
    let at = (START.0 + 12.0, START.1 - 7.0, START.2);
    a.heartbeat(at.0, at.1, at.2).await;
    a.say(".bind").await;
    a.wait_for("SMSG_BINDPOINTUPDATE", |m| {
        matches!(m, ServerOpcodeMessage::SMSG_BINDPOINTUPDATE(_)).then_some(())
    })
    .await;
    a.system_message("Bound here").await;
    let bound = on_map(&realm, move |m| {
        let b = m.players[&g].row.state.bind.unwrap();
        (b.map, b.x, b.y, b.z)
    })
    .await;
    assert_eq!(bound, (0, at.0, at.1, at.2));
    assert_eq!(on_map(&realm, stones).await, before.max(1));
    say(&mut a, ".bind", "Bound here").await;
    assert_eq!(on_map(&realm, stones).await, before.max(1));
    say(&mut a, ".bind there", "Usage: .bind").await;
}

/// Experience into a level's bar, and the levels it comes to; none or
/// less is refused.
#[tokio::test]
async fn modify_xp_fills_the_bar_and_levels() {
    let (realm, mut a) = setup().await;
    let g = a.guid;
    say(&mut a, ".character level 5", "Level 5").await;
    let state = move |m: &mut Map| {
        let p = &m.players[&g];
        (p.level(), p.fields.get_u32(PLAYER_XP))
    };
    a.say(".modify xp 300").await;
    a.say(".guid").await;
    a.system_message("Target").await;
    assert_eq!(on_map(&realm, state).await, (5, 300));
    let to_six = on_map(&realm, |m| m.realm.data.xp_to_level(5)).await;
    a.say(&format!(".modify xp {to_six}")).await;
    a.say(".guid").await;
    a.system_message("Target").await;
    assert_eq!(on_map(&realm, state).await, (6, 300));
    say(&mut a, ".modify xp 0", "Experience goes from 1").await;
    say(&mut a, ".modify xp -40", "Experience goes from 1").await;
    assert_eq!(on_map(&realm, state).await, (6, 300));
}

/// A player is told there is no such command, for each of them, and
/// nothing of theirs changes.
#[tokio::test]
async fn a_player_has_none_of_the_cold_commands() {
    let (realm, mut a) = setup().await;
    let g = a.guid;
    let state = move |m: &mut Map| {
        let p = &m.players[&g];
        (
            p.journal.rewarded.len(),
            p.row.state.bind.map(|b| (b.x, b.y)),
            p.row.state.taxi_mask.clone(),
            p.fields.get_u32(PLAYER_XP),
        )
    };
    let before = on_map(&realm, move |m| {
        m.players.get_mut(&g).unwrap().gm_level = crate::accounts::PLAYER;
        state(m)
    })
    .await;
    a.heartbeat(START.0 + 9.0, START.1, START.2).await;
    for line in [
        format!(".quest reward {HUNT}"),
        format!(".quest complete {HUNT}"),
        ".bind".to_owned(),
        format!(".debug taxi {FAR_NODE}"),
        ".modify xp 500".to_owned(),
    ] {
        say(&mut a, &line, "There is no such command").await;
    }
    assert_eq!(on_map(&realm, state).await, before);
}
