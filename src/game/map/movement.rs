//! Movement: a client's movement packets update its player and are relayed
//! at once to every client that knows them; teleports, within a map and
//! between maps.

use std::sync::Arc;

use wow_world_messages::Guid;
use wow_world_messages::vanilla::opcodes::ClientOpcodeMessage;
use wow_world_messages::vanilla::*;

use crate::game::conn::{Order, encode};
use crate::game::map::player::PendingTeleport;
use crate::game::map::{Map, grid, visibility};

/// `SMSG_FORCE_MOVE_ROOT` or `SMSG_FORCE_MOVE_UNROOT` for `guid` to the
/// client `to` that moves it, with that client's next order counter:
/// 1.12's GUID is packed (mangos-zero's SetRoot, mangos-classic's and
/// Thistle Tea's).
pub fn root_to(to: &crate::game::conn::Outbound, guid: Guid, root: bool) {
    let counter = to.order(Order::Root { guid, root });
    let frame = if root {
        encode(&SMSG_FORCE_MOVE_ROOT { guid, counter })
    } else {
        encode(&SMSG_FORCE_MOVE_UNROOT { guid, counter })
    };
    if let Some(frame) = frame {
        to.send_frame(frame);
    }
}

/// [`root_to`] the client that moves `g`, if one does: a player's own, or
/// the possessor's of a unit a player's client moves (mangos-classic's
/// `SetImmobilizedState` to `GetClientControlling`). A creature no client
/// moves, charmed or not, is sent none (Thistle Tea's
/// `MovementRootChanged`).
pub fn send_root(map: &Map, g: Guid, root: bool) {
    if let Some(p) = controller(map, g) {
        root_to(&p.outbound, g, root);
    }
}

/// The player whose client moves `g`: a player, unless another player
/// possesses them; a creature, the player whose active mover it is
/// (Mind Control, Eyes of the Beast, the Eye of Kilrogg).
pub fn controller(map: &Map, g: Guid) -> Option<&crate::game::map::player::Player> {
    if let Some(p) = map.players.get(&g) {
        return match p.owned.possessed_by {
            Some(pos) if pos.manual => map
                .players
                .get(&pos.master)
                .filter(|m| m.owned.mover == Some(g)),
            _ => Some(p),
        };
    }
    let c = map.creature(g)?;
    [
        c.fields.get_guid(crate::game::fields::UNIT_FIELD_CHARMEDBY),
        c.fields
            .get_guid(crate::game::fields::UNIT_FIELD_SUMMONEDBY),
        c.fields.get_guid(crate::game::fields::UNIT_FIELD_CREATEDBY),
    ]
    .into_iter()
    .chain(c.owner)
    .filter_map(|o| map.players.get(&o))
    .find(|p| p.owned.mover == Some(g))
}

/// The map enum for a map id; maps the protocol doesn't name are taken as
/// Eastern Kingdoms rather than refused.
pub fn map_enum(id: u32) -> wow_world_messages::vanilla::Map {
    wow_world_messages::vanilla::Map::try_from(id).unwrap_or_default()
}

pub type Relay = fn(Guid, MovementInfo) -> Option<Arc<[u8]>>;

macro_rules! relays {
    ($msg:expr, $($name:ident => $server:ident),* $(,)?) => {
        match $msg {
            $(ClientOpcodeMessage::$name(m) => Some((
                &m.info,
                (|guid, info| encode(&$server { guid, info })) as Relay,
            )),)*
            _ => None,
        }
    };
}

