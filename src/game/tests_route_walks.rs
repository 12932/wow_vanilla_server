//! The scripted quests of the written routes from level 6 to 22, walked
//! against the real data when it is here: a character of the quest's race,
//! class and level takes it where it is given, does what a player does (an
//! item used at a well, a beast tamed, a guard healed, a summons killed
//! and looted, one seen safe along a road) and is rewarded where it ends.
//! Before these, each was only checked for a source in reach.

use std::sync::Arc;
use std::time::Duration;

use wow_world_messages::Guid;
use wow_world_messages::vanilla::*;

use crate::game::Realm;
use crate::game::guid;
use crate::game::harness::Client;
use crate::game::map::{Map, MapHandle};
use crate::game::tests_events::{
    beside, choose, done, emote_at, finish_cast, go, health, hero, hostile, item_at, npc, object,
    option, put, rewarded, skip, spawn, step_in, take, turn_in, until, until_mut, use_on, visit,
};
use crate::game::tests_pets;

/// [`visit`], of the object `entry` whatever creature has its number too
/// (the wells' are archaeologists', Lillith's table's a gorilla's).
async fn at_object(realm: &Arc<Realm>, c: &mut Client, entry: u32) -> (MapHandle, Guid, Vector3d) {
    let s = realm
        .data
        .gameobject_spawns
        .values()
        .flatten()
        .filter(|s| s.entry == entry)
        .min_by_key(|s| s.guid)
        .expect("spawned");
    let (id, at) = (
        s.map,
        Vector3d {
            x: s.x,
            y: s.y,
            z: s.z,
        },
    );
    let map = go(realm, c, id, beside(at)).await;
    let (which, at) = map
        .query(move |m| object(m, entry))
        .await
        .flatten()
        .expect("here");
    put(&map, c, beside(at)).await;
    (map, which, at)
}

/// [`turn_in`], at the object `ender`.
async fn turn_in_at_object(
    realm: &Arc<Realm>,
    c: &mut Client,
    ender: u32,
    quest: u32,
) -> MapHandle {
    let g = c.guid;
    let (map, which, _) = at_object(realm, c, ender).await;
    map.query(move |m| crate::game::map::quests::choose_reward(m, g, which, quest, 0))
        .await;
    assert!(
        until(&map, move |m| rewarded(m, g, quest)).await,
        "{quest} rewarded"
    );
    map
}

/// What `c` casts runs its course, until `what` holds: else the casts
/// refused them meanwhile, by spell and reason (`SMSG_CAST_RESULT`'s).
async fn casts(
    c: &mut Client,
    map: &MapHandle,
    what: impl Fn(&mut Map) -> bool + Send + Clone + 'static,
) -> Result<(), Vec<(u32, u8)>> {
    const SMSG_CAST_RESULT: u16 = 0x130;
    let g = c.guid;
    let held = until_mut(map, move |m| {
        if what(m) {
            return true;
        }
        finish_cast(m, g);
        what(m)
    })
    .await;
    if held {
        return Ok(());
    }
    Err(c
        .take_frames(SMSG_CAST_RESULT)
        .into_iter()
        .filter(|b| b.len() >= 6 && b[4] == 2)
        .map(|b| (u32::from_le_bytes([b[0], b[1], b[2], b[3]]), b[5]))
        .collect())
}

/// `c` casts `spell` at `target`, no cooldown in its way.
async fn cast_at(c: &Client, map: &MapHandle, spell: u32, target: Guid) {
    let g = c.guid;
    map.query(move |m| {
        let p = m.players.get_mut(&g).unwrap();
        p.caster.gcd_until = None;
        p.caster.cooldowns.clear();
        p.caster.category_cooldowns.clear();
    })
    .await;
    tests_pets::cast(c, spell, Some(target)).await;
}

/// `c` uses `item` from their bags on the object `object`.
async fn use_on_object(c: &mut Client, map: &MapHandle, item: u32, object: Guid) {
    let g = c.guid;
    let (bag, slot) = map
        .query(move |m| {
            let p = m.players.get_mut(&g).unwrap();
            p.caster.gcd_until = None;
            p.caster.cooldowns.clear();
            p.caster.category_cooldowns.clear();
            item_at(m, g, item)
        })
        .await
        .flatten()
        .unwrap_or_else(|| panic!("item {item} in the bags"));
    c.send(CMSG_USE_ITEM {
        bag_index: bag,
        bag_slot: slot,
        spell_index: 0,
        targets: SpellCastTargets {
            target_flags: SpellCastTargets_SpellCastTargetFlags::empty().set_unit(
                SpellCastTargets_SpellCastTargetFlags_Unit::Gameobject { gameobject: object },
            ),
        },
    })
    .await;
}

/// `c` opens the corpse or chest `from` (a chest by hand) and takes
/// `item` out of it, with all else in it, as auto-loot does.
async fn loot(c: &mut Client, map: &MapHandle, from: Guid, item: u32) {
    let g = c.guid;
    if guid::is_unit(from) {
        c.send(CMSG_LOOT { guid: from }).await;
    } else {
        c.send(CMSG_GAMEOBJ_USE { guid: from }).await;
    }
    assert!(
        until(map, move |m| m.players[&g].looting == Some(from)).await,
        "{from} opens, for {item}"
    );
    for slot in 0..16 {
        c.send(CMSG_AUTOSTORE_LOOT_ITEM { item_slot: slot }).await;
    }
    assert!(
        until(map, move |m| item_at(m, g, item).is_some()).await,
        "{item} looted from {from}"
    );
    c.send(CMSG_LOOT_RELEASE { guid: from }).await;
}

/// `g` is not to be worn down by what the walk fights.
fn sturdy(m: &mut Map, g: Guid) {
    let p = m.players.get_mut(&g).unwrap();
    p.fields
        .set_u32(crate::game::fields::UNIT_FIELD_MAXHEALTH, 1_000_000);
    p.fields
        .set_u32(crate::game::fields::UNIT_FIELD_HEALTH, 1_000_000);
}

/// `g` kills `victim`, in one blow.
fn kill(m: &mut Map, g: Guid, victim: Guid) {
    let hp = health(m, victim).0;
    crate::game::map::combat::deal_damage(m, g, victim, hp);
}

/// `g` kills what would fight them within `yards`, until they are out of
/// combat: what a player does before a spell that wants peace.
async fn clears(map: &MapHandle, g: Guid, yards: f32) -> bool {
    until_mut(map, move |m| {
        let at = m.players[&g].position();
        let d = |p: Vector3d| ((p.x - at.x).powi(2) + (p.y - at.y).powi(2)).sqrt();
        let foes: Vec<Guid> = m
            .creatures
            .iter()
            .filter(|(_, c)| c.alive() && d(c.position) <= yards)
            .map(|(_, c)| c.guid)
            .collect();
        for f in foes {
            if hostile(m, f, g) {
                kill(m, g, f);
            }
        }
        !m.unit_fields(g).is_some_and(|f| {
            f.has_flag(
                crate::game::fields::UNIT_FIELD_FLAGS,
                crate::game::map::player::UNIT_FLAG_IN_COMBAT,
            )
        })
    })
    .await
}

