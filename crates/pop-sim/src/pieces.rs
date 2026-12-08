//! Pieces of a building (type 10, model 7, state 7): the faces of its
//! model that break off when it is shaken down a stage. Each flies off
//! the way it was sent, turning over as it goes, and where it comes down
//! raises debris and either bounces or is gone.

use pop_world::thing::unseen;
use pop_world::{Piece, Thing, ThingClass, ThingId, Tribe, World, WorldPos};

use crate::effects;
use crate::motion::{cosine, sine};

/// What the pieces move by: row 0 of the movement table, which no piece
/// sets (`0x30` is left 0).
const LONGEST_STEP: i32 = 192;
const FASTEST_FALL: i32 = 2048;
const PULL_DOWN: i32 = 32;
/// What a step along the land loses each turn.
const DRAG: i32 = 2;
/// How far from straight up a piece is sent: along the land.
const PITCH: i16 = 0x200;
/// A piece bounces only while it would rise at least this fast again.
const BOUNCES_FROM: i16 = 0x20;
/// How fast a piece broken off gently flies, and the bounce it has.
const GENTLE_SPEED: i16 = 0x20;
const GENTLE_BOUNCE: i16 = 0x18;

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
/// model, and set off at once. (A building turned from angle 0 turns
/// its model's points first: not ported.) A corner over a cell whose
/// ground has moved under the building is raised or lowered with the
/// ground there. Broken off `gently`, the pieces fly slower.
pub(crate) fn break_off(world: &mut World, thing: &Thing, breaking: Breaking, gently: bool) {
    let ThingClass::Building(kind) = thing.class else {
        return;
    };
    let (tribe, pos, height, look) = (thing.tribe, thing.pos, thing.height, thing.look);
    let progress = thing.building.map_or(0, |record| record.progress) as i8;
    let index = tribe.map_or(0, Tribe::index);
    let Some(model) = world.shapes.models.game_model(kind.model(index, look)) else {
        return;
    };
    let scale = model.scale as i32;
    // A point over a cell whose ground has moved under the building is
    // raised or lowered with the ground there.
    let points: Vec<[i32; 3]> = model
        .points
        .iter()
        .map(|point| {
            let [x, y, z] = point.map(|along| (along as i32 * scale) >> 8);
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
        let breaks = match breaking {
            Breaking::From(was) => breaks(face.flags2, was),
            Breaking::All => {
                progress > 3 || face.flags2 as u32 & (1 << (progress as u32 & 0x1f)) != 0
            }
        };
        if !breaks {
            continue;
        }
        let corners = face.corners.len() as i32;
        let mut middle = [0; 3];
        for corner in &face.corners {
            let point = points.get(corner.point as usize).copied().unwrap_or([0; 3]);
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
        make(world, tribe, at, height, face as u16, gently);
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
/// each turn (22 and up to 169 more). Made `gently`, it then flies at
/// [`GENTLE_SPEED`], draws how fast it rises again (64 and up to 31
/// more), bounces from [`GENTLE_BOUNCE`] and draws its turning again,
/// smaller (`0x407860`), before it is set off.
fn make(
    world: &mut World,
    tribe: Option<Tribe>,
    at: WorldPos,
    height: i16,
    face: u16,
    gently: bool,
) {
    let yaw = (world.random.next() & 0x7ff) as i16;
    let speed = ((world.random.next() & 0xff) + 0x40) as i16;
    let rise = ((world.random.next() & 0x7f) + 0x80) as i16;
    let spin = [0; 3].map(|_: i16| (world.random.next() % 0xaa) as i16 + 0x16);
    let Some(thing) = world
        .things
        .make(ThingClass::Marker(10, unseen::PIECE), tribe, at)
    else {
        return;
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
    });
    let id = thing.id;
    if gently {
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
}

/// A turn of a piece (`0x502660`): it flies (`0x4e7a80`) and turns over.
/// Come down on a cell of sea it is gone, and a splash is made there;
/// on land it raises debris and draws: on an even draw, if it would
/// rise fast enough, it bounces at half that, and otherwise it is gone.
pub fn turn(world: &mut World, id: ThingId) {
    let Some(thing) = world.things.get(id) else {
        return;
    };
    let Some(mut piece) = thing.piece else {
        return;
    };
    let (at, height) = fly(world, &mut piece, thing.pos, thing.height);
    let land = &world.land;
    let (cx, cz) = at.cell();
    let on_sea = land.is_sea(cx as i32, cz as i32);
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
    effects::landing_dust(world, tribe, at, height);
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

/// Moves a piece (`0x4e7a80`, by row 0): its step along the land is
/// worked out anew from the way it flies and its speed, less 2; it keeps
/// its rise, less the pull down; and once it is down it neither rises
/// nor falls.
fn fly(world: &World, piece: &mut Piece, at: WorldPos, height: i16) -> (WorldPos, i16) {
    let land = &world.land;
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
    let mut height = height as i32 + velocity[1];
    piece.airborne = true;
    let ground = land.height_at(at) as i32;
    if height <= ground {
        piece.airborne = false;
        velocity[1] = 0;
    }
    height = height.max(ground);
    piece.velocity = velocity;
    (at, height as i16)
}
