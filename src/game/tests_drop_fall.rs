//! peon's drops (its `worker::movement::drop`): a questing bot goes over a
//! ledge as a client does, a running jump (`MSG_MOVE_JUMP`) or a walk off
//! it, heartbeats along the arc every quarter second, falling far past its
//! top, and `MSG_MOVE_FALL_LAND` with the fall's time where it lands. Not a
//! GM, the move guard passes it, and the fall is charged as a player's:
//! nothing under the safe fall, else `0.018·yards − 0.2426` of its health
//! (vmangos's, `movement::fall_damage`).

use std::time::Duration;

use wow_world_messages::Guid;
use wow_world_messages::vanilla::opcodes::ServerOpcodeMessage;
use wow_world_messages::vanilla::*;

use crate::game::harness::Client;
use crate::game::map::MapHandle;
use crate::game::tests_p3_combat::START;
use crate::game::tests_p3_entity::on;
use crate::game::tests_p12c_speed::{alice, elapse, pulled_back};

/// The client's gravity and jump, as peon's `gait` has them.
const GRAVITY: f32 = 19.291_105;
const JUMP_SPEED: f32 = 7.955_547;
const RUN_SPEED: f32 = 7.0;

/// Its heartbeats in the air, as peon sends them.
const AIR_BEAT: f32 = 0.25;

/// `g` goes off a ledge where it stands and lands `height` below, east, at
/// the run speed: by a running jump if `jump`, else running off it, as
/// peon's bots do. How far it fell from its highest point.
async fn drop_off(a: &Client, map: &MapHandle, g: Guid, height: f32, jump: bool) -> f32 {
    let z0 = START.2;
    let rise = if jump { JUMP_SPEED } else { 0.0 };
    let secs = (rise + (rise * rise + 2.0 * GRAVITY * height).sqrt()) / GRAVITY;
    let block = MovementInfo_MovementFlags_Jumping {
        cos_angle: 1.0,
        sin_angle: 0.0,
        xy_speed: RUN_SPEED,
        z_speed: -rise,
    };
    let air = |t: f32| {
        let mut flags = MovementInfo_MovementFlags::new_jumping(block).set_forward();
        if t >= rise / GRAVITY {
            flags = flags.set_fallingfar();
        }
        MovementInfo {
            flags,
            timestamp: 0,
            position: Vector3d {
                x: START.0 + RUN_SPEED * t,
                y: START.1,
                z: z0 + rise * t - GRAVITY * t * t / 2.0,
            },
            orientation: 0.0,
            fall_time: (t * 1000.0) as u32,
        }
    };
    if jump {
        a.send(MSG_MOVE_JUMP_Client { info: air(0.0) }).await;
    } else {
        a.send(MSG_MOVE_HEARTBEAT_Client { info: air(0.0) }).await;
    }
    let mut t = AIR_BEAT;
    while t < secs {
        elapse(map, g, AIR_BEAT).await;
        a.send(MSG_MOVE_HEARTBEAT_Client { info: air(t) }).await;
        t += AIR_BEAT;
    }
    elapse(map, g, secs - (t - AIR_BEAT)).await;
    a.send(MSG_MOVE_FALL_LAND_Client {
        info: MovementInfo {
            flags: MovementInfo_MovementFlags::empty(),
            timestamp: 0,
            position: Vector3d {
                x: START.0 + RUN_SPEED * secs,
                y: START.1,
                z: z0 - height,
            },
            orientation: 0.0,
            fall_time: (secs * 1000.0) as u32,
        },
    })
    .await;
    height + rise * rise / (2.0 * GRAVITY)
}

fn damage_log(m: &ServerOpcodeMessage) -> Option<(Guid, u32)> {
    match m {
        ServerOpcodeMessage::SMSG_ENVIRONMENTAL_DAMAGE_LOG(d) => Some((d.guid, d.damage)),
        _ => None,
    }
}

/// A running jump off a 30-yard ledge: the move guard lets the arc through,
/// the server has the bot where it landed, and charges the fall from the
/// jump's top, as the formula has it.
#[tokio::test]
async fn a_bots_jump_off_a_ledge_passes_and_is_charged_its_fall() {
    let (_realm, mut a, g, map) = alice().await;
    let max = on(&map, move |m| {
        m.players[&g]
            .fields
            .get_u32(crate::game::fields::UNIT_FIELD_MAXHEALTH)
    })
    .await as f32;
    let fall = drop_off(&a, &map, g, 30.0, true).await;
    let (who, damage) = a.wait_for("SMSG_ENVIRONMENTAL_DAMAGE_LOG", damage_log).await;
    assert_eq!(who, g);
    let expected = (0.018 * fall - 0.2426) * max;
    assert!(
        (damage as f32 - expected).abs() <= 1.0,
        "{damage} for {fall:.2} yards of {max}, the formula's {expected:.1}"
    );
    assert_eq!(pulled_back(&mut a).await, None);
    let at = on(&map, move |m| m.players[&g].position()).await;
    assert!((at.z - (START.2 - 30.0)).abs() < 0.01, "{at:?}");
}

/// Running off a 12-yard ledge (under the safe fall): it passes, and costs
/// nothing.
#[tokio::test]
async fn a_bots_drop_under_the_safe_fall_passes_and_costs_nothing() {
    let (_realm, mut a, g, map) = alice().await;
    drop_off(&a, &map, g, 12.0, false).await;
    assert_eq!(pulled_back(&mut a).await, None);
    let hurt = a.gets(Duration::from_millis(300), damage_log).await;
    assert_eq!(hurt, None);
    let at = on(&map, move |m| m.players[&g].position()).await;
    assert!((at.z - (START.2 - 12.0)).abs() < 0.01, "{at:?}");
}
