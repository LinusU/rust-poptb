//! Boats and balloons: what a vehicle keeps of itself.

use crate::{ThingId, Tribe, VehicleKind, WorldPos};

/// The most a vehicle seats: a boat's five.
pub const MOST_SEATS: usize = 5;

/// What is known of a vehicle (type 4).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct Vehicle {
    /// What it is doing (`0x2c`): 1 standing empty or waiting, 3 going
    /// its way, 7 empty and adrift, 8 beached.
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
    /// How far it has bobbed as someone landed in it or left it
    /// (`0xa0`), from 1, or 0.
    pub bob: u8,
    /// The task of a computer player's that holds it (`0xa2`), its index
    /// and 1, or 0.
    pub task: u8,
    /// Turns it is still kept for a computer player that fetched someone
    /// home in it (`0xa3`), counting down each of its turns: not to be
    /// taken up or sent home meanwhile.
    pub kept: u8,
    /// The tribe of the last to get in or out (`0xa1`), at first the tribe it
    /// was made for.
    pub last_in: Option<Tribe>,
    /// The way it goes (`0x5d`); the way it faces is the thing's angle.
    pub heading: i32,
    /// How fast it goes (`0x5f`).
    pub speed: i16,
    /// How far it swings each turn to get round something in its way
    /// (`0x9c`), 0 when nothing is.
    pub swing: i16,
    /// How far it leans as it turns (`0x6e`), shown.
    pub lean: u16,
    /// How far it has tipped as it sinks (`0x6c`), shown.
    pub tipped: u16,
    /// Where it comes in to land (`0x57`), with [`flag::LANDING`].
    pub landing: WorldPos,
    /// Turns it holds back after nearly running into another vehicle
    /// (`0x9f`).
    pub holding_back: u8,
    /// Turns it has swung round something (`0xa4`).
    pub swung: u8,
    /// Turns before those aboard may ask the way again for having swung
    /// round something (`0xa6`).
    pub asked_lately: i16,
    /// How fast it is thrown along x, up and along z (`0x49`).
    pub velocity: [i16; 3],
    /// How far it turns round each turn as it is thrown (`0x61`).
    pub spin: i16,
    /// Empty and adrift (state 7), whether it is on its way to a place
    /// (`0x2d`).
    pub drifting: bool,
    /// Where it drifts to (`0x4f`).
    pub drift_to: WorldPos,
    /// It has just started drifting somewhere (bit `0x4000_0000` of
    /// `0x0c`).
    pub drifts_anew: bool,
    /// A wave has thrown it since its last turn (bit `0x2000` of `0x0c`).
    pub thrown: bool,
    /// The ground about it has moved since its last turn (bit 4 of
    /// `0x0c`).
    pub shaken: bool,
    /// A wave has thrown it anew (bit 8 of `0x14`): it starts spinning.
    pub thrown_anew: bool,
}

/// Flags of a vehicle (`0x92`), by who sets them.
pub mod flag {
    /// Coming in to land at [`super::Vehicle::landing`], the last place
    /// of the driver's route near.
    pub const LANDING: u32 = 0x1;
    /// Those aboard are to be put in their seats again; set as someone
    /// gets in (`0x4657d0`).
    pub const GOT_IN: u32 = 0x2;
    /// Set by the hut that makes it, with [`NEW`].
    pub const FROM_HUT: u32 = 0x4;
    /// Set as it is set up (`0x463ba0`).
    pub const SET_UP: u32 = 0x80;
    /// Coming in to land, in the cell it lands in already.
    pub const IN_LANDING_CELL: u32 = 0x100;
    /// Sent home by a computer player (kind `0x13`); cleared as someone
    /// gets in, or one aboard begins an order (`0x432df0`).
    pub const SENT: u32 = 0x200;
    /// Set as it stands still (`0x463370`), and every 64 turns after
    /// (`0x463cb0`): it looks whether it is beached or deserted.
    pub const LOOK_ROUND: u32 = 0x4000;
    /// Set by the hut that makes it, and as it bobs: it is to be set
    /// on the water again.
    pub const NEW: u32 = 0x8000;
    /// Thrown too low to leave the ground: it slides downhill.
    pub const THROWN_LOW: u32 = 0x4_0000;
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
