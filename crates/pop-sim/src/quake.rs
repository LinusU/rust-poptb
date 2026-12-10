//! Earthquake (effect model 26, state 15; set up at `0x50d910`, turn at
//! `0x50d9a0`), the cracks it leaves (model 40, state 38; set up at
//! `0x5134c0`, turn at `0x513570`) and the vents that open at their ends
//! (model 34, state 33; set up at `0x512a00`, turn at `0x512a60`).

use pop_world::thing::effect;
use pop_world::{BuildingKind, Drift, Effect, Land, ThingClass, ThingId, Tribe, World, WorldPos};

use crate::effects::{scorch_within, shake_within};

/// How many turns an earthquake lasts, and on which of them it splits
/// the land.
const QUAKE_TURNS: i16 = 0x78;
const SPLITS_AT: i16 = 0x3c;
/// How far from it the land sinks, in units, and by how much at most.
const SINKS_WITHIN: i32 = 0x1000;
const SINKS_BY: i32 = 600;
/// How long the debris thrown up where the land sinks lasts.
const DEBRIS_LIFE: i16 = 4;
const DEBRIS_SPEED: i32 = 0x14;
/// How far round it the land is set up again, and jolted, as it splits.
const SPLIT_REACH: i32 = 10;
/// How hot a crack makes its cell, how fast it cools, and how hot it is
/// when it is gone; above `0x9f` it scorches what is in its cell.
const CRACK_HEAT: u8 = 0xc4;
const CRACK_COOLS_BY: u8 = 2;
const CRACK_GONE: u8 = 0x7f;
const CRACK_SCORCHES: u8 = 0x9f;
/// A vent's reach to start with, in cells, how long it heats (cut to an
/// eighth for one an earthquake opens), how much it may heat the land
/// all told, and how long it cools.
const VENT_REACH: i16 = 3;
const VENT_TURNS: i16 = 0xc0;
const VENT_MOST_HEAT: i32 = 0x20000;
const VENT_COOLING: i16 = 0x10;
/// How much a vent heats its own cell a turn and raises it; a hot cell
/// round it is hotter than `0xc4`, and from `0xa0` it scorches.
const VENT_HEATS_BY: u8 = 8;
/// How far round its own cell the land is set up again.
const VENT_OWN_REACH: i32 = 3;
const HOT: u8 = 0xc4;
const SCORCHING: u8 = 0xa0;
/// What the land round a cooling vent cools by a turn, while `0x80` or
/// hotter.
const VENT_COOLS_BY: u8 = 8;
const STILL_HOT: u8 = 0x80;
/// How long what a vent throws up lasts.
const THROWN_UP_LIFE: i16 = 8;

/// Makes an earthquake where the spell comes down (`0x50d910`): it lasts
/// 120 turns, notes its half cell (`0x72`) and draws which way it splits
/// the land (`0x74`, `& 3`).
pub fn make(world: &mut World, tribe: Tribe, at: WorldPos, height: i16) {
    let way = (world.random.next() & 3) as u8;
    let ground = world.land.height_at(at);
    let Some(thing) = world
        .things
        .make(ThingClass::Marker(7, effect::QUAKE), Some(tribe), at)
    else {
        return;
    };
    thing.height = height.max(ground);
    thing.effect = Some(Effect::Quake {
        turns: QUAKE_TURNS,
        way,
    });
}

/// The half cell a place is in, rounded down to a grid point.
fn half_cells(at: WorldPos) -> (u8, u8) {
    (((at.x >> 8) as u8) & 0xfe, ((at.z >> 8) as u8) & 0xfe)
}

/// The grid point of a half cell.
fn point((x, z): (u8, u8)) -> WorldPos {
    WorldPos::new(((x & 0xfe) as u16) << 8, ((z & 0xfe) as u16) << 8)
}

/// The cell of a half cell.
fn cell((x, z): (u8, u8)) -> (i32, i32) {
    ((x >> 1) as i32, (z >> 1) as i32)
}

/// How far apart two half cells are, in units, the short way round
/// (`0x450370`).
fn apart(a: (u8, u8), b: (u8, u8)) -> i32 {
    let short = |a: u8, b: u8| {
        let way = (b as i32 - a as i32).abs();
        if way >= 0x81 { 0x100 - way } else { way }
    };
    let (dx, dz) = (short(a.0, b.0) * 0x100, short(a.1, b.1) * 0x100);
    crate::fights::square_root((dx * dx + dz * dz) as u32) as i32
}