/// The movement a client packet carries, and how to relay it; `None` for
/// any other packet.
#[allow(clippy::result_large_err)] // Handing the packet back unmoved.
pub fn movement_of(msg: ClientOpcodeMessage) -> Result<(MovementInfo, Relay), ClientOpcodeMessage> {
    let moved = relays!(&msg,
        MSG_MOVE_START_FORWARD => MSG_MOVE_START_FORWARD_Server,
        MSG_MOVE_START_BACKWARD => MSG_MOVE_START_BACKWARD_Server,
        MSG_MOVE_STOP => MSG_MOVE_STOP_Server,
        MSG_MOVE_START_STRAFE_LEFT => MSG_MOVE_START_STRAFE_LEFT_Server,
        MSG_MOVE_START_STRAFE_RIGHT => MSG_MOVE_START_STRAFE_RIGHT_Server,
        MSG_MOVE_STOP_STRAFE => MSG_MOVE_STOP_STRAFE_Server,
        MSG_MOVE_JUMP => MSG_MOVE_JUMP_Server,
        MSG_MOVE_START_TURN_LEFT => MSG_MOVE_START_TURN_LEFT_Server,
        MSG_MOVE_START_TURN_RIGHT => MSG_MOVE_START_TURN_RIGHT_Server,
        MSG_MOVE_STOP_TURN => MSG_MOVE_STOP_TURN_Server,
        MSG_MOVE_START_PITCH_UP => MSG_MOVE_START_PITCH_UP_Server,
        MSG_MOVE_START_PITCH_DOWN => MSG_MOVE_START_PITCH_DOWN_Server,
        MSG_MOVE_STOP_PITCH => MSG_MOVE_STOP_PITCH_Server,
        MSG_MOVE_SET_RUN_MODE => MSG_MOVE_SET_RUN_MODE_Server,
        MSG_MOVE_SET_WALK_MODE => MSG_MOVE_SET_WALK_MODE_Server,
        MSG_MOVE_FALL_LAND => MSG_MOVE_FALL_LAND_Server,
        MSG_MOVE_START_SWIM => MSG_MOVE_START_SWIM_Server,
        MSG_MOVE_STOP_SWIM => MSG_MOVE_STOP_SWIM_Server,
        MSG_MOVE_SET_FACING => MSG_MOVE_SET_FACING_Server,
        MSG_MOVE_SET_PITCH => MSG_MOVE_SET_PITCH_Server,
        MSG_MOVE_HEARTBEAT => MSG_MOVE_HEARTBEAT_Server,
    );
    match moved {
        Some((info, relay)) => Ok((*info, relay)),
        None => Err(msg),
    }
}

/// Whether a client packet is one [`movement_of`] relays: what a map's
/// burst of events corks (`map::run`), the fan-out that is most of its
/// sending.
pub fn is_movement(msg: &ClientOpcodeMessage) -> bool {
    use ClientOpcodeMessage as C;
    matches!(
        msg,
        C::MSG_MOVE_START_FORWARD(_)
            | C::MSG_MOVE_START_BACKWARD(_)
            | C::MSG_MOVE_STOP(_)
            | C::MSG_MOVE_START_STRAFE_LEFT(_)
            | C::MSG_MOVE_START_STRAFE_RIGHT(_)
            | C::MSG_MOVE_STOP_STRAFE(_)
            | C::MSG_MOVE_JUMP(_)
            | C::MSG_MOVE_START_TURN_LEFT(_)
            | C::MSG_MOVE_START_TURN_RIGHT(_)
            | C::MSG_MOVE_STOP_TURN(_)
            | C::MSG_MOVE_START_PITCH_UP(_)
            | C::MSG_MOVE_START_PITCH_DOWN(_)
            | C::MSG_MOVE_STOP_PITCH(_)
            | C::MSG_MOVE_SET_RUN_MODE(_)
            | C::MSG_MOVE_SET_WALK_MODE(_)
            | C::MSG_MOVE_FALL_LAND(_)
            | C::MSG_MOVE_START_SWIM(_)
            | C::MSG_MOVE_STOP_SWIM(_)
            | C::MSG_MOVE_SET_FACING(_)
            | C::MSG_MOVE_SET_PITCH(_)
            | C::MSG_MOVE_HEARTBEAT(_)
    )
}

