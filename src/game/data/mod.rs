//! The game data: templates and spawns from vmangos's database, and tables
//! from the client's DBCs, loaded once and shared, read-only, by every
//! map.
//!
//! Without the databases (in tests, or a bare checkout) the server runs on
//! what `wow_world_base` and `wow_items` carry: races, classes, starting
//! positions and gear, and items.

pub mod appearance;
pub mod crafts;
pub mod items;
pub mod load;
pub mod misc;
pub mod npc;
pub mod pets;
pub mod scripts;
pub(crate) mod scripts_load;
pub mod spells;
pub mod tele;
pub mod tt_scripts;
pub mod world;

use ahash::AHashMap;
use wow_world_base::vanilla::{Class, Gender, PlayerGender, PlayerRace, Race, RaceClass};

pub use items::ItemTemplate;

/// The patch the server runs: 1.12, vmangos's patch 10.
pub const PATCH: i64 = 10;

/// A creature's template.
#[derive(Debug, Clone, Default)]
#[cfg_attr(test, derive(serde::Serialize, serde::Deserialize))]
pub struct CreatureTemplate {
    pub entry: u32,
    pub name: String,
    pub sub_name: String,
    pub display_ids: [u32; 4],
    pub display_scales: [f32; 4],
    pub display_probabilities: [u32; 4],
    pub mount_display_id: u32,
    pub level_min: u8,
    pub level_max: u8,
    pub faction: u32,
    pub npc_flags: u32,
    pub gossip_menu_id: u32,
    pub unit_flags: u32,
    pub dynamic_flags: u32,
    pub creature_type: u32,
    pub family: u32,
    pub rank: u32,
    pub type_flags: u32,
    pub unit_class: u8,
    pub speed_walk: f32,
    pub speed_run: f32,
    pub detection_range: f32,
    pub call_for_help_range: f32,
    pub leash_range: f32,
    pub health_multiplier: f32,
    pub mana_multiplier: f32,
    pub armor_multiplier: f32,
    pub damage_multiplier: f32,
    pub damage_variance: f32,
    pub damage_school: u8,
    pub base_attack_time: u32,
    pub ranged_attack_time: u32,
    pub resistances: [i32; 6],
    /// `xp_multiplier`: `None` unset (as one); a 0 means no XP.
    pub xp_multiplier: Option<f32>,
    pub loot_id: u32,
    pub pickpocket_loot_id: u32,
    pub skinning_loot_id: u32,
    pub gold_min: u32,
    pub gold_max: u32,
    pub spell_list_id: u32,
    pub movement_type: u8,
    pub inhabit_type: u8,
    pub civilian: bool,
    pub racial_leader: bool,
    pub equipment_id: u32,
    pub trainer_id: u32,
    pub vendor_id: u32,
    pub trainer_type: u8,
    pub trainer_spell: u32,
    pub trainer_class: u8,
    pub trainer_race: u8,
    pub static_flags1: u32,
    pub static_flags2: u32,
    pub flags_extra: u32,
    /// Mechanics (bit `mechanic - 1`) and schools it can't be touched by.
    pub mechanic_immune_mask: u32,
    pub school_immune_mask: u32,
    pub auras: Vec<u32>,
    pub ai_name: String,
    pub script_name: String,
    /// Health at the bottom and top of the level range, from the class
    /// level stats and the multiplier; 0 if there are no stats.
    pub health_min: u32,
    pub health_max: u32,
}

impl CreatureTemplate {
    /// What its kill's XP is multiplied by (Thistle Tea's
    /// `experience_multiplier`): its template's, one if unset, nothing for
    /// a creature whose type flags say 0x2.
    pub fn xp_rate(&self) -> f32 {
        if self.type_flags & 0x2 != 0 {
            0.0
        } else {
            self.xp_multiplier.unwrap_or(1.0)
        }
    }
}

/// vmangos's `spawn_flags`, as Thistle Tea reads them: a spawn not put out
/// (a script may still call it by its guid), a creature out but hidden
/// until a script shows it, and one that lies dead. (0x1, kept running
/// unseen, is how every spawn here is kept.)
pub const SPAWN_FLAG_DISABLED: u32 = 0x02;
pub const SPAWN_FLAG_NOT_VISIBLE: u32 = 0x40;
pub const SPAWN_FLAG_DEAD: u32 = 0x80;

/// A creature spawn.
#[derive(Debug, Clone, Default)]
#[cfg_attr(test, derive(serde::Serialize, serde::Deserialize))]
pub struct CreatureSpawn {
    pub guid: u32,
    /// The entries it may be, one picked at each spawn.
    pub entries: Vec<u32>,
    pub map: u32,
    pub x: f32,
    pub y: f32,
    pub z: f32,
    pub orientation: f32,
    pub respawn_min: u32,
    pub respawn_max: u32,
    pub wander_distance: f32,
    pub health_percent: f32,
    pub movement_type: u8,
    pub spawn_flags: u32,
}

/// Extra state a spawn starts with.
#[derive(Debug, Clone, Default)]
#[cfg_attr(test, derive(serde::Serialize, serde::Deserialize))]
pub struct CreatureAddon {
    pub display_id: u32,
    /// The mount it rides: -1 its template's, 0 none.
    pub mount_display_id: i32,
    /// The weapons it holds (`creature_equip_template`'s entry): -1 its
    /// template's, 0 none, as vmangos's `LoadCreatureAddon` and Thistle
    /// Tea read it.
    pub equipment_id: i32,
    pub stand_state: u8,
    pub sheath_state: u8,
    pub emote_state: u32,
    pub auras: Vec<u32>,
}

