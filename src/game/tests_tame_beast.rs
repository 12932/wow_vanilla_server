//! Tame Beast and a hunter's pet on the real world, as a player has them:
//! the twenty seconds of the channel on a beast where it lives, what
//! breaks it and what refuses it, the pet that comes, a rod's charm let
//! go, and the pet's life after (abandoned, put away and called, dead and
//! revived, fed, trained). The world goes at [`SPEED`] where a test waits
//! a channel out.

use std::sync::Arc;
use std::time::Duration;

use wow_world_messages::Guid;
use wow_world_messages::vanilla::opcodes::ServerOpcodeMessage;
use wow_world_messages::vanilla::*;

use crate::game::Realm;
use crate::game::fields::*;
use crate::game::harness::{self, Client};
use crate::game::map::creature::Life;
use crate::game::map::pets::{self, Kind};
use crate::game::map::{Map, MapHandle};
use crate::game::tests_events::{done, finish_cast, go, take, until, use_on, visit};
use crate::game::tests_pets::cast;

static DB: std::sync::LazyLock<std::path::PathBuf> =
    std::sync::LazyLock::new(|| crate::game::harness::real_data("db"));

fn have_data() -> bool {
    DB.as_path().join("vmangos.sqlite").exists()
}

/// How fast the world goes for a channel waited out: its twenty seconds
/// in two of the machine's.
const SPEED: f64 = 10.0;

const TAME_BEAST: u32 = 1515;
const SMSG_CAST_RESULT: u16 = 0x130;

/// A Dire Mottled Boar of Durotar: level 6 to 7, tameable.
const BOAR: u32 = 3099;
/// A Thunder Lizard of Durotar: a beast of level 9 to 10 no one tames.
const THUNDER_LIZARD: u32 = 3130;
/// A Savannah Huntress of the Barrens: tameable, level 11 to 12.
const SAVANNAH_HUNTRESS: u32 = 3415;

/// The real world, its players plain ones (a GM is no one's enemy).
fn realm() -> Arc<Realm> {
    let mut cfg = harness::test_config();
    cfg.everyone_gm = false;
    let (store, startup) = crate::game::store::Store::open(":memory:").expect("a store");
    Realm::new(cfg, store, startup, harness::load_real(DB.as_path()), None)
}

/// The world at [`SPEED`], for a test that waits a channel out: asked
/// before the clock is first looked at.
fn sped_up() {
    assert!(
        crate::clock::start_at(SPEED),
        "the clock was looked at before the test set its speed"
    );
}

/// A hunter of `race` at `level` with the tamer's spells, their mana full,
/// and undying: the walk is of the taming, not of the fight it is.
async fn hunter(
    realm: &Arc<Realm>,
    account: &str,
    race: Race,
    level: u8,
) -> (Client, Guid, MapHandle) {
    let mut c = Client::connect(realm, account);
    let name = format!("{}{}", &account[..1], account[1..].to_lowercase());
    let g = c.enter(&name, race, Class::Hunter).await;
    c.send(CMSG_COMPLETE_CINEMATIC {}).await;
    let map = realm.registry.online(g).expect("online").map();
    map.query(move |m| {
        let data = m.realm.data.clone();
        let p = m.players.get_mut(&g).unwrap();
        crate::game::map::stats::set_level(p, &data, level);
        p.misc.undying = true;
        for spell in pets::TAMER_SPELLS {
            crate::game::map::spells::learn(m, g, spell);
        }
        rested(m, g);
    })
    .await;
    (c, g, map)
}

/// `g`'s health and mana full, and no cooldown in their way.
fn rested(m: &mut Map, g: Guid) {
    let p = m.players.get_mut(&g).unwrap();
    for (now, max) in [
        (UNIT_FIELD_HEALTH, UNIT_FIELD_MAXHEALTH),
        (UNIT_FIELD_POWER1, UNIT_FIELD_MAXPOWER1),
    ] {
        let full = p.fields.get_u32(max);
        p.fields.set_u32(now, full);
    }
    p.caster.gcd_until = None;
    p.caster.cooldowns.clear();
    p.caster.category_cooldowns.clear();
}

fn channelling(m: &Map, g: Guid, spell: u32) -> bool {
    m.players[&g]
        .caster
        .casting
        .as_ref()
        .is_some_and(|c| c.spell == spell && c.channel_until.is_some())
}

/// The hunter's pet out, if one is.
fn pet_of(m: &Map, g: Guid) -> Option<Guid> {
    m.players[&g].owned.pet
}

