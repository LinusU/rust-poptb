//! Pieces of a building (type 10, model 7, state 7): the faces of its
//! model that break off when it is shaken down a stage. Each flies off
//! the way it was sent, turning over as it goes, and where it comes down
//! raises debris and either bounces or is gone. Those a whirlwind tears
//! off go round in it first, and are thrown out of it.

use pop_world::rules::Shards;
use pop_world::thing::unseen;
use pop_world::{Land, Pass, Piece, Thing, ThingClass, ThingId, Tribe, World, WorldPos};

use crate::effects;
use crate::motion::{self, cosine, sine};
use crate::whirlwind::Whirl;

/// What the pieces move by: row 0 of the movement table, which no piece
/// sets (`0x30` is left 0). How far it moves in a turn at most and how
/// fast it falls; the same thrown; how slowly it slides before it finds
/// its footing; how hard it is pulled down; and how much the ground
/// slows it, on land all over and on any other kind of cell, the sea
/// among them.
const LONGEST_STEP: i32 = 192;
const FASTEST_FALL: i32 = 2048;
const LONGEST_THROWN_STEP: i32 = 192;
const FASTEST_THROWN_FALL: i32 = 512;
const PACE: i32 = 40;
const PULL_DOWN: i32 = 32;
const FRICTION: i32 = 28;
const SHORE_FRICTION: i32 = 72;
/// What a step along the land loses each turn.
const DRAG: i32 = 2;
/// Coming down at least this fast, a sliding piece bounces.
const BOUNCING: i32 = 0x40;
/// How far from straight up a piece is sent: along the land.
const PITCH: i16 = 0x200;
/// A piece bounces only while it would rise at least this fast again.
const BOUNCES_FROM: i16 = 0x20;
/// How fast a piece broken off gently flies, and the bounce it has.
const GENTLE_SPEED: i16 = 0x20;
const GENTLE_BOUNCE: i16 = 0x18;

/// How the pieces of a building are sent off (`0x407860`).
#[derive(Debug, Clone, Copy)]
pub(crate) enum How {
    /// Flung off as they are drawn.
    Flung,
    /// Gently (its `a5`), as by the damage a building has taken.
    Gently,
    /// Caught up in a whirlwind (its `a4`).
    Whirled(ThingId),
}

/// Which faces of a building break off (`0x407860`).
#[derive(Debug, Clone, Copy)]
pub(crate) enum Breaking {
    /// Shaken down from the stage it was at: of a finished building
    /// those its finished look has but no stage below shows, or that no
    /// stage names at all; below that, those the stage shows and the
    /// stage before does too.
    From(u8),
    /// Brought down altogether, as by the land under it: every face,
    /// but that below its last stage only those its stage shows.
    All,
}

/// The faces of a building that break off, each made where the middle
/// of its corners is, round the building as it stands, scaled by its
/// model and turned by its angle, and set off at once. A corner over a cell whose
/// ground has moved under the building is raised or lowered with the
/// ground there. Each is sent off as `how` says.
pub(crate) fn break_off(world: &mut World, thing: &Thing, breaking: Breaking, how: How) {
    let ThingClass::Building(kind) = thing.class else {
        return;
    };
    let progress = thing.building.map_or(0, |record| record.progress) as i8;
    let index = thing.tribe.map_or(0, Tribe::index);
    let breaks = |flags2: u8| match breaking {
        Breaking::From(was) => breaks(flags2, was),
        Breaking::All => progress > 3 || flags2 as u32 & (1 << (progress as u32 & 0x1f)) != 0,
    };
    let Some(model) = world
        .shapes
        .models
        .game_model(kind.model(index, thing.look))
        .map(Shards::from)
    else {
        return;
    };
    break_model(
        world,
        thing,
        &model,
        thing.angle,
        breaks,
        how,
        false,
    );
}