#[derive(Debug, Clone, Copy, Default)]
#[cfg_attr(test, derive(serde::Serialize, serde::Deserialize))]
pub struct Waypoint {
    /// Its number on the path (`point`, `pointid`; from 0 along a path a
    /// script gives): what movement informs and script steps name it by.
    pub point: u32,
    pub x: f32,
    pub y: f32,
    pub z: f32,
    /// The facing taken on arrival; the tables' 100 is none.
    pub orientation: Option<f32>,
    pub wait_ms: u32,
    /// A `creature_movement_scripts` script run on arrival.
    pub script_id: u32,
}

/// A waypoint table's facing: 100 is none.
pub fn waypoint_facing(o: f32) -> Option<f32> {
    (o != 100.0).then_some(o)
}

#[derive(Debug, Clone, Copy, Default)]
#[cfg_attr(test, derive(serde::Serialize, serde::Deserialize))]
pub struct ClassLevelStats {
    pub health: u32,
    pub mana: u32,
    pub melee_damage: f32,
    pub ranged_damage: f32,
    pub attack_power: u32,
    pub ranged_attack_power: u32,
    pub armor: u32,
    /// For a creature's block, and its stats.
    pub strength: u32,
    pub agility: u32,
    pub stamina: u32,
    /// For a creature's mana in a fight.
    pub intellect: u32,
    pub spirit: u32,
}

impl ClassLevelStats {
    /// Strength to spirit, as a creature's stat fields hold them.
    pub fn stats(&self) -> [u32; 5] {
        [
            self.strength,
            self.agility,
            self.stamina,
            self.intellect,
            self.spirit,
        ]
    }
}

#[derive(Debug, Clone, Copy, Default)]
#[cfg_attr(test, derive(serde::Serialize, serde::Deserialize))]
pub struct DisplayInfo {
    /// The display's own size: CreatureDisplayInfo's scale by its model's.
    pub scale: f32,
    pub bounding_radius: f32,
    pub combat_reach: f32,
    /// A model a rider may mount in (a transformed player's).
    pub can_mount: bool,
    /// Its model's height (`CreatureModelData`'s collision height), at
    /// object scale one: where the head is, for the breath; 0 for unknown.
    pub height: f32,
    /// The model's gender (`creature_display_info_addon`'s: 0 male, 1
    /// female, 2 none), where vmangos gives one.
    pub gender: Option<u8>,
}

#[derive(Debug, Clone, Default)]
#[cfg_attr(test, derive(serde::Serialize, serde::Deserialize))]
pub struct GameObjectTemplate {
    pub entry: u32,
    pub kind: u8,
    pub display_id: u32,
    pub name: String,
    pub icon: String,
    pub faction: u32,
    pub flags: u32,
    pub size: f32,
    pub data: [u32; 24],
    pub gold_min: u32,
    pub gold_max: u32,
    /// Its model's box (`gameobject_display_info_addon`): low and high
    /// corners, before its scale.
    pub bounds: Option<([f32; 3], [f32; 3])>,
}

#[derive(Debug, Clone, Default)]
#[cfg_attr(test, derive(serde::Serialize, serde::Deserialize))]
pub struct GameObjectSpawn {
    pub guid: u32,
    pub entry: u32,
    pub map: u32,
    pub x: f32,
    pub y: f32,
    pub z: f32,
    pub orientation: f32,
    pub rotation: [f32; 4],
    pub respawn_min: u32,
    pub respawn_max: u32,
    pub anim_progress: u8,
    pub state: u8,
    pub spawn_flags: u32,
    /// A negative spawn time: out only when a script or event puts it out.
    pub despawned: bool,
}

/// An area or zone, from `AreaTable`.
#[derive(Debug, Clone, Default)]
#[cfg_attr(test, derive(serde::Serialize, serde::Deserialize))]
pub struct AreaInfo {
    pub id: u32,
    pub map: u32,
    /// The zone it is in; 0 for a zone.
    pub zone: u32,
    pub explore_bit: u32,
    pub flags: u32,
    pub level: u32,
    pub name: String,
    pub team: u32,
}

/// An area's flags.
pub const AREA_FLAG_ARENA: u32 = 0x80;
pub const AREA_FLAG_CAPITAL: u32 = 0x100;
pub const AREA_FLAG_CITY: u32 = 0x200;
pub const AREA_FLAG_SANCTUARY: u32 = 0x800;

/// An area trigger: where it is and, if it teleports, where to.
#[derive(Debug, Clone, Default)]
#[cfg_attr(test, derive(serde::Serialize, serde::Deserialize))]
pub struct AreaTrigger {
    pub id: u32,
    pub map: u32,
    pub x: f32,
    pub y: f32,
    pub z: f32,
    pub radius: f32,
    pub box_length: f32,
    pub box_width: f32,
    pub box_height: f32,
    pub box_yaw: f32,
    pub teleport: Option<Teleport>,
}

#[derive(Debug, Clone, Default)]
#[cfg_attr(test, derive(serde::Serialize, serde::Deserialize))]
pub struct Teleport {
    pub required_level: u8,
    pub message: String,
    pub map: u32,
    pub x: f32,
    pub y: f32,
    pub z: f32,
    pub orientation: f32,
}

#[derive(Debug, Clone, Default)]
#[cfg_attr(test, derive(serde::Serialize, serde::Deserialize))]
pub struct MapInfo {
    pub id: u32,
    pub internal_name: String,
    pub name: String,
    pub instance_type: u32,
    pub player_limit: u32,
}

#[derive(Debug, Clone, Default)]
#[cfg_attr(test, derive(serde::Serialize, serde::Deserialize))]
pub struct Tele {
    pub name: String,
    pub map: u32,
    pub x: f32,
    pub y: f32,
    pub z: f32,
    pub orientation: f32,
}