/// A place a client may say a unit is: in the world (no NaN, nothing past
/// 20,000 yards), and on a deck if on one.
pub(crate) fn finite(info: &MovementInfo) -> bool {
    let p = info.position;
    let in_world = p.x.is_finite()
        && p.y.is_finite()
        && p.z.is_finite()
        && info.orientation.is_finite()
        && p.x.abs() < 20_000.0
        && p.y.abs() < 20_000.0
        && p.z.abs() < 20_000.0;
    // A place on deck is on a deck: within 50 yards across and 100 up, as
    // mangos's `VerifyMovementInfo` has it (NaN is on none).
    in_world
        && info.flags.get_on_transport().is_none_or(|t| {
            let d = t.transport.position;
            d.x.abs() <= 50.0
                && d.y.abs() <= 50.0
                && d.z.abs() <= 100.0
                && t.transport.orientation.is_finite()
        })
}

/// A movement packet from `guid`'s client.
pub fn on_move(map: &mut Map, guid: Guid, info: MovementInfo, relay: Relay) {
    if crate::game::map::pets::move_possessed(map, guid, &info, relay) {
        return;
    }
    moved_self(map, guid, info, relay);
}

/// The client's movement of its own player, as it says: refused where the
/// server moves the player, or the client is still bound elsewhere, or the
/// body lies dead; taken, and told to those who see it, by `relay`.
pub fn moved_self(map: &mut Map, guid: Guid, info: MovementInfo, relay: Relay) {
    moved_self_as(map, guid, info, relay, Came::Move);
}

/// What a client's movement of its own player came in.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Came {
    /// A movement packet, or an acknowledgement other than a root's.
    Move,
    /// A root's acknowledgement: where the client stopped as the root took
    /// hold, taken as mangos takes it (its mover not yet rooted).
    RootAck,
}

