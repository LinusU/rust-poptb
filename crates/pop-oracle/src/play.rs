//! Plays a scenario in our simulation next to a recording of the original.
//!
//! Unlike `steps`, nothing is taken from the recording along the way, so
//! this shows how far our whole game has got: it starts from the level
//! file, is given the same orders, and is compared turn by turn.

use std::io::{BufRead, BufReader};
use std::path::Path;

use pop_assets::level::Level;
use pop_assets::object3d::ModelBank;
use pop_assets::{Constants, GameDir};
use pop_sim::Command;
use pop_world::{BuildingShapes, Rules, ThingClass, ThingId, Tribe, World, WorldPos};
use serde_json::Value;

use crate::AnyResult;

/// Where a thing of the recording is: its type, x and z.
fn recorded(row: &Value, slot: u64) -> Option<(u8, u16, u16)> {
    let thing = row["things"]
        .as_array()?
        .iter()
        .find(|thing| thing["slot"].as_u64() == Some(slot))?;
    Some((
        thing["type"].as_u64()? as u8,
        thing["x"].as_u64()? as u16,
        thing["z"].as_u64()? as u16,
    ))
}

pub fn play(
    game: &GameDir,
    recording: &Path,
    commands: &[crate::Command],
    follow: Option<u32>,
) -> AnyResult<()> {
    let mut lines = BufReader::new(std::fs::File::open(recording)?).lines();
    let header: Value = serde_json::from_str(&lines.next().ok_or("empty recording")??)?;
    let number = u16::try_from(
        header["level"]
            .as_u64()
            .ok_or("recording without a level")?,
    )?;
    let level = Level::load(game, number)?;
    let exe = pop_assets::executable::Executable::load(game)?;
    let mut constants = Constants::load(game)?;
    constants.fill_in(&exe);
    let mut rules = Rules::from_constants(&constants);
    rules.take_models(&ModelBank::load_for_level(game, level.header.object_bank)?);
    rules.take_executable(&exe);
    rules.take_animations(&pop_assets::anim::Animations::load(game)?);
    let mut world = crate::open_level(&level, &BuildingShapes::load(game)?, rules, &header);
    crate::use_script(&mut world, &header)?;
    pop_sim::begin(&mut world);
    // As the original's load does once the level has begun.
    if header["opening"] == true {
        pop_sim::opening::begin(&mut world);
    }

    let mut before: Option<Value> = None;
    let mut mirrored = Vec::new();
    for line in lines {
        let row: Value = serde_json::from_str(&line?)?;
        let turn = row["turn"].as_u64().ok_or("row without a turn")?;
        // Where the icon of a spell found flies is the screen's: once at
        // the panel, the spell is given the next turn.
        if let Some(before) = &before {
            for (slot, after) in raw_things(&row)? {
                let was = raw_things(before)?.into_iter().find(|(at, _)| *at == slot);
                if was.is_some_and(|(_, was)| crate::turns::revealed(&was, &after)) {
                    pop_sim::discoveries::reveal(&mut world, ThingId(slot));
                }
            }
        }
        // What the original's drawing made since the turn before.
        if let Some(before) = &before {
            let mut made = drawn(before, &row)?;
            // Dust has no age to tell its order by: each takes the next
            // free slot of what is only shown.
            made.sort_by_key(|&(_, _, slot)| world.things.shown_wait(slot));
            for (model, at, _) in made {
                pop_sim::effects::drawn(&mut world, model, at);
            }
        }
        // What the original shows that its rules do not make.
        mirror(&mut world, &row, &mut mirrored)?;
        // The pieces an angel's figure broke into in the turn before.
        if let Some(before) = &before {
            pose_pieces(&mut world, before, &row)?;
        }
        // The row is the original before this turn, as our world is now.
        let ours = world.things().count();
        let theirs = row["things"].as_array().map_or(0, Vec::len);
        let same = world
            .things()
            .filter(|thing| {
                recorded(&row, thing.id.0 as u64)
                    == Some((thing.class.type_number(), thing.pos.x, thing.pos.z))
            })
            .count();
        let seed = row["seed"].as_u64() == Some(world.random.seed as u64);
        let mut report = format!(
            "turn {turn:4}  things ours {ours} original {theirs}, in the same place {same}  seed {}",
            if seed { "same" } else { "differs" }
        );
        match crate::turns::routes_of(&row)? {
            Some(theirs) if crate::turns::routes_agree(&world.routes, &theirs) => {
                report += "  routes same";
            }
            Some(_) => report += "  routes differ",
            None => {}
        }
        // Each tribe's mana: what is shared out and what each spell has.
        if let Some(apart) = mana_apart(&world, &row)? {
            match apart {
                None => report += "  mana same",
                Some((tribe, ours, theirs)) => {
                    report +=
                        &format!("  mana differs (tribe {tribe}: ours {ours} original {theirs})")
                }
            }
        }
        // The land, on the turns the recording has it.
        if let (Some(heights), Some(folds)) = (
            row["land"]["heights"].as_str(),
            row["land"]["folds"].as_str(),
        ) {
            let heights = crate::drydock::decode_hex(heights)?;
            let apart = world
                .land
                .heights()
                .iter()
                .zip(heights.chunks_exact(2))
                .filter(|(ours, theirs)| **ours != u16::from_le_bytes([theirs[0], theirs[1]]))
                .count();
            let folds = crate::drydock::decode_hex(folds)?;
            let folded = folds
                .iter()
                .enumerate()
                .filter(|&(cell, &fold)| {
                    world.land.fold((cell % 128) as i32, (cell / 128) as i32) != (fold != 0)
                })
                .count();
            if apart != 0 || folded != 0 {
                report += &format!("  land differs at {apart} points, {folded} folds");
                // The first of them: where, ours, the original's.
                let first = world
                    .land
                    .heights()
                    .iter()
                    .zip(heights.chunks_exact(2))
                    .enumerate()
                    .map(|(at, (ours, theirs))| {
                        (at, *ours, u16::from_le_bytes([theirs[0], theirs[1]]))
                    })
                    .find(|&(_, ours, theirs)| ours != theirs);
                if let Some((at, ours, theirs)) = first {
                    report += &format!(
                        " (point {},{}: ours {ours} original {theirs})",
                        at % 128,
                        at / 128
                    );
                } else if let Some(cell) = folds.iter().enumerate().position(|(cell, &fold)| {
                    world.land.fold((cell % 128) as i32, (cell / 128) as i32) != (fold != 0)
                }) {
                    report += &format!(" (cell {},{})", cell % 128, cell / 128);
                }
            }
        }
        // The first few that are somewhere else.
        let astray: Vec<u32> = world
            .things()
            .filter(|thing| {
                recorded(&row, thing.id.0 as u64)
                    != Some((thing.class.type_number(), thing.pos.x, thing.pos.z))
            })
            .map(|thing| thing.id.0)
            .take(4)
            .collect();
        if !astray.is_empty() {
            report += &format!("  astray {astray:?}");
        }
        if let Some(slot) = follow {
            let ours = world
                .thing(ThingId(slot))
                .map(|thing| (thing.pos.x, thing.pos.z));
            let theirs = recorded(&row, slot as u64).map(|(_, x, z)| (x, z));
            report += &format!("  slot {slot}: ours {ours:?} original {theirs:?}");
        }
        println!("{report}");

        let now: Vec<Command> = commands
            .iter()
            .filter(|command| command.turn as u64 == turn)
            .filter_map(|command| {
                let tribe = *Tribe::ALL.get(command.player as usize)?;
                Command::from_packet(tribe, command.kind, command.a, command.b)
            })
            .collect();
        // Where the players look is not the game's doing, and those who
        // turn to their player go by it.
        for (tribe, raw) in world
            .tribes
            .iter_mut()
            .zip(row["tribes"].as_array().into_iter().flatten())
        {
            let raw = crate::drydock::decode_hex(raw.as_str().unwrap_or(""))?;
            let word = |at: usize| u16::from_le_bytes([raw[at], raw[at + 1]]);
            if raw.len() > 0x33 {
                tribe.view = WorldPos::new(word(0x24), word(0x26));
                tribe.view_angle = word(0x32) as i16 as i32;
            }
        }
        // Nor what the sounds have drawn by the time each thing takes its
        // turn.
        world.sound_seeds = row["turns_taken"]
            .as_array()
            .into_iter()
            .flatten()
            .filter_map(|entry| {
                let slot = entry.get(0)?.as_u64()?;
                let sound = entry.get(2)?.as_u64()?;
                Some((ThingId(slot as u32), sound as u32))
            })
            .collect();
        pop_sim::step(&mut world, &now);
        before = Some(row);
    }
    Ok(())
}