/// What a race and class start with.
#[derive(Debug, Clone, Default)]
#[cfg_attr(test, derive(serde::Serialize, serde::Deserialize))]
pub struct StartInfo {
    pub map: u32,
    pub zone: u32,
    pub x: f32,
    pub y: f32,
    pub z: f32,
    pub orientation: f32,
    /// `(item entry, slot, count)`; slot `u8::MAX` for the item's
    /// equipment slot, or the first free bag slot.
    pub items: Vec<(u32, u8, u32)>,
    pub spells: Vec<u32>,
    /// `(button, action, type)`.
    pub actions: Vec<(u8, u16, u8)>,
}

/// A graveyard, and the zone whose dead it takes.
#[derive(Debug, Clone, Copy, Default)]
#[cfg_attr(test, derive(serde::Serialize, serde::Deserialize))]
pub struct Graveyard {
    pub id: u32,
    pub map: u32,
    pub x: f32,
    pub y: f32,
    pub z: f32,
    pub orientation: f32,
    pub zone: u32,
    /// 469 Alliance, 67 Horde, 0 both.
    pub faction: u32,
}

/// A faction template, from `FactionTemplate`: who a unit of it is friends
/// and enemies with.
#[derive(Debug, Clone, Copy, Default)]
#[cfg_attr(test, derive(serde::Serialize, serde::Deserialize))]
pub struct FactionTemplate {
    pub id: u32,
    pub faction: u32,
    pub flags: u32,
    /// The groups it is in, it is friends with, and it is enemies with.
    pub ours: u32,
    pub friend_mask: u32,
    pub enemy_mask: u32,
    pub enemies: [u32; 4],
    pub friends: [u32; 4],
}

impl FactionTemplate {
    /// Whether a unit of this template is hostile to one of `other`.
    pub fn hostile_to(&self, other: &FactionTemplate) -> bool {
        if self.id == other.id {
            return false;
        }
        if other.faction != 0 {
            if self.enemies.contains(&other.faction) {
                return true;
            }
            if self.friends.contains(&other.faction) {
                return false;
            }
        }
        self.enemy_mask & other.ours != 0
    }

    pub fn friendly_to(&self, other: &FactionTemplate) -> bool {
        if self.id == other.id {
            return true;
        }
        if other.faction != 0 {
            if self.enemies.contains(&other.faction) {
                return false;
            }
            if self.friends.contains(&other.faction) {
                return true;
            }
        }
        self.friend_mask & other.ours != 0 || self.ours & other.friend_mask != 0
    }
}

/// A loot table's row.
#[derive(Debug, Clone, Copy, Default)]
#[cfg_attr(test, derive(serde::Serialize, serde::Deserialize))]
pub struct LootEntry {
    pub item: u32,
    /// Percent; negative for a quest item, dropped only for its quest.
    pub chance: f32,
    pub group: u8,
    /// Negative: a reference to another table, rolled `max` times.
    pub min: i32,
    pub max: u32,
    pub condition: u32,
}

#[derive(Debug, Default)]
#[cfg_attr(test, derive(serde::Serialize, serde::Deserialize))]
pub struct LootTables {
    pub creature: AHashMap<u32, Vec<LootEntry>>,
    pub gameobject: AHashMap<u32, Vec<LootEntry>>,
    pub reference: AHashMap<u32, Vec<LootEntry>>,
    pub pickpocket: AHashMap<u32, Vec<LootEntry>>,
    pub skinning: AHashMap<u32, Vec<LootEntry>>,
    pub fishing: AHashMap<u32, Vec<LootEntry>>,
    pub item: AHashMap<u32, Vec<LootEntry>>,
    pub disenchant: AHashMap<u32, Vec<LootEntry>>,
}

/// An item a vendor sells.
#[derive(Debug, Clone, Copy, Default)]
#[cfg_attr(test, derive(serde::Serialize, serde::Deserialize))]
pub struct VendorItem {
    pub slot: u32,
    pub item: u32,
    /// 0 for unlimited.
    pub max_count: u32,
    pub restock_secs: u32,
    pub condition: u32,
    /// `itemflags`: 1, the restock time varies; 2, it shortens with the
    /// realm's population.
    pub flags: u32,
}

#[derive(Debug, Clone, Copy, Default)]
#[cfg_attr(test, derive(serde::Serialize, serde::Deserialize))]
pub struct RaceInfo {
    pub male_display: u32,
    pub female_display: u32,
    pub faction: u32,
    pub cinematic: u32,
    /// The flight points a new character of the race knows, as the client
    /// counts them: node N is bit N - 1 (`ChrRaces`' starting taxi mask).
    pub starting_taxi_mask: u32,
}