/// [`moved_self`], for what came in as `came`.
pub fn moved_self_as(map: &mut Map, guid: Guid, info: MovementInfo, relay: Relay, came: Came) {
    let checks = crate::zone!("move: checks");
    // Someone else's to move (a possessed player's own client).
    if map
        .players
        .get(&guid)
        .is_some_and(|p| p.owned.possessed_by.is_some())
    {
        return;
    }
    // Feared, confused, charmed or charging: the server moves it, not its
    // client.
    if crate::game::map::player_motion::driven(map, guid)
        || crate::game::map::charge::charging(map, guid)
    {
        return;
    }
    let walks_on_water = crate::game::map::death::walks_on_water(map, guid);
    let Some(p) = map.players.get_mut(&guid) else {
        return;
    };
    // Until the client has acknowledged a teleport, it is still sending
    // from where it was.
    if p.teleport.is_some() || p.awaiting_worldport || p.flight.is_some() || !finite(&info) {
        return;
    }
    if p.logout_at.is_some() {
        return;
    }
    // The dead lie where they fell until they release or rise: a client
    // still sending moves (one that ignores its root, as a bot may) moves
    // the body no further than straight down, as it lands; one killed in
    // the air, as far as its fall carries it too.
    let dead = matches!(p.death, crate::game::map::death::Death::Dead { .. });
    if dead {
        let (from, reach) = dead_reach(p, &info);
        if horizontal(from, info.position) > reach {
            return;
        }
        // Down: no fall carries the body any more.
        if info.flags.get_jumping().is_none() {
            crate::game::map::move_guard::landed_dead(p);
        }
    }
    // What it says of its run (a client that hasn't yet heard of its
    // death, a bot) isn't told on: those who see the body would move it
    // along.
    let info = if dead {
        MovementInfo {
            flags: unsteered(info.flags),
            ..info
        }
    } else {
        info
    };
    let now = map.now;
    let check = &map.cfg.anticheat;
    // Held by a root or stun: a move is refused, and a client that went
    // anywhere is put back (mangos's `VerifyMovementInfo`).
    if came != Came::RootAck && crate::game::map::move_guard::held_back(p, &info, now) {
        let (at, o) = (p.position(), p.movement.orientation);
        if horizontal(at, info.position) > check.distance_allowance_yards {
            tracing::debug!("{} moved under a root; put back", p.name);
            teleport_within(map, guid, at, o);
        }
        return;
    }
    let info = crate::game::map::move_guard::stripped(p, info, walks_on_water);
    // Faster than the player can go: pulled back to where they were.
    if let Some((last, at)) = p.move_check
        && crate::game::map::move_guard::speed_checked(p, &p.misc.move_guard, check)
        && info.flags.get_on_transport().is_none()
        && crate::game::map::move_guard::too_fast(p, last, at, &info, now, check)
    {
        let o = p.movement.orientation;
        tracing::debug!("{} moved too fast; pulled back", p.name);
        teleport_within(map, guid, last, o);
        return;
    }
    drop(checks);
    let z = crate::zone!("move: taken");
    crate::game::map::move_guard::taken(p, &info);
    p.move_check = Some((info.position, now));
    let fall = landing(p, &info);
    let anchor = p.vis_anchor;
    let new_cell = grid::cell_of(info.position.x, info.position.y);
    let old_cell = p.cell;
    let before = p.movement.position;
    let f = &info.flags;
    let was_swimming = p.movement.flags.get_swimming().is_some();
    let swimming = f.get_swimming().is_some();
    let translating =
        f.get_forward() || f.get_backward() || f.get_strafe_left() || f.get_strafe_right();
    let moved = translating || crate::game::map::combat::dist(before, info.position) > 0.0;
    let turned = f.get_turn_left()
        || f.get_turn_right()
        || (info.orientation - p.movement.orientation).abs() > f32::EPSILON;
    let jumped = f.get_jumping().is_some();
    p.cell = new_cell;
    p.movement = info;
    let position = info.position;
    // A cast measures from where it began, however small the steps.
    if crate::game::map::combat::dist(before, position) > 0.0 {
        crate::game::map::spells::moved(map, guid);
    }
    if crate::game::map::combat::dist(before, position) > 0.1 {
        crate::game::map::ranged::moved(map, guid);
    }
    drop(z);
    let z = crate::zone!("move: visibility");
    map.grid.relocate(guid, old_cell, new_cell);
    visibility::moved(map, guid, anchor, position);
    drop(z);
    let z = crate::zone!("move: encode");
    let frame = relay(guid, info);
    drop(z);
    crate::game::map::record::client_move(map, guid, &info, frame.as_ref());
    if let Some(frame) = frame {
        let _z = crate::zone!("move: broadcast");
        map.send_move(guid, &frame);
    }
    let _z = crate::zone!("move: after");
    body_moved(map, guid, moved, turned, jumped);
    // Into the water or out of it: the auras that ends (Thistle Tea's
    // `interrupt_water_auras`). The terrain's liquid ends them too, for a
    // client that doesn't say (`environment::update`).
    if was_swimming != swimming {
        use crate::game::map::auras::{INTERRUPT_ABOVE_WATER, INTERRUPT_UNDER_WATER};
        let mask = if swimming {
            INTERRUPT_UNDER_WATER
        } else {
            INTERRUPT_ABOVE_WATER
        };
        crate::game::map::auras::interrupt(map, guid, mask);
    }
    // Out of a liquid whose spell is on them: it goes as they leave.
    if moved {
        crate::game::map::environment::moved(map, guid);
    }
    if let Some(drop) = fall {
        fall_damage(map, guid, drop);
    }
    crate::game::map::death::below_world(map, guid);
    remember_safe_position(map, guid);
}

/// How far a player moves before where it stands is remembered again, and
/// how near the ground it must be (Thistle Tea's `SafePosition`).
const SAFE_SAMPLE: f32 = 3.0;
const SAFE_SURFACE: f32 = 3.0;

/// A player on the ground (not in the air, the water or on a transport)
/// three yards from where it last stood: the place is remembered for
/// Stuck, if the navmesh has ground there.
fn remember_safe_position(map: &mut Map, g: Guid) {
    let Some(movement) = map.players.get(&g).map(|p| p.movement) else {
        return;
    };
    remember_safe_position_as(map, g, &movement);
}