/// The nearest creature of `entry` alive within `yards` of `g`.
fn near(m: &Map, g: Guid, entry: u32, yards: f32) -> Option<Guid> {
    let at = m.players[&g].position();
    let d = |p: Vector3d| ((p.x - at.x).powi(2) + (p.y - at.y).powi(2)).sqrt();
    m.creatures
        .iter()
        .filter(|(_, c)| c.entry == entry && c.alive() && d(c.position) <= yards)
        .min_by(|a, b| d(a.1.position).total_cmp(&d(b.1.position)))
        .map(|(_, c)| c.guid)
}

/// The nearest object of `entry` within `yards` of `g`.
fn object_near(m: &Map, g: Guid, entry: u32, yards: f32) -> Option<Guid> {
    let at = m.players[&g].position();
    let d = |p: Vector3d| ((p.x - at.x).powi(2) + (p.y - at.y).powi(2)).sqrt();
    m.gameobjects
        .iter()
        .filter(|(_, o)| o.entry == entry && d(o.position) <= yards)
        .min_by(|a, b| d(a.1.position).total_cmp(&d(b.1.position)))
        .map(|(_, o)| o.guid)
}

/// `g` beside the creature `who`, wherever it has got to.
async fn beside_it(map: &MapHandle, c: &mut Client, who: Guid) {
    let at = map
        .query(move |m| m.position_of(who))
        .await
        .flatten()
        .expect("it is here");
    put(
        map,
        c,
        Vector3d {
            x: at.x + 2.0,
            y: at.y,
            z: at.z,
        },
    )
    .await;
}

/// `g` kills the `entry` that has come within `yards` and loots `item`
/// from it.
async fn kill_and_loot(c: &mut Client, map: &MapHandle, entry: u32, yards: f32, item: u32) {
    let g = c.guid;
    assert!(
        until_mut(map, move |m| {
            skip(m, Duration::from_secs(2));
            near(m, g, entry, yards).is_some()
        })
        .await,
        "{entry} comes"
    );
    let it = map
        .query(move |m| near(m, g, entry, yards))
        .await
        .flatten()
        .unwrap();
    beside_it(map, c, it).await;
    map.query(move |m| kill(m, g, it)).await;
    assert!(
        until(map, move |m| m.creature(it).is_some_and(|c| !c.alive())).await,
        "{entry} dies"
    );
    loot(c, map, it, item).await;
}

/// A quest done by an item used beside a spell focus: taken from
/// `giver`, its item used at the object `focus`, turned in at `giver`.
#[allow(clippy::too_many_arguments)]
async fn offering(
    realm: &Arc<Realm>,
    account: &str,
    race: Race,
    level: u8,
    giver: u32,
    quest: u32,
    before: &'static [u32],
    item: u32,
    focus: u32,
) -> (Client, MapHandle) {
    let (mut c, g, _) = hero(realm, account, race, Class::Warrior, level).await;
    take(realm, &mut c, giver, quest, before).await;
    let (map, _, _) = at_object(realm, &mut c, focus).await;
    assert_eq!(
        map.query(move |m| (item_at(m, g, item).is_some(), done(m, g, quest)))
            .await,
        Some((true, false)),
        "{quest}: its item given, and it waits on its event"
    );
    use_on(&mut c, &map, item, g).await;
    assert_eq!(
        casts(&mut c, &map, move |m| done(m, g, quest)).await,
        Ok(()),
        "{quest} done at {focus}"
    );
    turn_in(realm, &mut c, giver, quest).await;
    (c, map)
}

const MULL: u32 = 2948;

/// Winterhoof Cleansing: the totem at the Winterhoof Water Well.
async fn winterhoof_cleansing(realm: &Arc<Realm>) {
    offering(
        realm,
        "WINTER",
        Race::Tauren,
        6,
        MULL,
        754,
        &[748],
        5411,
        2913,
    )
    .await;
}

/// Thunderhorn Cleansing: the totem at the Stormbull Water Well.
async fn thunderhorn_cleansing(realm: &Arc<Realm>) {
    offering(
        realm,
        "THUNDER",
        Race::Tauren,
        8,
        MULL,
        758,
        &[756],
        5415,
        2911,
    )
    .await;
}

/// Wildmane Cleansing: the totem at the Wildmane Water Pump.
async fn wildmane_cleansing(realm: &Arc<Realm>) {
    offering(
        realm,
        "WILDMANE",
        Race::Tauren,
        10,
        MULL,
        760,
        &[759],
        5416,
        2909,
    )
    .await;
}

/// Sathrah's Sacrifice: the spinnerets offered at the fountain of the
/// Temple of the Moon, where her spirit rises.
async fn sathrahs_sacrifice(realm: &Arc<Realm>) {
    const SPIRIT: u32 = 7411;
    let (c, map) = offering(
        realm,
        "SATHRAH",
        Race::NightElf,
        10,
        7313,
        2520,
        &[2518],
        8155,
        138498,
    )
    .await;
    let g = c.guid;
    assert!(
        map.query(move |m| near(m, g, SPIRIT, 100.0).is_some())
            .await
            .unwrap(),
        "the spirit of Sathrah rises at the fountain"
    );
}

/// Trial of the Lake: a Shrine Bauble out of a container on the bed of
/// Lake Elune'ara, used at the Shrine of Remulos, within the half hour.
async fn trial_of_the_lake(
    realm: &Arc<Realm>,
    account: &str,
    race: Race,
    quest: u32,
    before: &'static [u32],
) {
    const DENDRITE: u32 = 11802;
    const TAJARRI: u32 = 11799;
    const CONTAINER: u32 = 177785;
    const BAUBLE: u32 = 15877;
    const SHRINE: u32 = 177788;
    let (mut c, g, _) = hero(realm, account, race, Class::Druid, 16).await;
    take(realm, &mut c, DENDRITE, quest, before).await;
    let (map, container, _) = at_object(realm, &mut c, CONTAINER).await;
    loot(&mut c, &map, container, BAUBLE).await;
    let (map, _, _) = at_object(realm, &mut c, SHRINE).await;
    use_on(&mut c, &map, BAUBLE, g).await;
    assert_eq!(
        casts(&mut c, &map, move |m| done(m, g, quest)).await,
        Ok(()),
        "{quest} done at the shrine"
    );
    turn_in(realm, &mut c, TAJARRI, quest).await;
}

async fn trial_of_the_lake_tauren(realm: &Arc<Realm>) {
    trial_of_the_lake(realm, "LAKEBULL", Race::Tauren, 28, &[27]).await;
}

async fn trial_of_the_lake_night_elf(realm: &Arc<Realm>) {
    trial_of_the_lake(realm, "LAKEELF", Race::NightElf, 29, &[26]).await;
}