#[derive(Debug, Default)]
#[cfg_attr(test, derive(serde::Serialize, serde::Deserialize))]
pub struct GameData {
    /// The looks the client has textures for.
    pub appearances: appearance::Appearances,
    pub creature_templates: AHashMap<u32, CreatureTemplate>,
    pub creature_spawns: AHashMap<u32, Vec<CreatureSpawn>>,
    /// Each creature spawn's map and place in its list, by its guid, worked
    /// out from `creature_spawns` when first asked ([`Self::creature_spawn`]).
    #[cfg_attr(test, serde(skip))]
    pub spawn_index: std::sync::OnceLock<AHashMap<u32, (u32, usize)>>,
    pub creature_addons: AHashMap<u32, CreatureAddon>,
    pub creature_equipment: AHashMap<u32, [u32; 3]>,
    pub waypoints: AHashMap<u32, Vec<Waypoint>>,
    /// `creature_movement_template`: paths by creature entry, for spawns
    /// with none of their own.
    pub waypoints_by_entry: AHashMap<u32, Vec<Waypoint>>,
    /// `creature_movement_special`: paths by entry that scripts start.
    pub waypoints_special: AHashMap<u32, Vec<Waypoint>>,
    /// `script_waypoint`: the paths C++ escort scripts walk, by entry.
    pub script_waypoints: AHashMap<u32, Vec<Waypoint>>,
    pub class_level_stats: AHashMap<(u8, u8), ClassLevelStats>,
    pub display_info: AHashMap<u32, DisplayInfo>,
    pub gameobject_templates: AHashMap<u32, GameObjectTemplate>,
    pub gameobject_spawns: AHashMap<u32, Vec<GameObjectSpawn>>,
    pub items: AHashMap<u32, ItemTemplate>,
    /// The items' entries by inventory type, in entry order: built at its
    /// first use (`.gear`'s look for each slot), the items being fixed by
    /// then.
    #[cfg_attr(test, serde(skip))]
    pub items_by_type: std::sync::OnceLock<AHashMap<u32, Vec<u32>>>,
    /// Where each projectile (arrows, bullets) comes from, [`ammo_source`]'s
    /// bits: built at its first use (`.gear`'s choice of ammunition).
    #[cfg_attr(test, serde(skip))]
    pub ammo_sources: std::sync::OnceLock<AHashMap<u32, u8>>,
    /// The items each raid tier drops ([`RAID_TIERS`]), built at their
    /// first use (`.gear raid`'s damage pieces).
    #[cfg_attr(test, serde(skip))]
    pub raid_loot: std::sync::OnceLock<Vec<ahash::AHashSet<u32>>>,
    /// The class spells a quest or a book teaches and no trainer does
    /// ([`Self::quest_class_spells`]), built at their first use
    /// (`.character spells`).
    #[cfg_attr(test, serde(skip))]
    pub quest_spells: std::sync::OnceLock<Vec<QuestClassSpell>>,
    pub areas: AHashMap<u32, AreaInfo>,
    pub area_triggers: AHashMap<u32, AreaTrigger>,
    pub maps: AHashMap<u32, MapInfo>,
    /// Each map's zone in the client's `Map.dbc` (`area_table`): an
    /// instance's, for a map with no navmesh nor terrain to say.
    #[cfg_attr(test, serde(default))]
    pub map_zones: AHashMap<u32, u32>,
    pub tele: Vec<Tele>,
    pub start: AHashMap<(u8, u8), StartInfo>,
    /// `(race, class, level)` → strength, agility, stamina, intellect,
    /// spirit.
    pub player_level_stats: AHashMap<(u8, u8, u8), [u32; 5]>,
    /// `(class, level)` → base health and mana.
    pub player_class_stats: AHashMap<(u8, u8), (u32, u32)>,
    /// XP to the next level, by level.
    pub xp_for_level: AHashMap<u8, u32>,
    pub races: AHashMap<u8, RaceInfo>,
    pub graveyards: Vec<Graveyard>,
    pub faction_templates: AHashMap<u32, FactionTemplate>,
    pub loot: LootTables,
    /// By creature entry, and by vendor template.
    pub vendors: AHashMap<u32, Vec<VendorItem>>,
    pub vendor_templates: AHashMap<u32, Vec<VendorItem>>,
    /// `DurabilityCosts`: item level → 21 weapon then 8 armor subclass costs.
    pub durability_costs: AHashMap<u32, Vec<u32>>,
    /// `DurabilityQuality`: id → multiplier.
    pub durability_quality: AHashMap<u32, f32>,
    pub npc: npc::NpcData,
    pub spells: spells::SpellData,
    /// Battlemaster entry → battleground template.
    pub battlemasters: AHashMap<u32, u32>,
    /// `battleground_template`: 1 Alterac Valley, 2 Warsong Gulch, 3 Arathi Basin.
    pub battlegrounds: AHashMap<u32, BgTemplate>,
    /// `creature_battleground` and `gameobject_battleground`: the events
    /// (event and its state) each spawn in a battleground belongs to; it is
    /// there while any of them is on.
    pub bg_creature_events: AHashMap<u32, Vec<(u8, u8)>>,
    pub bg_object_events: AHashMap<u32, Vec<(u8, u8)>>,
    /// `areatrigger_bg_entrance`: a battleground's portal in the world.
    pub bg_entrances: AHashMap<u32, BgEntrance>,
    /// `script_waypoint`: the routes Alterac Valley's launched NPCs walk,
    /// by creature entry.
    pub bg_routes: AHashMap<u32, Vec<(f32, f32, f32)>>,
    /// `transports`: boats and zeppelins, with their cycles in milliseconds.
    pub transports: Vec<TransportRoute>,
    /// Their routes, splines and all, built from `transports` when first
    /// asked (`transports::routes`).
    #[cfg_attr(test, serde(skip))]
    pub transport_routes: std::sync::OnceLock<Vec<crate::game::transports::Route>>,
    /// `game_event`: seasonal events, by id.
    pub events: AHashMap<u32, GameEvent>,
    /// Creature and object spawns tied to an event: during it (a positive
    /// id) or outside it (negative).
    /// A spawn may be tied to more than one (Hallow's End's and the
    /// Harvest Festival's, the Darkmoon Faire's building and the Faire).
    pub event_creatures: AHashMap<u32, Vec<i32>>,
    pub event_objects: AHashMap<u32, Vec<i32>>,
    /// `gameobject_requirement`: spawn → (0 a creature dead, 1 an object
    /// open; its spawn).
    pub object_requirements: AHashMap<u32, (u8, u32)>,
    /// `game_weather`: a zone's rain, snow and storm chances, by season.
    pub weather: AHashMap<u32, [[u32; 3]; 4]>,
    /// `WorldSafeLocs`: id → map, x, y, z.
    pub safe_locs: AHashMap<u32, (u32, f32, f32, f32)>,
    pub scripts: scripts::ScriptData,
    /// Text emote → the animation it plays.
    pub text_emote_anims: AHashMap<u32, u32>,
    /// `Emotes.dbc`'s animations that are a state the unit stays in (a
    /// dance), not played once.
    pub emote_states: ahash::AHashSet<u32>,
    /// Locks, item sets, random properties and the like.
    pub crafts: crafts::CraftData,
    pub pets: pets::PetData,
    pub misc: misc::MiscData,
    /// Points of interest, events' quests and looks, escorts' paths, moving
    /// objects' animations.
    pub world: world::WorldData,
}

