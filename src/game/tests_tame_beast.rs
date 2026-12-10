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
use crate::game::tests_pets::{cast, pet_bar};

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
    realm_with(|_| {})
}

/// [`realm`], its settings as `tune` leaves them.
fn realm_with(tune: impl FnOnce(&mut crate::game::RealmConfig)) -> Arc<Realm> {
    let mut cfg = harness::test_config();
    cfg.everyone_gm = false;
    tune(&mut cfg);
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

/// Two hunters tame the one beast: the first to end their channel has it,
/// and the other's channel ends there, their client told, with no pet. The
/// world goes at four times its speed, the second ten of its seconds
/// behind the first.
#[tokio::test]
#[ignore = "extended"]
async fn the_first_of_two_tamers_has_the_beast() {
    if !have_data() {
        return;
    }
    assert!(
        crate::clock::start_at(4.0),
        "the clock was looked at before the test set its speed"
    );
    let realm = realm();
    let (mut a, ga, _) = hunter(&realm, "FIRST", Race::Orc, 10).await;
    let (mut b, gb, _) = hunter(&realm, "SECOND", Race::Troll, 10).await;
    let (map, beast, at) = visit(&realm, &mut a, BOAR).await;
    go(&realm, &mut b, 1, at).await;
    b.sees(beast).await;
    let began = begin_taming(&a, &map, beast).await;
    tokio::time::sleep(crate::clock::real(Duration::from_secs(10))).await;
    begin_taming(&b, &map, beast).await;
    let its_end = map
        .query(move |m| {
            let casting = m.players[&gb].caster.casting.as_ref();
            casting.and_then(|c| c.channel_until)
        })
        .await
        .flatten()
        .expect("the second's channel");
    b.clear();
    assert!(
        waited_out(&map, ga, began).await.is_some(),
        "the first has their pet"
    );
    let ended = seen(&map, move |m| {
        (!channelling(m, gb, TAME_BEAST)).then_some(m.now)
    })
    .await
    .expect("the second's channel ends");
    assert!(
        ended + Duration::from_secs(3) < its_end,
        "as the beast goes, not at its own end: {:?} short of it",
        its_end.saturating_duration_since(ended)
    );
    b.wait_for("MSG_CHANNEL_UPDATE of no time left", |m| match m {
        ServerOpcodeMessage::MSG_CHANNEL_UPDATE(u) if u.time == 0 => Some(()),
        _ => None,
    })
    .await;
    assert_eq!(
        map.query(move |m| (
            channelling(m, gb, TAME_BEAST),
            pet_of(m, gb),
            m.players[&gb].row.state.pets.current.is_some()
        ))
        .await
        .unwrap(),
        (false, None, false),
        "and they have no pet"
    );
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
/// quest, and the charm holds for its ten minutes: half a minute short of
/// them the boar is still theirs, and as they end it goes (Despawn
/// Caster), quietly, to come back on its spawn's time. The world goes at
/// thirty times its speed, eleven minutes in twenty-two seconds, and the
/// test by the map's own clock, so a look that comes late knows it is.
#[tokio::test]
#[ignore = "extended"]
async fn a_rods_tame_charms_for_ten_minutes_and_does_the_quest() {
    if !have_data() {
        return;
    }
    assert!(
        crate::clock::start_at(30.0),
        "the clock was looked at before the test set its speed"
    );
    let realm = realm();
    let (mut c, g, map, beast) = with_the_rod(&realm, "RODTIME").await;
    let began = map
        .query(move |m| {
            // Nothing that wanders by is to end the charm early.
            let c = m.creature_mut(beast).unwrap();
            c.fields.set_u32(UNIT_FIELD_MAXHEALTH, 1_000_000);
            c.fields.set_u32(UNIT_FIELD_HEALTH, 1_000_000);
            m.now
        })
        .await
        .unwrap();
    use_on(&mut c, &map, ROD, beast).await;
    // The charm on: when, the quest, and its Despawn Caster's time and
    // period.
    let (charmed, credit, ends, period) = seen(&map, move |m| {
        if m.players[&g].owned.charm != Some(beast) {
            return None;
        }
        let (ends, period) = crate::game::map::auras::auras(m, beast)?
            .effects()
            .find(|(h, x)| h.spell == ROD_TAME && x.period.is_some())
            .map(|(_, x)| (x.next_tick, x.period))?;
        Some((m.now, done(m, g, ROD_QUEST), ends?, period))
    })
    .await
    .expect("the boar charmed");
    let channel = charmed.saturating_duration_since(began);
    assert!(
        channel >= Duration::from_secs(20),
        "after the channel's twenty seconds: {channel:?}"
    );
    assert!(credit, "the quest done");
    assert_eq!(period, Some(Duration::from_secs(600)), "ten minutes");
    assert!(
        ends <= charmed + Duration::from_secs(600),
        "from the charm: {:?} left",
        ends.saturating_duration_since(charmed)
    );
    // Half a minute short of them it is still theirs.
    let short = ends - Duration::from_secs(30);
    tokio::time::sleep(crate::clock::real(short.saturating_duration_since(charmed))).await;
    let (at, charm, is_wild) = seen(&map, move |m| {
        (m.now >= short).then(|| (m.now, m.players[&g].owned.charm, wild(m, beast).is_some()))
    })
    .await
    .expect("the map's clock comes to it");
    if at < ends {
        assert_eq!(
            (charm, is_wild),
            (Some(beast), false),
            "still theirs {:?} short of the ten minutes",
            ends.saturating_duration_since(at)
        );
    }
    // And as they end it goes, not before.
    let (gone, alive, back_in, times) = seen(&map, move |m| {
        m.players[&g].owned.charm.is_none().then(|| {
            (
                m.now,
                m.creature(beast).map(|c| c.alive()),
                respawns_in(m, beast),
                spawn_times(m, beast),
            )
        })
    })
    .await
    .expect("the charm ends");
    assert!(
        gone >= ends,
        "not before its ten minutes: {:?} short",
        ends.saturating_duration_since(gone)
    );
    assert_eq!(alive, Some(false), "the boar is gone");
    let (least, most) = times.expect("its spawn's times");
    // From when it went, whenever the look came.
    let back_in = back_in.expect("it comes back") + gone.saturating_duration_since(ends).as_secs();
    assert!(
        (least.saturating_sub(2)..=most + 2).contains(&back_in),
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

const CALL_PET: u32 = 883;
const DISMISS_PET: u32 = 2641;
const REVIVE_PET: u32 = 982;
const FEED_PET: u32 = 6991;
const FEED_PET_EFFECT: u32 = 1539;
const BEAST_TRAINING: u32 = 5149;
/// A Nightsaber Stalker of Teldrassil: a cat of level 7 to 8.
const NIGHTSABER: u32 = 2043;

/// A hunter of `race` at `level` who has tamed a beast of `entry` where it
/// lives, Tame Beast's channel waited out: their client, the hunter, the
/// map, the pet, and where the hunter began (a quiet place in Kalimdor).
/// The world is sped up first ([`sped_up`]).
async fn with_a_pet(
    realm: &Arc<Realm>,
    account: &str,
    race: Race,
    level: u8,
    entry: u32,
) -> (Client, Guid, MapHandle, Guid, Vector3d) {
    let (mut c, g, start) = hunter(realm, account, race, level).await;
    let home = start
        .query(move |m| m.players[&g].position())
        .await
        .unwrap();
    let (map, beast, _) = visit(realm, &mut c, entry).await;
    let began = begin_taming(&c, &map, beast).await;
    let pet = waited_out(&map, g, began).await.expect("a pet");
    (c, g, map, pet, home)
}

/// `c` goes back to where they began, away from what hunts them where
/// their pet lived; the pet comes to their side there, and the fight they
/// left is over: the map, and the pet as it now is.
async fn gone_home(realm: &Arc<Realm>, c: &mut Client, home: Vector3d) -> (MapHandle, Guid) {
    use crate::game::map::player::UNIT_FLAG_IN_COMBAT;
    let g = c.guid;
    let map = go(realm, c, 1, home).await;
    assert!(
        until(&map, move |m| pet_of(m, g).is_some_and(|pet| {
            [g, pet].iter().all(|u| {
                m.unit_fields(*u)
                    .is_some_and(|f| !f.has_flag(UNIT_FIELD_FLAGS, UNIT_FLAG_IN_COMBAT))
            })
        }))
        .await,
        "the pet comes along, and they are left alone"
    );
    let pet = map.query(move |m| pet_of(m, g)).await.flatten().unwrap();
    (map, pet)
}

/// What `look` sees, once it sees something: looked for ten seconds.
async fn seen<T: Send + 'static>(
    map: &MapHandle,
    look: impl Fn(&Map) -> Option<T> + Send + Clone + 'static,
) -> Option<T> {
    for _ in 0..500 {
        let l = look.clone();
        if let Some(t) = map.query(move |m| l(m)).await.flatten() {
            return Some(t);
        }
        tokio::time::sleep(Duration::from_millis(20)).await;
    }
    None
}

/// How `spell`'s cast is answered: `None` if it went, its failure's code
/// if it didn't.
async fn answered(c: &mut Client, spell: u32) -> Option<u8> {
    let b = c
        .wait_frame("the cast's result", SMSG_CAST_RESULT, |b| {
            b.len() >= 5 && b[..4] == spell.to_le_bytes()
        })
        .await;
    (b[4] != 0).then(|| b.get(5).copied().unwrap_or(0))
}

/// `c`, rested, casts `spell` (a pet's spells aim themselves): how the
/// cast is answered.
async fn casts(c: &mut Client, map: &MapHandle, spell: u32) -> Option<u8> {
    let g = c.guid;
    map.query(move |m| rested(m, g)).await;
    c.clear();
    cast(c, spell, None).await;
    answered(c, spell).await
}

/// A pet as it is: its number, entry, level and happiness.
fn its(m: &Map, pet: Guid) -> Option<(u32, u32, u32, u32)> {
    let c = m.creature(pet)?;
    Some((
        c.pet.as_deref()?.number,
        c.entry,
        c.fields.get_u32(UNIT_FIELD_LEVEL),
        c.fields.get_u32(UNIT_FIELD_POWER1 + pets::POWER_HAPPINESS),
    ))
}

/// The pet a hunter keeps, out or away: its number, entry, level and
/// happiness, whether it is dead, and whether it is out (or comes by
/// itself).
fn kept(m: &Map, g: Guid) -> Option<(u32, u32, u32, u32, bool, bool)> {
    let pets = &m.players[&g].row.state.pets;
    let r = pets.current.as_ref()?;
    Some((
        r.number,
        r.entry,
        u32::from(r.level),
        r.happiness,
        r.dead,
        pets.active,
    ))
}

/// How far `g`'s pet is from them, in yards.
fn apart(m: &Map, g: Guid) -> Option<f32> {
    Some(crate::game::map::combat::dist(
        m.position_of(g)?,
        m.position_of(pet_of(m, g)?)?,
    ))
}

/// A hunter's own pet abandoned (`CMSG_PET_ABANDON`) is gone for good: out
/// of the world and out of their keeping, its bar taken down; there is
/// none to call, and another may be tamed.
#[tokio::test]
#[ignore = "extended"]
async fn a_hunters_pet_abandoned_is_gone_for_good() {
    if !have_data() {
        return;
    }
    sped_up();
    let realm = realm();
    let (mut c, g, map, pet, _) = with_a_pet(&realm, "ABANDONER", Race::Orc, 10, BOAR).await;
    c.clear();
    c.send(CMSG_PET_ABANDON { pet }).await;
    assert_eq!(pet_bar(&mut c).await, Guid::zero(), "its bar goes");
    assert_eq!(
        map.query(move |m| (m.creature(pet).is_some(), pet_of(m, g), kept(m, g)))
            .await
            .unwrap(),
        (false, None, None),
        "out of the world, and not kept"
    );
    assert_eq!(
        casts(&mut c, &map, CALL_PET).await,
        Some(SpellCastResult::NoPet.as_int()),
        "none to call"
    );
    let (map, beast, _) = visit(&realm, &mut c, BOAR).await;
    let began = begin_taming(&c, &map, beast).await;
    assert!(
        waited_out(&map, g, began).await.is_some(),
        "and another is tamed"
    );
}

/// Dismiss Pet puts the pet away, the poorer by the 50,000 of happiness the
/// spell takes of it, and Call Pet brings it to their side as it went: the
/// one pet, at its level, in its mood. Out, it isn't called again; away, it
/// is still their one pet (no other is tamed) and there is none to dismiss.
#[tokio::test]
#[ignore = "extended"]
async fn a_pet_dismissed_waits_to_be_called_back() {
    if !have_data() {
        return;
    }
    sped_up();
    let realm = realm();
    let (mut c, g, map, pet, _) = with_a_pet(&realm, "DISMISSER", Race::Orc, 10, BOAR).await;
    assert_eq!(
        casts(&mut c, &map, CALL_PET).await,
        Some(SpellCastResult::AlreadyHaveSummon.as_int()),
        "out, it isn't called"
    );
    let was = map
        .query(move |m| its(m, pet))
        .await
        .flatten()
        .expect("the pet");
    assert_eq!(casts(&mut c, &map, DISMISS_PET).await, None, "Dismiss Pet");
    assert!(
        until(&map, move |m| pet_of(m, g).is_none()).await,
        "the pet goes"
    );
    let (there, away) = map
        .query(move |m| (m.creature(pet).is_some(), kept(m, g)))
        .await
        .unwrap();
    assert!(!there, "out of the world");
    let away = away.expect("kept");
    assert_eq!(
        (away.0, away.1, away.2, away.4, away.5),
        (was.0, was.1, was.2, false, false),
        "the one pet, alive, put away"
    );
    // The spell's 50,000, and what its hunger took over the cast's five
    // seconds.
    let lost = i64::from(was.3) - i64::from(away.3);
    assert!(
        (50_000..=80_000).contains(&lost),
        "the poorer by {lost}: {} to {}",
        was.3,
        away.3
    );
    let (map, beast, _) = visit(&realm, &mut c, BOAR).await;
    assert_eq!(
        refused(&mut c, &map, beast).await,
        (
            PetTameFailureReason::TooMany,
            SpellCastResult::DontReport.as_int(),
            false
        ),
        "no other is tamed while it waits"
    );
    assert_eq!(
        casts(&mut c, &map, DISMISS_PET).await,
        Some(SpellCastResult::NoPet.as_int()),
        "none out to dismiss"
    );
    assert_eq!(casts(&mut c, &map, CALL_PET).await, None, "Call Pet");
    let (back, yards, out) = seen(&map, move |m| {
        Some((its(m, pet_of(m, g)?)?, apart(m, g)?, kept(m, g)?.5))
    })
    .await
    .expect("the pet comes");
    assert_eq!(
        (back.0, back.1, back.2),
        (was.0, was.1, was.2),
        "the one pet"
    );
    assert!(
        (away.3.saturating_sub(30_000)..=away.3).contains(&back.3),
        "in the mood it went in: {} then, {} now",
        away.3,
        back.3
    );
    assert!(yards < 8.0, "at their side: {yards} yards off");
    assert!(out, "and kept as out");
}

/// The health a client is told `unit` has, in its create or an update of
/// its values: none if the message says nothing of it, or that it has none.
fn health_told(m: &ServerOpcodeMessage, unit: Guid) -> Option<u32> {
    let objects = match m {
        ServerOpcodeMessage::SMSG_UPDATE_OBJECT(u) => &u.objects,
        ServerOpcodeMessage::SMSG_COMPRESSED_UPDATE_OBJECT(u) => &u.objects,
        _ => return None,
    };
    objects.iter().find_map(|o| {
        let (of, mask) = match &o.update_type {
            Object_UpdateType::Values { guid1, mask1 } => (guid1, mask1),
            Object_UpdateType::CreateObject { guid3, mask2, .. }
            | Object_UpdateType::CreateObject2 { guid3, mask2, .. } => (guid3, mask2),
            _ => return None,
        };
        match mask {
            UpdateMask::Unit(u) if *of == unit => u.unit_health().filter(|h| *h > 0),
            _ => None,
        }
        .and_then(|h| u32::try_from(h).ok())
    })
}

/// `c`'s Revive Pet has gone: their pet is up at their side, and the first
/// health their client is told it has is 15% of its most. (What the map
/// holds a look later has its mending in it.)
async fn revived(c: &mut Client, map: &MapHandle) {
    let g = c.guid;
    let (pet, max, yards) = seen(map, move |m| {
        let pet = pet_of(m, g)?;
        let c = m.creature(pet).filter(|c| c.alive())?;
        Some((pet, c.fields.get_u32(UNIT_FIELD_MAXHEALTH), apart(m, g)?))
    })
    .await
    .expect("the pet is up");
    let health = c
        .wait_for("the pet's health as it rose", move |m| health_told(m, pet))
        .await;
    let part = max * 15 / 100;
    assert!(
        (part.saturating_sub(1)..=part + 1).contains(&health),
        "15% of its health: {health} of {max}"
    );
    assert!(yards < 8.0, "at their side: {yards} yards off");
}

/// A pet killed lies dead, a happiness level the poorer, and Revive Pet
/// brings it up where its master stands at 15% of its health; its corpse
/// gone, it is not to be called, and Revive Pet brings it back the same.
/// Alive, it isn't revived.
#[tokio::test]
#[ignore = "extended"]
async fn a_dead_pet_is_revived() {
    if !have_data() {
        return;
    }
    sped_up();
    // Its corpse lies a minute here, not five: it is waited out.
    let realm = realm_with(|cfg| cfg.creatures.corpse_decay_normal = 60);
    let (mut c, g, map, pet, _) = with_a_pet(&realm, "REVIVER", Race::Orc, 10, BOAR).await;
    assert_eq!(
        casts(&mut c, &map, REVIVE_PET).await,
        Some(SpellCastResult::TargetNotDead.as_int()),
        "alive, it isn't revived"
    );
    // A wild boar kills the hunter's pet.
    let killed = move |m: &mut Map| {
        let pet = pet_of(m, g).expect("a pet out");
        let boar = m
            .creatures
            .iter()
            .map(|(_, c)| c)
            .find(|c| c.entry == BOAR && c.alive() && c.pet.is_none() && c.owner.is_none())
            .map(|c| c.guid)
            .expect("a wild boar");
        crate::game::map::combat::kill(m, boar, pet);
    };
    let was = map.query(move |m| its(m, pet)).await.flatten().unwrap();
    let (alive, lies) = map
        .query(move |m| {
            killed(m);
            (m.creature(pet).map(|c| c.alive()), kept(m, g))
        })
        .await
        .unwrap();
    assert_eq!(alive, Some(false), "it lies dead");
    let lies = lies.expect("kept");
    assert!(lies.4, "and is kept as dead");
    assert_eq!(
        lies.3,
        was.3.saturating_sub(pets::HAPPINESS_LEVEL),
        "a happiness level the poorer"
    );
    assert_eq!(casts(&mut c, &map, REVIVE_PET).await, None, "Revive Pet");
    revived(&mut c, &map).await;
    assert_eq!(
        map.query(move |m| kept(m, g).map(|k| k.4)).await.unwrap(),
        Some(false),
        "and is kept as alive"
    );
    // Killed again, its corpse goes in its time: the pet waits, dead.
    map.query(killed).await;
    assert!(
        until(&map, move |m| pet_of(m, g).is_none()).await,
        "the corpse goes"
    );
    assert_eq!(
        map.query(move |m| kept(m, g).map(|k| k.4)).await.unwrap(),
        Some(true),
        "kept, dead"
    );
    assert_eq!(
        casts(&mut c, &map, CALL_PET).await,
        Some(SpellCastResult::TargetsDead.as_int()),
        "dead, it isn't called"
    );
    assert_eq!(casts(&mut c, &map, REVIVE_PET).await, None, "Revive Pet");
    revived(&mut c, &map).await;
}

/// `c`, rested, casts Feed Pet on the `food` they carry: how the cast is
/// answered.
async fn feeds(c: &mut Client, map: &MapHandle, food: u32) -> Option<u8> {
    let g = c.guid;
    let item = map
        .query(move |m| {
            rested(m, g);
            m.players[&g]
                .items
                .iter()
                .find(|i| i.entry == food)
                .map(|i| i.guid)
        })
        .await
        .flatten()
        .expect("the food");
    c.clear();
    c.send(CMSG_CAST_SPELL {
        spell: FEED_PET,
        targets: SpellCastTargets {
            target_flags: SpellCastTargets_SpellCastTargetFlags::empty()
                .set_item(SpellCastTargets_SpellCastTargetFlags_Item::Item { item }),
        },
    })
    .await;
    answered(c, FEED_PET).await
}

/// Feed Pet: food its kind doesn't eat is refused and kept (a cat, bread),
/// and food it does is eaten: one of the stack gone, 35,000 of happiness
/// every two seconds for twenty, and its blows the harder for its better
/// mood (three quarters of them while unhappy, all of them once content).
#[tokio::test]
#[ignore = "extended"]
async fn a_pet_fed_is_the_happier() {
    if !have_data() {
        return;
    }
    /// Tough Hunk of Bread, and the Tough Jerky a new hunter has: bread and
    /// meat, of item level 5.
    const BREAD: u32 = 4540;
    const JERKY: u32 = 117;
    sped_up();
    let realm = realm();
    let (mut c, g, _, _, home) = with_a_pet(&realm, "FEEDER", Race::NightElf, 10, NIGHTSABER).await;
    let (map, pet) = gone_home(&realm, &mut c, home).await;
    let jerky = map
        .query(move |m| {
            assert!(crate::game::map::inventory::add_item(m, g, BREAD, 1, false).is_ok());
            m.players[&g].count_of(JERKY)
        })
        .await
        .unwrap();
    assert!(jerky > 1, "a new hunter's jerky");
    // Its happiness, its least damage, and what its mood makes of its
    // damage.
    let mood = move |m: &Map| {
        let c = m.creature(pet)?;
        Some((
            c.fields.get_u32(UNIT_FIELD_POWER1 + pets::POWER_HAPPINESS),
            c.fields.get_f32(UNIT_FIELD_MINDAMAGE),
            pets::happiness_damage(m, pet),
        ))
    };
    assert_eq!(
        feeds(&mut c, &map, BREAD).await,
        Some(SpellCastResult::WrongPetFood.as_int()),
        "a cat eats no bread"
    );
    let (before, bread) = map
        .query(move |m| (mood(m), m.players[&g].count_of(BREAD)))
        .await
        .unwrap();
    let before = before.expect("the pet");
    assert_eq!(bread, 1, "the bread is kept");
    assert_eq!(before.2, 0.75, "unhappy as it came: {}", before.0);
    let fed = move |m: &Map| {
        crate::game::map::auras::auras(m, pet)?
            .effects()
            .find(|(h, _)| h.spell == FEED_PET_EFFECT)
            .map(|(h, x)| (x.amount, x.period, h.duration))
    };
    // Fed until it is content: one meal where the map keeps its time (ten
    // ticks of 35,000 are more than a level of happiness); a map behind
    // its sped-up clock gives fewer of a meal's ticks.
    let mut meals = 0;
    let after = loop {
        assert_eq!(feeds(&mut c, &map, JERKY).await, None, "jerky it eats");
        meals += 1;
        let (meal, left) = seen(&map, move |m| {
            Some((fed(m)?, m.players[&g].count_of(JERKY)))
        })
        .await
        .expect("Feed Pet Effect on the pet");
        assert_eq!(
            meal,
            (35_000, Some(Duration::from_secs(2)), Some(20_000)),
            "food of its level: 35,000 every two seconds for twenty"
        );
        assert_eq!(left, jerky - meals, "one eaten");
        assert!(
            until(&map, move |m| fed(m).is_none()).await,
            "the meal ends"
        );
        let now = map
            .query(move |m| mood(m))
            .await
            .flatten()
            .expect("the pet");
        if now.2 > before.2 || meals == jerky {
            break now;
        }
    };
    assert!(
        after.0 >= pets::HAPPINESS_LEVEL && after.0 > before.0,
        "content after {meals} of its meals: {} to {}",
        before.0,
        after.0
    );
    // Its blows are what its mood now makes them: a third harder, content.
    let (harder, due) = (after.1 / before.1, after.2 / before.2);
    assert!(
        due > 1.0 && (harder / due - 1.0).abs() < 0.02,
        "its blows {harder} times as hard, its mood's due {due}: {} to {}",
        before.1,
        after.1
    );
}

/// Beast Training comes with Growl's first two ranks to teach, and teaching
/// one gives it to the pet: on its bar, and the second rank in the first's
/// place. A rank it has, or has better, isn't taught again. As wvs has it
/// a pet comes knowing Growl at its level's rank, so the walk has it forget
/// what it knows first, as a pet trainer does for ten silver.
#[tokio::test]
#[ignore = "extended"]
async fn beast_training_teaches_a_pet_growl() {
    if !have_data() {
        return;
    }
    const TEACH_GROWL: [u32; 2] = [1853, 14922];
    const GROWL: [u32; 2] = [2649, 14916];
    sped_up();
    let realm = realm();
    let (mut c, g, _, _, home) =
        with_a_pet(&realm, "TRAINER", Race::Orc, 12, SAVANNAH_HUNTRESS).await;
    let (map, pet) = gone_home(&realm, &mut c, home).await;
    let taught = map
        .query(move |m| {
            crate::game::map::spells::learn(m, g, BEAST_TRAINING);
            let p = m.players.get_mut(&g).unwrap();
            p.set_money(1_000);
            TEACH_GROWL.map(|s| p.spells.contains(&s))
        })
        .await
        .unwrap();
    assert_eq!(taught, [true; 2], "Growl's two ranks to teach come with it");
    // The Growl it knows, and the Growl on its bar.
    let growls = move |m: &Map| {
        let s = pets::state(m, pet)?;
        let known: Vec<u32> = s
            .spells
            .iter()
            .copied()
            .filter(|s| GROWL.contains(s))
            .collect();
        let on_bar: Vec<u32> = s
            .bar
            .iter()
            .map(|b| pets::unpack(*b).0)
            .filter(|s| GROWL.contains(s))
            .collect();
        Some((known, on_bar))
    };
    let learned = SpellCastResult::SpellLearned.as_int();
    assert_eq!(
        map.query(move |m| growls(m)).await.flatten(),
        Some((vec![GROWL[1]], vec![GROWL[1]])),
        "tamed at level 11 or 12, it came with the second rank"
    );
    assert_eq!(
        casts(&mut c, &map, TEACH_GROWL[1]).await,
        Some(learned),
        "what it knows isn't taught again"
    );
    c.send(CMSG_PET_UNLEARN { pet }).await;
    assert!(
        until(&map, move |m| growls(m)
            .is_some_and(|(known, _)| known.is_empty()))
        .await,
        "it forgets its Growl"
    );
    for (teach, growl) in TEACH_GROWL.into_iter().zip(GROWL) {
        assert_eq!(casts(&mut c, &map, teach).await, None, "{teach} taught");
        assert_eq!(
            seen(&map, move |m| growls(m)
                .filter(|(known, _)| known.contains(&growl)))
            .await,
            Some((vec![growl], vec![growl])),
            "{growl} known in the other's place, and on its bar"
        );
    }
    assert_eq!(
        casts(&mut c, &map, TEACH_GROWL[0]).await,
        Some(learned),
        "a lower rank isn't taught over a higher"
    );
}
