//! Triggers (type 6, model 6): what keeps the things linked to them out
//! of the world until enough people of a tribe come to it.

use crate::{ThingId, Tribe};

/// Its flags (`0x6d`).
pub const ARMED: u8 = 1;
pub const SET_OFF: u8 = 2;
pub const WAITED_LONGER: u8 = 4;
pub const COUNTING: u8 = 8;
/// Linked to a discovery with 1 at `0x80`.
pub const TO_DISCOVERY_1: u8 = 0x10;
/// Linked to a discovery with 3 at `0x80`.
pub const TO_DISCOVERY_3: u8 = 0x20;
pub const TOLD: u8 = 0x40;

/// What sets it off (`0x68`): people of a tribe near it (with a stone
/// head, worshipping it), so many turns, the script, a shaman near it,
/// the player's shaman at its head, and a shaman near it again.
pub const PEOPLE_NEAR: u8 = 0;
pub const TURNS: u8 = 1;
pub const SCRIPT: u8 = 2;
pub const SHAMAN_NEAR: u8 = 3;
pub const PLAYER_SHAMAN: u8 = 4;
pub const SHAMAN_NEAR_TOO: u8 = 5;

/// How many things a trigger is linked to.
pub const LINKS: usize = 10;

/// What is known of a trigger. It takes its turns in state 5.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct Trigger {
    /// What sets it off (`0x68`): 0 people near it (worshipping a stone
    /// head in its cell, if there is one), 1 a number of turns, 2 a
    /// script's say, 3 and 5 a shaman near it, 4 the player's shaman
    /// at the head.
    pub kind: u8,
    /// How many cells about its own it counts people in (`0x69`).
    pub rings: u8,
    /// Set off, it goes off only at a draw of one in so many (`0x6a`),
    /// with 0 always.
    pub chance: u8,
    /// How many more times it may go off (`0x6b`); at 0 it is gone.
    pub times: u8,
    /// Its flags (`0x6d`): 1 armed, 2 set off by a script, 4 waited
    /// longer once, 8 counting people, `0x10` and `0x20` what it is
    /// linked to (see [`crate::thing::Head`]), `0x40` its people were
    /// told of.
    pub flags: u8,
    /// Its stone head is to be shown anew (`0x6e`): 1, or 2 as the level
    /// is loaded.
    pub show_head: u8,
    /// Turns left to count two tribes near it as one (`0x6f`).
    pub contested: u8,
    /// What it makes takes the tribe of those who set it off (`0x71`).
    pub for_setter: bool,
    /// The things it makes again when it goes off (`0x72`), put away out
    /// of the world.
    pub links: [Option<ThingId>; LINKS],
    /// How many of each tribe it counted last (`0x86`).
    pub counts: [i16; 4],
    /// The most people it counts (`0x8e`), and for kind 1 how many
    /// turns it waits.
    pub most: i16,
    /// Turns left before it is armed again (`0x90`).
    pub until_armed: i16,
    /// Its stone head (`0x92`).
    pub head: Option<ThingId>,
    /// Turns it waits to be armed again after going off, less one
    /// (`0x94`).
    pub rest: i16,
    /// How far it has come towards going off (`0x96`).
    pub tally: i32,
    /// How far it has to come, times the most people squared (`0x9a`).
    pub needed: i32,
    /// Turns left before it goes off, once set off (`0x9e`).
    pub until_off: i16,
    /// The tribe it counted most of (`0xa0`).
    pub top: Option<Tribe>,
    /// A quarter of it is added to `needed` the first time it is armed
    /// again (`0xa2`).
    pub more_needed: i16,
}
