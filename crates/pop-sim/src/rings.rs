//! The cells round a cell, ring by ring.
//!
//! Much of what the original does "near" a place goes through the cells
//! round it in this order: the cell itself, then the ring of cells one
//! away, then two, and so on, each ring clockwise from the cell straight
//! along z. Where the first thing found is taken, the order decides which.
//!
//! The original comes to the first cell of a ring once more when it has
//! gone round it, in every ring but the last it was asked for. That
//! matters where what is found is counted.

use std::sync::LazyLock;

/// How many rings there are; the furthest is one less than this away.
const RINGS: usize = 32;

/// The cells of each ring, as steps along x and z from the middle one.
///
/// A cell is in the ring of the whole number of cells it is away, and
/// within a ring they go by direction, clockwise from straight along z.
static RING: LazyLock<Vec<Vec<(i32, i32)>>> = LazyLock::new(|| {
    (0..RINGS as i32)
        .map(|ring| {
            let reach = ring + 1;
            let mut cells: Vec<(i32, i32)> = (-reach..=reach)
                .flat_map(|dx| (-reach..=reach).map(move |dz| (dx, dz)))
                .filter(|&(dx, dz)| (dx * dx + dz * dz).isqrt() == ring)
                .collect();
            // The first half turn is everything towards +x, starting
            // from +z; within a half turn the sign of the cross product
            // tells which of two directions comes first.
            let second_half = |(dx, dz): (i32, i32)| !(dx > 0 || (dx == 0 && dz > 0));
            cells.sort_by(|&a, &b| {
                second_half(a)
                    .cmp(&second_half(b))
                    .then((b.1 * a.0 - b.0 * a.1).cmp(&0))
            });
            cells
        })
        .collect()
});

/// The steps to the cells of rings `first..=last`, in the order the
/// original goes through them.
pub fn cells(first: usize, last: usize) -> impl Iterator<Item = (i32, i32)> {
    let last = last.min(RINGS - 1);
    (first..=last).flat_map(move |ring| {
        let again = if ring < last { 1 } else { 0 };
        let ring = &RING[ring];
        ring.iter().chain(&ring[..again]).copied()
    })
}

/// The same cells, but each ring begun at the cell that lies in a
/// direction from the middle and gone round once from there. This is how
/// someone looks for the nearest of something starting with what is in
/// front of it.
pub fn cells_from(heading: i32, first: usize, last: usize) -> impl Iterator<Item = (i32, i32)> {
    let heading = (heading & (pop_world::FULL_TURN - 1)) as usize;
    let last = last.min(RINGS - 1);
    (first..=last).flat_map(move |ring| {
        let again = if ring < last { 1 } else { 0 };
        let ring = &RING[ring];
        let start = (ring.len() * heading) >> 11;
        ring[start..]
            .iter()
            .chain(&ring[..start])
            .chain(&ring[start..start + again])
            .copied()
    })
}

/// The step to a cell of the square rings round a cell (`0x49c890`),
/// counted from 0 at the cell one before along x and one after along z,
/// going on along x round the ring one away, and so on out. The cell
/// itself is not among them.
pub fn square(index: u32) -> (i32, i32) {
    square_turned(index, 0)
}

/// The same, turned by quarters (`0x49c890`'s third number): 1 takes the
/// step (x, z) to (z, -x), 2 to (-x, -z), 3 to (-z, x); anything else
/// leaves it.
pub fn square_turned(index: u32, quarters: u8) -> (i32, i32) {
    let mut ring = 1;
    while (ring + 1) * ring * 4 <= index {
        ring += 1;
    }
    let (mut x, mut z) = (-(ring as i32), ring as i32);
    for step in 0..index - (ring - 1) * ring * 4 {
        if step < ring * 2 {
            x += 1;
        } else if step < ring * 4 {
            z -= 1;
        } else if step < ring * 6 {
            x -= 1;
        } else if step < ring * 8 {
            z += 1;
        }
    }
    match quarters {
        1 => (z, -x),
        2 => (-x, -z),
        3 => (-z, x),
        _ => (x, z),
    }
}