/// A turn of an earthquake (`0x50d9a0`). Its turns left go down; at 0 it
/// is removed. It rumbles (sound `0xad`, while it is not sounding; the
/// player's view shakes, most half way through: see
/// [`crate::effects::rumble`]). Every 32nd turn it shakes the buildings within eight cells.
/// With 60 turns left it splits the land, heard as it does (sound
/// `0x15`).
pub fn turn(world: &mut World, id: ThingId) {
    let Some(thing) = world.things.get_mut(id) else {
        return;
    };
    let Some(Effect::Quake { turns, way }) = thing.effect else {
        return;
    };
    let turns = turns - 1;
    if turns == 0 {
        world.things.remove(id);
        return;
    }
    thing.effect = Some(Effect::Quake { turns, way });
    let (at, tribe) = (half_cells(thing.pos), thing.tribe);
    let heard = thing.clone();
    crate::sounds::going_on(world, &heard, RUMBLING, 2);
    let by = crate::effects::rumble(turns, QUAKE_SHAKES_FOR, 0x100);
    crate::effects::shake_view(world, by);
    if turns & SHAKES_EVERY == 0 {
        shake_buildings(world, at, tribe);
    }
    if turns == SPLITS_AT {
        crate::sounds::at(world, heard.pos, SPLITTING);
        split(world, at, way, tribe);
    }
}

/// The sounds of an earthquake rumbling and splitting the land, and of a
/// vent.
const RUMBLING: u16 = 0xad;
const SPLITTING: u16 = 0x15;
const VENTING: u16 = 0xb5;
/// A vent's sound goes quiet with this many turns of cooling left.
const QUIET_AT: i16 = 8;

/// The turns over which an earthquake's shaking of the view rises and
/// falls.
const QUAKE_SHAKES_FOR: i32 = 0x78;

/// How often an earthquake shakes the buildings round it, less one.
const SHAKES_EVERY: i16 = 0x1f;
/// A building is shaken by a draw `& 0x7f` no greater than this.
const SHAKEN_BY: u32 = 0x13;

/// The buildings an earthquake shakes (in `0x50d9a0`): in the 16 by 16
/// cells from 8 before its own, row by row along x, each building but
/// the vault of knowledge draws, and at `& 0x7f` of 19 or less everyone
/// inside is put out and it is shaken (effect 14).
fn shake_buildings(world: &mut World, (x, z): (u8, u8), tribe: Option<Tribe>) {
    let (x0, z0) = (x.wrapping_sub(0x10), z.wrapping_sub(0x10));
    for row in 0..0x10u8 {
        let cz = z0.wrapping_add(2 * row) >> 1;
        for column in 0..0x10u8 {
            let cx = x0.wrapping_add(2 * column) >> 1;
            let there: Vec<ThingId> = world.things.in_cell(cx as usize, cz as usize).collect();
            for id in there {
                let Some(thing) = world.things.get(id) else {
                    continue;
                };
                let ThingClass::Building(kind) = thing.class else {
                    continue;
                };
                if kind == BuildingKind::VaultOfKnowledge || world.random.next() & 0x7f > SHAKEN_BY
                {
                    continue;
                }
                let at = thing.pos;
                crate::huts::put_everyone_out(world, id);
                crate::build::shake(world, tribe, at);
            }
        }
    }
}