/// [`remember_safe_position`], the player's movement being `movement` (a
/// burst's packet's, `moves`, the player's own since gone on).
pub(crate) fn remember_safe_position_as(map: &mut Map, g: Guid, movement: &MovementInfo) {
    let map_id = map.key.map;
    let Some(p) = map.players.get(&g) else {
        return;
    };
    let f = &movement.flags;
    let grounded = f.get_jumping().is_none()
        && !f.get_fallingfar()
        && f.get_swimming().is_none()
        && f.get_on_transport().is_none();
    let at = movement.position;
    let moved = p.safe_position.is_none_or(|(m, last, _)| {
        m != map_id || crate::game::map::combat::dist(last, at) >= SAFE_SAMPLE
    });
    if !grounded || !moved {
        return;
    }
    let o = movement.orientation;
    let on_ground = map.nav_at(&[at]).is_none_or(|n| {
        n.ground(at.x, at.y, at.z)
            .is_some_and(|z| (z - at.z).abs() <= SAFE_SURFACE)
    });
    if on_ground && let Some(p) = map.players.get_mut(&g) {
        p.safe_position = Some((map_id, at, o));
    }
}

/// A player moved, turned or jumped (Thistle Tea's `Emote.move` and
/// movement interrupts): moving ends an emote state, any of them stands
/// them up, which ends what needs them seated (food, drink: mangos's
/// `SetStandState`), and the auras moving or turning breaks go.
fn body_moved(map: &mut Map, g: Guid, moved: bool, turned: bool, jumped: bool) {
    use crate::game::map::auras::{INTERRUPT_MOVE, INTERRUPT_NOT_SEATED, INTERRUPT_TURNING};
    if !moved && !turned && !jumped {
        return;
    }
    let Some(p) = map.players.get_mut(&g) else {
        return;
    };
    if moved && p.fields.get_u32(crate::game::fields::UNIT_NPC_EMOTESTATE) != 0 {
        p.fields
            .set_u32(crate::game::fields::UNIT_NPC_EMOTESTATE, 0);
    }
    // Sitting, sleeping or kneeling; not dead: up, and told so, as mangos's
    // SetStandState and Thistle Tea's `Emote.move` tell it.
    let stood =
        !matches!(p.stand_state(), 0 | 7) && p.death == crate::game::map::death::Death::Alive;
    if stood {
        p.set_stand_state(0);
        p.outbound.send(&SMSG_STANDSTATE_UPDATE {
            state: UnitStandState::Stand,
        });
    }
    let mut mask = if moved {
        INTERRUPT_MOVE | INTERRUPT_TURNING | INTERRUPT_NOT_SEATED
    } else if turned {
        INTERRUPT_TURNING
    } else {
        0
    };
    if stood {
        mask |= INTERRUPT_NOT_SEATED;
    }
    if mask != 0 {
        crate::game::map::auras::interrupt(map, g, mask);
    }
    if turned || jumped {
        crate::game::map::spells::channel_turned(map, g, turned, jumped);
    }
}

/// vmangos's safe fall: below this many yards a fall doesn't hurt.
const SAFE_FALL: f32 = 14.57;

/// Whether a client is steering: on the run forward or back, strafing or
/// turning.
pub fn steered(f: &MovementInfo_MovementFlags) -> bool {
    f.get_forward()
        || f.get_backward()
        || f.get_strafe_left()
        || f.get_strafe_right()
        || f.get_turn_left()
        || f.get_turn_right()
}

