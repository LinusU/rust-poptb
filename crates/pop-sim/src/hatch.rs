//! An Angel of death hatching out of a stone head (effect 91).

use pop_world::thing::{Effect, effect};
use pop_world::{SceneryKind, ThingClass, ThingId, World};

use crate::angel;

/// A stone head one hatches from: of the kind whose look does not move
/// (`0x97` being 5).
const HATCHES: u8 = 5;
/// How far above the head the angel is made.
const ABOVE: i16 = 600;
/// How far it can shake, and how much more it does every other turn.
const MOST_SHAKE: i16 = 0xaa;
const SHAKES_MORE: i16 = 3;
/// How long it lasts once the head is gone, before the angel stirs.
const AFTER_HEAD: i16 = 1;
/// How long the angel stirs.
const STIRS: i16 = 0x18;
const SHAKES_SOUND: u16 = 0xc5;
const STIRS_SOUND: u16 = 0xb2;

/// A turn of it (`0x479890`). With no angel yet it makes one, held at
/// stage 10, `600` above the head in its cell (where it is, with none),
/// facing away from the way the head does. The head then breaks up a
/// few faces a turn, from stage 3 down to 0, with dust, while the angel
/// turns this way and that; the angel is then stirred, and let go.
pub(crate) fn turn(world: &mut World, id: ThingId) {
    let Some(thing) = world.things.get(id) else {
        return;
    };
    let (tribe, at, height, age) = (thing.tribe, thing.pos, thing.height, thing.age);
    let Some(Effect::Hatching {
        mut shake,
        mut head,
        mut angel,
        mut stages,
        mut piece,
        mut stage,
        mut entered,
        mut wait,
    }) = thing.effect.or(Some(Effect::Hatching {
        shake: 0,
        head: None,
        angel: None,
        stages: 0,
        piece: 0,
        stage: 0,
        entered: true,
        wait: 0,
    }))
    else {
        return;
    };
    angel = angel.filter(|&angel| world.things.get(angel).is_some());
    head = head.filter(|&head| world.things.get(head).is_some());
    if angel.is_none() {
        head = head.or_else(|| {
            let (x, z) = at.cell();
            world.things.in_cell(x, z).find(|&other| {
                world.things.get(other).is_some_and(|other| {
                    other.class == ThingClass::Scenery(SceneryKind::StoneHead)
                        && other.head.is_some_and(|head| head.kind == HATCHES)
                })
            })
        });
        let from = head.and_then(|head| world.things.get(head));
        let (way, place, up) = match from {
            Some(head) => (head.angle, head.pos, head.height + ABOVE),
            None => (0, at, height),
        };
        if let Some(tribe) = tribe {
            angel = angel::hatch(world, tribe, place, up, (way + 0x400) & 0x7ff);
        }
        if head.is_none() {
            stage = 4;
            entered = true;
        }
    }
    let keep = |world: &mut World, effect| {
        if let Some(thing) = world.things.get_mut(id) {
            thing.effect = Some(effect);
        }
    };
    macro_rules! keep {
        () => {
            keep(
                world,
                Effect::Hatching {
                    shake,
                    head,
                    angel,
                    stages,
                    piece,
                    stage,
                    entered,
                    wait,
                },
            )
        };
    }
    if age & 3 == 0 {
        crate::sounds::at(world, at, SHAKES_SOUND);
    }
    if let Some(angel) = angel
        && (1..=3).contains(&stage)
    {
        let facing = if stage == 1 {
            if age & 1 == 0 {
                shake += SHAKES_MORE;
            }
            shake = shake.clamp(0, MOST_SHAKE);
            head.and_then(|head| world.things.get(head))
                .map(|head| head.angle)
                .map(|way| {
                    let drawn = world.random.next() % shake.max(1) as u32;
                    drawn as i32 - (shake / 2) as i32 + way + 0x400
                })
        } else {
            Some(if age & 1 == 0 { -0x16 } else { 0x16 })
        };
        if let Some(angel) = world.things.get_mut(angel) {
            angel.angle = facing.unwrap_or(angel.angle) & 0x7ff;
        }
    }
    match stage {
        0 => {
            entered = true;
            shake = 5;
            stage = 1;
        }
        1 => {
            let Some(head) = head else {
                keep!();
                return;
            };
            if entered {
                world.shattered.push(head);
                entered = false;
                piece = 0;
                stages = 3;
                if let Some(head) = world.things.get_mut(head)
                    && let Some(record) = head.head.as_mut()
                {
                    record.broken = 3;
                }
            }
            let most = if age & 3 == 0 { 3 } else { 2 };
            if crate::pieces::break_head(world, head, piece as usize, most) != 0 {
                piece += 1;
            } else {
                piece = 0;
                stages -= 1;
                if let Some(head) = world.things.get_mut(head)
                    && let Some(record) = head.head.as_mut()
                {
                    record.broken = record.broken.wrapping_sub(1);
                }
                if stages <= 0 {
                    stage = 2;
                    entered = true;
                }
            }
        }
        2 => {
            if entered {
                entered = false;
                wait = AFTER_HEAD;
            }
            wait -= 1;
            if wait <= 0 {
                stage = 3;
                entered = true;
            }
        }
        3 => {
            if entered {
                entered = false;
                wait = STIRS;
                if let Some(angel) = angel {
                    angel::stir(world, angel, angel::STIRRED);
                }
                crate::sounds::at(world, at, STIRS_SOUND);
            }
            wait -= 1;
            if wait <= 0 {
                stage = 4;
                entered = true;
            }
        }
        4 => {
            if let Some(angel) = angel {
                angel::stir(world, angel, angel::LET_GO);
            }
            // The head, sinking, waits no longer.
            if let Some(head) = head
                && let Some(head) = world.things.get_mut(head)
                && let Some(record) = head.head.as_mut()
            {
                record.wait = 1;
            }
            world.things.remove(id);
            return;
        }
        _ => {}
    }
    keep!();
}

/// Whether an effect is one of these.
pub(crate) fn is(class: ThingClass) -> bool {
    class == ThingClass::Marker(7, effect::HATCHING)
}