/// The Demon Seed: a Flawed Power Stone from the stones by Ak'Zeloth (a
/// quest of its own, done as it is taken), used on the Altar of Fire.
async fn the_demon_seed(realm: &Arc<Realm>) {
    const QUEST: u32 = 924;
    const STONE_QUEST: u32 = 926;
    const AKZELOTH: u32 = 3521;
    const STONES: [u32; 3] = [5619, 5620, 5621];
    const STONE: u32 = 4986;
    const ALTAR: u32 = 3525;
    let (mut c, g, _) = hero(realm, "SEEDER", Race::Orc, Class::Warrior, 12).await;
    take(realm, &mut c, AKZELOTH, QUEST, &[809]).await;
    let spawned = |entry: u32| {
        let spawns = realm.data.gameobject_spawns.values().flatten();
        spawns.into_iter().any(|s| s.entry == entry)
    };
    let stones = STONES
        .into_iter()
        .find(|s| spawned(*s))
        .expect("the stones");
    turn_in_at_object(realm, &mut c, stones, STONE_QUEST).await;
    let (map, altar, _) = at_object(realm, &mut c, ALTAR).await;
    assert_eq!(
        map.query(move |m| item_at(m, g, STONE).is_some()).await,
        Some(true),
        "a Flawed Power Stone from the stones"
    );
    use_on_object(&mut c, &map, STONE, altar).await;
    // Both halves of it: the altar used (the stone's spell opens its
    // lock), and the spell's own word that the seed is destroyed.
    let cast = casts(&mut c, &map, move |m| done(m, g, QUEST)).await;
    let halves = map
        .query(move |m| {
            let j = &m.players[&g].journal;
            j.slot_of(QUEST)
                .map(|s| (j.log[s].kills[0], j.log[s].explored))
        })
        .await
        .flatten();
    assert_eq!(
        (cast, halves),
        (Ok(()), Some((1, true))),
        "{QUEST} done at the altar"
    );
    turn_in(realm, &mut c, AKZELOTH, QUEST).await;
}

fn channelling(m: &Map, g: Guid, spell: u32) -> bool {
    m.players[&g]
        .caster
        .casting
        .as_ref()
        .is_some_and(|c| c.spell == spell && c.channel_until.is_some())
}

/// Taming the Beast, a race's three: each rod's channel run out on a beast
/// where it lives charms it and does the quest; the beast let go, the next
/// is taken; the third's reward teaches Tame Beast.
async fn taming_the_beast(
    realm: &Arc<Realm>,
    account: &str,
    race: Race,
    trainer: u32,
    rods: [(u32, u32, u32, u32); 3],
) {
    const TAME_BEAST: u32 = 1515;
    const CALL_PET: u32 = 883;
    const DISMISS_PET: u32 = 2641;
    let (mut c, g, _) = hero(realm, account, race, Class::Hunter, 10).await;
    for (quest, rod, channel, beast) in rods {
        take(realm, &mut c, trainer, quest, &[]).await;
        let (map, beast, _) = visit(realm, &mut c, beast).await;
        map.query(move |m| sturdy(m, g)).await;
        use_on(&mut c, &map, rod, beast).await;
        assert!(
            until(&map, move |m| channelling(m, g, channel)).await,
            "{quest}: the rod's channel"
        );
        assert_eq!(
            casts(&mut c, &map, move |m| done(m, g, quest)
                && m.players[&g].owned.charm == Some(beast))
            .await,
            Ok(()),
            "{quest}: the beast charmed, the quest done"
        );
        // Let go, as a player dismisses it: one charm at a time.
        c.send(CMSG_PET_ABANDON { pet: beast }).await;
        assert!(
            until(&map, move |m| m.players[&g].owned.charm.is_none()).await,
            "{quest}: the beast let go"
        );
        turn_in(realm, &mut c, trainer, quest).await;
    }
    let map = realm.registry.online(g).expect("online").map();
    let known = map
        .query(move |m| {
            let p = &m.players[&g];
            [TAME_BEAST, CALL_PET, DISMISS_PET].map(|s| p.spells.contains(&s))
        })
        .await
        .unwrap();
    assert_eq!(known, [true; 3], "Tame Beast learned from the third");
}

/// The Tauren's: an Adult Plainstrider, a Prairie Stalker, a Swoop.
async fn taming_the_beast_tauren(realm: &Arc<Realm>) {
    taming_the_beast(
        realm,
        "TAMEBULL",
        Race::Tauren,
        3065,
        [
            (6061, 15914, 19688, 2956),
            (6087, 15915, 19689, 2959),
            (6088, 15916, 19692, 2970),
        ],
    )
    .await;
}

/// The Orcs' and Trolls': a Dire Mottled Boar, a Surf Crawler, an Armored
/// Scorpid.
async fn taming_the_beast_orc(realm: &Arc<Realm>) {
    taming_the_beast(
        realm,
        "TAMEORC",
        Race::Orc,
        3171,
        [
            (6062, 15917, 19694, 3099),
            (6083, 15919, 19696, 3107),
            (6082, 15920, 19697, 3126),
        ],
    )
    .await;
}

/// The Night Elves': a Webwood Lurker, a Nightsaber Stalker, a Strigid
/// Screecher.
async fn taming_the_beast_night_elf(realm: &Arc<Realm>) {
    taming_the_beast(
        realm,
        "TAMEELF",
        Race::NightElf,
        3601,
        [
            (6063, 15921, 19693, 1998),
            (6101, 15922, 19699, 2043),
            (6102, 15923, 19700, 1996),
        ],
    )
    .await;
}

/// The Shattered Salute: Shenthul saluted.
async fn the_shattered_salute(realm: &Arc<Realm>) {
    const QUEST: u32 = 2460;
    const SHENTHUL: u32 = 3401;
    let (mut c, g, _) = hero(realm, "SALUTER", Race::Orc, Class::Rogue, 20).await;
    let map = take(realm, &mut c, SHENTHUL, QUEST, &[]).await;
    let shenthul = map.query(|m| npc(m, SHENTHUL)).await.flatten().unwrap().0;
    assert_eq!(
        map.query(move |m| done(m, g, QUEST)).await,
        Some(false),
        "it waits on the salute"
    );
    emote_at(&c, TextEmote::Salute, shenthul).await;
    assert!(
        until(&map, move |m| done(m, g, QUEST)).await,
        "{QUEST} done"
    );
    turn_in(realm, &mut c, SHENTHUL, QUEST).await;
}

/// A priest's Garments: the wounded guard healed with Lesser Heal's second
/// rank, then blessed with Power Word: Fortitude.
async fn garments(
    realm: &Arc<Realm>,
    account: &str,
    race: Race,
    trainer: u32,
    quest: u32,
    guard: u32,
) {
    const LESSER_HEAL: u32 = 2052;
    const FORTITUDE: u32 = 1243;
    let (mut c, g, _) = hero(realm, account, race, Class::Priest, 5).await;
    take(realm, &mut c, trainer, quest, &[]).await;
    let (map, guard, _) = visit(realm, &mut c, guard).await;
    tests_pets::learn(&map, g, &[LESSER_HEAL, FORTITUDE]);
    assert!(
        until(&map, move |m| m.players[&g].spells.contains(&FORTITUDE)).await,
        "the priest's spells"
    );
    // The blessing before the heal does nothing: the guard waits for the
    // heal.
    cast_at(&c, &map, LESSER_HEAL, guard).await;
    let healed = move |m: &mut Map| {
        crate::game::map::event_ai::scripted(m, guard).is_some_and(|s| s.phase == 1)
    };
    assert_eq!(
        casts(&mut c, &map, healed).await,
        Ok(()),
        "{quest}: healed, the guard waits for the blessing"
    );
    assert_eq!(
        map.query(move |m| done(m, g, quest)).await,
        Some(false),
        "{quest}: not done by the heal alone"
    );
    cast_at(&c, &map, FORTITUDE, guard).await;
    assert_eq!(
        casts(&mut c, &map, move |m| done(m, g, quest)).await,
        Ok(()),
        "{quest}: blessed, it is done"
    );
    turn_in(realm, &mut c, trainer, quest).await;
}

