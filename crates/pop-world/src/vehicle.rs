//! Boats and balloons: what a vehicle keeps of itself.

use crate::{ThingId, Tribe, VehicleKind};

/// The most a vehicle seats: a boat's five.
pub const MOST_SEATS: usize = 5;

/// What is known of a vehicle (type 4).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct Vehicle {
    /// What it is doing (`0x2c`): 1 standing empty or waiting, 3 going
    /// its way.
    pub state: u8,
    /// Who sits in it, by seat (`0x7a`).
    pub aboard: [Option<ThingId>; MOST_SEATS],
    /// How many have got in since it was last empty (`0x9e`).
    pub got_in: u8,
    /// Its flags (`0x92`), as the original keeps them; see
    /// [`flag`].
    pub flags: u32,
    /// How much it can take before it is wrecked (`0x98`).
    pub life: i16,
    /// Turns left before it sets off once someone has got in (`0x9a`).
    pub until_off: i16,
    /// The tribe of the last to get in (`0xa1`), at first the tribe it
    /// was made for.
    pub last_in: Option<Tribe>,
}

/// Flags of a vehicle (`0x92`), by who sets them.
pub mod flag {
    /// Set as someone gets in (`0x4657d0`).
    pub const GOT_IN: u32 = 0x2;
    /// Set by the hut that makes it, with [`NEW`].
    pub const FROM_HUT: u32 = 0x4;
    /// Set as it is set up (`0x463ba0`).
    pub const SET_UP: u32 = 0x80;
    /// Cleared as someone gets in.
    pub const EMPTY: u32 = 0x200;
    /// Set as it comes to rest, idle on the shore (`0x463370`).
    pub const AT_REST: u32 = 0x4000;
    /// Set by the hut that makes it.
    pub const NEW: u32 = 0x8000;
    /// Set as it is set up when it is made by a hut (`0x4631b0`).
    pub const MADE_BY_HUT: u32 = 0x20_0000;
}

/// Where each seat of a vehicle is (the table at `0x5a89e0`): to the
/// side, along it and above it.
pub fn seat(kind: VehicleKind, seat: usize) -> (i32, i32, i16) {
    const BOAT: [(i32, i32, i16); MOST_SEATS] = [
        (-40, -128, 48),
        (-40, -64, 48),
        (-40, -16, 48),
        (-40, 64, 48),
        (-40, 128, 48),
    ];
    match kind {
        VehicleKind::Boat => BOAT[seat % MOST_SEATS],
        VehicleKind::Balloon => [(0, -64, 60), (0, 64, 60)][seat % 2],
    }
}

/// How many a vehicle seats (`0x5a7940`).
pub fn seats(kind: VehicleKind) -> usize {
    match kind {
        VehicleKind::Boat => 5,
        VehicleKind::Balloon => 2,
    }
}