/// A class spell a quest or a book teaches ([`GameData::quest_class_spells`]):
/// from what level, and to which classes and races (bits by id less one;
/// 0 for any race).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct QuestClassSpell {
    pub spell: u32,
    pub level: u8,
    pub classes: u32,
    pub races: u32,
}

impl GameData {
    pub fn empty() -> Self {
        Self::default()
    }

    /// Every spell that scales with its caster's level is given the table
    /// it scales by: class 1's melee damage at each level, the class
    /// vmangos's `CalculateSpellEffectValue` reads whatever the caster's. A
    /// spell's points are worked out with the spell alone at hand
    /// (`spells::points_with`), so the table rides on the spell, one shared
    /// by them all. Done as a realm takes its data, after whatever a test
    /// has added to it.
    pub fn link_level_power(&mut self) {
        const WARRIOR: u8 = 1;
        let Some(top) = self
            .class_level_stats
            .keys()
            .filter(|(class, _)| *class == WARRIOR)
            .map(|(_, level)| *level)
            .max()
        else {
            return;
        };
        let table: std::sync::Arc<[f32]> = (0..=top)
            .map(|level| {
                self.class_level_stats
                    .get(&(WARRIOR, level))
                    .map_or(0.0, |s| s.melee_damage)
            })
            .collect();
        for s in self.spells.spells.values_mut() {
            if s.attr(0, spells::ATTR_LEVEL_DAMAGE_CALCULATION) {
                s.level_power = Some(table.clone());
            }
        }
    }

    /// The class spells a class's quests teach (the priest's racial spells'
    /// first ranks, a warrior's stances, Redemption's first rank) and the
    /// books that teach what no trainer has a rank of (Tranquilizing Shot,
    /// Prayer of Fortitude, Gift of the Wild, Arcane Brilliance), with no
    /// trainer row of their own: the spell the quest's reward or the book
    /// teaches, a class's by its skill line, from the level the quest or
    /// the book asks and the spell's. A book's higher rank of a trainer's
    /// spell (Fireball's twelfth) is loot, not this. In level order.
    pub fn quest_class_spells(&self) -> &[QuestClassSpell] {
        self.quest_spells.get_or_init(|| {
            const EFFECT_LEARN_SPELL: u32 = 36;
            const ITEM_SPELL_ON_USE: u32 = 0;
            const ITEM_SPELL_LEARN: u32 = 6;
            let learns = |spell: u32| -> Vec<u32> {
                self.spells.get(spell).map_or_else(Vec::new, |s| {
                    s.effects
                        .iter()
                        .filter(|e| e.effect == EFFECT_LEARN_SPELL && e.trigger_spell != 0)
                        .map(|e| e.trigger_spell)
                        .collect()
                })
            };
            let classes_of = |spell: u32| -> u32 {
                self.spells
                    .skill_abilities
                    .get(&spell)
                    .into_iter()
                    .flatten()
                    .fold(0, |m, a| m | a.class_mask)
            };
            let level_of =
                |spell: u32| -> u32 { self.spells.get(spell).map_or(0, |s| s.spell_level) };
            let mut trained = ahash::AHashSet::new();
            for list in self
                .npc
                .trainers
                .values()
                .chain(self.npc.trainer_templates.values())
            {
                for t in list {
                    trained.insert(t.spell);
                    trained.extend(learns(t.spell));
                }
            }
            let trained_names: ahash::AHashSet<&str> = trained
                .iter()
                .filter_map(|s| self.spells.get(*s))
                .map(|s| s.name.as_str())
                .collect();
            // A rank after a trainer's spell, by its chain or its skill
            // line (Deadly Poison V after IV), or of a trainer's spell's
            // name (Fireball XII).
            let mut after: AHashMap<u32, u32> = AHashMap::new();
            for (id, abilities) in &self.spells.skill_abilities {
                for a in abilities.iter().filter(|a| a.superseded_by != 0) {
                    after.insert(a.superseded_by, *id);
                }
            }
            for (id, r) in &self.spells.ranks {
                if r.prev != 0 {
                    after.insert(*id, r.prev);
                }
            }
            let rank_up = |spell: u32| {
                after.get(&spell).is_some_and(|prev| trained.contains(prev))
                    || self
                        .spells
                        .get(spell)
                        .is_some_and(|t| trained_names.contains(t.name.as_str()))
            };
            // The books there are: dropped, found or sold.
            let loot = &self.loot;
            let obtainable: ahash::AHashSet<u32> = [
                &loot.creature,
                &loot.gameobject,
                &loot.reference,
                &loot.item,
                &loot.pickpocket,
            ]
            .into_iter()
            .flat_map(|t| t.values().flatten())
            .filter(|e| e.min >= 0)
            .map(|e| e.item)
            .chain(
                self.vendors
                    .values()
                    .chain(self.vendor_templates.values())
                    .flatten()
                    .map(|v| v.item),
            )
            .collect();
            let mut out = Vec::new();
            let mut push = |spell: u32, from: u32, classes: u32, races: u32| {
                let classes = classes & classes_of(spell);
                if classes == 0 || trained.contains(&spell) {
                    return;
                }
                let level = from.max(level_of(spell)).clamp(1, 255) as u8;
                out.push(QuestClassSpell {
                    spell,
                    level,
                    classes,
                    races,
                });
            };
            for q in self.npc.quests.values().filter(|q| q.required_classes != 0) {
                for reward in [q.reward_spell, q.reward_spell_cast] {
                    if reward == 0 {
                        continue;
                    }
                    let taught = learns(reward);
                    let taught = if taught.is_empty() {
                        vec![reward]
                    } else {
                        taught
                    };
                    for spell in taught {
                        push(
                            spell,
                            u32::from(q.min_level),
                            q.required_classes,
                            q.required_races,
                        );
                    }
                }
            }
            for item in self
                .items
                .values()
                .filter(|i| obtainable.contains(&i.entry))
            {
                let classes = if item.allowable_class <= 0 {
                    u32::MAX
                } else {
                    item.allowable_class as u32
                };
                let races = if item.allowable_race <= 0 {
                    0
                } else {
                    item.allowable_race as u32
                };
                for s in item.spells.iter().filter(|s| s.id != 0) {
                    let taught = match s.trigger {
                        ITEM_SPELL_LEARN => vec![s.id],
                        ITEM_SPELL_ON_USE => learns(s.id),
                        _ => Vec::new(),
                    };
                    for spell in taught.into_iter().filter(|s| !rank_up(*s)) {
                        push(spell, item.required_level, classes, races);
                    }
                }
            }
            out.sort_unstable_by_key(|q| (q.level, q.spell, q.classes, q.races));
            out.dedup();
            out
        })
    }