async fn garments_of_the_moon(realm: &Arc<Realm>) {
    garments(realm, "MOONPRIEST", Race::NightElf, 3600, 5621, 12429).await;
}

async fn garments_of_the_light_human(realm: &Arc<Realm>) {
    garments(realm, "LIGHTPRIEST", Race::Human, 377, 5624, 12423).await;
}

async fn garments_of_the_light_dwarf(realm: &Arc<Realm>) {
    garments(realm, "DWARFPRIEST", Race::Dwarf, 1226, 5625, 12427).await;
}

async fn garments_of_spirituality(realm: &Arc<Realm>) {
    garments(realm, "TROLLPRIEST", Race::Troll, 3706, 5648, 12430).await;
}

async fn garments_of_darkness(realm: &Arc<Realm>) {
    garments(realm, "DARKPRIEST", Race::Undead, 2129, 5650, 12428).await;
}

/// Deeprun Rat Roundup: the flute played at five rats of the tram, which
/// follow, enthralled; Monty takes them off the piper's hands.
async fn deeprun_rat_roundup(realm: &Arc<Realm>) {
    const QUEST: u32 = 6661;
    const MONTY: u32 = 12997;
    const FLUTE: u32 = 17117;
    const RAT: u32 = 13016;
    const ENTHRALLED: u32 = 13017;
    let (mut c, g, _) = hero(realm, "PIPER", Race::Human, Class::Warrior, 10).await;
    let map = take(realm, &mut c, MONTY, QUEST, &[]).await;
    let mut rats: Vec<Guid> = map
        .query(|m| {
            m.creatures
                .iter()
                .filter(|(_, c)| c.entry == RAT && c.alive())
                .map(|(_, c)| c.guid)
                .collect()
        })
        .await
        .unwrap();
    rats.sort_by_key(|r| r.guid());
    assert!(rats.len() >= 5, "{} rats in the tram", rats.len());
    rats.truncate(5);
    for (i, rat) in rats.iter().copied().enumerate() {
        beside_it(&map, &mut c, rat).await;
        use_on(&mut c, &map, FLUTE, rat).await;
        assert_eq!(
            casts(&mut c, &map, move |m| m
                .creature(rat)
                .is_some_and(|c| c.entry == ENTHRALLED))
            .await,
            Ok(()),
            "rat {i} enthralled"
        );
        assert!(
            until(&map, move |m| {
                let p = &m.players[&g];
                p.journal
                    .slot_of(QUEST)
                    .is_some_and(|s| p.journal.log[s].kills[0] as usize > i)
            })
            .await,
            "rat {i} counted"
        );
    }
    assert_eq!(map.query(move |m| done(m, g, QUEST)).await, Some(true));
    turn_in(realm, &mut c, MONTY, QUEST).await;
    // His bash sends the enthralled away.
    assert!(
        until_mut(&map, move |m| {
            skip(m, Duration::from_secs(2));
            rats.iter().all(|r| {
                m.creature(*r)
                    .is_none_or(|c| !c.alive() || c.entry != ENTHRALLED)
            })
        })
        .await,
        "the rats leave the piper"
    );
}

/// Lost in Battle: the Beaten Corpse, looked at closer.
async fn lost_in_battle(realm: &Arc<Realm>) {
    const QUEST: u32 = 4921;
    const MANKRIK: u32 = 3432;
    const CORPSE: u32 = 10668;
    let (mut c, g, _) = hero(realm, "WIDOWER", Race::Orc, Class::Warrior, 20).await;
    take(realm, &mut c, MANKRIK, QUEST, &[]).await;
    let (map, corpse, _) = visit(realm, &mut c, CORPSE).await;
    let id = option(&mut c, corpse, "inspect the body").await;
    choose(&c, corpse, id).await;
    assert!(
        until(&map, move |m| done(m, g, QUEST)).await,
        "{QUEST} done"
    );
    turn_in(realm, &mut c, MANKRIK, QUEST).await;
}

/// The Binding: the quest's item used at its Summoning Circle brings the
/// demon, which turns on its summoner; killed, the quest is done, and its
/// reward teaches the demon's summons.
#[allow(clippy::too_many_arguments)]
async fn the_binding(
    realm: &Arc<Realm>,
    account: &str,
    race: Race,
    level: u8,
    giver: u32,
    quest: u32,
    before: &'static [u32],
    item: u32,
    circle: u32,
    demon: u32,
    lesson: u32,
) {
    let (mut c, g, _) = hero(realm, account, race, Class::Warlock, level).await;
    take(realm, &mut c, giver, quest, before).await;
    let (map, _, _) = visit(realm, &mut c, circle).await;
    map.query(move |m| sturdy(m, g)).await;
    use_on(&mut c, &map, item, g).await;
    assert_eq!(
        casts(&mut c, &map, move |m| near(m, g, demon, 40.0).is_some()).await,
        Ok(()),
        "{quest}: the demon comes to the circle"
    );
    let it = map
        .query(move |m| near(m, g, demon, 40.0))
        .await
        .flatten()
        .unwrap();
    assert!(
        until_mut(&map, move |m| {
            skip(m, Duration::from_secs(2));
            crate::game::map::combat::can_attack(m, g, it)
        })
        .await,
        "{quest}: the demon turns on its summoner"
    );
    // A second summons while it is up brings no second demon.
    use_on(&mut c, &map, item, g).await;
    for _ in 0..25 {
        map.query(move |m| finish_cast(m, g)).await;
        tokio::time::sleep(Duration::from_millis(20)).await;
    }
    let demons = map
        .query(move |m| {
            m.creatures
                .iter()
                .filter(|(_, c)| c.entry == demon && c.alive())
                .count()
        })
        .await
        .unwrap();
    assert_eq!(demons, 1, "{quest}: one demon at a time");
    map.query(move |m| kill(m, g, it)).await;
    assert!(
        until(&map, move |m| done(m, g, quest)).await,
        "{quest} done by the demon's death"
    );
    turn_in(realm, &mut c, giver, quest).await;
    let map = realm.registry.online(g).expect("online").map();
    assert!(
        until(&map, move |m| m.players[&g].spells.contains(&lesson)).await,
        "{quest}: the demon's summons learned"
    );
}

