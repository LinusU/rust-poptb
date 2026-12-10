//! What the guard towers watch (`0x502090`): a tower with someone inside
//! watches the cells round it, as far as that one sees and further the
//! higher the tower stands.

use pop_world::{BuildingKind, PersonKind, Thing, ThingClass, Watch, World};

use crate::rings;

/// Marks again the cells every manned tower watches (`0x502090`, after
/// the census). The original does it only for the tribes one of whose
/// towers someone went into or out of, or that was pulled down
/// (`0x96eace`); every turn comes to the same, but for a tower's height
/// changing in between.
pub(crate) fn mark(world: &mut World) {
    let mut watch = std::mem::take(&mut world.watch);
    watch.by.fill(0);
    watch.spies.fill(0);
    watch.warriors.fill(0);
    for tower in world.things() {
        let (ThingClass::Building(BuildingKind::GuardTower), Some(tribe), Some(record)) =
            (tower.class, tower.tribe, tower.building)
        else {
            continue;
        };
        // Only the first place counts (`0x5a7378`, 1).
        let Some(inside) = record.inside[0].and_then(|id| world.things.get(id)) else {
            continue;
        };
        let ThingClass::Person(kind) = inside.class else {
            continue;
        };
        let reach = reach(world, tower, kind);
        if reach <= 0 {
            continue;
        }
        let bit = 1 << tribe.index();
        let spy = if kind == PersonKind::Spy { bit } else { 0 };
        let warrior = if kind == PersonKind::Warrior { bit } else { 0 };
        let (cx, cz) = tower.pos.cell();
        for (dx, dz) in rings::cells(0, reach as usize) {
            let cell = Watch::at((
                (cx as i32 + dx).rem_euclid(128) as usize,
                (cz as i32 + dz).rem_euclid(128) as usize,
            ));
            watch.by[cell] |= bit;
            watch.spies[cell] |= spy;
            watch.warriors[cell] |= warrior;
        }
    }
    world.watch = watch;
}

/// How many rings a tower watches with one of a kind inside (`0x40b450`):
/// the kind's own, and that much more for every 2048 of the tower's
/// height.
fn reach(world: &World, tower: &Thing, kind: PersonKind) -> i32 {
    let sees = world.rules.watches[kind as usize];
    let higher = tower.height as i32 * 64 * 50 / 100;
    sees + ((higher * sees) >> 16)
}