    /// Whether this is vmangos's world, not the empty fallback.
    pub fn is_loaded(&self) -> bool {
        !self.creature_templates.is_empty()
    }

    pub fn creature_template(&self, entry: u32) -> Option<&CreatureTemplate> {
        self.creature_templates.get(&entry)
    }

    /// The creature spawn of guid `guid`, on whichever map: a lookup, not a
    /// search of every spawn.
    pub fn creature_spawn(&self, guid: u32) -> Option<&CreatureSpawn> {
        let &(map, i) = self.spawn_indexed().get(&guid)?;
        self.creature_spawns.get(&map)?.get(i)
    }

    /// The creature spawn of guid `guid` on map `map`.
    pub fn creature_spawn_in(&self, map: u32, guid: u32) -> Option<&CreatureSpawn> {
        match self.spawn_indexed().get(&guid) {
            Some(&(m, i)) if m == map => self.creature_spawns.get(&m)?.get(i),
            // A guid on two maps (a test's world) is looked for in this one.
            Some(_) => self
                .creature_spawns
                .get(&map)?
                .iter()
                .find(|s| s.guid == guid),
            None => None,
        }
    }

    fn spawn_indexed(&self) -> &AHashMap<u32, (u32, usize)> {
        self.spawn_index.get_or_init(|| {
            let mut index = AHashMap::new();
            for (map, spawns) in &self.creature_spawns {
                for (i, s) in spawns.iter().enumerate() {
                    index.entry(s.guid).or_insert((*map, i));
                }
            }
            index
        })
    }

    pub fn item(&self, entry: u32) -> Option<&ItemTemplate> {
        self.items.get(&entry)
    }

    /// The items of inventory type `t`, in entry order.
    pub fn items_of_type(&self, t: u32) -> impl Iterator<Item = &ItemTemplate> {
        let by_type = self.items_by_type.get_or_init(|| {
            let mut by: AHashMap<u32, Vec<u32>> = AHashMap::new();
            for i in self.items.values() {
                by.entry(i.inventory_type).or_default().push(i.entry);
            }
            for v in by.values_mut() {
                v.sort_unstable();
            }
            by
        });
        by_type
            .get(&t)
            .into_iter()
            .flatten()
            .filter_map(|e| self.items.get(e))
    }

    pub fn area(&self, id: u32) -> Option<&AreaInfo> {
        self.areas.get(&id)
    }

    /// The zone an area is in (itself, for a zone).
    pub fn zone_of(&self, area: u32) -> u32 {
        match self.areas.get(&area) {
            Some(a) if a.zone != 0 => a.zone,
            _ => area,
        }
    }

    /// What a race and class start with: vmangos's tables, or
    /// `wow_world_base`'s.
    pub fn start_info(&self, race: u8, class: u8) -> Option<StartInfo> {
        if let Some(s) = self.start.get(&(race, class)) {
            return Some(s.clone());
        }
        if !self.start.is_empty() {
            return None;
        }
        start_info(race, class)
    }

    /// The base stats for a race, class and level.
    pub fn level_stats(&self, race: u8, class: u8, level: u8) -> Option<BaseStats> {
        if let (Some(s), Some((health, mana))) = (
            self.player_level_stats.get(&(race, class, level)),
            self.player_class_stats.get(&(class, level)),
        ) {
            return Some(BaseStats {
                stats: *s,
                health: *health,
                mana: *mana,
            });
        }
        let rc = race_class(race, class)?;
        let s = rc
            .base_stats_for(level)
            .or_else(|| rc.base_stats().first().copied())?;
        Some(BaseStats {
            stats: [
                u32::from(s.strength),
                u32::from(s.agility),
                u32::from(s.stamina),
                u32::from(s.intellect),
                u32::from(s.spirit),
            ],
            health: u32::from(s.health),
            mana: u32::from(s.mana),
        })
    }

    /// XP needed to go from `level` to the next.
    pub fn xp_to_level(&self, level: u8) -> u32 {
        if let Some(x) = self.xp_for_level.get(&level) {
            return *x;
        }
        wow_world_base::vanilla::exp::exp_required_to_level_up(level)
            .and_then(|x| u32::try_from(x).ok())
            .unwrap_or(0)
    }

    pub fn race_display(&self, race: u8, gender: u8) -> (u32, f32) {
        let (fallback, scale) = race_display(race, gender);
        let display = self
            .races
            .get(&race)
            .map(|r| {
                if gender == 0 {
                    r.male_display
                } else {
                    r.female_display
                }
            })
            .filter(|d| *d != 0)
            .unwrap_or(fallback);
        (display, scale)
    }