/// The Undead's (and the Orc's, by way of Tirisfal), under the Undercity's
/// Magic Quarter.
async fn the_binding_undercity(realm: &Arc<Realm>) {
    the_binding(
        realm,
        "BINDERUD",
        Race::Undead,
        10,
        5675,
        1471,
        &[1473],
        6284,
        37097,
        5676,
        697,
    )
    .await;
}

/// The Human's and the Gnome's, under the Slaughtered Lamb.
async fn the_binding_stormwind(realm: &Arc<Realm>) {
    the_binding(
        realm,
        "BINDERSW",
        Race::Human,
        10,
        6122,
        1689,
        &[1688],
        6928,
        92015,
        5676,
        697,
    )
    .await;
}

/// The Horde's succubus, in Orgrimmar's Cleft of Shadow.
async fn the_binding_orgrimmar(realm: &Arc<Realm>) {
    the_binding(
        realm,
        "BINDEROG",
        Race::Orc,
        20,
        5875,
        1513,
        &[1512],
        6626,
        105576,
        5677,
        712,
    )
    .await;
}

/// Echeyakee: the horn blown at his lair brings the white lion, whose
/// hide is the quest.
async fn echeyakee(realm: &Arc<Realm>) {
    const QUEST: u32 = 881;
    const SERGRA: u32 = 3338;
    const HORN: u32 = 10327;
    const LAIR: u32 = 164651;
    const LION: u32 = 3475;
    const HIDE: u32 = 5100;
    let (mut c, g, _) = hero(realm, "LIONHUNT", Race::Orc, Class::Warrior, 16).await;
    take(realm, &mut c, SERGRA, QUEST, &[903]).await;
    let (map, _, _) = at_object(realm, &mut c, LAIR).await;
    map.query(move |m| sturdy(m, g)).await;
    use_on(&mut c, &map, HORN, g).await;
    assert_eq!(
        casts(&mut c, &map, move |m| near(m, g, LION, 100.0).is_some()).await,
        Ok(()),
        "Echeyakee comes to the horn"
    );
    kill_and_loot(&mut c, &map, LION, 100.0, HIDE).await;
    assert_eq!(map.query(move |m| done(m, g, QUEST)).await, Some(true));
    turn_in(realm, &mut c, SERGRA, QUEST).await;
}

/// Ishamuhale: a zhevra's carcass, fresh, laid at the Dead Tree brings
/// the raptor, whose fang is the quest.
async fn ishamuhale(realm: &Arc<Realm>) {
    const QUEST: u32 = 882;
    const JORN: u32 = 3387;
    const ZHEVRA: u32 = 3242;
    const CARCASS: u32 = 10338;
    const TREE: u32 = 164644;
    const RAPTOR: u32 = 3257;
    const FANG: u32 = 5101;
    let (mut c, g, _) = hero(realm, "FANGHUNT", Race::Tauren, Class::Warrior, 19).await;
    take(realm, &mut c, JORN, QUEST, &[3261]).await;
    let (map, _, _) = visit(realm, &mut c, ZHEVRA).await;
    map.query(move |m| sturdy(m, g)).await;
    kill_and_loot(&mut c, &map, ZHEVRA, 30.0, CARCASS).await;
    let (map, _, _) = at_object(realm, &mut c, TREE).await;
    use_on(&mut c, &map, CARCASS, g).await;
    assert_eq!(
        casts(&mut c, &map, move |m| near(m, g, RAPTOR, 100.0).is_some()).await,
        Ok(()),
        "Ishamuhale comes to the carcass"
    );
    kill_and_loot(&mut c, &map, RAPTOR, 100.0, FANG).await;
    assert_eq!(map.query(move |m| done(m, g, QUEST)).await, Some(true));
    turn_in(realm, &mut c, JORN, QUEST).await;
}

/// The Blackwood Corrupted: the bowl filled at Auberdine's moonwell, a
/// sample from each of the furbolgs' stores, and the food laid by their
/// northern bonfire, where Xabraxxis comes for it and leaves his bag.
async fn the_blackwood_corrupted(realm: &Arc<Realm>) {
    const QUEST: u32 = 4763;
    const THUNDRIS: u32 = 3649;
    const BOWL: u32 = 12346;
    const FILLED: u32 = 12347;
    const MOONWELL: u32 = 174795;
    const STORES: [(u32, u32); 3] = [(175330, 12341), (175331, 12342), (175329, 12343)];
    const BONFIRE: u32 = 175338;
    const XABRAXXIS: u32 = 10373;
    const BAG: u32 = 177624;
    const TALISMAN: u32 = 12355;
    let (mut c, g, _) = hero(realm, "CLEANSER", Race::NightElf, Class::Warrior, 18).await;
    take(realm, &mut c, THUNDRIS, QUEST, &[4762]).await;
    let (map, _, _) = at_object(realm, &mut c, MOONWELL).await;
    map.query(move |m| sturdy(m, g)).await;
    use_on(&mut c, &map, BOWL, g).await;
    assert_eq!(
        casts(&mut c, &map, move |m| item_at(m, g, FILLED).is_some()).await,
        Ok(()),
        "the bowl filled at the moonwell"
    );
    for (store, sample) in STORES {
        let (map, store, _) = at_object(realm, &mut c, store).await;
        loot(&mut c, &map, store, sample).await;
    }
    let (map, _, _) = at_object(realm, &mut c, BONFIRE).await;
    // The bowl is not set down in a fight, and the furbolgs are all about.
    assert!(clears(&map, g, 40.0).await, "the bonfire cleared");
    use_on(&mut c, &map, FILLED, g).await;
    assert_eq!(
        casts(&mut c, &map, move |m| crate::game::map::map_events::active(
            m, 3938
        ))
        .await,
        Ok(()),
        "the food laid by the bonfire"
    );
    assert!(
        until_mut(&map, move |m| {
            skip(m, Duration::from_secs(2));
            near(m, g, XABRAXXIS, 100.0).is_some()
        })
        .await,
        "Xabraxxis comes"
    );
    let demon = map
        .query(move |m| near(m, g, XABRAXXIS, 100.0))
        .await
        .flatten()
        .unwrap();
    beside_it(&map, &mut c, demon).await;
    map.query(move |m| kill(m, g, demon)).await;
    assert!(
        until(&map, move |m| object_near(m, g, BAG, 30.0).is_some()).await,
        "his bag is left"
    );
    let bag = map
        .query(move |m| object_near(m, g, BAG, 30.0))
        .await
        .flatten()
        .unwrap();
    let at = map
        .query(move |m| m.gameobject(bag).map(|o| o.position))
        .await
        .flatten()
        .unwrap();
    put(&map, &mut c, at).await;
    loot(&mut c, &map, bag, TALISMAN).await;
    assert_eq!(map.query(move |m| done(m, g, QUEST)).await, Some(true));
    turn_in(realm, &mut c, THUNDRIS, QUEST).await;
}