/// From where, and how far, a dead body's client may move it on the ground,
/// yards: none but straight down from where it lies (half a yard's slack),
/// or, while the fall it was in as it died goes on, as far from where it
/// died as that fall carries it (its jump's speed over the ground, at most a
/// run's, for the fall's time since, at most [`MAX_FALL_SECS`]).
/// mangos-classic's `KillPlayer` leaves the body to its client, "player
/// might be falling", and takes its landing where the client lands it;
/// refused, the landing left the body in the air where its last jump's
/// packet had it, for every watcher (decision 107). The fall is the one
/// taken at death (`move_guard::died`), never the client's latest: a jump
/// said after, beat on beat, carried a body anywhere at a run (review 7).
fn dead_reach(p: &crate::game::map::player::Player, info: &MovementInfo) -> (Vector3d, f32) {
    const STRAIGHT_DOWN: f32 = 0.5;
    let Some(fall) = crate::game::map::move_guard::death_fall(p) else {
        return (p.position(), STRAIGHT_DOWN);
    };
    let secs = info.fall_time.saturating_sub(fall.fall_time) as f32 / 1000.0;
    (fall.from, STRAIGHT_DOWN + fall.xy * secs.min(MAX_FALL_SECS))
}

/// The longest a fall's carry is taken for: a jump comes down in well under
/// this, and a longer fall drops more than it goes on.
const MAX_FALL_SECS: f32 = 3.0;

/// `f` with no steering: a dead body's, which goes nowhere under its own
/// power (mangos's `MoveSplineInit::Stop` takes `MOVEFLAG_FORWARD` off at
/// death; Thistle Tea's death clears every flag), so no client moves it on
/// by them.
pub fn unsteered(f: MovementInfo_MovementFlags) -> MovementInfo_MovementFlags {
    f.clear_forward()
        .clear_backward()
        .clear_strafe_left()
        .clear_strafe_right()
        .clear_turn_left()
        .clear_turn_right()
}

pub(crate) fn horizontal(a: Vector3d, b: Vector3d) -> f32 {
    ((a.x - b.x).powi(2) + (a.y - b.y).powi(2)).sqrt()
}

/// The least fall time (ms) a landing hurts after (vmangos's
/// `HandleFall`).
const HURTING_FALL_MS: u32 = 1229;

/// Where a fall is measured: on a transport, its deck's height and the
/// transport.
fn height(info: &MovementInfo) -> (f32, Guid) {
    match info.flags.get_on_transport() {
        Some(t) => (t.transport.position.z, t.transport.guid),
        None => (info.position.z, Guid::zero()),
    }
}

/// A fall's start is the highest point since leaving the ground (on a
/// transport, of its deck), as Thistle Tea's `Falling` tracks it; a landing
/// after a long fall (the falling-far flag seen, 1,229 ms in the air, on the
/// same transport) returns how far it was. Swimming ends a fall.
pub(crate) fn landing(
    p: &mut crate::game::map::player::Player,
    info: &MovementInfo,
) -> Option<f32> {
    let falling = info.flags.get_jumping().is_some() || info.flags.get_fallingfar();
    let (z, transport) = height(info);
    // Swimming ends a fall, and so does slowing it: what was fallen before
    // Slow Fall (or a hover) took hold doesn't count once it is gone
    // (Thistle Tea's `Falling` discards it).
    use crate::game::map::auras::{AURA_FEATHER_FALL, AURA_HOVER};
    if info.flags.get_swimming().is_some()
        || p.auras.has(AURA_FEATHER_FALL)
        || p.auras.has(AURA_HOVER)
    {
        p.fall_from = None;
        p.misc.fall_far = false;
        return None;
    }
    match (falling, p.fall_from) {
        (true, Some(top)) if p.misc.fall_transport == transport => {
            p.fall_from = Some(top.max(z));
            p.misc.fall_far |= info.flags.get_fallingfar();
            None
        }
        (true, _) => {
            let (was, _) = height(&p.movement);
            let start = if p.misc.fall_transport == transport || p.fall_from.is_none() {
                was.max(z)
            } else {
                z
            };
            p.fall_from = Some(start);
            p.misc.fall_transport = transport;
            p.misc.fall_far = info.flags.get_fallingfar();
            None
        }
        (false, Some(top)) => {
            p.fall_from = None;
            let far = std::mem::take(&mut p.misc.fall_far);
            let long = info.fall_time >= HURTING_FALL_MS;
            (far && long && p.misc.fall_transport == transport).then_some(top - z)
        }
        (false, None) => None,
    }
}