/// A wrecked vehicle breaks up into all the faces of its model, turned
/// as it faces (`0x407860`).
pub(crate) fn break_up(world: &mut World, thing: &Thing, model: usize, how: How) {
    let Some(model) = world.shapes.models.game_model(model).map(Shards::from) else {
        return;
    };
    break_model(world, thing, &model, thing.angle, |_| true, how, false);
}

/// Some faces of a stone head breaking up (`0x407860`): those its
/// stage shows and the next down does not (from stage 3, all its whole
/// look alone shows), passing over the first `skip` and breaking at most
/// `most`, gently, each raising dust where it goes from. How many broke
/// off.
pub(crate) fn break_head(world: &mut World, head: ThingId, skip: usize, most: usize) -> usize {
    let Some(thing) = world.things.get(head).cloned() else {
        return 0;
    };
    let (Some(record), Some(model)) = (thing.head, world.rules.head_model.clone()) else {
        return 0;
    };
    let was = record.broken as i8;
    let picked: Vec<bool> = model
        .faces
        .iter()
        .map(|&(flags, _)| {
            let flags = flags as u32;
            let has = |stage: i8| flags & (1 << (stage as u32 & 0x1f)) != 0;
            if was < 0 {
                true
            } else if was >= 3 {
                !has(was)
            } else {
                has(was + 1) && !has(was)
            }
        })
        .collect();
    let mut matched = 0;
    let faces: Vec<usize> = picked
        .iter()
        .enumerate()
        .filter(|&(_, &picked)| picked)
        .map(|(number, _)| number)
        .filter(|_| {
            matched += 1;
            matched > skip
        })
        .take(most)
        .collect();
    let mut number = 0;
    break_model(
        world,
        &thing,
        &model,
        thing.angle,
        |_| {
            let breaks = faces.contains(&number);
            number += 1;
            breaks
        },
        How::Gently,
        true,
    );
    faces.len()
}

/// The faces of a model that `breaks` picks by their second flags break
/// off a thing, its points turned about the upright by the angle (as
/// `0x47fab0` turns them, by the angle the other way) and scaled.
fn break_model(
    world: &mut World,
    thing: &Thing,
    model: &Shards,
    angle: i32,
    mut breaks: impl FnMut(u8) -> bool,
    how: How,
    dusty: bool,
) {
    let (tribe, pos, height) = (thing.tribe, thing.pos, thing.height);
    let scale = model.scale as i32;
    let (sine, cosine) = (
        crate::motion::sine(angle) >> 2,
        crate::motion::cosine(-angle) >> 2,
    );
    // A point over a cell whose ground has moved under the thing is
    // raised or lowered with the ground there.
    let points: Vec<[i32; 3]> = model
        .points
        .iter()
        .map(|point| {
            let [x, y, z] = point.map(|along| (along as i32 * scale) >> 8);
            let [x, y, z] = if angle & 0x7ff != 0 {
                [
                    (cosine * x + sine * z) >> 14,
                    y,
                    (cosine * z - sine * x) >> 14,
                ]
            } else {
                [x, y, z]
            };
            let at = WorldPos::new(
                pos.x.wrapping_add((x as i16 as u16).wrapping_mul(2)),
                pos.z.wrapping_add((z as i16 as u16).wrapping_mul(2)),
            );
            let (cx, cz) = at.cell();
            if world.land.moved_under(cx as i32, cz as i32) {
                [x, y + world.land.height_at(at) as i32 - height as i32, z]
            } else {
                [x, y, z]
            }
        })
        .collect();
    let mut pieces = Vec::new();
    for (number, face) in model.faces.iter().enumerate() {
        let (flags, ref at_corners) = *face;
        if !breaks(flags) {
            continue;
        }
        let corners = at_corners.len() as i32;
        let mut middle = [0; 3];
        for &corner in at_corners {
            let point = points.get(corner).copied().unwrap_or([0; 3]);
            for (sum, along) in middle.iter_mut().zip(point) {
                *sum += along;
            }
        }
        let [x, y, z] = middle.map(|sum| sum / corners);
        let at = WorldPos::new(
            pos.x.wrapping_add((x as i16 as u16).wrapping_mul(2)),
            pos.z.wrapping_add((z as i16 as u16).wrapping_mul(2)),
        );
        pieces.push((at, height.wrapping_add(y as i16), model.first_face + number));
    }
    for (at, height, face) in pieces {
        let made = make(world, tribe, at, height, face as u16, how);
        if dusty
            && let Some(piece) = made.and_then(|id| world.things.get(id))
        {
            let (at, height) = (piece.pos, piece.height);
            crate::effects::landing_dust(world, tribe, at, height);
        }
    }
}

