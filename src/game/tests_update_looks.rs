//! What the map's update looks at: the creatures and objects something has
//! happened to, not every one on the map. A continent asleep with forty
//! players in one valley paid, every update, for a look through its
//! twenty thousand creatures' fields (the values flush) and, every tenth,
//! through its eight thousand objects' observers (the quest objects);
//! each look here finds what a look through everything found.

use wow_world_messages::Guid;
use wow_world_messages::vanilla::*;

use super::tests_p3_cast_kit::*;
use crate::game::data::GameObjectSpawn;
use crate::game::fields::{UNIT_FIELD_HEALTH, UNIT_NPC_FLAGS};
use crate::game::harness::{self, Client};
use crate::game::map::Map;
use crate::game::map::gameobject::GameObject;
use crate::game::tests_p3_combat::spawn;
use crate::game::tests_p3_entity::on;
use crate::game::tests_p3_entity_objects::object;

/// Wait until `c` has been told each of `wanted`, a creature's health.
async fn healths_told(c: &mut Client, wanted: &[(Guid, i32)]) {
    let mut left = wanted.to_vec();
    while !left.is_empty() {
        let told = c
            .gets(harness::WAIT, |m| {
                let healths: Vec<(Guid, i32)> = harness::values(m)
                    .into_iter()
                    .filter_map(|(g, mask)| match mask {
                        UpdateMask::Unit(u) => Some((g, u.unit_health()?)),
                        _ => None,
                    })
                    .collect();
                (!healths.is_empty()).then_some(healths)
            })
            .await
            .unwrap_or_else(|| panic!("never told {left:?}"));
        left.retain(|w| !told.contains(w));
    }
}

/// The values flush looks at the creatures had to change since the last
/// (`Map::creature_mut`, by guid, and `Map::creature_at_mut`, by key), and
/// at one just added: each once, whatever was done to it, and none of the
/// rest. What it finds changed goes to those who see it, as it did when
/// every creature on the map was looked at; and it leaves nothing dirty.
#[tokio::test]
async fn the_values_flush_looks_at_the_creatures_had_to_change_and_tells_what_changed() {
    let realm = fast_realm(|_| {});
    let (mut a, g, map) = human(&realm, "A", "Alice", Class::Warrior).await;
    let [one, two, three] = on(&map, move |m| {
        [3.0, 4.0, 5.0].map(|yards| spawn(m, g, KOBOLD, 5, yards))
    })
    .await;
    for c in [one, two, three] {
        a.sees(c).await;
    }
    let (touched, after) = on(&map, move |m| {
        // What came before is flushed, and nothing is left to look at.
        m.update();
        assert_eq!(m.values_touched, Vec::<usize>::new());
        let key = |m: &Map, c: Guid| m.creature_by_guid[&c];
        // One by its guid, twice; one by its key; the third only read.
        m.creature_mut(one)
            .unwrap()
            .fields
            .set_u32(UNIT_FIELD_HEALTH, 70_000);
        m.creature_mut(one)
            .unwrap()
            .fields
            .set_u32(UNIT_NPC_FLAGS, 1);
        let k = key(m, two);
        m.creature_at_mut(k)
            .unwrap()
            .fields
            .set_u32(UNIT_FIELD_HEALTH, 60_000);
        assert!(!m.creature(three).unwrap().fields.is_dirty());
        // A newcomer is to be looked at too.
        let four = spawn(m, g, KOBOLD, 5, 6.0);
        let mut touched = m.values_touched.clone();
        touched.sort_unstable();
        let mut expected = vec![key(m, one), k, key(m, four)];
        expected.sort_unstable();
        m.update();
        let clean = [one, two, three, four].map(|c| {
            let c = m.creature(c).unwrap();
            !c.fields.is_dirty() && !c.values_touched
        });
        ((touched, expected), (m.values_touched.clone(), clean))
    })
    .await;
    assert_eq!(touched.0, touched.1, "each had to change once, and no other");
    assert_eq!(after, (Vec::new(), [true; 4]), "all flushed");
    healths_told(&mut a, &[(one, 70_000), (two, 60_000)]).await;
}

const CRATE: u32 = 997_951;

/// A crate at `at`, as spawn `guid`.
fn crate_at(m: &mut Map, guid: u32, at: Vector3d) -> Guid {
    let t = m.realm.data.gameobject_templates[&CRATE].clone();
    let spawn = GameObjectSpawn {
        guid,
        entry: CRATE,
        map: 0,
        x: at.x,
        y: at.y,
        z: at.z,
        state: 1,
        ..Default::default()
    };
    m.add_gameobject(GameObject::from_spawn(&t, &spawn))
}

/// Each player's known game objects, for the quest objects' look, come
/// from the players' known sets where those are fewer than the map's
/// objects, and from the objects' observers otherwise: the same lists,
/// in the same order, either way.
#[tokio::test]
async fn a_players_known_objects_are_the_same_from_their_known_set_as_from_the_objects_observers() {
    let realm = fast_realm(|d| {
        d.gameobject_templates
            .insert(CRATE, object(CRATE, 5, "Crate", &[]));
    });
    let (mut a, g, map) = human(&realm, "A", "Alice", Class::Warrior).await;
    let near = on(&map, move |m| {
        let p = m.players[&g].position();
        // Three beside her, added out of their guids' order; many far off,
        // which she doesn't know.
        let near = [3u32, 1, 2].map(|n| {
            crate_at(
                m,
                n,
                Vector3d {
                    x: p.x + n as f32,
                    ..p
                },
            )
        });
        for n in 0..40u32 {
            crate_at(
                m,
                100 + n,
                Vector3d {
                    x: p.x + 2_000.0 + 60.0 * n as f32,
                    ..p
                },
            );
        }
        near
    })
    .await;
    for o in near {
        a.sees(o).await;
    }
    let (by_known, by_observers, fewer) = on(&map, move |m| {
        let known: usize = m.players.values().map(|p| p.known.len()).sum();
        (
            crate::game::map::quests::objects_by_known(m),
            crate::game::map::quests::objects_by_observers(m),
            known < m.gameobjects.len(),
        )
    })
    .await;
    assert!(fewer, "she knows fewer things than the map has objects");
    assert_eq!(by_known.get(&g), Some(&near.to_vec()), "in the order they were added");
    assert_eq!(by_known, by_observers);
}
