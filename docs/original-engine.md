# The original engine

What we know about how the original executable works inside, and how we
know it. Everything here was observed with `pop-oracle`, which runs the
unmodified game in Drydock, or read from a disassembly. Addresses are for
`D3DPopTB.exe` of the GOG 1.02 release
(SHA-256 `815ba8a5…2eacd`, image base `0x400000`) and for no other build.

The file formats are documented by the readers in `pop-assets`; the
community's notes on them and on the names of the constants are on
<https://wiki.popre.net> (`Dat_Format`, `Header`, `Object_Data`, `Constant`).

## The oracle

```bash
export DRYDOCK=/path/to/drydock/target/release/drydock
cargo run -p pop-oracle -- check                 # every level: original vs. our loader at turn 0
cargo run -p pop-oracle -- record --level 4 --turns 200 --out level4.jsonl
cargo run -p pop-oracle -- record --dat my.dat --hdr my.hdr --commands orders.jsonl
```

The first run boots the game to the level-select screen of a new game
(about 15 s) and keeps a checkpoint in `target/oracle/`. Every later run
restores it, presses Return and stops at the turn loop, which takes about
a second. The game only offers level 1 there, so another level is run by
mounting its `.dat/.hdr/.ver/.inf` over those of level 1. Runs are
deterministic: the same level gives the same seed and the same turns.

`record` writes JSON lines: a header, then for each turn the turn number,
the random seed and every thing in use (decoded common fields plus the
whole record as hex).

A scenario is a level plus orders. `--dat` and `--hdr` run any pair of level
files; `Level::to_dat` and `LevelHeader::to_hdr` in `pop-assets` write them
(the original runs a rewritten level 2 exactly like the shipped one).
`--commands` gives orders by writing command packets, described below, so
nothing depends on the mouse or the camera.

Things to know when writing a scenario:

* Every level opens with the reincarnation sites being conjured. The
  shamans stand in state 10 until turn 53 and ignore orders before that.
* Level 1 opens message boxes that hold the shaman back until dismissed;
  the multiplayer maps (84 is small) have no script.
* A spell is only cast once it has charged.

Four of the multiplayer maps (100, 110, 131, 134) do not start this way;
not looked into.

## The turn loop

The loop at `0x4a593f` runs while the clock is past the next turn time
(`0x5cd92c`), then adds the turn length (`0x5cd930`, 83 ms: 12 turns a
second) to it. One pass:

| Address | What |
| --- | --- |
| `0x43e480` | Exchange the players' command packets for this turn; false if not all are in. Increments the game turn (`0x89d184`) at its end. |
| `0x43e890` | Act on the packets. |
| `0x47aac0`, `0x43e320`, `0x47ac30` | Not looked at. |
| `0x4b3920`, `0x461510`, `0x4a5d40`, `0x4ec6f0` | The world update, repeated `byte[0x895dac] + 1` times per pass. |

`pop-oracle` breaks on the call at `0x4a5946` and takes the world as it is
whenever the game turn has changed there.

### Command packets

The game is lockstep even alone: everything a player does reaches the
simulation as one 15-byte packet per player per turn. The packets of the
current turn are at `0x89d18c + 15 × player`; each player also has a ring
of 100 at `0x8979d3 + 0x5e2 × player`.

| Offset | Size | What |
| --- | --- | --- |
| 0 | 4 | Game turn |
| 4 | 4 | Argument |
| 8 | 4 | Argument |
| 12 | 1 | Command type |
| 13 | 1 | ? |
| 14 | 1 | Low byte of the random seed every 32 turns, otherwise 0: the multiplayer sync check |

`0x43e8e0(player, packet)` handles one packet. Types run from `0x0c` to
`0x86` through a jump table at `0x4422c0` (index bytes at `0x4423f0`), to
67 different handlers. Known so far:

| Type | Arguments | What |
| --- | --- | --- |
| `0x6e` | `a` = spell model + `0x80`, `b` = `z << 16 \| x` | Cast a spell at a world position. Seen from a click with Blast (`a` = `0x82`), and injected: the shaman walks into range (state 38), then a `Spell` thing appears on the target's cell centre, followed by its effects. |

`pop-oracle` gives an order by overwriting bytes 4 to 13 of the player's
packet at `0x4a594b`, between the exchange and the handler, on a pass where
the exchange returned true.

### Random numbers

One 32-bit seed at `0x89d178`. The generator is inlined at each of its
roughly 300 uses:

```
seed = (seed * 9377 + 9439).rotate_right(13)
```

and the caller then masks or scales the new seed. The seed does not change
on turns where nothing asks for a number.

## Things

2000 records of 179 (`0xb3`) bytes at `0x8e0428`; slot 0 is never used.
Slots are handed out downwards from three ranges: up to 639 for things that
stay put (buildings, scenery), up to 1839 for the rest, and above that
for what is probably not part of the synchronised state.

| Offset | Size | What |
| --- | --- | --- |
| `0x00` | 4 × 3 | Pointers to other things (neighbour lists) |
| `0x0c` | 4 × 3 | Flags |
| `0x20` | 2 | Slot of a linked thing (a vault's discovery marker) |
| `0x24` | 2 | Own slot |
| `0x26` | 2 | Facing, 2048 to a turn; equals the level file's angle |
| `0x2a` | 1 | Type, as in level files |
| `0x2b` | 1 | Model |
| `0x2c` | 1 | State |
| `0x2f` | 1 | Owner, -1 for none |
| `0x3d` | 2 × 3 | Position: x, z, height |
| `0x6c` | 2 × 2 | People: probably life and its maximum |
| `0x7b` | 2 × 2 | Buildings: the position from the level file |

The rest differs by type and is not understood yet.

Per-tribe records are 3173 (`0xc65`) bytes each; tribe 0's copy of its
shaman's position is at `0x89dad9`. Their start and layout are still to be
found.

## Loading a level

Checked by `pop-oracle check` on every level that starts:

* People, scenery, creatures, triggers and discoveries start exactly where
  the level file puts them, with the file's type, model and owner. The
  file's positions are already cell centres.
* Buildings and their add-ons (`General` model 9) are moved on load to fit
  their footprint, by an offset that depends on model and angle. Level 1's
  small huts: file `0400,ce00` at angle 1024 becomes `0514,cf10`, and
  `fc00,d600` at angle 0 becomes `fcec,d6f2`. The rule is still to be
  worked out; it is what the viewer needs to place buildings exactly.
* A vault of knowledge gets a discovery marker (`General` model 10).
* Level 10's `Effect` 89 ("Atlantis set") sinks its island before turn 0
  and the 40 things standing on it are gone.
* Boats placed in the file (levels 5 and 22) are not where the file says.