/// Whether a face breaks off from a building shaken down from a stage
/// (by bits 0 to 3 of its second flags, the stages that show it, and 4
/// to 7).
fn breaks(flags: u8, was: u8) -> bool {
    let both = |shown: u8| flags & shown != 0 && flags & (shown << 4) != 0;
    match was {
        0 => flags & 1 != 0,
        1 => both(2) || both(1),
        2 => both(4) || both(2),
        3 => both(8) || both(4),
        4 => flags & 0xf == 0 || both(8),
        _ => false,
    }
}

/// Makes a piece (`0x4ed8a0` with type 10, model 7, set up at
/// `0x502460`) and sets it off. It draws the way it flies, its speed
/// (64 and up to 255 more), how fast it rises (128 and up to 127 more,
/// kept for its bounces), and how far it turns over about each axis
/// each turn (22 and up to 169 more). Then (`0x407860`): made in a
/// whirlwind, it is caught up in it, off the ground, from the stage its
/// slot gives (`& 7`); made gently, it flies at [`GENTLE_SPEED`], draws
/// how fast it rises again (64 and up to 31 more), bounces from
/// [`GENTLE_BOUNCE`] and draws its turning again, smaller. It is then
/// set off.
fn make(world: &mut World, tribe: Option<Tribe>, at: WorldPos, height: i16, face: u16, how: How) -> Option<ThingId> {
    let yaw = (world.random.next() & 0x7ff) as i16;
    let speed = ((world.random.next() & 0xff) + 0x40) as i16;
    let rise = ((world.random.next() & 0x7f) + 0x80) as i16;
    let spin = [0; 3].map(|_: i16| (world.random.next() % 0xaa) as i16 + 0x16);
    let Some(thing) = world
        .things
        .make(ThingClass::Marker(10, unseen::PIECE), tribe, at)
    else {
        return None;
    };
    thing.height = height;
    thing.piece = Some(Piece {
        yaw,
        pitch: PITCH,
        speed,
        velocity: [0, rise as i32, 0],
        bounce: rise,
        spin,
        turned: [0; 2],
        face,
        airborne: false,
        whirled_by: None,
        stage: 0,
        thrown: false,
        sliding: false,
    });
    let id = thing.id;
    if let How::Whirled(whirlwind) = how
        && let Some(piece) = thing.piece.as_mut()
    {
        piece.whirled_by = Some(whirlwind);
        piece.airborne = true;
        piece.stage = (id.0 & 7) as u8;
    }
    if let How::Gently = how {
        let rise = ((world.random.next() & 0x1f) + 0x40) as i32;
        let spin = [0x15, 0xa9, 0x15].map(|most| (world.random.next() & most) as i16);
        if let Some(piece) = world
            .things
            .get_mut(id)
            .and_then(|thing| thing.piece.as_mut())
        {
            piece.speed = GENTLE_SPEED;
            piece.velocity[1] = rise;
            piece.bounce = GENTLE_BOUNCE;
            piece.spin = spin;
        }
    }
    turn(world, id);
    Some(id)
}

/// The sound of a piece coming down on land.
const LANDS: u16 = 0x13;