/// `c`, rested, casts Tame Beast at `beast` and the channel begins: when.
async fn begin_taming(c: &Client, map: &MapHandle, beast: Guid) -> std::time::Instant {
    let g = c.guid;
    map.query(move |m| rested(m, g)).await;
    let began = crate::clock::now();
    cast(c, TAME_BEAST, Some(beast)).await;
    assert!(
        until(map, move |m| channelling(m, g, TAME_BEAST)).await,
        "the channel begins"
    );
    began
}

/// The channel begun at `began` is waited out, and five seconds of the
/// world's more: the hunter's pet, if one came.
async fn waited_out(map: &MapHandle, g: Guid, began: std::time::Instant) -> Option<Guid> {
    assert!(
        until(map, move |m| pet_of(m, g).is_some()
            || crate::clock::since(began) > Duration::from_secs(25))
        .await,
        "twenty-five seconds of the world's go by"
    );
    map.query(move |m| pet_of(m, g)).await.flatten()
}

/// A wild creature as its spawn has it: its entry, level, faction, whether
/// it is players' foe, and its spawn; none if it is gone, dead, or
/// someone's.
fn wild(m: &Map, g: Guid) -> Option<(u32, u32, u32, bool, Option<u32>)> {
    let c = m.creature(g)?;
    (c.alive() && c.owner.is_none() && c.pet.is_none()).then(|| {
        (
            c.entry,
            c.fields.get_u32(UNIT_FIELD_LEVEL),
            c.fields.get_u32(UNIT_FIELD_FACTIONTEMPLATE),
            c.hostile_to_players,
            c.spawn_guid,
        )
    })
}

/// How long until the dead creature `g` comes back, in seconds.
fn respawns_in(m: &Map, g: Guid) -> Option<u64> {
    match m.creature(g)?.life {
        Life::Dead { respawn_at, .. } => {
            Some(respawn_at.saturating_duration_since(m.now).as_secs())
        }
        _ => None,
    }
}

/// The times `g`'s spawn comes back in, least and most, in seconds.
fn spawn_times(m: &Map, g: Guid) -> Option<(u64, u64)> {
    let s = m.realm.data.creature_spawn(m.creature(g)?.spawn_guid?)?;
    Some((
        u64::from(s.respawn_min),
        u64::from(s.respawn_max.max(s.respawn_min)),
    ))
}

/// A level-10 hunter of `race` casts Tame Beast on a beast of `entry`
/// where it lives and channels the twenty seconds out: the beast is their
/// pet, at the level it had, rebellious and unhappy, eating what its
/// `family` eats (`eats`, `ItemPetFood`'s kinds as a mask); the wild one
/// is gone until its spawn's time.
async fn tamed_where_it_lives(account: &str, race: Race, entry: u32, family: u32, eats: u32) {
    if !have_data() {
        return;
    }
    sped_up();
    let realm = realm();
    let (mut c, g, _) = hunter(&realm, account, race, 10).await;
    let (map, beast, _) = visit(&realm, &mut c, entry).await;
    let (level, times) = map
        .query(move |m| {
            (
                m.creature(beast).unwrap().fields.get_u32(UNIT_FIELD_LEVEL),
                spawn_times(m, beast).expect("a spawn's"),
            )
        })
        .await
        .unwrap();
    let began = begin_taming(&c, &map, beast).await;
    let pet = waited_out(&map, g, began).await;
    let gone = map
        .query(move |m| (m.creature(beast).map(|c| c.alive()), respawns_in(m, beast)))
        .await
        .unwrap();
    assert!(
        pet.is_some(),
        "a pet after {:?} of the world's (the wild one alive, and back in: {gone:?})",
        crate::clock::since(began)
    );
    let pet = pet.unwrap();
    let (kind, of, is, record) = map
        .query(move |m| {
            let c = m.creature(pet).unwrap();
            let s = c.pet.as_deref().unwrap();
            (
                s.kind,
                c.entry,
                (
                    c.fields.get_u32(UNIT_FIELD_LEVEL),
                    c.fields.get_byte(UNIT_FIELD_BYTES_1, 1),
                    c.fields.get_u32(UNIT_FIELD_POWER1 + pets::POWER_HAPPINESS),
                    s.loyalty_points,
                    s.family,
                    s.food_mask,
                ),
                m.players[&g].row.state.pets.current.as_ref().map(|r| {
                    (
                        r.entry,
                        u32::from(r.level),
                        m.players[&g].row.state.pets.active,
                    )
                }),
            )
        })
        .await
        .unwrap();
    assert_eq!((kind, of), (Kind::Hunter, entry));
    let (pet_level, loyalty, happiness, points, its_family, food) = is;
    assert_eq!(pet_level, level, "at the level the beast had");
    assert_eq!(loyalty, 1, "rebellious");
    // 166,500 as it comes, less what its first hunger took.
    assert!(
        (140_000..=166_500).contains(&happiness),
        "unhappy: {happiness}"
    );
    assert!((900..=1_000).contains(&points), "loyalty points: {points}");
    assert_eq!(
        (its_family, food),
        (family, eats),
        "its family, and its food"
    );
    assert_eq!(record, Some((entry, level, true)), "kept as their pet");
    // The wild one went as the pet came, to come back on its spawn's time.
    let (alive, back_in) = gone;
    assert_eq!(alive, Some(false), "the wild one is gone from where it was");
    let back_in = back_in.expect("it comes back");
    assert!(
        (times.0.saturating_sub(30)..=times.1).contains(&back_in),
        "back in {back_in} s, its spawn's {times:?}"
    );
}