/// `g` kills fresh `fodder` beside them, one at a time, until a death
/// brings `entry`; how many it took.
async fn kill_until_comes(
    map: &MapHandle,
    g: Guid,
    fodder: u32,
    entry: u32,
    most: u32,
) -> Option<u32> {
    for n in 1..=most {
        let came = map
            .query(move |m| {
                let f = spawn(m, g, fodder, 3.0);
                kill(m, g, f);
                near(m, g, entry, 100.0).is_some()
            })
            .await
            .unwrap();
        if came || until_within(map, 3, move |m| near(m, g, entry, 100.0).is_some()).await {
            return Some(n);
        }
    }
    None
}

/// [`until`], for `tries` looks only.
async fn until_within(
    map: &MapHandle,
    tries: u32,
    what: impl Fn(&Map) -> bool + Send + Clone + 'static,
) -> bool {
    for _ in 0..tries {
        let w = what.clone();
        if map.query(move |m| w(m)).await.unwrap_or(false) {
            return true;
        }
        tokio::time::sleep(Duration::from_millis(10)).await;
    }
    false
}

/// The Dead Fields: the fields entered, and Nightlash, whom the death of
/// a Rot Hide Gladerunner brings one time in five, killed for her essence.
async fn the_dead_fields(realm: &Arc<Realm>) {
    const QUEST: u32 = 437;
    const HADREC: u32 = 1952;
    const GLADERUNNER: u32 = 1772;
    const NIGHTLASH: u32 = 1983;
    const ESSENCE: u32 = 3622;
    let (mut c, g, _) = hero(realm, "FIELDER", Race::Undead, Class::Warrior, 14).await;
    take(realm, &mut c, HADREC, QUEST, &[]).await;
    let map = step_in(realm, &mut c, 173).await;
    assert!(
        until(&map, move |m| {
            let p = &m.players[&g];
            p.journal
                .slot_of(QUEST)
                .is_some_and(|s| p.journal.log[s].explored)
        })
        .await,
        "the Dead Fields entered"
    );
    map.query(move |m| sturdy(m, g)).await;
    let took = kill_until_comes(&map, g, GLADERUNNER, NIGHTLASH, 200).await;
    assert!(took.is_some(), "Nightlash comes of a gladerunner's death");
    kill_and_loot(&mut c, &map, NIGHTLASH, 100.0, ESSENCE).await;
    assert_eq!(map.query(move |m| done(m, g, QUEST)).await, Some(true));
    turn_in(realm, &mut c, HADREC, QUEST).await;
}

/// Verog the Dervish: the death of a Kolkar of the Stagnant Oasis brings
/// him one time in fifty; his head is the quest.
async fn verog_the_dervish(realm: &Arc<Realm>) {
    const QUEST: u32 = 851;
    const REGTHAR: u32 = 3389;
    const KOLKAR: u32 = 3275;
    const VEROG: u32 = 3395;
    const HEAD: u32 = 5023;
    let (mut c, g, _) = hero(realm, "DERVISH", Race::Orc, Class::Warrior, 18).await;
    let map = take(realm, &mut c, REGTHAR, QUEST, &[850]).await;
    // He is summoned to one spot whichever Kolkar dies, the camp's tent.
    let tent = Vector3d {
        x: -1209.65,
        y: -2738.38,
        z: 102.646,
    };
    put(&map, &mut c, tent).await;
    map.query(move |m| sturdy(m, g)).await;
    let took = kill_until_comes(&map, g, KOLKAR, VEROG, 1500).await;
    assert!(took.is_some(), "Verog comes of a Kolkar's death");
    kill_and_loot(&mut c, &map, VEROG, 100.0, HEAD).await;
    assert_eq!(map.query(move |m| done(m, g, QUEST)).await, Some(true));
    turn_in(realm, &mut c, REGTHAR, QUEST).await;
}

/// Ulag the Cleaver: the Mausoleum Trigger pulled, he comes out of his
/// tomb six seconds on, and a second pull while he is up brings no
/// second Ulag; his death is the quest, and its reward teaches Defensive
/// Stance.
async fn ulag_the_cleaver(realm: &Arc<Realm>) {
    const QUEST: u32 = 1819;
    const DILLINGER: u32 = 1496;
    const TRIGGER: u32 = 104593;
    const ULAG: u32 = 6390;
    const DEFENSIVE_STANCE: u32 = 71;
    let (mut c, g, _) = hero(realm, "CLEAVER", Race::Undead, Class::Warrior, 10).await;
    take(realm, &mut c, DILLINGER, QUEST, &[1818]).await;
    let (map, trigger, _) = at_object(realm, &mut c, TRIGGER).await;
    map.query(move |m| sturdy(m, g)).await;
    c.send(CMSG_GAMEOBJ_USE { guid: trigger }).await;
    assert!(
        until_mut(&map, move |m| {
            skip(m, Duration::from_secs(2));
            near(m, g, ULAG, 60.0).is_some()
        })
        .await,
        "Ulag comes out"
    );
    c.send(CMSG_GAMEOBJ_USE { guid: trigger }).await;
    for _ in 0..25 {
        map.query(|m| skip(m, Duration::from_secs(2))).await;
        tokio::time::sleep(Duration::from_millis(20)).await;
    }
    let ulags = map
        .query(|m| {
            m.creatures
                .iter()
                .filter(|(_, c)| c.entry == ULAG && c.alive())
                .count()
        })
        .await
        .unwrap();
    assert_eq!(ulags, 1, "one Ulag at a time");
    let ulag = map
        .query(move |m| near(m, g, ULAG, 60.0))
        .await
        .flatten()
        .unwrap();
    map.query(move |m| kill(m, g, ulag)).await;
    assert!(
        until(&map, move |m| done(m, g, QUEST)).await,
        "{QUEST} done by his death"
    );
    turn_in(realm, &mut c, DILLINGER, QUEST).await;
    let map = realm.registry.online(g).expect("online").map();
    assert!(
        until(&map, move |m| m.players[&g]
            .spells
            .contains(&DEFENSIVE_STANCE))
        .await,
        "Defensive Stance learned"
    );
}

/// Proving Allegiance: a Candle of Beckoning out of Gunther's crate, lit
/// on Lillith's dinner table (two quests done as they are taken, open only
/// to one on this), brings Lillith Nefara, whose death is the quest.
async fn proving_allegiance(realm: &Arc<Realm>) {
    const QUEST: u32 = 409;
    const GUNTHER: u32 = 1497;
    const CANDLES: u32 = 431;
    const CRATE: u32 = 1586;
    const CANDLE: u32 = 3080;
    const SHADE: u32 = 410;
    const TABLE: u32 = 1557;
    const LILLITH: u32 = 1946;
    let (mut c, g, _) = hero(realm, "PROVER", Race::Undead, Class::Warrior, 12).await;
    take(realm, &mut c, GUNTHER, QUEST, &[366]).await;
    let map = turn_in_at_object(realm, &mut c, CRATE, CANDLES).await;
    assert_eq!(
        map.query(move |m| item_at(m, g, CANDLE).is_some()).await,
        Some(true),
        "a candle out of the crate"
    );
    let map = turn_in_at_object(realm, &mut c, TABLE, SHADE).await;
    assert_eq!(
        map.query(move |m| item_at(m, g, CANDLE).is_some()).await,
        Some(false),
        "the candle lit"
    );
    map.query(move |m| sturdy(m, g)).await;
    assert!(
        until_mut(&map, move |m| {
            skip(m, Duration::from_secs(2));
            near(m, g, LILLITH, 60.0).is_some()
        })
        .await,
        "Lillith Nefara comes to the candle"
    );
    let lillith = map
        .query(move |m| near(m, g, LILLITH, 60.0))
        .await
        .flatten()
        .unwrap();
    map.query(move |m| kill(m, g, lillith)).await;
    assert!(
        until(&map, move |m| done(m, g, QUEST)).await,
        "{QUEST} done by her death"
    );
    turn_in(realm, &mut c, GUNTHER, QUEST).await;
}

