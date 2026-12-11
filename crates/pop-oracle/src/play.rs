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
use pop_world::{BuildingShapes, Rules, ThingId, Tribe, World, WorldPos};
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