    pub fn race_faction(&self, race: u8) -> u32 {
        self.races
            .get(&race)
            .map(|r| r.faction)
            .filter(|f| *f != 0)
            .unwrap_or_else(|| race_faction(race))
    }
}

/// A race, class and level's base stats.
#[derive(Debug, Clone, Copy)]
#[cfg_attr(test, derive(serde::Serialize, serde::Deserialize))]
pub struct BaseStats {
    pub stats: [u32; 5],
    pub health: u32,
    pub mana: u32,
}

/// The race and class pair, if the combination exists.
pub fn race_class(race: u8, class: u8) -> Option<RaceClass> {
    let race = Race::try_from(race).ok()?;
    let class = Class::try_from(class).ok()?;
    RaceClass::try_from((race, class)).ok()
}

/// What a race and class start with, from `wow_world_base`.
pub fn start_info(race: u8, class: u8) -> Option<StartInfo> {
    let rc = race_class(race, class)?;
    let start = rc.starting_position();
    Some(StartInfo {
        map: start.map.as_int(),
        zone: 0,
        x: start.x,
        y: start.y,
        z: start.z,
        orientation: start.orientation,
        items: rc
            .starter_items()
            .iter()
            .map(|i| (i.item, i.ty.as_int(), u32::from(i.amount)))
            .collect(),
        spells: rc.starter_spells().to_vec(),
        actions: Vec::new(),
    })
}

/// The look a race and gender start with: display id, and scale.
pub fn race_display(race: u8, gender: u8) -> (u32, f32) {
    let race = Race::try_from(race)
        .ok()
        .and_then(|r| PlayerRace::try_from(r).ok());
    let gender = Gender::try_from(gender)
        .ok()
        .and_then(|g| PlayerGender::try_from(g).ok());
    let (Some(race), Some(gender)) = (race, gender) else {
        return (49, 1.0);
    };
    (
        u32::try_from(race.display_id(gender)).unwrap_or(49),
        race.race_scale(gender),
    )
}

/// The faction template a race's players have.
pub fn race_faction(race: u8) -> u32 {
    Race::try_from(race)
        .ok()
        .and_then(|r| PlayerRace::try_from(r).ok())
        .map(|r| u32::from(r.faction_id().as_int()))
        .unwrap_or(1)
}

pub fn gender(g: u8) -> Gender {
    Gender::try_from(g).unwrap_or(Gender::Male)
}

impl GameData {
    /// Where projectile `entry` comes from: [`ammo_source`]'s bits, 0 for
    /// nowhere (a developer's, or one never given out).
    pub fn ammo_source(&self, entry: u32) -> u8 {
        use ammo_source::*;
        let sources = self.ammo_sources.get_or_init(|| {
            const PROJECTILE: u32 = 6;
            const CREATE_ITEM: u32 = 24;
            let ammo: ahash::AHashSet<u32> = self
                .items
                .values()
                .filter(|t| t.class == PROJECTILE)
                .map(|t| t.entry)
                .collect();
            let mut out: AHashMap<u32, u8> = AHashMap::new();
            let mut mark = |item: u32, bit: u8| {
                if ammo.contains(&item) {
                    *out.entry(item).or_default() |= bit;
                }
            };
            // Sold by a creature that is somewhere; behind a standing
            // (the Alterac Valley quartermasters') or not.
            let spawned: ahash::AHashSet<u32> = self
                .creature_spawns
                .values()
                .flatten()
                .flat_map(|s| s.entries.iter().copied())
                .collect();
            for entry in &spawned {
                for v in self.vendor_items(*entry) {
                    mark(
                        v.item,
                        if v.condition == 0 {
                            VENDOR
                        } else {
                            GATED_VENDOR
                        },
                    );
                }
            }
            for s in self.spells.spells.values() {
                for e in s.effects.iter().filter(|e| e.effect == CREATE_ITEM) {
                    mark(e.item_type as u32, CRAFTED);
                }
            }
            for q in self.npc.quests.values() {
                for (item, _) in q.rewards.iter().chain(q.choice_rewards.iter()) {
                    mark(*item, QUEST);
                }
            }
            // Dropped: a creature's or a chest's loot, a container's, and
            // the reference tables they roll, however deep.
            let mut refs: Vec<u32> = Vec::new();
            let tables = [&self.loot.creature, &self.loot.gameobject, &self.loot.item];
            for entries in tables.iter().flat_map(|t| t.values()) {
                for l in entries {
                    if l.min < 0 {
                        refs.push(l.min.unsigned_abs());
                    } else {
                        mark(l.item, DROP);
                    }
                }
            }
            let mut seen = ahash::AHashSet::new();
            while let Some(r) = refs.pop() {
                if !seen.insert(r) {
                    continue;
                }
                for l in self.loot.reference.get(&r).into_iter().flatten() {
                    if l.min < 0 {
                        refs.push(l.min.unsigned_abs());
                    } else {
                        mark(l.item, DROP);
                    }
                }
            }
            out
        });
        sources.get(&entry).copied().unwrap_or(0)
    }