/// The land splits (in `0x50d9a0`). Half of the square 20 grid points
/// across round the quake sinks: towards -z for way 0, +x for 1, +z for
/// 2, -x for 3. Each point of it within `0x1000` of the quake has debris
/// thrown up from it (model 3, for 4 turns) and sinks by 600 for each
/// `0x1000` it is nearer than that, rounded towards 0, kept within 0 and
/// `0x400`, and written straight into the height map.
///
/// Along the edge of that half, two grid points wide and ten long, a
/// crack opens at each point whose cell is not sea. A draw is then taken
/// for it, and if it is even and the cell is land all over, a vent opens
/// there too, at either end of the side away from the quake (for way 0
/// and 1) or of the side nearer it (for 2 and 3), for an eighth as long.
/// The cells of the crack are to cool once they have waited, and the
/// land round the quake is set up again at the end of the turn and
/// jolted.
fn split(world: &mut World, (x, z): (u8, u8), way: u8, tribe: Option<Tribe>) {
    let back = |at: u8, by: u8| at.wrapping_sub(by);
    let (mut x0, mut z0) = (x, z);
    let (columns, rows) = match way {
        0 => {
            (x0, z0) = (back(x, 20), back(z, 20));
            (20, 10)
        }
        2 => {
            x0 = back(x, 20);
            (20, 10)
        }
        3 => {
            (x0, z0) = (back(x, 20), back(z, 20));
            (10, 20)
        }
        _ => {
            z0 = back(z, 20);
            (10, 20)
        }
    };
    for row in 0..rows {
        for column in 0..columns {
            let at = (x0.wrapping_add(column * 2), z0.wrapping_add(row * 2));
            let far = apart((x, z), at);
            if far >= SINKS_WITHIN {
                continue;
            }
            let place = point(at);
            let ground = world.land.height_at(place);
            throw_debris(world, tribe, place, ground);
            let (gx, gz) = cell(at);
            let sinks = ((SINKS_WITHIN - far) * -SINKS_BY) / SINKS_WITHIN;
            let now = world.land.height(gx, gz) as i16;
            let next = (now.wrapping_add(sinks as i16) as i32).clamp(0, 0x400);
            world.land.write_height(gx, gz, next as u16);
        }
    }

    let ((cx0, cz0), (columns, rows)) = match way {
        0 => ((x0.wrapping_add(10), z0.wrapping_add(18)), (10, 2)),
        2 => ((x0.wrapping_add(10), z0.wrapping_sub(2)), (10, 2)),
        3 => ((x0.wrapping_add(18), z0.wrapping_add(10)), (2, 10)),
        _ => ((x0.wrapping_sub(2), z0.wrapping_add(10)), (2, 10)),
    };
    for row in 0..rows {
        for column in 0..columns {
            let at = (cx0.wrapping_add(column * 2), cz0.wrapping_add(row * 2));
            let (cx, cz) = cell(at);
            if world.land.is_sea(cx, cz) {
                continue;
            }
            let place = point(at);
            crack(world, tribe, place);
            let even = world.random.next() & 1 == 0;
            if !even || !world.land.is_all_land(cx, cz) {
                continue;
            }
            // The counts the original goes by run down from the number
            // of rows and of columns.
            let (row_left, column_left) = (rows - row, columns - column);
            let first_or_last = |left: u8, of: u8| left <= 1 || left > of - 1;
            let opens = match way {
                0 => row_left < rows && first_or_last(column_left, columns),
                1 => column_left < columns && first_or_last(row_left, rows),
                2 => row_left == rows && first_or_last(column_left, columns),
                _ => column_left == columns && first_or_last(row_left, rows),
            };
            if opens {
                vent(world, tribe, place, VENT_TURNS / 8);
            }
        }
    }
    world.land.cool_later((cx0, cz0), (columns, rows));
    let (gx, gz) = cell((x, z));
    world.land.set_up_later(gx, gz, SPLIT_REACH);
    shake_within(world, gx, gz, SPLIT_REACH);
}

/// Debris thrown up from the ground (model 3, set up at `0x50bf60`).
pub(crate) fn throw_debris(world: &mut World, tribe: Option<Tribe>, at: WorldPos, height: i16) {
    let Some(debris) = world
        .things
        .make(ThingClass::Marker(7, effect::DEBRIS), tribe, at)
    else {
        return;
    };
    debris.height = height;
    debris.effect = Some(Effect::Particle {
        yaw: 0,
        pitch: 0,
        speed: DEBRIS_SPEED,
        life: DEBRIS_LIFE,
        fading: false,
        drift: Drift::default(),
    });
}