/// `g` stands by the creature `ward` as its script runs: it is kept whole
/// and hurried along, `g` with it; those of `foes` that have joined a
/// fight are killed, and those of `waves` once `ward` is in the fight too
/// (it is its walk home from one that brings the next); the scripts'
/// waits are cut short; until `over`.
async fn stands_by(
    map: &MapHandle,
    g: Guid,
    ward: u32,
    foes: &'static [u32],
    waves: &'static [u32],
    over: impl Fn(&mut Map) -> bool + Send + Clone + 'static,
) -> bool {
    // Two minutes at most: a walk at a creature's own pace is long.
    for _ in 0..4000 {
        let o = over.clone();
        let is_over = map
            .query(move |m| {
                skip(m, Duration::from_secs(1));
                let who = m
                    .creatures
                    .iter()
                    .filter(|(_, c)| c.entry == ward && c.alive())
                    .map(|(_, c)| c.guid)
                    .min_by_key(|w| w.guid());
                let joined = who
                    .and_then(|w| m.creature(w))
                    .is_some_and(|c| c.combat.attacking);
                let fighting: Vec<Guid> = m
                    .creatures
                    .iter()
                    .filter(|(_, c)| c.alive() && c.combat.attacking)
                    .filter(|(_, c)| {
                        foes.contains(&c.entry) || (joined && waves.contains(&c.entry))
                    })
                    .map(|(_, c)| c.guid)
                    .collect();
                for f in fighting {
                    kill(m, g, f);
                }
                if let Some(c) = who.and_then(|w| m.creature_mut(w)) {
                    c.speeds.walk = 30.0;
                    c.speeds.run = 30.0;
                    let max = c.fields.get_u32(crate::game::fields::UNIT_FIELD_MAXHEALTH);
                    c.fields
                        .set_u32(crate::game::fields::UNIT_FIELD_HEALTH, max);
                    let at = c.position;
                    if let Some(p) = m.players.get_mut(&g) {
                        p.movement.position = at;
                    }
                }
                o(m)
            })
            .await
            .unwrap_or(false);
        if is_over {
            return true;
        }
        tokio::time::sleep(Duration::from_millis(30)).await;
    }
    false
}

/// Where the creatures of `entries` within sight of `g` are and what they
/// are about, for a walk that stalls to say.
async fn state_of(map: &MapHandle, g: Guid, entries: &'static [u32]) -> Vec<String> {
    map.query(move |m| {
        let at = m.players[&g].position();
        let d = |p: Vector3d| ((p.x - at.x).powi(2) + (p.y - at.y).powi(2)).sqrt();
        let all: Vec<(Guid, u32)> = m
            .creatures
            .iter()
            .filter(|(_, c)| entries.contains(&c.entry) && d(c.position) <= 100.0)
            .map(|(_, c)| (c.guid, c.entry))
            .collect();
        all.into_iter()
            .map(|(w, entry)| {
                let phase = crate::game::map::event_ai::scripted(m, w).map(|s| s.phase);
                let c = m.creature(w).unwrap();
                format!(
                    "{entry} alive {} fighting {} phase {phase:?} at ({:.0}, {:.0}, {:.0})",
                    c.alive(),
                    c.combat.attacking,
                    c.position.x,
                    c.position.y,
                    c.position.z
                )
            })
            .collect()
    })
    .await
    .unwrap_or_default()
}

/// Protect Kaya: Kaya Flathoof walked out of the Grimtotem camp, through
/// the ambush at the road, to where she is safe.
async fn protect_kaya(realm: &Arc<Realm>) {
    const QUEST: u32 = 6523;
    const KAYA: u32 = 11856;
    const MAKABA: u32 = 11857;
    const GRIMTOTEM: &[u32] = &[11910, 11912, 11913];
    let (mut c, g, _) = hero(realm, "KAYAS", Race::Tauren, Class::Warrior, 18).await;
    let map = take(realm, &mut c, KAYA, QUEST, &[]).await;
    map.query(move |m| sturdy(m, g)).await;
    let safe = stands_by(&map, g, KAYA, GRIMTOTEM, &[], move |m| done(m, g, QUEST)).await;
    assert!(
        safe,
        "{QUEST} done where she is safe: {:?}",
        state_of(&map, g, &[KAYA, 11910, 11912, 11913]).await
    );
    turn_in(realm, &mut c, MAKABA, QUEST).await;
}

/// Vorsha the Lasher: Muglash walked to the Naga Brazier, the brazier put
/// out, two waves of naga and then Vorsha killed beside him.
async fn vorsha_the_lasher(realm: &Arc<Realm>) {
    const QUEST: u32 = 6641;
    const MUGLASH: u32 = 12717;
    const RUNNER: u32 = 12863;
    const BRAZIER: u32 = 178247;
    const VORSHA: &[u32] = &[12940];
    const NAGA: &[u32] = &[3713, 3712, 3717, 3944, 3711, 3715];
    const ALL: &[u32] = &[12717, 3713, 3712, 3717, 3944, 3711, 3715, 12940];
    let phase = |m: &mut Map| {
        npc(m, MUGLASH)
            .and_then(|(w, _)| crate::game::map::event_ai::scripted(m, w).map(|s| s.phase))
    };
    let (mut c, g, _) = hero(realm, "LASHER", Race::Orc, Class::Warrior, 23).await;
    let map = take(realm, &mut c, MUGLASH, QUEST, &[]).await;
    map.query(move |m| sturdy(m, g)).await;
    let waits = stands_by(&map, g, MUGLASH, VORSHA, NAGA, move |m| phase(m) == Some(1)).await;
    assert!(
        waits,
        "Muglash waits at the brazier: {:?}",
        state_of(&map, g, ALL).await
    );
    let (brazier, at) = map
        .query(|m| object(m, BRAZIER))
        .await
        .flatten()
        .expect("the brazier");
    put(&map, &mut c, beside(at)).await;
    c.send(CMSG_GAMEOBJ_USE { guid: brazier }).await;
    assert!(
        until_mut(&map, move |m| phase(m).is_some_and(|p| p >= 2)).await,
        "the brazier put out, Muglash goes on: {:?}",
        state_of(&map, g, ALL).await
    );
    let killed = stands_by(&map, g, MUGLASH, VORSHA, NAGA, move |m| done(m, g, QUEST)).await;
    assert!(
        killed,
        "{QUEST} done by Vorsha's death: {:?}",
        state_of(&map, g, ALL).await
    );
    turn_in(realm, &mut c, RUNNER, QUEST).await;
}