/// vmangos's fall damage, as Thistle Tea's `Falling`: 1.8% of maximum
/// health a yard past the safe fall, less a quarter, by physical damage
/// taken modifiers and at most all of it. Not for the dead, a god, a
/// flight, Slow Fall, hover or physical immunity.
pub(crate) fn fall_damage(map: &mut Map, g: Guid, drop: f32) {
    let Some(p) = map.players.get(&g) else {
        return;
    };
    use crate::game::map::auras::{
        AURA_FEATHER_FALL, AURA_HOVER, AURA_MOD_DAMAGE_PERCENT_TAKEN, AURA_SAFE_FALL,
    };
    if p.auras.has(AURA_FEATHER_FALL)
        || p.auras.has(AURA_HOVER)
        || p.auras.school_immune(1)
        || p.misc.god
        || p.flight.is_some()
        || p.death != crate::game::map::death::Death::Alive
    {
        return;
    }
    if drop < SAFE_FALL {
        return;
    }
    // Safe Fall takes yards off the drop.
    let drop = drop - p.auras.sum(AURA_SAFE_FALL).max(0) as f32;
    let max = p.fields.get_u32(crate::game::fields::UNIT_FIELD_MAXHEALTH) as f32;
    let taken = p.auras.product_mask(AURA_MOD_DAMAGE_PERCENT_TAKEN, 1);
    // `[rates] damage_fall`, as mangos's `Rate.Damage.Fall` scales it.
    let rate = map.cfg.rates.damage_fall;
    let damage = ((0.018 * drop - 0.2426) * max * taken * rate).clamp(0.0, max) as u32;
    if damage == 0 {
        return;
    }
    if let Some(frame) = encode(&SMSG_ENVIRONMENTAL_DAMAGE_LOG {
        guid: g,
        damage_type: EnvironmentalDamageType::Fall,
        damage,
        absorb: 0,
        resist: 0,
    }) {
        map.send_to_observers(g, &frame, true);
    }
    crate::game::map::spells::pushback_by(map, g, g);
    crate::game::map::combat::deal_damage(map, g, g, damage);
    // A death by one's own hand wears nothing but a fall's (mangos's
    // `EnvironmentalDamage`: "DealDamage not apply item durability loss at
    // self damage").
    if map
        .players
        .get(&g)
        .is_some_and(|p| p.death != crate::game::map::death::Death::Alive)
    {
        crate::game::map::combat::wear_at_death(map, g);
    }
}

/// Move a player within the map: the client is told, and its movement is
/// ignored until it acknowledges.
pub fn teleport_within(map: &mut Map, guid: Guid, position: Vector3d, orientation: f32) {
    let now = map.now;
    if let Some(from) = map.recording().then(|| map.position_of(guid)).flatten() {
        let at = map.key.map;
        map.record(|| crate::game::map::record::Ev::Tele {
            g: guid,
            from,
            to: position,
            map: at,
        });
    }
    let Some(p) = map.players.get_mut(&guid) else {
        return;
    };
    p.movement.position = position;
    p.movement.orientation = orientation;
    p.movement.flags = MovementInfo_MovementFlags::empty();
    p.movement.fall_time = 0;
    p.teleport = Some(PendingTeleport { since: now });
    p.move_check = Some((position, now));
    crate::game::map::move_guard::refill(p);
    p.fall_from = None;
    p.outbound.send(&MSG_MOVE_TELEPORT_ACK_Server {
        guid,
        movement_counter: p.outbound.order(Order::Teleport { guid }),
        info: p.movement,
    });
    let old_cell = p.cell;
    let new_cell = grid::cell_of(position.x, position.y);
    p.cell = new_cell;
    map.grid.relocate(guid, old_cell, new_cell);
    map.visibility_dirty.insert(guid);
    map.uncache_create(guid);
    // Where they land, what names what is there waits for its create.
    map.hold(guid);
    map.fresh.push(guid);
    // Observers still in range see the player there at once:
    // `MSG_MOVE_TELEPORT`, the packed GUID and the movement, as mangos's
    // SendTeleportPacket and Thistle Tea send it (a heartbeat would have
    // them run there).
    if let Some(p) = map.players.get(&guid)
        && let Some(frame) = encode(&MSG_MOVE_TELEPORT_Server {
            player: guid,
            info: p.movement,
        })
    {
        map.send_to_observers(guid, &frame, false);
    }
}