/// A turn of a piece (`0x502660`): it goes round in the whirlwind it is
/// caught up in, if any, and otherwise flies (`0x4e7a80`); it turns
/// over. Come down on a cell of sea it is gone, and a splash is made
/// there; on land it raises debris and draws: on an even draw, if it
/// would rise fast enough, it bounces at half that, and otherwise it is
/// gone.
pub fn turn(world: &mut World, id: ThingId) {
    let Some(thing) = world.things.get(id) else {
        return;
    };
    let Some(mut piece) = thing.piece else {
        return;
    };
    let (at, height) = match piece.whirled_by {
        Some(whirlwind) => whirled(world, &mut piece, whirlwind, thing.pos, thing.height),
        None => fly(world, &mut piece, thing.pos, thing.height),
    };
    let land = &world.land;
    let (cx, cz) = at.cell();
    let on_sea = land.is_set_up_sea(cx as i32, cz as i32);
    let Some(thing) = world.things.get_mut(id) else {
        return;
    };
    thing.angle = (thing.angle + piece.spin[0] as i32) & 0x7ff;
    piece.turned[0] = (piece.turned[0] + piece.spin[1]) & 0x7ff;
    piece.turned[1] = (piece.turned[1] + piece.spin[2]) & 0x7ff;
    thing.height = height;
    thing.piece = Some(piece);
    let tribe = thing.tribe;
    world.things.move_to(id, at);
    if piece.airborne {
        return;
    }
    if on_sea {
        world.things.remove(id);
        effects::splash(world, tribe, (at, height));
        return;
    }
    // The dust it raises is heard (`0x502660`).
    if effects::landing_dust(world, tribe, at, height) {
        crate::sounds::at(world, at, LANDS);
    }
    let even = world.random.next() & 1 == 0;
    if even && piece.bounce >= BOUNCES_FROM {
        piece.bounce >>= 1;
        piece.velocity[1] = piece.bounce as i32;
        if let Some(thing) = world.things.get_mut(id) {
            thing.piece = Some(piece);
        }
        return;
    }
    world.things.remove(id);
}

/// Goes round in the whirlwind a piece is caught up in, until it is
/// thrown out of it, and then slides about until it finds its footing:
/// see [`crate::whirlwind::whirl`].
fn whirled(
    world: &mut World,
    piece: &mut Piece,
    whirlwind: ThingId,
    at: WorldPos,
    height: i16,
) -> (WorldPos, i16) {
    match crate::whirlwind::whirl(world, whirlwind, &mut piece.stage, at, height) {
        Whirl::Round(at, height) => (at, height),
        Whirl::Past => fly(world, piece, at, height),
        Whirl::Thrown(velocity) => {
            piece.whirled_by = None;
            piece.thrown = true;
            piece.sliding = true;
            piece.velocity = velocity;
            (at, height)
        }
    }
}

/// Moves a piece (`0x4e7a80`, by row 0), never lower than the ground.
///
/// Thrown, it first moves by its velocity, kept to what a thrown thing
/// may go at, and is pulled down; then it is backed out of any building
/// it has come into (`0x4e9be0`), and kept up out of the ground. Then it
/// slides, or is sent.
fn fly(world: &World, piece: &mut Piece, at: WorldPos, height: i16) -> (WorldPos, i16) {
    let land = &world.land;
    let (mut at, mut height) = (at, height as i32);
    if piece.thrown {
        let [x, y, z] = piece.velocity;
        let mut velocity = [
            x.clamp(-LONGEST_THROWN_STEP, LONGEST_THROWN_STEP),
            y.clamp(-FASTEST_THROWN_FALL, FASTEST_THROWN_FALL),
            z.clamp(-LONGEST_THROWN_STEP, LONGEST_THROWN_STEP),
        ];
        at = at.offset(velocity[0], velocity[2]);
        height += velocity[1];
        velocity[1] -= PULL_DOWN;
        motion::back_out_of(land, &mut at, &mut velocity, false);
        height = height.max(land.height_at(at) as i32);
        piece.velocity = velocity;
    }
    let (at, height) = if piece.sliding {
        slide(land, piece, at, height)
    } else {
        sent(land, piece, at, height)
    };
    (at, height.max(land.height_at(at) as i32) as i16)
}