/// Gives our world what the original only shows and its rules do not
/// make, as a row has it, so that each takes its slot:
///
/// * the query markers (type 10, model 3), one of which the interface
///   makes for what is under the mouse, moves and takes away;
/// * the puffs of smoke (type 7, model `0x4b`) a full hut's chimney lets
///   out, as the sounds' seed has it: those that no building has at
///   `0x92` as its smoke.
///
/// `mirrored` holds those given before, with their classes.
fn mirror(
    world: &mut World,
    row: &Value,
    mirrored: &mut Vec<(ThingId, ThingClass)>,
) -> AnyResult<()> {
    let things = || row["things"].as_array().into_iter().flatten();
    let mut smoking = Vec::new();
    for thing in things().filter(|thing| thing["type"] == 2) {
        let raw = crate::drydock::decode_hex(thing["raw"].as_str().unwrap_or(""))?;
        if raw.len() > 0x93 {
            smoking.push(u16::from_le_bytes([raw[0x92], raw[0x93]]) as u32);
        }
    }
    let theirs: Vec<(ThingId, ThingClass, WorldPos)> = things()
        .filter_map(|thing| {
            let at = |key: &str| thing[key].as_u64().map(|at| at as u16);
            let slot = thing["slot"].as_u64()? as u32;
            let class = match (thing["type"].as_u64()?, thing["model"].as_u64()?) {
                (10, 3) => ThingClass::Marker(10, 3),
                (7, 0x4b) if !smoking.contains(&slot) => ThingClass::Marker(7, 0x4b),
                _ => return None,
            };
            Some((ThingId(slot), class, WorldPos::new(at("x")?, at("z")?)))
        })
        .collect();
    mirrored.retain(|&(id, class)| {
        let there = theirs.iter().any(|one| (one.0, one.1) == (id, class));
        if !there && world.thing(id).is_some_and(|thing| thing.class == class) {
            world.things.remove(id);
        }
        there
    });
    for (id, class, at) in theirs {
        if world.thing(id).is_none() {
            world.things.make_shown(class, None, at);
            mirrored.push((id, class));
        }
        if let Some(thing) = world.things.get_mut(id) {
            if thing.class == class {
                thing.pos = at;
            }
        }
    }
    Ok(())
}