/// `ItemPetFood`'s kinds, as a family's mask has them.
const MEAT: u32 = 0x01;
const FISH: u32 = 0x02;
const CHEESE: u32 = 0x04;
const BREAD: u32 = 0x08;
const FUNGUS: u32 = 0x10;
const FRUIT: u32 = 0x20;

/// Tame Beast run its course gives the pet, in each of four starting
/// lands: an Orc's Dire Mottled Boar in Durotar (a boar eats anything), a
/// Tauren's Adult Plainstrider in Mulgore (cheese, fungus and fruit; its
/// spawn comes back in 375 s, not the five minutes most do), a Night
/// Elf's Nightsaber Stalker in Teldrassil (meat and fish) and a Dwarf's
/// Winter Wolf in Dun Morogh (meat).
mod tame_beast_run_its_course_gives_the_pet {
    use super::*;

    #[tokio::test]
    #[ignore = "extended"]
    async fn an_orcs_boar() {
        let all = MEAT | FISH | CHEESE | BREAD | FUNGUS | FRUIT;
        tamed_where_it_lives("TAMEORC", Race::Orc, BOAR, 5, all).await;
    }

    #[tokio::test]
    #[ignore = "extended"]
    async fn a_taurens_plainstrider() {
        let eats = CHEESE | FUNGUS | FRUIT;
        tamed_where_it_lives("TAMEBULL", Race::Tauren, 2956, 12, eats).await;
    }

    #[tokio::test]
    #[ignore = "extended"]
    async fn a_night_elfs_nightsaber() {
        tamed_where_it_lives("TAMEELF", Race::NightElf, 2043, 2, MEAT | FISH).await;
    }

    #[tokio::test]
    #[ignore = "extended"]
    async fn a_dwarfs_winter_wolf() {
        tamed_where_it_lives("TAMEDWARF", Race::Dwarf, 1131, 1, MEAT).await;
    }
}

/// The beast fights its tamer while they channel, and the blows don't
/// break the channel: the hunter is hurt, the channel goes on, and the pet
/// comes.
#[tokio::test]
#[ignore = "extended"]
async fn the_beast_fights_its_tamer_through_the_channel() {
    if !have_data() {
        return;
    }
    sped_up();
    let realm = realm();
    let (mut c, g, _) = hunter(&realm, "FOUGHT", Race::Orc, 10).await;
    let (map, beast, _) = visit(&realm, &mut c, BOAR).await;
    let began = begin_taming(&c, &map, beast).await;
    let hurt = until(&map, move |m| {
        let f = &m.players[&g].fields;
        f.get_u32(UNIT_FIELD_HEALTH) < f.get_u32(UNIT_FIELD_MAXHEALTH)
            || !channelling(m, g, TAME_BEAST)
    })
    .await;
    let (channel, victim, armor) = map
        .query(move |m| {
            (
                channelling(m, g, TAME_BEAST),
                m.creature(beast).map(|c| c.combat.victim),
                m.players[&g].fields.get_u32(UNIT_FIELD_RESISTANCES),
            )
        })
        .await
        .unwrap();
    assert!(
        hurt && channel,
        "hurt while the channel goes on, {:?} of the world's in",
        crate::clock::since(began)
    );
    assert_eq!(victim, Some(g), "the boar is at its tamer");
    assert_eq!(armor, 0, "the tamer's armor is down while they tame");
    assert!(
        waited_out(&map, g, began).await.is_some(),
        "and the pet comes"
    );
}