/// A piece sliding about. On the ground it bounces if it came down fast,
/// and the ground pushes it downhill (`0x4ebc20`) and slows it, harder
/// where the cell is not land all over; in the air it is pulled down, and slowed by 2. Then it
/// moves, is backed out of any building it has come into, turning back
/// (`0x4e9be0`), and stops sliding where it may stand once it slides no
/// faster than its pace and a quarter (`0x4e9160`).
fn slide(land: &Land, piece: &mut Piece, at: WorldPos, height: i32) -> (WorldPos, i32) {
    let mut velocity = piece.velocity;
    if height <= land.height_at(at) as i32 {
        if piece.airborne && velocity[1] < -BOUNCING {
            velocity[1] = -velocity[1] >> 2;
        }
        piece.airborne = false;
        let (down_x, down_z) = motion::downhill(land, at);
        velocity[0] += down_x;
        velocity[2] += down_z;
        let (cx, cz) = at.cell();
        let friction = if land.is_all_land(cx as i32, cz as i32) {
            FRICTION
        } else {
            SHORE_FRICTION
        };
        velocity[0] = motion::slowed(velocity[0], friction);
        velocity[2] = motion::slowed(velocity[2], friction);
    } else {
        piece.airborne = true;
        velocity[1] -= PULL_DOWN;
        velocity[0] = motion::slowed(velocity[0], DRAG);
        velocity[2] = motion::slowed(velocity[2], DRAG);
    }
    velocity = [
        velocity[0].clamp(-LONGEST_STEP, LONGEST_STEP),
        velocity[1].clamp(-FASTEST_FALL, FASTEST_FALL),
        velocity[2].clamp(-LONGEST_STEP, LONGEST_STEP),
    ];
    let mut at = at.offset(velocity[0], velocity[2]);
    let height = height + velocity[1];
    motion::back_out_of(land, &mut at, &mut velocity, true);
    let [along_x, _, along_z] = velocity;
    if !piece.airborne
        && !land.is_too_steep(at, Pass::NONE)
        && along_x * along_x + along_z * along_z <= PACE * PACE + PACE / 4
    {
        piece.sliding = false;
    }
    piece.velocity = velocity;
    (at, height)
}

/// A piece sent the way it flies: its step along the land is worked out
/// anew from that way and its speed, less 2; it keeps its rise, less the
/// pull down; and once it is down it neither rises nor falls.
fn sent(land: &Land, piece: &mut Piece, at: WorldPos, height: i32) -> (WorldPos, i32) {
    let mut velocity = [0, piece.velocity[1], 0];
    let speed = piece.speed as i32;
    if speed >= 0 {
        if speed != 0 {
            let (yaw, pitch) = (piece.yaw as i32, piece.pitch as i32);
            velocity[1] += (cosine(pitch) * (speed >> 1)) >> 16;
            let along = (sine(pitch) * speed) >> 16;
            if along != 0 {
                velocity[0] = (sine(yaw) * along) >> 16;
                velocity[2] = (cosine(yaw) * along) >> 16;
            }
        }
        velocity[1] -= PULL_DOWN;
        let slowed = |along: i32| {
            if along.abs() < DRAG {
                0
            } else if along >= 1 {
                along - DRAG
            } else {
                along + DRAG
            }
        };
        velocity = [
            slowed(velocity[0]).clamp(-LONGEST_STEP, LONGEST_STEP),
            velocity[1].clamp(-FASTEST_FALL, FASTEST_FALL),
            slowed(velocity[2]).clamp(-LONGEST_STEP, LONGEST_STEP),
        ];
    }
    let at = at.offset(velocity[0], velocity[2]);
    let height = height + velocity[1];
    piece.airborne = true;
    let ground = land.height_at(at) as i32;
    if height <= ground {
        piece.airborne = false;
        velocity[1] = 0;
    }
    piece.velocity = velocity;
    (at, height)
}