/// Has the pieces an angel of death's figure broke into fly as the
/// original's do: they start from the pose the figure was last drawn in,
/// which goes by the frames drawn. They are those new in a row whose
/// angel has just come to its end (stage 8).
fn pose_pieces(world: &mut World, before: &Value, row: &Value) -> AnyResult<()> {
    let things = |row: &Value| -> AnyResult<Vec<(u32, Vec<u8>)>> {
        row["things"]
            .as_array()
            .into_iter()
            .flatten()
            .filter(|thing| {
                (thing["type"] == 1 && thing["model"] == 8)
                    || (thing["type"] == 10 && thing["model"] == 7)
            })
            .map(|thing| {
                let slot = thing["slot"].as_u64().ok_or("a thing without a slot")? as u32;
                let raw = crate::drydock::decode_hex(thing["raw"].as_str().unwrap_or(""))?;
                Ok((slot, raw))
            })
            .collect()
    };
    let (old, new) = (things(before)?, things(row)?);
    let ends = |&(slot, ref raw): &(u32, Vec<u8>)| {
        raw[0x2a] == 1
            && raw[0x2d] == 8
            && old.iter().any(|was| was.0 == slot && was.1[0x2d] != 8)
    };
    if !new.iter().any(ends) {
        return Ok(());
    }
    for (slot, raw) in &new {
        if raw[0x2a] != 10 || old.iter().any(|was| was.0 == *slot) {
            continue;
        }
        let Some(theirs) = crate::turns::thing_of(*slot, raw) else {
            continue;
        };
        if let Some(mut ours) = world.thing(ThingId(*slot)).cloned()
            && ours.class == theirs.class
        {
            ours.pos = theirs.pos;
            ours.height = theirs.height;
            ours.angle = theirs.angle;
            ours.piece = theirs.piece;
            world.things.put_back(ours);
        }
    }
    Ok(())
}