    /// The items raid tier `tier` (1 or 2, [`RAID_TIERS`]) drops: the loot
    /// of every boss (rank 3) and chest spawned in its maps and of the
    /// bosses a script summons there, and the reference tables they roll,
    /// however deep. Not the trash's, whose world drops (Sunscale Helmet)
    /// are no tier's. Empty for another tier, or without the databases.
    pub fn raid_loot(&self, tier: u8) -> &ahash::AHashSet<u32> {
        const GO_CHEST: u8 = 3;
        const RANK_BOSS: u32 = 3;
        let tiers = self.raid_loot.get_or_init(|| {
            RAID_TIERS
                .iter()
                .map(|t| {
                    let mut out = ahash::AHashSet::new();
                    let mut refs: Vec<u32> = Vec::new();
                    let mut take = |entries: Option<&Vec<LootEntry>>, refs: &mut Vec<u32>| {
                        for l in entries.into_iter().flatten() {
                            if l.min < 0 {
                                refs.push(l.min.unsigned_abs());
                            } else {
                                out.insert(l.item);
                            }
                        }
                    };
                    let mut creatures: ahash::AHashSet<u32> = t.summoned.iter().copied().collect();
                    for m in t.maps {
                        for s in self.creature_spawns.get(m).into_iter().flatten() {
                            creatures.extend(s.entries.iter().copied().filter(|e| {
                                self.creature_template(*e)
                                    .is_some_and(|c| c.rank == RANK_BOSS)
                            }));
                        }
                        for s in self.gameobject_spawns.get(m).into_iter().flatten() {
                            if let Some(g) = self.gameobject_templates.get(&s.entry)
                                && g.kind == GO_CHEST
                            {
                                take(self.loot.gameobject.get(&g.data[1]), &mut refs);
                            }
                        }
                    }
                    for c in creatures {
                        if let Some(ct) = self.creature_template(c)
                            && ct.loot_id != 0
                        {
                            take(self.loot.creature.get(&ct.loot_id), &mut refs);
                        }
                    }
                    let mut seen = ahash::AHashSet::new();
                    while let Some(r) = refs.pop() {
                        if seen.insert(r) {
                            take(self.loot.reference.get(&r), &mut refs);
                        }
                    }
                    out
                })
                .collect()
        });
        static NONE: std::sync::OnceLock<ahash::AHashSet<u32>> = std::sync::OnceLock::new();
        usize::from(tier)
            .checked_sub(1)
            .and_then(|i| tiers.get(i))
            .unwrap_or_else(|| NONE.get_or_init(Default::default))
    }

    /// What a vendor sells: its entry's list, then its template's.
    pub fn vendor_items(&self, entry: u32) -> Vec<VendorItem> {
        let mut items = self.vendors.get(&entry).cloned().unwrap_or_default();
        if let Some(t) = self.creature_template(entry)
            && t.vendor_id != 0
            && let Some(more) = self.vendor_templates.get(&t.vendor_id)
        {
            items.extend(more.iter().copied());
        }
        items
    }
}

/// A raid tier's places, for [`GameData::raid_loot`]: its maps, and the
/// bosses a script summons there (no spawn of theirs to find).
pub struct RaidTier {
    pub maps: &'static [u32],
    pub summoned: &'static [u32],
}

/// The raid tiers `.gear raid 1` and `raid 2` dress from: tier 1, Molten
/// Core (409, with Ragnaros, 11502) and Onyxia's Lair (249); tier 2, those
/// and Blackwing Lair (469, with Nefarian, 11583), whose raiders wear the
/// first tier's best too.
pub const RAID_TIERS: [RaidTier; 2] = [
    RaidTier {
        maps: &[409, 249],
        summoned: &[11502],
    },
    RaidTier {
        maps: &[409, 249, 469],
        summoned: &[11502, 11583],
    },
];

/// Where a projectile comes from ([`GameData::ammo_source`]), as bits.
pub mod ammo_source {
    /// Sold by a vendor, to anyone.
    pub const VENDOR: u8 = 1;
    /// Made by a spell (a craft: Explosive Arrow, Thorium Shells).
    pub const CRAFTED: u8 = 2;
    /// Dropped: a creature's loot, a chest's, a container's.
    pub const DROP: u8 = 4;
    /// A quest's reward.
    pub const QUEST: u8 = 8;
    /// Sold only to those of a standing (Ice Threaded Arrows, at Alterac
    /// Valley's quartermasters at Honored).
    pub const GATED_VENDOR: u8 = 16;
}

/// A battleground's rules from `battleground_template`.
#[derive(Debug, Clone, Default)]
#[cfg_attr(test, derive(serde::Serialize, serde::Deserialize))]
pub struct BgTemplate {
    pub id: u32,
    pub min_players: u32,
    pub max_players: u32,
    pub min_level: u32,
    pub max_level: u32,
    /// Alliance's and Horde's spells on a win and a loss.
    pub win_spells: [u32; 2],
    pub lose_spells: [u32; 2],
    /// `WorldSafeLocs` where each team starts.
    pub starts: [u32; 2],
}

/// A battleground's portal in the world: the battleground, the team it
/// admits, and where a player leaving the battleground comes out.
#[derive(Debug, Clone, Default)]
#[cfg_attr(test, derive(serde::Serialize, serde::Deserialize))]
pub struct BgEntrance {
    pub trigger: u32,
    pub bg: u32,
    /// 469 Alliance, 67 Horde.
    pub team: u32,
    pub exit_map: u32,
    pub exit: (f32, f32, f32, f32),
}

/// A boat or zeppelin: its object, and how long its round takes.
#[derive(Debug, Clone, Default)]
#[cfg_attr(test, derive(serde::Serialize, serde::Deserialize))]
pub struct TransportRoute {
    pub entry: u32,
    pub name: String,
    pub period: u32,
}

/// A seasonal event: from `start` to `end` (Unix seconds), `length`
/// minutes in every `occurence`.
#[derive(Debug, Clone, Default)]
#[cfg_attr(test, derive(serde::Serialize, serde::Deserialize))]
pub struct GameEvent {
    pub id: u32,
    pub name: String,
    pub start: i64,
    pub end: i64,
    pub occurence: i64,
    pub length: i64,
    /// Run by its own rules (a calendar, or what happens in the world),
    /// not its recurrence.
    pub hardcoded: bool,
}

impl GameEvent {
    pub fn active(&self, now: i64) -> bool {
        if self.hardcoded || self.occurence <= 0 || now < self.start || now >= self.end {
            return false;
        }
        (now - self.start) % (self.occurence * 60) < self.length * 60
    }
}