/// The hunter's client is told the channel stopped: the spell failed,
/// interrupted, and the channel bar is taken down.
async fn told_it_broke(c: &mut Client) {
    let g = c.guid;
    c.wait_for("SMSG_SPELL_FAILURE of Tame Beast", |m| match m {
        ServerOpcodeMessage::SMSG_SPELL_FAILURE(f)
            if f.guid == g && f.spell == TAME_BEAST && f.result == SpellCastResult::Interrupted =>
        {
            Some(())
        }
        _ => None,
    })
    .await;
    c.wait_for("MSG_CHANNEL_UPDATE of no time left", |m| match m {
        ServerOpcodeMessage::MSG_CHANNEL_UPDATE(u) if u.time == 0 => Some(()),
        _ => None,
    })
    .await;
}

/// The channel broken, its twenty seconds gone by: no pet, and the beast
/// is as it was, alive and wild.
async fn no_pet_came(map: &MapHandle, g: Guid, beast: Guid, began: std::time::Instant) {
    assert_eq!(waited_out(map, g, began).await, None, "no pet");
    let (is, kept) = map
        .query(move |m| {
            (
                wild(m, beast).map(|w| w.0),
                m.players[&g].row.state.pets.current.is_some(),
            )
        })
        .await
        .unwrap();
    assert_eq!(is, Some(BOAR), "the boar still wild, and alive");
    assert!(!kept, "and no pet kept");
}

/// A step breaks the taming: the client is told, and no pet comes.
#[tokio::test]
#[ignore = "extended"]
async fn a_step_breaks_the_taming() {
    if !have_data() {
        return;
    }
    sped_up();
    let realm = realm();
    let (mut c, g, _) = hunter(&realm, "STEPPED", Race::Orc, 10).await;
    let (map, beast, _) = visit(&realm, &mut c, BOAR).await;
    let began = begin_taming(&c, &map, beast).await;
    c.clear();
    let at = map.query(move |m| m.players[&g].position()).await.unwrap();
    c.heartbeat(at.x + 1.0, at.y, at.z).await;
    told_it_broke(&mut c).await;
    no_pet_came(&map, g, beast, began).await;
}

/// A stun breaks the taming: the client is told, and no pet comes.
#[tokio::test]
#[ignore = "extended"]
async fn a_stun_breaks_the_taming() {
    if !have_data() {
        return;
    }
    /// Hammer of Justice, rank 1: three seconds' stun.
    const HAMMER_OF_JUSTICE: u32 = 853;
    sped_up();
    let realm = realm();
    let (mut c, g, _) = hunter(&realm, "STUNNED", Race::Orc, 10).await;
    let (map, beast, _) = visit(&realm, &mut c, BOAR).await;
    let began = begin_taming(&c, &map, beast).await;
    c.clear();
    map.query(move |m| {
        crate::game::map::spells::cast_triggered(m, beast, HAMMER_OF_JUSTICE, Some(g));
    })
    .await;
    told_it_broke(&mut c).await;
    no_pet_came(&map, g, beast, began).await;
}

/// `c` casts Tame Beast at `target` and is refused: the pet tame failure
/// they are told, the cast's failure code, and whether a channel began.
async fn refused(
    c: &mut Client,
    map: &MapHandle,
    target: Guid,
) -> (PetTameFailureReason, u8, bool) {
    let g = c.guid;
    map.query(move |m| rested(m, g)).await;
    c.clear();
    cast(c, TAME_BEAST, Some(target)).await;
    let reason = c
        .wait_for("SMSG_PET_TAME_FAILURE", |m| match m {
            ServerOpcodeMessage::SMSG_PET_TAME_FAILURE(f) => Some(f.reason),
            _ => None,
        })
        .await;
    let result = c
        .wait_frame("Tame Beast's failed cast result", SMSG_CAST_RESULT, |b| {
            b.len() >= 6 && b[..4] == TAME_BEAST.to_le_bytes() && b[4] == 2
        })
        .await;
    let began = map
        .query(move |m| m.players[&g].caster.casting.is_some())
        .await
        .unwrap();
    (reason, result[5], began)
}