/// The splashes and dust the original's drawing made between two rows, in
/// the order it made them: effects of those models with flag `0x400` of
/// `0x14` and what the drawing puts at `0x3b`.
///
/// The age of a splash, a count of the effects made, tells the order. Dust
/// is only shown and has the same age as others made with it; each is
/// given with its slot, which is what tells.
fn drawn(before: &Value, after: &Value) -> AnyResult<Vec<(u8, WorldPos, u16)>> {
    // By model, what orders them, x and z, with the slot and how long
    // each has left.
    type Made = (u8, u32, u16, u16, u32, u16);
    let made = |row: &Value| -> AnyResult<Vec<Made>> {
        let mut made = Vec::new();
        for thing in row["things"].as_array().into_iter().flatten() {
            if thing["type"].as_u64() != Some(7) {
                continue;
            }
            let raw = crate::drydock::decode_hex(thing["raw"].as_str().unwrap_or(""))?;
            let slot = thing["slot"].as_u64().ok_or("a thing without a slot")? as u32;
            if raw.len() <= 0x6d || raw[0x15] & 4 == 0 {
                continue;
            }
            let order = match (raw[0x2b], raw[0x3b]) {
                (0x41, 0xe0) => raw[0x2e] as u32,
                (0x33, 0xe8) => slot,
                _ => continue,
            };
            let word = |at: usize| u16::from_le_bytes([raw[at], raw[at + 1]]);
            made.push((raw[0x2b], order, word(0x3d), word(0x3f), slot, word(0x6c)));
        }
        Ok(made)
    };
    // Those of the row before are still there: in the same slot at the
    // same place, with less time left.
    let old = made(before)?;
    let mut new = made(after)?;
    new.retain(|one| {
        !old.iter().any(|was| {
            (was.0, was.2, was.3, was.4) == (one.0, one.2, one.3, one.4) && was.5 >= one.5
        })
    });
    // The count of effects is a byte, which may go round among them.
    let ages = new.iter().filter(|one| one.0 == 0x41).map(|one| one.1);
    if ages.clone().max().unwrap_or(0) - ages.min().unwrap_or(0) > 128 {
        for one in new.iter_mut().filter(|one| one.0 == 0x41) {
            one.1 = (one.1 + 128) % 256;
        }
    }
    new.sort();
    Ok(new
        .into_iter()
        .map(|(model, _, x, z, slot, _)| (model, WorldPos::new(x, z), slot as u16))
        .collect())
}

/// The discoveries of a row, by slot, as the original kept them.
fn raw_things(row: &Value) -> AnyResult<Vec<(u32, Vec<u8>)>> {
    let mut found = Vec::new();
    for thing in row["things"].as_array().into_iter().flatten() {
        if thing["type"].as_u64() != Some(6) {
            continue;
        }
        let (Some(slot), Some(raw)) = (thing["slot"].as_u64(), thing["raw"].as_str()) else {
            continue;
        };
        let raw = crate::drydock::decode_hex(raw)?;
        if raw.len() > 0x7b && raw[0x2b] == 2 {
            found.push((slot as u32, raw));
        }
    }
    Ok(found)
}

/// The first tribe whose mana is not the recording's, with its mana and
/// the original's, if the recording has the tribes' spells.
#[allow(clippy::type_complexity)]
fn mana_apart(world: &World, row: &Value) -> AnyResult<Option<Option<(usize, i32, i32)>>> {
    let Some(spells) = row["spells"].as_array() else {
        return Ok(None);
    };
    let tribes = row["tribes"].as_array().into_iter().flatten();
    for (index, ((ours, raw), spells)) in world.tribes.iter().zip(tribes).zip(spells).enumerate() {
        let raw = crate::drydock::decode_hex(raw.as_str().unwrap_or(""))?;
        let spells = crate::drydock::decode_hex(spells.as_str().unwrap_or(""))?;
        let int = |at: usize| i32::from_le_bytes(raw[at..at + 4].try_into().unwrap());
        let same = ours.mana_pool == int(0x94d)
            && ours.mana_in == int(0x955)
            && ours.mana == int(0x959)
            && (0..ours.spell_mana.len())
                .all(|model| ours.spell_mana[model] == int(0x969 + 4 * model))
            && ours.charges[..] == spells[0x14..0x34];
        if !same {
            return Ok(Some(Some((
                index,
                ours.mana + ours.mana_pool,
                int(0x959) + int(0x94d),
            ))));
        }
    }
    Ok(Some(None))
}