/// Counterattack!: the Kolkar that come at Regthar's word killed, twenty
/// of them bring Warlord Krom'zar, whose death leaves his banner.
async fn counterattack(realm: &Arc<Realm>) {
    const QUEST: u32 = 4021;
    const REGTHAR: u32 = 3389;
    const KOLKAR: [u32; 2] = [9523, 9524];
    const KROMZAR: u32 = 9456;
    const BANNER: u32 = 164690;
    const PIECE: u32 = 11227;
    let (mut c, g, _) = hero(realm, "COUNTER", Race::Orc, Class::Warrior, 20).await;
    let map = take(realm, &mut c, REGTHAR, QUEST, &[852]).await;
    // The field north of the bunker, where the warlord comes.
    let field = Vector3d {
        x: -297.6,
        y: -1839.2,
        z: 93.9,
    };
    put(&map, &mut c, field).await;
    map.query(move |m| sturdy(m, g)).await;
    let comes = until_mut(&map, move |m| {
        skip(m, Duration::from_secs(2));
        let kolkar: Vec<Guid> = m
            .creatures
            .iter()
            .filter(|(_, c)| KOLKAR.contains(&c.entry) && c.alive())
            .map(|(_, c)| c.guid)
            .collect();
        for k in kolkar {
            kill(m, g, k);
        }
        near(m, g, KROMZAR, 150.0).is_some()
    })
    .await;
    assert!(
        comes,
        "Krom'zar comes at twenty kills: {:?}",
        state_of(&map, g, &[9523, 9524, 9456]).await
    );
    let warlord = map
        .query(move |m| near(m, g, KROMZAR, 150.0))
        .await
        .flatten()
        .unwrap();
    beside_it(&map, &mut c, warlord).await;
    map.query(move |m| kill(m, g, warlord)).await;
    assert!(
        until_mut(&map, move |m| {
            skip(m, Duration::from_secs(1));
            object_near(m, g, BANNER, 60.0).is_some()
        })
        .await,
        "his banner is left"
    );
    let banner = map
        .query(move |m| object_near(m, g, BANNER, 60.0))
        .await
        .flatten()
        .unwrap();
    let at = map
        .query(move |m| m.gameobject(banner).map(|o| o.position))
        .await
        .flatten()
        .unwrap();
    put(&map, &mut c, beside(at)).await;
    assert!(clears(&map, g, 40.0).await, "the field cleared");
    loot(&mut c, &map, banner, PIECE).await;
    assert_eq!(map.query(move |m| done(m, g, QUEST)).await, Some(true));
    turn_in(realm, &mut c, REGTHAR, QUEST).await;
}

/// Whether `c` is shown `quest`'s details (`SMSG_QUESTGIVER_QUEST_DETAILS`)
/// in the next few seconds.
async fn shown(c: &mut Client, quest: u32) -> bool {
    for _ in 0..250 {
        let details = c.take_frames(crate::game::map::quests::SMSG_QUESTGIVER_QUEST_DETAILS_OPCODE);
        if details
            .iter()
            .any(|b| b.len() >= 12 && u32::from_le_bytes([b[8], b[9], b[10], b[11]]) == quest)
        {
            return true;
        }
        tokio::time::sleep(Duration::from_millis(20)).await;
    }
    false
}

/// The beached sea creatures and turtles of Darkshore: a hand on each
/// shows its quest, which gives its remains, and Gwennyth Bly'Leggonde
/// takes them, one at a time (three kinds of remains among the nine).
async fn beached_sea_creatures(realm: &Arc<Realm>) {
    const GWENNYTH: u32 = 10219;
    const BEACHED: [(u32, u32, u32); 9] = [
        (175226, 4728, 12242),
        (175227, 4730, 12242),
        (175230, 4733, 12242),
        (175233, 4723, 12242),
        (176190, 4722, 12289),
        (176191, 4732, 12289),
        (176196, 4727, 12289),
        (176197, 4725, 12292),
        (176198, 4731, 12292),
    ];
    let (mut c, g, start) = hero(realm, "BEACHED", Race::NightElf, Class::Warrior, 19).await;
    start
        .query(move |m| {
            m.players.get_mut(&g).unwrap().journal.rewarded.insert(4681);
        })
        .await;
    for (object, quest, remains) in BEACHED {
        let (map, which, _) = at_object(realm, &mut c, object).await;
        c.send(CMSG_GAMEOBJ_USE { guid: which }).await;
        assert!(shown(&mut c, quest).await, "{object} shows {quest}");
        c.send(CMSG_QUESTGIVER_ACCEPT_QUEST {
            guid: which,
            quest_id: quest,
        })
        .await;
        assert!(
            until(&map, move |m| done(m, g, quest)
                && item_at(m, g, remains).is_some())
            .await,
            "{quest} taken with its remains"
        );
        turn_in(realm, &mut c, GWENNYTH, quest).await;
    }
}

/// The extended tests `$name`, each the walk `$name` on a realm of its
/// own, so that they run at once.
macro_rules! walks {
    ($($name:ident,)*) => {
        $(
            #[tokio::test]
            #[ignore = "extended"]
            async fn $name() {
                if !crate::game::tests_events::have_data() {
                    return;
                }
                super::$name(&crate::game::tests_events::realm()).await;
            }
        )*
    };
}

/// An item used where the quest says, a spell cast on the one it names, an
/// emote, a word with a corpse.
mod the_routes_event_quests_are_walked {
    walks! {
        winterhoof_cleansing,
        thunderhorn_cleansing,
        wildmane_cleansing,
        sathrahs_sacrifice,
        trial_of_the_lake_tauren,
        trial_of_the_lake_night_elf,
        the_demon_seed,
        the_shattered_salute,
        garments_of_the_moon,
        garments_of_the_light_human,
        garments_of_the_light_dwarf,
        garments_of_spirituality,
        garments_of_darkness,
        deeprun_rat_roundup,
        lost_in_battle,
    }
}

/// The hunters' rods.
mod the_routes_taming_quests_are_walked {
    walks! {
        taming_the_beast_tauren,
        taming_the_beast_orc,
        taming_the_beast_night_elf,
    }
}

/// A target that is not spawned: brought by an item, an object, a death
/// or a quest's end.
mod the_routes_summoned_targets_are_walked {
    walks! {
        the_binding_undercity,
        the_binding_stormwind,
        the_binding_orgrimmar,
        echeyakee,
        ishamuhale,
        the_blackwood_corrupted,
        the_dead_fields,
        verog_the_dervish,
        ulag_the_cleaver,
        proving_allegiance,
    }
}

/// One to see safe along a road, a stand to make beside another, and the
/// quests a hand on a beached creature gives.
mod the_routes_escorts_and_stands_are_walked {
    walks! {
        protect_kaya,
        vorsha_the_lasher,
        counterattack,
        beached_sea_creatures,
    }
}