/// Tame Beast is refused as it is cast, with its reason, and its failure
/// is not to be reported again: a beast no one tames, one above the
/// hunter's level, and another hunter's pet.
#[tokio::test]
#[ignore = "extended"]
async fn tame_beast_is_refused_with_its_reason() {
    if !have_data() {
        return;
    }
    let quiet = SpellCastResult::DontReport.as_int();
    let realm = realm();
    let (mut c, g, _) = hunter(&realm, "REFUSED", Race::Orc, 10).await;

    let (map, lizard, _) = visit(&realm, &mut c, THUNDER_LIZARD).await;
    assert_eq!(
        refused(&mut c, &map, lizard).await,
        (PetTameFailureReason::NotTameable, quiet, false),
        "a Thunder Lizard"
    );

    let (map, huntress, _) = visit(&realm, &mut c, SAVANNAH_HUNTRESS).await;
    let level = map
        .query(move |m| {
            m.creature(huntress)
                .unwrap()
                .fields
                .get_u32(UNIT_FIELD_LEVEL)
        })
        .await
        .unwrap();
    assert!(level > 10, "the huntress is above them: {level}");
    assert_eq!(
        refused(&mut c, &map, huntress).await,
        (PetTameFailureReason::TooHighLevel, quiet, false),
        "a Savannah Huntress"
    );

    // Another hunter's boar, beside them.
    let (map, _, at) = visit(&realm, &mut c, BOAR).await;
    let (mut other, owner, _) = hunter(&realm, "OWNER", Race::Dwarf, 10).await;
    let theirs = go(&realm, &mut other, 1, at).await;
    let pet = theirs
        .query(move |m| {
            pets::give_pet(m, owner, BOAR, 7).expect("a boar given");
            pet_of(m, owner).unwrap()
        })
        .await
        .unwrap();
    c.sees(pet).await;
    assert_eq!(
        refused(&mut c, &map, pet).await,
        (PetTameFailureReason::CreatureAlreadyOwned, quiet, false),
        "another's boar"
    );
    assert_eq!(
        map.query(move |m| pet_of(m, g)).await.unwrap(),
        None,
        "and no pet for any of it"
    );
}

/// The Orcs' first rod, its quest, its channel and the tame it casts.
const ROD_TRAINER: u32 = 3171;
const ROD_QUEST: u32 = 6062;
const ROD: u32 = 15917;
const ROD_CHANNEL: u32 = 19694;
const ROD_TAME: u32 = 19681;

/// The orc hunter of `account` with the first rod's quest, beside a Dire
/// Mottled Boar where it lives: the client, the hunter, the map, the boar.
async fn with_the_rod(realm: &Arc<Realm>, account: &str) -> (Client, Guid, MapHandle, Guid) {
    let (mut c, g, _) = hunter(realm, account, Race::Orc, 10).await;
    take(realm, &mut c, ROD_TRAINER, ROD_QUEST, &[]).await;
    let (map, beast, _) = visit(realm, &mut c, BOAR).await;
    (c, g, map, beast)
}