/// `MSG_MOVE_TELEPORT_ACK`: the client is where it was sent.
pub fn teleport_ack(map: &mut Map, guid: Guid) {
    if let Some(p) = map.players.get_mut(&guid) {
        p.teleport = None;
    }
    crate::game::map::spells::resurrect_on_arrival(map, guid);
    crate::game::map::pvp::arrived(map, guid);
}

/// `MSG_MOVE_WORLDPORT_ACK`: the client has loaded the map it was sent to;
/// it gets itself, then the world around it.
pub fn worldport_ack(map: &mut Map, guid: Guid) {
    let Some(p) = map.players.get_mut(&guid) else {
        return;
    };
    if !p.awaiting_worldport {
        return;
    }
    p.awaiting_worldport = false;
    p.worldport_sent = None;
    crate::game::transports::settle_aboard(map, guid);
    let at = map
        .players
        .get(&guid)
        .map_or_else(Default::default, |p| p.position());
    // The spellbook and the bars before the player's own create, which the
    // client builds them again at (mangos's `HandleMoveWorldportAckOpcode`,
    // `SendInitialPacketsBeforeAddToMap`).
    if let Some(p) = map.players.get(&guid) {
        crate::game::map::login::send_spells_and_bars(map, p);
    }
    visibility::send_self(map, guid);
    // What follows waits for the world around them.
    map.hold_near(guid, at);
    // The pet that came along, its bar now that it can be shown.
    if map
        .players
        .get(&guid)
        .is_some_and(|p| p.owned.pet.is_some())
    {
        crate::game::map::pets::send_spells(map, guid);
    }
    crate::game::map::death::resend_water_walk(map, guid);
    crate::game::map::spells::resurrect_on_arrival(map, guid);
    crate::game::map::login::arrived(map, guid);
    map.visibility_dirty.insert(guid);
    crate::game::map::battleground::arrived(map, guid);
    crate::game::map::eviction::arrived(map, guid);
    crate::game::map::pvp::arrived(map, guid);
}

/// Handle the packets of the movement family other than movement itself.
pub fn handle(map: &mut Map, guid: Guid, msg: ClientOpcodeMessage) -> Option<ClientOpcodeMessage> {
    match msg {
        ClientOpcodeMessage::MSG_MOVE_WORLDPORT_ACK => worldport_ack(map, guid),
        ClientOpcodeMessage::CMSG_MOVE_FALL_RESET(m) => {
            let relay: Relay = |_, _| None;
            on_move(map, guid, m.info, relay);
        }
        // Whose movement the client sends: its own, or a possessed unit's.
        ClientOpcodeMessage::CMSG_SET_ACTIVE_MOVER(m) => {
            crate::game::map::pets::set_mover(map, guid, m.guid)
        }
        ClientOpcodeMessage::CMSG_MOVE_NOT_ACTIVE_MOVER(m) => {
            crate::game::map::pets::not_mover(map, guid, m.old_mover)
        }
        ClientOpcodeMessage::CMSG_MOVE_TIME_SKIPPED(_)
        | ClientOpcodeMessage::CMSG_MOVE_SPLINE_DONE(_) => {}
        other => return Some(other),
    }
    None
}