/// Opens a crack (`0x5134c0`): on the ground, its cell's steepness held
/// at `0xc4`, and the land round it set up again at the end of the turn.
fn crack(world: &mut World, tribe: Option<Tribe>, at: WorldPos) {
    let ground = world.land.height_at(at);
    let (cx, cz) = cell(half_cells(at));
    let Some(crack) = world
        .things
        .make(ThingClass::Marker(7, effect::CRACK), tribe, at)
    else {
        return;
    };
    crack.height = ground;
    crack.effect = Some(Effect::Crack);
    world.land.hold_steepness(cx, cz, CRACK_HEAT);
    world.land.set_up_later(cx, cz, 1);
}

/// A turn of a crack (`0x513570`): its cell, while held, cools by 2; at
/// `0x7e` or below it is `0x7f`, and the crack is removed. The land round
/// it is set up again at the end of the turn. While it is hotter than
/// `0x9f` what is in its cell is scorched (`0x44f2f0` with flag 2).
pub fn crack_turn(world: &mut World, id: ThingId) {
    let Some(thing) = world.things.get(id) else {
        return;
    };
    let tribe = thing.tribe;
    let (cx, cz) = cell(half_cells(thing.pos));
    if world.land.is_held(cx, cz) {
        let mut heat = world.land.steepness(cx, cz).wrapping_sub(CRACK_COOLS_BY);
        if heat < CRACK_GONE {
            heat = CRACK_GONE;
            world.things.remove(id);
        }
        world.land.hold_steepness(cx, cz, heat);
    }
    world.land.set_up_later(cx, cz, 1);
    if world.land.steepness(cx, cz) > CRACK_SCORCHES {
        scorch_within(world, cx, cz, 0, tribe);
    }
}

/// Opens a vent as a volcano does, heating for its whole time.
pub(crate) fn open_vent(world: &mut World, tribe: Option<Tribe>, at: WorldPos) {
    vent(world, tribe, at, VENT_TURNS);
}

/// Opens a vent (`0x512a00`) on the ground: it reaches 3 cells round,
/// heats for so many turns and has heated nothing yet.
fn vent(world: &mut World, tribe: Option<Tribe>, at: WorldPos, turns: i16) {
    let ground = world.land.height_at(at);
    let Some(vent) = world
        .things
        .make(ThingClass::Marker(7, effect::VENT), tribe, at)
    else {
        return;
    };
    vent.height = ground;
    vent.effect = Some(Effect::Vent {
        cooling: false,
        turns,
        reach: VENT_REACH,
        heat: 0,
    });
}

/// Heats a cell, holding its steepness, and raises it.
fn heat(land: &mut Land, (cx, cz): (i32, i32), by: u8, raise: i16) {
    let heat = (land.steepness(cx, cz) as u32 + by as u32).min(0xff) as u8;
    land.hold_steepness(cx, cz, heat);
    let height = (land.height(cx, cz) as i16).wrapping_add(raise).min(0x400);
    land.write_height(cx, cz, height as u16);
}