/// A taming rod's twenty seconds waited out charm its beast and do the
/// quest, and the charm holds for its ten minutes: at nine and a half the
/// boar is still theirs, and by ten and a half it has gone (Despawn
/// Caster), quietly, to come back on its spawn's time. The world goes at
/// fifty times its speed: eleven minutes in thirteen seconds.
#[tokio::test]
#[ignore = "extended"]
async fn a_rods_tame_charms_for_ten_minutes_and_does_the_quest() {
    if !have_data() {
        return;
    }
    assert!(
        crate::clock::start_at(50.0),
        "the clock was looked at before the test set its speed"
    );
    let realm = realm();
    let (mut c, g, map, beast) = with_the_rod(&realm, "RODTIME").await;
    use_on(&mut c, &map, ROD, beast).await;
    assert!(
        until(&map, move |m| channelling(m, g, ROD_CHANNEL)).await,
        "the rod's channel"
    );
    let began = crate::clock::now();
    assert!(
        until(&map, move |m| m.players[&g].owned.charm == Some(beast)).await,
        "the boar charmed"
    );
    let channel = crate::clock::since(began);
    let charmed = crate::clock::now();
    // Seen under way a look or two late, at a second of the world's a look.
    assert!(
        (Duration::from_secs(15)..Duration::from_secs(40)).contains(&channel),
        "after the channel's twenty seconds: {channel:?}"
    );
    let (credit, lasts) = map
        .query(move |m| {
            // Nothing that wanders by is to end it early.
            let c = m.creature_mut(beast).unwrap();
            c.fields.set_u32(UNIT_FIELD_MAXHEALTH, 1_000_000);
            c.fields.set_u32(UNIT_FIELD_HEALTH, 1_000_000);
            let tick = crate::game::map::auras::auras(m, beast).and_then(|a| {
                a.effects()
                    .find(|(h, x)| h.spell == ROD_TAME && x.period.is_some())
                    .and_then(|(_, x)| x.period)
            });
            (done(m, g, ROD_QUEST), tick)
        })
        .await
        .unwrap();
    assert!(credit, "the quest done");
    assert_eq!(lasts, Some(Duration::from_secs(600)), "ten minutes");
    let wait = |until: u64| {
        let left = Duration::from_secs(until).saturating_sub(crate::clock::since(charmed));
        tokio::time::sleep(crate::clock::real(left))
    };
    wait(570).await;
    assert_eq!(
        map.query(move |m| (m.players[&g].owned.charm, wild(m, beast).is_some()))
            .await
            .unwrap(),
        (Some(beast), false),
        "still theirs {:?} on",
        crate::clock::since(charmed)
    );
    wait(630).await;
    let (charm, alive, back_in, times) = map
        .query(move |m| {
            (
                m.players[&g].owned.charm,
                m.creature(beast).map(|c| c.alive()),
                respawns_in(m, beast),
                spawn_times(m, beast),
            )
        })
        .await
        .unwrap();
    assert_eq!(
        (charm, alive),
        (None, Some(false)),
        "gone {:?} on",
        crate::clock::since(charmed)
    );
    let (least, most) = times.expect("its spawn's times");
    let back_in = back_in.expect("it comes back");
    assert!(
        (least.saturating_sub(60)..=most).contains(&back_in),
        "back in {back_in} s, its spawn's {least} to {most}"
    );
}

/// A rod's charm let go (`CMSG_PET_ABANDON`) is its spawn again: there,
/// alive, at its level, of its own side and to players what it was, turned
/// on the one who held it; and killed, it comes back on its spawn's time.
#[tokio::test]
#[ignore = "extended"]
async fn a_rods_charm_let_go_is_its_spawn_again() {
    if !have_data() {
        return;
    }
    let realm = realm();
    let (mut c, g, map, beast) = with_the_rod(&realm, "RODDER").await;
    let (before, times) = map
        .query(move |m| (wild(m, beast), spawn_times(m, beast)))
        .await
        .unwrap();
    assert!(before.is_some_and(|b| b.4.is_some()), "a spawn: {before:?}");
    use_on(&mut c, &map, ROD, beast).await;
    assert!(
        until(&map, move |m| channelling(m, g, ROD_CHANNEL)).await,
        "the rod's channel"
    );
    map.query(move |m| finish_cast(m, g)).await;
    assert!(
        until(&map, move |m| done(m, g, ROD_QUEST)
            && m.players[&g].owned.charm == Some(beast))
        .await,
        "the boar charmed, the quest done"
    );
    c.send(CMSG_PET_ABANDON { pet: beast }).await;
    assert!(
        until(&map, move |m| m.players[&g].owned.charm.is_none()).await,
        "the boar let go"
    );
    let (after, tame_on, at_them) = map
        .query(move |m| {
            (
                wild(m, beast),
                crate::game::map::auras::auras(m, beast)
                    .is_some_and(|a| a.holders.iter().any(|h| h.spell == ROD_TAME)),
                m.creature(beast)
                    .is_some_and(|c| c.threat.iter().any(|(t, _)| *t == g)),
            )
        })
        .await
        .unwrap();
    assert_eq!(after, before, "the boar is its spawn again");
    assert!(!tame_on, "the tame is off it");
    assert!(at_them, "and it turns on the one who held it");
    // Killed, it lies and comes back as that spawn does.
    let back_in = map
        .query(move |m| {
            let hp = m.creature(beast).unwrap().fields.get_u32(UNIT_FIELD_HEALTH);
            crate::game::map::combat::deal_damage(m, g, beast, hp);
            respawns_in(m, beast)
        })
        .await
        .unwrap()
        .expect("dead, to come back");
    let (least, most) = times.expect("its spawn's times");
    assert!(
        (least.saturating_sub(30)..=most + 600).contains(&back_in),
        "back in {back_in} s, its spawn's {least} to {most}"
    );
}