/// A turn of a vent (`0x512a60`).
///
/// While it heats it is heard (sound `0xb5`, while it is not sounding),
/// and its sound goes quiet with [`QUIET_AT`] turns of cooling left.
/// While it heats, its turns go down; when they are gone, or it has
/// heated the land by more than `0x20000` all told, it cools instead,
/// from that turn on, for 16 turns. Its own cell is heated by 8 and
/// raised by 1, the land 3 round set up again at the end of the turn, and
/// it is jolted and scorched. Then of the cells within its reach (a square, as it was at
/// the start of the turn), each hotter than `0xc4`:
///
/// * draws; if `& 0x7f` is 0 it throws up a gust (model 43) or, if a
///   second draw is odd, model 64, in the middle of the cell, at the
///   ground's height, for 8 turns;
/// * if the cell is the lowest of the nine round it as it was last set up,
///   it is raised by 10 (and has heated the land 8 less);
/// * else it is lowered by 2 (8 less), and the lowest of those round it
///   is heated by `0x20` and raised by 4 (`0x18` more), and the vent
///   reaches at least as far as that cell, in cells (the further of
///   along x and along z, the short way round).
///
/// Each cell changed is held, and the land 2 round it set up again at
/// the end of the turn. A cell `0xa0` or hotter is jolted and scorched.
///
/// While it cools, each cell within its reach that is `0x80` or hotter
/// cools by 8, and the land 2 round it is set up again. When its turns
/// are gone its cells are to cool once they have waited, and it is
/// removed.
pub fn vent_turn(world: &mut World, id: ThingId) {
    let Some(thing) = world.things.get(id) else {
        return;
    };
    let Some(Effect::Vent {
        mut cooling,
        mut turns,
        mut reach,
        heat: mut given,
    }) = thing.effect
    else {
        return;
    };
    let (own, tribe) = (half_cells(thing.pos), thing.tribe);
    let put = |world: &mut World, cooling, turns, reach, given| {
        if let Some(thing) = world.things.get_mut(id) {
            thing.effect = Some(Effect::Vent {
                cooling,
                turns,
                reach,
                heat: given,
            });
        }
    };
    if cooling && turns == QUIET_AT {
        let heard = thing.clone();
        crate::sounds::stop(world, &heard, VENTING);
    } else if !cooling {
        let heard = thing.clone();
        crate::sounds::going_on(world, &heard, VENTING, 2);
    }
    if cooling {
        turns -= 1;
        if turns <= 0 {
            let r = reach as u8;
            let from = (own.0.wrapping_sub(r * 2), own.1.wrapping_sub(r * 2));
            world.land.cool_later(from, (r * 2 + 1, r * 2 + 1));
            world.things.remove(id);
            return;
        }
    } else {
        turns -= 1;
        if turns <= 0 || given > VENT_MOST_HEAT {
            cooling = true;
            turns = VENT_COOLING;
        }
    }
    put(world, cooling, turns, reach, given);
    let (ox, oz) = cell(own);
    let within = reach as i32;
    if cooling {
        for dz in -within..=within {
            for dx in -within..=within {
                let (cx, cz) = (ox + dx, oz + dz);
                let hot = world.land.steepness(cx, cz);
                if hot >= STILL_HOT {
                    // (Only a held cell is ever this hot.)
                    world.land.hold_steepness(cx, cz, hot - VENT_COOLS_BY);
                    world.land.set_up_later(cx, cz, 2);
                }
            }
        }
        return;
    }

    heat(&mut world.land, (ox, oz), VENT_HEATS_BY, 1);
    world.land.set_up_later(ox, oz, VENT_OWN_REACH);
    shake_within(world, ox, oz, 0);
    scorch_within(world, ox, oz, 0, tribe);
    for dz in -within..=within {
        for dx in -within..=within {
            let (cx, cz) = (ox + dx, oz + dz);
            if world.land.steepness(cx, cz) > HOT {
                if world.random.next() & 0x7f == 0 {
                    let middle = WorldPos::new(
                        ((cx as u16 & 0x7f) << 9) + 0x100,
                        ((cz as u16 & 0x7f) << 9) + 0x100,
                    );
                    let ground = world.land.height_at(middle);
                    let model = if world.random.next() & 1 != 0 {
                        effect::SHIMMER
                    } else {
                        effect::GUST
                    };
                    if let Some(made) =
                        world
                            .things
                            .make(ThingClass::Marker(7, model), tribe, middle)
                    {
                        made.height = ground;
                        made.effect = Some(Effect::Passing {
                            life: THROWN_UP_LIFE,
                        });
                    }
                }
                let lowest = world.land.lowest(cx, cz);
                if lowest == 0 {
                    heat(&mut world.land, (cx, cz), 0, 10);
                    given -= 8;
                    world.land.set_up_later(cx, cz, 2);
                } else {
                    let (wx, wz) = Land::lowest_way(lowest);
                    let (nx, nz) = (cx + wx, cz + wz);
                    heat(&mut world.land, (cx, cz), 0, -2);
                    given -= 8;
                    world.land.set_up_later(cx, cz, 2);
                    heat(&mut world.land, (nx, nz), 0x20, 4);
                    given += 0x18;
                    world.land.set_up_later(nx, nz, 2);
                    let short = |a: i32, b: i32| {
                        let way = (a - b).rem_euclid(128);
                        way.min(128 - way)
                    };
                    let far = short(nx, ox).max(short(nz, oz)) as i16;
                    reach = reach.max(far);
                }
            }
            if world.land.steepness(cx, cz) >= SCORCHING {
                shake_within(world, cx, cz, 0);
                scorch_within(world, cx, cz, 0, tribe);
            }
        }
    }
    put(world, cooling, turns, reach, given);
}
