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
the random seed, the tribes' records, the orders in use, each computer
player's attributes and its script's own variables (`computers`), and
every thing in use (decoded common fields plus the whole record as hex). `turns_taken`
lists what the turn that starts from the row then did: each thing that
took its turn, in order, with the seed as it was when that began. With it
one thing's turn can be played on its own and compared. `pools` has what
decides the slot of a new thing: the free slots of each pool in the order
they will be given out (the first 400), the slots of things that have gone
with the turns each still waits, and the counts of things made.

`pop-oracle turns --recording FILE [--commands FILE] [--show N] [--slot N]`
is the main check of the simulation. For every recorded turn it puts our world
together as the original's was, gives each thing its turn through our
code with the seed the original's began from, and at the end of the turn
compares each thing with the next row, the things made with the
original's in the same slots, the seed after each thing with the seed
the next began from, and the land. It tallies by type, model and state,
so the table it prints is the list of what is ported and what is not.
What is compared is what our `Thing` holds; a field of the original's
that we do not keep is not checked. Given the scenario the recording was
made with, the players' commands are played too, each before the turn it
reached the original in, from the seed that turn began with: a command
changes people before any of them takes its turn, and the rows alone do
not say why.

`record --script TRIBE:FILE` writes a script of one's own over a computer
player's once the level is loaded, so that a command no campaign level
runs early can be tried. The recording's header keeps it, and `turns` and
`play` run it too.

A scenario is a level plus orders. `--dat` and `--hdr` run any pair of level
files; `Level::to_dat` and `LevelHeader::to_hdr` in `pop-assets` write them
(the original runs a rewritten level 2 exactly like the shipped one).
`--commands` gives orders by writing command packets, described below, so
nothing depends on the mouse or the camera. `crates/pop-oracle/scenarios/`
has a few that are known to work.

Things to know when writing a scenario:

* Every level opens with the reincarnation sites being conjured. The
  shamans stand in state 10 until turn 53 and ignore orders before that.
* Level 1 opens message boxes that hold the shaman back until dismissed.
  The multiplayer maps have a script for each computer player, but on
  map 84 it does nothing but set its variables to 0.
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

While byte `0x89bb81` is 2 or 3 a window is open over the game, and the
pass pauses the game (`0x4af640`: bit 1 of `0x89c661`, through
`0x479f00` with event 10) instead of updating the world; the game turn
still goes up. Such a window is opened (`0x4af440`) by a hint coming
due. Hints are raised through `0x499d90` with a bit of their own, which
goes into the mask at `0x89b739` once the hint is shown and keeps it
from being shown again. The first on map 84 is hint `0x25d`, raised by
the tribe's turn (`0x41a8fb`) from world turn 1440 (`0x89d188`) when the
player's tribe has mana enough; its window opens a few turns later.
`pop-oracle` sets every bit of the mask as the level starts, so that no
hint pauses a recording.

A level's script opens such a window too, to show a message (opcode
`0x94` of the script interpreter `0x48cc60`, through `0x430bd0` and the
list of messages at `0x4314c0`, unless bit `0x1000000` of `0x89c669` is
set, which the script itself sets and clears and which keeps back other
things of the script as well). Level 1 shows one on turn 76.
`pop-oracle` closes the window as each turn ends, as a player would at
once (`0x89bb81` to 0), and takes the pause off (bit 1 of `0x89c661`).

The messages are 32 records of `0x2d` bytes at `0x683b92`: a time left
in turns at `0x10`, its text's number at `0x12`, its kind at `0x20` and
bits at `0x21`, set from its kind's row (`0x59caf8`, `0x1c` a row, the
bits at `0x18`). The kinds' marks fall down the screen's side and stack.
Script opcodes change the record last made (`0x6841e7`): `0x97` its time
(`0x430f30`, for a kind with bit `0x80`), `0x98` to `0x9f` set one bit
each, from `0x200` (`0x48eb10`) to `0x20000` (`0x48ecd0`). A record with
bit `0x20000` opens its window of itself once its mark has come to rest
(`0x4314c0`). One whose time runs out is thrown away (bit 8). As its
window is shut (`0x431bb0`), one with bit `0x200` (`0x98`) and bit 1 of
its kind is thrown away too (`0x431c22`); of the script's messages only
those of `0x94`, kind 3 (flags `0xc1`), have that bit. Bit `0x200` also
changes how its window looks when it opens of itself. What the bits of
`0x99` to `0x9e` do has not been read (`0x99`'s `0x400` has the camera
taken to the message's place as it is shut); nothing in the simulation
reads any of them.

A box of help in a fly-by (`0xb9`: a half cell, 0 for a stone head or 1
for a building, from a time and over a time) is the fly-by's event of
type 5 (`0x449240`, `0x44d7f0`). Its text's number comes from
`0x4f0f90`: for a building, from its row at `0x5a722c` (`0x4c` a model),
the second number if another tribe's; for a head, by the trigger under
it (`0x379` of kind 3, `0x383` of kind 5, `0x382` or `0x381` by what it
is linked to, else `0x378`), or `0x37b` to `0x37d` by the head's `0x8b`.

The last of those, `0x4ec6f0`, is where the things take their turns. It
does nothing while bit 1 of `0x89c661` is set, the game being paused.
In order, as far as it has been read:

1. Counters, among them each tribe's count of searches for a way, which
   starts from 0 (see "Routes"), and a few functions not looked at; then
   each tribe's groups
   of people walking together take a turn (the list at `0x88d` of the
   tribe's record; see "Walking in a group"); then the lists at
   `0x89035c` and `0x890358`, not looked at.
2. Every thing in use whose state is not 0: its age (`0x2e`) goes up by
   one, then it is updated by its type (`0x4ed700`: people at `0x4d32b0`,
   buildings at `0x403280`, creatures at `0x446120`, vehicles at
   `0x463780`). The things in use are a list from `0x890324`, linked
   through the pointer at 4 of each, and a new thing goes to its head: so
   the newest is updated first, and one made during the pass waits for
   the next turn.
3. The list at `0x890360`, made anew as the turn before ended (its
   count, `0x4ecac0`), by type (`0x4eca7e`: buildings `0x403280`,
   effects `0x478ee0`, type 8 `0x4bbf30`, guard posts `0x5028b0`);
   `0x4ef7f0`; `0x4f0460`. In step 2 bit `0x40` of `0x89c669` is set,
   and a vault of knowledge's turn (`0x403280`) ends at once while it
   is: the vaults take theirs here, after all the others'.
4. The things that are only for show (list at `0x890330`), the same way.
5. The things that are gone (list at `0x890328`): see "Things".
6. A row of functions, the land's (`0x44df40`) among them, and the one
   that counts down the searches that found no way (`0x4ec390`).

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

`0x43e8e0(tribe, packet)` handles one packet. Types run from `0x0c` to
`0x86` through a jump table at `0x4422c0` (index bytes at `0x4423f0`), to
67 different handlers; a good third of the types do nothing.

No packet names the people it is for. Who is selected is part of the
simulation: bit 7 of byte `0x7a` of each person, changed by selection
packets, and an order goes to everyone of the tribe with that bit set.
A recording of a game is therefore the packets of every turn, selection
included.

Positions come in two forms. A *cell* is 16 bits, `x >> 8` in the low byte
and `z >> 8` in the high byte; handlers that want a map cell round each to
its centre, `((byte & 0xfe) + 1) << 8`. A *point* is `z << 16 | x`.

Checked in the original, by watching what its own interface sends or by
injecting the packet and watching the result:

| Type | Arguments | What |
| --- | --- | --- |
| `0x0e` | `a` = building model, orientation (0 to 3) in the next byte; `b` = cell | Place a building. Makes a `Shape` (model 1) on the cell centre and gives everyone selected order 6 for it. Refused (a reason bit is set at tribe `0x93d`) inside a reincarnation site and on unfit land. On map 84 six braves turn the shape into a small hut in 335 turns. |
| `0x11` | `b` = cell, in half cells | Give up the shape of a building laid out on that cell; see "Giving a shape up". |
| `0x1e` | | Deselect everyone. Sent by a right click. |
| `0x48` | `a` = 0 | Select all people but the shaman. |
| `0x57` | `a` = order kind, its thing in the high half; `b` = cell, flags from bit 16 up | Give the selected people one order, replacing what they were doing. A click on the ground sends kind 3 with `b` = `0x30000 \| cell`: walk there. The target is the middle of the 256-unit square, `byte << 8 \| 0x80`. Kind 8 with a building's slot sends them into it. Kind 19 with a half cell as for a walk sends them to fight about it, with reach 0. Without flag `0x20000` in `b` nobody is selected afterwards. |
| `0x6e` | `a` = spell model + `0x80`, `b` = point | Cast a spell. Seen from a click with Blast (`a` = `0x82`), and injected: the shaman walks into range (state 38), then a `Spell` thing appears on the target's cell centre, followed by its effects. Nothing happens while the spell has no charge. See "Casting". |
| `0x44` | | Cheat: every spell. Each spell whose sort (`0x0e` of its row of `0x3e` bytes from `0x5a8100`) is 1 is given to the player's tribe (`0x4c2c40`: its bit in the tribe's spells at `0x96070a`). Level 84 has not every spell, so the scenarios that need one it lacks send this first. |
| `0x76` | | Cheat: every spell fully charged (`0x41aeb0`). Each spell the tribe has (sort not 0, its bit in the tribe's spells) has its stored mana (`0x969 + 4 × model`) set to 0 and its charges to the most it can have (`0x4c2d50`, capped at 15 by `0x4c2b60`); the tribe's mana (`0x959`) is then the sum of what its spells store, so 0. A computer player's tribe (`0xc1f` = 1) instead has its mana (`0x94d`) set to the most there can be (`0x5aa408`). |
| `0x7a` | | Sent when a building is picked in the panel; restarts the count that lets several placements queue up. |
| `0x7b` | `b` = thing slot, `a` ≠ 0 to add to the selection | Select a thing. Sent by a click on a person. One not picked (and that may be, `0x4e3430`) is picked, all others let go first unless added; one in a vehicle is picked with everyone else aboard (`0x4458d0`). One picked already is let go when added, with everyone else aboard, and otherwise nothing changes. |
| `0x86` | `a` = type `<< 16 \|` model, `b` = point | Debug: make any thing there, owned by the sender. Handy for scenarios. A tree or a plant is set up (`0x4a67d0`) in the middle of its cell, owned by nobody, and full grown; a pile of wood (model 11) is laid down as a person lays one, with a log. A person is made as a hut makes one (`0x4ed8a0`), of the sender's tribe and facing angle 0. A building is made standing (see "A building made out of nothing"). Any other thing is made where the point is, on the ground, of the sender's tribe, and set up by its type (`0x4ed8a0`); an effect is set up as one a spell makes. `pop-sim` understands those and effects; a scenario can make the effect of a spell the level lacks this way. |

Read from the handler with Kuna but not tried yet:

| Type | What |
| --- | --- |
| `0x37`–`0x3e` | As `0x57`–`0x5e` but the selection stays, and the tribe's staged orders (`0x8bf`, 0x50 bytes, and `0x90f`) are not cleared as `0x436ff0` clears them for those (`walk-kept`). The eight types are the eight places in a person's queue of orders; the first replaces the queue. |
| `0x58`–`0x5e` | Append an order to the queue (`0x435cb0`): the type names the second to eighth place, but the order goes into each picked person's first empty place from the one it has reached on, round the end, or before the queue (`0x436d00` with -1) if none is empty. Then each is put in its default state, as for `0x57`, keeping its other orders. Ported for every order `0x57` is ported for (`walk-queued`, `l1-queued-enter`). |
| `0x2a`, `0x46`–`0x47`, `0x53`–`0x55`, `0x61`, `0x66`–`0x67`, `0x6d`, `0x71`–`0x72`, `0x77`, `0x79`, `0x7d`, `0x7f`–`0x81` | Other ways to select: toggle one, control groups (`0x46` stores, `0x47` recalls), by model, by what they are doing, the people in a building, a dragged box (`0x6d` replaces, `0x79` adds). |
| `0x2b`, `0x43`, `0x60` | Send people out of a building or vehicle. |
| `0x3f`, `0x7e` | Stop. |
| `0x40` | Set the building in slot `b` to be dismantled (`a` not 0), or keep it; see "Dismantling". |
| `0x62` | Selected people walk to cell `b`; others standing there step aside. |
| `0x82` | Selected people follow the shaman. |
| `0x4f`–`0x51`, `0x84` | Make a spell or its effects at a point without the shaman. |
| `0x56`, `0x74`, `0x75` | Choose which spells charge. |
| `0x49` | Ally with tribe `a`, or end it. |
| `0x0c`, `0x1c`, `0x1d`, `0x1f`, `0x20` | Pause, resign, a player dropping out. |
| `0x15` | Change the game speed (`0x895dac`) by `a`. |
| `0x1b`, `0x28`, `0x29`, `0x4a` | Restart, save, load, load level `a`. |
| `0x2c`, `0x31`, `0x44`, `0x45` | Cheats: reset the random seed to `0x23cece7`, mana, all spells, all buildings. |
| `0x83` | Armageddon. |

`pop-oracle` gives an order by overwriting bytes 4 to 13 of the player's
packet at `0x4a594b`, between the exchange and the handler, on a pass where
the exchange returned true.

### Orders

An order is a record of 10 bytes in a table of 800 at `0x938830`, shared
by everyone who was given it:

| Offset | Size | What |
| --- | --- | --- |
| 0 | 1 | Kind |
| 1 | 1 | Flags |
| 2 | 2 | How many people hold it |
| 6 | 2 × 2 | Parameters: a position (x, z), or a thing slot and a cell |

A person holds the slots of up to eight orders at `0x8b`, the place it has
reached in that queue at `0xa6` and the kind it is carrying out at `0xa7`.
The slot of an order at `0x9b`, when there is one, goes before the queue.

The people a player has picked have bit `0x80` set in the byte at `0x7a`.
When the player's order packet is acted on (`0x444f60`), before any thing
takes its turn, each of them is given the order, and each that is not
in state 25 or 29 (who goes on fighting with it, its orders as given:
blue's preacher 1748 in a melee in `atlantis-rise`, turn 125) forgets what
it knew of going round things and is put in its default state, 10, there
and then, with 0 for the state it came from. So the speed for the walk is
drawn at that moment, from the seed the turn begins with. They are told
one after another, the oldest first (see "The tribes' lists"). Before
any of them is told, each has the order it had taken away, which takes
one that walks in a group out of it with a draw for a speed: so those
draws all come before the draws for the new order
(`scenarios/walk-again.jsonl`). With
nothing left to do a person goes to state 17 and on to 19; see
"Followers".

A player's packet is one a turn, so only one person can be picked in a
turn: of several selection packets put in the same turn the last is all
that happens.

**Cancelled orders.** Early in each turn, before the groups and the
searches for wood (`0x436db0`, from `0x4ec6f0`), every order in use of a
kind with any of flags `0x246` at 6 of its row (building, kind 6, and
going into a building, kind 8; not walking) whose thing at 6 is no
longer in use is cancelled: bit 1 of its flags. Going into state 10 with
a cancelled order draws the speed as ever, sets slowing to a stop,
forgets what it knew of going round things and, the order not being
begun, sets the stage to 0 and just begun, the activity to 0 and new,
the count at `0xaa` to 0 and forgets the thing at work on. On its next
turn in state 10 the person takes a cancelled order for one done, and
rests where an order of that kind would have it rest (`0x432590`, by
flags at 6 of its row): with `0x100` (building, worshipping, praying,
going for a thing, getting out) where it was to anyway; with `0x20`
(walking, patrolling, laying wood, making the site, guarding, fighting,
attacking, finding) at the order's place (`0x4389c0`), or by the yard
of a building there (`0x432520`); else where it stands, or by the
building it stands in. One that stops trying for want of a way rests
so too: blue's 1722 in `atlantis-rise`, on turn 466, at the cell it was
sent to fight about.

Whenever an order is put in a person's queue (`0x436d00`) with none
before it, the first run of orders of kinds 11 and 25 in the queue from
its first place, empty places passed over (`0x43b010`), if it is longer
than one, becomes patrolling: each of kind 11 becomes kind 25 with the
corner of the half cell it was about as its position, and the person
is to drop what it is doing (flag `0x10` of `0x0c`). So a computer
player's people sent to guard about one marker and then another
patrol between the two.

There are 35 kinds, in a table at `0x5a7dc4` (22 bytes each) that says
which people may be given each and what its parameters mean. Seen so far:

| Kind | What |
| --- | --- |
| 3 | Walk to a position |
| 4 | Follow a thing (at 6; flags `0x40201a`, walked in groups); see "The order to follow a thing" |
| 6 | Build the shape in the first parameter (braves only) |
| 10 | Dismantle the building at 6 (braves only, no ghosts); see "Dismantling" |
| 9 | Lay down the wood carried at a position: begun as a walk (flags `0x420039`, walked in groups, resting in the cell of the place); on an even turn (`0x2e`), within `0x70` of where the person is going (`0x4f`, `0x51`) on both axes, it lays the wood down (`0x4d58c0`) and is done (case 6 of `0x432590`) |
| 22 (`0x16`) | Go into a vehicle (the thing at 6), told while it was in the half cell at 8; flags `0x4414014`: walked in groups, resting in the cell one ends in. See "Going into a vehicle" |
| 23 (`0x17`) | Get out of the vehicle one is in towards the middle of the cell given (flags `0x4000100`; the place is taken as the default does, `((x & 0xfe) + 1) * 0x100`), at once: done, it rests where it means to land. See "Getting out of a vehicle" |
| 16 (`0x10`) | Spies only (`0x20` the mask): disguise itself (`0x4de760`) as the tribe at byte 6 of the order, at once; done, it rests where it stands. See "A spy's disguise" |
| 18 (`0x12`) | Shaman only: make the tribe's reincarnation site at a position. Each shaman starts a level with one, for where she stands; see "The reincarnation site" |
| 25 (`0x19`) | Patrol: walk to a position, as kind 3 does, watching as a guard does (the byte before its row 1); there (case `0x16` of `0x432590`) the first thing of type 10, model 16, in the cell has its `0x70` cleared (none such is ported), and it rests as after a walk. Flag `0x8000` (bit `0x80` at 7 of its row): done, it is not let go, and the person goes on to the next order of the same kind in its queue (below) |
| 30 (`0x1e`) | Follow the shaman (the thing at 6); see "The order to follow the shaman" |
| 28 (`0x1c`) | Go for a thing (at 6): a person, the melee it is in, or a building (flags `0x4d00112`); see "The order to go for a thing" |
| 31 (`0x1f`) | A preacher's in a guard tower: preach from it; see "The order to preach" |

The flags of a kind (four bytes at 6 of its row) say among other things
where a person rests when the order is done: with `0x20` in the cell of
the order's place, without it in the cell the person is in, and with
`0x100`, which kind 6 has, where the order itself said (`0x432590`). Kinds 3 and
18 both have it. With `0x10` the order is one that people walk in
groups for (see "Walking in a group"); kind 3 has it and kind 18 does
not. How near counts as there (`0x43bb60`) goes by
the person's size, the byte at `0x2a` of its row in the people table:
32 times the size plus 56 on both axes, which is 440 for the followers
(size 12) and 216 for a shaman (size 5).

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
The slot is how everything else names a thing (a packet picking a person,
an order's parameter), so ours have to get the same ones.

A new thing (`0x4ed8a0`) takes the highest free slot of one of two pools:
1 to 639 or 640 to 1839. Slots 1840 to 1999 are a third pool with a maker
of its own, for things that are only shown. The low pool is for:

* types marked in a table at `0x5a6832` (3 bytes a type, bit 0 of the
  first): buildings and shapes;
* scenery whose model is marked `0x1000000` in the scenery table at
  `0x5a79c4` (24 bytes a model): wood piles;
* every other tree. Scenery marked `0x2000000` (models 1 to 6) counts up
  a byte, and goes low when the count is then odd, so the first tree of a
  level is low, the second high.

Everything else goes high. When more than 1100 high slots are in use,
scenery, effects, shots and spells go low instead while fewer than 593
low ones are.

The byte at `0x2e` is the thing's age, counted up by one on each of its
turns. A new thing starts it at the number of things of its type made
before it (a byte a type, wrapping; type 10 does not count), which
spreads what is done "every fourth turn" over the turns.

`Things::make` in `pop-world` follows this; `pop-oracle check` counts the
things that have the original's slot and age at turn 0, which is all of
them on the levels our loader gets right.

A thing that goes (`0x4edcf0`) leaves its cell's list and the list of
things in use, gets type 0, and waits in a list of its own with 3 in its
age byte. Each turn, after the things have had theirs, that byte is
counted down, and at 0 the slot goes back to its pool (`0x401b40`) as the
next to be given out. So a slot is free again at the end of the second
turn after the one its thing went on. `Things::remove` and
`Things::end_turn` do this. The opening of map 84 makes and removes
several thousand effects, and ours get the original's slots throughout.

The walk that gives the things in use their turns (`0x4ec8aa`) takes
the next in the list before each one's turn, and gives a turn to any
whose state byte is not 0, counting its age byte up first. So if a
thing's turn removes the very one after it, the walk goes on from that
one along the list of those that went, the latest first: each gets a
turn that does nothing (type 0) and an age byte one higher, so its slot
is kept back a turn longer, and the walk ends with that list. No other
thing in use has a turn that turn. One that went dormant has state byte
0: the walk passes over it, and its age byte stays. Hypnotise does it in
`cast-hypnotise`: the people it removes come after it in the list.

What is only shown (`0x4edbd0`) takes the first of a list of free slots
from 1840 to 1999 (`0x89032c`), the highest first. Its age is the count
of things of its type made, which it does not count up. It is listed
apart (`0x890330`), the newest first, and takes its turn after the other
things, in the same turn it was made in. When it goes, its slot is the
next to be given out at once. `Things::make_shown` does this.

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
| `0x2e` | 1 | Age: turns it has been through |
| `0x2f` | 1 | Owner, -1 for none |
| `0x3d` | 2 × 3 | Position: x, z, height |
| `0x6c` | 2 × 2 | People: the most life it can have, and its life |
| `0x7a` | 2 × 2 | Buildings: the position from the level file |
| `0x7a` | 1 | People: bit 7 is set while selected; the low bits are control groups |
| `0x89` | 2 | People: the slot of the thing it is at work on |
| `0x8b` | 2 × 8 | People: the queue of orders |

The rest differs by type and is not understood yet.

### Types

Each type has its own code for a thing's turn, by the table at
`0x4ed7ec`: people `0x4d32b0`, buildings `0x403280`, creatures
`0x446120`, vehicles `0x463780`, scenery `0x4a6480`, general `0x4fa8f0`,
effects `0x50a750`, shots `0x4bae30`, shapes `0x4b81e0`, internal
`0x500ec0`, spells `0x4c1940`; and for setting a new thing up
(`0x4ed580`): people `0x4d23d0`, buildings `0x402ec0`, effects
`0x509c10`, shots `0x4bab10`, and so on.

### How a thing looks

A thing's look is a record at `+0x33` (`0x4ee700` sets it up): an index
(`u16` at 0), and a look type (byte at 7). Each look type has a row of
11 bytes at `0x5a6af8`, whose first byte says what draws it: 1 the
sprite drawer (people are type 1), 3 a model of the object bank (type
2). Scenery sets its look as it is made (`0x4a66c0`, from `0x4a6210`)
from its model's row of 24 bytes at `0x5a79a8`: the look type is the
`u16` at 8 and the index the `u16` at `0x12`. Trees (models 1 to 6) are
type 2 with object models 13 to 18; the stone head 45 and the pillar 30
are too. Plants (models 7 and 8, indices 2 and 3) and wood piles (model
11, index 23) are type 0, drawn by the sprite drawer. It (`0x46f080`)
puts the thing on the frame's list of what to draw (`0x75d50c`, by
depth) as an entry of kind 1; the list is drawn by `0x4673b0`, whose
case for kind 1 (`0x46895e`) takes the look's index (plus `0x37` over
four, if byte 1 of the look type's row is more than 1) as a sprite of
the table at `0x59df14`: 8 bytes each, width and height the `u16`s at
4 and 6. That table is loaded from `data/hfx0-0.dat` (the loader's
table of files at `0x1a2b30` in the file names it), so a plant is
sprite 2 (a tuft) or 3 (a bush) of `hfx0-0`, and a wood pile sprite 23
(a stack of logs). A fire (model 10) is of type 2 with index 5: an
object model, of 20 textured quads 160 across in banks 2 to 6, which
banks 0, 1 and 7 do not have (so on a level of those nothing of its
own look is drawn). The thing drawer for type 2 is `0x4708d0` (by the
table at `0x74a348`, set at `0x46e04f`). Many effects carry index 0
and type 0 (bursts, impacts, Lightning, a blaze, the ghost army and
others), so what shows them is not their look: their look's flags are
`0x8116`, and the drawer (`0x46ec80`, through each cell's things) leaves
out a thing with bit `0x10` of them. In the recordings models 1, 5,
8, 9, 17, 19, 20, 22, 23, 24, 26, 28, 30, 34, 40, 69, 72, 73, 77, 78,
81, 83, 90 and 92 are always so: what is seen of them is what they
make. A streak (42, type 35), a leg of Lightning's bolt, goes to a
drawer of its own (`0x46fc30`, by kind 18 of its type's row): it puts
on the frame's list (`0x75d50c`, by depth) an entry of kind `0x13`, a
line from where the leg is to that plus its `0x49`, `0x4b` and `0x4d`
(along x, up, along z), the next leg's start, in colour `0x2f`.

How a sprite is blended: the list's kind 1 (`0x46895e`) takes the
thing's shade (byte `0x3c`). From -15 to 15 it picks a colour table
(`0x87f000` plus `0x1000` a step, built as the game runs), whose
colour for `0x2f82` tints the sprite (`0x516270`, record `0x12` of the
Direct3D sprites, `0x4f95a0`). The tables are the style's `data/al0-X.dat` (64 KB, loaded at
`0x87f000` by `0x4107f0`; with none the game builds them from three
colours at `0x5ada20`), so shade *s* takes the byte at row `0x2f + 16s`,
column `0x82`: on every style shade 0 is a cream, 4 a brown, 5 a pale
blue and 7 black. From shade 14 up the row is past the table's end (it
reads the game's state at `0x88f000` on). In the recordings sparks,
trails, splashes and halos have shade 0, dust 4, funnels and gusts 4
or 5, a burn mark 7, and the rest 15. Out of that range (-16), a look with
bit `0x4000` of its flags (from byte 10 of its type's row, 64 for type
1) is drawn see-through, record `0x51` at alpha `0x5d570c`, 85 of 255
unless a screen fade sets it (`0x4fdbc0`); any other is drawn solid
(record `0x11`). In the recordings only debris and puffs (models 3 and
4, look type 1) are see-through; every other effect seen has a shade
in range. What an effect's look holds advances as it plays: in the
recordings model 10 runs from `1120` to `1127` and model 41 from `1136`
to `1151`. Each effect model has its own (dust 1160 with type 37, a
building's smoke 1329 and 1385 with type 40, a glow 1369, a funnel
1136 with type 34, debris and puffs 314 and 322 with type 1); byte 1
of a look type's row may be how many frames it has (20 for type 37, 4
for type 29), and byte 8 is 1 for most of the effects' types. `hfx0-0.dat`,
a bank of 1615 sprites mostly of the interface, holds other plants'
sprites too: seven of a taller one (537 to 543) and five of a smaller
(544 to 548), whose use is not known. With bit `0x20`
of the byte at `0x5a79c5` + 24 × model, the index is chosen among four
by the thing's cell.

**How a look steps.** A look is set up (`0x4ee700`) with its index, its
type, the flags of its row (`u16` at 9, with `0x100`), byte 7 of the row
at 9, and its frame (`u16` at 4, the thing's `0x37`) put back to 0 if
past four times the type's count (byte 1) or if byte 8 is set. Each
frame drawn, unless the game is paused, `0x4ee770` (from `0x4a4468`)
steps the looks of two lists of things (`0x890324`, `0x890330`) by byte
4 of the row (`0x4ee7b0`); not a look whose index is `0x650` (1616,
nothing) nor one with bit 2 of its flags. Mode 1: unless the thing
shows its first turn's look (`+0x18` against `0x897981`) with bit 2 of
`0x16`, the frame goes up by byte 3 (4 for every effect's type); past
four times the count it comes round, and an index from 1099 to 1304 is
then set to 1616 unless the table at `0x4eea00` (by the index less
1099, cases at `0x4ee9e0`) keeps it going (1120, 1136, 1152, 1160,
1210, 1214, 1224, 1248, 1280, 1288 and 1294 go on; 1099, 1108, 1180,
1194, 1240, 1264 and 1304 end). The effects' set-up (`0x509c10`, by
model at `0x50a59c`) gives each its look: a scorch type 39 at 1180, a
blaze type 40 at 1194, an ember type 44 at 1224, torn leaves type 38
at 1584; a volcano's cinder type 29 at 1120 and bomb at 1248
(`0x4bc500`). A swarm keeps the hidden look every effect starts with
(`0x50bcd0`). An insect (look type 26, drawer kind 13; the drawer's
second pass dispatches by the table at `0x46f068`, cases at
`0x46f03c`) is drawn by `0x46ef46` six times through `0x474080`: where
it is, and at the five places about it at `0x76`, each a list entry of
kind `0x11` (`0x46ae12`), a square 7 pixels across, 5 left of and 10
above the point, in the palette colour of its byte `0x8a`. That is set
(`0x510f3a`) by a draw from the seed of what is only seen: one in
sixteen its tribe's colour (`0x5a89ca`), else the colour at
`0x89c6f5`: the palette's nearest to (12, 12, 12), one of the colours
`0x42adc0` picks (by `0x526660`) into `0x89c6f4` on as the palette is
set (white, that near-black, red, green, blue and others). Mode 2 counts the frame down from byte 3 and then
steps `0x39` round a person's sequence (`0x59df44`); mode 3 takes the
index from a table at `0x5aa118` by `0x3b`; mode 4 is a building's.
The sprite drawn is the index plus the frame over four, of `hfx0-0`.
In the recordings, which draw about three frames a turn, each effect
model shows one look for each of its states (dust 1160 of type 37, 20
frames; a splash 1304 of type 44, 16; a flash 1099 of type 30, 9;
smoke 1385 of type 40, 16; and so on).

A person's look is a row of `0x5a6858` (a sequence of `VSTART` and a
layer), taken from its animation group: 28 groups of nine `u16` rows
at `0x5a6d50`, one for each kind (wild, brave, warrior, preacher, spy,
firewarrior, shaman, and two more). Followers share the brave's
sequence, their outfit layered over it. The groups as their callers
use them:

| Group | Followers' sequence | When |
| --- | --- | --- |
| 0 | 48 | standing |
| 1 | 40 | walking |
| 3 | 64 | kneeling to a head (`0x43bcc0`), celebrating (`0x4e0af0`) |
| 4, 5 | 80, 72 | standing and walking with wood |
| 6 | 88 | swinging at a tree or a building under way (`0x4d50d0`) |
| 7 | 96 | digging |
| 9, 11 | 112, 128 | hand to hand (a fight's turn, `0x518630`) |
| 12 | 152 | in an angel's claws (state 40, `0x4e0760`) |
| 13 | 144 | listening to a preacher (state 23, `0x4d83b0`) |
| 18 to 20 | 312, 304, 320 | a soul (`0x5029d0`) |
| 21 | 384 | fidgeting while new (`0x4d4da0`) |
| 25 | 416 | celebrating (`0x4e0af0`), dying (`0x4d8fc0`) |

**Shaken.** A tree or building marked by a firewarrior's shot or a
Blast's wave (`0x65` set to 1, the cell at `0x61`) is drawn shaken:
drawing it (`0x4708d0`, `0x471c40`) counts `0x65` up (`0x4762b0`), and
at 5 clears it and draws it as it stands. Otherwise each point of its shape
higher than its foot (`0x41`), by `h` up to `0x100`, is pushed away
from the middle of the marked cell (the bearing `0x586074`, the
sines at `0x5ddde8` and `0x5de5e8`) by `(h × 20 / 256) × (0x100000 −
d²) / 0x100000`, `d²` (capped at `0x100000`) the square of how far
across the point is from half the offset of the cell's middle from
where the view is about (`0x74a350`'s `0x24` and `0x26`), that is from
the cell's middle in the drawing's units (256 a cell); shifted right by
what `0x65` was, so halved on the first draw, quartered on the second
and an eighth on the third. As it is drawing that counts, how long it
shakes goes by the frames drawn, not the turns. Whatever marks it marks
it only if not marked already. The oracle never sees it set at the end
of a turn, even the turn that set it: its game draws the frames between
turns, enough of them to clear it.
(Ours: `pop_world::Thing::shaken_from`, drawn by
`pop_render::things::shake_things`.)

**Splashes from the drawing.** Drawing a thing whose shape is sunk in
the sea (flag `0x200000` of `0x14`, as a sinking tree has; `0x4708d0`)
makes splashes: on frames of one parity (`0x897981`), at up to two
points of its shape no more than `0x0f` above the ground and no less
than `0xb3` below it, where there is no ground (`0x44f980`) and no
splash already (`0x515d80`), a splash (type 7, model `0x41`) with
flag `0x400` and `0x3b` set to `0xe0`. With flag 8 of `0x89c661` or
`0x10` of `0x98f746` it is only shown (`0x4edbd0`); otherwise it is a
thing of the high pool (`0x4ed8a0`), and takes a slot as anything the
simulation makes does. One sinking on land (flag `0x400000`) raises
dust (model `0x33`) so, only shown. These have `0xe0` and `0xe8` at
`0x3b`. As they go by what is in view and how many frames are drawn,
`pop-sim` does not make them of itself, and `pop-oracle play` takes
them from the recording (`pop_sim::effects::drawn`): on level 10 they
take slots, as a tree sinks in a channel from turn 272, and on levels
10 and 21 every turn matches with them taken so.

**Plans on the land.** A shape (type 9) has look type 0 and flag `0x10`
at `0x35`, so it is not drawn as a thing. Its cells are marked on the
land instead. Drawing the land a row of cells at a time (`0x46d070`),
after each cell's two triangles, a cell with any of flags `0x2001c80`
is drawn over (`0x474ba0`): one with `0x880` (the building being
placed, `0x80`, its cells it may not cover also `0x100`, and its yard
`0x800`, all set by `0x4b9190` as it is placed) with the flags
`0x180` of the cell, and otherwise one with `0x400` (a shape's, set as
it is laid out) only if its tribe (the low four bits of `0x0b`, one
more than the tribe) is the player's. Another tribe's shape is not
shown at all.

The cell is drawn over with a tile of the style's object textures (the
table at `0x5d2510`, `BL320-?.DAT`), both its triangles, as draw kind 8
(`0x46eb80`). Which tile, and turned how far, depends on which cells
round it have the flags it was drawn for. Of the four beside it, bit 1
is set if the one before it along z lacks them, 4 the one after, 2
the one after along x and 8 the one before:

| Bits | Tile | Turns | Bits | Tile | Turns |
| --- | --- | --- | --- | --- | --- |
| 1 | 5 | 2 | 9 | 6 | 2 |
| 2 | 5 | 3 | 10 | 2 | 0 |
| 3 | 6 | 3 | 11 | 3 | 0 |
| 4 | 5 | 0 | 12 | 6 | 1 |
| 5 | 2 | 1 | 13 | 3 | 3 |
| 6 | 6 | 0 | 14 | 3 | 2 |
| 7 | 3 | 1 | 15 | 7 | 0 |
| 8 | 5 | 1 | | | |

With all four beside it marked, the four on its corners are looked at
(`0x10` before along both, `0x20` after along x and before along z,
`0x80` after along both, `0x40` before along x and after along z):
`0x10` gives tile 4 turned 2, `0x20` 4 turned 3, `0x40` 4 turned 1,
`0x80` 4 turned 0, `0x30` tile 0 turned 2, `0x50` 0 turned 1, `0xa0` 0
turned 3, `0xc0` 0 turned 0, `0xf0` tile 1, and anything else (none
among them) tile `0xf`. The tile is `0x30` more than that: tiles `0x30`
to `0x37` of the bank are a plan's edges, ends, corners and a lone
cell, `0x3f` its inside. A cell of one being placed that it may not
cover (`0x100`) has the same tile tinted `0xffff2020`. A turn moves the
corners of the tile round the cell (`0x5a2f30`, the corners of a
triangle for each of four turns): unturned, the tile's left edge lies
along the cell's first x and its last row along its first z. The yard
(`0x800`) has tile `0xf2`, a marker cut out of its tile, instead,
turned with the building: its first triangle by `5 - facing`, one more
on a cell not folded, and its second two more than that. The facing is
the byte at 2 of the row for the kind being placed (`0x5a8858`, `0x12`
bytes a row, the row chosen by `0x895de0`), which a turn of the
building steps round from 0 to 3 (`0x4ace3a`). An ordinary tile's
first triangle has its turn from the table above, three more on a
folded cell, and its second two more: so the yard is the cell turned
`2 - facing`.

`0x4b9190` marks a cell `0x100` when `0x44ee50` refuses it, when the
tribe has as many buildings and shapes as it may (`0x41b4c0`, its
counts at `0x925` and `0x929` together 80 or more: then every cell), or
when a thing of type 10, model 16 is in it.

(Ours: `pop_render::plans`, fed by `poptb`'s `laying.rs` with the
player's own shapes not yet begun and the building being placed. Its
cells it may not cover are those `pop_sim::build::preview` finds unfit
one by one, or all of them when the tribe may build no more.)

### Things in a cell

The things standing in a cell are a list from the cell record's slot at
6, linked by the slots at `0x20` (next) and `0x22` (previous) of each
thing. A thing that comes into a cell, by being made or by moving, goes
to the head of its list. Code that looks for something in a cell takes
the first that fits, so the order matters. `pop-oracle check` compares
the order at turn 0.

### What the guard towers watch

Each cell's record (16 bytes from `0x8a03e4`) has the tribes whose
guard towers watch it in bits 4 to 7 of its byte at `0x0b`, those with
a spy inside in bits 0 to 3 at `0x0f` and those with a warrior inside in
bits 4 to 7 at `0x0c`. After the census (`0x4ec9a1`), for the tribes
marked at `0x96eace` (a building pulled down, `0x403860`, or someone
going in or out, `0x407158`, `0x40749c`), those bits are cleared on
every cell and each of their towers (model 4) with someone inside
(`0xa6`) marks rings 0 to its reach round its cell (`0x49a2f0` mode 2).
The reach (`0x40b450`) is for the last of its first `0x5a7378` (1)
places that holds someone: the byte at `0x1e` of that one's row of the
people table (brave 4, warrior 7, preacher 5, spy 5, firewarrior 8,
shaman 3), plus that times the tower's height × 32, over 65536.

At the end of each person's turn (`0x4da2a0`, from `0x4d3b5a`), on
every 16th turn of its own (`0x2e & 0xf` 0): one of a tribe other than
the player's, where the player's towers watch, not with flag 1 of
`0x0e`, not in state 23, 25 or 29, and not allied to the player, is the
intruder (`0x8922dc`, its cell `0x89c6a1`, kept `0x60` turns at
`0x89c6a5`), unless it is a spy wholly disguised as the player's tribe
that no spy of the player's watches, or it has flag `0x100000` of
`0x10`. Then, where a tribe other than its own watches, a spy disguised
as (or, still putting a disguise on, belonging to) a tribe that has a
spy watching there, if not invisible, has its disguise set to its own
tribe with no turns left. The intruder is forgotten (`0x4f0e00`) once
it is gone or in state 23, 25 or 29, or its turns run out; while there
is one, the alarm `0x23` sounds when the turn is a multiple of 32, or
4, 8 or 12 short of one too where a warrior of the player's watches its
cell.

### Rings of cells

What is done "round a place" mostly goes through cells by a table of
rings (`0x49a2f0` starts it, `0x49a3f0` gives the next cell): ring `n` is
the cells whose distance from the middle one, in whole cells rounded
down, is `n`; within a ring they go clockwise from the one straight
along +z. The tables are made at start-up (pairs of start and count at
`0x8929cd`, steps at `0x892a4d`); the rule above gives the same lists for
rings 0 to 11, which is as far as was compared.

Going through several rings, the first cell of a ring comes once more
when the ring has been gone round, in every ring but the last asked for
(the middle cell, which is all of ring 0, comes twice). Where the first
thing that fits is taken that changes nothing, but where things are
counted, those in such a cell are counted twice.

Started in mode 2 with a direction (`0x49a2f0(2, angle, first, last)`),
each ring is begun at its cell number `count × angle >> 11` and gone
round from there, wrapping to its first; the extra cell at a ring's end
is then the one it began at. That is "ahead of" someone: what lies in
the direction it faces comes first (`rings::cells_from`).

### A stone head

A stone head is scenery model 9. As the level is loaded (`0x4851e0`),
each trigger (general model 6) has bits `0x10` and `0x20` of its `0x6d`
taken off, then set by what it is linked to (`0x72`, ten links): `0x20`
for a discovery (general model 2) with 3 at `0x80`, `0x10` for one with
1 there. The newest stone head in the trigger's cell then gets its kind
from it at `0x97` (`0x4fbd20`, which also picks how it is shown): 1 for
a trigger of kind 3 at `0x68`, 5 for one of kind 5, else 2 with `0x20`,
3 with `0x10`, and 4. On map 84 the head beside blue is of kind 2.

All the scenery of a level begins jolted (flag 4 at `0x0c`). A standing
head that is jolted levels its cell on its turn: the four corners come to
their average, at least 1, and the land three cells about it is set up
again (`0x4a8b00`, `0x4a8ed0`). An effect of model `0x51`, as level 120
places by its heads, uncovers the land about it for its player and is
gone (state 66, `0x50ae80`).

A head that is to go (`0x4a6e20`) sinks instead if it is the only head
in its cell and not sinking already: state 12, flag `0x100000` of `0x0c`
taken off. So Armageddon has it (see "Armageddon"). In state 12
(`0x4a8950`):

* On its first turn (`0x4a8860`, stage to 1, flag `0x100000`), one of
  kind 5 waits 128 turns (`0x7c`) and others none (flag `0x400000` of
  `0x14`); it is to go down by `0x5a79bc` of its row (-3) a turn
  (`0x86`), from 0 (`0x93`).
* While it waits, it counts down and does nothing more.
* Every 32nd turn of its own it plays a sound and shakes the buildings
  in its cell and those about it (`0x4a9030`, by a quarter of a row's
  `0x5a7256`; not ported).
* `0x93` goes down by `0x86`. At 700 down for kind 1, 600 for 2, and
  550 otherwise, it goes (`0x4a6e20` again: removed, and the flags of
  its cell worked out anew, `0x44fad0`, so its cell can be walked
  through). Otherwise it is put `0x93` below the ground under it.

In `cast-armageddon` the head beside blue sinks from turn 100 and is gone
on 298.

A head set up (`0x4a5ef0`) after the world's second turn, as a trigger
copies one out, and not already moving (flag `0x100000` of `0x0c`),
rises out of the ground instead: state 11, through the same routine. It
begins as deep as it would sink to, comes up 3 a turn (`0x86` the
negative of the row's), and takes its first turn there and then; once
`0x93` is 0 or above it stands on the ground in its row's state (10).
A head that has come out so shuts its cell (flag `0x80000`, worked out
from what stands there anew each time something does or goes, `0x44fad0`):
one that sinks leaves it shut while another head or a portal is in it. In
`atlantis-rise` the head copied out on turn 501 rises beside one that
sinks, and a brave sent across that cell at turn 788 goes round it.
A trigger used up and removed (`0x4ef180`, model 6) takes the heads in
its cell with it (`0x4fbfa0`, any not in state 12, until none is left):
each goes by `0x4a6e20`, so the last one sinks. In `atlantis-rise` the
head on the islet sinks as its trigger goes off, and one elsewhere
rises.

### Triggers

A trigger is general model 6, in state 5 (set up by `0x4fa7f0`, flags
`0x14` and `0x4000000`; its turn `0x4fb270`). It keeps the things it is
linked to out of the world until enough people of a tribe come to it,
and then copies them out. Its record:

| Offset | Size | What |
| --- | --- | --- |
| `0x68` | 1 | What sets it off: 0 people near, 1 turns, 2 a tribe beaten, 3 a shaman near, 4 the player's shaman, 5 a shaman near |
| `0x69` | 1 | How many rings of cells about it count |
| `0x6a` | 1 | One in how many times it goes off when set off (0: always) |
| `0x6b` | 1 | How many times it goes off (0: for ever) |
| `0x6d` | 1 | Flags: 1 armed, 2 set off, 4 has waited longer, 8 counting, `0x10` and `0x20` linked to a discovery with 1 or 3 at `0x80`, `0x40` the player told |
| `0x6e` | 1 | Its head is to be shown anew (2 from the level) |
| `0x6f` | 1 | Turns two tribes count as contesting it |
| `0x71` | 1 | What it makes is the setter's |
| `0x72` | 2 × 10 | The things it is linked to |
| `0x86` | 2 × 4 | Each tribe's count |
| `0x8e` | 2 | How many count most |
| `0x90` | 2 | Turns until it is armed again |
| `0x92` | 2 | Its stone head |
| `0x94` | 2 | Turns it rests after going off (1 from the level) |
| `0x96` | 4 | How near it is to going off |
| `0x9a` | 4 | How near that has to be, over `most²` |
| `0x9e` | 2 | Turns until it goes off, once set off |
| `0xa0` | 1 | The tribe counted most, -1 at load |
| `0xa2` | 2 | What it takes more after the first time, four times over |

The level's extra bytes give `0x68` to `0x6b` (0 to 3), `0x8e` (4, 5),
the links (6 to 25, file indices plus one), `0x9a` (26 to 29) and `0xa2`
(30, 31). Things it is linked to are made dormant at load: out of their
cells, taking no turns.

Its turn:

* With its head to be shown anew, it is (`0x4fbd20`, below), and once
  more if armed; then it is not set off, and its counts and nearness are
  0.
* Not armed, it counts down `0x90`; at 0 it is armed and its head shown.
* Armed, kinds 0, 3 and 5 count every fourth turn: each tribe's people in
  the square of `2 × rings + 1` cells about its cell. With `0x9a` set and
  a stone head in its cell (one not sinking, kept at `0x92`), the square
  is moved `rings` cells the way the head faces (`(angle + 0x400 &
  0x600) >> 9`: 0 +z, 1 +x, 2 -z, 3 -x) and only those worshipping it
  count (under an order of kind 27 in state 10 or 33, `0x4f62c0`),
  standing still, past stage 0. Kinds 3 and 5 count only shamans. The
  tribe counted most, the first of equals, is `0xa0`. With two tribes
  there it is contested for 8 turns. If any count, with `v` the most
  counted (no more than `0x8e`) it comes nearer by `most² / (most - v +
  1)²`, and is set off at `0x9a × most²` (kept there); its head is
  shown counting. Otherwise it falls back by `most²`, to no less than 0.
  Kind 1 counts its turns in the first count and is set off at `0x8e`.
  Kind 4 has the player's tribe (`0x89c6f0`) at `0xa0` every turn; every
  fourth, if the player's shaman is in state 10 under an order of kind
  33 (`0xa7`), it finds the building it is under: the one at `0x92`, if
  still there, else the thing at its cell (kept at `0x92`). If she
  stands in a vault of knowledge's cells (`0x40a3f0` with 18) or in the
  cell of the building's yard, the player's count is 1 and it comes 1
  nearer, up to `0x9a`; otherwise the count is 0 and it falls back 1,
  to 0. It is never set off of itself: the shaman sets it off (see "The
  order to pray at a vault"). It also pins itself to the query panel
  (`0x509290`, not ported). Kind 2 is set off once the tribe at `0x8e`
  is beaten (`0x419480`): `0xc20` of the tribe 0, or `0x949` above
  `0x60`. Only one trigger has it, on level 18, waiting for red; red is
  not beaten in any recording, so it has only been seen to wait.
* Set off (or with flag 2), at a draw of one in `0x6a` it goes off; one
  of kind 3 first waits `0x33` turns (`0x9e`).
* Going off, each thing it is linked to is copied out where it is
  (`0x4ed8a0`, then the template's first `0xb0` bytes by `0x4ede10`), the
  setter's if `0x71` says so, and takes a turn there and then
  (`0x4ed700`, which does not count its age up). The copy keeps the
  age byte it was made with (`0x4ede10` copies all but the slot, the
  links, the place, the height and a few flags), that is the count of
  things of its type made (`0x96eac1`, see "Things"). A discovery or
  trigger is not copied if another like it
  stands in the template's cell (`0x4f0d20`, `0x4f0d50`); a trigger
  there is armed instead, and this copy made all the same. A discovery
  with 1 at `0x7d` is found there and then by the tribe counted most:
  `0x7a` is `0x52`, `0x7e` the tribe, `0x7f` 6 (see "Discoveries").
  A copied bolt of lightning is aimed where it stands, and its turn there
  and then is its first.
* After going off its nearness is 0. If it goes off only so many times
  and that was the last, what it is linked to (unless another trigger is
  linked to it too, `0x4fc290`) and the trigger itself are gone. A
  discovery gone so (`0x4ef180`) takes with it the first mark in the
  things' order showing one like it (the same `0x7a` as its `0x7c`, the
  same `0x74`), and that mark's glow; then its own glow goes. A glow
  (effect model 79) gone so is only made to fade (`0x4ef180` through
  `0x50d150`), which one waiting out of the world has no turn to do, so
  it stays. A stone head it is linked to goes by `0x4a6e20` (see "A
  stone head"), so the last in its cell sinks and is waiting out of the
  world no longer.
* An erosion the level placed to be copied out has its 64 turns at
  `0x6c` from the file, and the copy runs them.
* The blood (effect model 39) a level puts down outside any trigger is
  there 12 turns (`0x6c`), as any other is.
  Otherwise, the first time, `0xa2 / 4` is added to `0x9a`; it is no
  longer armed, its head is shown, and it rests `0x94` turns.

Showing its head (`0x4fbd20`) sets the kind of the head in its cell
(`0x97`): 1 for a trigger of kind 3, 5 for kind 5, else 2 with `0x20`, 3
with `0x10`, and 4; the rest is how it looks.

On map 84 the head beside blue has a trigger of kind 0 under it, one
ring, at most 6, needing 340, linked to a discovery of the spell 14. In
`trigger-near` six braves worship the head from turn 35; the trigger
comes nearer by 36 every fourth turn and goes off on turn 1407.

### Discoveries

A discovery is general model 2, in state 4 (its turn `0x4facf0`): a
spell, a building or mana for the tribe that finds it. Those a trigger is
linked to wait out of the world, and the trigger's copy is the one that
is found. Its record:

| Offset | Size | What |
| --- | --- | --- |
| `0x70` | 4 | How much mana, for a discovery of mana |
| `0x74` | 1 | Which spell or building |
| `0x78` | 2 | Its glow (general model 8) |
| `0x7a` | 2 | Turns until it is given |
| `0x7c` | 1 | What it is: 2 a building, 6 mana, 11 a spell |
| `0x7d` | 1 | 1: found straight away when its trigger goes off |
| `0x7e` | 1 | The tribe that found it |
| `0x7f` | 1 | Turns its glow has left |
| `0x80` | 1 | How it is given: 3 one more use once |

The level's extra bytes give `0x7c` (0), `0x74` (1), `0x80` (2), `0x7d`
(3) and `0x70` (the dword at 4).

Its turn:

* The first time (`0x2d` still 0), it hangs: over a vault of knowledge
  in its cell at the vault's second point (`0x404540`), as high above the
  ground as that point is; over another building at its yard, and
  otherwise where it is, 800 above the ground. Its glow is made 0x50
  below it (`0x4ed8a0`, general model 8, showing figure `0x589`), unless
  it has one.
* Found straight away, as a trigger goes off, `0x7a` is `0x52`, `0x7e`
  the tribe counted most and `0x7f` 6. Found otherwise, while `0x7a` is
  0 and on every fourth turn (`0x2e & 3`), by the first person in its
  cell (`0x4faf18`) of a tribe, without flag `0x800` of `0x10`, in state
  10 or 33 and carrying out an order of kind 29 not cancelled
  (`0x4f62c0`): `0x7e` is that person's tribe, `0x7a` `0x52` and `0x7f`
  1 (`0x48a050` called with `0x70` between). Kind 29 (`0x432961`) walks
  to the discovery at 6 of the order (to the yard of a building on its
  cell), stops within `0x38` of it (`0x432da0`, `0x4d4ee0`) and is done
  once the discovery's `0x7a` is set. No level has a discovery that is
  not found straight away (all 106 have `0x7d` 1, and sleep until their
  trigger goes off), so this is never reached and is not ported.
* Once found, `0x7f` counts down; at 0 its glow is gone and, if the
  finder is the player (`0x89c6f0`), the player is told (`0x481550`). For
  a spell that sets up its icon (`0x4841b0`, `0x98c5a8`), which the game
  flies from the discovery to the panel as it draws (`0x484320`, from
  `0x480ea0` in `0x522570`). Once the icon is there, a discovery still
  waiting 2 turns or more (`0x98c611`) waits 1 more. Where the icon flies
  is the screen's, so the oracle reads when from the recording.
* `0x7a` counts down; at 0 the discovery is given and is gone. A spell
  (`0x4c2c40`) is the finder's (unless `0x80` is 3) and has a charge more
  in the low nibble of its charges, up to the most it holds; with 3 at
  `0x80` it also has one more use once, in the high nibble, up to 15.
  A building (`0x408e30`) is the finder's to build: its bit in `0x04`
  of the tribe's `0x38` bytes at `0x96070a` (see "Mana"); with 3 at
  `0x80`, to build once (`0x408e90` with 1: `0x0c`). Mana (`0x41a500`)
  is owed to the finder, `0x70` of it, with no wait (`0x4fb0e6` clears
  `0xa05` of the tribe), so it comes in from the next turn. Nine
  discoveries of mana are placed (levels 22, 23, 83, 100, 110 and 134),
  all behind triggers over water from where the player starts; the
  amount matches the original as loaded, but the gift has not been seen
  in a recording. Gone, it takes its mark with it as above.

A level shows where a discovery waits with a mark: general model 10 in
state 8 (`0x4fc570`), its glow at `0x78`. On its first turn (`0x2d` still
0) it hangs as a discovery does, with a glow of its own; it is
otherwise still. Its record has what the discovery is at `0x7a` and
which at `0x74`. On map 4 the two vaults of knowledge each have one.

In `trigger-near` the trigger's copy of the discovery of spell 14 is made
on turn 1407 as blue's. Its glow is gone on turn 1413, the icon reaches
the panel on 1429, and blue has the spell on 1430.

## Effects

Effects are things of type 7 whose model says what they do. The code for
a new one (`0x509c10`) puts it on the ground if it was made below it,
then sets it up by model, usually to a state of its own; the code for
its turn (`0x50a750`) goes by state. Ported so far:

**Charging spells** (model 92, state `0x4d`). On its first turn it does
what command `0x76` does for its tribe (`0x41aeb0`) and is gone. Level
22 has one, linked to a trigger. `spell-refill` makes one by command
`0x86`.

**The angel from a head** (model 91, state `0x4c`; turn at `0x479890`).
Level 5 links one to a trigger. With no angel yet it makes an Angel of
death (type 1, model 8) of its tribe at stage 10, 600 above the stone
head in its cell (kind 5, `0x97`), facing the other way. The head's
look (`0x9d`, a model of the level's bank) then breaks up: from stage 3
down to 0 (`0x78` of the head) the faces that stage shows and the one
below does not, two a turn (three every fourth), the first skipped one
more each time, gently, each raising landing dust where it has flown
to. Meanwhile the angel turns about, more wildly each other turn (up to
`0xaa`). Then the effect waits a turn, stirs the angel (`0xa8` 4) for
24 turns, lets it go (`0xa8` 2), has the sinking head wait no longer
(`0x7c` 1) and is gone.

The angel (`0x4db980`) at stage 11 hangs still 600 above the ground
until stirred, leaps 64 and climbs, then hovers 18 turns and goes to
stage 12. There, as part 1 (`0x7c`), it lets out two more angels
(`0x4dd700`: copies of itself at stage 13, parts 2 and 3), moves them
to its sides by `0x74` a turn for a while, has each let out one more
(parts 4 and 5), moves those, and sends all four off (stage 17: after
16 turns a part, a way drawn, then hunting). Any part keeps an angel
from ever running out of time or kills. Part 1, once it flies about,
is given the route number 1 as a mark: it then goes for the second
tribe's shaman wherever she is. (Not ported: that in a network game or
once the game is over, flag 6 of `0x89c664`, the mark is taken off.)

**Levelling** (model 8, state 7; turn at `0x50c840`). A shaman starts
one where her tribe's reincarnation site is to stand. A tribe has one at
a time (bit 0 of the flags at `0x93d` of its record); a second removes
itself as it is set up. Its height is rounded to the nearest 64 (down
when halfway), between 64 and 1024, and is also written to the tribe's
record at `0x915`.

* On its first turn it makes 32 sparks (model 60) where it stands, 40
  below itself, evenly round the circle, each holding the slot of the
  next at `0x6e` (its own `0x6e` has the first).
* Every turn it goes through the cells of rings 0 to 3 round its own.
  If the cell's corner point is within its reach (`0x72`, squared
  distance compared), the point's height is brought 128 nearer its own,
  and the land within two points of it is set up there and then
  (`0x44fde0` with its last argument 1: `0x44ddf0`, `0x44df40`), so a
  point at sea level with land all round is lifted to 1 at once.
  Whenever a point does move, every thing in the nine cells round the
  point's own gets flag 4 at `0x0c` (`0x44f2f0`); see "Jolts" under
  "People" for what a person makes of it.
  Scenery in the cell that is not a fire, a pillar or a rock keeps the
  effect alive at the end, and what of it burns (flag `0x20` of its
  row, not `0x200`) and is not burning (bit 4 of `0x90`) gets a kindling
  (effect model 5) of the levelling's tribe at the cell's corner, in the
  same pass over the cell as the people (`level-tree`). With flag 1 of `0x76`, a wild man there
  joins the tribe (`0x4d7fd0`, as under "Convert"), and a halo (model 58)
  of the levelling's tribe is made where he stood, after his own. With flag 2 (`0x50c830`), as for a
  shaman coming back, a person of another tribe there, model 2 to 6
  and not in state 26, is put in state 26 (stung) unless past saving,
  and loses half the life its kind is made with (`0x5a7070`, through
  `0x4da080`, which a shield keeps off), to the levelling's tribe.
* For its first 16 turns the reach and the sparks' circle (`0x74`) grow
  by 160, to 2560 and 2048 at most; they start at 160.
* Then each spark leaves a trail (model 61, gone on its sixth turn) where
  it is, goes 91 angle units on round, and is put on the circle at the
  levelling's height.
* After its 21st turn the sparks are removed, and so is the effect and
  the tribe's flag unless scenery was in reach that turn.

Checked with `pop-oracle turns` on the opening of map 84: the effect,
sparks, trails and the land come out the same on every turn.

**Particles** (models 3, 4 and 10, states 3, 5 and 9, then 4 for all;
turn at `0x50bd70`). Every turn the effects' own mover (`0x4e7a80`) runs, and
then the count at `0x6c` goes down. In its first state, at the end of
the count the particle goes to state 4 with 3 on the count and another
picture; in state 4, at the end it is removed.

For these the mover works the step out anew each turn from the yaw at
`0x57`, the pitch at `0x59` (an angle from straight up) and the speed at
`0x5f`: the rise is the cosine of the pitch times half the speed, and
along the land it is the sine of the pitch times the speed, shared
between x and z by the yaw. Then 2 is taken off the step along x and z
(a step shorter than 2 becomes none), all three are kept within the
limits of row 10 of the movement table (192 and 512), and the particle
is moved, to the ground's height if that leaves it below the ground.
Nothing pulls it down (flag `0x40000` at `0x0c`). The step is kept as its
velocity (`0x49`, `0x4b`, `0x4d`), and it is in the air (`0x400` of
`0x10`) if the step leaves it above the ground; on the ground the upward
velocity is 0.

* Model 3 is debris. It is set up with 4 on the count and speed 20, and
  draws once from another seed (`0x89bc72`, which the sounds use), but
  what makes it sets the count, speed and angles itself.
* Model 4 is a puff, as a shot leaves along its way. It has no speed, so
  it stays where it is and only rises with the ground.
* Model 10 (set up at `0x50c410`) is a glow: 4 on the count and no
  speed. What follows a flying shot is one with -1 on the count, which
  never goes down.

One with flag `0x4000` of `0x0c` is held: the mover leaves it where it
is, but the count goes on as for any.

Something can throw a particle (flags `0x2000` and `0x80000` of `0x0c`,
as for a person; see "Off its feet"); only a wave does, and only debris
that has bit `0x100` of `0x10` (see below; it throws rocks too, see
Volcano). The throw is added to the
velocity it has, the last step it took (none if it has not had a turn
yet). Thrown, the mover first moves it by that velocity, kept within the
limits of columns 4 and 5 of its row (192 and 512), no lower than the
ground (`0x463750`), and the upward speed falls by 32; no one ever
takes the flag away. Then, while it is off its feet:

* on the ground, it bounces if it was in the air (`0x400` of `0x10`)
  and came down faster than 64, the upward speed a quarter of the
  falling one; it is no longer in the air, is pushed down the slope as
  a person is and slowed by 28, or by 72 in a cell not all of land,
  however steep it is;
* in the air (`0x400` set), it slows by 2 along x and z. Nothing more
  pulls it down.

Its velocity is kept within 192 and 512 again and it moves by it. It
finds its feet (`0x4e9160`) on land, not in the air and no faster than
100 (column 0 of row 10) and a quarter. Found, it steps by its angles
again as any particle does, but the thrown move still comes first.
Thrown, it is taken back out of the cells of a building or stone head
it has come into after its thrown move (`0x4e9be0` with no turning
back, unless bit 4 at `0x18` of its row, clear for row 10), and bounces
off them after its move off its feet (the same, turning back; see "In
the air" under "People").

**What a Blast does where it comes down**, made by the spell once its
shot has landed (see "Casting"), in this order:

* **Kindling** (model 5, state 6; turn at `0x50c510`). On its first turn
  it sets alight (`0x4a7b60`) the scenery in its cell whose model has
  flag `0x20` (trees, plants, fires, wood) and no bit 2 at `0x90`, and is
  removed.
* **Debris** (model 3, as above): count 4, speed 20, and the spell's
  place (`0x57`) for the yaw and the pitch: x and z read as angles.
* **The wave** (model 78, state 1; set up at `0x50b630` with `0x7d` set
  after, turn at `0x50b740`). `0x7d` has it set people burning (below):
  a Blast's, Lightning's (`0x511ae0`), a fireball's (`0x511800`) and a
  volcano's shot's (`0x4bc660`) have it; those of a building off its
  ground (`0x406f40`), of a vehicle (`0x463780`) and of a spent angel
  of death do not. It is put on the ground, runs 3 turns
  (`0x68`), reaches 2 rings round its cell (`0x70`) and 2 more each turn
  (`0x76`), 5 at most (`0x72`). See below.
* **A flash** (model 38, state 36): on the ground, removed on its ninth
  turn (`0x6c`).

The wave goes through the cells of its rings (`0x49a2f0` with mode 2,
the same order as `0x49a3f0` gives elsewhere; the first cell of every
ring but the last comes twice, so its own cell is gone through twice)
and through the things in each that can be pushed (`0x100` of `0x10`:
people and debris among what is ported). For a person:

* its tribe's shaman and any angel of death are not thrown (and the
  wave's `0x7b`, set, has it throw people of its own tribe);
  nor is one at `0x9f` or with bit `0x20000` of `0x14`, which is not
  hurt either (not ported);
* one of the same tribe, or of none, or allied (`0x416d70`) is thrown
  only on the wave's last turn, and only the first 5 (`0x5aa5b8`) such;
  it is not hurt.

Nothing with bit `0x8000` of `0x14` is thrown or hurt (not ported).
A wave with bit 1 of `0x7a` (Firestorm's) first knocks a person it
throws off its feet: one not in state 26 goes into it (the state it was
in kept at `0x7d`, as for any change of state; see Swarm above) and is
set burning for 24 turns. Thrown: flags `0x2000` and `0x80000` of `0x0c` (and on the wave's first
turn `0x8` of `0x14`, not ported). Its distance from the wave
(`0x4503f0`), no more than `0x500` (`0x6c`), leaves `near` = `0x500`
less it; it is pushed (`0x4e93f0`, the slope-weighted step of walking)
by `0x8c × near / 0x500` the way from the wave to it, and its upward
speed gains `0x62 × near / 0x500`. A person who may be hurt is posed
(`0x4d3ea0`); if it is an enemy, in the wave's own cell and of a tribe,
and the wave has `0x7d`, it is set burning for `(r & 0xf) + 16` turns
(`0xa4`, one draw; see "Burning" under "Life"); then it loses 50 life
(`0x4da080`, `0x5aa510`). A building among the things of a cell,
and some scenery, is marked (`0x65` set, the wave's cell at `0x61`,
to be drawn shaken, see "How a thing looks"), and on the
wave's first turn (`0x7c` clear) the building is damaged unless the last thing in the wave's reach that could be
thrown was friendly: the original asks that of the thrown thing and
keeps the answer, so a building with nothing before it is damaged
even by its own tribe's wave. Then the building standing on the cell
(the one that has taken it, with flag `0x200`) is marked, and damaged
on the first turn if it is not friendly. Damaged (`0x409200`), its
`0x9e` goes up by 40 (`0x5aa50c`) and `0xaf` becomes the wave's
tribe; a cell of a building is gone through once for each time the
rings come to it, so a small hut under a Blast takes 440. A
building's turn mends it by one every fourth turn of its own
(`0x4092a0`, in every state, before its state's code); and with as much
as its row's `0x5a7256` (2000 for most, 16000 for model 10, 22000 for
the prison, 0 for models 17 and 18, which never lose wood) it loses
wood: it has its shape again (`0x498140`, holding all the wood it takes;
one that was finished is under way again, state 1, its cells taken as
those of a building being built); a prison's shape is left with no
wood. If the shape then loses 100 wood (`0x4ba2c0`) and that takes it
down a stage, those inside come out if it had a progress of 3 or more
(`0x407490`), it is scorched as a burning building is (see "Burning";
`0x40b320`, the mark's life `(r & 0xff) + 6000`) and pieces of what it
had break off gently (`0x407860` with `a5` 1, see "Pieces"). The shape
sends nobody for wood for `SW_BLDG_DAMAGE_DELAY` turns, the damage
goes down by the row's amount, and with no wood left the shape and the
building are removed (`0x4ef180`, see "Burning"). A vehicle is thrown
whatever its side, and one of another tribe loses 50 of its life
(`0x466f00`; see "Thrown and adrift" under "Vehicles"). A person
in state 26 when it has been thrown gets
bit `0x2000` of `0x10`, knocked. At the end the wave has begun
(`0x7c`); its turns go down and, while some are left, it reaches
further; else it is removed.

Of the debris ported, what a burst or a fireball's impact throws out
lacks bit `0x100` of `0x10` (the maker clears it on its pieces when it
lacks it itself) and so do puffs; a fire's smoke and the smoke of one
burning have it, and a wave throws them.

All of this comes out the same in `spawn-blast`.

**What Lightning does where it comes down** (see "Casting" for its
shot, which is sent `0x600` short of where it is cast, `0x400` up):

* **The bolt** (model 17, state 18; set up at `0x511ef0`) is put `0x400`
  above the ground. The spell gives it where it was cast at (`0x57`, with
  the height `0x400` up at `0x5b`). On its first turn (`0x511f70`) it
  makes a glare where it is (model 32, state 36, flag `0x4000` of `0x0c`,
  removed on its eighth turn, `0x6c`) and the strike (model 30, state 30)
  there, given the bolt's `0x57`. Then it strikes down the people in the
  cell of `0x57`, in the order of its list, up to `LIGHTNING_NUM_KILLS`
  and one more (`0x5aa4d4`, 16 built in; `constant.dat` does not name
  it): all but its tribe's shaman, an angel of death, or one with bit
  `0x20000` or `0x8000` of `0x14`. Each has life 0 and the bolt's tribe
  as its killer (`0xb0`, `0x4da0d0`, see "A shaman's death" under
  "Mana"), and unless it is past saving (flag `0x100000` of `0x0c`) goes
  into state 44: speed 0, flags `0x40100000` of `0x0c`. In state 44 (in
  `0x4d32b0`) it counts its stage up; at 2 it is shown struck
  (`0x4d4040`), at 18 the flag `0x100000` is taken off and it dies (state
  3). (With bit 8 of `0x89c661`, a game of several players, the player's
  shaman in state 42 dies too if the bolt is another's; not seen.) And
  the bolt is removed.
* **The strike** (set up in `0x509c10`: count `0x6c` 0, 9 points at
  `0x76`, and the game's seed as it is then at `0x72`; turn `0x511ae0`)
  counts its turns. On the first, a building in the cell of `0x57` is
  struck (`0x408cb0`, see "Burning"); the scenery there that burns (as
  for Blast's kindling) and is not burning already (bit 4 of `0x90`) is
  set alight, and with none a fire (scenery model
  10, of no tribe) is made at `0x57` and set to burn 24 turns
  (`0x4a8c60`): handed nothing, it is moved to the middle of its cell,
  keeping the height of the ground at `0x57`; and a wave, effect model 1,
  is made there. Its set-up is a Blast's wave's (`0x50b630`, the same
  turn too), and the strike then sets the same numbers again, `0x7d`
  included.

  Every turn it works out 9 points from where it is towards `0x57`:
  point `i` is `i` eighths of the way along (the distance, `0x4503f0`,
  divided by 8 and added up, in 16 bits), then `200 - 25 i` aside at an
  angle drawn (x by the cosine, z by the sine), at the ground's height
  under the strike plus `0x400 - 128 i`. The angle of point 0 is drawn
  from the strike's own seed at `0x72`, which is not moved on, so it is
  the same every turn; the others are drawn from the game's. Point 0 is
  then put back where the strike is. A streak (model 42, state 39,
  `0x511a60`: row 10, no speed, floating, no lower than the ground) is
  made at each of points 0 to 7, its velocity the way to the next point;
  it is removed on its first turn. After its third turn the strike is
  removed.

All of this comes out the same in `cast-lightning`.

**Firestorm** (model 22, state 23; set up in `0x509c10`, turn at
`0x511640`) is made where the spell comes down, with
`FIRESTORM_DURATION` on its count (`0x6c`, 300 built in, 220 in the
balance file). Every turn the count goes down, and at 0 it is removed.
On its first turn it only becomes stage 1 (`0x2d`). After that, on each
turn the count leaves a multiple of 4, it rains a fireball: two draws
put it `r % 0xc00 - 0x600` from the storm along x and then z, and Blast's
shot (model 4; see "Blast's shot") is made there. Being Blast's, it waits
above the cell the tribe last cast from until its first turn. The storm
then gives it speed 250, sets it off from that place `0x4b0` up and
sends it straight down to `0x14` below the ground there, clears bit 1 of
`0x6e` and sets bit 2 (a glow, no debris), and has it bring effect 28
handed `0x50, 8, 0x20, 0` (`0x7c` to `0x86`).

**Where a fireball comes down** (model 28, state 8; set up at
`0x511800`, which first takes bit `0x100` of `0x10` off it): a burst as
it was handed (speed `0x50`, counts up to 8, 32 pieces, from the
ground; the pieces lack bit `0x100` too, and its own count is 8); then
on a cell of sea (bit 2 of its kind's row at `0x5aa328`) a gust (model
43) where it is, else a fire there handed `1, 0, 0x20, 0` (not moved to
the middle of its cell, no mark) with bit 1 of `0x90` (no smoke), set to
burn 22 turns (`0x4a8c60`); and a wave, model 1, set up as Lightning's
but with bit 1 of `0x7a`, so that it knocks people off their feet and
sets them burning (above). After the wave, the building that has taken
its cell, if any, is struck (`0x408cb0`, set burning by the shot's tribe,
see "Burning"). The shot gives it its turn at once: the count
goes down, and it is removed when it reaches 0.

In `cast-firestorm-hut` the storm falls on a hut of another tribe: its
waves damage it, a fireball sets it burning, the damage takes a log from
it twice, and it burns down; all of it comes out the same.

All of this comes out the same in `cast-firestorm`, where the storm
rains on braves of the caster's own tribe: the waves knock some of them
off their feet and set them burning, and one stung runs into the shore
and is thrown again there.

**Flatten** (model 31, state 31; set up at `0x5126a0`, turn at
`0x512700`) is made where the spell is cast, with 15 turns to run
(`0x6c`), the ground's height there as the height to bring the land to
(`0x76`, an `i32`) and `0x1400` for its reach to grow by (`0x7a`).

* On its first turn (stage 0 at `0x2d`, then 1) its reach (`0x72`)
  becomes `0x17c` and it makes 32 sparks (model 60, state 11) where it
  is, at its height, as a levelling's (each spark's `0x57` 64 on from the
  last; the slot of the first at `0x6e`, of the next at each spark's
  `0x6e`; every fifth also gets a light, `0x4010b0`, which is only
  seen).
* Every turn it takes the grid points of the cells of rings 0 to 3 round
  its own (`0x49c7a0`, the first of each ring but the last twice). Each
  whose corner is within its reach (squared, `0x450450`) and not at its
  height is brought nearer it by the difference over the turns left,
  rounded towards 0, and kept within 0 and `0x400`. It is written
  straight into the height map: the land 6 cells round its own is queued
  to be set up at the end of the turn (`0x44ddf0`, kind 1), and jolted
  (`0x44f2f0`, reach 6), whether any point moved or not.
* Each spark leaves a trail (model 61, `0x5f` `0x30` and the spark's
  `0x57`) where it is, which unlike a levelling's stays on the ground,
  and is put on the circle of the sparks (`0x74`) round it at its height,
  its `0x57` going on by `0x5b` and its `0x59` by `0xd8`.
* Then what is left of `0x7a` over the turns left is added to the reach
  and to the circle, and taken from `0x7a`; and the turns left go down.
  At 0 the sparks are removed, and so is it.

All of this comes out the same in `cast-flatten`.

**Erosion** (model 23, state 24; set up at `0x509c10`, turn at
`0x50ff30`) is made where the spell is cast, with 64 turns to run
(`0x6c`). Each turn the turns left go down; at 0 it is removed.
Otherwise it takes its own half cell, rounded down to a grid point
(`& 0xfefe`), and moves it by `(draw & 7) - 4` half cells along x, then
along z (two draws), and wears the land away about there (`0x4983a0`,
reach 4):

* It takes the 8 by 8 grid points from 8 half cells before the place,
  each its height `<< 16` (signed). A point no higher than the highest
  yet and at 0 or below counts as `-0x320000`. If the highest is not
  above 0, that is all.
* Each point but those at the edge falls to the steepest of its eight
  neighbours, taken in the order up, left, right, down, then the four
  corners, a fall to a corner counting `0xb505 >> 16` of it; ties go to
  the first. The steepest starts at `-99999` with the point above, so a
  point that falls nowhere keeps that.
* Water gathers from the highest height down, in bands of `0x20000`
  (from the highest while the top of the band is 0 or more): each inner
  point in the band whose fall is not below 0 adds its own water and 1
  to the point it falls to. The most water any point has is noted.
* Each inner point above 0 that falls loses height. If its water is 2
  or more: `(water << 16) * (2^32 / (most << 16)) >> 16`, plus `0x8000`,
  times its fall `>> 16`, times 50000 `>> 16`, times
  `(draw & 0x7fff) + 0xc000` `>> 16`. Always: its fall times 4000
  `>> 16`, times another such draw `>> 16`. Both are taken off it, and
  the second times `0xc000` `>> 16` is put on the point it falls to.
  The products are taken 64 bits wide, each `>> 16` of them back to 32.
* The heights, any below 0 as 0, are written straight into the height
  map `>> 16`; the folds are not touched until the land 6 cells round
  the place is set up at the end of the turn (`0x44ddf0`, kind 1). It is
  jolted (`0x44f2f0`, reach 6).

All of this comes out the same in `cast-erosion`. It has the
original's query marker (type 10, model 3; made at
`0x504060` from `0x47ae00`): the interface makes one for the thing or
cell under the mouse, as the viewing player's tribe, and a brave walks
under the recorder's pointer. It is not the simulation and draws
nothing, but it takes a slot. `play` gives our world the ones the
recording has.

**Land bridge** (model 24, state 25; set up in `0x509c10`, turn at
`0x50ee00`) is made where the shaman stands as she casts, with the place
it was cast at at `0x57`; its count (`0x6c`) starts at 0 and goes up by
1 each turn.

* On its first turn it notes where it is (`0x72`) and where it was cast
  at (`0x76`), and the grid points of both in half cells (`& 0xfefe`;
  `0x8a`, `0x8c`). It goes along z (`0x86` = 1) if those are no further
  apart along x than along z (each the short way round), else along x.
  The rows it raises are a grid point apart along that way: `0x7a` is 2,
  -2 or 0 half cells, the way's sign. Along the other it drifts by the
  difference of the two places there (an `i16`, the short way round)
  over the rows (half the half cells along the way, if any; `0x82`), and
  each row is to be higher than the one before by the difference of the
  ground's heights at the two places over the rows (`0x7e`). It sets
  `0x8e` and does nothing more.
* On each turn after (`0x50f010`) it goes from the grid point it was
  made at, starting at the ground's height there: each row is four grid
  points across, one before the way and two after (along x if it goes
  along z, else along z), each raised towards the row's height. Then
  the height goes up by `0x7e`, the place along the other way drifts by
  `0x82` (an `i16`, rounded down to a grid point), and it steps `0x7a`
  along the way; once it is at the grid point it was cast at along the
  way it raises that row too and stops.
* A grid point is raised (`0x50ecc0`) thus. Dust (model 3, set up at
  `0x50bf60` as a spell's debris is, but for 2 turns) is made there at
  the ground's height. The height to raise it to is no lower than
  `0x5a`, and no further from where it is than `LAND_BRIDGE_MAX_CHANGE`
  (`0x5aa518`, 256). If that is not where it is (and `0x8e` is set or
  the point is 2 or more), it is brought nearer by the difference over
  `LAND_BRIDGE_DURATION` (`0x5aa5a8`, 64) less the count, rounded
  towards 0, and kept within 0 and `0x400`. It is written straight into
  the height map: the land 2 points round is queued to be set up at the
  end of the turn (`0x44ddf0`, kind 1), and jolted (`0x44f2f0`, reach
  2).
* When the count reaches `LAND_BRIDGE_DURATION` less 1 it is removed,
  after that turn's raising; on that last turn each point is brought all
  the way.

All of this comes out the same in `cast-landbridge`.

**The view shaken.** An earthquake, a volcano, the arena of Armageddon
and the island of Atlantis coming up shake the player's view: each turn
they raise `0x89ce82` to their own amount, if that is more, and set
flag `0x40` of `0x89c665`. An earthquake's is the sine (`0x5ddde8`) of
its turns left `t`, or 120 less them past 60, times 512 over 120, by
256 (`0x50da36`); a volcano's the same with 160 and 80, by 128
(`0x50e0ff`); the arena's `0x10` while it rises (`0x477d50`); the
rise's by its turns `t` (`0x6c`, after counting it): `t × 32 / 0x22`
below `0x23`, `0x20` to `0xce`, then `(0x113 − t) × 32 / 0x45`. Each
frame (`0x47f6d0`) the jolt of the frame before is taken off the view
and the flag moves to `0x20`; `0x47f510` then draws, by the generator
`x × 0x24a1 + 0x24df` turned right 13 seeded by `0x89d178`, a jolt of
up to the amount along x and z (half of it either way, `0x89ce83`,
`0x89ce84`) and, if the amount is 16 or more, a turn of up to a
sixteenth of it (`0x89ce85`, half of that either way), puts it on the
player's view (`0x1c`, `0x1e` and `0x2a` of its record) and clears
the amount. Ours: `World::shake`, 0 at the start of each turn, and
`poptb/src/camera.rs`, which jolts the camera so on each frame drawn,
seeded by the frame.

A trigger that copies an earthquake out makes one before it writes the
template over it, and so draws for the way it splits the land, though
the template's way is what stays (level 21).

**Earthquake** (model 26, state 15; set up at `0x50d910`, turn at
`0x50d9a0`) is made where the spell comes down, with 120 turns
(`0x6c`), its half cell rounded down to a grid point (`0x72`) and a draw
`& 3` for the way it splits the land (`0x74`). Each turn the turns go
down; at 0 it is removed.

* Every 32nd turn (`0x6c & 0x1f` = 0) each building (type 2, not model
  18) in the 16 by 16 cells from 8 before its own (rows along z, then
  x) draws; at `& 0x7f` of 19 or less the people inside are put out
  (`0x407490`) and it is shaken: an effect 14 is made at it (see "Shaken
  by Earthquake" under "Building").
* With 60 turns left the land splits. Half of the square 20 grid points
  either way round it sinks: the half towards -z for way 0, +x for 1,
  +z for 2 and -x for 3 (rows along x, from the lowest z). Each point of
  it nearer than `0x1000` (`0x450370`: in half cells, the short way
  round, times 256, square-rooted) has debris thrown up from it (model
  3, at the ground's height, 4 turns) and sinks by `(0x1000 - distance)
  * 600 / 0x1000`, rounded towards 0, kept within 0 and `0x400` and
  written straight into the height map.
* Along the edge of that half, 2 grid points wide and 10 long (from 10
  points before the quake's along it, and from 2 before it across), each
  point whose cell is not sea gets a crack (model 40), then draws: if
  even, the cell land all over (no bit of `0x3c` in its kind's row), and
  the point at either end of the side away from the quake (ways 0 and
  1) or nearer it (2 and 3), a vent (model 34) opens there too, its
  heating cut to an eighth (`0x70`, 24 turns).
* The crack's block is to cool (`0x4509d0`, kind 2; see "Cooling"), and
  the land 10 round the quake is set up at the end of the turn and
  jolted (flag 1).

**A crack** (model 40, state 38; set up at `0x5134c0`, turn at
`0x513570`) lies on the ground and holds its cell's steepness at `0xc4`
(flag `0x4000000`); the land round it is set up again (reach 1). Each
turn, while the cell is held, it cools by 2; at `0x7e` or below it is
`0x7f` and the crack is removed. The land round is set up again; and
while it is hotter than `0x9f` what is in its cell is jolted with flag
2, scorching any person there.

**A vent** (model 34, state 33; set up at `0x512a00`, turn at
`0x512a60`) lies on the ground, reaches 3 cells round (`0x74`), heats
for `0xc0` turns (`0x70`) and keeps what it has heated the land by
(`0x76`). While it heats (stage 0 at `0x2d`) its turns go down, and
when they are gone or it has heated by more than `0x20000` it cools
(stage 1) for 16 turns, starting that turn.

* Heating, its own cell is 8 hotter (held, at most 255) and 1 higher
  (at most `0x400`), the land 3 round set up again and jolted with
  flags 1 and 2. Then each cell within its reach as the turn began, row
  by row along x, that is hotter than `0xc4` draws; at `& 0x7f` = 0
  another draw picks what it throws up in the middle of the cell, at
  the ground's height, for 8 turns: model 64 if odd, else a gust (model
  43). If the cell is the lowest of the nine round it (as last set up)
  it is 10 higher and the vent's heat 8 less; else it is 2 lower and 8
  less, and the lowest round it is `0x20` hotter, 4 higher and `0x18`
  more, and the vent reaches at least as far as that cell (the further
  of along x and z, the short way round). Each cell changed is held and
  the land 2 round set up again. A cell `0xa0` or hotter is jolted with
  flags 1 and 2.
* Cooling, each cell within its reach `0x80` or hotter is 8 cooler and
  the land 2 round set up again. When its turns are gone its block is
  to cool (kind 2) and it is removed.

All of this comes out the same in `cast-quake`, where the land splits on
turn 159 beside the shaman's braves: the cracks scorch three of them,
who run about on fire, and a vent opens at one end, throwing up two gusts
and a model 64.

**Volcano** (model 15, state 16; set up at `0x509c10`, turn at
`0x50e060`) is made where the spell comes down, with `0xa0` turns
(`0x6c`), and works from its half cell rounded down to a grid point.
Each turn the turns go down; at 0 it is removed. For its first 80 turns
it only rumbles (sounds and the screen shaking, which are the
interface's), and in its last 20 it does nothing. In between, on the
`n`th turn it works (1 to 59):

* Each grid point of the 14 by 14 from 14 half cells before its own
  that is nearer than `0xa00` to it (`0x450370`) is brought nearer the
  cone's height there by the difference over `60 - n`, rounded towards
  0, kept within 0 and `0x400` and written straight into the height
  map. From `0x500` out the cone falls straight from `0x400` to 0 at
  `0xa00`, and a point is only ever raised to it; within that it is
  `0x400` times the cosine of the way in from `0x500` (a quarter turn
  at `0x280` in), and 1 nearer than that, and a point is raised or
  lowered to it.
* From turn 25 to 50 it throws a rock (scenery model 13) `0x600` to
  `0x9fe` away; from 35 to 70 a shot (model 8, `+100` high, or a few of
  model 7) up to `0xfe` away; and from 40 on a model 64 that flows (bit
  `0x400000` at `0x10`). Two draws give how far (`& 0x1ff` or `& 0x7f`,
  doubled) and which way (`& 0x7ff`, `0x4e6a70`). For the shot a third
  draw `& 7` says what: 2 or 3 a bomb (model 8), 0 or 1 as many cinders
  (model 7) as a fourth `& 7`, else none. The model 64 lies on the
  ground for 8 turns. See below for the rock and the shots.
* On turn 30 each person in the 6 by 6 cells from 3 before its own (but
  its tribe's shaman) is scorched (flag 8, `0x4da0d0`), and each building
  there falls (state 3, stage 1). Nothing else there is touched: the
  trees are not scorched.
* From turn 30 on its own cell is 10 hotter (held, at most 255). Then
  each of the eight round it (`(-1, +1)`, `(0, +1)`, `(+1, +1)`,
  `(+1, 0)`, `(+1, -1)`, `(0, -1)`, `(-1, -1)`, `(-1, 0)`) and last its
  own that is lower than `0x3b0 * (n - 30) / 30` is raised to
  that and is `0x10` hotter, held. On turn 30 a vent (model 34) opens
  where it is, and a model 35, which is gone as soon as it is made.
* The land 7 round it is set up at the end of the turn and jolted
  (flag 1).

**A rock** (scenery model 13; set up at `0x4ed8a0` and `0x4a5ef0`, turn
at `0x4a6480`) is made at the volcano's height in the middle of its
cell, owned by nobody, rolling (state 7), which draws its speed (`0x5f`,
`0x80` and `& 0x7f`, `0x4a6210`). The ground being new under it
(`0x4a80b0`), on ground too steep it slides (`0x80000` of `0x0c`) and
enters state 7 again, drawing its speed again; otherwise it lies on the
ground; on the ground where none can stand, it sinks (state 2). Then it
is put at a spot of its cell by the next two draws (`& 0x1ff`, x then
z), peeked at without being drawn, and slides if that is too steep.
Too steep for a rock (`0x4e90e0`) is the highest corner of the
triangle under it more than 24 above the lowest (`0x44f750`).

Its row of movement (11 of `0x5a7b94`) has pace 4, step 192, fall 512,
pull down 32 and slowing 8 on a cell of land all over, or 72 on any
other kind of cell (`0x5aa328`), the sea among them. Rolling, it moves
(`0x4e7a80`): not sliding, it heads at its speed for the corner of the
map at height 0 (its `0x57`, never set), keeping its last rise or fall
and half the step, less the pull down, and is slowed by 2; on the
ground it neither rises nor falls. Sliding, on the ground it bounces
when it came down faster than 64, is pushed downhill (`0x4ebc20`) and
slowed; in the air it is pulled down and slowed by 2; where it can lie
it stops sliding once no faster than its pace. Then, on the ground and
not sliding, it keeps 22 32nds of its speed, and at 2 or less lies
still (state 1) for `0x80` turns (`0x7c`). Lying, at sea level the
ground counts as new under it; at 0 turns it is gone. Sinking, it lies
again where there is ground to stand on, and otherwise goes 64 down,
gone 192 under the ground. Thrown, it is backed out of the cells of a
building or stone head it has come into after its thrown move, and
sliding, after its move, turning back (`0x4e9be0`, as a piece; see "In
the air" under "People"): in `cast-volcano-hut` rocks the volcano throws
up bounce off a hut, and come out the same. A wave throws a rock as it does debris (flags `0x2000` and
`0x80000`; it has bit `0x100` of `0x10`): the throw is added to its
velocity, and while the flag stays, its mover first moves it by that
velocity, kept within its row's limits and no lower than the ground,
and its upward speed falls by 32. Only lying still does it lose the
flag (`0x4a80b0`), to slide off again, rolling, which draws its speed
anew. Earthquake and Volcano jolting the land make the ground new
under it as they do under timber.

**A volcano's shots** (type 8, models 7 and 8, state 7; set up at
`0x4bc500`, turn at `0x4bc660`) draw how fast they go (`0x5f`, `0x60`
and `& 0x7f`), which way (`& 0x7ff`) and how fast they rise (`0x100`
and `& 0x7f`); a bomb then starts 100 higher. Each turn (stage 1 at
`0x2d` after the first) a shot rises by 32 less and moves by its
velocity (`0x49`). Under the ground it is put on it and comes down
(stage 2; the turn after, it is removed): it makes kindling (Blue),
debris for cinders or for a bomb an ember (model 66, 16 turns; Blue), a
wave as a Blast's (of its own tribe), and on the ground a scorch (model
62, 14 turns, for cinders) or a blaze (model 63, 16 turns), both Blue.
In the air it leaves four things behind it, each half its velocity
further back along x and z, the first higher by half its fall and each
after by `0x10` less than that: debris for cinders, for a bomb embers
with no turns. Models 62, 63, 64 and 66 only count down their turns.

The volcano itself, the cone, the mouth, the vent, the rocks, the shots
and the flowing fire come out the same in `cast-volcano` until turn 216,
where the people the shots hurt die otherwise.

**Convert** (model 73, state 60; set up at `0x5122e0`, turn at
`0x512350`) is made where the spell comes down with 18 turns (`0x6c`),
22 for a computer player's tribe (`0xc1f` 1). Each turn:

* The turns go down, if not 0.
* On every eighth turn of its own (`0x2e & 7` 0), if its tribe has no
  more than 199 people (`0x91d`), it looks through the cells within 2
  of its own (3 for a computer player), a row along x at a time from
  the lowest z, each cell's list from its head, at every wild man (type
  1, model 1). One whose cell passes `0x518200` with anything but 4
  (that is, a building stands in it, it has flag 4, or it is land all
  over) is a candidate, and the nearest (`0x450450`, the first of
  equals) is kept. One in a cell that gives 4 (not all land) is put in
  state 8 if he is not in it already (leaving his state and entering
  that one as ever, unless he is past saving), at stage 3 (`0x2d`), with
  flag `0x40000000` of `0x0c`; one already in it is put at stage 3 so,
  unless he is at it. With a candidate, the turns go back to 18
  (for a computer player too) and he is converted (`0x4d7fd0`): a brave of the tribe is made
  where he stands (`0x4ed8a0`), facing his way (`0x26`); unless bit 2 of
  his `0x7f` is set (he is spared, below), the brave gets flag `0x40000`
  of `0x10`;
  a halo (model 58, of no tribe) is made there, with the brave at
  `0x72`; a record is noted for the interface; and he is removed
  (`0x4d4b50`, which counts the wild men down). With bit `0x40` of the
  tribe's `0x941` (not seen) the turns go to 0 instead.
* With no turns left it is removed. Otherwise four sparkles (model 60,
  state 47, of its tribe) are made, each `0x500` from the middle of its
  cell a drawn way (`& 0x7ff`, `0x4e6a70`), `0x18` below the ground
  there, for 4 to 7 turns (a second draw, `& 3`, only if one was made).

So it lasts as long as it keeps finding wild men, and converts one at
most every eighth turn.

**Invisibility** (model 13, state 14; turn at `0x50a89d`) is made where
the spell comes down and works on its first turn, the turn after: it
picks (`0x515e30`, below) up to `INVIS_NUM_PEOPLE` (`0x5aa4d8`; 6 in
the balance file, 10 before it is read) of its tribe's people
but the shaman that are not invisible already (`0x50d890`), and makes
each invisible (`0x50d8c0`): flag `0x1000` of `0x10`, and `0xa3` set
to `INVISIBLE_COUNT_X8` (`0x5aa4f0`, 180); the rest is how it is drawn, by whether the one
playing here owns it. With any made so a sound is played. Then it is
removed.

At the end of an invisible person's turn (`0x4d3ba4`), every eighth
turn of its own (`0x2e & 7` 0) `0xa3` goes down, and at 0 the flag is
cleared, so it lasts 1440 turns. An invisible person does not watch for
enemies (`0x4d44e0`) unless told to fight by an order of kind `0x1c`,
and is no one's enemy when they look about them (`0x51eab0`) or choose
whom to go for (`0x51c4c0`); further readers of the flag (the computer
players, buildings, the shaman's and preacher's ways) are not ported.

**Shield** (model 82, state 68; turn at `0x50aed7`) works the same way
on its first turn: up to `SHIELD_NUM_PEOPLE` (`0x5aa4dc`, 6) of its tribe's people that
are not the shaman, the angel of death or a wild man, are not shielded
already and have neither flag `0x800` nor `0x4000` of `0x10`
(`0x5156b0`) are shielded (`0x5156f0`): flag `0x8000` of `0x14`, and
`0xa5` set to `SHIELD_COUNT_X8` (`0x5aa4f8`, 180). It is then removed. At the end of a
person's turn, after the invisibility, `0xa5` goes down every eighth
turn of its own as `0xa3` does, and at 0 the flag is cleared.

A shield keeps off:

* What a spell does to life: taking life (`0x4da080`) does nothing to
  one shielded unless its last argument is set, as it is for blows in
  a melee (`0x4a3a52`) and a hard landing (`0x4e73b1`), but not for a
  wave (`0x50baac`), a swarm's sting (`0x51063c`) and the rest.
* A wave: one shielded is neither thrown nor hurt (`0x50b8df`).
* A whirlwind, which does not catch one shielded (`0x50f6f5`).

A shield also sends off again the shot of a spell that comes down in
its cell (below). The readers of the flag among the computer players and
buildings are not ported.

**Bloodlust** (model 87, state 72; turn at `0x50af29`) is a spell of
the second sort, which the cheat packet does not give; the debug packet
`0x86` makes its effect. It works as Shield does on its first turn: up
to `BLOODLUST_NUM_PEOPLE` (`0x5aa4e0`, 6) of its tribe's people that
are not the shaman, the angel of death or a wild man and are not in a
bloodlust already (`0x515650`) are taken, and get flag `0x80000` of
`0x14` with `0xb1` set to `BLOODLUST_COUNT_X8` (`0x5aa508`, 180). It is
then removed. At the end of a person's turn, after the shield, `0xb1`
goes down every eighth turn of its own as `0xa3` does, and at 0 the
flag is cleared. One in a bloodlust:

* walks twice as fast: wherever a person's walking speed is drawn, the
  draw is doubled when the flag is set;
* strikes `BLOODLUST_DAMAGE_X` (`0x5aa5ac`, 3) times as hard in a
  melee;
* loses less: what taking life (`0x4da080`) takes, and what burning
  takes each turn, is shifted right by `BLOODLUST_HEALTH_X`
  (`0x5aa5b0`, 3).

`BLOODLUST_SW_BLAST_X` (`0x5aa5b4`) is read from the balance file but
used nowhere.

**Teleport** (model 88, state 73; turn at `0x515180`) is of the second
sort too, and made with the debug packet. It is made on the ground. Each
turn its count at `0x6c` goes up. On the first it makes a beacon (model
72) where it is. From the eighth to the twelfth it brings its tribe's
shaman if the ground it stands on is at least `0x334`, `0x268`,
`0x19c`, `0xd0` or 0, for each of those turns in order (a jump table at
`0x51561c`, indexed by the bytes at `0x515638`); so the higher it is,
the sooner, and after the twelfth it would wait for good.

To bring her (the tribe's shaman at `0x89da65`; with none it is just
removed) it throws up 81 pieces of debris (model 3, set up at
`0x50bf60`) round where she is: nine by nine, each two draws, `& 0x1ff`
into her cell along x and then z, on the ground there. Then:

* She is taken out of the building or vehicle she is in (`0x9f`) and
  put on a building in the cell she comes to (not ported).
* With flag `0x20000` of `0x0c` (on her cell's list) she is moved to it
  (`0x4ee580`), height and all.
* She is to rest in its cell (`0x68`, the middle), on no spot (`0x82`).
* Unless flag `0x100000` of `0x0c` is set, her state is set straight to
  her kind's default (10; 39 with bit 2 of `0x89d17c`), the old one
  kept at `0x7d`, without what going into a state does.
* She stops (`0x4d4ee0`), is sent straight to where she is
  (`0x4e9dd0`), her route given up (`0x4ea460`), and aims the way she
  heads (flags `0x80` and `0x1000` of `0x0c`, `0x57` from `0x5d`).
* A vehicle of type 4 in her cell that is empty or has one of her
  tribe in it takes her in (`0x4657d0`; not ported).

The Teleport is then removed.

The **beacon** (model 72, state 59; turn at `0x514f60`) starts at height
`0x800`. On its first turn it makes 42 **motes** (model 70, state 57;
set up at `0x514c90`, turn at `0x514d00`) where it is, for each angle up
(`0x7a`) from `0xaa` below `0x400` in steps of `0xaa`, each angle round
(`0x78`) from 0 below `0x800` in steps of `0x155`, each going round it
(`0x6e`) at `0x200` (`0x76`); how each looks is drawn from the other
seed (`0x89bc72`). Each turn it comes down `0x100`; once less than 2
above the ground it makes a **ripple** (model 69) where it is, every
turn, until it is more than `0x1fe` below the ground and is removed.

A mote whose beacon is there (and not being removed) is put `0x200`
from it: with `a` its angle up less `0x200`, out along the ground by
cos `a` × `0x200` (`>> 16`) the way of its angle round (x by the cosine,
z by the sine), and up by sin `a` × `0x200` `>> 17`; its angle round
then goes on `0x40`. On its first turn without it, it draws how fast
along the ground (`0x60` and `& 0x7f`, at `0x5f`), which way (`&
0x7ff`, at `0x5d`; x by the sine, z by the cosine), and how fast up
(`0x100` and `& 0x7f`). Each turn after, it falls `0x20` faster and
moves; once below the ground it is removed.

A ripple (state 56; set up at `0x514970`, turn at `0x5149f0`) keeps the
grid point of the half cell it is made in (`0x72`), a ring (`0x75`, 1)
and a rise (`0x76`, `0x40`). For each of its first nine turns, if its
ring is not 1 it lowers that ring by the rise; for the first eight it
then goes out a ring, the rise `8` less, and raises that ring by the
rise, only where a point is above 0. Ring `n` is the points of the
square from `n + 2` before its point to `n + 1` after, nearer than
`0x200 × n` (`0x450370`); those within `0x1ff` of `0x100 × n` are moved,
but each is kept within 0 and `0x400`, written straight in. Then the
land `n + 2` round its point is set up at once (`0x44ddf0` and
`0x44df40`). On its tenth turn it is removed. While it works it sets
`0x88f000` to 3, which only the drawing reads.

**Ghost army** (model 12, state 13; turn at `0x50d1a0`) is of the
second sort as well, made with the debug packet. Each turn its count at
`0x6c` goes up. On the first it throws up 81 pieces of debris in its
cell as Teleport does round the shaman. On the fifth:

* Unless its tribe is a computer player's (`0xc1f` 1), it looks through
  the lists of its own cell and the eight round it for people of its
  tribe, and takes the highest of their kinds' bytes at `0x1d` of the
  people table (`0x5a7081`: brave 1, warrior 2, spy 3, preacher 4,
  firewarrior 5, shaman 6), and the first kind with that byte. With
  none, braves.
* Braves make 6 ghosts, warriors, preachers, spies and firewarriors 3,
  the shaman 1.
* If that and the tribe's ghosts (`0x9ed`) come to 61 or more, then for
  each over 60 it goes through the tribe's list of people (`0x881`, the
  last counted first) for the ghosts that are not dying, and of the
  braves, the shaman and the rest takes the one furthest from it
  (`0x450590`: the squares of the half cells between them, the short
  way round; the first of equals, and none at 0). The brave, or else the
  shaman, or else the other, is put straight into state 3, unless past
  saving (flag `0x100000` of `0x0c`).
* Each ghost is made two draws (`& 0x1ff`) from `0x100` before it along
  x and then z, and gets flag `0x800` of `0x10` (and, of the player's
  tribe, bit `0x40` of `0x36`, for the drawing).

It is then removed. At the end of the turn (`0x4ecac0`) a ghost is
counted at `0x9ed` of its tribe and nowhere else: not with the people
of its kind, nor everyone (`0x91d`), and it brings no mana
(`0x41af80`). Standing at ease, a ghost does not count up `0x87`
(`0x4d73fe`; nor does one with `0xaf` set). The flag has some 45 other
readers, none of them ported: how a ghost watches for enemies
(`0x4d46f6`), dies (`0x4d4c04`, making a model 32 instead of a soul;
`0x4d8fc8`, removed at once), is converted, hurt or thrown, and the
like.

**Hypnotise** (model 16, state 17; set up at `0x50e9e0`, turn at
`0x50ea60`) is moved to the middle of its cell, on the ground. Each turn
its count at `0x6c` goes up; on the fifth it picks (`0x515e30`, below)
up to `HYPNO_NUM_PEOPLE` (`0x5aa4cc`; 6 in the balance file, 10 before
it is read) round it that pass `0x50eab0`: a person, not the shaman,
the angel or a wild man, not invisible, and of another tribe, or of its
own and hypnotised with `0xac` at 0. On the sixteenth it is removed.

To each taken (`0x50eb00`):

* A ghost is removed at once.
* One of another tribe is made anew (`0x4ed8a0`) of the same kind,
  where it stands and facing its heading, in the Hypnotise's tribe,
  with flag `0x4000` of `0x10`, `0xac` set to `HYPNO_COUNT_X8`
  (`0x5aa4f4`; 55, 25 before), and `0xad` the tribe it was of (or, if it
  was hypnotised already, its `0xad`). Its life (`0x6e`), the most it
  may have (`0x6c`) and its wood (`0x78`) are copied over, and the old
  one gets bit `0x40` of `0x14`, so that the picking removes it once all
  are done. The interface is told of it (`0x892443`).
* One of its own tribe hypnotised with `0xac` at 0 is made anew the
  same way, but not hypnotised.

At the end of a hypnotised person's turn (`0x4d92b0`, before the
countdowns of the charms): if the tribe it was of has `0x949` set (as a
tribe out of the game does; read here as not in play), the flag and
`0xac` are cleared. Otherwise on every eighth turn of its own `0xac`
goes down, and at 0 it is made anew in the tribe it was of, the same
way, and removed; if none could be made `0xac` is put at 1. For a
computer player's tribe the one made is also set to work (`0x4f6020`,
`0x43b2a0`; not ported). What else hypnotised people do differently
(the readers of flag `0x4000`) is not ported.

**Picking people** (`0x515e30`, given a tribe, a place, how many, how
many cells across, and a test and a deed): it goes through the cells,
that many across round the place's own (a row along x at a time from
the lowest z, each cell's list from its head), and strings each that
passes the test into a list through `0x74`, the last found first. Each
in the list has its distance from the place (`0x4503f0`) kept at
`0x87`. Then, as many times as it is to take (or as are in the list),
the one in the list not yet taken (bit `0x10` of `0x14`) nearest
(least, the first of equals) is taken. The deed is done to those taken,
in the list's order; then everyone in the list has `0x87` set to 0
(how long a person has stood idle), and is no longer taken, and one
with bit `0x40` of `0x14` is removed (not seen). It gives how many it
took.

**Angel of death** (model 19, state 20; set up at `0x5121c0`, turn at
`0x512240`) counts its turns at `0x6c`. On its first it sends down a
beacon (model 72, as Teleport's) where it is, kept at `0x6e`. Once that
beacon is gone it makes the angel there (a person of model 8, below) and
is removed.

Made (`0x4d23d0`, case 8), the angel is held (flag `0x4000` of `0x0c`)
and faces, heads and aims a way drawn `& 0x7ff`. It is not counted
as it is made; at the end of the turn (`0x4ecac0`, at
`0x4ecf02`) it is counted with its tribe's angels, as any other kind.
Going into state 28 (`0x4d2e3b`) it is at stage 0 with nobody killed
(`0xb2`), `AOD_DURATION` turns left (`0x97`; `0x5aa5a4`, 2500) and the
speed and height it makes for (`0x68`, `0x6a`) taken from where it was
to rest. Its fields from `0x8b` to `0x9a` are its own and not orders:
`0x95` breath, `0x97` turns left, `0x99` climb, `0x93` spent (1) and
struck (2); and `0x67` how it flies, `0x83` how high it hovers, `0xa8`
its step, `0xa9` its hovering, `0xaa` its count.

Its turn (`0x4db980`) first keeps the figure that shows it, a thing of
type 6, model 8 (turn `0x4fa8f0`, which does nothing in state 9), held
at `0x7a` and made anew should it be gone. Its model (`0x33`: 69 flying,
62 swooping), tilt (`0x6c`) and roll (`0x6e`) are the angel's to set.
Then:

* At stages 0, 10 and 13 it stops and goes to the next stage.
* With a route its life is kept at 16000; otherwise its turns left count
  down. Its life down to 2 or less, it is spent. Its breath counts down.
* Struck, it goes to stage 16 unless busy; thrown, to stage 2.
* Two angels (`0x4e0830`): attacking another, it closes in for `0x80`
  turns, going round the way the other does not (`0xaa` the other's
  less 1, no draw), at the other's height and `0xc00` from it. High
  enough, and with the other on its feet, it makes for the place that
  far from the other, `0x38` round from the side it is on (one way if
  `0xaa` is 0, else the other), at `0x3c` (`0x6e` at one going `0x20`
  or faster); within `0x437` of there it breathes fire for 3 turns on a
  draw `& 0xf` of 1. It swoops at 200 without scattering anyone, and
  within `0x137` the two clash: each takes from the other as much life
  as it has itself (a half as `BLOODLUST_HEALTH` says from one in a
  bloodlust), and with unequal lives each is the other's killer. The one
  with no more life than the other is spent, both with as much. The
  other is thrown, flung 800 the way this one faces and `0x8a` up; with
  as much life this one too, the way the other faces. Each thrown counts
  as one killed (`0xb2`). This one pulls up carrying nothing.
* A spent angel with turns left, on a turn it looks to its end, breaks
  its figure into the pieces of its model (`0x407860`), sends out a
  wave (`0x50b6f0`: 3 turns, 2 rings, 5 at most, `0x62` up, `0x8c` away)
  and goes to stage 8. The pieces start from the pose the figure was
  last drawn in, which goes by the frames drawn, so `pop-sim` does
  not match them, and `pop-oracle play` takes how they start from the
  recording (`angel-angel`).
* Its stage, switched on stage less 1:
  * Stage 1 rises 100 above the ground, throws up two pieces of debris
    within `0x280` of it (a draw `& 0x7ff` for the way and one
    `% 0x280` for how far; `0x28` below the ground, `0x12` turns), and
    goes to stage 9 the same turn.
  * Stage 9 shows it to the player at this machine. Step 0: it flies at
    `0xa0`, `0xb00` high, to `0x1a00` to the right of where the player
    looks from (kept on the figure at `0x4f`, `0x5f`), for up to `0x78`
    turns; within `0x237` it hovers, and it flies off should the player
    look from elsewhere, the turns run out, or it be over `0x3000` away.
    Step 1: it hovers `0x20` turns, turned to the player, with breath
    put at 4 while 10 to 18 are left; then, within `0x20` of the height
    it makes for, it flies off. Step 2: it turns a sixth or a third of
    a turn (by its age) and flies on for `0x20` turns at `0x300` high.
    Step 3 goes to stage 4.
  * Stage 2 hovers about (how it flies 1, `0x28` turns, climbing by
    `0x10`, `600` above the ground at `0x83`). Every 8 to 15 turns
    (`0xaa` counted down from a draw `& 7` and 8) it heads a new way (a
    draw `& 0x7ff` at `0x5d`), and each turn a draw `& 0x3f` of 1 has it
    breathe fire for 3 turns. Then it goes to stage 4.
  * Stage 4 picks whom to hunt. It hovers (how it flies 1). If another
    tribe has an angel (the count at `0xa37` of its record, `0xa27` plus
    twice the model), it takes the nearest angel of another tribe (the
    list at `0x890324`); else the nearest person of the other tribes it
    is not allied to and may see, through each tribe's list (`0x881`,
    the last counted first): not in state 23, with life, without flag
    `0x10000` of `0x0c`, not invisible (`0x10` of `0x11`), not a spy
    disguised as its tribe. The first of equals (`0x4503f0`) is kept.
    Its place goes to `0x4f`, and it hunts there at stage 5; with nobody
    it goes to stage 2. (With a route, `0x63`, it would take the thing
    at `0x1c` of the record of tribe 0, or 1 for tribe 0's angel: not
    seen.)
  * Stage 5 hunts about that place, `600` above the ground. Step 0
    (`0x4dd7a0`): fresh, it tries eight ways, `0x38` apart from `0xe3`
    left of the way there; along each (`0x4dda20`) it takes eight steps
    of `0xc0`, sums how much higher what stands there is than it, plus
    `0x2000`, and keeps the step where that rises most steeply (by the
    angle of the rise over the distance gone, the last of equals). It
    takes the way with the least sum, a later equal one only on a draw
    `& 0xf` of 0; if all are as good, the place `0x600` away the way
    there and a draw `% 0x1c7` less `0xe3` round. It flies there (how it
    flies 2, speed `0x11` making for `0x68`), to `300` and a draw
    `& 0xff` above what stands highest there (`0x44e860`: the ground,
    and half the height of the model, `0x28` of its record at `0x33`,
    as it is in the bank and not scaled, of the building standing in
    the cell, flag `0x200`, or else of the first in the cell's list of
    its scenery whose model's flags at `0x5a79c4` lack `0x10000`), and once within `0x137` on
    both axes, step 1 (`0x4dab60`): it hovers about (how it flies 0,
    making for 4, climbing by `0x10`, `0x83` above what stands where it
    is) for `0x18` turns, its route given up and its aim its heading,
    turning `0x38` a turn towards `0x71` to one side or the other of it
    (by bit 4 of its age). Then a draw `& 0x3f` of 1 has it breathe fire
    for 3 turns, and it looks for a victim (`0x4dac20`, kept at `0x72`):
    with one it goes to stage 6; else to stage 5 again if `0x4f` is
    `0x438` or more away on either axis, or stage 2.
  * Looking for a victim (`0x51d0b0`, as the angel searches) goes
    through the cells 12 half cells about its own along each axis, a
    cell every two, row by row: the people there of other tribes it may
    see, as at stage 4, not inside, and the buildings of other tribes
    with someone in them (`0xa6`), 64 at most. The nearest first (the
    first of equals), the nearest person within `0x480` is taken.
    Otherwise it takes the first of the angels, then the shamans, the
    firewarriors, the other people, and the buildings, that does not
    have enough set on it (flag `0x100000` of `0x10`), or failing that
    the first of them, and one more is set on it (`0x51fe40`). A
    building gives the first of those in it.
  * Stage 6 attacks its victim (`0x72`). Gone, or inside (flag
    `0x800000` of `0x0c`) where no building stands, the victim is lost.
    Otherwise, by its step:
    * Step 0, closing in: a draw `& 0x3f` of 1 has it breathe fire for
      3 turns. Then `0x4dada0`: fresh, it holds the way it faces (how it
      flies 0), climbs by `0xc`, waits `0x20` turns (`0x70`) and draws
      `& 1` which way round it goes (`0xaa`). It makes for `0x10` above
      the victim's head (its height and `0x1c`) and `0x30c` more
      (`0x249` where a guard tower stands, `0x40a3f0` with model 4), and
      for the place `0x500` from the victim this side of it (`0xa00` at
      a tower). While it waits still, or is `0x10` below that height, or
      the line to the victim is not clear (`0x4db280`, when it waits 4
      turns more at least), it goes instead for the place as far from
      the victim a quarter turn and `0x38` (by `0xaa`) round from the far
      side. It is sent there (`0x4e9dd0`: `0x4f`, `0x53` and `0x57`, the
      route given up). Short of it by `0x70` on either axis it makes for
      `0x3c` (`0x6e` at a victim moving); within, for 0, and its speed
      falls to a quarter. It heads for the victim and turns to it by
      `0x70`. Ready (within, with the line clear, high enough, done
      waiting), or with 7 at `0x7b` (when it breathes fire for 8 and
      `0x7b` is 0), step 1.
    * The line is clear (`0x4db280`) if each half cell on the way from
      its half cell to the victim's (`0x421f30`, `0x421ff0`: a step at a
      time along the axis that is behind, the first left out) has no flag
      `0x80004`, no building (`0x200`) but one where the victim is, and
      footing (the bitmap at `0x96aa74`).
    * Step 1, the swoop: fresh, it flies to its waypoint (how it flies
      2), waits 2 turns, climbs by `0x400`, and makes for `0xa0` (200 at
      a victim standing still where a building is, or in a finished
      guard tower), from half that. When the 2 turns are up it scatters
      those about the victim (`0x4db5e0`, unless the victim is in a
      vehicle) and swoops (how it flies 3): in the victim's half cell and
      the 8 about it, from the one before along x and after along z on
      round, each person of another tribe, not a shaman or an angel (flag
      `0x100` of the kind's row at `0x5a7090`), takes a draw, goes into
      state 26 unless past saving, gives up its route and faces that
      draw `% 0x38e` less `0x1c7` round from the way from the angel to
      the victim. Thrown, the angel is no longer, nor off its feet, and
      stops. It makes for the victim's height and `0x1c`, its waypoint
      and aim the victim's place. Within `0x1f7` on both axes it doubles
      its speed, the victim gets the angel at `0x72` and, unless past
      saving, goes into state 40, and step 2.
    * Step 2, pulling up: fresh, `0x1c` turns, climbing by `0x30` to
      `800` above where it is, at 30 32nds of half its speed. With room
      ahead along its heading (`0x4db420`: the half cells on the way to
      `0xa00` along it have no flag `0x206`, footing, and no vehicle,
      `0x4666a0`) it turns (how it flies 4) along it, making for half
      its speed; else it turns about (flag `0x8000`), holds the way it
      faces (0), and makes for 0. Not turned about, it turns `0x16` to
      one side (to the right for a victim of odd slot) while there is
      room that way. Each turn `0x7b` is 0. Above 8 turns left it
      carries the victim; at 8 the victim's stage is 1 and it is thrown
      (`0x4e0a30`), carried a last time, with blood at the mouth; at 7
      the angel breathes fire for 4, makes for 0, and is thrown itself
      (flags `0x82000`) `0x100` (`0x4e94f0`) the way it faces turned
      about. At 0 the victim is lost.
    * Losing its victim it looks for another (`0x4dac20`) and goes to
      stage 6 for it, or to stage 2. It looks to its end (below) only
      at step 0 and as it loses a victim.
    * Thrown (`0x4e0a30`), the victim is off the ground (`0x400` of
      `0x10`), thrown and off its feet, flung 400 (`0x4e94f0`) the way
      the angel faces and `0x8a` up. A victim not a ghost counts as one
      the angel killed (`0xb2`). Unless flag 4 of `0x895da7`, it loses
      its life (half, or as `BLOODLUST_HEALTH` says, in a bloodlust),
      and the angel's tribe is its killer (`0xb0`).
    * After it flies, at the figure's mouth (as for its fire, below)
      it carries the victim, `0x2e` below but not below the ground
      (`0x4ee580`, and `0x43` to `0x47` from the angel's); and the blood
      is an effect of model 39 there, `0x2e` below, of the angel's tribe
      (unless flag 8 of `0x89c661`), in state 37 for 12 turns (`0x6c`).
    * State 40, in the angel's claws (`0x4e05e0`): past saving, speed 0,
      stage 0, held, off its feet, off the ground (`0x480` of `0x10`),
      `0x43` to `0x47` 0. (One in a vehicle or a building is taken from
      it: not ported.) Each turn (`0x4e0760`), once its stage is not 0
      or the angel is gone, it is let go, knocked (`0x2000` of `0x10`)
      and burns (state 31); a ghost is removed instead.
* With turns left, fewer than `AOD_KILL_COUNT` (`0x5aa5a0`, 40) killed,
  and not spent, it flies on; otherwise it goes to stage 7, or 8 when
  spent, to die.
  * Stage 7 (case 6): as it begins it stops (`0x5f`, and 0 at `0x68`)
    and hovers (how it flies 1) `500` above the ground, climbing by
    `0xc`, for `0x10` turns (`0x70`), and its figure is marked (`0x36`
    flag 2); each turn the figure is drawn smaller (its `0x68`, the
    model's scale times the turns left over 16). Then stage 8.
  * Stage 8 (case 7): it makes for no speed and flies on (how it flies
    0); a sound is played; unless spent it bursts where it is (effect
    9, handed `0x28` fast, 6 turns, `0x40` pieces, 0 above, and 1: every
    piece flies 7 turns, without a draw for it; see "A burst"); and it
    is gone (`0x4ef180`, for a person `0x4d4b50`), and with it the
    figure it keeps at `0x89`.
* It flies (`0x4ddb30`): by how it flies, it comes to the speed it made
  for before this turn's flight set another by 38 32nds or down by 30,
  turns `0x38` a turn (`0x70` swooping), moves no more than 192 along
  each axis and 256 up or down, makes for the height it made for before
  this turn's flight set another, keeps 100 above what stands under it,
  and tilts and rolls the figure as it speeds up and turns. The figure
  swoops after counting 5 turns, and back. Thrown (`0x4e9530`), it moves
  as it was thrown, no more than 80 along each axis and 16 up or down
  (row 19 of the table at `0x5a7b98`), falls 32 faster, and is no longer
  thrown. Off its feet it does not steer: nothing up or down, it slows
  by 8 along each axis (`0x4e9650`) and moves so, until it stops, when
  it is on its feet.
* With breath it breathes fire (`0x4dd4ae`): a piece of debris from the
  figure's mouth, point 6 of the model of its first wing beat (70
  flying, 63 swooping) at scale 160, turned by the figure's tilt about
  x, its roll about z and its angle about up (`0x47fab0`, the rows made
  whole again with a square root), `0x2e` below and `0x80` ahead the
  way it faces. It flies `0x28` faster than the angel, the way the
  figure faces, tilted `0x293` more, lasts `0xc` turns, and is then
  gone without fading (`0x10` and `0x200`).

Ported: all of it but being struck. `angel-angel` matches to turn 217,
where the pieces' places part. `cast-angel` matches on every turn;
the angel hunts about at stage 5 from turn 230, finding nobody near.
Its 2700-turn run (`cast-angel-long`) matches too: from turn 699 it
attacks, throws four, the red shaman among them, and hunts on; she
comes back at her site on turn 1264, and from turn 1466 the trees and
pillars round its way count for where it flies. With red beaten on
turn 1935 it hunts nobody; its turns run out and it fades from turn
2609, bursting and gone on turn 2625. Not
ported: stages 10 to 16 (being struck), people in vehicles, alliances, the spy's
disguise, flag `0x10000` of `0x0c`, the search passing over buildings
of model 10 while the angel's tribe has 1 at `0xc1f`, and the cells
it shows to the player of its tribe. Of what stands highest, only
buildings, trees, the stone head, the pillars and decorations are given
their model (the others with height are taken to be the ground alone).

**Armageddon** (model 86, state 71; set up at `0x477060`, turn at
`0x4772e0`) is of the second sort, made with the debug packet. Set up,
it does nothing unless two tribes or more are in play (`0x41b5e0`:
`0xc20` set and `0x949` 0). Otherwise it is put in the middle of its
cell (`0x96aa70` points to it) and Armageddon begins (flag 2 of
`0x89d17c`; the interface is told too). Each tribe in play (`0x419480`)
gets its place in order at `0x80` and on, and has bit `0x100` of
`0x93d` cleared. Then:

* **The world is cleared** (`0x477b90`), going through the things newest
  first. A wild man or an angel is taken out with a light where it stood
  (`0x4d4d10`: effect model 32 put in state 36, lasting 15 turns, tinted
  by its tribe), and removed as a person is (see "A person removed"
  below). Other people stay. A building is emptied, one at a time
  (`0x407490`).
  Scenery goes with a light too, but for trees (flag `0x10` of its row
  at `0x5a79c4`), fires and stones; a stone head that is the only one in
  its cell sinks instead (state 12, `0x4a6e20`; see "A stone head").
  Effects go
  but for Armageddon and kindling, a shape no one has begun to build is
  given up (not ported), and anything else goes. Then the slots of what
  went are freed (flag 1 cleared at once), and **the lists of the things
  are made anew** (`0x4ee300`): each slot from the lowest is put at the
  head of its list, so that the things take their turns from the
  highest slot down and each pool gives out its highest free slot
  first. The walk of the things through the turn goes on from the one
  it was to go to next, along the new list.
* Through the slots from 1 below `0x280`, each building is made the
  people its row gives (`0x40` of the row how many, `0x41` their kind:
  one brave for a hut, a tower, a boat or balloon hut, one of those a
  trainer trains, none for the others), of its tribe where it stands
  (`0x4ed8a0`), and is removed (`0x4ef180`: for an under-way building
  its shape too, as a shape goes, `0x4ba410`). (The loop's count is
  taken over by the count of people, so it goes on from one after that
  count; since buildings are removed as they are found the same ones
  are found in the end.)
* **The tribes are gathered** (`0x477890`). The most people of any tribe
  in play (`0x91d`) is taken, at least 1; over 120, each tribe's count of
  each kind (`0xa27` on) is cut to that by `0x78000 / most` in 4096ths,
  at least 1 of a kind it had; wild men, shamans and angels count 0.
  All the tribes' people but shamans go (removed as a person is), the
  lists are made anew, and they are counted (`0x4ecac0`; that counting
  brings mana if the count of turns at `0x89d188`, within a turn the
  turn's own, is a multiple of 4, as at the end of the turn, see
  "Mana"). Each tribe's people are made anew at
  its reincarnation site (`0x911`), kind by kind, facing 0, held (flag
  `0x4000` of `0x0c`; flag `0x80` of `0x10` is not ported). Counted again, each tribe
  in play (mana brought again, as before) has its people by 180 kept
  at `0x7c` and on (at least 1). Its
  shaman (or one made, `0x4da0f0`; not ported) is brought out of any
  vehicle and to the site, with a light where she comes.
* Each tribe's people are given a place in the order they will stand
  in the arena (`0x4782d0`, at `0x74`: its warriors, then braves,
  preachers, spies and firewarriors, each from the head of its list,
  counting from 1).
* It goes into state 71 at stage 0, new.

**Stage 0** raises the arena. New, it has `0x72` at `0x80`. Each turn:

* (`0x477d50`) It goes through a square of 24 by 24 cells round its own
  (from 11 cells back along both axes, rows along x), those whose corner
  is within `0x1600` of it (`0x4503f0`). On the first turn each tree
  there (but one with flag 4 at `0x90`) is set alight with kindling of
  its owner's at the corner, and a building there is destroyed (state
  3, stage 1; not ported). From `0x40` on, each cell's height comes
  `(wanted - height) / 0x72` nearer the arena's, taken from the
  executable at `0x59da28` (576 heights, a row along x at a time; the
  last first): a ring of hills about 600 high round a floor at 50. The
  land within 16 is set up again (`0x44ddf0`) and jolted (`0x44f2f0`). At
  `0x40` it begins showing (`0x88` to 1). `0x72` counts down, and at 0 the
  arena is up.
* The first turn (`0x4781d0`), each tribe in play (but a forsaken one,
  bit 1 of `0x93f`; see "Beaten") has an effect of model 77 (state 63, at 0,0;
  its tribe from the interface's packet) made, which every eighth turn of
  its own sets the next of the tribe's stones sinking, the last first
  (`0x515110`: stage 2, new; from 7 at `0x70` down, and gone below 0). The effect goes by the slots the tribe's record has, and puts
  whatever is in one into stage 2: after a stone has gone, its slot may
  hold something else, such as a soul, which then fades again. A
  tribe's ghosts go.
* Once the arena is up it goes to stage 1, new.

Its showing goes up every 32nd turn of its own, to 4. A stone sinking
(`0x4a7eb0`, stage 2) is put on the ground new, with dust that lasts
twice as long, and then goes down 8 a turn, showing 16 less of itself,
for 32 turns, and is gone. A fire's mark (model 76, `0x50be00`) jolted is
put back on the ground, and a tree that burns down leaves its stump at
the tree's height, which the land may have moved from.

**Stage 1** brings the people into the arena. The stage code is an
`if`/`else if` on the stage, so a new stage begins on the next turn.
New, it has `0x6c` (until the people are sent in) at 24 and `0x74`
(how long it lingers after) at 100, and brings the shamans
(`0x478860`): each tribe's shaman goes to her place 0 in the arena, on
the ground, at a speed of 0 every way (`0x43`, `0x45`, `0x47`), with a
light where she comes (`0x4d4d10` without the sound). Each turn:

* `0x6c` counts down, and at 0 `0x87` is set: the people are being sent
  in.
* While `0x87` is set, `0x4780e0` sends them, but only on a world turn
  (`0x89d188`) that is a multiple of 4. Each tribe in play that has not
  sent all its people (bit `0x100` of `0x93d`) walks its list from the
  head (the oldest first) and puts up to its share at `0x7c` of those
  not yet in state 39 into it (the old state kept at `0x7d`). A tribe
  that found none has its bit set; `0x87` is cleared once every tribe in
  play has.
* After that `0x74` counts down, and at 0 it goes to stage 2, new.

Each turn of stage 1, each tribe in play with someone in the arena (the
count by state at `0xa4b` and on, two bytes for each state: `0xa99` for
state 39; it counts the tribe's people, ghosts too, but not wild men or
angels) draws once: a draw that is 1 modulo a quarter of those not yet
there (at least 2) cheers (a sound).

**The arena's places** (`0x4783a0`, for a tribe and a place) are by the
tribe's order, at a bearing of 0, `0x400`, `0x200` or `0x600` from the
effect. Place 0, the shaman's, is `0xd40` out, `0x8e` back from that
bearing. From 1 on the tribe stands in rows of an eighth of its people
(`0x91d`; at least 6) `0xa00` out across `0xaa` of bearing, centred on
the tribe's, each row `0xa0` further out. Below 0 a place is drawn
`0xec0` out, back from the tribe's bearing by `0x8e` and a draw modulo
`0x11c`.

**State 39** is a person in the arena. Going into it (`0x4dfac0`), one
is brought out of any vehicle (not ported). One not the shaman goes to
its place (`0x74`), on the ground, with a light where it comes (as
above), and begins at stage 1; the shaman at stage 3. Either is new (flag
`0x40000000` of `0x0c`), let go (flag `0x4000`), gives up its route and
faces the effect, at a speed of 0, and is shown standing (`0x4d4040`
with the row of `0x5a6d50` for its model, or row 4 with wood; fallen if
it has lost its footing). Each turn (`0x4dfcc0`), by stage, the shown
rows given as rows of `0x4d3ff0` (standing 0, walking 1, 4 and 5 with
wood):

* 0, new: it fidgets (`0x4d4da0` with 1) and waits 8 to 23 turns. Then
  stage 1 if the fight is coming (`0x7a` of the effect not 0), and
  otherwise stage 0 again, new.
* 1, new: stops (speed `0x5f` 0), stands for 32 to 63 turns, then stage
  0.
* 2, new: stops and stands.
* 3 (the shaman), new: stops, stands for 24 to 55 turns facing the
  effect, then stage 5.
* 4, new: a speed is drawn (`0x4d6660`), it is shown walking, `0xaa` is
  0, and it walks about for 32 to 63 turns, then stage 3. Each time
  `0xaa` comes down to 0 it is drawn again (24 to 39) and it makes
  straight for a place drawn below 0 (`0x4e9dd0`), facing it.
* 5 (the shaman), new: the same, making for one place drawn below 0,
  and at stage 3 once within `0x238` of it on both axes.

**Stage 2**, new, draws once: `0x7a` (until the fight) is `0x26`, `0x78`
(how long the crowd cheers) `0x80` and `0x76` 32 to 63 by the draw.
Each turn `0x7a` counts down, and at 0 the fight begins (`0x478500`):
every person of each tribe in play but the shaman, the oldest first, is
given an order to guard (kind 11, see "Guarding") the effect's cell
(`& 0xfefe`) 14 half cells about it on both axes, at the head of its
queue and as a new order. Once it is 0, `0x478610` runs each turn: `0x76`
counts down and, at 0 or below, is drawn afresh (32 to 63), and the
shamans are stirred up (below); and `0x78` counts down. While `0x7a` is 0
and `0x78` is not, each tribe in play draws once and cheers on an even
draw (a sound).

**The shamans stirred up.** The shamans of the tribes in play (`0x419480`)
that have one (`0x89d`) are taken in the tribes' order with how many
people each tribe has (`0x91d`). With two or more: each is shielded,
`0xa5` 100 and flags `0x28000` of `0x14` set, while her tribe has two
people or more, and otherwise has `0xa5` 0 and those flags cleared; one
who was shielded (flag `0x8000`) is then left with 1 life (`0x6e`), for
the Lightning cast at her next to kill. Then the one
whose tribe has the fewest (the first such) is cast at by the next after
the one counted from Armageddon's `0x89` (never set: 0), skipping her: a
spell is made where she stands (`0x4ed8a0` with type 11) with nothing to
pay and her as what it is cast at, of the caster's tribe, Blast (2) if
flag `0x20000` says she is shielded, else Lightning (3). Its set-up puts
the caster's shaman in state 22 there and then, as a cast she went to
would. In `cast-armageddon` the first such Blast is sent back by the
shield of the shaman it comes down on (see "Casting"); later, with blue
down to its shaman, a Lightning strikes her down, and blue is beaten
(see "Beaten" under "Tribes").

**Thrown out of the arena.** From the turn the fight begins (stage 2,
`0x7a` 0), the last thing of the turn of each person of a tribe
(`0x478820`) is to see how far it is from the effect: with the distance
squared (`0x450450`) over `0x1440000` its life is set to 0. This also
takes one whose life is below 0, flying from a blow, back to 0.

**The end** (`0x4772e0`, `0x477780`). Every eighth turn of its own
(`0x2e & 7`), but not in a game of several players, the effect looks
whether the player has won (flag `0x2000000` of `0x89c661`). If so
Armageddon is over: flag 2 of `0x89d17c` and bits `0x2100000` of
`0x895da4` are cleared. Each tribe in play, in turn, has its shaman, if
it has one, given an order to walk to where the effect is, at the head
of her queue (she goes on celebrating meanwhile), and then those of its
people in state 39 are let go (`0x418ce0`) into their default states.
The effect is removed.

While Armageddon is on nobody looks for a way (see "Being sent
somewhere"), a preacher sees everyone as an enemy and a firewarrior no
shaman (`0x51eab0`), and a shaman's default state is 39 (`0x4d3e30`).
Not ported: the other readers of flag 2 of `0x89d17c` and of bits
`0x2100000` of `0x895da4`.

**Swamp** (model 18, state 19; set up at `0x511340`, turn at
`0x511400`) is made where the spell comes down with 32000 turns
(`0x6c`), a draw (`& 3`) at `0x72` for how it looks, and frame `0x34`.
If its tribe then has more than 29 swamps (counted on the list at
`0x890374`), the one with the fewest turns left is removed. Each turn
the turns go down, and below 1 it is removed. Otherwise, on every
fourth turn of its own (`0x2e & 3` 0), it goes through the three by
three cells round its own, a row along x at a time from the lowest z:

* A cell held hot (steepness, `0x0a`, `0x80` or more) or of sea (bit 2
  of its kind's row at `0x5aa328`) counts against it, any other for it.
* Each person in the cell (from the list's head) that has not flag 2 of
  `0x0c`, is in no vehicle (`0x9f`), is not in the air (flag `0x400` of
  `0x10`), is not of a model with bit 1 at `0x5a7ba8` (none is) and is
  not past saving (flag `0x100000`) is taken: one with flag `0x800` of
  `0x10` is removed outright (not seen), any other goes into state 27,
  the swamp's tribe is noted as its killer (`0xb0`, `0x4da0d0`) and the
  swamp's count at `0x70` goes up. At 10 (`0x5aa4d0`) the swamp is
  removed, and looks no further.

With more cells against it than for it, it is removed.

Going into state 27 (`0x4d2740`) a person is stopped (`0x4ef100`:
flags `0x80` of `0x10` and `0x10002` of `0x0c`, speed 0) and is past
saving. On its turn in state 27 (`0x4d3884`) it turns to face its
player (`0x4eec80`, as a builder does; see "Building"), and goes into
state 3, dying. Swamp comes out the same in `cast-swamp`, where it
takes three braves at once.

**The halo** (model 58, state 45; turn at `0x5138b0`) has 8 turns. Each
turn, if they are not below 0, they go down, and at 0 it is removed.
Otherwise, if the one at `0x72` is still there, it is put where that
one is, on the ground, and off the air (flag `0x400` of `0x10`).

A brave with flag `0x40000` of `0x10` walks back towards its tribe the
first time it looks for something to do (see "Looking for something to
do"). Convert comes out the same in `cast-convert`: the two wild men it
converts, the halos and sparkles, and the braves walking back.

**Whirlwind** (model 20, state 21; set up at `0x50f270`, turn at
`0x50f490`) is made where the spell comes down, with the place it was
cast from at `0x57`. As it is set up it draws how many turns before it
turns (`0x76`, `& 7`) and the way it goes (`0x5d`, `& 0x7ff`); it has
200 turns to go about (`0x72`), keeps near where it was made (`0x4f`) for
100 (`0x61`), and goes `0x78` a turn (`0x5f`). Then it makes its funnel:
16 pieces (model 41, state 11, which do nothing of themselves), each two
draws, `(draw & 0x27) - 0x14`, off the one before along x and then z
(the first off the whirlwind), and `0x5a` lower, from `0x5a0` above it
down, but no lower than the ground. The top one is at its `0x74`, and
each names the one below at its own `0x74`.

Each turn the turns left and, while not 0, the turns to keep near go
down. Unless it is dying down (stage 1 at `0x2d`) with no turns left:

* It goes its way, on the ground. Its funnel is put above it again from
  the top down, each piece two draws off the one before as when made,
  from `0x5a0` above it down; dying down, from `(turns left - 8) * 0x5a`
  above it.
* Going about, it catches up the people in the cell under the foot of
  the funnel, where its last piece was put. Dying down, the top piece
  goes, and the next is the top.
* It leaves a gust (model 43, state 40, set up at `0x5136d0`) at the
  foot of the funnel, on the ground, gone after 8 turns.
* The turns before it turns go down, and at 0: while it keeps near where
  it was made, a draw `& 7` for the next, and its way is the way to
  there, plus a draw `% 0x1c7`, less `0xe3`; after that, a draw
  `& 0x1f`, and the way away from where it was cast from, plus a draw
  `% 0x355`, less `0x1aa`.

With no turns left it has 24 more and is dying down; at the end of those
it is gone.

A person it catches (but the angel of death, and one caught already)
goes into state 24, whatever its tribe, with the whirlwind at `0x89`.
Going into state 24 (`0x4d2740`) it stops, is off the ground (`0x10`
bit `0x400`) and held (`0x0c` bit `0x4000`), and draws its stage,
`& 7`. Its turn (`0x4d8e40`): while the whirlwind is there and going
about, the stage goes on by one and, up to 18, it is put round the
whirlwind (`0x49bcf0`): at the angle `stage * 0x143`, `(stage * 0x4bca
>> 8) * 0xff / 0x5a0` out (x by the cosine, z by the sine), and that
`stage * 0x4bca >> 8` above it, plus a draw `% 0x4bca >> 8`, less
`0x25`, but no lower than it was. Otherwise it is let go: thrown and off
its feet, no longer held, it draws a way, `& 0x7ff`, and is pushed `0xc0`
that way as a person in a fight is (`0x4e93f0`), its velocity along the
ground 0 before that and up `0xe6`; it goes into its kind's default
state. (It also notes the whirlwind's tribe as the one that threw it, at
`0xb0`.)

A building in the cell's list of things (but a vault or prison, bit
`0x80` of `0x5a7271` of its row) draws, and on `& 7` of 0 or 1 is torn
at: `0x78` goes down by one, it loses a log (`0x4980a0`, see "Shaken by
Earthquake"), its `0xaf` becomes the whirlwind's tribe (`0x408d00`), and
its shape sends nobody for wood for `SW_BLDG_DAMAGE_DELAY` turns
(`0x4ba590`) and is marked as burned by that tribe (`0x4ba5b0`, `0xa0`;
not ported). If the building is then gone, or `0x78` is not what it
was, the faces of the stage it was at break off (`0x407860` with the
whirlwind as `a4`, see "Pieces"), caught up in the whirlwind, and a
sound is played.

A tree (scenery models 1 to 6) draws, and on `& 7` of 3 or less is
torn at: with a log or more of wood (`0x84` at least 100) leaves are
made at it (model 57, of no tribe, set up at `0x4ed8a0` on the ground,
with a sound), caught up in the whirlwind (`0x72`, and off the ground,
`0x400` of `0x10`), and it loses a log (`0x4a79f0`, see "Wood"), which
with no log left leaves a stump. Plants (models 7 and 8) are removed
(`0x4ef180`). A pile of wood (model 11) not already caught up in a
whirlwind that is still there is caught up in this one (`0x91`) and is
off the ground.

The leaves (state 44, turn at `0x513930`) and a pile caught up (its own
turn, `0x4a73d0`, while it is off the ground) go round in the whirlwind
and are thrown out of it as a piece is (`0x4a8220`, see "Pieces"); held,
they do not move, but otherwise the person's mover moves them
(`0x4e6d00`, by rows 10 and 0 of the table of movement at `0x5a7b90`:
192 along and 512 down at most, or 2048 down for a pile in the air, and
pulled down by 32). Thrown, it moves them first by their velocity, pulls
them down and backs them out of a building's cells (`0x4e9be0`); then,
sliding: above the ground they are pulled down again, slowed by 2, move
and turn by `0x93`; come down they raise dust (model 3) where they are,
the ground pushes them downhill (`0x4ebc20`) and slows them where they
may stand (28, or 72 on the shore), they move and head the way they have
gone in the turn. Either way they are backed out of a building's cells,
turning back, stop sliding where they may stand once no faster than
their pace (40 for a pile) and a quarter (`0x4e9160`), and are kept out
of the ground. Leaves that have come down are removed (`0x4edcf0`); a
pile lies where it came down with its stage 0 (and, off land, should
sink, state 2, which is not ported). Thrown out past the stage at which
it is thrown, a pile in the whirlwind's way is caught up again, but goes
on flying as it was.

A vehicle in the cell under the foot of the funnel gets a wave sent
out from it each turn, as Lightning's (see "Thrown and adrift" under
"Vehicles"). What a whirlwind does to a swarm is not ported.

In `cast-whirlwind-tree` the whirlwind tears at a tree twice; the leaves
go round in it and are thrown out, and a pile of wood made near the tree
is caught up, thrown out and comes down in the sea. All of it comes out
the same.

In `cast-whirlwind-hut` the whirlwind tears at a hut of another tribe
three times, the pieces of each go round in it and are thrown out, some
into the sea, and with no wood left the hut is gone; all of it comes out
the same.

All of this comes out the same in `cast-whirlwind`, the warrior caught up
twice and some braves once.

**Swarm** (model 21, state 22; set up at `0x510020`, turn at `0x510120`)
is made where the spell comes down, 200 above the ground, with 200 turns
to last (`0x6c`), 60 insects to make (`0x72`, a byte), where it was made
to keep near (`0x75`) and `0x50` for its speed (`0x5f`). It draws the way
it goes (`0x57`, `& 0x7ff`) and how long before it turns (`0x70`,
`& 0x1f`), but the spell then writes where it was aimed over `0x57` and
`0x59`, so it sets off the way the aim's x reads as an angle. Every turn,
in order:

* Stage 0 (`0x2d`), its first turn: it makes its insects (`0x510d40`).
  For each, three draws: `(draw & 0x1ff) - 0x100` off it along x, the
  same along z, and `(draw & 0x7f) - 0x40` for the height above the
  ground it is to keep (`0x72`). One made (model 27, state 67) is put
  `0x32` above the ground, and draws `& 0x7f` for its velocity along x,
  up and along z (`0x49`, `0x4b`, `0x4d`) and then ten
  `(draw & 0x1ff) - 0x100` (`0x76` on, which it uses about a building).
  It also draws what it looks like from another seed (`0x89bc72`). The
  swarm names the first at `0x6e`, and each the next. Then stage 1.
* Stage 1: more than `0x900000` from where it was made (squared,
  `0x450450`), it draws how long before it turns again, `& 0x1f`, and
  goes the way back there plus `(draw & 0x7f) - 0x40`. Otherwise the
  turns before it turns go down, and past 0 it draws them again,
  `& 0x1f`, and a new way, `& 0x7ff`. Every 64th turn (its turns left
  `& 0x3f` 0) it also looks for a building of another tribe in the first
  167 cells of the square rings round where it was made (`0x49c890`, not
  that cell itself), but for the last ten it went after (`0x79`): the
  first it finds it goes after (`0x73`), noted in the first free place of
  the ten or, with none free, one drawn `% 10`; stage 2.
* Stage 2, going after the building, while it is there (else stage 1),
  a step a turn (`0x8d`): 0, nothing; 1, it is aimed at the building's
  yard (`0x4f`, `0x4044b0`) and no longer goes its way (flag `0x80` of
  `0x0c` cleared; in stage 1 it is set every turn); 2, once it is within
  `0x6f` of there along both axes, on; 3, every insect goes into its stage
  1, to fly from there (`0x53`) to the building's front (`0x4f`,
  `0x404420`), and the swarm is held (flag `0x4000`); 4, once every insect
  is there (flag `0x10` of `0x35`), on; 5, those inside the building come
  out (`0x407490`; the new order that coming out leaves, flag `0x10`
  of `0x0c`, is not seen to) stung (state 26, unless past saving) and lose
  `SWARM_PERSON_DAMAGE` life, and it waits 4 (`0x70`); 6, the wait goes
  down, on at 0; 7, every insect goes into its stage 3 and draws ten
  `(draw & 0x1ff) - 0x100` (`0x76` on); 8, once no insect is there, on;
  9, every insect draws its velocity again as when made, the swarm is no
  longer held, and stage 1.
* Every eighth turn (its turns left `& 7` 0) it stings in its own cell
  and the first seven cells of the square ring round it (`0x49c890`: from
  the cell one before along x and one after along z, on along x and
  round; the eighth is missed). Each person there of another tribe, not
  inside, not in state 23, and not a shaman or the angel of death (flag
  `0x100` of the kind's row at `0x5a7090`), goes into state 26 again or
  anew and loses `SWARM_PERSON_DAMAGE` (100) life.
* Unless held, it goes its way, or to where it is aimed, 200 above the
  ground.
* Each insect in stage 0 keeps with it (`0x511020`): its velocity along
  each axis goes on by 32 times the distance to the swarm along it over
  the distance along both, and is kept within `0x80` either way; it
  moves by that, and if above the height it keeps above the ground it
  comes down by `0x23`, no further; below the ground, it is put 2 above
  it. Each insect in another stage flies to a place (`0x511180`): unless
  within 200 of it (along both axes together), its velocity along each
  axis goes on by 32 times the distance along it over the distance along
  both, kept within `0x40` either way, and it moves and comes down as
  above. In stage 1 the places it is about (`0x76` on) first come in by
  2, no further than 0 (`0x5112d0`), and its velocity is set to half the
  way to the yard before that; there, stage 2. In stage 2 it flies to the
  front, and is there once near it. In stage 3 it flies back to the
  yard, and once near it is there no longer, in stage 0. An insect whose
  number ends in the turns the swarm has left
  (`& 0xf` against the whole count) goes.
* The turns left go down; at 0 the swarm and its insects are gone.

One stung (state 26, set up in `0x4d2740`) runs at `0x6e` a way drawn
`& 0x7ff`, after the draw of its speed, for 64 turns (`0x70`), and gives
up any route it was on. Then it is back in its kind's default state,
meaning to rest in the middle of the cell it is in. (One in a cell of a
building is also put by it: not ported.)

All of this comes out the same in `cast-swarm`, where the swarm stings a
wild man to death on turn 123, and in `cast-swarm-hut`, where it goes
after a hut of another tribe with nobody inside. Nobody there lives through a sting, so
the running about of one stung is not checked.

**On fire.** A person with flag 8 at `0x0c` (from a jolt with flag 2)
has it taken off as it looks to its life (`0x4d43a0`, after it heals),
and goes into state 31 unless it is in it already or in the middle of
dying (flag `0x100000`). There (set up at `0x4d8fc0`) it runs as one
stung, but for 70 turns. Every eighth turn of its own (`0x2e & 7`) it
draws another way and gives up its route; every turn it is kept burning
(`0xa4` = 4, so it smokes) and loses its kind's life (`0x0c` of its
row) `>> 5`, less with a shield (bit 8 of `0x16`, not ported). Then it
is back in its kind's default state, as one stung. (One with flag
`0x800` at `0x10` is removed as it goes into state 31: not understood,
not ported.) All of it comes out the same in `cast-quake`.

**A burst** (model 9, state 8; set up at `0x50ccd0`) is put 90 above
where it was made and at once makes 32 pieces of debris there. For each
one that there was a slot for, three draws: the count is 1 or 2, then
the pitch and the yaw, any angle each; the speed is 60. The burst itself
is removed on its second turn. The same set-up serves others, which may
hand it four numbers and a fifth: the speed (60), the most a piece's
count is and the effect's own (2), how many pieces (32), how far up
(90), and how the count is had: 0 a draw; 1 the most and one more, with
no draw, as the angel of death's end hands it; 2 the same, and the
pieces shown otherwise.

**Dust** (model 51, state 42; set up at `0x5137c0`) is put 112 below the
ground and removed on its 20th turn. A rising stone makes it.

**Raising a stone** (model 7; set up at `0x50c690`) does all it does as
it is set up, and removes itself before that is over, so it never has a
turn; but it has taken a slot, which then waits its three turns like any
other. See "The reincarnation site".

All of these come out the same on every turn of the same recording,
about 4700 turns of theirs, and the draws with them.

**The way out to sea** (model 83, state `0x45`; turn at `0x515710`). A
boat hut makes one where it stands when it is finished, or later while
keeping its ground, if its way is shut. The way (`0x40b860`) is, from
the corner of each cell of the footprint that is to stand in the water
(bit `0x80`), that point and the next five out the way the hut faces
(+z, +x, −z, −x for facings 0 to 3), each with the points either side
of it; it is open when they are all at sea level. Every turn the effect
finds the finished building whose cell it is in, and is removed if
there is none.

* The middle is `0x300` behind the building's front. Each point of the
  way, in order, no further from there than the reach at `0x6c` plus
  `0x300` (squared distance) is dug 8 nearer sea level (`0x44fde0`),
  with flag `0x80` of `0x89c661` set first so that nothing is lifted.
  A point already at sea level leaves the flag set, so the set-up at the
  end of the turn lifts nothing either.
* If another building has taken a cell up to three cells either side of
  one of the hut's cells in the water, the digging is not set up.
* The reach grows by `0x70`, which grows by `0x60`; they start at 0 and
  `0x40`.
* Once the way is open, the land round the cell the hut was placed by,
  as far as the longer side of its footprint plus one, is set up and
  jolted, and the effect is removed.

This comes out the same in `build-boat` (see "How this is checked" under
"Building").

What makes a thing can hand it up to five numbers on a small stack
(`0x892443`); a flag (`0x89243a`) has the maker (`0x4ed8a0`) set bit
`0x400` at `0x0c` of the new thing, and its set-up takes them off again.

## Shots

Shots are things of type 8 (set up at `0x4bab10`, turn at `0x4bae30`).
One model is ported, 1, which a shaman calls up the stones of her site
with (`0x4baf00`), and which carries most spells (see "Casting").

Before anything else in its turn, a shot with bit 4 of `0x6e` follows
the thing at `0x98`: while that is there (in use, of a type), the place
it goes to (`0x76`, with the height) is where that thing is now;
otherwise `0x98` is cleared. A spell sets the bit when it is cast at a
thing and its row says so (see "Casting"), so a Lightning cast at a
shaman comes down on her and not short of her.

It is made where it is to land and remembers that place and height
(`0x76`). Where it sets off from is at `0x70` (x, z) and `0x74`
(height): by default high above a cell kept in the tribe's record, but
the shaman puts herself there. On its first turn it is put at that
place; nothing tells its cell, so until it is removed it stays in the
list of the cell it is to land in.

A turn is 20 steps of 70 (speed 1400, at `0x5f`, over the 20 at `0x6a`).
At each step:

* two draws put a puff (effect model 4) up to 8 to either side of the
  shot along x and z, at its height. The puff's count is set to the
  shot's byte at `0x7f`, which is 4 as set up and 0 for the shaman's, so
  hers fade at once;
* if the shot is within 108 of where it is going on x, z and in height
  (plain differences, taking no account of the map going round), it has
  landed, which is acted on at the start of the next step or after the
  last. Otherwise it moves one step straight at the place (`0x4e6ac0`):
  the yaw is the direction over the land, the pitch that of the longer
  of the two distances over the land against twice the height to climb,
  and the step is taken as for a particle, half of it counting for the
  height.

Landing (`0x4bb290`): if the byte at `0x7c` is not 0, a thing of that
type and the model at `0x7d` is made at the landing place, handed the
four numbers from `0x80` on if `0x7e` is set, and given its turn at
once. Then the shot is removed. The shaman's makes effect model 7.

The 16 shots on the opening of map 84 come out the same step for step.

### Blast's shot

Model 4 (set up at `0x4bb350`, turn `0x4bb440` in state 4). It is made
where its caster stands, and set up to wait above the middle of the
two-cell square of the cell its tribe last cast from (the tribe's
`0xa09`), at height `0xa80`, which is where it is until its first turn;
it is given speed 1000 (`0x5f`), 4 things to follow it (`0x6a`) `0x50`
apart (`0x6c`), and bit 1 of `0x6e` (debris). The spell that sends it
(`0x4c21e0`) then sets where it sets off from to the caster's place
(`0x70`) and height plus `0x60` and her perch (`0x74`), where it goes to
the spell's place and height (`0x76`, `0x7a`), and what it goes for
(`0x98`), with bit 4 of `0x6e` if the spell follows what it is cast at.

A turn: with bit 4 of `0x6e` it goes where its thing is, or forgets the
thing if it has gone. In stage 2 it is removed. In stage 0, its first
turn, it becomes stage 1, is put where it sets off from and makes the
things that follow it there (effect model 10, a particle with -1 on its
count, no lower than the ground; their slots at `0x88`; as many as
`0x6a`, kept within 0 to 4), and with bit 2 of `0x6e` a glow (effect
model 79, its slot at `0x94`; not for Blast). Then, if it is within `0x407` of where it goes along x, along z
and in height (plain differences) and nearer than its speed
(`0x450520`, the distance in three dimensions, the short way round the
map), it is put there and its stage goes up: it has arrived. Otherwise
it moves its speed straight at the place (`0x4e6ac0`, yaw and pitch as
for the other shots). It is kept no lower than the ground. On arriving
it lands (`0x4bb290`, which for Blast's makes nothing) and those that
follow it are removed (`0x4ef180`), and so are any effects at `0x94`
and `0x96`; for the glow that is to lie 16 turns on the ground (below).
Otherwise those that follow it are put behind it along its way, the
n-th n × `0x6c` back, but only while `0x6c` × n is less than how far
it is from where it set off; and with bit 1 of `0x6e`, after its first
turn, it leaves 4 pieces of debris (effect model 3, count 0, so speed
20 straight up) 2 × n × `0x6c` back for n of 1 to 4, on the same
condition counted on, each with two draws: up to 8 to either side along
x and then z. The place it works these back from is where the last of
those following it that is still there belongs, moved there or not
(the place is worked out in the same variable), or with none, where the
shot is. With bit 2 of `0x6e` the glow is put at that place too.

The glow (model 79, state 64; set up in `0x509c10`) has flag `0x4000`
and 0 on its count. While the count is 0 its turn does nothing; when
its shot lands it gets 16, and then every turn it is put on the ground
(`0x445c20`) and the count goes down, and at 0 it is removed.

Over the 904 from the shaman to where she cast Blast in
`spawn-blast.jsonl` the shot arrives on its first turn, so the things
that follow it are made and removed in the one turn. Firestorm's
fireballs are this shot too, slower and without debris, and in
`cast-firestorm` all of it comes out the same.

## Tribes

Four records of 3173 (`0xc65`) bytes at `0x89d1c8`, straight after the
command packets, in the order blue, red, yellow, green. Found by recording
600 turns of map 84 and looking at what changes:

| Offset | Size | What |
| --- | --- | --- |
| `0x000` | 4 × 9 | A 3 × 3 matrix in 2.14 fixed point, probably the player's view |
| `0x024` | 2 × 2 | The place the player is looking at (x, z); see "Building" for what goes by it |
| `0x032` | 2 | The way the player is looking |
| `0x8a1` | 2 × 2 | A position set by packet `0x12` |
| `0x911` | 2 × 2 | The reincarnation site: where the shaman stands, to begin with |
| `0x915` | 2 | The height the site stands at: the ground's to begin with |
| `0x93d` | 4 | Flags: 1 a levelling is going on, 2 the shaman has made the site |
| `0x949` | 4 | Out of the game, beaten (see "Beaten"): 1, then 16 more every 16 turns to `0x6f` |
| `0x94d` | 4 | A computer player's mana (see "Mana") |
| `0x955` | 4 | Mana come in, yet to be shared out (see "Mana") |
| `0x959` | 4 | Mana: what its spells have stored between them |
| `0x969 + 4 × model` | 4 | Mana each spell has stored towards its next charge |
| `0xa0b` | 2 | How high the land lay round the site when the shaman began on it, plus 10 |
| `0xa0d` | 2 × 8 | The slots of the stones round the site |
| `0xa71` | 4 | People: 7 |
| `0xac1` | 4 | Braves: 6 |
| `0xafd` | 4 | Shamans: 1 |
| `0xc20` | 1 | Non-zero when the tribe is playing |
| `0xc22` | 1 | The tribe's number |
| `0xc5c` | 1 | Buildings laid out one after another for the same people |
| `0xc5e` | 1 | Turns until the shaman may cast again (see "Spells") |

The three counts sit in what is probably a table of counts per person
model; at turn 0 the same numbers are 18 bytes earlier and move when the
opening sequence ends.

**Alliances.** A byte for each tribe at `0x9608b6`, a bit for each
tribe it is allied with, its own among them, copied from the level's
header (`0x89b79d`) as the level begins (`0x485e60`); a player's packet
`0x49` changes them (not ported). `0x4f6800` asks whether one tribe
takes another as a friend: its own tribe, nobody (`0xff`) and those its
byte has do. Most levels have each tribe allied only with itself;
level 14 has tribes 1, 2 and 3 allied together, and level 19 tribes 0
and 2. Many places read the bytes themselves; ported are the computer
player's watch over its land (`0x4f8e10`), its shaman's spells at
enemies (`0x4d0860`, `0x4f45c0`, `0x4f4680`), the tribe its idea for a
raid picks (`0x4f6040`), and the people who look
about them for enemies (`0x51ee10`, `0x51f470`) and the preachers who
look for someone to preach to (`0x51f030`).

### Mana

A tribe's mana is not kept in one place: each spell it has stores its
own, at `0x969 + 4 × model`. What the player sees, `0x959`, is the sum of
these over the spells it has.

**What spells a tribe has** is not in its record but in a table at
`0x96070a`, `0x38` bytes a tribe, laid out as the start of the level
header:

| Offset | Size | What |
| --- | --- | --- |
| `0x00` | 4 | The spells it has, a bit for each model |
| `0x04` | 4 | The buildings it may build, a bit for each model |
| `0x0c` | 4 | The buildings it may build once |
| `0x10` | 4 | Spells it has that do not charge, a bit for each model less one |
| `0x14` | 32 | The charges of each spell, by model, in the low four bits |

As the level begins (`0x485e60`, `0x42ca00`) the human player's tribe,
the first, gets the header's (the `.hdr` file's first `0x38` bytes, with
no charges); each computer player's tribe gets the bytes from `0x50` of
its record of `0x90` in `levels/cpatrNNN.dat`, in order. `NNN` is not
the level's number but the player's own, from the header's three bytes
at `0x59`, one for each player after the first (the header's
`0x58` is the number of players); each player's record is loaded on
its own (`0x485660`, into `0x89b9a9 + 0x90 × player`), and its first
`0x30` bytes are then cleared. Then every
spell whose sort is 0 or 2 is taken from every tribe in the game
(`0x4c2c60`). The sort is the `u16` at the start of the spell's row in
the table at `0x5a80d0` (`0x3e` bytes a model): 0 none, 1 a spell, 2 a
spell had only when bit 1 of `0x89d17d` is set. Model 9, the ghost
army, has a 1 two bytes on; in a game for one, the sort of such a
spell is set to 0 (`0x4c3200`), so on map 84 blue does not have it. A
spell's row also has, at 4, the mana a charge costs (`SPELL_*` in the
balance file), and at `0x2d` the most charges it can have (4, but 1 for
models 17 and 18).

Every tribe in the game gets `START_MANA` (30000) as the level begins
(`0x42b428`, into `0x955`, mana come in).

**What the people bring.** When the tribes are counted (`0x4ecac0`) on a
turn that is a multiple of four (`0x5aa44c` is 3; the counting at the end
of a turn is for the next, and the level's start counts too), each
person of a tribe brings (`0x41af80`): a brave 15 if busy and 4 if not
(`MANA_BUSY_BRAVES`, `MANA_IDLE_BRAVES`), a warrior, preacher, spy or
firewarrior 5 or 4 (`MANA_BUSY_SPECIALS`, `MANA_IDLE_SPECIALS`), the
shaman 30 (`MANA_F_SHAMEN`). Busy is carrying out an order (`0xa7`,
set only as the order is begun, so an order given this turn does not
count yet; nor does one given to a person waiting in state 14, which
carries nothing out unless it came there from state 10), or being inside a building (bit `0x80` of `0x0e`); a preacher who is preaching (in state
10 or 33 with an order of kind `0x11`, `0x1f` or `0x20`, `0x4df0e0`) is
idle unless bit `0x40` of `0x76` is set. The sum for the tribe is taken
at `HUMAN_MANA_ADJUST` (125%) for a human player and
`COMPUTER_MANA_ADJUST` (50%) for the computer (`0xc1f`: 2 human, 1
computer, 0 nobody), in 256ths, and added to `0x955`; `0x95d` keeps it.
With six idle braves and the shaman blue brings 67, red 27.

**Sharing it out** (`0x41a550`, later in the same turn than the count)
is done for every tribe in the game with nothing at `0x949`
(`0x41a590`):

* Mana owed (`0x951`, added to by `0x41a500`) comes in a part a turn,
  once `0xa05` has counted down: a 24th of it, at least 1 and at most
  1500, or a 240th of it when it is 241 × 1500 or more.
* The trainers come first; see "Training" under "Building". A tribe
  the computer does not play then has its spells' progress worked out
  for the advisor (`0x961`), if any spell it has is charging and not
  full (`0x41ad70`): the dearest of them by the cost at 4 of its row,
  its cost times how many there are, over the game's turns a second
  (`0x89d161`, 12) times the `i16` at `0x3a` of its row (the balance
  file's `SPELL_X_OPT_S`, seconds) over 4 (`0x5aa44c` + 1), plus the
  trainers' half of the mana come in (0 with none training). When the
  people bring mana (`0x4ed49f`) it is set to 0. For the player at this
  machine, from turn 1440 (`0x5a0`), with the people bringing no more
  than 38 256ths of it, the player is told text `0x25d` ("Your Spell
  Charge Rate is too low"), once a game (`0x499d90` with `0x800000`,
  kept at `0x89b739`), in a pop-up (`0x430bd0`, sound `0xe3`).
* A computer player's tribe (`0xc1f` 1) keeps all its mana in one pool
  at `0x94d` instead: what has come in is added to it, held between 0
  and `MAX_MANA` (1000000). On map 84 red's 30027 goes there.
* If mana has come in, it is shared out alike among the spells the
  tribe has, of sort 1, that charge and are not full. If there are no
  more of them than mana, each gets an equal part and buys what charges
  it can with what it has stored. One that is full after buying gives
  back what it has stored, and the sharing goes round again. What is
  left over is lost.
* Mana taken away (less than 0) is taken alike from the spells that have
  some, any that go below 0 giving back the difference to be taken again.
* `0x959` is summed anew, and `0x955` is 0.

So on map 84 blue's 30067 is shared among its 11 spells as 2733 each,
the 4 over lost, and every fourth turn it gets 6 more each.

**A shaman's death** (`0x4d5fe0`, as she is gone at the end of state 3,
`0x4d5cf0`, after her soul is made) costs her tribe a part of its mana.
Its mana is, for a human player (`0xc1f` 2), `0x959` and what its
trainers hold (`0x98` of each of its buildings whose row has bit 1 at
`0x5a7270`, `0x41ae60`), and otherwise its pool, `0x94d`. Of that it
loses `SHAMEN_DEAD_MANA_%_LOST` (25%, kept in 256ths at `0x5aa4e8`, 64)
from what has come in (`0x955`, `0x41a4f0`), so taken from its spells at
the end of the turn. Her killer (`0xb0`, if a tribe and another one) is
owed `SHAMEN_DEAD_MANA_%_GAIN` of it (25% in `constant.dat`, none built
in, at `0x5aa4ec`) through `0x41a500`, which adds to `0x951` and has it
wait 1000 turns (`0xa05`; 50 with bit 8 of `0x89c661`). Both players are
told, which only shows. In `cast-armageddon` blue's shaman, struck down
by red's Lightning, takes 11902 of blue's 47608, and red is owed as
much. What the tribe at this machine is owed is shown flying to its
panel (`0x482290`, its step 10), and once there the wait is over
(`0xa05` 0, unless bit 8 of `0x89c661`). That is drawn, by the frames
shown; in `cast-angel-long`, where blue's angel throws red's shaman,
blue's wait is over 25 turns on (999 at the end of the turn it is owed,
975 at the end of the 24th after, then 0).

A person's killer is set by `0x4da0d0` (unless it or the tribe is
`0xff`) by what kills it: Lightning, a swamp and others not yet looked
at. `pop-sim` notes it for Lightning, for hot ground (`0x44f2f0` with
flag 2: the tribe that heated it, for each person of a tribe in the
cells, but not the heating tribe's own shaman), for a volcano's
scorching (`0x50e5dc`, the tribe that made it) and for a swamp's taking
(`0x5115a9`); those are all the places there are (five calls). The
oracle reads
it but leaves it out of its comparisons: those the level loads have 0
there, and shamans `0xff`.

### Beaten

Every 16th turn after the 16th (`0x418e30`, from `0x4ec6f0` before the
things take their turns, unless bit 2 of `0x89c666` or `0x20` of
`0x89d17c`), the tribes are looked at:

* Each tribe in play (`0xc20`) whose `0x949` is not 0 nor more than
  `0x5f` has 16 added to it.
* If the player's tribe (`0x89c6f0`) is out (`0x949` not 0), nothing
  more.
* If it has people (`0x91d`), each other tribe of the level (from 1 up
  to the number of players, `0x96eac0`) not out with nobody is beaten:
  `0x949` 1 and `0x41b8b0`. If none is left (or the player's `0x93f`
  has bit 4), the player has won, once (bit `0x2000000` of
  `0x89c661`): its people but angels, through its list (`0x881`),
  unless past saving, go into state 41 (see "Celebrating" under
  "People"), and the game is over (the interface's part not ported).
* If it has nobody (or its `0x93f` has bit 2, when its people are
  first unshielded), it is beaten: `0x949` goes up by 1, the game is
  lost, and `0x41b8b0`. Bits 2 and 4 of `0x93f` (`0x20000` and
  `0x40000` of `0x93d`) are the player's alone, set by a computer
  player's script: tokens `0x491` (`0x49a1f0`, lost) and `0x492`
  (`0x49a1c0`, won), neither with an operand. Lost so, each of the
  player's people (its list at `0x881`) has flags `0x8000` (shielded)
  and `0x80000` (in a bloodlust) of `0x14` taken off and loses all its
  life (`0x4da080`, by nobody). On level 10 green's script says blue
  has lost on turn 591 of `atlantis-rise`.

**What is counted for the end of a level** (`0x969dc6`, twelve dwords a
tribe, cleared by `0x41b520`; `0x41b550` adds to one). 0, fights won:
the winner of a melee as it ends. 1, fights lost: each of two exchanging
blows whose life is gone (`0x4a39c0`). 2, tribes destroyed, the
player's alone, as another is found beaten. As a person dies
(`0x4d5cf0`): for a shaman 8 of its tribe and 5 of the killer's
(`0xb0`), for any other 6 and 3. 4 and 7 are buildings destroyed, an
enemy's (by the tribe at `0xaf`) and one's own: 4 as any building
goes whose `0xaf` names a tribe (removed, grown out of, come down, or a
vault sunk), 7 as one burns out or wears away to no wood. 9, vaults raided: each
spell (bit of 10) or building (bit of 11) that a discovery given as 1
gives, the first time (`0x41b580`). The screen's lines are texts 741 to
750 in the order of the table at `0x5add30`, under 735 to 740, with 248
or 249 above and 250 below.

With bit 8 of `0x89c661`, a game of several human players, it goes
otherwise after the first step (`pop_sim::defeat`):

* Each of the four tribes in play and not out that has nobody
  (`0x91d`) is beaten, `0x949` 1 and `0x41b8b0`, the player's own too
  (for that, the interface is told the game is lost).
* Of those left, if two or more and every two of them are allied both
  ways (the table at `0x9608b6`, a bit for each tribe), or if one, each
  has won: once, bit 1 of its `0x941` is set and its people but angels
  (model 8), unless past saving, go into state 41; for the player's
  own the interface is told the game is won. Then `0x4164b0` (the
  interface's, not looked into).

A tribe beaten (`0x41b8b0`), unless forsaken (bit 1 of `0x93f`, which
is bit `0x10000` of `0x93d`: set by a script or as its shaman's lives
run out, so that she makes no site, leaves no soul and does not come
back), has an effect of model 77 made that sinks its stones as
Armageddon's does (see "Armageddon"), and the cells about its site are
made nobody's (`0x44ff80(site, -1, 0)`). Then, through the things in
use, newest first, those of its tribe: a building falls (bit `0x40` of
`0x9c`, below); a ghost (flag `0x800` of `0x10`) is removed; an
angel of death is left with 2 life; and the soul of its shaman (type
10, model 12, of kind 7) is removed.

A falling building's damage (`0x9e`) is set to what its kind bears
(`0x5a7256` of its row) less 16 for each of the low four bits of its
slot (`0x24`). In each of its turns (`0x403280`, after `0x408ed0` and
before it wears, `0x4092a0`) it is damaged by `0x18` and a draw of up
to `0x7f` more, so that it loses wood every few turns, under way again
from the first, until none is left and it is gone. In `beaten-hut` a
hut made for blue just before it is beaten falls so from turn 831 and
is gone on turn 886.

A tribe out is passed over when mana is shared out, and Armageddon
(`0x419480`) sees it in play only while its `0x949` is `0x60` or less.
In `cast-armageddon` blue is beaten on turn 831, its shaman struck
down and nobody left.

## The computer players

A tribe the computer plays (`0xc1f` 1 in its record) has a player that
takes its turn in the world update before the things take theirs
(`0x461510`, after `0x4b3920`): for each tribe up to the number in the
game (`0x96eabf`) that is not out (`0x419480`: in play, `0x949` at most
`0x60`) and has no bit `0x40` in its `0x941`, `0x4615f0` if the computer
plays it, otherwise `0x4f6c20`. (Before that, every tribe in play has its
wait to cast, `0xc5e`, counted down; see "Spells". None of this while
Armageddon is on: the interface sets bit `0x100000` of `0x895da4` with
flag 2 of `0x89d17c`, `0x427b74`.) `0x4615f0` is the
whole computer player. In order:

1. Its wait at `0x5bd` goes down, if not 0.
2. If its flag `0x40000` (in `0x596`) is set, its buckets are counted
   down: one for each of 22 spells, four bytes each from `0x53e`, how
   many times more it may come due (a byte), how long it takes in 64
   turns (a byte, `0x53f`) and the turns left (`u16`, `0x540`). A bucket
   with turns left counts one down; when it reaches 0 and it may come
   due again, that count goes down too, and if it is not then 0 the
   bucket starts over.
3. `0x461f90` looks through its ten tasks (`0x52` bytes each from
   `0x74`; bit 1 of the first `u32` in use) and marks those whose thing
   is gone given up (flag 2), by the kind's entry at `0x4623bf`. A thing
   is gone when its slot holds nothing alive (bit 1 of `0x0c`) with a
   class; in the first of `made_with` (`0x32`) 0 counts as gone too.
   Kinds 1: `0x06`; 3: `0x06` and `0x32`; 6, 7 and `0x10`: `0x32`; 8:
   `0x32` up to stage 2; 9: `0x0a`, cleared rather than given up; `0xb`:
   `0x32` but at stages 2 and 3; `0xd`: `0x00` and `0x32`; `0xe`: by
   `0x4f25a0` (not ported); `0xf`: `0x32` from stage 5; `0x11`: `0x18`,
   `0x16` and `0x32`; `0x12`: `0x18` and `0x32` if set; `0x13`: `0x18`
   and `0x16`; `0x14`: `0x32`, cleared rather than given up. Fields
   other than `0x32` count only when set.
4. Its script runs (`0x48c6b0`; below).
5. The rest: a step of one of its tasks (`0x4623e0`, see "Tasks"), but
   on two turns in 64 its ideas for new tasks (`0x4625e0`, see "Ideas
   for new tasks") or a reach worked out from its people;
   `0x45ff30` (its shaman defending, below), `0x4c6a20`, `0x4c6760`,
   `0x4f6c20` (the land it may build on, see below), `0x4c6680`,
   `0x4d0860` (only if `0x4c6a20` did not cast); and every 16 turns,
   people sent to tasks (not ported, but the steps of tasks of kind
   `0x18`, the ideas and the land). Of those: when twice the tribe's
   index, the turn and 3 make a multiple of 16, with a task of kind
   `0x13` wanted (`0x4627f0`) and one free, the first of its people at
   ease in a vehicle it drives that would be sent home (`0x4f92b0`, see
   kind `0x13`) has a task of that kind made for its vehicle (`0x16`)
   at stage 3, `0x18` 0; and when it and 5 make a multiple of 16, one of
   kind `0x11` for one of its people (below).
6. When twice the tribe's index, the turn and `0x11` make a multiple of
   256, the first of its buildings (`0x885`) that is a boat hut (model
   13) has the sea before it counted: from the half cell of its corner
   (`0x7a`, `0x7c`), 6 half cells along z, along x, back along z or
   back along x by its angle over `0x200`, `0x4f6fd0` counts the cells
   all sea (flag 2 of the kind's row at `0x5aa328`) it can reach, up to
   100. If that cell is not sea it begins from the first of those 2
   half cells along x, back along x, along z and back along z that is
   (-1 with none). From each half cell of a list it takes (99 of them;
   writing past the last gives `0x65`), the cell is counted if sea and
   not yet counted, then along x back and then on, while sea, not
   counted and fewer than asked, each cell is counted and those beside
   it along z and back along z, sea and not counted, are put on the
   list. With fewer than 100, attribute `0x2d` is set to 1, the hut is
   on a lake; with attribute `0x2c` set as well, `0x40a0c0` first
   first sets the hut to be dismantled (see "Dismantling"). On level 12 the
   count runs from turn 1001 and fills the list each time.
7. With flag `0x80000` (set by `0x4f1d00` as something of the tribe's
   is hit by a firewarrior's shot on its land, which keeps where at
   `0x5bf` and the shot's place at `0x5c1`), unless a task of kind 8 in
   use has its half cell (`0x10` of its record) within `0x19` of `0x5bf`
   by `0x49c720` (`0x4f3fa0`), when the flag is kept: with a task of
   kind `0x18` in use, or 5 or more of the tribe's firewarriors in the
   9 by 9 cells about `0x5bf` (`0x4f5400` with 4), the flag is cleared.
   Otherwise, of the 80 cells of the square rings about `0x5bf`
   (`0x49c890`), the first free to rest in (`0x518200`, at its middle)
   nearest `0x5c1` is taken (`0x4f1bb0` with 5; `0x5bf` itself with
   none), and with a task free the flag is cleared and it is made of
   kind `0x18`, stage 0, made with 0: going to that half cell (`0x00`)
   by marker 0 with no second (`0x08`, the other three -1; `0x10`), 4
   firewarriors and none of the others for it, at entry 0, not held. With
   none free the flag is kept for the next turn (`pop-sim::attacked`).

**People sent home after a fight** (in `0x4615f0`, every 16 turns as
above). Each of the tribe's people (`0x881`) done fighting
(`0x4f39f0`: state 33 at stage 3, or at stage 2 with `0xa8` 5 or more)
that guards (`0x4df1c0`) or is under an order of kind `0x11`, `0x1f` or
`0x20` (`0x4df0e0`) is let go of its orders (`0x436ca0`, `0x4e9b40`),
put in its default state (39 for a shaman in Armageddon) unless bit
`0x10` of `0x0e`, and rests where it stands (`0x68`; the yard's cell if
a building stands in its cell, `0x4044b0`). Any other, with a task free,
none of kind `0x11` holding it (`0x4f7920`) and one of that kind wanted
(`0x4627f0`: its bit in `0x59a`, and none in use), gets a task of kind
`0x11` made with it, stage 0; one a pass (`pop-sim::to_fetch`).

**Kind `0x11`, fetched over the water** (`0x4c9bf0`,
`pop-sim::to_fetch`). Made with a person (`0x32`); with it gone or the
task flagged 2, it ends (`0x4f6840`, `0x462770`). Stage 0 (then 2):
its half cell (`0x10`) and where it was going (`0x4f`, `0x51`; `0x12`)
are kept, and `0x421da0` looks along the line between them, a half
cell at a time as a search steps (`0x421f30`, `0x422020` from the land,
with the walking map as last set), for the first cell it may not walk
on (3), not land all over (4) or with a building that bars it (1): by
land (0), the person's flag `0x10000000` of `0x10` is cleared and stage
`0xb`; otherwise `0x22` is 1 for 4, else 2, and with balloons
(`0x4f6af0` 3, the tribe's count of the model at `0xba5`) stage 3,
with boats (1) stage 4, else as by land. (From a boat in a cell not
land all over it looks as from the water: not ported.) Its place
(`0x00`) is the half cell of the reincarnation site (`0x911`), `0x04`
2000, `0x0a` `0x3c`, `0x0c` 4 (things of type 4), `0x0d` the tribe.
Stage 3 asks for a balloon (`0x0e` 3, `0x0f` 4) and stage 4 for a boat
(1, 2), stage 5. Stage 5 (`0x4f9050`) looks through the vehicles
(`0x890324`) for one of the type and models, got into, held by no task
(`0xa2`) and `0xa3` 0, its driver (`0x7a`) of the tribe, at
ease, not held, and a seat free, keeping its half cell (`0x02`) and
number (`0x08`); with none, a balloon asked for with `0x22` 1 and
boats goes to stage 4 (`0x0a` `0x1e`), else as by land. One found is
held (`0x4f24c0`), its number at `0x16` and half cell at `0x1a`, stage
6, which waits to gather (`0x4f5c80`, stage 7): its driver, or with
the vehicle gone one picked near the site (`0x4f7dc0`), is kept at
`0x18` and told to wait (state 14), stage 8, `0x5b1` 20; none, as by
land. Stage 8 is 9 (`0x4f5d10`). Stage 9: the driver, if not in the
vehicle, is told into it (order `0x16`), and then to take it (order 3)
to the person: a balloon straight there; a boat by a way from where it
was to the person (`0x4ea920`), to the place after the last over water
on it (or that one, last), kept at `0x10`, by the first cell of the
sea near that (`0x4f2d40`, 2) if any; with no such way those waiting
are let go (`0x4f65e0`), the flag given up, stage `0xb`. With no driver,
as by land but on to 10. Those waiting are let go (`0x4f6440`,
`0x4359b0`, `0x418ce0` `0xe`), stage 10. Stage 10: either gone, `0xb`;
the vehicle's `0xa3` is `0xff` (it counts down one each of the
vehicle's turns, `0x463780`, and while set keeps the vehicle from
being taken up by a task or sent home), and once the driver is at ease
and the vehicle at rest (`0x465650`), it is let go, the person forgets
going round things and is in its default state, stage `0xb`, which
lets go of the tribe's vehicles held by it (`0x4f24d0`) and ends the
task. On level 14 yellow fetches a brave stranded on blue's island
after its attack by boat, as the original does.

**Kind `0x12`, a vehicle taken** (`0x4ca320`, `pop-sim::to_take`).
Made with nothing; the vehicle to take is kept at `0x32` (`0x68`). With
it set and gone, or the task flagged 2, it ends (`0x4f6840`,
`0x462770`). Stage 0 is 3. Stage 3: `0x16` and `0x18` 0, and a vehicle
to take (`0x4f9180`, below); none, stage 10. Found, its flag `0x200` of
`0x92` is cleared, it is kept at `0x32`, and the fields kind `0x11`
looks for a vehicle by are set: `0x00` the half cell of the
reincarnation site, `0x04` 2000, `0x0a` `0x1e`, `0x0c` 4, `0x0d` the
tribe, `0x0e` `0xff` (any model); stage 4. Stage 4 (`0x4f9050`, as
kind `0x11`'s stage 5): none, `0x16` 0 and stage 10; found, its driver
(`0x4f2440`) and it (`0x4f24c0`) are held, it is kept at `0x16` and its
half cell at `0x1a`, stage 5. Stage 5 gathers (`0x4f5c80`, stage 6).
Stage 6: one picked near the site (`0x4f7dc0` with 1, any kind) is
kept at `0x18` and waits (state 14), stage 2, `0x5b1` 20; none, stage
10. Stage 2: with that one gone, the task lets go (`0x4f6840`), stage
3. Else its half cell is kept at `0x10`, and of the half cells of rings
8 to `0x17` about the vehicle's (`0x49c890`), the first whose cell's
middle is free to rest in (`0x518200` 0), or the vehicle's, at `0x12`;
`0x421da0` looks along the line from it there: nothing, `0x16` 0 and
stage 7; something and `0x16` 0, the task lets go, stage 3 and the
vehicle gets the tribe's bit `1 << (tribe + 10)` of `0x92` (tried);
else stage 7. Stage 7 is 8 (`0x4f5d10`). Stage 8: told into the
vehicle at `0x16` (order `0x16`, its half cell `0x1a`), if any; to
walk to the first cell of the sea within two cells of the vehicle to
take (`0x4f2d40`), if any; and into that vehicle (order `0x16`); those
waiting let go (`0x4f6440`, `0x4359b0`, `0x418ce0` `0xe`), stage 9,
`0x1c` 0. Stage 9: with the person gone, the vehicles held are let go
(`0x4f24d0`), stage 3, the vehicle tried. Else `0x1c` goes up by the
tasks in use (`0x462750`); past 600, unless the person drives the
vehicle it is in, it lets go of its orders (`0x436ca0`), forgets going
round things (`0x4e9b40`), is in its default state and rests where it
stands (`0x405090`), and stage 3, the vehicle tried; then (either way)
once it is at ease the vehicles held are let go, stage 3, the vehicle
tried. Stage 10 lets go of the vehicles held (`0x4f24d0`) and the
people (`0x4f2520`), clears the tribe's tried bit on every vehicle
(`0x4f76a0`), and ends the task.

A vehicle to take (`0x4f9180`), by the list of vehicles (`0x890324`):
one never got into (flag 2 of `0x92` clear), or a boat (models 1 and 2)
while fewer boats than attribute `0x25` have someone aboard driven by
one of the tribe's people at ease (`0x4f7870`), or a balloon (3 and 4)
likewise with attribute `0x26`; held by no task (`0xa2`), nobody aboard
(`0x9e`), its `0xa1` the tribe or one not allied with it (`0x4f6800`),
not tried, at rest (`0x465650`), not at rest by the tribe's own land
(`0x4f3b20`), and no task of the kind made with it (`0x4f76e0`).

**Its shaman blasting enemies into the sea** (`0x4c6a20`). On turns
when the tribe's index, the turn (`0x89d188`) and 7 make a multiple of
32, with a shaman (`0x89d`) and mana (`0x94d`) more than Blast's cost
(spell 2, `0x5a8150`) and 50000 besides while it has no more than nine
people (`0x91d`; `0x4f4d40`, which would also count the spells of a
task of kind `0x14` she is held to), she looks at the half cells of the
square rings `0x18` to `0x4e` round hers (`0x49c890`, from the half cell
she stands in, the low bits cleared). A cell is looked at by the first
byte of its kind's row at `0x5aa328`: a shore cell (`0x3c`) with one all
sea (2) beside it, or one all land (1) with a shore cell beside it,
beside meaning the cells along z, back along z, along x and back along
x, the first that is so. There, with more of the other tribes' people
than of anyone's in the cell (`0x4f45c0`: of a tribe, without flag
`0x10000` of `0x0c`, not a wild man nor an angel of death, not in state
23, not invisible, not a spy disguised as the tribe's, and of a tribe it
is not allied to count one; the rest of a tribe count one against),
and if she may cast (`0x4c2d80`) and the tribe may cast Blast more
(`0x4f2100`), she casts it (`0x4f4de0`) at the cell on the other side of
it from the one beside, so the blast throws them towards the water. The
look goes on to the last ring. On level 12 she never does.

**An attack on the shaman of tribe 0** (`0x4c6680`). With a half cell
at `0x59e` (not -1) and no task of kind 8 within `0x19` of it
(`0x4f3fa0`), a free task, the shaman of tribe 0 (`0x89d1c8 + 0x89d`),
and a task of kind 8 wanted (`0x4627f0`), one is made against her at
that half cell (`0x462790`, `0x4f4030`); `0x59e` goes back to -1 in any
case. Nothing but the player's setting up (`0x461d9f`) writes
`0x59e`, and that sets it to -1, so this never acts.

**Its shaman's spells** (`0x4d0860`), last of all on each of the
player's turns. With no shaman, `0x52e`, `0x53a` (never set otherwise)
and the four places at `0x532` are cleared. Otherwise, the first of
these that casts (`0x4f4de0`) ends it; "may cast" is `0x4c2d80` and the
tribe's buckets allowing it (`0x4f2100`), and "within reach" is
`0x4f3040`: the half cells apart (`0x49c720`) no more than her reach in
cells (`0x4c2e00`) squared and 2.

1. With attribute `0x20` (how often, *n*) not 0, and mana (`0x94d`)
   more than Blast's cost and 50000: in state 25 or 29 (fighting) she
   blasts where she stands, if she may cast and the turn (`0x89d188`)
   is a multiple of 4*n*; else with flags `0x2000` (the script's `0x5f`)
   and `0x1000` (set by `0x4f1d00` as her tribe's person is struck by a
   shaman; not ported) and she may cast, `0x1000` is cleared, and Blast
   goes where `0x4f4680` puts it for her own half cell, if within reach.
2. With flag `0x4000` (the script's `0x61`) and *n* not 0, she may cast
   Lightning, the tribe's index and the turn make a multiple of 4*n*,
   and the tribe the script chose (`0x5ba`) has a shaman who is not her
   own nor an ally's (`0x4f6800`), without flags `0x82007` of `0x0c` or
   `0x400` of `0x10`, and the tribe has a charge of Lightning or its
   cost (`0x4c29a0` 3, or `0x5a818e`): Lightning at her half cell, if
   within reach.
3. With flag `0x8000` (the script's `0x63`), as often but `2n` turns
   later and paid as in 2: the chosen tribe's buildings (`0x885`, even
   her own tribe's) are looked through for a finished guard tower
   (model 4, state 2) with people inside (`0xa6`), its first (`0x86`) a
   firewarrior or a preacher; Lightning at the half cell of its front
   (`0x404420`), if within reach.
4. Each spell of her list gets how far she can cast it (`0x4d1450`, at
   `0x09` of the entry): 0 unless the tribe's mana is at least its cost,
   what the entry keeps, and the costs of the spells of a task of kind
   `0x14` she is held to (`0x4f2f50`). With none, as with no shaman.
   Else `0x530` is `4(r + 1)r - 1` for the furthest *r*, and `0x52e`
   goes back to 0 when beyond it. `0x50` times, she looks at the cell of
   the half cell `0x52e` of the square rings round hers (`0x49c890`),
   and `0x52e` counts up. The first in it of another tribe (not a wild
   man, not an ally's, not invisible, not a spy disguised as hers) has
   the half cell (1 for 0) kept: unless one of the four kept is within
   3 half cells of it each way (`0x4f2fc0`), every one of the four that
   is 0 becomes it. If it is a preacher someone listens to (`0x40` of
   `0x76`) and she may cast, she casts the first of Blast, Insect plague
   and Lightning the tribe has (`0x4c29a0`) and the mana for, the
   buckets allow and that reaches. Then on turns that are a multiple
   of 16, if she may cast, `0x4d11b0`: the places kept are gone through
   and cleared up to the first with enemies about it (`0x4f4030`, 4
   cells each way: their strength not 0). There her list is narrowed
   (`0x4d1340`): on the tribe's own land (`0x4f3ef0`) to the entries
   for it (`0x0b` set) with as many warriors, firewarriors and
   preachers about as their `0x0a`, elsewhere to the others with as
   many enemies about; the reach of the rest is made 0. The first
   entry with a reach, the buckets allowing it, within reach, and for
   Swamp land all over (flag 1 of its kind's row at `0x5aa328`), with a
   place from `0x4f4680`, is cast there.

Where a spell goes for the enemies about a half cell (`0x4f4680`):
Burn, Insect plague, Invisibility, Erosion, Land bridge, Earthquake,
Flatten, Volcano and Shield there. Blast and Hypnotise: of the cell and
the first `0x30` half cells of the rings about it, the first with the
most enemies over others (the count of `0x4c6a20`), if more than none.
Lightning, Whirlwind and Firestorm: with a shaman given (stage `0x11`),
the half cell asked; else
of the cell and the first `0xe0` of the rings about it, at an enemy
building in state 2 (its half cell), or at an enemy person where the
cell has six enemies over others (the half cell asked, even for a cell
of the rings). Ghost army, Swamp and Angel of death: there, or the first
of `0x18` of the rings about it, where no building stands (cell flag
`0x200`). Anything else nowhere.

On level 12 the computer players keep their lists, look round and keep
places as the original does on all of the first 1610 turns; none of
them casts by this in 3000 turns.

**Its huts shared out** (`0x4c6760`). On turns when the tribe's index,
the turn (`0x89d188`) and 3 make a multiple of 64, the tribe's
buildings (`0x885`) are gone through to the first finished one (state
2) with someone inside (`0xa6`):

* A large hut (model 3): the first inside not in state 14 is sent in
  (`0x43b180`, kept: bit 1 of `0x14`) to the first finished small or
  medium hut with room; or, a brave, to the first full one with no
  brave inside, and that hut's last one inside is sent into the large
  hut. With no such hut, nobody. With everyone inside in state 14, the
  next building.
* A small or medium hut that has grown as far as it does (`0xa0` up to
  `0x5a725e` of its row, 2400), with no brave inside: its last one
  inside is sent to the first finished small or medium hut not grown so
  far, with room, if any. With a brave inside, the next building.
* Any other building: the next.

On level 5 red's brave 1416 goes so from its large hut 593 to the small
hut 608 on turn 2876.

**The shaman defending** (`0x45ff30`). With flag `0x100` of `0x596`
(where to defend set, `0x46e`), its shaman (`0x89d`) there, at ease or
the stage at `0x474` 0, and no task of kind 2, she goes by the stage;
otherwise, and on every turn whose low byte is 0, the stage is 0. (So
one not at ease goes from 0 to 1 and back to 0, turn about.) The
cells looked at go about the half cell at `0x45e`: by `0x464`, 0 for the
cell and then the square rings round it a cell a step (`0x49c890`,
turned a quarter), up to `0x462`, `0x468` of them a turn, and no more
than two ways tried a turn. By stage:

* 0: 1. 1: 2, `0x464` 0, `0x468` 1, `0x462` 9, `0x45e` where to defend.
* 2: (`0x460270`) in each cell the first finished guard tower of the
  tribe's is kept at `0x472`, and if a way is to be had from the
  shaman's cell to its yard (`0x4ea920`, which leaves the route made),
  its yard's half cell at `0x470`. With one, if it is full (its count at
  `0x5a7248`) and the shaman is not the first inside, the first comes
  out (`0x407490`); stage 3, and the shaman, at ease, is told to go in
  (`0x43b180`), or else it is stage 0. Past the last cell, stage 4.
* 3: once she is inside (bit `0x80` of `0x0e`), 7; in state 33, 0.
* 4: 5, `0x464` 0.
* 5: (`0x460420`) the first cell she has a way to goes to `0x470`, and
  stage 6; past the last, 0.
* 6: within `0x3ff` each way of the middle of that cell, 7; otherwise
  she is told to walk there (`0x43b2a0`), every turn anew.
* 7: `0x468` 9, `0x462` `0x51`, `0x45e` where to defend.

As the level begins, each tribe the computer plays is set up by
`0x461d70` (from `0x42b660`, which marks the tribe 1, or 2 for the
human player's): `0x36` to `0x5c6` of its record cleared, `0x36e` on
filled from a table, `0x59e` set to -1, `0x5be` to 11, every bucket's
length to 1, its attribute `0x2b` to 12, and its script given a block
with nothing in it if it does not begin with one.

### The scripts

Each player after the first has a script, `levels/cpscrNNN.dat` by the
number the header gives the player (see "Mana" under "Tribes"), loaded
whole into a record of `0x3108` bytes at `0x95d7b2 + 0x3108 × tribe`
(`0x486550`; a file that is not there gives the empty script of
`0x492be0`). The record is:

| Offset | Size | What |
| --- | --- | --- |
| `0x0000` | 2 × `0x1000` | Tokens. The first is 12 (not read); the script proper begins at the second |
| `0x2000` | 8 × `0x200` | Values: a kind (0 a number, 1 one of the script's variables, 2 one of the game's values) and what it is |
| `0x3000` | 4 × 64 | The script's own variables |
| `0x3100` | 4 | Where the values are (set when loaded) |
| `0x3104` | 4 | Where the script has got to while it runs |

A player's attributes are `0x30` bytes at `0x9607ea + 0x30 × tribe`,
straight after the tribes' spells (see "Mana"), and are game values
1000 to `0x417`.

A script is blocks one after another, each `0x3eb` (begin), statements,
`0x3ec` (end), until `0x3fb`. A statement is:

* `1000` (if), a condition, a block, perhaps `0x3e9` (else) and a block,
  then one token more (`0x3ea`), passed over. A block not run is
  passed over by counting begins and ends.
* `0x3ed` (every), the index of a value whose number (not what it is) is
  a mask, perhaps the index of an offset, and a block: the block is run
  when the mask has no bit in common with the tribe's number plus the
  world's turn (`0x89d188`, not yet counted up for the turn) plus the
  offset. The scripts give a power of two less one.
* `0x3ee` (do), a command and its operands (`0x48cc60`; below).
* `0x3ef`, `0x3f0`, `0x3f1` (set, increase, decrease) a variable or
  attribute by a value (`0x48ef00`); an attribute keeps the low byte.
* `0x401`, `0x402` (multiply, divide) two values into a variable or
  attribute (`0x48ed90`); a division by 0 gives 0.
* A token of 0 is made `0x3ec`, ending the block. Any other token there
  is never left: the game would hang.

A condition is `0x3f4` to `0x3f9` (greater, less, equal, not equal, at
least, at most; signed) and two values, or `0x3fc` (and) or `0x3fd` (or)
and two conditions, both of which are weighed. The operands of a
statement are indices of values. What a value is (`0x48f350`): a number
itself; a variable's value; or a game value:

| Value | What |
| --- | --- |
| 0 | The world's turn (`0x89d188`) |
| 1 | The tribe's people (`0x91d`); 2 to 5, those of each tribe |
| 6 | `0x9608ac + 2 × (tribe − 1)` (not looked into) |
| 10 | The wild men (`0x89bc76`) |
| 11 to 14 | Each tribe's computer mana (`0x94d`) |
| 1000 to `0x417` | The player's attributes |
| `0x418` | Its own computer mana |
| `0x419` to `0x428`, `0x429`, `0x4da` | What a charge of spell 1 to 16, 18 and 19 costs |
| `0x42a` to `0x439` | How many of its buildings stand finished (`0xb7d`), by model 1 to 16; if flag `0x10000` is set, how many there are at all (`0xbaf`), and the flag is cleared |
| `0x43a` to `0x479` | The same for each tribe, 16 each |
| `0x47a` to `0x47f` | How many of its people there are, by model 2 to 7 (`0xa2b`) |
| `0x480` to `0x497` | The same for each tribe, 6 each |
| `0x498` to `0x49f` | `u16`s from `0xa1f` of the tribes' records (not looked into) |
| `0x4a0` to `0x4c9` | Numbers: 1 to 16 (`0x4a0`), `0x12`, 2 to 7 (`0x4b1`), 1 to 8 (`0x4b7`), 10, 11, 13 to 16 (`0x4c2`), 0, 0, 0, 999 |
| `0x4ca` | How many of its vehicles are ready to be used (`0x4f2340` with 1): of the vehicles (`0x890368`) of its tribe (`0x2f`), those without `0xa2` or `0xa3`, at rest (`0x465650`) with flag `0x200` of `0x92` or at rest by its land (`0x4f3b20`), and not got into (`0x9e`) or driven (`0x7a`) by a person at ease (flag 8 of the state's row at `0x5a6f79`) not held to a task (`0xaf`) |
| `0x4d6` | Worked out by `0x4f3350` (not looked into) |
| `0x4d4` | How many more tasks the player has room for: 10 less those in use (`0x462750`) |
| `0x4cb` to `0x4d3` | `0xba7`, `0xbab` of the tribes' records (not looked into) |
| `0x4d5` | A number from 0 to 99: the game's seed drawn, modulo 100 |
| `0x4d7` to `0x4d9` | The human player's view: its angle, and `& 0xfe` of the high bytes of its x and z |
| `0x4db` to `0x4de` | `0x13`, `0x11`, `0x15`, `0x14` |

A command is its token less `0x404`. The scripts that come with the game
use about 120 of them, with 0 to 13 operands; an operand is mostly the
index of a value, sometimes `0x3fe` or `0x3ff` (on, off) or another
token. Those ported, which only set what the player keeps:

* `0x00` to `0x17` but `0x15`: switch bit *n* of `0x59a` (what the
  player is to be doing) on or off. `0x0a` also takes a place (x, z)
  first: while its bit is on, flag `0x100` is set and the place kept at
  `0x46e`, else the flag is cleared.
* `0x25` clears flag `0x10`; `0x26` sets it and a marker's number at
  `0x5b7`; `0x27` sets `0x5b8`: the place a task of kind 9 watches
  about (the marker, `0x89b7a5 + 2 × n`) and how far.
* `0x29`: a place (x, z), at `0x5a4` as bytes, and flag `0x20`
  (`0x4f5280`); `0x2d`: a marker, its place at `0x5a6` and flag `0x40`
  (`0x4f44b0`). What reads them is not looked into.
* `0x35`: `0x5a8` is the number of a value, not what it is.
* `0x1f` (`0x48fc50`, 13 operands): an attack, a task of kind `0x14`
  (below). A tribe (a token `0x45e` to `0x461`, else a value), how
  many, what (`0x42e` a marker, `0x42f` a building, `0x430` a person),
  which (a marker's number, or a kind of building, `0x4c7` none), a
  number made with, three spells, how (`0x436` on foot, `0x437`
  balloons, `0x438` boats), a byte kept at `0x27`, a marker to go by
  (-1 none), a marker to cast at (`0x2f`) and a byte kept at `0x30`.
* `0x42`: `0x5b2`, the side of the place it builds about that a task of
  kind 0 lays buildings out on (`0x4f3db0`).
* `0x51` and `0x52` set and clear flag `0x400`; `0x59`, `0x5f`, `0x61`
  set `0x800`, `0x2000`, `0x4000`; `0x60` and `0x62` clear `0x2000` and
  `0x4000`; `0x63` and `0x64` set and clear `0x8000` (`0x4f2a60` to
  `0x4f2ab0`; level 8's red sets it on its first turn); `0x6c` sets
  `0x10000`.
* `0x86`: `0x5ba`, a token `0x45e` to `0x461` as 0 to 3, else a value.
* `0x24` (`0x492b40`, `0x4f6a10`): a spell, a marker and a number not
  read. Unless the tribe has a charge of the spell (`0x4c29a0` gives 3)
  or its mana (`0x94d`) is at least the spell's cost, or it already has
  a task of kind `0xe`, one is made in the first free slot with the
  three. Level 10's green asks for spell 10 at marker 0 on turn 133.
* `0x30` (`0x492790`): an owner (a token `0x45e` to `0x461`, else a
  value), a spell and a variable. Into the variable goes how many times
  that tribe's shaman has cast the spell (`0xc26 + model`, a byte each
  for models below `0x16`, cleared as the level begins and counted up
  as a spell is set up, `0x4c14c0`). Level 10's green reads its own
  casts of spell 10 every 16 turns.
* `0x5e` (`0x491db0`): an owner (a token `0x45e` to `0x461`, else a
  value), what (token `0x42e` a marker, `0x42f` a building, `0x430` the
  shaman), which (a marker's number, or a building's model, `0x4c7` for
  any), a value and a variable. The place is the marker's, or the
  thing's an attack would go for (see kind `0x14`: the first building
  of the model, `0x4f5240`, or the shaman, `0x4f25a0`; else a building by
  the seed, `0x4f6100`; else a person by the seed, `0x4f6180`), at a
  building's front (`0x404420`). `0x5aa`, `0x5ac` and `0x5b0` are
  cleared; with a thing or a marker and the value set, `0x5b0` is 1,
  `0x5aa` the place and `0x5ac` the thing (0 for a marker). The place
  is then moved to the first cell free to rest in about it
  (`0x4f5d30`), and `0x4f2c70` picks one of the player's people as a
  task does (`0x4f7dc0` with no kinds and flags 7) about the middle of
  its land (`0x4f6020`) and tries a way for it (`0x4ea920`) from the
  middle of the middle's cell to the middle of the place's: the
  variable is told 1 if found, else 0; -1 with nothing to go for or
  nobody picked. Unless 1, `0x5b0` is cleared again. Level 17's
  computer players ask early on whether they can get to the player's
  buildings.
* `0x28` (`0x492680`): an owner (a token `0x45e` to `0x461` as tribes 0
  to 3, `0x422` as -1, wild men; else a value), a marker, a reach in
  cells and a variable. Into the variable goes how many people (type 1)
  of that owner are in the cells of the square about the marker's half
  cell, `reach` cells each way, the half cells wrapping round the map
  (`0x4f54f0`). Level 3's yellow counts blue's people about its marker
  7, 8 cells each way, into its variable 9.
* `0x88`: off sets bit `0x10000` of the tribe's flags (`0x93d`), so that
  its shaman makes no site of her own (see "The reincarnation site"),
  and makes the cells about its site nobody's (`0x44ff80(site, -1, 0)`);
  on clears it.
* `0x89`: flag `0x20000` (wood to the middle, idea `0xb`) on or off.
* `0x8a` (`0x491490`, `0x4f2220`): four values, the first and last of
  the square rings to look for wood in (`0x5bb`, `0x5bc`) and the half
  cell to look about, x and z (`0x5ae`). Level 9's red looks in rings 5
  to 40 about (`0x46`, `0x50`).
* `0x90`: flag `0x40000` (the buckets) on or off; `0x91`: a spell's
  bucket length (`0x53f + 4 × spell`); `0xa8`: `0x5be`, how far its
  buildings reach (see "The land a tribe may build on").

And of those that do more:

* `0x36` (`0x4e5530`): x and z of a half cell; `0x4f` (`0x492160`,
  `0x4e54e0`): x, z, a model and a fourth value, read and not used. A
  task of kind 0 is made in a free one (with none, nothing), whether
  one is wanted or not, with a guard tower (model 4) or the model, the
  half cell, and 1: the building goes there. Level 9's yellow has
  towers laid out so.
* `0x44` (`0x4e66e0`): a count and a marker. A task of kind `0x1a` is
  made with them in a free one (`0x462730`; with none, nothing), and
  `0x48` to `0x4d` of it are attributes `0x0b`, `0x0c`, `0x0d`, `0x10`,
  `0x11` and `0x13`. Level 9's yellow sends 1 to marker 16.
* `0x3f` (`0x48ff60`): an entry, two markers and four counts. The entry
  (8 bytes at `0x476 + 8 × entry`, ten of them, set to markers -1 as the
  level begins) gets the markers and the counts of braves, warriors,
  firewarriors and preachers, each held to 0 to 100. The entry is not
  checked: one past the tenth writes into the spells at `0x4c6` that
  follow, as level 11's script does with entry 10, which leaves spell
  entry 0 with no spell but bytes in its `0x00` to `0x05`. Level 18's
  yellow writes entry 11, which puts 37 in spell entry 0's spell: the
  original then reads that spell's cost and range from past the end of
  its table of 22 spells (into the boat seats that follow), and works
  out a reach for it (97). `pop-sim` takes such a spell never to be
  afforded, so its shaman looks about with a reach of 0 there.
* `0x50` (`0x4902e0`): an entry and five values. The entry (`0xc` bytes
  at `0x4c6 + 0xc × entry`, eight of them) of the spells the shaman
  casts where she finds enemies (see "Its shaman's spells") gets the
  spell (`0x08`), mana to keep over its cost (`0x00`, an `i32`), a
  number not read (`0x04`), how many enemies there must be at the least
  (`0x0a`), and whether it is for the tribe's own land (`0x0b`). On
  level 12 each computer player sets one or two.
* `0x40` (`0x490440`): four entries or -1. A task is made that sends
  people to their markers, one entry after another (`0x4e6550`; see
  "Tasks"), held to it if flag `0x800` is set, which it clears.
* `0x41` (`0x492090`): four entries or -1. Of each entry's markers
  (`0x476` and `0x477` of the tribe, -1 for none), those of the tribe
  who guard or patrol about them, as a task counts them (`0x4f3720`, as
  `0x4f3880`), are told to walk (`0x43b2a0`) to the corner of the half
  cell in the middle of the tribe's land (`0x4f6020`, `& 0xfefe`).
  Tribe 3 in `atlantis-rise` calls its firewarriors back so on turn 517.
* `0x37`, `0x38` (`0x4929c0`, `0x4e6470`): a marker (for `0x38`, two),
  four counts as for `0x3f`, and with ghosts or not. With a task free, a
  task of kind `0x18` (below) is made at once with them as its one entry,
  those it sends not held, `0x32` 1 with ghosts. Levels 13, 21 and 38
  use `0x38`, without.
* `0x43`: a count and a kind of person (`0x4e6640`). With a task free
  (`0x462730`) and any of its people at ease or building (`0x4f67b0`,
  `0x4f6730`), a task of kind 6 is made with the first finished
  building (`0x4f36d0`) that trains the kind (3, warriors: model 7; 4,
  preachers: the temple, 5; 5, spies: 6; 6, firewarriors: 8) and the
  count, at stage 0; with none, nothing. (`0x4f4224` asks it for
  preachers too, not looked into.)
* `0x2e` (`0x4f4520`): a marker. Unless one of the tribe's people in
  the marker's cell preaches (`0x4df0e0`), or a preacher of its was told
  to preach at it (`0x4f5680`: asked of the order's x, as a whole
  number, against the half cell, as two bytes, so hardly ever), a
  preacher is picked (`0x4f7dc0(tribe, 4, 4, -1, 1, marker, 0x47)`: by
  how busy, least first; at ease and not held, guarding, preaching and
  not held within the tribe's reach of its middle (`0x4f55d0`, the
  middle as `0x4f6020`, the reach `0x36c`, in whole cells squared),
  building, or kept; not a ghost, in no vehicle, in no guard tower, not
  the shaman; the first within `0x12` half cells each way, else the
  nearest; no longer kept). With a task free and one of kind 11 wanted
  (`0x4627f0`), a task of kind 11 is made with him and the marker's half
  cell, at stage 4, `0x00` of its record 0.
* `0x2f` (`0x4f44d0`): a count. With a task free (`0x462730`) and one
  of kind 4 wanted (`0x4627f0`), one is made with the count, at stage 0.
  No level's script uses it.
* `0x57` (`0x490150`): a spell and a tribe (`0x45e` to `0x461` as 0 to
  3, else a value). The tribe has a charge more of the spell, up to the
  most it holds (`0x4c2cd0`, as for a spell found).
* `0x45` (`0x4925e0`, `0x4e67b0`): a kind of person (its model, or 0)
  and a half cell (x, z). With a task free, the first of the tribe's
  guard towers not under way in the cells of the square of three about
  the half cell (`0x4f33d0`, each cell's things the latest first) gets
  a task of kind 7 at stage 0, made with the tower and the kind, unless
  someone of that kind, or the shaman, is inside it already. Level 5's
  red puts a preacher in its tower so.
* `0xa2` (`0x491350`, `0x4f1fe0`): a half cell (x, z) and a reach. Every
  wild man in the cells of the square about the half cell, the reach
  in cells each way, is spared: bit 2 of his `0x7f`. A hut making a
  brave (`0x404c80`) does not take the wild man counted last for it
  when he is spared (nor when he is in state 32, being won over, nor
  with bit `0x10` of his `0x0e`, not ported), and one converting him
  does not send the brave back. Level 5's red spares the wild men
  about its land on its first turn. (Things of other types use `0x7f`
  for other ends; creatures, `0x446b60`, `0x447580`, read the same
  bit.)
* `0xa5` takes no values (`0x48e1ea`). It sets bit `0x10000` of the
  player's (tribe 0's) flags, so she has no site of her own, and makes
  the cells about her site nobody's (`0x44ff80` with -1), as `0x88` on
  does for the script's own.
* `0xaf` takes no values (`0x48e38e`). It clears bit `0x10000` of the
  player's flags (`0x4f1b90`) and sends her shaman to her site as
  the loader does (`0x419880`). If she stands on a prison's cell she
  is held there instead, unless she is past saving (bit `0x10` of
  `0x0e`, as one held already is), and the tribe gets the bit back and
  the cells about its site are made nobody's, as `0x88` off does for
  the script's own. (Not on a prison, she is given the order anew: not
  ported, and ours leaves the bit as it was.) Level 15's script does so
  on the first turn, its shaman being held in a prison.

  Held (state 42, `0x4e2770`), she is past saving and no longer
  picked, works at the building of her cell (`0x89`) and may go about
  its cells (bit 4 of `0x10`); the prison takes her in (`0x407150`) but
  she is not held still, nor taken off her cell's list, and `0x72`
  keeps the prison's cell. Her turn (`0x4e2870`) goes by stage:
  * 0, newly begun: speed 0, shown standing, a countdown of 16 to 47
    drawn; at its end, 1.
  * 1, newly begun: she sets off at a drawn speed (`0x4d6660`) a
    quarter as fast, shown walking, with a countdown of 64 to 191
    drawn, to a place 200 (`0x5a77f0`) from the middle of the prison's
    cell the way of an angle drawn (`0x4e6a70`, gone to straight,
    `0x4e9dd0`). Within 12 of it on both axes (`0x432da0`), on to the
    place as far the other side of the middle. At the countdown's end,
    2.
  * 2: as 0, then 3.
  * 3, newly begun: she sets off as fast and five eighths again, to a
    place 360 (`0x5a77ee`) from the middle, one of the four ways
    drawn. Within 12 of it on both axes, her route is given up, she
    faces away from the middle, stands with speed 0 and goes to 0.
  * Bit 2 of the prison's `0x9c` would take her from stage 0 or 1
    to 3 and from 3 back to 2, standing at the edge; nothing sets it.
  * With the prison gone, stage 4 walks her to the middle of the
    `0x72` cell and stage 5 lets her go after 32 turns; not ported.

  On level 15, given the original's state, all 300 turns of hers that
  were recorded go as ours.
* `0x6e` (`0x4919e0`): a tribe (as for `0x57`) and a value. The value
  is added to the mana the tribe has come by this turn (`0x955`,
  `0x41a4f0`), to be shared out with the rest. Level 5's red is given
  150000 so on its first turn.
* `0x39` (`0x492920`): a marker and a variable. Into the variable goes
  the height of the land at the corner of the marker's cell (the word
  at `0x04` of the cell, `0x8a03e8`). Level 8's red reads it on turn
  199.
* `0x67` (`0x491c30`): a half cell (x, z) and a variable. Into the
  variable goes the count at `0x6b` of the first trigger (type 6,
  model 6) in the cell's list of things (`0x4f2900`), how many times
  more it may go off; 0 with none.
* `0x31` (`0x492860`): a tribe (as for `0x57`), a spell and a
  variable. Into the variable go the tribe's charges of the spell (the
  low four bits of `0x96071e` + `0x38` × tribe + spell).
* `0x46` (`0x492500`): the token `0x44b` or `0x44c`, a model and a
  variable. Into the variable goes 1 if the script's tribe has it, else
  0. A spell it has only with a charge of it, not with the spell and
  mana alone (`0x4c29a0`); a building, if it may build it once
  (`0x408dd0`, `0x960716`).
* `0x8c` (`0x4913f0`): a tribe and a variable. Into the variable go
  how many of the tribe's people are in state 23, listening to a
  preacher (`0x4f21f0`).
* `0x6b` (`0x4f2840`): a variable. Into it goes 1 if the tribe has a
  shaman, held to no task (`0xaf` 0), and no attack (a task of kind
  `0x14`) counts her among those it takes (its `0x4d`), else 0.
* `0x7b` (`0x4fbf40`): a marker. The first trigger in its cell is set
  off (bit 2 of its `0x6d`).
* `0x8f` (`0x4f2160`): a half cell (x, z). The first trigger on it is
  deleted (`0x4ef180`), which takes the stone heads in its cell with
  it as a trigger used up does, the last of them sinking.
* `0xc1` (`0x48e6c0`): `ON` sets bit `0x40` of the tribe's `0x941`,
  its last stand, and calls `0x41ca10`; `OFF` clears it. With the bit
  the computer's player has no more turns (`0x461510`), so neither does
  its script, and the tribe may not grow (`0x41b240`).
  `0x41ca10`, over the tribe's people: one not a shaman gets out of the
  vehicle it is in (`0x466c80`); a ghost is deleted; a spy loses its
  disguise (`0x4de7f0`); and further things are done to angels and some
  flagged ones that are not looked into, as is the removal of the
  tribe's things of type 10 model 12 in state 7. Then (`0x41cc20`) each
  with life left, in a state without bit `0x20` of its row, is given one
  order: to attack the shaman of the player at this machine (kind
  `0x1c`), or with no such shaman to walk (kind 3) to that player's
  first person, else first building, else reincarnation site. The order
  is one record for all of them, with flag `0x40`, which keeps those
  holding it from watching for enemies (`0x4d44e0`, for the kinds of
  person with bit 8 at `0x5a7091`). Each has its other orders taken away
  and turns to it on its next turn, going into no state there and then.
  They are sent again (`0x41cb40`, at the end of a turn) every
  sixteenth turn if the player's shaman has come or gone since (bit
  `0x80` of `0x941`), and every thirty-second if one of the tribe has
  gone into a state without bit `0x20` of its row since (`0x4d2740`
  sets bit `0x400`).
* `0x3a` (`0x4e6440`): a marker. The first free task is put to use,
  kind `0x19`, made with the marker; none free, nothing. Its steps
  (`0x4cf2e0`), by stage:
  * 0 or 2: with the flag to gather with (`0x4f5c80`), stage 3.
  * 3: each of the tribe's people without bit `0x100000` of `0x0c`
    goes into state 14; stage 4.
  * 4: stage 5 (`0x4f5d10`).
  * 5: of the first 23 cells of the square rings round the marker
    (`0x49c890`), the first free to rest in (`0x518200`) has those
    waiting walk to it (`0x435730` kind 3, `0x4359b0`); then, or with
    none free, the flag is given up (`0x4f6440`), those still waiting
    are let go (`0x418ce0`), stage 6.
  * 6: the task ends (`0x4f6840`, `0x462770`).
* `0x4a` (`0x4e68e0`): a count. Unless a task of kind `0x1c` is in
  use, and with a free task and a shaman, one is put to use, made with
  the count, with the tribe's attributes `0x0b`, `0x0c`, `0x0d`,
  `0x10` and `0x11` at `0x48` on. Its steps (`0x4d04c0`), by stage:
  * 0: the shares: each attribute times the count, over 100, for the
    braves, warriors, preachers, spies and firewarriors. With the count
    no more than those following already (`0x4f3350`: in state 10 or
    33, their order of kind 30), stage 6; else they come off the count,
    and off the shares of braves, spies, firewarriors, preachers and
    warriors in turn; stage 2.
  * 2: with the flag to gather with, stage 3.
  * 3: one kind a step, braves, warriors, firewarriors, preachers and
    spies, those with none wanted passed over: the nearest to the
    middle of the land are picked (`0x4f8490`) and go into state 14.
    After the last, any still wanted of any kind. None gathered, stage
    6; else 4.
  * 4: stage 5 (`0x4f5d10`).
  * 5: with a shaman, those gathered are told to follow her (kind 30),
    the flag given up and they let go; stage 6.
  * 6: the task ends.
* `0x4b` (`0x4f3280`): no operands. Each of the tribe's people
  following the shaman, as counted above, has its orders swapped for
  one to walk to the corner of the cell in the middle of the tribe's
  land (`0x4f6020`, `0x43b2a0`).
* `0x4e` (`0x492240`, `0x4f30a0`): a building's model, a half cell (x,
  z), a tribe, a reach and a variable. The first of the tribe's
  finished buildings (state 2, list at `0x885`) of that model within
  twice the reach of the half cell along both axes puts the mean of
  how far it is off along x and along z, each with its sign, into the
  variable; with none, 0.
* `0x92`, `0x93`, `0x94` (`0x48ea80`, `0x48eab0`, `0x48eae0`): a
  message, a number. Its text is the one of the number in the language
  file that the table of `u16`s at `0x5ae310` gives. A box of it is
  made (`0x430bd0`, of sort 1, 2 or 3, which are not told apart here),
  unless bit `0x1000000` of `0x89c669` is set (`0xc2`).
* `0x95` (`0x491040`): a message, a half cell and the way to face: the
  same about a place, to go to from the box.
* `0x97`, `0x98`, `0x9f`: how long the last box stays, and flags of
  it; not ported.
* `0xab` (`0x490ba0`): a half cell and a reach. In the cells every
  other half cell of the square that many cells either way (`0x4f1ed0`),
  the effects of models 66, 75, 79 and 85 (an ember, smoke, a glow and a
  fire for show) go as a trigger's last going takes them (`0x4ef180`): a
  glow only fades, 16 turns. Level 21 puts out what it lit on turn 128
  so on turn 1983.
* `0x53` (`0x4901e0`): a half cell and a way to face (of 2048 to the
  turn): the camera is put there (`0x417ca0`), unless bit 1 of
  `0x89c66c` is set.
* `0x54`, `0x55`: the player's input is held off (bit `0x20000000` of
  `0x89c669`, `0x4af0a0` with `0x80`) and let go (`0x4af1c0`), unless
  `0xc2` has set bit `0x1000000`.
* `0xb1` to `0xba`: a flight of the camera, kept at `0x969bd2`. `0xb1`
  clears it. `0xb5` (a half cell, a start and a length), `0xb6` (an
  angle, start, length) and `0xb7` (a zoom of -100 to 100, start,
  length) add events, at most 32, kept in order of start. `0xba` gives
  where it is to end: a half cell, an angle and a zoom. `0xb4` says
  whether the player may skip to there. `0xb2` sets it off
  (`0x448ee0`), the input held off with bit `0x40`, and `0xb3` stops it
  (`0x449000`). It sets off six frames later, the starts and lengths
  scaled by a tenth of the frame rate (kept within 8 to 24), so they
  are tenths of a second. A move goes the short way round the world,
  a turn the short way round too, each eased in and out. A zoom blends
  between two views (by its sign) that are set up as the game starts;
  which sign is nearer is not established. `0xb8`, `0xb9` and `0xbb`
  add a thing or a box to the flight; not ported.
* `0x49` (`0x4923b0`): a count, four markers and the token `0x450`
  (boats, model 1) or `0x451` (balloons, model 3). A free task is put
  to use, kind `0x1b` (`0x4e6880`), with the count and the model
  (`0x1d`) and the markers (`0x23` on). Its steps (`0x4cf970`), by
  stage (the vehicles and people it takes are held to it, `0xa2` and
  `0xaf`):
  * 0: it needs as many vehicles as seat the count; with that many of
    the model, stage 2, else stage `0x12`, where it stays.
  * 2: first every vehicle of the model not held with only
    firewarriors at ease aboard, with them. Then, of those not held:
    one at rest and sent home or at rest by the land (`0x4f3b20`),
    empty, or with its driver at ease and not held, and then all but
    the firewarriors at ease get out; or one elsewhere with all aboard
    at ease and half the count or more firewarriors, which is then all
    it takes. With too few, stage 10; else 3.
  * 3: with the flag to gather with, stage 4.
  * 4: those held go into state 14, then more firewarriors near the
    middle of the land (`0x4f8490`, flags `0x47`) up to the count, and
    all are let go. With none, stage 10; else, 20 turns on, 5.
  * 5, 6: they get in (`0x4d1d90`) and are waited for (`0x4d21e0`),
    as for an attack by boat; then 7.
  * 7: with the flag, stage 8. 8: the drivers go into state 14.
  * 9: those waiting are told to walk to each marker in turn
    (`0x435730` kind 3), the flag given up; stage 10.
  * 10: all it holds are let go, and the task ends.

The rest give the player tasks, set its people to things, send
messages and the like, and are not ported: their operands are passed
over without being weighed, which is not what the game does where one
of them is the random number.

On level 1 (`script-level-1` in `crates/pop-oracle/scenarios/README.md`) red's
script sets its attributes and variables on turn 0, and its buckets on
turn 133; with what is ported they come out the same as the original's
on every turn of 1000. Its task of sending people to markers, and how
busy it reckons its people, and its ideas for new tasks come out the
same to turn 62; the tasks of kinds 9 and 3 it then makes are not
ported.

### Tasks

A player has ten tasks, `0x52` bytes each from `0x36` of its record:
bit 1 of the `u32` at `0x3e` (absolute `0x74`) in use, the kind at
`0x4f`, the stage, a `u16`, at `0x42`. A task is put to use by
`0x462790`: in use and bit 2 cleared, the kind, three numbers at `0x32`
on, the stage, and `0x462ca0` clears a field or two for some kinds (none
for kind `0x18`); what else the record held from before stays. It is
ended by `0x462770`, which clears bits 1 and 2. The first free one is
found by `0x462730`.

On the player's turn, after its script, unless the turn plus the tribe's
number plus `0xd`, or plus 1, is a multiple of 64 (turns for how far
its land reaches, below, and for its ideas, `0x4625e0`), one task takes
a step (`0x4623e0`): from `0x5b5`, which goes round 0 to 9, the first in
use, by its kind (a jump table at `0x462568`: kind 0 is `0x4c6da0`, 3
`0x4c81a0`, 8 `0x4c5f70`, 9 `0x4c5cf0`, `0x18` `0x4cedd0`); then `0x5b5`
goes on one.

How far its land reaches (at `0x4616a0`), with flag `0x5b4` set: of
the tribe's buildings (`0x885`), the furthest from the half cell at
`0x36a`, by the half cells between them along x and z the short way
round (`0x461d40`), squared and added; its square root (`0x586000`)
halved, and attribute `0xe` added, is the reach at `0x36c` if that is
more than it was.

One task at a time may gather people: flag `0x2` of `0x596`, with the
task at `0x5b3` (10 for none). A task takes it if nobody has it
(`0x4f5c80`, or `0x4f6840` which then lets go of everyone in state 14;
unless a task of kind `0x14`, not ported, stands in the way,
`0x4f2290`), and gives it up with `0x4f6440`.

Taken up with a vehicle (`0x4f7720`), as picking people for a task
asks: in one (`0x9f`) that is there, and either its driver (its `0x7a`
the person's number) and a brave, or with a driver whose state is not
at ease or the like (flag 8 of its row at `0x5a6f79`); one in a vehicle
whose driver is at ease is not. (Whether the vehicle is on the water,
`0x465650`, makes no difference.)

**Kind `0x14`, an attack** (`0x4cb400`), made by command `0x1f`
(`0x4e5fd0`). Not wanted (`0x4627f0`: its bit in `0x59a`, fewer than
attribute `0x19` in use), the variable numbered at `0x5a8` is told 1
(`0x48c650`); with no task free, 2. The place (`0x10`, `0x1a`): with
`0x5b0` set (by command `0x5e`, which it then clears) `0x5aa`, and
`0x5ac` its thing; else a marker's, or with a building the front (`0x404420`) of
the tribe's first of the kind (`0x4f5240`), else of one of its
buildings by the seed (`0x4f6100`), else of its people (`0x4f6180`);
with a person its shaman, else as for a building; nothing, it is told
3. Made with the thing, how many and the number, at stage 0; `0x48` to
`0x4d` are attributes `0x0b`, `0x0c`, `0x0d`, `0x10`, `0x11`, `0x13`
(the shares in hundredths of braves, warriors, preachers, spies,
firewarriors, and whether the shaman goes); `0x1e` the tribe, `0x1f`
to `0x21` the spells, `0x22`, `0x23` what and which, `0x26` how (1
also against a shaman in something, `0x9f`), `0x29` 1 by boat (`0x26` 1), 3
by balloon, `0x2a` attribute `0x1a` (then 0), `0x2b`, `0x2c`, `0x2d`
attributes `0x1c`, `0x1d`, `0x22`, `0x2e` 0, `0x0e` the marker to go
by's place or -1, `0x18` the number of the variable, which is told 0;
bits 1 and 2 of `0x31` are attributes `0x16` and `0x2a` set (both then
0). What it tells the script later: 4 nobody gathered, 5 over (unless
told otherwise), 7 come home from the fight, `0x33` lost, `0x34`
called home.

While it gathers, no task of another kind takes the flag to gather
with (`0x4f2290`) while one of these is at stage 2, 7, `0xb` or `0xe`
(or 3 or `0xf` when the other's byte `0x26` is set). It takes the flag
regardless of that.

With `0x26` set it goes by vehicle (`0x4cceb0`, below). From stage
6 on, for each held (`0xaf` its index + 1) in state 23, the last held
preacher, else shaman, is told to fight about its cell (`0x43b540`,
flag 2 of `0x14`). `0x08` counts its steps. By stage:

* 0: `0x00`, `0x0c`, `0x08`, `0x25` 0; stage 2, and as 2.
* 2: with the flag, 3.
* 3: a kind a step (`0x25` up to 7, skipping kinds with none): its
  share of the count (`0x36`) to 100, the nearest the middle of the
  land (`0x4f8490`, flags 7); at step 6 its shaman, if she goes and is
  not held. Those picked are counted at `0x0c` and wait (state 14,
  flag `0x40` of `0x10` cleared). At step 7 the count less those
  picked of any kind but the shaman. Nobody: told 4, stage `0x17`.
  Else stage 4, `0x5b1` 20, everyone in state 14 held to it (with bit
  1 of `0x31`, flag `0x2000` of `0x14`), and with bit 2 stage 7.
* 4: 5. 5: they walk to the middle of the land (kind 3) and are let
  go; stage 6, then `0x12`, `0x04` 0.
* 6 (`0x4d14f0`): `0x04` goes up by the tasks in use. Of those held:
  in state 25 or 29 (or flag `0x80000` of `0x0c`), `0x04` is `0x709`;
  with a marker to cast at (`0x2f` not -1), on foot, the shaman
  casts (below); done fighting (`0x4f39f0`), one is let go of the task and
  its orders, rests where it stands in its default state, and is not
  there yet; nor is one not at ease (flag 8 of its state's row), not
  fighting and not preaching (`0x4df0e0`), nor one moving (`0x5f`).
  With nobody held, told `0x33`, stage `0x17`; once all are there, or
  `0x04` is past `0x708`, the stage to go on to.
* `0x12`: with spell 6 or `0x13` among its three (`0x4f5020`), `0x13`;
  else 7.
* 7: with a marker to go by, it gathers: `0x2d` 3 for `0xf`, 1 for 9,
  else 8. Without, with a first spell from 2 to `0x11` (`0x4f5050`)
  and a marker to cast at, `0x15` and then 7; else it gathers for 9.
* 8: those held wait, walk to the marker; stage 6, then 7; `0x0e` -1.
* 9: with `0x2d` 0 or 1, those held wait; against a shaman they go
  after her (kind `0x1c`) and stage `0x11`; else they walk by the
  marker, if any, to the place; stage 10. With any other `0x2d`, `0xf`.
* 10: `0x04` goes up as in 6, and its reach is attribute `0x27`, else
  20 cells. Every fourth step, about the first held, up to 10 enemy
  buildings and people are looked for (`0x4f5950`): the first building
  of the kind (`0x23`), or guard tower whose first inside is a
  firewarrior or preacher, moves the place to its front (`0x4f2e40`).
  One held fighting: stage `0xf`. Done fighting: let go, as in 6.
  The first other within its reach of the place (`0x49c720`, whole
  cells squared) is kept at `0x12`, and all held are let go of their
  orders to rest about it at ease (state 19), and stage `0xb`. (Taking
  the order away takes one out of its walking group, with a draw for a
  speed, and going into the state draws another.) With
  none left, told 7 if any were done fighting, else `0x33`; stage
  `0x17`. Past `0x708`, `0xb`.
* `0xb`: with the flag, `0xc`: they wait, walk to `0x12`; 6, then `0xe`.
* `0xe`: with the flag, `0xf`.
* `0x14`: `0xd`, then 7. `0x16`: `0x2e` counts down to the stage to go
  on to. `0x17`: those held let go (`0x4f2520`), told 5 if not told,
  and over.
* `0xf` (`0x4ce0a0`): those held wait (state 14; by vehicle, those not
  in one, `0x7f` bit 1). Then each kind is given its orders, first a
  walk to the marker to go by if there is one and `0x2d` is 1 or 3,
  and let go (`0x41b180`): braves, warriors and firewarriors fight
  about the place, 8 half cells each way (kind `0x13`); spies disguise
  themselves (kind `0x10`, the tribe attacked at byte 8 of the order
  and so not where the order looks: as tribe 0), and then fight so;
  preachers preach there (kind `0x11`); the shaman walks there. The
  flag is given up; stage `0x10`.
* `0x10`: up to 10 enemy buildings and people about the place
  (`0x4f5950`), and those held kept at them (`0x4ce2c0`, below). None
  kept: told `0x33`, stage `0x17`. No enemies about: the place is the
  first (`0x1a`) moved by the seed twice, `& 0x3f` less `0x20` along x
  and then z, and `0x2e` goes up. With `0x00` no less than the number
  made with (what its people did: by `0x4f3190`, for each one killed by one
  held, among the first nine tasks of a computer player, as it struck
  in a melee (`0x4a39c0`) or by a shot (`0x514410`, not ported), what
  the kind is worth, byte `0x1a` of its row at `0x5a7064`: 0, 0, 1, 2,
  2, 2, 3, 5, 0 by model; and one for each log a building loses
  as one held wrecks it, `0x4092a0`), `0x2e` `0x21` or
  more, fewer kept than `0x2b` hundredths of the count, or `0x2c` set
  and the player on guard (flag 4 of `0x596`), all held walk to the
  corner of the middle's cell (`0x43b2a0`), `0x04` 0, stage 6, then
  `0x17`, told `0x34`.
* A walk a computer player's task gives is one of kind 3 like any
  other (`0x438730`): to a building's cell it goes to the building's
  yard, and to a cell along the shore out over the water.
* `0x13` (`0x4d1910`, `sim::to_war::spread_out`): those held are
  spread out. Each held (`0xaf` the index + 1), by the tribe's people
  (`0x881`), counts in its cell (z × 128 + x) among ten slots, a new
  cell taking the last slot still empty. Then for counts 5 down to 1,
  each slot with that count, `6 −` the count times over: each other
  slot with a count from 1 to 5 and no more than this one's gives one
  up, its count down and this one's up, and the first thing in its
  cell that is a person of the tribe, held and at ease (flag 8 at
  `0x5a6f79`), if any, walks to this cell's corner (`0x43b2a0`).
  Stage 6, then `0x14`.
* `0xd` (`0x4d1bb0`, `sim::to_war::shaman_casts`), given the stage to
  go on to: without a shaman (`0x89d`), the stage to go on to at once.
  While she may cast (`0x4c2d80`) and `0x08` & 7 is 0, the first of
  its spells that is 6 or `0x13` (`0x4f5020`) is struck off
  (`0x4f4ff0`): unless it has a charge of it (`0x4c29a0` 3) or the
  mana (`0x94d`) for its cost, it is passed over; else she casts it at
  a crowd (`0x4f5070`): with the tribe's buckets (flag 4 of `0x89d760`)
  not once it has cast it as many times as it may hold charges
  (`0x4c2d50`), and at the first of the 25 cells about her (from her
  half cell less 4 each way, 2 apart, x within z) with the most of the
  tribe's people (type 1, `0x2f`) other than her that are not
  invisible (6: `0x11` bit `0x10`) or shielded (`0x13`: `0x15` bit
  `0x80`), if any, by `0x4f4de0`; cast, it stops for now. With no such
  spell left: with no other spell among its three, or the mana less
  than the cheapest (nothing for one charged), she walks to the corner
  of the middle of the land's cell (`0x43b2a0`) and is let go
  (`0x4f2440`); either way, on to the stage.
* Casting on the way (stage 6): every fourth step about the first
  held the enemy buildings are looked for and move the place, as in
  stage 10. The shaman takes the first of its spells that is not none,
  6 or `0x13` and that she may cast again (`0x4f4f60`); with one
  charged or the mana for it, and on a fourth step, she casts it at the
  place, or about her own cell if she is fighting, if she reaches, and
  it is struck off. With all three slots empty she walks to the corner
  of the middle of the land's cell and is let go.
* `0x15`: without a shaman, the stage to go on to at once. Each eighth
  step she may cast, the first byte of its spells, from 2 to `0x11`:
  without the mana (nor a charge) it is struck off and the next looked
  at; in reach of the marker `0x2f` she casts it there; out of reach
  and at ease she gives it up. Either way it is struck off. It is done
  when the first byte is no such spell, or she gave up: with no spell
  left but 6 and `0x13`, or the mana less than the cheapest, she walks
  to the middle as above. `0x2e` `0x20`, and stage `0x16`.
* Going after a shaman (stage 9, with the thing it was made for a
  shaman): those held are sent for her (order kind 28), and stage
  `0x11`. With `0x2d` over 1 they are only made to wait first.
* `0x11`: while she is there and not aboard a vehicle, each of those
  held but the attack's own shaman, not following her (kind 4) nor
  fighting nor in state 23, is told to go for her (kind 28); with her
  inside a building (`0x800000` of `0x0c`), one not fighting about the
  cell already (kind 19) is told to. The shaman casts the first of its
  spells at her (as in stage 6, each eighth step), strikes off one she
  cannot pay for, and with none left walks to the middle. Once she is
  gone, or all held are at ease, they walk to the middle, told `0x34`,
  stage `0x17`. With her aboard a vehicle the attack turns on one of
  her tribe's buildings by the seed, else one of its people: the thing,
  `0x22`, `0x23`, `0x10` and `0x1a` are set to it, all held are told to
  fight about it, and stage `0x10`.

By vehicle (`0x4cceb0`), with the same record and besides: `0x14` the
count it may take, `0x16` where its vehicles are brought back to,
`0x24` the vehicles it needs, `0x27` whether each keeps a driver
aboard (`0x4f3af0`), who has a seat but is not counted, `0x28` the
drivers sent home, `0x29` the model. `0x08` counts its steps. By stage:

* 0: the seats for those it takes are the model's (`0x5a7940`), one
  fewer with `0x27`; `0x14` is the count (`0x36`), `0x24` it over the
  seats, rounded up. With fewer vehicles of the model (the tribe's
  count at `0xba5`), told 6, stage `0x12`. Else stage 2, `0x00`,
  `0x08`, `0x28` 0, and `0x16` the middle of the land (`0x4f6020`),
  or by boat, with a boat hut (model 13, the first of `0x885`), its
  corner's half cell (`0x7a`, `0x7c`) six half cells the way it faces
  (`0x26 >> 9`: +z, +x, -z, -x), and up to twice two more while the
  cell is sea (flag 2 of `0x5aa328`; facing -x the step is -2 x and +2
  z).
* 2: by the list of things, up to `0x24`: the tribe's (`0x2f`) of the
  model, either sent (`0x92` bit `0x200`) and at rest (`0x465650`) or
  at rest by the tribe's land (`0x4f3b20`), held by no task (`0xa2`)
  and `0xa3` 0. With someone aboard: if its driver is at ease and not
  held (`0x4f25b0`), it is held (`0xa2` the index + 1), counted, and
  all aboard get out (`0x4659d0` with none, the first aboard) towards
  the place by it (`0x466190`), but with `0x27` the last, the driver,
  who is held and kept aboard (`0x4f3b10`); each out is to rest in the
  middle of the place's cell (by the yard of a building there), its
  spot none, a new order waiting (`0x0c` bit `0x10`). Empty: held and
  counted, and with `0x27` a brave near it (`0x4f7dc0` with 2, 2, -1,
  1, flags 4) is sent into it (`0x43ba10`), held and kept aboard. With
  all, `0x14` is at most the seats times those taken, stage 3, `0x25`
  and `0x0c` 0; else told 6, stage `0x12`.
* 3: with the flag (`0x4f5c80`), 4.
* 4: as stage 3 on foot, but shares of `0x14`, each picked held at
  once, flag `0x40` of `0x10` cleared, and in state 14 (unless `0x0e`
  bit `0x10`). At step 7, those gathered are let go of (`0x4f6840`);
  with nobody, the vehicles and people held are let go, told 4, stage
  `0x12`. Else `0x5b1` 20, and with spell 6 or `0x13` (`0x4f5020`) 5,
  else `0xb`, `0x04` 0.
* 5: 6. 6: those gathered walk to the middle of the land and are let
  go; 7, then 8, `0x04` 0. 7 (`0x4d14f0`): as 6 on foot, `0x12` when
  lost. 8 (`0x4d1910`): those held are spread out as in `0x13` on
  foot, then 7 and 9. 9 (`0x4d1bb0`): the shaman's spells as in `0xd`
  on foot, then 10. 10: with the flag, `0xb`; `0x04` 0, `0x5b1` 20.
* `0xb`: `0x04` goes up by the tasks in use; loading (`0x4d1d90`)
  not done, `0xc`; done, `0xf`, or with a marker to go by, `0xd`.
* `0xc`: `0x04` as `0xb`; waiting (`0x4d21e0`, given `0xb`) done,
  as `0xb` done.
* `0xd`: the half cells about the marker (`0x4cec10`); none, `0x0e`
  -1 and `0xf`. Else the driver of each held vehicle walks to the
  middle of the next of them not -1, in turn; `0x0e` -1, `0xe`, `0x04`
  0. `0xe`: `0x04` up; once the drivers of all held vehicles are at
  ease, or `0x04` is past `0x708`: with `0x2a` and model 3, all aboard
  each get out by it (with `0x27` but those kept aboard, then flag
  `0x2000` of `0x14`); `0xf`.
* `0xf`: with the flag, `0x10`. `0x10`: as `0xf` on foot (those kept
  aboard do not wait); `0x11`.
* `0x11`: as `0x10` on foot, but the place moves `% 0x1c` less `0xe`,
  lost is told `0x33` and called home `0x34`, both then `0x12`.
* `0x12`: those held let go (`0x4f2520`, which clears `0x7f` bit 1),
  the vehicles held too; told 5 if not told; `0x4f6840`; over.

Loading (`0x4d1d90`), by the list of things, for each held vehicle:
at rest, those aboard not held to the task get out by it (rest as in
2); then for each seat free, the next of the tribe's people (`0x881`,
carried on from vehicle to vehicle) held to the task, not under an
order of kind `0x16` (`0x4f62c0`), and either in a vehicle not held to
the task or in none and not in state 23 (`0x4f25e0`), is sent into it
(`0x43ba10`). Not at rest: its driver walks to the corner of the
cell of the middle of the land, by boat to that of the place after
the last over water of a way there (`0x4f3a70`, `0x4ea920`; with none,
it is let go); with no driver it is let go. Once all held are full,
those held in no vehicle are let go, and it is done.

Waiting (`0x4d21e0`): the first held in no vehicle, if in state 33 at
stage 3, or 2 with `0xa8` 5 or more (`0x4f39f0`), is let go of the
task and its orders and rests where it stands in its default state;
otherwise, not under an order of kind `0x16`, the stage is the one
given. With one so and `0x04` no more than `0x708`, not done; else
those held in no vehicle are let go, and it is done.

`0x4ce2c0` goes through those held, not gone. One kept aboard (`0x7f`
bit 1) is not counted; at ease, alone in its vehicle (`0x9e` 1) and
with places about `0x16` (`0x4cec10`), it walks (`0x43b2a0`) to the
middle of the cell of the place after the `0x28`th there that is not
-1 (the first, past the last), `0x28` goes up, and it and the vehicle
are let go (`0x4f2440`, `0x4f24c0`). Those in a vehicle otherwise are
counted and dealt with as the rest (state 30 counts as at ease).
For the first of the rest, every fourth step, the place may move as in
10. Each other is counted, and by kind:

* preacher: sent on (flag `0x40` of `0x10`), at ease and not
  preaching, it has `0x14` bit 2 cleared and preaches at a place
  `0x4f5770` finds about the place (`0x43b790`: an order of kind `0x11`
  for the middle of its cell, the old ones let go, as `0x43b540` does
  for kind `0x13`), as it does when first sent, when it is sent on.
  Then, preaching with nobody listening, every 64 turns (its number and
  the step count), at the first enemy person or else building; not
  preaching, under an order of kind `0x13` and without `0x14` bit 2
  (set as the attack sends it after a listener), at the first enemy
  person. `0x4f5770` takes the half cell asked, or else the first of 24
  about it (`0x49c890`), whose cell may be rested in (`0x518200`) with
  no preacher of the tribe preaching in it (`0x4f5680`), and that is
  not among the ten places noted in this pass (a place already noted
  is passed over; a new one is noted while there is room). On level
  14 yellow's three preachers sent over by boat on turn 4069 go so as
  in the original.
* spy: with attribute `0x1b`, every `4 × 0x1b` steps, not fighting, it
  disguises itself as the tribe attacked (`0x1e`) if it is not so
  already. Sent on: at ease, it goes after the first enemy building not
  burning (state 4) (`0x43b8e0`: its orders replaced by one of kind
  `0xf` for the building's front, `0x404420`), or with none about walks
  home and is let go of the task. Not yet: if the thing attacked
  (`0x32`) is a building, at it, or with it burning at the first enemy
  building not burning; else, at ease, at the first such enemy
  building. It is sent on regardless. (Ported from the disassembly: a
  script of our own on level 21 sends two spies against a building and
  matches over 2000 turns, in which they are not seen to sabotage.)
* firewarrior: at ease, it fights about the cell (`0x43b540`) of the
  first enemy preacher, else person, else the front of the first
  building.
* shaman: at ease and more than 5 half cells from the place either way
  (`0x4f2fc0`), she walks to its corner. The spell to cast is the first
  of the three that is not 6 nor `0x13` and that the tribe's buckets
  still allow (`0x4f4f60`); with none she walks home and is let go of
  the task. Without a charge of it or the mana (`0x94d`) it is struck
  off. Otherwise, once she may cast (`0x4c2d80`) and with the steps
  (`0x08`) & 3 being 0, the half cell is the one attacked, or in state
  25 or 29 her own; with that in reach (`0x4f3040`), `0x4f4680` says
  where it goes, and if that is in reach she casts it (`0x4f4de0`) and
  it is struck off, else the place attacked (`0x10`) moves there. Going
  after a shaman, it hands `0x4f4680` that shaman, and Lightning,
  Whirlwind and Firestorm go to the half cell asked, whoever stands
  there. (A script of our own on level 3 sends an attack with Blast and
  Lightning after blue's shaman: the original's turns are matched up to
  854.)
* any other: as a firewarrior, but the first enemy person.

Let go of its orders (`0x436ca0`), one's queue and the order over it
are emptied, from the first place.

**Kind `0xe`, a spell at a marker** (`0x4c9580`), made by command
`0x24` with the spell (`0x32`), a marker (`0x36`) and a number not read.
With no shaman (`0x4f25a0`, the tribe's `0x89d`), or given up, it is
ended. Then, unless the tribe has a charge of the spell or the mana for
it, it goes to stage 7 at once. By stage:

* 0: if the shaman can cast at the marker from where she stands
  (`0x4f3040`) and the player may cast it again (`0x4f2100`), she casts
  it (`0x4f4de0`), and stage 7. Else, if she is not held to a task
  (`0xaf`), she is held to this one (`0x4f2440` with its slot and 1),
  and stage 2; else stage 7.
* 2: the flag to gather (`0x4f5c80`), then stage 3.
* 3: she goes into state 14, stage 4, and `0x5b1` is 20.
* 4: stage 5.
* 5: she is sent to walk to the marker (`0x435730` with kind 3), the
  flag is given up and those gathered let go; stage 6.
* 6: once she may cast (`0x4c2d80`): if she stands with nothing to do
  (flag 8 of her state's row) in another half cell than the marker's,
  she is told to walk to its corner (`0x43b2a0`); else, with the
  marker in reach and the spell allowed, she casts it, is told to walk
  to the corner of the middle of the tribe's land (`0x4f6020`), is let
  go of (`0x4f2440` with 0), and stage 7.
* 7: those it still gathered are let go (`0x4f6840`), the task ends and
  she is let go of.

Level 10's green casts at once: her marker is in reach.

**Kind `0x1a`, to worship a stone head** (`0x4cf4c0`), made by command
`0x44` with a count (`0x32`) and a marker (`0x36`). By stage:

* 0: `0x00` (those picked) and `0x12` 0, the marker at `0x04`, stage 2.
  The stone head about the marker (`0x4f34a0`: the first in the cells
  of the square of 3 a side about the marker's half cell less 2 each
  way) is looked for, and the trigger in its cell (`0x508f70`): with no
  head, or a trigger not armed (bit 1 of `0x6d`, `0x4f3590`), stage 6.
  Each kind's share of the count, in hundredths, goes to its field:
  braves (`0x48`) at `0x06`, warriors (`0x49`) `0x08`, preachers
  (`0x4a`) `0x0c`, spies (`0x4b`) `0x0e`, firewarriors (`0x4c`) `0x0a`;
  the shaman (`0x4d` set) 1 at `0x10`. Those of the tribe the trigger
  counts (`0x86`, `0x4f3560`) are already there: with the count no
  more, stage 6; else it is less them, and they are taken off the
  shaman, braves, spies, preachers, firewarriors and warriors in turn.
  Then as 2.
* 2: it gathers for 3 (`0x4f5c80`).
* 3: one kind a turn, `0x12` counting up to 7: braves, warriors,
  firewarriors, preachers, spies (those with a count), picked about the
  marker's half cell (`0x4f8490`, flags `0x40`) and put in state 14
  unless bit `0x10` of `0x0e`; at 6 the shaman, if she is to go and not
  held (`0x4f2430`), into state 14 unless bit `0x100000` of `0x0c`.
  Each picked counts at `0x00`. At 7, the count less those picked of any
  kind but the shaman (flags 0); with none picked at all, stage 0, else
  4 and `0x5b1` 20.
* 4: stage 5 (`0x4f5d10`).
* 5: with the head there, those waiting are given an order to worship
  it (kind 27, `0x435730`), the flag is given up and they are let go
  (`0x4359b0`, `0x418ce0`). The count less those picked: 0, stage 6;
  else that is the count, stage 0, and whoever it has is let go
  (`0x4f6840`).
* 6: it lets go (`0x4f6840`) and ends.

Level 9's yellow sends one at turn 510, and has the trigger count it
by 1538; the task matches the original's all the way.

**Kind `0x18`, to the markers** (`0x4cedd0`). Made by `0x4e6550`: for
each of up to four entries the task gets its first marker at `0x08 + 2
× n` (else -1), its second at `0x10 + 2 × n` (left as it was for none),
and its four counts at `0x18 + n`, `0x1c + n`, `0x20 + n`, `0x24 + n`;
`0x29` (the entry it is at) 0, `0x2a` (hold) as the flag said, `0x00`
(a place instead of the marker) -1. By stage:

* 0: `0x04` (how many gathered) and `0x28` (kinds tried) 0, stage 2.
  Those already going there (`0x4f3880`: people under orders, or in
  state 33, whose order is of kind 11 or 25 and not flagged 1 in its
  second byte, `0x4df1c0`, with the place of the order at their place
  in the queue in the marker's cell; for kind 25, flag 1 of its row at
  `0x5a7dca`, the place is a position and may be in the second
  marker's cell instead) count
  against the four counts in turn; if they are as many as all four,
  stage 6. Else as stage 2.
* 2: with the flag, stage 3.
* 3: the kinds are tried in turn (`0x28` up to 5) for the first with a
  count; those picked (`0x4f8490`, flags `0x40`: at ease or kept, not
  those guarding or building, nor in a guard tower) are counted at
  `0x04` and go into
  state 14 unless past saving, and with hold set are held to the task
  (`0x4f2440`: `0xaf` 99). Once all are tried: none gathered, stage 6;
  else stage 4, and `0x5b1` is 20. (With 1 at `0x32` it instead takes
  everyone at ease up to the four counts together; only `0x4e6470`
  makes such a task, not ported.)
* 4: stage 5.
* 5: those in state 14 are given orders as the player's picked people
  (`0x435730`, `0x4359b0`: every order is put in each one's queue,
  `0x436d00`, before any is begun) and let go to their default state
  (`0x418ce0`). Held: into what stands in the marker's cell (kind 8),
  else walk there (kind 3). Otherwise with no second marker, the
  preachers walk to the place at `0x00`, or else the marker, and are
  let go (`0x41b180`), and the rest guard six half cells each way
  about it (kind 11, `0x606`); with a second, all guard about the one
  and then the other. The flag is given up; stage 6.
* 6: `0x4f6840`; on to the next entry, stage 0, or with none the task
  ends.

**Kind 0, laying out a building** (`0x4c6da0`), made with the model,
a half cell to build about and a number that, but 0, keeps a guard
tower from the place the script gave and the first building from
giving the middle. Its record: `0x00` the half cell (then the one laid
out on), `0x02` how many cells to look at, `0x04` the next, `0x06` a
count, `0x08` how far the building had come, `0x09` the model, `0x0a`
cells a turn, `0x0b` set once it stands finished, `0x0c` how many
gathered, `0x0d` turns short of builders, `0x0e` the way it faces,
`0x0f` set for models 13 and 14, `0x10` how the rings are turned. By
stage:

* 0: the model, the half cell, `0x04` 0; `0x10` drawn `& 3` with
  attribute `0x1e`, else 1. Models 13 and 14: `0x02` `0xdac`, `0x0e` 0,
  `0x0a` 10, `0x0f` 1. Others: a guard tower (4) made with 0 goes
  about the place at `0x5a4` with flag `0x20` (command `0x29`); `0x02`
  2000, `0x0e` drawn `& 3`, `0x0a` 40, `0x0f` 0. Stage 2, and on as 2.
* 2: a look (`0x4f7aa0`). With `0x04` past `0x02`, or none of the
  tribe's people (`0x881`) to try ways with, the first out of a vehicle
  (`0x9f`) or with flag `0x2000000` of `0x10`, stage 9 with `0x0b` 0. Else
  up to `0x0a` cells of the square rings round the half cell, `0x04` on
  each (`0x49c890`, turned by `0x10`: 1 takes the step (x, z) to (z, -x),
  2 to (-x, -z), 3 to (-z, x)), but no more than five where the building
  may stand: one on the side the script wants (`0x5b2`, command `0x42`;
  `0x4f3dc0`: 0 any, 1 and 2 on or beyond and before along z, 3 and 4
  along x, 5 to 8 halves cut slantwise) where it may stand facing
  `0x0e` (`0x4b9a20`) is tried for a way from the middle of the tribe's
  land (`0x4f6020`: `0x36a` with `0x5b4` set, else where its shaman was
  put) to it, cell middles both (`0x4ea920`; none, flag `0x10000000` of
  the person's `0x10` is cleared). With a way it is laid out
  (`0x4b9190`, way 2) and kept at `0x00`, and stage 3 for a guard tower,
  else 4 with `0x0c` 0. Models 13 and 14, boat huts, try each cell
  facing each way, 0 to 3, and take the first way it may stand, and
  with `0x0f` set only where it puts out into enough sea (`0x4f6b50`):
  the first cell of its footprint with flag `0x10`, by rows
  (`0x4b9ef0`), has sea about it of at least 100 cells. That is counted
  by `0x4f6fd0` over cells set up as sea all over (flag 2 of the kind's
  row): from that cell, or if it is not sea the first of those at +x,
  -x, +z and -z that is (none, -1), cells are taken off a queue, each
  counted if not yet; from each the row is filled out to -x and then
  to +x while sea not yet counted, and each cell so counted queues those
  at +z and -z that are sea not yet counted. It stops at the limit, and
  gives 101 when a 100th cell is queued (99 fit). A computer player on
  level 12 lays out a boat hut so on turn 126.
* 3: made with 0 and without a middle, the half cell of the yard of
  what stands there (`0x4b9fc0`) is the middle, `0x5b4` set and `0x36c`
  0. Stage 4, `0x0c` 0.
* 4: with the flag to gather, stage 5 (`0x4f5c80`).
* 5: two braves are picked (`0x4f8490`, `0x4f5d20` gives 2) about the
  half cell and go into state 14, counted at `0x0c`; none, stage 9.
  Else stage 6, and `0x5b1` 20.
* 6: stage 7.
* 7: what stands there: nothing, or a building with no shape at `0x82`,
  and those gathered are let go (`0x4f65e0`), stage 9, `0x0b` 0. Else
  those gathered are told to build the shape (kind 6), the flag given up
  and they are let go; stage 8, `0x0d`, `0x08` and `0x06` 0.
* 8: nothing there, or not the tribe's: stage 9, `0x0b` 0. A shape:
  `0x4f6320`. A building finished: stage 9, `0x0b` 1. Under way: if how
  far it has come (`0x78`) is not `0x08`, it is kept there and `0x06` is
  0, else `0x4f6320`; and its shape is looked at. With fewer than two
  workers (`0x9a`) on the shape, `0x0d` goes up to 16, then stage 4 with
  `0x0c` the workers.
* 9: `0x4f6840`, and the task ends.

`0x4f6320` adds the tasks under way (`0x462750`) to `0x06`; at `0xc9`
it is 0 again and, with a task free that the player wants, one of kind
1 is made with the half cell, `0x30` and `0x3fff`, at stage 0, its
`0x0c` 0.

**Kind 1, wood for a building** (`0x4c7a60`). With bit 2 of its flags
it lets go and ends (`0x4f6840`). By stage (`0x42`), with `0x44` the
stage to go on to once it has its people:

* 0: `0x00`, `0x02` and `0x04` are the numbers it was made with, `0x0a`
  is 40; stage 2, and on into it.
* 2: it looks (`0x4f89d0`, below): having looked at all, stage 3; wood
  found, `0x0b` 0, stage 4 and then 7; one carrying wood found, stage 4
  and then 5.
* 3: `0x4f6840`, and the task ends.
* 4: `0x4f5c80` to the stage at `0x44`.
* 5: the one at `0x06` (in use, of a type), else stage 3. Stage 6 and
  then 9, `0x5b1` 20, and he goes into state 14 unless past saving.
* 6: the stage at `0x44` (`0x4f5d10`).
* 7: up to twice, while at stage 7: with 2 at `0x0b`, stage 6 and then
  8, `0x5b1` 20. Otherwise a brave is picked about the half cell it was
  made with (`0x4f7dc0`, below); if he has a way from his half cell to
  the middle of the cell of `0x00` (`0x4f3a20`; without one bit
  `0x10000000` of his `0x10` is cleared) he is counted at `0x0b` and
  goes into state 14 unless past saving. With none picked, what stands
  on the cell it was made with (its shape, for a building, `0x82`), if
  it has 3 or more workers (`0x9a`), gives the first of its 20 workers
  (`0x6a`) not in state 14 with such a way, so counted. With no such
  worker either: with 1 or more at `0x0b`, stage 6 and then 8, `0x5b1`
  20; else the flag is given up (`0x4f6440`) and stage 3. After the
  two, with none at `0x0b`, the same.
* 8 and 9: in 8, those in state 14 are given an order to fetch wood at
  `0x00` (kind 7). Then with `0x0c` set the half cell it was made with
  becomes the middle (`0x4f6020`); the yard of what stands on its cell
  (`0x4b9fc0` for a shape, `0x4044b0` for a building), made even, takes
  its place. They are given orders to walk there (kind 3) and to lay
  their wood down there (kind 9), the flag is given up, they are let go
  and stage 3.

Looking (`0x4f89d0`): past the last cell (`0x04` below `0x02`) it has
looked at all; with `0x0a` 0 nothing. Else `0x0a` cells of the square
rings (`0x49c890`, unturned) about `0x00`, from `0x02` on, counting it
up: in a cell that is land all over (bit 1 of its kind's row at
`0x5aa328`), the first in its list that is scenery whose row at
`0x5a79c4` has flag 4 (trees and piles), in a cell `0x518200` (as for
the sea, `1`) passes, is wood; one of the tribe's people carrying wood
(`0x78`) at ease and not held is the one at `0x06`. Either way the cell
goes to `0x00`.

Picking (`0x4f7dc0`, as this task asks: braves, nearest, flags `0x20`):
of the busy classes 0, 1 and 6 in turn, the tribe's people (`0x881`)
not ghosts (bit `0x800` of `0x10`), not in a vehicle (`0x4f7720`),
without bit 4 or `0x800` of `0x76`, braves, not in a full boat or
balloon hut (`0x4f61f0`), not building (order kind 6), and at ease and
not held or kept (bit 1 of `0x14`); the first within `0x12` half cells
each way, the short way round, of the half cell, or else the nearest by
both added. Its bit 1 of `0x14` is cleared.

**Kind 2, after wild men** (`0x4c7370`), made by the idea of `0x4e5900`
with wild men about. Without a shaman (`0x89d`), or with her held
(`0xaf`), it goes to stage 3 first. By stage (`0x42`):

* 0: `0x00` is the middle of the tribe's land (`0x36a`, or `0x5a2`
  without `0x5b4`). With flag `0x40`, the marker at `0x5a6` instead,
  and the flag is cleared; otherwise the square with the most wild men
  within attribute 0 of it (`0x4f87f0`, below), and none is stage 3.
  Then `0x02` 0, `0x04` 360, `0x0a` 20 and stage 2.
* 2: the first cell free to rest in (`0x518200` giving 0) of the half
  cell and the 24 round it (`0x49c890`, unturned; `0x4f5d30`) is
  `0x00`, or with none stage 3. With boats or balloons (`0x4f6af0`,
  `0xba7` to `0xbad`, counted by their `0xa1`), stage 4; otherwise
  stage 4 if she has a way to the middle of its cell from her own
  half cell (`0x4f3a70`, which clears bit `0x10000000` of her `0x10`
  without one), else 3.
* 3: `0x4f6840`, and the task ends.
* 4: `0x4f5c80` to stage 5.
* 5: at ease and not held (`0x4f25b0`), she goes into state 14 (unless
  past saving), `0x5b1` is 20 and stage 6; otherwise stage 3.
* 6: stage 7.
* 7: those in state 14 walk to `0x00` (kind 3), the flag is given up,
  they are let go, `0x08` is 0 and stage 8.
* 8: the tasks under way are added to `0x08`. The wild men in the 7
  by 7 cells about `0x00` are counted (`0x4f79d0`: type 1, model 1 in
  the cells' lists). Past 600 she gives up (below), stage 3. Otherwise
  the half cells 6 along x either way and then along z either way are
  counted in turn, `0x00` going to any with more than the most yet.
  Then, not at ease (flag 8 of the state's row) with 3 or fewer there:
  with more than 4 about her own half cell, she may cast (`0x4c2d80`),
  the tribe's mana (`0x94d`) is no less than Convert's cost and the
  buckets allow it (`0x4f2100`: without flag `0x40000`, or its count
  at `0x53e` below the most charges), she casts Convert (17) at `0x00`
  (`0x4f4de0`, below), is told to walk to where she stands
  (`0x43b2a0`) and stage 3; otherwise nothing. Else with some there,
  the same when her reach (`0x4c2e00`, `0x4c2e30` over 512) squared is
  no less than `0x49c720` from `0x00` to her half cell. With none,
  she gives up, stage 3.

The square (`0x4f87f0`, given a half cell and the least and most half
cells away): of the 64 squares of 16 cells by 16 (8 along x to a row),
those with wild men at `0x8e03e4` whose middle (32 a square, plus 16) is
within those, by the integer square root of the squares of x and z the
short way round; the most of them, the nearer of equals. The half cell
is then the middle, rounded down, of the half cells of the wild men on
the list at `0x890334` now in that square, or none without any. The
counts at `0x8e03e4` are made anew as the tribes' are counted
(`0x4ed3fd`) when the world's turn (`0x89d188`) is a multiple of 8.

Giving up, unless she is in a vehicle (`0x9f`, its `0x7a` her `0x24`),
she lets go of her orders (`0x436ca0`), forgets going round things
(`0x4e9b40`), goes into the default state of her kind (unless past
saving), and rests in the middle of her cell, or of the yard of a
building in it (`0x4044b0`), on no spot of it.

A computer's cast (`0x4f4de0`): the tribe's `0xa09` is her cell; a
spell is made in the middle of the two-cell square of the half cell. If
the tribe has a charge of it (`0x4c29a0` giving 3) one is spent
(`0x4c2b60`) and nothing is paid; otherwise the cost is handed to the
spell (`0x892443`), whose set-up takes it from the tribe's mana
(`0x41a4f0`). `0x5bd` is then attribute `0x2b`.

**Kind 3, into a hut** (`0x4c81a0`), as the idea of a person at ease
makes it with that person's half cell. Any stage with bit 2 of the flags:
let go of those gathered, end. By stage:

* 0: `0x00` the person's half cell; a hut is chosen (`0x4f8b30`): of
  the tribe's finished huts that are not towers and have room
  (`0x5a7248`), the last seen that is not a large hut, near (the squares
  of the whole cells apart along x and z, the short way round, add up to
  at most 100, `0x49c720`) and has one spot left; else the nearest near one that is
  not a large hut; else the last one seen. They are seen in the order
  of the tribe's list of buildings at `0x885`, the oldest first (on
  level 5 that makes the newest the last seen). None, or the person is in that
  hut already, stage 3; else its number at `0x06`, stage 4.
* 4: with the flag, stage 5.
* 5: one free person (as picking people, of any model) goes into state
  14; `0x5b1` 20, stage 6.
* 6: stage 7.
* 7: if the hut still stands, those gathered are kept and sent into it
  (kind 8), the flag given up and they are let go; else the flag is
  given up and they are let go (`0x4f65e0`, its resting part not
  ported). Stage 3.
* 3: the task is done and ends.

**Kind 5, going back** (`0x4c8070`), made by the idea of `0x4e58b0`
when some of its people are to go back (flag `0x40000` of `0x10`). By
stage: 0, stage 2; 2, with the flag to gather people (`0x4f63a0`),
stage 3; 3, each of the tribe's people (`0x881`) to go back is no longer
to, and unless past saving (flag `0x100000` of `0x0c`) goes into state
14; stage 4, and `0x5b1` is 20; 4, stage 5; 5, those in state 14 are
given an order to walk (kind 3) to the middle of the tribe's land
(`0x4f6020`) and let go, and the flag is given up; stage 6; 6,
`0x4f6840`, and the task ends.

**Kind 4, ghosts sent to haunt** (`0x4ccb40`, `pop-sim::to_haunt`),
made by script command `0x2f`. Given up (bit 2 of its flags), stage 7.
By stage: 0, `0x00` 0 and stage 2; 2, with the flag to gather people
(`0x4f5c80`), stage 3; 3, up to three times while at 3: with `0x00` as
many as it was made with (`0x32`), stage 4 and `0x5b1` 20; else the
first of the tribe's people (`0x881`) that is a ghost (flag `0x800` of
`0x10`) and at ease (flag 8 of the state's row) is counted and, unless
past saving, goes into state 14; with none, stage 4 and `0x5b1` 20 if
it has any, else the flag is given up and stage 7. 4: stage 5. 5: one of
tribe 0's buildings by the seed (`0x4f6100`), else one of its people
(`0x4f6180`); with neither, stage 7. Its half cell, made even, is kept
at `0x04`, those in state 14 are given an order to walk (kind 3) there
and let go, the flag is given up, and stage 6. 6: once one of the
tribe's ghosts in state 10 is within `0x121` (in whole cells, squared,
`0x49c720`) of `0x04`, every ghost of the tribe in state 10 lets go of
its orders (`0x436ca0`), unless past saving goes into state 19, and is
to rest where that one stands (`0x4044b0`); stage 7. 7: `0x4f6840`, and
the task ends. No level makes one; a script of our own on level 3 has
yellow raise ghosts and send four, and matches.

**Kind `0xd`, a raid** (`0x4c9340`, `pop-sim::to_raid`), made by the
idea of `0x4e5c40` with an enemy's building and 1. Past stage 0 it is
over (`0x4f6840`, and it ends) once the building at `0x00` is gone, the
task is given up (bit 2 of its flags), or the building's tribe is the
player's own (`0xc22`). By stage: 0, `0x00` is the building (`0x32`),
stage 3, and with the flag to gather people (`0x4f5c80`) stage 2; 3,
the same; 2, the first spy that may be sent (`0x4f7dc0(5, 5, -1, 0, 0,
7)`: with `a4` 0 the first of the least busy that fits, not the
nearest), unless past saving, goes into state 14, stage 4 and `0x5b1`
20; with none, stage 6. 4: stage 5. 5: those in state 14 are given, one
after another, orders to disguise themselves as the building's tribe
(kind 16), to go where one rests by it (kind 9, `0x4044b0`), to
sabotage it from its front (kind 15, `0x404420`; see "The order to
sabotage") and to walk to the middle of the land (kind 3, `0x4f6020`),
the flag is given up, they are let go (`0x4359b0`, `0x418ce0`), and
stage 6. 6: `0x4f6840`, and the task ends. No level switches kind `0xd`
on; with a script of our own the task matches throughout, though a spy
taking up its second order differs for a turn.

**Kind 6, to train** (`0x4c8490`), made by the idea of `0x4e59a0` or
the script's command `0x43`, with a trainer and a count. With the
building gone or bit 2 of its flags, it lets go and ends. By stage:

* 0: stage 2, and on into it.
* 2: `0x08` is the count; with none, as many as the attribute for the
  trainer's kind says in hundredths of everyone (`0x91d`; the temple 6,
  spies' 5, warriors' 7, firewarriors' 8), less those of the kind
  (`0xa27`) and those being trained (`0x4f2ac0`: of the player's other
  tasks of kind 6 for a building of the model, 5 at stage 0 or 2, `0x08`
  at 3 or 4, `0x04` at 5 or 6; and its people under orders to go into
  one, kind 8), at least 0 and at most attribute `0x21`. Of those inside
  it, up to as many as it holds (1 in the game, though the row says 5),
  any not a brave comes out (`0x407490`), and if it is still full the
  one in its last place. `0x04` is 0; stage 3, or 8 with none to train.
* 3: `0x4f5c80` to stage 4.
* 4: up to `0x08` (at most 100) braves about its half cell, not inside
  it, are picked (`0x4f8490`, flags 6), go into state 14 unless past
  saving, get bit 8 of `0x77` (not ported), and are counted up at `0x04`
  and down at `0x08`; with `0x08` at 0 or less, stage 5 and `0x5b1` 20.
  With none picked: with any at `0x04` the same, else the flag is given
  up, they are let go (`0x4f65e0`) and stage 8.
* 5: stage 6 (`0x4f5d10`).
* 6: the building the tribe's and not under way, those gathered are
  told to go into it (kind 8), the flag given up, they are let go, stage
  7 and `0x0c` 0; else the flag is given up, they are let go and stage
  8.
* 7: `0x0c` goes up by the tasks under way (`0x462750`); with the
  building full (`0xa6`) or `0x0c` over 300, stage 8.
* 8: `0x4f6840`, and the task ends.

**Kind `0x10`, to crew** (`0x4c9920`), made with a boat or balloon hut.
With the building gone or the task given up, `0x4f6840` and it ends.
`0x00` counts those gathered.
* 0: `0x00` 0 and stage 2, then as 2.
* 2: stage 3 once it has the flag to gather (`0x4f5c80`).
* 3: as many as the building has room for (its row of `0x5a7248` less
  `0xa6`) less `0x00`, at most 100, of its braves are picked as by kind
  6 but with no flags (`0x4f8490`), and go into state 14 with bit 8 of
  `0x77`; `0x00` goes up by them, and with it at the room or more, stage
  4 and `0x5b1` 20. With none picked: with any at `0x00` the same, else
  the flag is given up, they are let go (`0x4f65e0`) and stage 7.
* 4: stage 5.
* 5: the flag is given up; with the building the tribe's and not under
  way (`0x2c` not 1) those gathered are told to go into it (kind 8);
  they are let go, and stage 7.
* 6: stage 7.
* 7: `0x4f6840`, and the task ends.

**Kind `0x13`, to sail home** (`0x4caac0`), made by the idea of
`0x4e5f80` or every 16 turns (above): one of the tribe's vehicles
(`0x16`) is sent towards the middle of its land (`0x4f6020`). With the
task given up, `0x4f6840` and it ends. `0x4f92b0` is the first of the
tribe's people at ease in a vehicle it drives (`0x7a`) that has been got
into (`0x9e`), without `0xa2`, `0xa3` or flag `0x200` of `0x92`, and not
at rest by the tribe's land (`0x4f3b20`: at rest (`0x465650`), a balloon
on land all over with no building and no tree in its cell, and one of the
eight cells round it
the tribe's to build on).
* 0: stage 2, then as 2.
* 2: `0x16` and `0x18` 0; the vehicle of `0x4f92b0` at `0x16` and stage
  3, or with none stage `0xc`.
* 3: `0x20` and `0x23` 0. Without the vehicle, stage 2. A balloon
  (models 3 and 4): `0x21` is 1 with more balloons (got into, driven by
  one of the tribe at ease) than attribute `0x26`, else 0; `0x12` is the
  middle of the land, or the first of the nine half cells about it that
  a balloon may come down in (`0x4cec10` with 3: `0x465440`, no
  building, no vehicle, land at a corner or more). Within `0x1400` of
  there and at rest by its land, the balloon gets flags `0x200` and
  `1 << (tribe + 3)` and it is stage 8 with someone aboard, else 2;
  otherwise stage 4. A boat's driver (`0x7a`), or stage 2 without one. If the boat is not at
  rest and its driver finds a way to the middle of the land
  (`0x4f3a70`), `0x12` is the place after the last of the route's
  places over the water, or that one if it is the last. With none over
  the water the boat gets flags `0x200` and `1 << (tribe + 3)`, `0x23`
  is 1, and it is stage 8 with someone aboard, else 2. With
  more boats (`0x4f77e0`: models 1 and 2, got into, driven by one of the
  tribe at ease) than attribute `0x25`, `0x12` is the middle of the
  land; otherwise `0x1e` is the first cell of the sea in the five by
  five cells about `0x12` (`0x4f2d40`), with `0x20` 1, if any. Either way
  `0x23` 1 and stage 4. At rest, or with no way: `0x12` is the middle of
  the land, or with a boat hut (model 13, the first of `0x885`), the half
  cell of its corner three cells out the way it faces (by its angle over
  512: 0 +z, 1 +x, 2 -z, 3 -x), then up to two more steps (0 +z, 1 +x,
  2 -z, 3 -x and +z) while that cell is sea; stage 4.
* 4: stage 5 once it has the flag to gather (`0x4f5c80`).
* 5: without the vehicle, stage 2. With its driver at ease, `0x18` is
  the driver, who goes into state 14 (unless past saving), stage 6 and
  `0x5b1` 20; otherwise the vehicle gets flag `1 << (tribe + 3)` and
  stage 2.
* 6: stage 7.
* 7: those gathered are sent to walk (kind 3) to `0x1e` if `0x20`, then
  to `0x12`; with `0x21` (a balloon to spare) to get out at the middle
  of the land
  (kind `0x17`); let go, stage `0xc`, and with `0x23` the vehicle gets
  flag `0x200`.
* 8: without the vehicle, or with no more of its sort driven than
  attribute `0x25` (boats) or `0x26` (balloons), stage 2. With the flag
  to gather (`0x4f63a0`), stage 9 and `0x5b1` 20.
* 9: everyone in its seats goes into state 14 (unless past saving),
  stage 10. 10: stage 11.
* 11: those gathered are told to get out at the middle of the land
  (kind `0x17`), let go, stage 2.
* `0xc`: no vehicle keeps flag `1 << (tribe + 3)` (`0x4f7660`);
  `0x4f6840`, and the task ends.

On level 12 the computer players' boats, crewed from their boat huts,
are sent so from turn 683, as in the original, to the shore nearest the
middle of their land.

**Kind 11, to preach** (`0x4c8c50`), made with a preacher and a half
cell. But at stages 2 and 3, with the preacher gone or the task given up
(flag 2), `0x4f6840`, and it ends; a stage not below does nothing. By
stage:

* 0: `0x00` is 0 (fight there first: no); on to 4.
* 4: with the flag (`0x4f63a0`), stage 5, `0x5b1` 20, and the preacher
  goes to state 14 (unless past saving).
* 5: stage 6 (`0x4f5d10`).
* 6: the preacher is told to preach at the half cell (`0x435730`,
  kind `0x11`; first to fight about it, kind `0x13` reach 2, if `0x00`
  is set) and let go (`0x4f6440`, `0x4359b0`, `0x418ce0`); stage 7.
* 7: `0x4f6840`, and the task ends.
* 2 (a task of kind 9 makes it so, with `0x3a` 1): `0x32` is 1. A
  place about the middle of the land (`0x4f6020`): the span is
  `(0x36c - attribute 0xe) * 4`, or `0x18` if that is 0; two draws from
  the game's seed, the first for x and the second for z, each `% span`
  less half the span, offset the middle. Of the square rings about that
  (`0x49c890`, from index 0), the first of 23 cells free to rest in
  (`0x518200`) that the tribe may build on (`0x4f3ef0`, bit `tribe + 4`
  of the cell's `0x0f`) is `0x36` and stage 3; with none, stage 2 again
  next time.
* 3: `0x00` is 1 unless `0x32` is set; a preacher picked as for `0x2e`
  (`0x4f7dc0`, flags `0x44` with `0x3a` set, else `0x47`) is `0x32` and
  stage 4, or with none stage 7.

In level 3 the computer's script sends its preacher to a marker
at turn 1403, and he preaches there from 1550; the tribes match on all
of the 2000 turns recorded.

**Kind `0xf`, to guard about the land** (`0x4c8fe0`), made by a task of
kind 9 at stage 2. From stage 5, with `0x32` gone or the task given up,
`0x4f6840`, and it ends. By stage:

* 2: a place as kind 11's, with a span of `0xc` when the land reaches
  no further than attribute `0xe`, at `0x36`, and stage 4.
* 4: with the flag to gather (`0x4f63a0`), stage 3 and `0x5b1` 20.
* 3: half of its warriors and firewarriors (`0xa2d`, `0xa33`); with no
  more than that many of them guarding or patrolling already (`0x4f3ff0`,
  `0x4df1c0`), stage 7; else one picked (`0x4f7dc0`: kinds 6 and 3,
  flags `0x44`) is `0x32`, goes to state 14 unless past saving, and
  stage 5; with none, stage 7.
* 5: stage 6 (`0x4f5d10`).
* 6: it is told to guard six half cells about `0x36` (kind `0xb`,
  `0x606`), let go, and stage 7.
* 7: `0x4f6840`, and the task ends.

On level 12, with both kinds and `0x461f90`, the tribes match the
original on the first 1610 turns.

**Kind 9, watching the land** (`0x4c5cf0`), made by the watch idea with
how far (`n`) and where. By stage:

* 0: `0x02` is `4 × (n + 1) × n - 1`, `0x00` where; flag 8 of `0x596`
  cleared; `0x0e` 50; `0x0a` (the enemy found), `0x04`, `0x10` (the
  pass: 0 people, 1 buildings) and `0x11` (the tribe looked at next) 0.
  Stage 2, and on as stage 2.
* 2: a look (`0x4f8e10`). Past pass 1, stage 3. Else from the tribe at
  `0x11`, its own and allied ones (`0x4f6800`) passed over, the first
  other tribe's list of people (`0x881`) or buildings (`0x885`) is gone
  through for one on a cell the player may build on (`0x4f3ef0`). A spy
  in the player's colours (`0x4de7b0`) is not found: by chance, under
  attribute `0x28` in 100, or with `0x87` over attribute `0x18`, those
  within a cell of it are unmasked (`0x4f35b0`; disguises are not
  ported). Else unless a task of kind 8 is after something within 25
  (`0x49c720`) of it (`0x4f3f20`), it is found: `0x06` the thing,
  `0x08` its half cell, and if `0x0a` is 0 they are put at `0x0a` and
  `0x0c` and it is stage 3. One tribe is looked at a step; past the
  last, `0x11` is 0 and the next pass begins.
* 3: with an enemy, flag 4 of `0x596` with attribute `0xf`, flag 8, and
  if a task is free and the player wants one, a task of kind 8 with the
  enemy and its half cell (`0x462790`, at stage 0), counting the
  enemies about it (`0x4f4030`, below), and ended at once with none. Without flag 8, flag 4 is
  cleared, and with attribute `0x1f` and a task free, by the seed's low
  bit a task of kind `0xb` (made with 0, 0, 1) or `0xf` (0, 0, 0), at
  stage 2, if wanted. Stage 5.
* 5: `0x4f6840`, and the task ends.

**Kind 7, into a guard tower** (`0x4c8910`), made by the script's
command `0x45` with a tower and a kind of person (0 for either a
firewarrior or a preacher). With the tower gone (bit 1 of its `0x0c`)
or bit 2 of its flags, it lets go and ends (`0x4f6840`). By stage:

* 0: `0x00` 0, stage 2; `0x04` and `0x08` the kinds it takes, the one
  made with or 6 and 4. If anyone inside the tower is of one of those
  kinds, or the shaman, stage 7; anyone else inside is put out
  (`0x407490`). Then on as stage 2.
* 2: once it has the player's flag to gather with (`0x4f5c80`), stage 3.
* 3: the one to send is picked (`0x4f7dc0` with flags `0x4a`, the
  nearest way, to the tower's half cell, none inside the tower
  already); with none, the flag is given up and stage 7. Else, unless
  it has bit `0x10` of `0x0e`, it goes into state 14; stage 4, and the
  player waits 20.
* 4: stage 5.
* 5: with the tower no longer the tribe's, or under way, the flag is
  given up, those gathered let go (`0x4f65e0`), stage 7. Else everyone
  in state 14 is kept (bit 1 of `0x14`) and given an order of kind 8
  into the tower (`0x435730`, `0x4359b0`), the flag is given up and
  they are let go (`0x418ce0`); stage 6, and those inside not of the
  kinds, nor the shaman, are put out.
* 6: stage 7.
* 7: those it has are let go, and the task ends.

**Kind 8, sending people after an enemy** (`0x4c5f70`), made by the
watch with the enemy and its half cell. In its record: `0x00` how many
it picked, `0x04` the enemies' strength, `0x0c` whether the place is
still the first, `0x10` the half cell, `0x12`, `0x14`, `0x16` and
`0x18` the enemy braves and spies, warriors and shamans, firewarriors,
and preachers, `0x1a` to `0x20` how many of its own braves, warriors,
firewarriors and preachers it wants, `0x22` how many enemies, `0x24`
the kind it picks next and `0x25` whether it may try again.

*Counting* (`0x4f4030`, with 4 cells each way and preachers to be met)
goes through the cells of the square about the half cell for people of
another tribe (allies left out), not invisible and without flag
`0x10000` of `0x0c` (not ported), counting each by kind and adding its
kind's strength (the byte at `0x1f` of its row at `0x5a7064`: brave 2,
warrior 12, preacher 2, spy 1, firewarrior 10, shaman 8). With enemy
preachers and none of its own (`0xa2f` of the tribe), they count as
firewarriors if it has firewarriors (`0xa33`), else the count of
enemies is 0; and unless attribute `0x2e` is set, with fewer preachers
than they have it trains the shortfall, less the preachers already on
their way to be trained at temples (`0x4f2ac0`), twice over but no
more than its braves past 10 (`0x4e6640`). It wants no braves,
`(braves / 4 + warriors) × 133 / 100` warriors, `firewarriors × 133 /
100` firewarriors, and `(firewarriors + warriors) / 4 + preachers × 133
/ 100` preachers, in whole numbers.

By stage, after it is made to be over (stage 7) if, before stage 3,
the enemy is gone, or after, it is given up (flag 2):

* 0: the place from how it was made, `0x0c` 1, `0x25` 1; on as 2.
* 2: once it has the flag (`0x4f63a0`), `0x00` 0, `0x08` -1, `0x24` 0,
  stage 3. (With attribute `0x20` and the tribe's mana over a spell's
  cost and 50000, `0x4f25a0` and on have its shaman cast at the enemy;
  not ported.)
* 3: `0x24` counts up, and for each of braves, warriors, firewarriors
  and preachers (models 2, 3, 6, 4) it wants, up to 100 of them are
  picked (`0x4f8490` with `0x47`), counted at `0x00`, put to wait for
  the task (state 14, the state they were in kept at `0x7d`) and held
  to it (`0xaf` the task's place plus one); a kind wanted none of is
  passed over in the same turn, and after a kind picked from the step
  ends. Those found are taken off what it wants, but for firewarriors,
  which are added to it. At `0x24` 5: if it may try again and wants any
  left, `0x24`, `0x1a` and `0x20` are 0 and all it wants goes to
  firewarriors if it wants none of them, or else warriors if it wants
  none of them, and it goes through once more; else it may not. Then
  with nobody picked it gives the flag up and is over; else stage 4,
  and the player waits 20 (`0x5b1`).
* 4: stage 5.
* 5: with a free place by the half cell (`0x4f5d30`), its preachers are
  told to walk there and let go; then the rest are told to fight about
  the half cell (kind 19, flags `0x808`), the flag given up, and all
  let go. Stage 6.
* 6: up to 10 enemy buildings and 10 enemy people (not wild men, not in
  state 23, not invisible, not a spy in disguise) are looked for about
  the half cell, in its cell and then the square rings to 7 out
  (`0x4f5950`). Each of the tribe's people held to it: the first found
  in state 25 or 29 while `0x0c` is set clears it, and the half cell
  becomes where it is, all held to it told to fight about there
  (`0x43b540`: kind 19, 4 each way, in place of what they were doing).
  One done fighting (`0x4f39f0`: state 33 at stage 3, or at stage 2
  with `0xa8` 5 or more) is let go: not held, its orders taken away,
  in its default state. One at rest (flag 8 of its state's row) is told
  to fight about the first enemy person found, or else the front of the
  first building (`0x404420`). With nobody held to it, stage 7; with no
  enemy found, all held to it walk to the middle of its land
  (`0x4f6020`, `0x43b2a0`), stage 7.
* 7: those held to it are no longer (`0x4f2520`), those it gathered are
  let go (`0x4f6840`), and the task ends.

In level 3 with a blue brave put on yellow's land at turn 500, yellow's
watch makes this task at 512, wants nobody for one brave, and gives up;
the tribes match on all 2000 turns.

**Picking people** (`0x4f8490`: of a model, the nearest to a half
cell, up to a count, by flags; this task gives `0x47`, kind 0 gives 0
and kind 6 gives 6). The tribe's list of people (`0x881`) is gone
through once for each of the busy classes 0 to 6 (see "How busy"), in
that order, for those of the model, not the shaman, that are not a
ghost (bit `0x800` of `0x10`), nor in a
guard tower (only with flag `0x40`), nor in a vehicle (`0x4f7720`), nor
building (order kind 6; unless flag 4), nor inside the building it is
given (bit `0x80` of `0x0e` and the building in its cell; kind 6 gives
its trainer), nor in a full boat or balloon hut, and are free: at ease
or the like (flag 8 of the state's row at `0x5a6f79`) and not held
(`0xaf` 0), or kept (bit 1 of `0x14`); with flag 2 also those guarding
(`0x4df1c0`: kind 11 or 25) or under orders of kinds `0x11`, `0x1f` or
`0x20` near the middle of their land (`0x4f55d0`); with flag 4 those
building. (Flag 1, those with bit 4 or `0x800` of `0x76`, and flags 8,
`0x10` and `0x20`, which pass over some busy classes, are not
ported.) Each is put among the nearest by the half cells between it
and the place, x and z each the short way round, added (`0x4f8390`):
before the first that is further, if that is within the count. Those
picked are no longer kept.

**State 14, picked for a task.** Going in (`0x4d2b37`) the tribe's count
at `0x92d` goes up (not kept here), it is picked (bit `0x80` of `0x7a`),
no longer kept nor to go back (`0x40000` of `0x10`), stopped, turns to
face its player (`0x4eec80`), and its activity is 1 and new. Each turn
(`0x4d360e`) it does what one at ease does to be seen (`0x4d6b10`), and
every sixteenth turn of its age it faces its player again. Leaving it,
the count goes down and it is no longer picked (`0x445750`).

### Ideas for new tasks

On the player's turn when the turn plus the tribe's number plus 1 is a
multiple of 64, instead of a step of a task, it has its ideas
(`0x4625e0`). With a task free (`0x462730`), it first watches for
enemies on its land (`0x4e5b60`): if it wants a task of kind 9 (below),
one is made, with flag `0x10` about the marker at `0x5b7` and as far as
`0x5b8`, else 7 about `0x5a2`, the half cell its shaman was put in as
the level was loaded (`0x485b9a`; with `0x5b4` set, about `0x36a` and as
far as `0x36c`, or 1 for 0). Then, with a task
still free, it goes through its twelve ideas (`0x36e`, `0x14` bytes
each: which at `0x00`, the function that tries it at `0x04`, how often
tried at `0x08`, a number at `0x0c` and a group at `0x10`; set from
`0x59d878` as the level begins) until one makes a task in it, counting
each one tried. Then, from the first, for each group of as many as its
`0x10` says (1, 10, 1), one pass moves each less tried than the one
before it ahead of it.

Whether it wants a task of a kind (`0x4627f0`): never without the
kind's bit in `0x59a`; then by the kind, with *n* the tasks of the kind
in use and *free* those not in use: 0, two people or more at ease and
not held, but its shaman (`0x4f67b0`); 1, *n* at most 1; 2, 4, 7, 9,
`0xe` and `0x11` to `0x13`, none; 3, 5 and `0x10`, none and *free* at
least 5; 6, always; 8, *n* below attribute `0xf`; `0xb`, none, a
preacher (`0xa2f`) and *free* at least 5; `0xd`, *n* below attribute
`0x17` and a spy (`0xa31`); `0xf`, none, a firewarrior (`0xa33`) or a
warrior (`0xa2d`), and *free* at least 5; `0x14`, *n* below attribute
`0x19`; no other.

The ideas, by which, each making a task (`0x462790`) of the kind given
only if it wants one:

* 1 (`0x4e5580`), kind 0, a building, about the middle (`0x4f6020`: `0x5a2`, or `0x36a`
  once `0x5b4` is set): none
  if attribute 9 is no more than the tasks of kind 0. Unless flag
  `0x400`, a guard tower (model 4) if the tribe has none (finished,
  `0xb85`, or at all, `0x4f6480`: its buildings of the model, its shapes
  of it not begun, and its tasks of kind 0 for it at stage 2 or less), or
  has and no task of kind 0 for one (and `0x5b4` is 0). Else the
  warriors', the spies' trainers, the temple and the firewarriors'
  trainer (`0x5d54e8`), the first the tribe may build (`0x408dd0`) of
  which it has fewer than attribute 3, 1, 2 and 4 says; boat huts
  (models 13 or 14, attribute `0x23`), balloon huts (15 or 16, `0x24`);
  and a small hut while the huts and towers it has, not under way, and
  its shapes of them, are for fewer people (`0x4f6520`) than attribute
  10 says. Made with the model and the place.
* 0 (`0x4e5900`), kind 2: with wild men about (`0x89bc76`).
* 3 (`0x4e59a0`), kind 6, to train: of the temple and the spies',
  warriors' and firewarriors' trainers (`0x5d5508`), those the tribe may
  build, with fewer preachers, spies, warriors or firewarriors than
  attribute 6, 5, 7 or 8 in hundredths of everyone (`0x91d`), and one
  finished (`0xb7d` and `0x4f36d0`); one of them by the seed, if those
  at ease and those building (`0x4f6730`) are at least as many as it
  holds (1 in the game, though the row says 5). Made with the building.
* 4 (`0x4e5ca0`), kind `0x10`, to crew boats and balloons: of the boat
  and balloon huts, models 13 to 16 (`0x5d5518`), those the tribe may
  build, of whose sort (13 and 14, or 15 and 16) it has one finished
  (`0x4f6a90`, `0xb97` to `0xb9d`), with attribute 20 for boats or 21
  for balloons (`0x5d5520`) not 0, and no more boats or balloons
  (`0x4f6af0`) than everyone (`0x91d`) over that attribute; one of them
  by the seed, if those at ease (`0x4f67b0`) are at least as many as it
  holds; then the first of its buildings of that model that no task of
  kind `0x10` was made with, stands finished (`0x2c` 2), is not full
  (`0x43d690`) and has nobody inside (`0xa6`). Made with the building.
* 5 (`0x4e5950`), kind 3: someone with nothing to do (`0x4f8cb0`), of
  its people one not a ghost, not taken up with a vehicle (`0x4f7720`),
  at ease and not held,
  outside, without bit `0x800` of `0x76`, not its shaman; or else one
  inside a hut that is large or has one inside. Made with the person.
* 6 (`0x4e5ee0`), kind `0x11`: the first of its people (`0x881`) in
  state 33 at stage 3, or 2 with `0xa8` 5 or more, that no task of the
  kind is made with (`0x4f7960`). Made with the person.
* 7 (`0x4e5f30`), kind `0x12`: a vehicle to take (`0x4f9180`, see kind
  `0x12`). Made with nothing.
* 8 (`0x4e5f80`), kind `0x13`: one of its vehicles to send home
  (`0x4f92b0`). Made with nothing.
* 9 (`0x4e5c40`), kind `0xd`: a tribe not allied, by the seed
  (`0x4f6040`), and one of its buildings, by the seed again, not a
  vault of knowledge (`0x4f6100`). Made with the building and 1.
* 2 (`0x4e5bf0`), kind 7: a guard tower not under way with nobody in
  it, or, with a firewarrior, with someone else in it (`0x4f5f70`).
* `0xb` (`0x4e5810`), kind 1: with flag `0x20000`, about the half cell
  at `0x5ae`, or with 0 there the middle (`0x4f6020`), made with it,
  where ring `0x5bb` begins, `(n − 1) n × 4`, and where ring `0x5bc`
  ends, `((1 − n) n + (m + 1) m) × 4 − 1`; and `0x0c` of the task is set
  (the `0x42` it writes is of the player's record, not the task's), so
  that the wood goes to the middle.
* `0xa` (`0x4e58b0`), kind 5: one of its people to go back (bit
  `0x40000` of `0x10`).

`0x462790` also clears a field by the kind (`0x462ca0`, through the
table at `0x462d28`): `0x06` for kinds 1 and 3, `0x0a` for 9, `0x00`
for `0xd`, `0x16` and `0x18` for `0x11`, `0x32` and `0x18` for `0x12`,
`0x16` for `0x13`.

On level 1 red makes a task of kind 9 and one of kind 3 on turn 62,
the same as the original; the steps of neither are ported.

### How busy

At the end of every turn, after the mana is shared, the player of one
tribe, the turn's number counted up modulo the number of players,
reckons how busy each of its people is (bits 12 to 14 of `0x76`,
`0x4f42c0`), for choosing whom to send on a task: 0 if free, at ease or
the like (flag 8 of the state's row at `0x5a6f79`) and not held (`0xaf`
0), or kept (bit 1 of `0x14`); 1 if in state 10 or 33 with an order of
kind 6 not cancelled; inside a building of a kind marked `0x20` in the
buildings' table at `0x5a7270` (the huts and the guard tower) 2 for a
large hut, else 4 if it is full (`0xa6` at its capacity, `0x5a7248`)
and 3 if not; 5 in one marked 1 (the temple and the training
buildings); and 6 otherwise.

A person is kept (bit 1 of `0x14`) when, idle long enough, it finds
something to do of its own accord (`0x4d9bd0`), and when a preacher is
sent to rest (`0x4d6f90`, not ported), and is no longer kept once an
order of its is done (`0x432a65`) or it is picked for a task.

### The land a tribe may build on

The high four bits of a cell's `0x0f` say which tribes may build there,
a bit for each by number (read by `0x4f3ef0`): the land its buildings
reach. `0x4f6cc0` marks it for a thing, or with its third argument
unmarks it. From the half cell the thing is in (x and z each `& 0xfe`),
it goes through `2 × n - 1` rows of half cells two apart along z, from
`2 × (n - 1)` before it to as many after, each row the half cells two
apart along x from `2 × r` before it to as many after, `r` from the
table at `0x5d56b4` for `n` 5, `0x5d56bc` for 7, `0x5d56c8` for 9, and
`0x5d56d8` (`n` 11) for anything else:

| `n` | `r` by row, the first ones first |
| --- | --- |
| 5 | 2, 3, 4, 4, 4 |
| 7 | 3, 4, 5, 6, 6, 6, 6 |
| 9 | 3, 5, 6, 7, 7, 8, 8, 8, 8 |
| 11 | 5, 6, 8, 8, 9, 10, 10, 10, 10, 10, 10 |

after which the rows go back, from the last but one to the second. Only
cells that are land all over (bit 1 of their kind's row at `0x5aa328`)
are marked. `n` is the tribe's computer player's `0x5be` (11 to begin
with, set by the script's command `0xa8`), 11 for any other tribe.

Every tribe in the game not out does this on its turn (`0x4f6c20`, from
the players' turn, see above), when its number times 8 plus the turn
plus `0x11` is a multiple of 128: for each of its buildings (its list
at `0x885`, which vaults of knowledge and prisons are never put in,
`0x4ecf28`). (It also counts a byte at `0x5d56b0` round from 1 to `0xff`,
clearing the `0x4000` bytes at `0xa64e88` as it starts over; not looked
into.) A building pulled down (`0x403860`) unmarks the land it reached,
even what another of its tribe's buildings reaches, until they next
mark it.

## The land

Each of the 128 x 128 cells has a record of 16 bytes at `0x8a03e4`, row by
row along x. The `i16` at 4 is the height of the cell's own corner (the
one at its lowest x and z); the others belong to the neighbouring cells,
and the map wraps.

| Offset | What |
| --- | --- |
| `0x00` | Flags (`u32`): 1 the fold, `0x20` every height around is between 1 and 511, `0x200` a building stands on it, `0x1000000` shallows; 2 scenery that fills it stands on it (a tree, say); `0x80000` a stone head or a portal stands on it, and nobody walks there; 4 also stops walkers, meaning unknown; `0x10000` it is about a reincarnation site |
| `0x04` | Height of the corner (`i16`) |
| `0x08` | Low ten bits: the slot of the building, or of the shape of one being built, that has taken it |
| `0x0a` | Steepness: highest minus lowest of the corner and the eight around it, over 8, at least 1 and at most 127; 0 if all nine are at sea level. With flag `0x4000000` it is held where a spell put it, up to 255, and not worked out |
| `0x0b` | Low four bits: the tribe of that building plus one, or of the reincarnation site the cell is about |
| `0x0c` | Low four bits: the kind of shore |
| `0x0e` | High four bits: which of its corner and the eight round it is lowest |

The land is set up by `0x44df40` for the cells queued with `0x44ddf0`, all
of them when a level is loaded and those around a change after that. What
it works out, each checked against the original's memory on map 84:

* **The fold.** A cell is two triangles. Take the average of the four
  corner heights (rounded down); if the corner furthest from it is the
  cell's own or the opposite one (ties count), flag 1 is set and the fold
  runs between the other two corners. Otherwise it runs from the cell's
  own corner to the opposite one.
* **Lifted points.** A point at height 0 is raised to 1 if it and all
  eight points around it each have some point above the sea among
  themselves and their own eight neighbours. So a hollow inland is never
  at sea level. This is done after the folds, which are not worked out
  again for it.
* **The whole map as a level is loaded.** The loader queues every cell
  (`0x484cc0`): 129 rows of 129 from cell 64, 64, a row at a time, so the
  first row and column come round again. The queue is set up in batches
  of `0x400` cells, a cell queued twice in one batch only once, and
  `0x44ddf0` goes over the whole map a second time when it is given it.
  A batch folds its cells and judges their kinds before it lifts any of
  its points, and a point's lift looks at the kinds of the four cells it
  is a corner of, of which some may not be set up yet: those are of kind
  0, which is land. So a cell may keep the fold it had before a point of
  it was lifted, and a point may be lifted on a cell's kind from the
  pass before. Worked through like that, the heights come out as the
  original's on levels 11, 13 and 24, where lifting each point by its
  neighbours alone leaves ten points of level 11 and one of level 24 at
  0. (After the level has begun, a point is lifted by the kinds the four
  cells round it were last judged to have, which only a queued point's
  own cell has anew: in `atlantis-rise` a point on the rising island's
  edge waits for the turn after its neighbours are judged.) The things the level begins with are placed on that land, folds and
  all: level 24's wild man at cell 112, 112 stands by the fold the cell
  had before its corner was lifted, while those on levels 11 and 13 and
  a tree on level 80, on cells whose folds a lift turns too, have their
  new folds by then. After that every cell is folded as its corners
  stand, as the original's memory has them when the level begins.
* **The shore.** Call a point "near land" if it or any of the eight around
  it is above the sea. A cell with all four corners near land is land, one
  with none is sea. Any other is shore, and only part of it can be stood
  on: a strip a quarter of the cell wide along each side with both ends
  near land, or the quarter-by-quarter corner of each corner that is
  near land if no side is. The original keeps
  this as sixteen kinds of cell in a table at `0x5aa328` (14 bytes each,
  the kind in the low four bits of the cell's `0x0c`): what sort it is
  (land, sea, land along one side, at one corner, at three, at two
  opposite ones), the direction from the land out over the water in
  eighths of a turn, two places to stand in the water, and the pattern of
  8 x 8 bits that can be stood on. The two places are bytes, x in eighths
  of a cell in the low three bits and z in the rest, and several have a
  z of 28 to 30 eighths: three and a half cells away. It looks like a
  small step back that is read as a large step forward, and it is what
  the game does. A cell with land at two opposite corners has no places
  to stand in the water, and both such kinds have ground along three
  quarters of their high x, as their bits say: kind 15 (land at the
  corners towards +z and towards +x) all but the last quarter towards
  +z, kind 14 all but the first. On level 8 a wild man walks through a
  cell of kind 14 at sea level, and on level 21 one that is drowning
  stands up on one. The kind is worked out only as the cell is set up, so where a
  height is written straight in (as Earthquake sinks the land) it is
  the land's of before until the end of the turn: a person looking for a
  cell to rest in that turn may take a cell that is about to be sea.
* **Steepness and the lowest way.** As each queued point's cell is
  folded, the steepness at `0x0a` is worked out (unless flag `0x4000000`
  holds it), and which of the nine points round its corner is lowest, in
  the high four bits of `0x0e`: the first lowest of its own (0), those at
  z + 1, x + 1, z - 1 and x - 1 (1 to 4), then at x + 1 and z + 1, x + 1
  and z - 1, x - 1 and z - 1, and x - 1 and z + 1 (5 to 8), all as they
  are before any point is lifted. Nothing but Earthquake's cracks and
  vents is known to read either; a cell 171 or steeper gets flag
  `0x40000`, which nothing is known to read.
* **Shallows.** A shore cell whose four corners are all at sea level, with
  none of the twelve points around those above 336 and no building on a
  neighbouring cell, gets flag `0x1000000`. The flag is judged as the land is set
  up, for every cell with one of those sixteen points among the points
  set up, and kept until then: a building put up next to shallows leaves
  them shallows until the land about them is set up again, and a wild
  man keeps out of shore that is not (see "Walking").

**When it is set up.** `0x44ddf0(point, reach, kind)` queues the
points of a square `reach` either side of a point, none twice; with kind
`0x40` they are set up at once, otherwise at the end of the turn, after
the things' turns (`0x4ec9f5`). The queue holds `0x400`: as it fills it
is set up there and then, in the middle of whatever is changing the
land. A height changed in the game is queued with reach 1. `0x44df40` goes through the queue three times: the folds and
the steepness at `0x0a` of each queued point's cell, then the kinds of
shore, then the lifting of points at sea level. The lifting is left out
while flag `0x80` of `0x89c661` is set, and the flag is cleared at the
end.

Only the cells of the queued points have their kind judged anew, from
the steepness of the four points about them, whether those were queued
or not.

**Pinned cells.** As a building's shape goes with the last of its wood
(burnt, worn away or broken off: `0x40b230`), the cells whose corners it
levels are held at steepness `0x7f` (flag `0x4000000`), and put in the places
that cool (`0x4509d0` kind 1, with the cells of its footprint and the
reach `max((width + 1) / 2, (depth + 1) / 2) + 1`), which are
cooled as a spell's are after 6000 turns (not seen: no recording runs so
long after a building goes). A point so held
is not at 0, so where the land has since sunk, or sinks later, the cells
about it are judged land when next queued, and points of the shore there
are lifted to 1. In `atlantis-rise` the rising island does this to the
cells where blue's buildings stood.

**Digging** (`0x44fde0(point, target, step, set up)`) brings a point a
step nearer the target, or all the way if that is as near, and says
whether it got there (before anything is lifted). With set up it queues
the point with reach 2, sets the land up at once and jolts it with
reach 1. A point already at the target is left alone and nothing is set
up, so flag `0x80` of `0x89c661` stays as it was.

**Jolts** (`0x44f2f0(flags, point, reach)`) cover the square of points
`reach` either side of a point. Every thing in the cell of each point
gets flag 4 at `0x0c` (see "Jolts" under "People"), and so does the
building or shape that has taken that cell or one of the three at -x,
at -z and at both (see "Keeping its ground" under "Building"); of those
four, a cell taken that a building stands on (flag `0x200`) gets flag
`0x20000`, its ground moved under the building (which the building
clears once it has its ground right again, and pieces breaking off it
go by). Then the
searches for wood near the point look again (`0x4951b0`, see "Finding
wood"). That is flag 1. With flag 2, from hot ground, the things get
flag 8 instead (or as well): a person with it catches fire as it next
looks to its life (see "On fire"), but for the shaman of the tribe
named with the jolt, whose flag 8 is taken off again; a person's `0xb0`
becomes that tribe (not ported), and the buildings get it too, those of
a cell with flag `0x200` also the tribe at `0xaf` (`0x408d00`; see
"Burning"). The searches look again only with flag 1.

Flag `0x200` is not quite the cell being a building's: a hut that
grows takes the cells of the next size (`0x403a00` mode 1) before the
hut is pulled down (`0x403860`, mode 0), which clears the flag on the
hut's own; they have it again once the bigger one is finished. A
level's buildings have it on their cells from the start.

**Cooling** (`0x4509d0(kind, cell, across x, across z)`) keeps up to 100
blocks of cells, each with how long it has waited. Every sixteenth turn,
at its end after the land is set up (`0x450a70`), each has waited 16
more. Once a block of kind 2 has waited `0x5aa59c` (6000), its held
cells cool every sixteenth turn (`0x450b30`): each `0x5c` or steeper
loses 2 and is let go at `0x5c` or below; the land round the block is
set up again; and once none cooled the block is done with. With all 100
in use, the one that has waited longest (the last of those) lets its
cells go at once. Kind 1 (made elsewhere, for buildings) is not
ported, nor checked: no recording runs that long.

The height under a position (`0x44e940`) is taken on the triangle the
position is over, with the place inside the cell counted in 256ths (so in
steps of two units) and each slope's share rounded down on its own. On
nearly flat ground that can give -1.

Whether ground can be walked on is kept as a map of bits, one for each
quarter of a cell (256 x 256 of them, row by row along x), at `0x96aaba`.
A quarter is judged by the three corners of the triangle it lies in, or
by all four if the fold runs through it: more than 384 between the
highest and the lowest is too steep. Nor can the quarters of a cell with
flag 4 or `0x80000` be walked on. A second map at `0x96caba` is the same
with the limit 210: the gentle ground, where a way is looked for first
(see "Routes"). `0x422a60` fills both for a square of quarters, when the
level is loaded, around a change to the land, and for a cell whose flag
`0x80000` changes.

Only `0x422a60` fills them. It runs over the whole map as a level is
loaded (`0x484ccc`, after the level's buildings have levelled their
ground, `0x44ddf0`), for a jolt with flag 1 (the quarters `2 * reach`
either side of its point, `0x44f2f0`, before it looks at the things
there), and for a cell whose flag `0x80000` changes (`0x44fad0`, the
quarters 2 either side). Levelling a building's ground during the game
(`0x44ddf0`, `0x403f00`) does not, so the maps go stale there: a red
hut made by the debug packet at `0x31003100` lowers the corners along
its edge, and a cell of the next row stays fit to walk on that the
heights say is too steep (416 against 860). Torn at by a whirlwind, the
hut's pile of wood falls in that cell. And a warrior sent past a hut
made at `0x31004500` takes the way round that the stale map gives.
Cells with flag 4, and those of buildings, are not in the maps: the
search looks at the cells' flags as it goes.

`pop-world` keeps the two maps as the original does (`Land::fit`), and
fills them at the same times; whether a cell is blocked or built over
is looked at as the ground is asked about.

Flag `0x80000` is worked out from the things in a cell (`0x44fad0`): it
is set if one of them is scenery whose model has `0x100000` among its
flags (the `u32` at the start of its 24 bytes in the table at
`0x5a79c4`). Those are the stone head and the portal, though a portal
whose byte at `0x88` is 1 does not count. Nothing sets that byte on a
portal: the only writes to `0x88` of a thing are Armageddon's to its
own record (`0x4772e0`, `0x477d70`), and no level of the 2112 shipped
has a portal, so every portal stops walkers. Scenery with model flag `0x80000`, trees among it, sets cell
flag 2 the same way.

**A stretch of the gentle map is wiped.** Starting a level, `0x48c620`
clears three runs of 256 bytes that lie `0x3108` apart. The first two
are tables of their own; the third, at `0x96cbd2`, is in the middle of
the gentle map. It looks like a loop over three of something where there
are two. So 2048 quarters, from quarter 192 of row 8 to quarter 191 of
row 16, count as too steep for the gentle search whatever the ground is
like, until the map is filled again there because the land changed. On
map 84 they still do after 60 turns. `pop-world` keeps the mistake, and
a jolt there (a boat hut's way out to sea being dug, say) mends it.

The land changes as a level starts: on turns 17 to 30 the ground around
each reincarnation site is levelled to the site's height, a ring further
out each time. Our rule for the fold agrees with the original's after
every one of those changes.

## Walking

A person's update for a turn (`0x4d32b0`) is some housekeeping (`0x4d42a0`,
which is also where a waiting order puts the person in the state its kind
rests in), then the mover (`0x4e6d00`), then the code of its state, which
gives the state to be in next. So the mover has already stepped when a
state decides anything, and a state that wants someone somewhere else
moves them again. Positions are only written through `0x4ee580`, which
keeps the cells' lists of things in step.

Every thing counts its own turns in the byte at `0x2e`, and what happens
"every fourth turn" goes by that count, not by the game's.

### What the mover keeps

| Offset | What |
| --- | --- |
| `0x0c` | Flags: `0x20` do not turn the shown angle, `0x80` the aim is a direction, `0x200` slow down to stop at the aim, `0x800` going round something, `0x1000` work out the heading, `0x2000` thrown, `0x4000` held still, `0x8000` shown back to front, `0x80000` lost its footing, `0x200000` turn at once, `0x2000000` finds its way by routes, `0x20000000` among the cells of a building, `0x80000000` asks the way again at the start of its next turn |
| `0x26` | The angle shown |
| `0x30` | Which row of the movement table (below) |
| `0x49` | The last step: x, up, z (`i16` each) |
| `0x4f` | Where the walk ends (x, z) |
| `0x53` | The next point of the route |
| `0x57` | What the mover steers by: a point, or an angle with flag `0x80` |
| `0x5d` | The heading |
| `0x5f` | The speed |
| `0x61` | Turns left of going round something |
| `0x63` | The route's slot, 0 for none |
| `0x65` | Turns walked unhindered, up to 100 |
| `0x66` | Times something was in the way, up to 48 |
| `0x67` | Which place of the route `0x53` is |
| `0x68` | The place to rest at (x, z) |

The mover does nothing at all for a person that is held still.

Angle 0 is towards +z and 512 towards +x. The table of sines at `0x5ddde8`
is the sine times 65536 rounded towards zero, and the arc tangents at
`0x5861b4` are the angle for each 256th up to one, rounded down. The
direction of an offset (`0x586074`) is looked up one eighth of the circle
at a time, the shorter side over the longer. `pop-oracle tables` checks
that working these out gives the original's numbers.

### One step

For someone on the ground who is not thrown, held or fallen:

1. **Heading.** It is worked out when flag `0x1000` is set, which every
   fourth turn does, and whatever changes the aim. It is the direction to
   the point steered by (kept as it is when standing exactly on it), and
   the person turns to it by the shorter way, at most as much as the
   movement table allows in a turn. Having to stop short leaves the flag
   set, so it turns again next turn. With flag `0x200000` it turns at
   once. Nothing of this happens while going round something.
2. **The angle shown** follows the heading unless flag `0x20` holds it.
3. **Speed.** The speed at `0x5f`. With flag `0x200`, within `0x438` of
   the aim on both axes, it is no more than the distance left. At speed
   zero nothing more happens.
4. **The step.** The ground 32 units ahead is compared with the ground
   underfoot. Each unit of difference, up to 16, adds a sixteenth of the
   speed going down and takes one away going up; level counts as one unit
   down, so on the flat a brave of speed 72 does 76. The result is at
   least 3. The step is that far along the heading, each axis rounded
   down (53 and -54 at 45 degrees), and no more than 192 on an axis.
5. **Something in the way.** The step is not taken if where it leads is
   too steep, is not ground by its cell as last set up (`0x44f980`, see
   the shore above: on sinking land in `atlantis-rise` blue's 1680 walks
   on over what is sea by now on turn 434), is a building's cell
   that the person may not go into (below),
   or for a wild man is shore that is not shallows. Then, if the person
   was still turning, it stays where it is. Otherwise it tries steps to
   the sides: 170 off the heading to one side, then the other, then 340,
   and so on up to 1020, first at its speed and then at twice that. The
   first that can be taken is, its heading is kept, and flag `0x800` holds
   it for a number of turns: half of (times blocked + 1) x (how many
   steps of 170 it took). Which side comes first swaps with each time it
   is blocked. If no step can be taken and it stands where it is too
   steep, it loses its footing. One that had walked more than 64 turns
   unhindered when it was blocked asks the way again (flag
   `0x80000000`), and so does one still going round on every 32nd turn
   of its age, unless it steers by a direction.
6. **Height** is the ground's at the new place.
7. **The route.** Within `0xe0` of the route's place on both axes, the
   next one is taken (see "Routes").

**Into a building.** A cell with flag `0x200` has a building standing
on it, whose slot is in the low ten bits at `0x08` of the cell (see
"The land"). Whether a person may step into it (`0x5178d0`, and the
same in the search for a route, `0x422020`) goes by the low bits of its
flags at `0x10` (`0x517f10`), unless it is among the cells of a
building already (flag `0x20000000` at `0x0c`), in which case it may:

| Flag | May go into |
| --- | --- |
| none | no building |
| 1 | the building its shape has begun (`0x92` of the shape it works on, `0x89`) while that is being built, or any building of its tribe that is finished; with no shape, any building being built |
| 2 | the building it works at, once that is finished |
| 4 | the building it works at |
| `0x10000` | the building in whose cell the thing at `0x72` stands: set, the low three cleared, as one going for an enemy sets out (`0x439850`); so blue's warriors in `atlantis-rise` go onto the cell of green's tower where its warrior stands (`Entering::Target`) |

A building is *being built* while it is in state 1. Every change of a
person's state clears the flags (`0x4d2740`), and of the order to
build, so does every stage as it begins (`0x495520`); going
to the yard of a building that is begun (stage 1), setting up stage 2
on a cell that is taken, and going to the front (`0x438db0`, in stages
2, 7 and 9) set flag 1. So builders walk over the hut they are building
to get round it, and others go round.

One who finds itself in a cell of a building it may not be in, when
something is in its way (`0x4e9720`), stays where it is that turn,
counts as going round with a detour of 0, and gets flag `0x20000000`.
Going round with that flag (`0x4e9950`) means getting out: at detour 0
it heads for the point of the line between the building's front and
yard nearest to it (`0x40a460`: from whichever end is nearer, in steps
of 64 along the line while that comes nearer, then 32 on towards the
yard), and within `0x70` of it on both axes the detour becomes 1 and it
heads for the yard. Once its cell is not one of a building it may not
be in, it has stopped going round and the flag is cleared; the step it
then takes is held back by the cells of buildings it may not be in,
and a brave going into one of two huts side by side is stopped again
at the other's cell.

**In the air.** Before any of that, after the turning, the mover looks
whether the person is above the ground where it stands. If so it does
not walk. Its velocity along x and z, whatever was last written there,
loses 2 towards zero on each axis; its velocity upwards loses the row's
gravity (32); all three are held to the longest step and the fastest
fall; and the person is moved by them, bouncing off the cells of
buildings and stone heads (`0x4e9be0`, below). If that brings it to the
ground or under, it is put on the ground and re-aims.

**Bouncing.** A person in the air or off its feet that comes into a cell
with a stone head (flag `0x80000`) or a building (`0x200`) it may not go
into (by the flags at `0x10`, as above, but whether or not it is among a
building's cells) is taken back 8 at a time along both axes, against its
velocity on each, until its cell has neither, even a building it may go
into. If that last step took it into another cell along x its velocity
along x turns back, else that along z. So when Earthquake sinks the
ground under people standing stuck among a hut's cells, they fall, are
bounced out past the edge of the hut, and turn round
(`scenarios/cast-quake-huts.jsonl`, turn 158). The velocity is only
written by a step actually taken, so someone who has stood still for a
hundred turns still has that of its last step, and when a levelling
takes the ground from under it, it is carried one step the way it last
walked. That is why people shuffle about as a reincarnation site is
made.

Being thrown (flag `0x2000`) and drowning or sliding (flag `0x80000`) are
other branches of the mover. `pop-sim::motion` has them as the
scenarios that throw people and sink the ground under them show
(`cast-whirlwind`, `cast-firestorm`, `cast-quake-huts`), without the
code having been read line by line.

### How fast

The movement table at `0x5a7b90` has rows of 26 bytes. A person's row is
the byte at 2 of its record in the people table (`0x5a7064`).

| Who | Row | Turn a turn | Speed |
| --- | --- | --- | --- |
| Wild man | 0 | 256 | 40 |
| Brave | 2 | 256 | 64 |
| Warrior | 14 | 256 | 48 |
| Preacher | 15 | 256 | 48 |
| Spy | 16 | 256 | 64 |
| Firewarrior | 17 | 256 | 32 |
| Shaman | 18 | 256 | 56 |
| Angel of death | 19 | 2048 | 140 |

Those speeds are the built-in ones. The balance file,
`levels/constant.dat`, is read as a level loads (`0x49c1a0`) and puts its
own numbers in the game's tables: brave 70, warrior 59, preacher 58, spy
66, firewarrior 55, shaman 58 (`P3CONST_BRAVE_SPEED` and so on; the wild
man and the angel are not in it). The file is text, `P3CONST_NAME =
number # remark`, with every bit of every byte flipped but one: bit
`(place + 5) & 7`, by the byte's place in the file. `pop-assets` reads it
and `pop-world::Rules` holds what is used of it. The game goes through
its own table of names (`0x5aa5f0`, `0x1f` bytes each: the name in up
to `0x19` bytes, the size of its number at `0x19`, 1, 2 or 4, a flag
set at `0x1a` once it is found, and where the number is kept at `0x1b`,
built in until the file names it; 341 names, ending in a row with none)
and gives each the number of the first line that names it, so a name given twice keeps
the first: the file has `CONV_SPY` 1 among the head counts and again
4000 further down, with names the game does not know (`CONV_TEMPLE`,
`CONV_WARRIOR`, `CONV_SUPER`), and a spy counts 1. Level 14 trains a
spy from one brave at turn 1849.

Each time someone sets out, the speed is drawn anew: the table's plus the
random number modulo a quarter of it (70 to 86 for a brave). The rest of
a row: the longest step on an axis at 8 (192), the fastest fall at 10, how
deep it can wade at 16, gravity at 18.

### An order to walk

Read from the code and seen in `scenarios/walk.jsonl`. `pop-sim` does it
this way.

* A packet recorded with turn N is acted on in the turn that makes row
  N + 1 out of row N, and the person sets out in that same turn: it
  enters state 10, draws its speed, and is given a route (see
  "Routes"). For a walk across open ground that is the middle of the
  cell the walk ends in, then the exact place.
* Order kind 3 is done when the person is within 440 units of the place
  on both axes (for a brave; it depends on the model's size), which is
  looked at every fourth turn. Then the place to rest at is set to the
  middle of that cell, and the person goes to state 17 and on to 19.
* In state 19 it walks to its own spot in the cell, turning at once and
  slowing to a stop, and is then put exactly on it. See "Followers".

### How this is checked

`pop-oracle steps --recording FILE` takes every person as recorded after
each turn, moves it one turn with our step, and compares with the next
turn: place, height, heading, shown angle, the step, and the counts of
going round things. Over `scenarios/walk.jsonl`, all 8600 or so cases of
plain walking come out the same, wild men wandering along the shore and
stepping aside included. What differs is a person being moved again by
its state after the step (put on its spot in state 19), a state being
entered that turn, and people sliding as the ground is levelled under
them.

Over `scenarios/build-hut.jsonl` one more thing shows: the six braves
sent to build walk as a group (see "Walking in a group"), which sets
each one's speed and aim anew every turn before the step. This check
cannot follow that, since what the step starts from is not in the
recording; `pop-oracle turns` can.

`pop-oracle play --recording FILE --commands SCENARIO [--slot N]` runs
our whole simulation from the level file with the scenario's packets and
prints, turn by turn, how many things are where the recording has them
and whether the seed is the same. It is the measure of how far the
simulation as a whole has come; things drift apart once something
happens that is not ported. Over `scenarios/walk.jsonl`,
`scenarios/round-stone.jsonl`, `scenarios/walk-together.jsonl`,
`scenarios/walk-again.jsonl`, `scenarios/walk-far.jsonl` and
`scenarios/build-hut.jsonl` nothing does: every turn of each ends with
every thing where the recording has it, the same seed and the same
routes. When things do drift it names the first few that are astray,
and on the turns that have the land in the recording, the first point
of it that differs.

## Routes

Read from the code, ported in `pop-sim::routes`, and checked against
`scenarios/walk-far.jsonl`, in which a brave is sent to the far side of
map 84. The short way there is over the edge of the map and is sea, so
the search fails that way round before it finds the long one: a route of
16 places, round hills and along the shore, most of which the brave has
walked when the recording ends 520 turns later. Every turn of it comes
out the same in `pop-oracle turns` and `play`, the table of routes
included.

### Being sent somewhere

`0x4e9e80` sets where a person is going (`0x4f`). (`0x4e9d80` does that
and then has the person steer by `0x53`; `0x4e9e50` only sets what it
steers by.) What happens next depends on flag `0x2000000`, which going
into state 10 with an order sets and going into any other state clears;
the shamans have it from the start. Nobody looks for a way while bit
`0x40` of `0x895da6` is set, as it is from the start of Armageddon
(`0x477060` sets bits `0x2500000` of `0x895da4`): it is then as without
the flag.

* **Without it**, a route the person had is given up and `0x53` is the
  place itself.
* **With it**, a way is looked for from the quarter of a cell the person
  stands in to the quarter of the place. If either is in a shore cell,
  the place a cell's width from it straight away from the water is used
  instead (512 units against the shore's direction), and if that was
  done for where it is going, `0x4f` is set to that too and flag
  `0x4000000` at `0x10` says so. If a route is had, `0x63` gets its slot,
  `0x67` is 0, `0x53` is the route's first place, the count of turns
  walked unhindered starts over, and whether the person is at that place
  already is looked at there and then (below). If no way is found, it is
  as without the flag, and flag `0x10000000` at `0x10` is set.

Buildings have their say first (see "Into a building" under "One
step"). Between two cells whose slots at `0x08` are the same, and not 0,
no way is looked for: one goes straight from one cell of a building or
shape to another. One standing in a cell of a building looks for its
way from the building's yard. And if the place is in a building the
person may not go into, it is sent to the building's yard instead, and
flag `0x4000000` says so.

A place of a route is a quarter of a cell, and the person walks to the
middle of its cell. One who has never been sent anywhere has 0, 0 at
`0x53`.

### The table

Routes are shared. There are 400 records of `0x6d` bytes, slot 1 at
`0x955c96`, of which the last is never given out.

| Offset | What |
| --- | --- |
| `0x00` | How many people walk it (`i16`); 0 and the slot is free |
| `0x02` | Flags: 1 some of it is over water, 2 and 4 to do with boats |
| `0x04` | Where it starts: x, z in quarters, and whether on water |
| `0x08` | Where it ends, likewise |
| `0x0c` | Up to 23 places, four bytes each: x, z, whether on water |
| `0x6c` | How many places |

A freed record keeps what it held. Around the table: the slot last given
to a new route (`0x9557ac`), the slot of the route someone last set out
on (`0x9557ae`), how many routes are walked (`0x9557b0`), and how many
searches each tribe has made this turn (`0x9557b6`, four `i16`, zeroed as
a turn starts). There could be a limit on those (`0x89ce5d` for players,
`0x89ce5f` for the computer; one over it would ask again next turn), but
both are set to 0 at level set-up, which means none.

**Sharing** (`0x4ea550`). Before a way is searched for, the table is
looked through backwards from the slot last set out on, wrapping from
slot 1 to slot 400, for as many slots as there are routes walked, free
ones counted too. A route is taken if it is walked, is not the person's
own, ends in the same quarter and starts within two quarters on both
axes. So a crowd sent the same way makes one search. (And since the
count is of slots looked at, not of routes found, a route far back in
the table is not found.)

**A new route** (`0x4ea970`) takes the first free slot after the one
last given out, wrapping from 399 to 1, and that slot counts as given
out even if no way is then found.

**Dead ends.** Eight searches that found no way are remembered at
`0x955bd9`, ten bytes each: turns left (`i16`, 16 to begin with, one
fewer at the end of each turn), and the cells they were from and to. A
new one takes the place of the one with the fewest turns left. While one
is remembered, nobody searches between those two cells again: asking
gives no route at once. What a person does then is another state
(`0x4d9650`: it waits and asks again a few times; see "One for whom no
way was found").

### The search

`0x420840`. It works on the quarters of cells, with coordinates that are
not wrapped. A quarter can be stepped onto if its bit in the map of
ground is set and its cell is land all over; shore and sea stop one on
foot, and so does a cell a building stands on (not ported). Steps go
along x or z only.

1. Nothing to do if both ends are the same quarter: that is a route
   with no places. No way if the place is in a cell of sea, but for one
   in a vehicle (below).
2. The place is tried as it is, or shifted a map's width along an axis
   where that is the shorter way round. If that fails, it is tried the
   other way round the map along x, along z, and along both (those of
   them that are different places).
3. For each of those, a way is looked for over the gentle ground first
   and then over any ground that can be walked on. The first way found
   is used. Each try counts as a search of the tribe.

One try (`0x421130`), from the start:

* **Straight on.** Step along the straight line to the place: with
  `dx` and `dz` to go, a running sum starts at `|dz|/2 + |dx|/2`; while
  `|dx|` is no more than the sum the step is along z and takes `|dx|`
  off it, otherwise it is along x and adds `|dz|`.
* **Round.** When a step cannot be taken, the spot is noted as a corner
  of the way, and two tracers start from it, one turning left and one
  right of the step that failed. They step in turn, one step each, until
  one is done. Every step of either counts towards a limit of 1500 for
  the whole try, as does every step straight on.
* A tracer keeps what is in the way on one hand. It turns away from
  that hand until it can step, steps, and turns back towards the hand
  if it can step that way next. Wherever it turned it notes a corner.
* A tracer is done when it stands on the place, or when all of this
  holds: at its last corner the place was not behind the step it took;
  the place is not behind the way it now faces, nor on the far side of
  its hand; it is between where it started and the place on both axes,
  give or take one, and not where it started; the step it last took
  could be taken again from here; and from the next spot the way it
  faces, either that step could be taken once more or the spot is level
  with the place on an axis.
* If both tracers meet head on after having been apart, they have been
  all the way round: the place is shut in, or the start is, and the try
  fails. So it does if neither can step, or when the way gets more than
  200 corners.
* The corners of the tracer that was done first are straightened
  (below) and added to the way, and the search goes straight on again
  from the last of them.

**Straightening** (`0x421b70`). From the start, and then from each
corner kept: if the straight line to the fourth corner ahead can be
walked, as worked out above, the three between are left out; else the
third, the second, the next. This is done over and over until nothing
is left out. The whole way is straightened once more when it is found,
with the map of ground that found it.

Then a place is put in the middle of every stretch that is 128 quarters
or more long on an axis, and the first 23 places are the route. A way
with more ends short of where the person is going.

### Over the water

A search starts over the water when its first quarter is in a cell not
land all over with a boat in it (`0x4665c0`, the first vehicle there
that is not a balloon); the boat is what it carries (`0x64f4a4`). The
place is over the water unless its cell is land all over. Every spot of
the way carries whether it is over the water, and so does each place
of the route (`0x0c`, the third byte), with flag 1 of `0x02` if any is.

A guard (kind 11) or one on patrol (25) keeps to its feet: their rows
at `0x5a7dca` have flag `0x40000`, which sets flag 8 of `0x10` as the
order begins and again every eighth turn of its age (`0x432eee`,
`0x4326b0`), and going into another state clears it. With it one takes
no vehicle on the way, neither a balloon nor a boat.

One in a vehicle (`0x9f`, without flag `0x2000000` of `0x10`) may go
over from the water onto the land and back (`0x9557c5`). Anyone else may
too in a tribe with flag `0x20` at `0x93d` (a computer player's), without
flag 8 of `0x10` or `0x2000` of `0x14` (`0x4ea970`; the second is set
on those a computer player's attack picks, or unloads from its
vehicles, with the first bit of its byte at `0x31`, and taken off as
they are let go of the task, `0x4f2440`); not in a vehicle,
it finds no way to a cell of the open sea. (`0x4ea970` also has such a
one on foot going further than `0x64` (squared half cells, `0x450590`)
first look for a way to the nearest vehicle it may get into within
`0x800` (`0x466920`), and, finding no way, to one from `0x800` to
`0x2800`: a route to a vehicle, flag 2, to the vehicle's quarter.
`0x466920` takes the nearest vehicle by the square of the distance
(`0x450450`) from the middle of the start's cell, not full, at rest,
without flag `0x1_0000`, empty or driven by one of the tribe, and for
a computer player not held for a task (`0xa2`). A red brave sent from
`0x8100`, `0xf300` towards `0x8000`, `0xbe00` with an empty red boat at
`0x8100`, `0xf94e`, at rest, walked over the land all the same: a boat
is at rest (`0x465650`) only in a cell along the shore (kinds `0x3c` of
`0x5aa328`), and the search to it, made with `a5` 0 so that one on foot
may not go over, steps only onto quarters of cells land all over, so it
never reaches one. A balloon (bit 1 of byte `0x0d` of its model's row at
`0x5a7940`) is at rest on land too (kinds `0x3d`), so it is balloons
this finds: `balloon-near` has a red brave a cell from a red balloon
sent to the blue island, who on turn 65 is the balloon's (`0x9f`, its
count getting in 1) and is flown over. Following a route with flag 2
(`0x4eadc0`), at its last place and within `0x240` of it along each
axis, one gets into the balloon in that cell (`0x4664c0`: the first
vehicle there that is a balloon, which it may get into as above;
`0x4663c0` looks for a boat likewise for other ends), else asks the
way again; getting in, it gives up the route and steers for where it
is going. Here he is near enough at once, and gets in on the turn the
route is made. All this is ported (`balloon-near`), as is crossing by
a boat on the way (`boat-across`) and walking past one off it
(`boat-passed`).)
Nor is looking once more without going over, by the way round it was
shut in, for one on foot that carried a boat and was shut in.) A step
(`0x422020`), after the map of ground:

* On the land, into a cell land all over, it goes on; into one along
  the shore, when it may go over, it goes over if there is a boat there
  to get into (`0x4663c0`: the first vehicle in the cell not a balloon,
  without flag `0x10000`, not full, at rest (`0x465650`), empty or
  driven by one of the same tribe; for a computer player, not with
  `0xa2`) other than the one it carries, which it carries from then on;
  anything else stops it.
* Over the water, into a cell land all over, it goes over when it may
  and the vehicle it carries may be in the cell it is leaving
  (`0x464f90`); into the open sea, or a cell along the shore with no
  more than two corners near land, it goes on if no other vehicle is in
  that cell (`0x465510`); anything else stops it.
* What a cell comes to is kept with the one stepping (`0x64f4a0` for
  the search, one more for each tracer), and holds for the next step
  into that cell, until it goes over.

It may go over (`0x6513d7`) on the land always, over the water only once
the count at `0x9557c6` is 0, which goes down by one each time the search
goes straight on again after a tracer. Going over, the spot it leaves
and the one it steps to are both corners, the second over the other;
straight on, the search carries on along its line; a tracer is done. A
tracer that finds it may go over to its side, over the water, by a cell
beside the place where its vehicle may be (below), notes its spot and
is done; otherwise, on the land, it carries no vehicle from then on. The
search carries the vehicle of the tracer that was done.

**Ending beside the land.** Over the water, with the place on land: a
spot where a step is stopped ends the way if its cell is one of the
eight round the place's (`0x651370`, set up by `0x420f80`) and the
vehicle it carries may be in it; the place is the last corner. Over the
water a way also ends within a quarter of the place, on both axes.

**How it tries.** For one in a vehicle, going to a place over the
water, each way round the map is tried with the count at `0xff`, so
that it goes onto the land only where it ends, then at 0; otherwise at
0 only. A try that ends with the tracers meeting head on tries no more
counts that way round. Of two corners at the same place the second is
kept, and in straightening, a corner is only gone to straight from one
over the same, with no going over (`0x421cb0`). The place put in the
middle of a long stretch is over what the end of it is over.

**Left out** (`0x421960`). For one whose order's kind has flag `0x40`
at 7 of its row at `0x5a7dc4` (kinds 3 and 22, walking), with two or
more places, the last of them the place: if it is on land and the one
before is over the water, within two quarters of it on both axes, it is
left out; or with three or more, if the last two are on land and the
one before them is over the water, within two quarters of the last,
both are. Either way flag `0x4000000` of `0x10` is set.

**Measuring.** With the byte at `0x9557aa` set, the search makes no
route but says how long the way it found is (`0x422df0`): the steps
along x and z, from quarter to quarter, of the straight lines between
the corners of the straightened way, in the `i32` at `0x9557a4`. The
searches for wood use it (see "Finding wood"). It counts among the
tribe's searches like any other.

### Walking a route

At the end of every step of the mover (`0x4eadc0`), a person on a route
who has not lost its footing and is within `0xe0` of its route's place
on both axes goes on: `0x67` counts up, `0x53` is the next place, and it
steers by that, whatever it steered by before. After the last place the
route is given up, `0x53` becomes where the person is going, and it
steers by that. A route with no places has the middle of the cell it
starts in for its only place.

But if the last place is not in the cell the person is going to, the
route was cut short, and the person keeps it and sets flag `0x80000000`.
At the start of its next turn, before the mover, the flag is cleared
and, unless the person steers by a direction, it is sent to where it is
going all over again (`0x4e9d80`): a new search from where it stands.
One still short of the place it is making for looks ahead every 16
turns of its age (`0x4ebab0`). On a route partly over water it looks
for a boat (`0x4663c0`) in the first place over the water it has yet to
leave; on a route to a vehicle (flag 2), in its last place. With none
it sets flag `0x80000000` too. The search never finds a balloon, so one
walking to a balloon asks the way every 16 turns.

The same flag is set by the mover when a walk is blocked (see "One
step"), so that one who had to go round something gets a fresh route
from where that left it.

On foot, with the place it is at over the water, or the next one (it
then makes for that one), it must come within `0x240`; there it gets
into the boat in that cell (`0x4664c0`: as a search's `0x4663c0`, and
for a computer player not one held to a task) at its first free seat
(`0x4657d0`) and goes on to the place after, or after the last gives
up the route as on the land; with no boat to get into, or no seat, it
asks the way again (flag `0x80000000`). (A route made to a boat, flag 2
at `0x02`, whose last place is the boat's: not ported.)

### One for whom no way was found

A search that finds none, or is not made because it is remembered,
sets flag `0x10000000` of `0x10` (bit `0x10` of `0x13`). On its next
turn under orders (`0x432590`), with its order not cancelled, the
person stops trying: it is to rest as with the order cancelled (by
the order's kind: a builder where it was to; others where they stand,
or by the yard of the building there), keeps its order, and unless
past saving
goes into state 33 (`0x4d9580`): speed and `0x70` 0, its route given
up (`0x4ea460`); for the person playing, in the game's first turns, a
sound and a message.

State 33 (`0x4d9650`), `sim::stuck`: every eighth turn (`0x2e & 7`) it
grows hungrier, `0x70` up by 7, and once that is `0x360` or more
(`0x160` for a person's tribe, `0x20` with bit `0x40` of the tribe's
`0x941`) it loses `0x38` of its life instead. By stage (`0x2d`):

* 0: where it stands is no place to stand (the map of where one may
  walk; by the height there for a model of movement with flag 8 at
  `0x5a7ba8`): it has lost its footing (flag `0x80000` of `0x0c`), in
  its default state. Among a building's cells (`0x40a3f0`): going round
  (`0x800`, `0x20000000`, `0x61` 0), in its default state. Else 1.
* 1: `0xaa` 0 and `0xa8` 4 to begin with; while `0xaa` is above 0 it
  counts down; then `0xa8` does: at 0, stage 2; else `0xaa` 8 and it
  looks again for a way from where it stands to where it is going
  (`0x4ea920` with `0xa8`, how long one afloat waits to go onto the
  land), its asking again cleared. Found, it takes the route
  (`0x4ea460`, `0x4ec680` forgetting the search that found none between
  its cells, `0x4ea400`) and goes into its default state.
* 2: `0xaa` 0 and `0xa8` 1 to begin with; with its aim a direction
  (`0x80` of `0x0c`), or of a tribe without bit `0x20` of `0x93d` (a
  computer player's has it; a person's as the game's options say, not
  kept), at once stage 3. Else `0xaa` counts down, and at 0 or less it
  looks again with `0xa8`; found, as in 1; else `0xaa` 8, `0xa8` up,
  and at 9, stage 3.
* 3: every 128 turns (`0x2e & 0x7f`) it looks again with 0; found, as
  in 1.

The route so found is marked (bit 2 of its byte at `0x02`,
`0x4ea400`). Sending one whose own route has the mark (`0x4ea550`)
keeps to it, wherever it leads, and takes the mark off; nobody else
shares a marked route. So one stuck who finds a way to a balloon walks
it, though the order it takes up again keeps it to its feet.

A computer player's in state 33 at stage 3, or 2 with `0xa8` 5 or
more, is done (`0x4f39f0`).

Going into any state clears bits 5, 6, 7, 9 and 11 of `0x76`
(`0x4d282a`). Bit 6 says a preacher has someone listening to him: one
who stops preaching is not still heard when he preaches again
(`l3-preachers`).

Going into state 10 with an order (`0x432260`) clears the flag and
`0xaa` before the order is begun; if beginning it (whose search may
find no way) sets the flag again, unless past saving, it goes on into
state 33 at once. So one in state 33 sent back to its default state
looks afresh for a way.

### What is not ported

Buildings: their cells stop the search unless the searcher may go
into them (see "One step"), a search from inside one starts
at its door, and nothing is searched between two cells of the same
building. (In `pop-sim` the cells of the buildings a level comes with
stop it too, marked as they set their ground before the first turn:
`l1-round-hut` walks round one. A search from inside one is ported as
from its yard, and `out-of-hut` sends a brave out of a hut the same as
the original.) Boats, and with them everything about water in a route. The
check every sixteenth turn
that a route is still good (`0x4ebab0`), which only ever fails for
routes over water.

## Walking in a group

People of one kind and tribe who walk the same way under orders form a
group: a thing of its own (type 10, model 1) that nobody sees, which
goes ahead in a straight line while each of its people keeps to a place
of its own about it. `scenarios/walk-together.jsonl` has six braves
cross the map as one, and `scenarios/round-stone.jsonl` one brave
walking alone; every turn of both comes out the same.

**What a person keeps.** In the byte at `0x76`, bit `0x08` says its
order is one to walk in groups for, set when the order is begun from the
flags of the order's kind, and bit `0x20` that it is in a group. The
byte at `0xab` counts down to when it next looks for company: 8 when an
order is begun, 24 after each look and when a group lets it go. Going
into a state clears the bit for being in a group, which the group finds
out on its own turn, and turning at once with it. Taking a person's
order away (`0x4364d0`) takes it out of its group, with a draw for a
speed of its own.

**Looking for company** (`0x5018c0`) is done every turn of state 10,
after the order's own work and before the order is ended if it is done,
by a person whose order is walked in groups and who is in no group.
While the count at `0xab` is not 0 it only goes down. After that, if
the person has a speed, is not going round something and has walked 24
turns unhindered, the count is set to 24 and it looks:

1. *For a group to join* (`0x501ab0`). The tribe's groups are gone
   through in the order of the tribe's list for the first that is of its
   kind, within `0x837` of it on both axes, heading within `0x70` of the
   person's own heading, with one of its first eleven places free, and
   that place no further from where the group is going than the person
   is from the next point of its own route (by the squares of the two
   distances, which may differ by `0x40`). The person takes the place.
2. *Else for others to walk with* (`0x501c00`). Rings 0 to 3 round its
   cell are gone through for people of its tribe and kind in state 10,
   with an order that is walked in groups, in no group, whose way to
   the next point of their route is within `0x70` of the seeker's way to
   its own. The seeker is one of them. The one nearest its next point
   leads (in whole units, the first found if two are as near). Two must
   be found, but the cells that come twice (see "Rings of cells") have
   the seeker counted twice, so one alone is enough. A group is made
   where the leader is, at its height and for its tribe. It is going to
   the leader's next point, and the way there from where it is made is
   its heading for good. Its speed is the kind's pace and a sixteenth
   more. One draw `r` gives the count to reshaping, `(r & 0x1f) + 0x20`.
   The leader takes place 0, and the others found the next places in
   the order they were found, while one of the first eleven is free.

Whoever takes a place gets the bit, turns at once from then on, and has
half the group's speed until the group's next turn sets it.

**The group** (set up at `0x500a30`) is in state 1 and lies in no cell.
Making it does not count up the things made of its type. It goes to the
head of its tribe's list of groups (`0x88d` of the tribe's record,
linked through the pointer at 8 of each thing).

| Offset | What |
| --- | --- |
| `0x2d` | The model of its people |
| `0x3b` | 1 while drawn up as an arrowhead |
| `0x57` | Where it was going when it was made (x, z) |
| `0x5d` | The heading |
| `0x5f` | The speed |
| `0x61` | Turns until it may next change its shape |
| `0x66` | Turns left as an arrowhead |
| `0x68`, `0x69` | How many are in it; the first place that is free |
| `0x6a` | Its people's slots, by place: twelve of them |
| `0x82` | The twelve places, x and z from where the group is, a signed byte each, in steps of 16 units |

**The places** (`0x501700`). In rows: four rows of three, each 18 steps
behind the one before, and in a row the middle one first, then 18 steps
to the left of it (the heading less `0x200`), then 18 to the right. As
an arrowhead: one at the front, then pairs each 8 steps further back
and further out than the last, to 24, and the other five in a line
across, 24 steps back. A step along a heading is the sine and cosine
times the distance, shifted down 16 bits.

**A group's turn** (`0x501000`) comes before the things take theirs,
tribe by tribe in the order of the tribe's list:

1. Its people are gone through by place. One stays only if it is still
   there and has the bit, is not held up (going round something, or
   having lost its footing), has the next point of its route `0x238` or
   more away on one axis, has the way to that point within `0x71` of
   the group's heading, and is within `0x800` of its place. Anyone else
   is let go: its count at `0xab` is 24, it is out of the group with a
   draw for a new speed if it still had the bit, and it steers by the
   next point of its route again.
2. With fewer than two left, they are let go the same way and the group
   is removed.
3. If somebody was held up, the count to reshaping is made `0x28` if it
   was less. If turns as an arrowhead are left they count down, and at
   0 the group is in rows again with a draw `r` for the count to
   reshaping, `(r & 7) + 0x18`. If that count is not 0 it counts down,
   and at 0 there is a draw: one time in eight (`r & 7` being 2) the
   group draws up as an arrowhead for 64 turns.
4. If someone was let go, each column of places (every third) closes up
   to the front. If place 0 is then empty, whoever has place 1, or else
   place 2, takes it, and that column closes up again. Everyone is sent
   to the place it now has.
5. The one in place 0 leads. The group goes on only while it is within
   `0x47` of the leader on both axes. Each of its people that is `0x48`
   or more from its place on an axis is given one and a half times the
   kind's pace for a speed; the others the group's speed if the group
   goes on, else 0. Going on, the group moves by the leader's speed
   along its heading, and everyone is sent to its place as it then is.

A place on the map is where the group is plus the place's steps times
16. A person in a group steers by its place, and `0x53` keeps the next
point of its own route.

**The tribes' lists.** At the end of every turn (`0x4ecac0`) the lists
each tribe keeps of its things are made anew from the list of things in
use, newest first, each thing going to the head of its list. So a
tribe's people and its groups are listed oldest first, and a group made
during a turn stands before the others until the turn ends. Removing a
thing does not take it out of these lists; whatever goes through one
passes over what is gone. The tribe's buildings (`0x885`) are listed so
too, oldest first: on level 5 red's buildings made later stand after
those the level began with.

**One alone.** So a person walking alone forms a group of itself every
24 turns of walking unhindered: it gets half the group's speed and
turns at once. On the next turn the group finds it has only the one,
lets it go, which draws it a new speed, and is removed, having taken a
slot of the table for a turn.

## People

A person is always in a state (the byte at `0x2c`), and the state has a
stage (`0x2d`). Flag `0x40000000` at `0x0c` says the stage has just begun
and has yet to set itself up, which it does on the person's next turn in
it. The `i16` at `0x70` counts down whatever the stage is timing, and
`0x72` holds the slot of the thing the state is about. `0x7d` is the
state before this one. `0x89` holds the slot of a thing the person is at
work on.

A table at `0x5a6f79` has five bytes of flags for each state. `0x200`:
going into the state does not draw a new speed (states 10, 22 and 40).
`0x10`: going into it keeps the thing at work on (states 11, 12, 14 and
25); every other state forgets it.
The people table at `0x5a7064` (50 bytes a model) has the state a model
is in by default at 0 (8 for a wild man, 10 for the followers, 28 for the
angel of death) and the state it rests in when its orders are done at 1
(17 for the followers).

In a turn (`0x4d32b0`), after the mover, the state's code runs and may
name a state to go into. Going into a state (`0x4d2740`):

* The flags for holding the shown angle, slowing to a stop, turning at
  once and showing the back are cleared.
* Unless the state keeps the speed, a new one is drawn.
* The stage is 0 and just begun, the countdown 0, and the count of
  turns stood at ease (`0x87`) 0. The thing at work on is forgotten,
  but for the few states that keep it.
* A person that has a spot in a cell (see "Followers") gives it up if
  the state's row has flag 4 (`0x4d47d0`: states 2, 3, 4, 7, 10, 13,
  18, 20, 23, 24, 25, 26, 27, 29, 43 and 44), and those it shared the
  cell with close up, except when it goes into state 10 with no order
  in its queue.
* Then what the state itself wants, below.

**Life.** A person's life is the `i16` at `0x6e`, and the most it can
have at `0x6c`. A person is made (`0x4d5920`) with its kind's life, the
`u32` at `0x0c` of its row in the people table, which the balance file
sets (`LIFE_BRAVE`, `LIFE_WARR`, `LIFE_PREACH`, `LIFE_SPY`,
`LIFE_SWARR`, `LIFE_SHAMEN`, `LIFE_AOD`; 1000, 1800, 1100, 600, 700,
2000 and 10000 as the game comes). For the followers and the shaman,
whose rows have flag 8 at `0x2c`, a draw makes it a quarter of that,
less one at most, more than three quarters of it, and that is also the
most; for a wild man and the angel of death the most is 0. (On one
setting of `0x89c6dd`, 12, the life is one less; not ported.)

Some code changes the state of the person itself, or of another, in the
middle of a turn the same way. A person with flag `0x100000` (in the
middle of dying, it seems) is never put in another state.

`pop-oracle turns` plays each person's turn on its own from a recording
with the seed it began from, so every draw below is checked, as is the
number of draws.

**Jolts.** Two flags at `0x0c` say something has just happened to a
person: 4, the ground round it changed, and `0x2000`, it was thrown.
Both are cleared at the end of the person's own turn, so they are seen
by one turn of its state at most, and only if what set them came earlier
in the turn order or after the person's turn the turn before. The first
thing in a person's turn (`0x4eefd0`), before the mover, is that one
with either flag, or that has lost its footing (`0x80000`), forgets what
it knew of going round things and is to work out its heading again. States
that look at them: 1, 15, 16 and 34 end at once (back to the default
state); 17 looks again whether its resting place can still be stood on;
19 does nothing that turn, and ends if the person is more than `0x238`
from where it was going on either axis.

**States anyone can be in.** State 1 stands for 50 to 99 turns (a draw
on going in) and then goes to the default state. State 4 walks in a
drawn direction, a new one every 32 to 95 turns, for good; it has not
been seen used. State 34 is staring at the thing in `0x72`, as wild men
do below. State 35 is stopping to look up when a building is laid out
nearby (see "Laying one out"): going in, it stands (speed 0), counts
24 turns at `0x70` and turns there and then (`0x4eee50`) to the place
`0x4000` behind what the player at this machine (`0x89c6f0`, not the
person's own) looks at; after 24 turns it goes to its default state.
Jolts do not end it.

### A person removed

A person is removed (`0x4ef180`, which for a person is `0x4d4b50`) once
it has given up its route (`0x4ea460`: one walker fewer on it), come
out of a building it is in (bit `0x80` of `0x0e`, `0x407490`), and,
for a kind with bit 2 of its row at `0x5a7090`, let go of its orders
(`0x436ca0`, see "Guarding"). For any but a wild man its tribe counts
one fewer of its kind; dying of bit 8 of `0x11` it leaves a light; it
leaves the line of a building it was coming to (`0x85`, `0x409bb0`); an
angel's figure goes with it, and a shaman is forgotten by her tribe
(`0x89da65`). Ported: the route, the orders and the count, which a hut
making braves sees at once (blue's 601 in `atlantis-rise`, turn 383, as
a drowned brave goes).

### Wild men

A wild man has two waits, bytes at `0x7b` and `0x7c`, until he next goes
to a tree and to the water. A wait is set to a least value (32 and 29,
half of the people table's bytes 3 and 4) plus a draw modulo the same.
Both are set when he is made. They count down by one every fourth turn of
state 8 and at no other time.

**State 8, roaming.** First the waits count down. Every sixteenth turn,
if the wait for a tree is over, he looks for the nearest tree or bush
(`0x4d48e0`; scenery with flag 1 in its model's row at `0x5a79c4`,
models 1 to 8): through the rings of cells out to 12 away, each ring
begun at the cell in the direction he is heading
(`cells x heading / 2048` into the ring), and through each cell's things
from the last to come. Only cells that scenery fills (cell flag 2, set
by the scenery whose row has flag `0x80000`: the trees, but not the
plants) are looked in, so a plant is found only where a tree stands
too. (The flag is set again from the cell's scenery, `0x44fad0`, only
as the level is set up, as a tree (`0x4a67d0`) or a fire (`0x4a6b20`)
is made, and as scenery goes (`0x4a6e20`). The stones of a site, made
in play, so leave their cells without it: in `cast-angel-long` the
angel, pulling up on turn 761, finds room ahead over one. A stone in
whose cell a fire is later made does fill it from then: in `test-hunt`
a melee finds no room in one on turn 901.) The first
found sends him to state 5 with it as
the target. Otherwise, if the wait for water is over, he looks the same
way for the nearest shore cell that is shallows and has places to stand;
one draw picks which of its two, and he goes to state 6 with that as the
place to walk to. A search draws nothing unless it finds, and one that
finds nothing is made again sixteen turns later.

Else, by stage:

* *Stage 0, walking.* Something may catch his eye (below). On beginning:
  a draw for the countdown (32 to 63), a draw for the speed, a draw for
  the direction to face, in which he then walks. When the countdown is
  below zero, stage 1.
* *Stage 1, standing.* Something may catch his eye. On beginning: speed
  0 and a draw for the countdown (64 to 127). Every 32nd turn a draw for
  a new direction to face. When the countdown is below zero, stage 0.
* Stage 2 exists (setting the waits anew) but nothing has been seen to
  put him in it.
* *Stage 3, at sea*, as Convert puts him (`0x4d60d0`). On beginning the
  countdown is `0x40`. His waits for a tree and for water are held at
  16. As he begins and every fourth turn, in a cell that `0x518200`
  gives 4 (not land all over) the countdown is `0x40` again and he heads
  for land: the way (`0x465580`) is that from the water to the land of
  the cell's kind as it was last set up (`(byte 1 of its row at
  `0x5aa328` + 4) & 7` eighths), or 0 where it has none; his route is
  given up (`0x4ea460`), his heading, aim and angle are that way, a speed
  is drawn (`0x4d6660`) and he is shown walking. Anywhere else he stands
  (speed 0, shown standing). When the countdown is below zero, stage 0.

A level starts with every wild man in stage 1, just begun.

**Something catching his eye** (`0x4d66e0`), every fourth turn of stages
0 and 1 and of states 5 and 6. Two draws pick a cell: his own or one of
the eight round it (each draw modulo 3, less 1, along x and along z). Its
things are gone through from the last to come. A stone head or a balloon
does it at once. Any other person is given one draw: under 24 of 128 and
that person does it, else the search is over. So only one person is ever
tried. He goes to state 34 with what he saw as the target, and if that is
another wild man, that one goes to state 34 with him as the target.

**State 34, staring.** On going in: speed 0, a draw for the countdown
(100 to 199). Every turn he turns to face the target. Back to state 8
when the countdown is used up or the target is gone.

**State 5, to a tree.** On going in the countdown is 128. Something may
catch his eye. Every eighth turn he heads for where the tree is, and
until the first of those goes on as he was going. Within 120 units of it
on both axes he draws his wait for a tree anew and goes to state 15.
State 8 if the tree is gone or the countdown used up.

**State 15, at the tree.** On going in: speed 0, a draw for the countdown
(50 to 99), and the tree takes a blow that costs it 1 of its wood
(`0x4a79f0`; see "Trees"). Then state
8. With the tree gone, every turn he looks in his cell for a person,
not a wild man, carrying wood (`0x4d6be0`): the first, he goes to state
34 with that one as the target. With none the target is forgotten and
the countdown runs on.

**State 6, to the water.** On going in the countdown is 128. Something
may catch his eye. Within 58 units of the place on both axes he draws
his wait for water anew and goes to state 16. State 8 if the countdown is
used up or the cell he is going to is no longer shore.

**State 16, in the water.** On going in: speed 0, a draw for the
countdown (50 to 99), and he is turned at once the way the shore cell he
stands in has the water. The stage is used as a count from 25 down to
the next splash; at 0 a draw sets it to 8 to 19. State 8 when the
countdown is used up.

None of the code that picks animations draws, and sounds draw from a
generator of their own at `0x89bc72`. A few things of the game draw from
it too (how long a worshipper rests, below "The order to worship"; some
effects). As the game is heard and drawn it goes on by some 40 draws a
turn, so it cannot be followed: recordings keep it as each thing takes
its turn (the third number of each of `turns_taken`), and `pop-oracle
turns` and `play` give it to `pop-sim` (`World::sound_seeds`) as they
do where the players look.

### Followers

A tribe's people are in state 10 by default, which is doing what their
orders say. Ported so far are that state for an order to walk, and the
two states of having nothing to do. All 1900 or so turns of braves on
`scenarios/walk.jsonl` come out the same, seeds included. What a level
starts them with is under "Loading a level".

**State 10, under orders** (`0x432590`; going in, `0x432260`). Going in
with no order does nothing and draws nothing. With one, the speed is
drawn and the order begun: for a walk, slowing to a stop is set and the
route is asked for. In the state, with no order left the person goes to
the state it rests in, 17, with the middle of the cell it is in as its
resting place (`0x402e70`), or of the yard's cell if a building stands
in its cell (`0x4044b0`), and its spot forgotten. A walk (`0x4336c0`) is looked at every fourth
turn; when the person is near enough to the place (see "Orders") it is
done. Then, done or not, a person whose order is walked in groups looks
for company (see "Walking in a group"). With an order done, the resting place (`0x68`, a position) becomes
the middle of a cell, the one the person is in or the one the order was
for by the kind of order (unless the kind has flag `0x100`, as building
does), and its spot (below) is forgotten. Where it is the order's
(flag `0x20` of the kind: walks, making a site, fights and guarding),
and a building stands on that cell, it is the yard's instead
(`0x432520`). The order is let go
(`0x4364d0`) and the next in the queue looked for (`0x4366b0`): the
first place after the one it was at, going round, that holds an order
not cancelled (bit 1 of its flags; one that is is let go too). With one,
it is at that place, begins it there and then as on going into the
state (`0x432df0`: it forgets what it knew of going round things, the
stage is 0 and just begun, and so on; but `0xaa` is kept, which going
into the state, `0x432260`, clears) and draws a speed (`0x4d4f40`),
and it stays in state 10. An order of a kind with bit `0x80` at 7 of
its row (patrolling, kind 25) is not let go: from the place after it,
going round to it last, the first order of the same kind not cancelled
is taken up (cancelled ones on the way are let go); with none, every
order is let go, it is at place 0, and it rests. With none, two more
searches are made. One who came out of a vehicle
(`0xa1`) is sent back into it (`0x43d2f0`; not ported). Then, if it
was sent to fight before its queue, the half cell it stood in then,
plus one, is at `0x83` (`0x43d0e0`): where a building of its tribe's
has taken that cell (`0x8a03ec`), and it is not inside that one, it is
given by the game (flag `0x20`) an order to go into it (kind 8) if the
cell is built on and the building finished, else to build it (kind
6), if the kind's row lets its model take it (the mask at `0x5a7dc4`;
a ghost by bit 4 at 9 of the row): anyone but a wild man or the angel
of death goes in, and a brave builds. It is at place 0 and begins it
as above. `0x83` is cleared either way, and so is flag `0x2000000` of
`0x14`. With nothing, every order is let go, it is at place 0, and it
goes to 17.

Checked with `pop-oracle turns` on `build-two`, two small huts laid out
one after the other: everyone goes on to the second once the first's
shape is gone, and all 1000 turns come out the same (in `play` too,
until the first hut's smoke).

**State 17, to the resting place** (going in, `0x4d6f90`). After the
draw for the speed, the cells round the resting place's are gone
through ring by ring (rings 0 to 31, always from the same cell of a
ring) for the first that can be rested in (`0x518200`): all four
corners near land, none of its four quarters too steep (the place is
rounded down to the cell's first quarter, `& 0xfefe`), and no building (flag `0x200` of the cell itself; the
steepness is the ground's, whatever stands on it). Its middle is the new resting place and the person is
sent there. If it is already in that cell it goes to state 19 in the
same breath, which draws a second speed. In the state it goes to 19 on
coming into the cell, once it is not fidgeting (`0x7e` 0, `0x4d3dd0`
skipped otherwise; in `fight-fire` a brave that fidgeted as its order
ended walks on into the middle of the cell). Jolted, or every 16th turn while it is going
round something, it looks whether the resting place can still be rested
in, and if not gets flag `0x10`, which has the housekeeping at the start
of its next turn put it in its default state again.

A model with bit `0x400` in the flags at `0x2c` of its row in the people
table, which is the shaman alone, does not look for a cell if it is
within `0x237` of its resting place on both axes and the cell it is in
can be rested in: its speed is set to 0 and where it stands becomes its
resting place. It goes on to state 19 if it is in the cell it was last
sent to.

A preacher (model 4) does not go on to state 19: once sent, he is given
an order to preach (kind `0x11`; in a building, `0x1f`, not ported) at
his resting place, as his only order (`0x436ca0`, `0x436d00`), kept to
it (bit 1 of `0x14`) unless held for a task (`0xaf`), and goes to his
default state, 10, where the order begins. See "The order to preach".

**State 19, at ease** (`0x4d73e0`; going in, `0x4d7330`). Going in marks
the person as having a spot (bit 0 of `0x76`) and gives up its route
(`0x4ea460`; on level 8 red's shaman, sent to a place in the quarter she
is in, so walks no route on). A shaman (the same bit
`0x400`) takes none, though: she goes in at stage 8 with speed 0 and
stays in it, where she stands. She is not counted among those sharing a
cell, and has no spot to give up when she leaves the state. Everyone
else at ease in a
cell stands on a spot of their own. The byte at `0x82` has which of the
cell's spots in its low half and how many share the cell in its high
half; `0x80` has the cell. The spots lie on a circle round the middle of
the cell, evenly spaced from straight along z, and the circle is wider
the more share it: radius 0 for one (the middle itself), then 80, 100,
120, 130, 140 for two to six. (A table made at start-up, `0x42c210`.
The turn from one spot to the next is the full turn divided by how many
there are, rounded down, so the last spots fall a little short.) A person that does not know how many they
are (0 in the high half) uses the circle for six.

Every turn the count at `0x87` goes up. Then by stage:

* **0, choosing.** If it has a spot and that still holds (the cell can
  be stood about in, the spot is on land, and nobody else in the cell
  has the same one), stage 1. Otherwise it looks for one: the cells of
  rings 0 to 16 round the resting place, each ring from the cell in
  front of the person, for the first that can be stood about in (not a
  cell holding scenery, a building or a stone head, nor the yard of a
  shape, flag `0x4000`; all four corners
  near land; its corners no more than 384 apart in height; nobody there
  on order kind 24, and no boat). In it the spots are tried from the
  first: the spot, on the circle for six, must be on land, and those
  already in the cell are gone through until one has that spot. The
  first spot nobody has is taken, and the high half is 1 if nobody else
  was there and 0 if somebody was. With a spot found it goes to stage 3
  if it stands within `0x30` of it on both axes, else stage 1. With none
  it goes to state 1. All this is in the same turn as what follows.
* **1, setting out.** Stage 2; a draw for the speed; turning at once and
  slowing to a stop are set, and holding the shown angle if the spot is
  within `0xd8`; and it is sent to the spot.
* **2, walking.** If the spot no longer holds, stage 0. If it is within
  `0x30` of the spot, stage 3. On leaving the stage either way the
  shown angle is set to the heading and the three flags cleared.
* **3, arriving.** Stage 4 with 10 on the countdown; it is put exactly
  on the spot with speed 0. If it knows of two or more in the cell it
  is turned to face the middle. Goes on into 4 in the same turn.
* **4, settling.** At the end of the countdown, stage 5, and everyone
  with a spot in the cell is counted (`0x4d56f0`): if any of them had
  the number wrong, the spots are numbered through without gaps, all
  are told the number, and all get bit 1 of `0x76`, which sends them
  from any of stages 2 to 9 to stage 1 on a turn that is a multiple of
  four, to walk to where their spot now is. Before that count it puts
  down the wood it carries (see below).
* **5, standing.** Every 32nd turn two draws, both always made: 13 in
  32 that it goes to stage 6, and then 3 in 64 that it goes to stage 10
  instead.
* **6, turning to look.** Stage 7; a draw for the countdown, 4 to 31;
  it turns at once by `0x300`, to a smaller angle if the countdown is
  even and a greater if odd. Goes on into 7.
* **7, looking.** At the end of the countdown, stage 5, sent to the
  middle of its cell, which at speed 0 only turns it that way.
* **8** is where a shaman stands. It does nothing after its first turn.
* **9, watching the shaman.** With 32 on the countdown it turns to her
  every fourth turn. At the end, if she is within `0x937` on both axes
  the countdown starts again, else stage 5.
* **10, fidgeting**, plays a longer animation and ends with it, going
  back to stage 5. A brave always does; a warrior or a firewarrior only
  if it knows of nobody else in its cell; anyone else goes straight
  back. Its animation is set by its kind (`0x4d4040` with `0xa1`, `0xa2`
  or `0xa3`: animations 712, 728 and 720 at `0x33`, rows 14, 15 and 18
  of the table at `0x5a6af9` at `0x3a`). The countdown is the frames of
  the animation (`0x59df44`, 6 bytes an animation, the count at 1),
  times one more than the row's byte at 2, plus one (`0x4d7d88`). The
  animation it counts is not the person's but the one whose number is
  the word at `0x5a6adc`, 712, the brave's, whoever fidgets: 12 frames
  as the file has them (`0x42c504` follows each animation's frames by
  their next, from its first, until it comes round or reaches frame 0).
  So it comes to 13 for a brave and for a warrior, as `cast-volcano`
  shows, and 25 for a firewarrior (byte 2 of row 18 is 1), as
  `celebrate-fire` shows. `Rules::take_animations` reads them so.

In stages 2 to 7, every fourth turn, a person whose cell's spots were
numbered anew (bit 1 of `0x76`) goes to stage 1 to walk to where its
spot now is.

**Looking for something to do** (`0x4d9bd0`, at the end of the turn of
every person that belongs to a tribe). A person other than a shaman, in
state 1, 4, 13, 17, 18 or 19, with nothing at `0x9f` (not understood),
whose count at `0x87` has reached 256, looks for something to do; a spy
only in a computer player's tribe (`0xc1f` 1 in the tribe's record).

* With flag `0x40000` at `0x10` (set on one Convert has just made) it
  first clears the flag and looks for a place to walk back to
  (`0x4d9f00`): with any guard tower of its tribe finished (`0xb85`),
  the place by the nearest of its tribe's towers (model 4, from the
  list at `0xa4d`, the first of equals, finished or not; its yard,
  `0x4044b0`), otherwise the tribe's
  reincarnation site (`0x911`), either rounded down to a grid point.
  If that is 16 cells away or more (the squares of each way's whole
  cells, the short way round, `0x49c720`, at least `0x100`), it is
  given an order to walk there (`0x43b2a0`, which also leaves its
  group), and looks for nothing else this turn.
* A brave then looks for a building site to work on. It goes through
  the things in use (the list at `0x890324`, the newest first) for the
  first shape of its tribe with fewer workers (`0x9a`) than `0x16` of
  its model's row in the building table (4 for the small hut, 6 and 8
  for the medium and large, 9 for the tower, 14 for the temple and 12
  for the rest), whose building, if it has one, is still under way
  (state 1), and that is near enough: the distance in whole cells
  (`0x49c720`, each axis the shorter way round the map) no more than
  16, or 48 in a computer player's tribe. Found, it is given an order
  of kind 6 for it (`0x43b3c0`) as its player's build packet would:
  its orders are taken away and the new one goes first in its queue,
  flag `0x10` at `0x0c` set so that it turns to it at the start of its
  next turn. Bit 1 of `0x14` is set too, for what is not known.
* Then, in a computer player's tribe, anyone looks for a finished
  building of its tribe that people go into (flag `0x20` at `0x48` of
  its row), not a tower, with room (`0xa6` below `0x20` of its row),
  within 16 cells, the first in the tribe's list of buildings, and is
  given an order to go into it (`0x43b180`, kind 8) the same way, kept
  to it (bit 1 of `0x14`). In level 3 a brave of the computer's goes
  into a hut so at turn 1749.

Finding nothing, the count is put back to 128, so it looks again 128
turns on. The workers a shape counts are only those that have taken up
its order, so braves that look in the same turn all join it whatever
its count.

Checked with `pop-oracle turns` and `play` on `build-joined`: one brave
lays out a small hut, and the other five, standing idle at the site
eight cells off, join it on turn 258; everything comes out the same on
all 700 turns.

**The shaman is watched.** Every eighth turn of hers (`0x4e0270`, after
her step and before her state), the nine cells round hers are gone
through, from the one at -x, +z round by +x with her own last, for the
first person of her tribe in state 19 at stage 5, 7 or 8. That one is
put in stage 9, just begun, facing her.

Not ported: the search for a route.

## Fighting

### Watching for enemies

At the end of its turn, after its state's code (`0x4d32b0`), a person
of a tribe watches for enemies (`0x4d4690`). It does so on the turns
whose age (`0x2e`) has none of the bits of `0x2b` of its row in the
people table: every fourth turn, every other for a preacher. (Flag
`0x800` of `0x14` asks for it; it is set on those turns and cleared as
it is looked at. Leaving state 10, 23, 25, 36 or 43 for another sets it
too, bit 1 at `0x5a6f7a` of the state's row, `0x4d27cb`: one whose
orders are done watches as it goes to rest. Going near the place of an
order, `0x4339ab`, and `0x56cdb0` set it as well; not ported.) It does
not watch:

* when its reach (below) is 0;
* in a state with flag `0x40` of its row at `0x5a6f79` (2, 3, 5, 6, 9,
  11, 14 to 16, 20, 22 to 29, 31, 36 to 42 and 44): fighting, dying,
  inside a vehicle and so on;
* under an order to fight already (kind 21, or 11), or one of kind 19
  or 21 at stage 1, or at stage 3 with `0xa8` 46 or 53 (`0x4d44e0`);
* off its feet or in the air (flags `0x80000` of `0x0c` and `0x400` of
  `0x10`);
* being trained (bit 4 of `0x76`): as one goes into a trainer or comes
  out (`0x407150`, `0x407490`), the trainer works out whether it trains
  (`0x408d20`) and sets or clears the bit on those of its tribe inside.
  Coming out (`0x4d80e0`) and going into state 14 clear it.

How far it looks (`0x51ff60`, in half cells) is `0x14` of its row
(5 for braves and warriors, 3 for preachers and the shaman, 11 for
firewarriors, 0 for spies), or under an order of a kind whose byte
before its row at `0x5a7dc4` is 2, `0x15` (1, 5 for firewarriors), and
for 3, that and 2. An order with flag `0x20`, which the game gives of
itself rather than the player, counts as none. (A firewarrior's reach
goes by its height too; not ported.) The reach is made even.

A brave, warrior or spy (or the angel of death) looks about
(`0x51e5e0`, with `0x51eab0`): a square of cells from `reach` half
cells before the half cell it is in along x and z, every other half
cell, `reach` and one more of them each way, a row along x after another
along z, for the first that holds an enemy. In a cell
not all sea every person is gone through (but one in a melee, at
`0x9d`, whose melee is seen in its place), then, if the person watching
is in a state with flag 8 of its row (at rest, as for looking up at a
building), whether a building of another tribe stands there. An enemy
person is one of another tribe, not a wild man, not inside a building,
with life left, in no state with flag `0x400` (3, 23, 24, 26, 27, 31,
37, 39 to 42 and 44). A preacher sees only preachers and shamans as
enemies, and nobody but a firewarrior sees the angel of death as one.
Nobody aboard a vehicle (`0x9f`) is seen. (Alliances, a spy's
disguise and a few flags not yet seen are not ported.) A melee (type
10, model 8) in a cell is seen as an enemy is, whoever is in it, over
the sea too: any one by a person at rest, else one that is not beset. Looking for buildings, the shape of an enemy's building laid out
on a cell where none stands (flag `0x400` of the cell, its tribe in the
low four bits of `0x0b`) counts as one if `0x4baab0` says so: for one of
a computer player's unless it is to be a guard tower (`0x9e` 4), for
anyone else's unless the one watching is inside a building.

Seeing one, it is given an order of kind 21 (`0x438730`) for its cell,
in half cells and even, and the reach twice over. A cell along the
shore (one whose kind has a flag of `0x3c`) is made the cell `0x200`
out to sea from its middle (`0x4ec630`), as for kind 21's flags
(`0xf03820`, without `0x10000`) any order is. The flags are
`0x20`, `0x10` if it looked for buildings, and 2 if a building is what
it saw. The order goes before its queue, at `0x9b` (`0x436d00` with
place -1), and it is to drop what it was doing (flag `0x10` of `0x0c`).
The half cell it is in, plus one, goes at `0x83` (unless flag
`0x2000000` of `0x14`, which `0x40c37e` sets; not ported); an order put
in the queue (`0x436d00` with a place) clears both. Then everyone in its
cell of the same model, tribe and state, without an order at `0x9b` and
carrying out the same kind of order (`0xa7`, 0 for none, as for one
given an order that it has not begun) is given the
same order the same way (`0x520480`).

In `pop-sim` too the order is kept before the queue, which is left as
it was: once it is done the queue is looked through from the place
after the one the person is at, that one last, so one sent into a hut
when it saw the enemy takes that up again (`l1-intruder`). Walks,
buildings and goings in are taken for the player's. Firewarriors and
the shaman watch in their own ways (`0x51e9a0`, and `0x51e7b0` for a
shaman under orders of kind 4, 19 or 28; see below).

The shaman watches only under one of those orders, and then only as
the preacher's first look below: for an enemy preacher or shaman, so
that she and those like her in her cell are told to fight about her
half cell. Her reach (1 under kind 19, made even: 0) keeps it to her
own cell; a preacher, seeing further, comes for her first. Of the
three kinds, 4 (follow a thing), 19 (go and fight about a cell, packet
`0x57` with the half cell as for a walk) and 28 (go for a thing), all
are ported.

**The order to follow a thing** (kind 4, packet `0x57` with the
thing's slot in the high half of the first argument, `0x433800`). As it
begins the thing is kept at `0x72`. With the thing gone it is done.
Newly at it, it walks (`0x4d4f40`) with 1 at `0x89` (and clears flag
`0x20_0000` of `0x0c`). Then on that turn and every fourth:

* The thing among a building's cells (`0x40a3f0` with 0): with 1 at
  `0x89`, 3 goes there and it is sent to the building's yard. Within
  `0x1b7` of where it is going along both axes it sets flag `0x800` of
  `0x14` and takes its watch there and then (`0x4d4690`); within
  `0x137`, it is done, resting where it stands.
* Otherwise, the thing's half cell (x and z bytes, each `& 0xfe`) not
  the one at `0x89`, that goes there and: `0x438` or more from it along
  either axis, on that first turn or every sixteenth it is sent to it
  (`0x4e9d80`); nearer, it heads straight for it (`0x4e9dd0`). The same
  half cell, on that first turn or every eighth it is sent to it.

**The order to follow the shaman** (kind 30, `0x43daa0`; flags
`0x400032`). As it begins (`0x432df0`) she is kept at `0x72` and the
tribe counts one more following her. With her gone, or in a vehicle
(`0x9f`), it is done. Newly at it, and then every fourth turn, it leaves
group walking (bit 8 of its `0x76`), sets the flag to find its way
(`0x2000000` of `0x0c`) and looks to where she is, or to the yard of the
building she is in. Newly at it, it draws a speed (`0x4d4f40`) and is
sent there (`0x4e9d80`). Later, within `0x337` of it along both axes the
flag is cleared; further, bit 8 is set, it is sent anew if where it is
going is `0x1b8` or more from it along either, and walks again if it had
stopped.

Taking such an order away (`0x4364d0`) counts one fewer, and with none
left a shaman on her way draws her speed again. Any change of the count
marks it to be taken anew (`0x91b`).

**The shaman's followers** (`0x4f0460`, after the things' turns; each
tribe with a shaman and some following). If the count is marked, the
people carrying out kind 30 are counted, each given its number at
`0xae`. The ring is about her, or the middle of the cell of the yard of
a building she is in, or, with her worshipping, before the head
(`0x4a8e70`). Stopping after walking (bits of her `0xb2`), she looks at
eight places 200 from there; with any not free to rest in (`0x518200`),
the ring is about the middle of the cell instead while she stays. The
ring's angle (`0x919`) gains `0x38` a turn while she stands or is in a
building. Then each follower in the nine cells about the place, a cell
at a time, is given the point 200 from it at the angle plus its number
times `0x800` over the count, as what it walks straight to, its route
given up (`0x4e9dd0`). Walking, she goes at seven eighths of the speed
of the slowest of those, and no less than 16. In an enemy's building,
those not preachers are given an order over their queue to fight about
her cell instead; out of it again, that order is taken away.

**The order to go for a thing** (kind 28, packet `0x57` with the
thing's slot in the high half of the first argument). As it begins
(case 8 of `0x432df0`, by the table at `0x43346a`), the person is to
rest in the middle (`0x405090`) of the thing's cell, or of the yard of
a building there (`0x4044b0`), with `0x82` cleared; a spy gone after is
found out (`0x4de7f0`, not ported). It is carried out by the routine of
the orders to fight (`0x51a2a0`), differing at stage 0:

* Newly at it, it makes for the thing (`0x51c110`), or for the yard of
  a building whose cells it stands among (`0x40a3f0` with 0), which
  sets flag `0x80000` of `0x10` (cleared otherwise; an order about a
  cell sets it too, making for a yard where buildings take every cell);
  with that flag whether it is there (`0x438af0`) goes by where it is
  going, otherwise by the thing. It is sent there and, not there yet,
  walks.
* Then, and every fourth turn, it keeps after the thing (`0x51bf10`):
  with the thing gone, or of no life left (`0x6e`), it is done. Every
  fourth turn, the thing among a building's cells, it is sent to the
  yard if not already going to that cell; otherwise, `0x438` or more
  from it along either axis, it is sent to it anew if where it is going
  is `0x438` or more from it too, and nearer, it heads straight for it
  (`0x4e9dd0`). The way not found (flag `0x10000000` of `0x10`): the
  thing in a vehicle, it is done; in the air or off the land, it goes on
  at stage `0xc` (not ported).
* There (within its reach, `0x51ff60`, of the thing, and a cell more),
  it chooses (`0x51c3c0`): a building, to beat at (stage 3); a person
  in a melee (`0x9d`, not of model 9), the melee (stage 1); else the
  person (stage 2). A preacher goes for none but preachers (unless flag
  `0x40` of the order). Nothing to choose, it is done.

It does not look about its own cell for others as one told to fight
does. An invisible person watches under it (`0x4d44e0`), and none of
the stage exceptions of kinds 19 and 21 hold for it.

She is shown as herself, not as a follower is (groups of `0x5a6d50`,
column 7): standing, being struck and being knocked back from `0x1a8`;
walking from `0x268`; a swing and a thrust from `0x1c8`, four frames;
a blow from `0x228`, five frames (as `shaman-attack` shows; the
frames in `VSTART-0.ANI` are not used).

A tribe's shaman (`0x89da65`, the tribe's `0x89d`) is the one the
level puts down, none once she is removed (`0x4d4cde`), and she again
when she comes back. Making one (`0x4d23d0` for model 7) sets it to
her, yet one made with packet `0x86` is not the tribe's on the next
turn, only for the rest of the turn she is made in (her people turning
to her then): what puts it back is not found, and in ours she never is
the tribe's. With none, ours takes the first shaman of the tribe.

A preacher preaching (state 10 or 33 under an order of kind 17, 31 or
32 not cancelled) whom someone listens to (bit `0x40` of `0x76`) does
not watch at all. Otherwise he watches his own way (`0x51e7b0`), with
the reach made even and the half cell he is in made even:

* He looks over the square as above (`0x51f030`) for an enemy
  preacher or shaman (in no fight and no vehicle, see above). If he
  kneels or preaches (`0x4df140`: preaching, past stage 1, standing
  still) and nobody listens to him, he notes as he goes the first of
  his own tribe in the square who listens (state 23) to someone.
* Seeing an enemy, he and those like him in his cell are given the
  order to fight about his own half cell (`0x520480`, as above).
* Seeing none and not kneeling or preaching, he looks again with reach
  2 for one to preach to: a follower of another tribe, not a preacher
  nor the shaman, in no fight and not listening already. Finding one,
  he is given an order of kind 32 (`0x438730`) for where he stands,
  before his queue: he preaches there.
* Seeing none, but having noted a listener, he is given the order to
  fight about the half cell of the preacher that one listens to.

### A spy's disguise

A spy keeps its disguise at `0xb2` (which other kinds use for other
things): the tribe it is disguised as in the top two bits, and the
turns until it has it on in the low six. Made (`0x4d23d0`), a spy is
disguised as its own tribe, with none to wait (and flag `0x20` of
`0x10`, not ported). Disguising itself (`0x4de760`, order kind 16, or a
computer player's attack) sets the tribe and `SPY_DISGUISE_DELAY`
(`0x5aa594`, 63 built in) turns, held to 0 to 63; every turn of the
spy's (`0x4d32b0`) takes one off while any are left. Until they are
gone it looks like one of its own (`0x4de7b0`), and after like one of
the tribe; `0x4de7f0` puts it back to its own tribe.

One who looks like a tribe's own is passed over by that tribe: in the
watches for enemies of its people, towers and buildings (`0x51c4c0`,
`0x51ce50`, `0x51ee10`, `0x51f030`, `0x51f470`, `0x408ed0`, `0x40bd20`),
which also pass over any a disguised spy of their own looks like; by a
preacher drawing listeners (`0x43abf0`); by a computer player's shaman,
looking for enemies and counting crowds (`0x4d0860`, `0x4f45c0`,
`0x4f4680`); and in the search for enemies about a place (`0x4f5950`).
A computer player watching its land (`0x4f8e10`) that comes on one
passing for its own finds it out by chance (attribute `0x28` in 100),
or always once its `0x87` is over attribute `0x18`: it and the others
passing in the cells about are unmasked (`0x4f35b0`).

It is unmasked (`0x4de7f0`) as it begins a fight or joins a melee
(`0x518480`, `0x5184e0`), beats at a building or a prison (`0x51a2a0`),
is stung by a swarm (`0x510120`), is gone after by an order of kind 28
(`0x432df0`), by packet `0x4e` (not ported), and sabotaging (below).
`scenarios/spy-disguise.jsonl` matches on every turn.

### The order to sabotage

A spy under an order of kind 15 (`0x439d30`) sabotages a building. The
row's flags (`0x200001`) keep a place, the middle of the packet's half
cell (the packet names the building too, which the order does not
keep), and do not send the spy there as the order begins (flag
`0x200000`); it walks in no group, and done it rests where it stands, or
by the building it stands in. Every turn the building is whatever has
taken the cell of the place (`0x8a03ec`); with nothing there the order
is done. By stage (`0x2d`):

* 0, going: newly, a speed is drawn (`0x4d4f40`) and it is sent
  (`0x4e9d80`) to a spot by the building (`0x40a6b0`: in the first of
  its footprint's cells with flag `0x20`, by rows, else in its yard's
  cell; on the edge of that cell that faces the building's front, `0x20`
  in from it, by which quarter the front lies in from the cell's
  middle). Finding no way there (flag `0x10000000` of `0x10`, cleared)
  it is sent where one rests by the building instead (`0x4044b0`).
  Within `0xc` of where it goes on both axes, stage 1.
* 1, crouching: newly it stops (`0x4d4ee0`) with 10 on the count
  (`0x70`). Every turn the count goes down; while it is 1 or more, on
  that first turn and every fourth (`0x2e & 3` 0) it faces `0x155` to
  one side of the building's front (`0x404420`) or the other, by bit 4
  of `0x2e`, there and then; at 0, stage 2.
* 2, setting the charge: newly it faces the front (`0x40a980`) and is
  shown doing so (`0x4d4040` with `0x65`), the count as long as that is
  drawn: 24 for a spy. At 0 it lays its charge `0x50` before it towards
  the front: an effect of model 29 of its tribe, on the ground, which
  lies 64 turns (state 29: the count at `0x6c` goes down, the height is
  set again after a jolt, and at 0 it is gone), and stage 3. (A sound
  is played too, `0x48a050`, not ported.)
* 3, stepping back: as one that pulls up a plant (`0x4393d0`, see
  "Building"), for 8 turns; then it faces the front, the building is
  struck by its tribe (`0x408cb0`, see "Burning"), and stage 4.
* 4, waiting: newly 24 on the count, it stops and faces the front;
  unless its tribe is a computer player's (`0xc1f` 1) a draw is made,
  and if it is below the building's tribe's player's attribute `0x28`
  in a hundred (and not in a game of several players, bit 8 of
  `0x89c661`) it loses its disguise (`0x4de7f0`). It is seen if it was
  invisible (`0x4da170`). At the end of the count the order is done.

In stages 1 and 2, after the rest, it loses its disguise if anyone of
the tribe it looks like (`0xb2 >> 6`) is in its cell or the eight round
it, a person not in a building (`0x439c30`); it counts itself.

Checked with `scenarios/spy-sabotage.jsonl`: `turns` and `play` match
on every turn.

### The order to worship

A person under an order of kind 27 (`0x43bcc0`) worships a stone head:
the head's slot is at 6 of the order, and at `0x72` of the person once
it is begun. The row's flags (`0x80211a`) make it walk in groups, rest
where the order says, and have the order cancelled when the head is
gone; `0x436db0` also cancels it once the head is in state 12, sinking
(blue's preacher 1750 in `atlantis-rise`, turn 502, goes to rest and
preach). (`0x43daa0`, much like it, is not what kind 27 runs.) Every turn
flag `0x200000` of `0x0c` is first taken off. By stage (`0x2d`):

* **0, to the head.** On its first turn it is sent to the place before
  the head (`0x4a8e70`: the middle of the head's cell, a cell further
  along the way the head faces turned half round, `((angle >> 9) + 2 &
  3) << 9`) and set walking. That turn, and every fourth after, it goes
  on to stage 1 once within `0x637` of where it is going on both axes.
* **1, to a place of its own.** On its first turn the activity (`0xa8`)
  is 0 and a place is looked for (`0x43c340`), which leaves the activity
  1 or 2 for found, 0 for not. The places about a head are a table of
  50 (`0x974048`, made at start-up): rows on arcs 448, 704, 960, 1216,
  1472, 1728 and 1984 before the middle of the head's cell, nearest
  first, turned by the head's quarter (`angle >> 9`). It first makes
  sure there is a way to the place before the head (`0x4ea6b0`,
  `0x4ea970`, which make a route); without one, nothing is found. Then,
  from the place the head keeps for the next to come (`0x31` of the
  head) to the last, the first place where nobody stands still just
  there and to which there is a way; failing that, from the same one,
  the first with a way. Each try makes a route. Found on the first look,
  the head keeps the place after it for the next (`0x31`, back to 0
  after the last) for 16 turns (`0x32`, counted down in the head's own
  turns; at 0 `0x31` is 0 again). With no way (flag `0x10000000` of
  `0x10`) it is sent to the place before the head; found, it is set
  walking and sent there; not found, the order is done.
  Then, every turn, flag `0x200000` is set. With no way, or on an odd
  turn, nothing more. Within `0x438` of where it steers (`0x57`) on both
  axes, one that found its place on the first look and finds someone
  standing still just there looks again (stage 1 begun anew). Within
  `0xc` of where it is going: if the head's cell has a trigger linked to
  a discovery with 1 at `0x80` or of kind 3, anyone but a shaman is done
  and rests where it stands. Otherwise it kneels: stage 2, put just at
  its place (`0x4ee580`) on the ground, flag `0x200000` off, speed 0;
  its route given up, it faces the head (`0x586074`, flags `0x1080`),
  and is to rest at the place before the head (`0x402e70`).
* **2, praying.** On its first turn it is shown praying (`0x4d4040`
  with `0x5a6d86` by model: first frame `0x40` for followers, 744 for
  the shaman), not held (`0x37`), from frame 0 (`0x39`). After, once
  not held and at the last frame (6 frames, the shaman's 1), stage 3.
  A sound is played every turn (`0x48a050`, not ported).
* **3, resting from it.** On its first turn the drawing is held at frame
  0 and the count at `0x70` drawn from the sounds' seed: 8 to 23 turns,
  counted down from then. At 0, stage 2 again.
* In stages 2 and 3, one that is thrown, shaken (`0x2004` of `0x0c`) or
  moving goes back to stage 1.

The frame moves on by one a turn as a person is drawn, after its state's
turn and not while held: so from 0 the prayer is at its last frame five
turns later. `pop-sim` keeps the frame only for this.

`scenarios/trigger-near.jsonl` makes six braves by the head on map 84
and has them worship it from turn 27. They take places 0 to 5 by turn 35
and pray and rest by turns until the recording ends at 1700. `turns`
and `play` match on every turn, with the sounds' seed given (below).

### The order to preach

Kind `0x11` (`0x43a4d0`; flags `0x20081` of its row: it sends him to its
place as it begins, and done, he rests where he stands), for preachers
alone (the row's mask is `0x10`). Its stage is `0x2d`, the person's age
`0x2e`.

* Begun (stage 0): stage 1 (5 for kind `0x20`, not ported), bit 2 of
  `0xb2` cleared, `0xa9` (how far about him he preaches, in cells each
  way) 3, and flag `0x200000` (he turns at once). Inside a building
  (flag `0x800000` of `0x0c`) he is done going in (`0x10` & `0xfffefff8`,
  then 2), preaches 2 cells further, and the building is kept at `0x89`.
* 1, to a spot, on even turns only. Every fourth, within `0x537` of `0x4f`
  on both axes, he looks whether it may still be preached at
  (`0x43a310`: one may stand in it, `0x5178d0`, or it is a guard
  tower's with room, `0x518070`, see below; and no other
  preacher who preaches,
  `0x4df0e0`, makes for the same cell). Within `0xc`, if it may, stage
  2. When it may not, the rings 0 to 16 about the order's place are
  gone through for the first cell whose middle may be, and he is sent
  there; with none, `0x4f` is the place, and he is not sent.
* 2, kneeling: going in he stops (`0x4d4ee0`) and is shown kneeling
  (`0x5f`, 160) for its frames, each held two turns: 8. Counted down to
  0, stage 3.
* 3, preaching: moved (flags `0x2004`, or a speed) `0xa8` is 1 and
  that is all. Going in, `0x70` is 0, he is shown preaching (`0x61`,
  168, six frames) and `0xa8` 0. `0x70` counts up to `0x347`, then
  stage 4. Every sixteenth turn, unless shown doing something else
  (bit 1 of `0xb2`), a draw from the sound seed, `& 3`: 0, he waves
  (`0x63`, 184, 18 frames), 1, he raises his arms (`0x62`, 176, 10
  frames), with a sound if anyone listens (not ported), until the
  frames are done. Unless fewer than five listen (bit 2 of `0xb2`), he
  turns about: with `0xa8` 0, every sixteenth turn a draw from the
  main seed, `& 3`: 1 sets `0xa8` 1, 2 sets it 2. At 1 he turns `0x18`
  every eighth turn for `0x28` turns (`0xaa`); at 2 he turns at once to
  a drawn bearing (`& 0x7ff`), and `0xa8` is 0 again.
* 4: with an order later in his queue (not cancelled) he is done, and
  lets the listeners go (`0x43aec0`, below); else he stops and kneels
  again (stage 2).
* 5 (for kind `0x20`): where he stands may be preached at, stage 2,
  else 1.

Under an order of kind `0x20` (`0xa7`), kneeling or preaching, on the
even turns he looks for listeners, he is done once nobody listens and
`0x70` is `0x21` or more, and lets the listeners go: so one told to
preach where he stands goes on to his queue's order when those he
preached to are gone (level 14's yellow preachers, and blue's in
`atlantis-rise`, on turn 71).

For one done going into a building (flag 2 of `0x10`), a place in the
building's cells is one he may stand in (`0x5178d0`, `0x517f10`) when
that building is the one at his `0x89` and is not under way.

Whether a guard tower's cell has room (`0x518070`) is asked about the
person the path routines last worked for (the global `0x9557c8`, with a
height limit at `0x9557b2`), not about the preacher who asks. If that one
has any of flags `0x10007` of `0x10`, the cell has room when it may be
walked on and `0x517f10` does not bar them from the building. If not,
it has room only for one with bit `0x20` of `0x0f` whose own building it
is. So the answer changes with whoever went before: in
`script-level-21-long` a preacher takes a tower's cell on turn 4192
because a brave with flag 1 went last, and refuses it four turns later.

The global is set by the route finder (`0x420840`, unless it is to go
from a quarter to the same one), by sending one to a cell a building
stands on (`0x4e9e80`, `0x4ea550`), by the line check (`0x421da0`), by
the search for a place (`0x494d10`) and by the search for a spot to
fight in a yard (`0x51c110`). Looking for a way to wood sets it too.
`sim` keeps the same (`World::walker`) but for the line check and the
place search. Left to differ: every 256 turns the original asks a way
for a shaman who stands in a tower, which `sim` does not. (Watching
`script-level-21` for it: on turn 256 `0x4e9e80` is called for the
tribe 0 shaman, at ease, through the start of an order (`0x432590`, then
`0x4367e9` and `0x4332f1`), and for a model 6 thing of type 6 through the
tail of a person's turn (`0x4d438d`, with flag bit 31 of `0xc` set).
Nothing in the turn counter's uses, or in the count at `0x87`, makes the
turn 256 itself the cause; what sets the order was not found.)

A preacher who goes into a guard tower is given kind `0x1f` there and
then: going into state 21 (`0x4d2740`), one of model 4 standing in a
guard tower's cells (`0x40a3f0` with 4) is given (`0x4deff0`) an order
of kind `0x1f` at the tower's front (`0x404420`; kind `0x11` at `0x68`
otherwise), kept unless held for a task (bit 1 of `0x14`), his other
orders taken away (`0x436ca0`, `0x436d00`), and goes to his default
state. Kind `0x1f` (flags `0x800081`) is carried out by `0x43a4d0` as
kind `0x11` is; as it begins (`0x432df0`, case 10 of the table at
`0x43346a`) he is put at that front at once, as high as he was, and
the tribe's record counts it (`0x89dae3` 1, `0x89dadf` up by one; not
ported). Beginning it, he stays in the tower (`0x43d510`: the table at
`0x43d668` keeps one in for kinds 8 into that building, `0x1f`, and
for a firewarrior in a tower 21, and `0x1c` if the thing is near enough
to shoot at: `0x520170`, its reach watching idle, by its height, made
odd, squared, against how far apart their half cells are, squared). On
level 5 red's preacher
sent into its tower on turn 190 so preaches from its top.

On even turns while kneeling or preaching the enemies about him are
drawn to listen (`0x43abf0`; not for a ghost): in the cells within
`0xa9 / 2` of his, row by row, braves, warriors, spies and firewarriors
(flag `0x20` of the people table's `0x5a7090`) of another tribe, not
allied, not in a state with flag `0x20` of `0x5a6f79` (2, 3, 14, 20,
23 to 26, 28, 29, 31, 37, 39 to 42, 44), with no bloodlust, in no
vehicle, not a spy disguised as one of his (not ported) and not past
saving, go to state 23 with `0x89` the preacher. Those in state 23 with
him at `0x89` are counted, and fewer than five set bit 2 of `0xb2`.
With any, bit `0x40` of `0x76` is set and he is seen if he was not
(`0x4da170`); with few, he faces the first. Letting them go
(`0x43aec0`) is meant to look about him too, but goes through the one
cell at the corner only, `0xa9` times over: those of another tribe
there, not shamans or preachers, in state 23, go to their default
state. (The player is told when one of his is drawn, and the tribes
count them, `0x431ea0`: not ported.)

**Listening** (state 23, `0x4d83b0`). Going into it (`0x4d8300`) the
countdown at `0x70` is half `PREACHEE_CONV_FREQ` (`0x5aa500`; 200 in the
balance file, 500 before it is read; the whole of it with bit 4 of
`0x89c668`, not seen), plus a draw below an eighth of that, less half
the eighth; it is no longer picked (`0x445750`), turns at once and slows
to a stop, and finds no way (flags `0x200000` and `0x200` of `0x0c` set,
`0x2000000` cleared; flag `0x80` of `0x10` set, not ported). Each turn:

* It goes back to its default state when its preacher (`0x89`) is gone,
  when it is jolted (`0x2004` of `0x0c`), or when he is not in state 10
  or 33 under an order (`0x9b`, or else his queue's) of kind 17, 31 or
  32 that is not cancelled, or is jolted, or moves.
* The countdown goes down. If it was below 0 (or bit `0x40` of its
  tribe's `0x941` is set, not seen), a draw: one that leaves 1 over
  `PREACHEE_CONV_CHANCE` (`0x5aa504`; 3, before it is read 5) converts
  it, below; any other sets the countdown to the whole of
  `PREACHEE_CONV_FREQ`, give or take a draw as before.
* **0**: of 48 places about the preacher (`0x972ae8`, set up at
  `0x429a00` by `0x49bb20`: 8 `0x100` from him, 16 at `0x200` and 24
  at `0x300`, each ring evenly round from angle 0, x by the cosine), the
  one nearest it, by the sum of the axes, the first of equals, that
  nobody in state 23 stands just at (`0x49bc20`) and whose cell may be
  rested in (`0x518200`) (`0x49bb60`). Its number is kept at `0xa8`, and
  it is sent there (`0x4e9d80`); stage 1. With none, it stops where it
  is (shown standing) and goes to stage 2.
* **1**, on even turns, within `0x70` of where it goes on both axes: if
  someone in state 23 stands at its place now, stage 0; else it is put
  just there on the ground, stops, and goes to stage 2.
* **2**: it faces the preacher there and then (`0x586074`), its route
  given up, no longer turning at once; stage 3.
* **3**: every sixteenth turn of its own a draw, even, has it cheer
  (stage 4): it is shown so (`0x5a6e3a` by kind: animation 144 for
  every follower), held, and `0xaa` is the animation's frames (6) times
  one more than the byte at 2 of its row of `0x5a6af9` (1 for a
  firewarrior, else 0).
* **4**: `0xaa` goes down; at 0 it is held at the last frame (stage 5)
  and puts down the wood it carries as piles where it stands (type 5,
  model 11, made by `0x4ed8a0`; not ported).

Converting one: a ghost (flag `0x800` of `0x10`) is only removed. Unless
the preacher's tribe has 200 people or more (`0x91d`; then nothing
happens, and the countdown stays as it is), one of the same kind is made
in his tribe where it stands (`0x4ed8a0`), facing as the one converted
did. The tribe it was of counts it
(`0xa1d`) and the player is told (`0x892443`), not ported. A draw `& 0x3f`
picks a way of 64 round the preacher, `0x500` from him (`0x49bb20`); a
building standing there makes it the building's yard (`0x4044b0`). The
one made is sent there (`0x4e9d80`), is to rest in the middle of that
cell (`0x68`), has its spot forgotten (`0x82`), walks (a speed drawn as
`0x4d4f40` would), and is to walk back to its tribe first (flag
`0x40000` of `0x10`; flag `0x1000000` of `0x14` is set too, not ported).
A computer player's preacher may be given work (`0x4f2480`, `0x4f2560`;
not ported). A halo (model 58, of no tribe) is made where it stood, over
the one made, a sound is played, and the one converted is removed
(`0x4d4b50`).

In level 3 the computer's preacher is trained at turn 1330, comes to
rest, and preaches by his temple until a task takes him at 1403; `turns`
matches him on every turn (the shown frames not compared).
With two of the blue tribe's preachers made among the yellow braves
there at turns 1300 and 1302 (command `0x86`), the braves drawn to
listen match on every turn until 1389, when the preachers look for
enemies their own way (not ported); none is converted by then, so
converting is not checked.

### The order to pray at a vault

A vault of knowledge is building model 18. It holds a discovery: the
trigger in its cell (kind 4) is linked to it, and the level marks it
(see "Discoveries"). Its model (`0x33`) is how it is shown: `0x9a` shut
as it stands at first, `0x99` open, `0x9b` shut again once emptied, and
`0x98` turning from one to another (`0x4f14b0`: from `0x74` to `0x76`,
over the frames at `0x71`, 40 here; only its drawing moves on, so `0x33`
stays `0x98` until set). It takes its turn after the other things' (see
"A turn").

A shaman under an order of kind 33 (`0x43c7a0`, flags `0x80210a`:
shaman only, cancelled when the vault is gone, resting where the order
says, not in groups; `0x444f60` gives a shaman's order only to the
shaman) prays at a vault until it opens and empties it. Begun (stage 0),
she keeps the vault (the order's thing at `0x72`) at `0x89` and is at
stage 1; with it gone she is done. By stage (`0x2d`; the stages' first
turns as with the order to worship):

* **1, to the yard.** On its first turn flag `0x200000` of `0x0c` is
  set; she goes by her route to the vault's yard (`0x4044b0`,
  `0x4e9d80`) and walks (`0x4d4f40`); she is to rest in the middle of
  the cell of the yard of the building standing there, if any, else of
  the yard (`0x68`, `0x82` cleared). The vault keeps the slot of the
  trigger in its cell (`0x508f70`) at `0xa4`. In a vault's cells
  already (`0x40a3f0` with 18), she goes on to 4 if the trigger has come
  as near as it needs, or to 7 with no trigger; elsewhere, with no
  trigger, she is done. Then, within 12 of where she goes on both axes,
  she goes on to 4 if the vault turns to open (`0x76` is `0x99`), else
  to 2.
* **2, praying.** On its first turn she stops and faces the vault's
  front (`0x40a980`: the front in its footprint, as `0x404420`, with
  `0x586074`; flags `0x1080`). Every turn she is shown praying
  (`0x4d4040` with `0x5a6d86`: 744). Not within 12 of where she went, 1
  again; within it, once the trigger has come as near as it needs (its
  `0x96` up to `0x9a`), 3.
* **3, the vault opens.** On its first turn `0x70` is 40, a sound, and
  the vault turns from `0x9a` to `0x99`. At 0, 4, and the vault is open
  (`0x33` is `0x99`, `0x4ee700`).
* **4, to the front.** On its first turn she may walk into the cells of
  the building she works at (`0x10` & `0xfffefff8` | 2) and goes
  straight to the vault's front (`0x404420`, `0x4e9dd0`), walking.
  Within 12 of it, 5.
* **5, kneeling.** 24 turns; at 0 the trigger in the vault's cell is set
  off (`0x4fbf40`: flag 2 at its `0x6d`), and 6.
* **6, rising.** 24 turns, then 7.
* **7, back.** On its first turn she keeps out of buildings' cells again
  (`0x10` & `0xfffefff8`) and goes straight to the vault's yard. Within
  12 of it, 8.
* **8, the vault closes.** On its first turn she stops (`0x4d4ee0`),
  faces the front, and `0x70` is 40; a sound; the vault is emptied
  (state 5, `0x4ed640`: `0x0c` |= `0x2100000`), turns from `0x99` to
  `0x9b`, and its `0xa7` is 40. At 0, 9.
* **9, away.** On its first turn she walks; the place 1024 from the
  yard at the vault's angle plus a quarter turn (`0x4e6a70`) is where
  she rests (by the yard of a building there, as at 1) and goes straight
  to. Within 12 of it she is done, and rests there.

Every turn, after stage 1 and before the rest, a vault turning to open
(`0x76` is `0x99`) turns to close (from `0x99` to `0x9b`) while she is
at 1, 2, 8 or 9 (the table at `0x43d00f`); and at 3 to 7 one turning to
close (`0x9b`) turns to open (from `0x9b` to `0x99`). In stages 4 to 8
she is not picked and cannot be (`0x4458d0`; `0x10` |= `0x80`, `0x0c`
|= `0x10000`; otherwise those are off and `0x10` has `0x100`). Done, a
vault with no trigger in its cell left, neither coming down nor emptied,
is emptied, and one not shown emptied (`0x33` not `0x9b`) turns to
close.

An emptied vault's turn (`0x407060`): while it is not shown emptied,
`0xa7` counts down, and at 0 it is shown so (`0x33` is `0x9b`) with
`0xa7` 64. That counts down to 0, when `0x14` gets `0x400000` (with
`0x89ce61` 2 and `0x40baf0`, not ported). Then it sinks 6 a turn
(`0x41`; a sound every 32nd turn of its own), and below -799 it is
pulled down unless crowded and gone, as a building coming down is.

On map 4 the vault at cell (38, 10) (slot 616) has trigger 1837 (kind 4,
needing 50) linked to discovery 1839, the building 4. In `vault-pray`
blue's shaman is sent to it on turn 82; she waits at its yard from turn
293 as the trigger comes nearer every fourth turn, it opens from 487,
she kneels and sets the trigger off on turn 566, the discovery is found
there and then and given on 648, the vault is emptied on 608 and sinks
from 712 until it is gone on 851, and she is done on 665.

### The order to fight

A person under an order of kind 21 (`0x51a2a0`) finds its way round
things only once it has taken the order up. An order of kind 19, as a
computer player sends its people after an enemy (`0x4c5f70`), is
taken by the same turn with the order's cell (bytes 6 and 7) and
reaches (8 and 9), but as for a guard: finding no one about the cell it
is done at once, without looking about itself, and it does not look in
its own cell every fourth turn. Taking up kind 19 (`0x432df0`, flag
`0x800` of its row without `0x200000`) it is first sent to the corner
of the order's cell, the half cells made even and times `0x100`, which
kind 21 is not. Its stages (`0x2d`, newly begun by flag
`0x40000000` of `0x0c`):

* Newly at any stage, it may go into no building (flags 7 and `0x10000`
  of `0x10` cleared).
* **0**, on the way. Newly begun it is sent (`0x51c110`) to the middle
  of the order's cell and, unless it is already about it, walks (a speed
  drawn, `0x4d4f40`). Where it may not make for that cell (`0x518070`:
  for one who goes into no building, a building stands on it, but for
  the one whose cells it is among; or the corners of the cell are more
  than `0x180` apart in height (`0x44f600`, `0x5aa450`), the cell is not
  land all over, or has flag 4), it is sent to the middle of the nearest
  cell where it may (rings 0 to 16 from angle 0, `0x49a2f0` mode 2).
  Where buildings stand on every cell as far as the order reaches (bytes
  8 and 9, in half cells, either way), it is sent to the yard of the
  building on the cell at the least x and z, and flag `0x80000` of
  `0x10` is set (meaning unknown; not ported). It walks in company. On
  that turn and every fourth after, if it is about the place
  (`0x438af0`: within the order's reach of the cell's middle, and a cell
  more, on both axes) it chooses what to go for there (below); failing
  that, about itself, as far as it watches; failing that, the order is
  done.
* Under every other stage, every fourth turn it chooses again in its
  own cell alone, and goes for what it finds instead.
* **2**, going for a person (`0x439850` with `0xe0`): newly begun, the
  one it goes for is its target and the countdown `0x40`. Newly begun,
  the going (as for every such going) sets it walking, sends it to the
  target and turns it to face it at once, slowing to a stop; then every
  turn the countdown goes down, and it is sent again when its goal is
  not within `0x38` and half the nearness of the target. It is there
  when its goal is within the nearness and `0x38` of it; at 0, or with
  no way found, it gives up. There, if the target is in no fight it sets
  on it (`0x51e150`, below); in a fight between two, it goes to stage 8;
  hand to hand, it gives up. On the way, with the target in a fight and
  its goal within `0x118`, stage 8. Newly begun and every fourth turn,
  before going, it looks whether the target stands in a cell a building
  stands on (flag `0x200`): if so the building there (`0x08` of the
  cell) is its target, and it goes to stage 6.
* **6**, going for a person among a building's cells. While the person
  is alive and in no fight (else it gives up), its work is the
  building. Newly begun, if it and the person both stand in cells the
  building has taken, it sets on the person at once, at the building
  (`0x51e150` with 2); else `0xa8` is `0x1e`, the countdown `0x40`, and
  it goes to the yard (`0x438f20` with `0x38`) until the countdown runs
  out (it gives up). There, if the person still stands in the
  building's cells it sets on it there, else it goes to stage 2. Its
  work is the person again at the end of each turn.
* **8**, waiting by a fight: newly begun, a countdown of 8, speed 0. It
  fidgets one turn in 8 (`0x4d4da0`), and waits (`0x4391a0`: every 32
  turns it looks another way, drawn, and the countdown goes down). When
  the fight its target is in is no longer one between two, or the
  countdown is out, it chooses again about itself.
* **1**, joining a melee: see "Fighting hand to hand".
* **4**, going for a shape: newly begun, a countdown of `0x40` and
  `0xa8` 3; at the end of the countdown, or when the shape is gone,
  begun (`0x92`) or its own tribe's, it gives up. On its first turn
  (`0x438db0`) it may walk into the cells of the building it works on
  (flag 1 of `0x10`) and is sent to the shape's front (`0x4ba130`, at 4
  and 5 of the footprint), by its way when `0x138` or more from the
  shape's yard (`0x4b9fc0`) along either axis, else straight
  (`0x4e9dd0`); facing it, it walks. On an even turn within `0x70` of
  where it was sent on both axes, stage 5.
* **5**, trampling the shape: newly begun, speed 0, shown trampling
  (row 4 of `0x5a6d50` carrying wood, else row 7 with its frame 0), bit
  `0x80` of `0x76`, and a countdown of `0x12`. It gives up as at 4, and
  when the cell it stands in is not the shape's. At the end of the
  countdown, unless it is a ghost, the shape on its half cell is taken
  away (`0x4b9190`, way 3, which leaves those working on it be) and it
  chooses again.
* **3**, going for a building (`0x438f20` on, by `0xa8` through the
  table at `0x51bebd`). Newly begun, `0xa8` is `0x1e` (`0x34` for a
  prison, see below). It gives up when the building is gone or of its
  own tribe.
  * `0x1e`, to the yard: countdown `0x40`; it is sent to the yard by its
    way and turned to face it. There within `0x70` of the yard on both
    axes, it goes on to `0x1f`. (Whether it is there, here and at `0x1f`
    and `0x17`, is only looked at on the even turns of its age.)
  * `0x1f`, to the front (`0x439030`): countdown `0x40`; flag 4 of the
    order (going in). Every turn it stops finding its way round things
    (`0x2000000` of `0x0c` cleared, `0x51b271`), so though it is sent by
    its way from `0x138` or more from the yard on either axis, and
    straight nearer, it finds none. There within
    `0x70`: with nobody inside (`0x51e300`) it goes to `0x17`; with
    someone inside an unfinished building it gives up; else `0x25`.
  * `0x25`, at the door: countdown `0x10` and speed 0, shown standing
    to fight (`0x4d50d0`: row 6 of `0x5a6d50`, which is `0x58` for
    every kind but the shaman's `0x1a8`), then waits for
    the building to be empty, to go to `0x17`. With someone inside and
    bit 4 of the building's `0x9c` set (the building's turn,
    `0x403280`, sets it on every turn of its age that is a multiple of
    32; letting anyone out clears it), the building lets the first
    inside out (`0x407490`), which loses its new order (flag `0x10`),
    and it is set on there and then (`0x51e150` mode 1: both at stage 3
    of the fight, the one let out shoved off the building's cells
    first). In `fight-trainer` a brave being trained is let out so on
    turn 182.
  * `0x17`, to a spot: the building's front (`0x404420`) moved by an
    angle drawn up to its spread (`0x5a724a` of its row; the shaman
    goes to the front itself), gone to straight, facing that angle at
    once. There within `0x70`, `0x2e`.
  * `0x2e`, beating: speed 0 and a countdown of 8 to 23, drawn. Every
    turn, unless it is a ghost, the building takes damage of the
    person's row at `0x5a7076` over 4 (`0x409140`), with `0xaf` set to
    the beater's tribe, and is marked as fought at. (It shakes,
    `0x407810`; not ported.) At 0 it goes to another spot, `0x17`.
  * `0x34`, to a prison: newly begun it goes (`0x4e9d80`, finding its
    way) to a place `0x5a77ee` (360) from the middle of the prison's
    cell, the way of an angle drawn, and on by `0x20` at a time while
    that is a cell a building has taken (`0x8a03ec`); it rests
    (`0x68`) at the middle of the prison's cell and has no spot
    (`0x82` cleared). There within `0x70` (`0x439480`), `0x35`.
  * `0x35`, at the prison: newly begun, speed 0, shown standing to
    fight, its route given up and turned to face the prison. Every turn
    the prison is marked as fought at and, unless it is a ghost, beaten
    at as at `0x2e`, and a spy looks like one of its own tribe again
    (`0x4de7f0`). It stays so. In `fight-prison` three red warriors
    beat at a blue prison so from turns 103 to 121 on.
  * Under `0x1f`, `0x25`, `0x17` and `0x2e` the building is marked as
    fought at (bit `0x10` of `0x9c`, `0x40bae0`) every turn. Every fourth
    turn of its own, the building clears the mark unless an enemy
    person, not fighting hand to hand, stands on one of its cells
    (`0x408ed0`; the building's model is taken for a person's kind there).
    Watching sees a tribe's own building while it is so marked, so its
    people come to fight there.

The order is given up, back to stage 0 and newly begun, when what it goes
for is gone, of its own tribe or dead, or when going for it fails. Done,
the person rests in the cell the order named (flag `0x20` of kind 21).

**Choosing** (`0x51c4c0`, through `0x51c3c0`; firewarriors have their
own, `0x51d0b0`, below) goes over a square of cells as watching does: up to 64
things, every melee (type 10, model 8) and every enemy person (as
watching sees them) who is not fighting hand to hand nor off the ground
(flag `0x400` of `0x10`) nor aboard a vehicle (`0x9f`). They are sorted by
how far they are (`0x4503f0`, a stable bubble sort) and put in bands of
`0x200` from the nearest. A melee it could join (`0x51dcc0`, below) goes
in one list, one it could not in another, the people in a third. When
flag 2 of the order says to, enemy buildings go in a fourth: those whose
cells are in the square (flag `0x200` of the cell), each once (but for
a computer's people not one of model 10; not ported), and the shapes of
enemy buildings as watching sees them (flag `0x400`) in a fifth. (A sixth,
creatures, is not ported.) From the nearest band out, the first of the
joinable melees, else of the people, else of the buildings, else of the
shapes, that is not beset; failing any, the same again beset or not. With neither joinable melees nor people, the
first other melee not beset, or with flag `0x10` of the order the first
of them. The orders it chooses with about itself and in its own cell
carry no flags.

A preacher chooses his own way (`0x51ce50`): over the same square, the
nearest enemy preacher or shaman (by `0x450450`, the first of equals)
not off the ground, in no fight and no vehicle. Nothing is counted for
him coming, and no melee is looked at.

What is chosen counts one more coming for it. A person (`0x51fe40`): for
a firewarrior's choosing, `0x32` is `0x30` and it is beset by fire (flag
`0x200000`); else, unless beset already (`0x100000`), `0x31` goes up,
`0x32` is `0x30`, and at 3 it is beset. It forgets (`0x51fed0`, at the
start of its turns): while beset, every other turn `0x31` goes down, or
at 0 it is no longer beset; and `0x32` counts down, and at 0 both go. A
melee: with `0x31` at the strength (below) of its middle's kind over a
brave's, plus 4, it is beset; else `0x32` is `0x20` and `0x31` goes up. A
melee is made with `0x31` at 1 (`0x518620`), and never forgets: the
forgetting passes type 10 by. A building counts as a person does, but
it is beset at the count of the byte at `0x49` of its row (4, 5 and 6
for the huts, 2 for the guard tower, 6 for the temple and the trainers,
9 for the boat and balloon huts), and it forgets in its own turns, after
those coming to live there are forgotten (`0x403280`). The shape of a
building counts and forgets as a person does, at the start of its turns
(`0x4b81e0`).

### A firewarrior's fight

A firewarrior (model 6) fights from afar. Its watch (`0x4d4690`) looks
only once its wait to shoot again (`0xb2`, see "A firewarrior's
shot") is over (`0x51fcd0`), with `0x51e9a0`: as the others' watch
(`0x51e5e0`) does, but its order of kind 21 never has flag `0x10` (so
it goes after no building beyond the one it saw), and it looks with
`0x51f470`. That goes through the same cells as `0x51eab0`, over the
sea as well and seeing no melee for itself, for the first enemy person
it may shoot at, not listening to a preacher (state 23), or (looking
up) a building or shape it may shoot at, as `0x51eab0` would take it.

How far it watches (`0x51ff60`) goes by its height: the byte by sort
of order (`0x5a71a4` with nothing to do, 11; `0x5a71a5`, 5) times the
256ths at `0x5aa558` for each 128 of its height (`ALT_BAND_n_SUPER_INCR`,
80% to 150% by tens as the game comes), over 256, 4 more in a guard
tower, made odd: 1 where another's would be 0.

**May shoot** (`0x51f990`): the same reach for one with nothing to do
(19 in some mode, bit 2 of `0x89d17c`), in half cells and `0x38` more,
along x and along z from it to the thing (a building's front,
`0x404420`); and no land in the way: from it to the thing's place and
height in steps of `0x180` (1 to 16 of them), land more than `0x8c`
above the line at a step is.

Under an order to fight it is sent nowhere as stage 0 begins when the
order is of kind 21 (it looks from where it stands); under the others
it is sent to the order's cell (`0x4e9d80`) and, not about it, draws a
speed of its own (`0x89d178`, not ported). It chooses in its own way
(`0x51d0b0`, from `0x51c3c0`), through the same cells as the others,
the first 64 found: enemy people it may shoot at, not listening to a
preacher (state 23), never a melee; and under an order of kind 19 or
with flag 2 of the order (a building seen), in a cell of an enemy's
(its owner, `0x0f` of the cell, less 1), an enemy's building (flag
`0x200` of the cell) or the shape of one it would go for (`0x400`,
`0x4baab0`) that it may shoot at, once each. Sorted by how far
(`0x4503f0`, a bubble sort, equals kept in order), the first person
within `0x480` it takes; otherwise it takes the first, by how far, of
the angel of death, shamans, firewarriors, people in vehicles with
flag `0x2000000` of `0x10`, other people in vehicles, other people,
buildings and shapes, in that order, that no firewarrior is set on
(flag `0x200000` of `0x10`; its row at `0x5a7090` has `0x40`), and
failing that the first of them at all. Aboard a vehicle under an order
of kind 21 (`0x51a2a0`'s fourth argument, 1) it takes only the first
three. What it takes is set on by one more (`0x51fe40`). (The angel of
death chooses with it too, otherwise.) It goes for a person at stage 10,
a building at 11, where others go to 2 or 3. Going for it (`0x520300`) it turns to it there and then; if
it may shoot from there it stops and is sent to where it stands; if not,
within `0x238` of its goal (`0x4f`) along each axis it gives up, else
it walks. Giving up anything, a firewarrior under any order but kind 19
is done with the order (`0x51a2a0`, from its start).

Stages 10 and 11 (`0x51a2a0`). A person dead or a building of its own
tribe's (or not a building) is given up. Newly begun, unless it may
shoot it gives up; it then waits (`0xa8` `0x2d`), or with its wait
over shoots (`0x2c`), stopped, facing the thing (flag `0x80` of `0x0c`,
`0x57`, `0x5d`, `0x26`).

* `0x2c`, shooting (bit `0x200` of `0x76` set). Newly: shown so (group
  15: 56 for the firewarrior), the other firewarriors of its tribe in
  its cell, in the order of the cell's list, wait 0, 1, 2 ... turns
  more (`0xb2`), speed 0, `0x70` the turns its drawing takes (5), and
  it shoots at the thing (`0x51fbf0`), keeping the second shot at
  `0x72`. `0x70` goes down; at 0, `0x28`.
* `0x28`, after. Newly: shown so again, `0x70` 6. `0x70` goes down;
  with the shot gone or `0x70` at 0 it lowers its arms (`0x518390`:
  speed 0, and it fidgets, `0x4d4da0` with 8; aboard a vehicle instead
  the vehicle's flag 2 is set, so all are seated again, bit `0x200` of
  `0x76` is cleared and it is shown standing, `0x4d3ff0` with 0, or 4
  with `0x78`) and gives up, so it looks again. Bit `0x200` is cleared
  too as the order is newly begun, and going into any state
  (`0x4d2740`, with `0x20`, `0x40`, `0x80` and `0x800`), and as the
  order is given up to begin anew. Shooting back (`0x4df220`) sets it
  from its first stage. Seated (`0x465ea0`), one with it keeps its way. (Fidgeting, one not shown standing idle is first shown as it
  is: off its feet in the air or fallen, otherwise walking or standing
  as its speed is or is not 0.)
* `0x2d`, waiting. Newly `0x70` is `0x20`; it goes down, and at 0 or
  with the wait over it gives up.

### A fight between two

Setting on another (`0x51e150`) makes a fight (type 10, model 9, made
dormant) where the other stands, at its height: the one who set on it at
`0x6a`, the other at `0x6c`, their tribes at `0x6e` and `0x6f`. Both go
into state 29 (`0x518480`: on the ground, slowing to a stop, turning at
once), keeping which building they may go into, with the fight at
`0x9d`. The one set on stands (stage 4) and stops; the other charges
(stage 5). Set on at a building (mode 2), the fight's `0x68` is the
building that has taken the cell of the one set on, and both begin at
stage 1. The fight then takes its first turn.

The fights take their turns (`0x518630`, the list at `0x89035c`) after
the groups' and before the things', the oldest first: a new one is put at
the end of the list (`cast-armageddon`, where four fights are begun in
two turns). A fight is over when either is gone,
not in it, of the other's tribe, or not in state 29 at its turn; both
are let go and it is removed. The one who set on the other takes its
turn first, then the other:

* **1** to **3**, at a building: the fight is over when the building at
  `0x68` is gone or not standing (`0x2a` not 2); its work is the
  building.
  * **1**, to the front: newly begun, `0xa8` `0x1f`, a countdown of 100.
    Every turn it finds no way round things (`0x2000000` of `0x0c`
    cleared); below 0 the fight is over. It goes to the front
    (`0x439030`, as one going for a building does), and there goes to
    stage 2.
  * **2**, at the front: newly begun, `0xa8` 4, a countdown of 100, and
    it is put at the front (`0x4ee580`). It waits (`0x4391a0`); at 0 the
    fight is over. When the other is at stage 2 too, both go to 3.
  * **3**, shoving off: only in the turn of the one set on. Newly begun,
    both may go into the building (flag 4 of `0x10`); the other is sent
    straight to the yard and stops; the one set on is shown back to
    front, turned at once the way from the front to the yard, with a
    countdown of 6, speed 0 and 100 at `0xaa`. Every turn that it stands
    in a cell a building stands on it is knocked off its feet (flags
    `0x80000` of `0x0c`, `0x2000` of `0x10`), shown with frame `0x80`
    (row 11 of `0x5a6d50`), and pushed (`0x4e93f0`) its heading by
    `0xaa`, which then, from 40, goes to three quarters of itself, but no
    less than 30. When the countdown runs out the other charges (stage
    5). On its feet again it stands (stage 4) shown the right way round,
    and the other charges then if it was not yet.
* **4**, standing: newly begun, a countdown of `0x28`, it stops and its
  aim is the way to the other, its route given up. It fidgets one turn
  in 8. At 0 the fight is over.
* **5**, charging, and **8**, closing: newly begun, a countdown of `0x28`
  and running at a speed drawn (`0x4d5010`). Every turn it is sent
  straight at the other; at 0 the fight is over. Within `0x13a` of it,
  with the other standing, a charge swings, and a close brings them hand
  to hand. With fights quick (flag `0x40` of `0x89d17c`, which script
  command `0xb0` sets with OFF and clears with ON; level 1's red player
  turns it on), either brings them hand to hand within `0x13a`, standing
  or not.
* **6**, swinging: newly begun, shown swinging (group 10, `0x4d3ff0`:
  frame `0x78`, or off its feet as below) for as many turns as it has
  frames (6; 4 lying fallen), speed 0, facing the other, its route
  given up. When 2 turns are left the other
  is knocked back (stage 7); at the end it closes.
* **7**, knocked back: newly begun, 2 turns, frame `0x80`, thrown, off
  its feet and knocked (flags `0x2000` of `0x10`); it faces the other and
  is pushed (`0x4e93f0`) by 100 and `rand % 100` the way of its facing
  plus `0x2ab` and `rand % 0x2aa`. After the 2 turns it stops; once on
  its feet it stands again.

Brought hand to hand the fight is over, and a melee is made of the two.
In its own turn a person in a fight (`0x518560`) does nothing while the
fight lasts, and after it goes into its kind's default state.

### Fighting hand to hand

A melee (type 10, model 8, `0x51de60`) is made where the one set on
stands. Its record: how many are in it (`0x68`), the two tribes
(`0x69`, the one set on first, and `0x6a`), the winner (`0x6b`), the
one in the middle (`0x6c`), the six places (`0x70`), with the one set on
in the first and the middle, the other in the second. Both go into
state 25 (`0x5184e0`, as for state 29) with the melee at `0x9d`. It is
turned `rand % 360`. Then it is moved off a place with no room
(`0x519d10`; the player is told too, not ported), as it is every 32 turns
of its own after (`age & 0x1f` 0), right after its turning then:

* A melee in a building's cell is first moved to the building (not
  ported).
* It has room (`0x51e4b0`) at a place whose cell no building stands on
  and no scenery fills (flags `0x200` and 2; flag 4 too, not ported), as
  a tree does where the melee of `fire-back` is made, that is
  land all over (none of bits `0x3c` of its kind's row at `0x5aa328`),
  that has no other melee in it, and with ground to stand on and no building (`0x5178d0`, for the melee)
  `0xb4` out at its angle and at the other three quarters of a turn from
  it.
* Without room where it is, the cells of rings 0 to 8 round its own are
  looked through from its angle (`0x49a2f0` mode 2), and it is moved to
  the middle of the first with room, on the ground. With none it stays.

The melees take their turns (`0x518fb0`, the list at `0x890358`, the
oldest first as for the fights) after the fights, all those there were before the fights' turns: one made then
waits for the next turn. Each turn:

* Who is in it (`0x519a70`): a place is kept by one whose `0x9d` is the
  melee, in a state that keeps its work (flag `0x10`), with life left;
  else it is emptied and the count goes down, and for each so emptied
  the melee is beset no longer and its `0x31` goes down. One further than
  `0x400000` (squared) from the melee is let go, emptying the place at
  its index among those kept, as the original has it. With fewer than
  two tribes left the one left is the winner, and the melee is over:
  everyone in it is let go and it is removed.
* The middle (`0x5199f0`): with three or more, the last of the first
  tribe, or of the second when the first has two or more. When it
  changes the melee moves to it and turns half round, and the middle
  changes places with the first.
* Every 32 turns, one in two drawn, it turns by `rand % 0x155 + 0x71`
  one way or the other, drawn.
* Each in it takes its turn there, by its stage:
  * **0**, to its place: walking; the middle's place, or anyone's with
    five or more, is the melee's; else `0xb4` out at the melee's angle,
    and for three the third a quarter round, for four the third and
    fourth a third and two. Within `0xc` on both axes it is put there
    and goes to stage 1.
  * **1**, ready: newly begun it stops and, but for the middle, faces
    it. In its place, drawn (`r & 0xf`), it picks the one to fight: the
    middle one drawn of the others, the others the middle. If that one is
    ready too, a swing (2), thrust (3) or blow (4) by the draw (a shaman:
    7 and over a blow, else a swing; else below 5 a swing, to 13 a blow,
    else a thrust); if not, with the draw below 4 and that one near its
    place (`0x1fa3f` squared), a blow, or with three or more and that one
    hand to hand, a blow or a thrust drawn. Out of place, back to 0.
  * **2**, **3**, **4**: frames `0x78`, `0x68`, `0xc8`, for 6, 7 and 7
    turns; at the end the strike (`0x4a39c0`): each hurts the other by
    its kind's strength times its life over its most, at least `0x20`,
    a blow only one way. A ready other is struck: reeling (5) from a
    swing unless a shaman or fights are quick (above), else struck (6),
    facing the striker. Then
    back to 0.
  * **5**: frame `0x70` for 4 turns, then 7. **6**: frame `0x70` for 7
    turns, then 0.
  * **7**: knocked off its feet as in a fight, pushed by
    `rand % 0x46 + 0x23` the way behind it; after 2 turns speed 0, and
    once on its feet the melee moves to the middle of its cell and the
    fighter goes back to 0.

The strengths (`0x5a707b`, the balance file's `FIGHT_DAMAGE_*`) are 60
for braves, preachers, spies and the shaman and 180 for warriors and
firewarriors.

**Joining** (order stage 1): newly begun its target is the melee, `0xa8`
is `0x22` and new, and `0xaa` keeps how many are in it.

* `0x22`, going: new, a countdown of `0x40` and the count kept again.
  It goes for the melee (`0x439850` with `0xe0`). There, with a place
  for it it joins; without, it goes to wait. On the way, with its goal
  within `0x1f7` on both axes and no place, it goes to wait; with the
  count changed and no place it gives up.
* `0x26`, going to wait: new, a countdown of `0x40` and going for it
  with nearness 0. Every turn the countdown goes down (at 0 it gives
  up), and it is sent straight to a place to wait (`0x51f750`). Within
  `0x70` of it on both axes, not in the air, it is put there and stops,
  and looks on.
* `0x28` and `0x27`, looking on and looking away: new, it turns at once
  to face the melee, or away from it, with a countdown of `0x10`, and
  stops. Looking on, every other turn, and looking away every fourth, it
  gives up its route and aims at its heading less `0x38` plus
  `rand % 0x71`, or less `0x8e` plus `rand % 0x11c`. It fidgets one turn
  in `0x20`; at the end of the countdown it looks the other way. Every
  eighth turn, not within `0x70` of the place to wait, it goes there
  again.
* But going, when the count has changed it goes for the melee again.

Giving up, the melee is no longer beset and one fewer is coming. A place
for one (`0x51dcc0`) is only for a tribe of the melee; a firewarrior
gets `0xff`, which is none. While two or fewer of its tribe are in it,
the first empty place; else the place of one of its tribe of lower rank
(byte `0x13` of the kind's row: 1 for braves, preachers and spies, 2 for
warriors and the shaman, 3 for firewarriors). Joining (`0x51ddc0`) puts
whoever had the place out of the melee (`0x4a3920`: its `0x9d` and work
cleared, to take new orders), or adds one to the count; the joiner goes
into state 25. With two or more of each tribe in it then, the last of
each split off (`0x51df90`) into a melee made where it is, turned
`rand % 360`, both newly at stage 0; the old one has no middle and two
fewer.

A place to wait (`0x51f750`) is `0x1c0` from the melee, the way from it
to the one waiting rounded down to `0x40`, then `0x40` either side of
that, and so on for 32 tries; the first a person could step into
(`0x5178d0`; ours asks only for footing on ground), and the first time
round not where another thing stands exactly. Failing that, ways from
one drawn (`(r & 0x1f) << 6`); failing all, the melee's place.

### Guarding

An order to guard (kind 11; flags `0x44418a0` of its row: it rests in its
cell, finds its way only once taken up, no groups) names a cell in half
cells (`0x06`), how far about it to look along each axis (`0x08`,
`0x09`), and its post (`0x04`). Those who hold it watch as one with
nothing to do would (1), but do not look for more to fight. Its handler
(`0x519f10`, case 8 of the switch at `0x432590`) is never done.

**Begun** (in `0x432df0`): unless Armageddon is on, the order looks only
6 half cells about along each axis. With no post yet it makes one: a
thing of type 10, model 10 (set up at `0x5027e0`) in the middle of the
order's cell at the height of the cell's corner, remembering the cell
(`0x72`), looking 6 half cells about it (`0x76`, `0x77`), its ring at
`0x260` (`0x74`), in state 10 at stage 0, newly begun; the order keeps
its slot. Then (flag `0x800` of the order's row) the person is sent to
the corner of the cell, not finding its way (flag `0x1000` clears
`0x2000000`). Going into state 10 also clears `0xa8` and `0xa9` and sets
bits `0x10` and `0x100` of `0x76`.

**The guard's turn** goes by what it does (`0xa9`), newly at bit `0x100`
of `0x76`:

* With no post (or its post gone) one is made, and it goes on at 1.
* If its post saw anything (`0x78`, below), at 0 again, newly. (A
  firewarrior with something at `0xb2` does not; not ported.)
* **0**, fights: newly, stage 0 and just begun, as an order to fight
  would be; then it takes that order's turn (`0x51a2a0`) with its cell
  and reach, but finding no one about where it was told it is done at
  once rather than looking about itself, and it does not look in its own
  cell every fourth turn (both only for kind `0x15`). Done, it is at 1.
  It walks in a group meanwhile.
* **1**, to its place: newly, a speed is drawn and it walks (`0x4d4f40`).
  Within `0xc` of where it is going on both axes, 2, at speed 0.
* **2**, standing: newly, it stops and faces the way from it to the post
  less `0x200`, at once. Every 16 turns, if it is further from the post
  than (the post's reach along x, plus 2) cells, it is sent to the post
  and is at 1. Not within 12 of where it was going on both axes
  (`0x432da0` with 6 and 6), it is at 1.
* **3**, saluting: shown for the frames of the salute, then 2 (the
  count is not ported; there is no salute in the recording).

**The post** does nothing in its own turn. After the walk, on even turns
of its own, it looks about it (`0x5028b0`, the list at `0x890360`): the
search for enemies (`0x51eab0`) from its cell, its reach about,
counting melees; 1 for a melee, 2 for a person, 0 for none (`0x78`).

**The rings** (`0x4ef7f0`, after that, for every order to guard in use
with a post, by the orders' slots, once a turn for each post): if the
post saw nothing, the guards about it are counted, those of its tribe
in state 10 under its order, not cancelled, not at 0, in the cells from
its cell less (reach + 2) half cells, (reach + 3) along each axis by
twos, and strung together through `0x74`, the last found first. With
none, nothing more. Then by the post's stage (`0x2d`):

* **0**: newly, 6 turns; at their end a draw `& 0x1f`: over 3 stage 1;
  else under 2 with more than five guards stage 4; else with four or more
  stage 2; else stage 1.
* **1**: newly, 6 turns, the post turning `0x2d` a turn; then stage 0.
* **2** and **3**: the ring closes in by `0x39` a turn to `0x98` (then
  3), or opens out again to `0x260` (then 1), the post turning `0x2d`.
* **4**: one place after another salutes, every other turn, until all
  have (not in the recording).

When the count changed, or in any stage but 0, the places are laid out:
as many as there are guards (100 at most) evenly round from the post's
angle at the ring's radius; but in a quarter by one of the eight cells
about the post that cannot be stood in (`0x43d960`: built on, laid out,
not land, or a quarter of it not to be stood on), no further out than
`0xe0`, with the radius going from one quarter's to the next across it.
When the count changed, each guard, the last strung first, takes the
nearest free place (or a drawn one). Each is set slowing to a stop and
sent straight to its place when not within `0xc` of it; not there, it is
at 1.

**The post goes** when its order is let go by the last who held it
(`0x4364d0`, which removes the thing at an order's `0x04`). One who dies
lets go of its orders as it goes (`0x436ca0`, from `0x4d4b50`), so the
post of the last guard is removed just before the guard is, and its
slot is freed first.

### Off its feet

A person thrown off its feet (flags of `0x10`: `0x400` in the air,
`0x2000` knocked) moves by its own speed (`0x4e6d00`). Thrown, it first
moves at its speed, height by its upward speed, which then falls by 32,
and no lower than the ground; come into a cell it may not go into (a
building, or a stone head's), it is backed out of it the way it came
without turning (`0x4e9be0` with 0), unless its row of movement has
flag 4 at `0x06` (row 19 alone). Off its feet on the ground, newly landed
from the air: coming down at 200 or more on a cell not sea it is hurt
by 700 (`0x5aa534`), at 100 or more a sound plays; it is posed
(`0x4d3ea0`: off its feet and no longer in the air, it is shown fallen
and no longer back to front, flag `0x8000` of `0x0c`), and dust
rises where it was (debris, type 7 model 3, set up at `0x50c380` with 4
on the count and speed 20, so it rises 10 a turn and draws nothing from
the game's seed). Then it is pushed down the slope (`0x4ebc20`, the slope of
`0x4ebd10`, nothing within `0x4c` of level), slowed, where it may stand
(the bitmap at `0x96aa74`, which knows of no buildings), by 28 in a cell of land all over and by 72 in
any other, the sea among them (the `i16`s at `0x14` and `0x16` of its row of movement, by
whether the cell's kind has any of flags `0x3e` at `0x5aa328`; red's shaman thrown into the sea in
`celebrate-fire` shows it), and moved, heading the way it moves (or the other
way, shown back to front). In the air it falls, slows by 2, moves and
spins by `0x93`. It finds its feet (`0x4e9160`) on the ground where it
may stand (the bitmap at `0x96aa74`, which takes in the sea, and a
building there makes no difference) at speeds
no more than its pace and a quarter (column 0 of its row of movement,
`0x30`; the built-in table has 48 for a warrior's, row 14, but the
warriors of map 84 get up at the 59 of their speed in the balance file,
so it is taken to be filled from there); or, knocked off its feet in a
fight or a melee (flag `0x8000000` of `0x14`), wherever any of the nine
cells about it is not land all over (`0x44ebe0` with 1), even in the
air, as the brave of `fire-back` does on turn 109. Then it is off its
feet no longer and the flag goes, and if it was knocked, posed; else it
settles and goes into its default state. One on its feet that is still marked in the
air when it moves on the ground (thrown, and come down in the throw)
raises dust the same way, and takes no hurt.

It finds its feet before it is moved: `0x4e9160` is handed where the
turn takes it, and the thing is put there only afterwards (`0x4e76d0`).
So what the default state sets out from is where it was, and a route
asked for then starts in that quarter. This is seen of one that came
down from the air. One thrown about on the ground by a jolt, as a
preacher of the level 21 script test is on turn 642, sets out from
where it comes to; why is not known.

A person on its feet that the ground under it has been jolted (flags
`0x2004` of `0x0c`, as Earthquake and Volcano leave them) loses its
footing at the start of its turn (`0x4e9050`) if the ground where it
stands is too steep, by the map of steep ground alone: a building there
makes no difference. Forgetting what it knew of going round things
(`0x4e9b40`), as it does then and on many other changes, also takes off
flag `0x20000000`: it is no longer getting out from among a building's
cells.

One off its feet (flag `0x80000` of `0x0c`) is shown, wherever its
drawing is chosen by group (`0x4d3ea0`, `0x4d3ff0`, `0x4d4ee0`,
`0x4d4f40`, `0x4d5010`), flying through the air (group 12 of
`0x5a6d50`: frame `0x98`, `0xf8` for a wild man and `0x1e8` for the
shaman) while airborne (`0x400` of `0x10`), and otherwise fallen (group
2: `0x128`, `0xf8` and `0x248`), no longer back to front (flag `0x8000`
cleared).

A person fidgeting (`0x7e`, the frames of the idle it shows times one
more than the byte at `0x5a6afb` of its drawing's speed row: 8, 9 and 7
for frames `0x180`, `0x188` and `0x190`; twice that for a firewarrior,
whose drawings are of row 18, slowed by 1, as each of them is, so its
swings and blows in a melee take twice as long too) counts down after
the check for new orders and is posed at 0. Meanwhile it turns by the difference over
what is left toward its aim, and does not turn at once. The difference is
taken in 16 bits and the heading is not brought back within a turn, so a
heading left outside one by an earlier fidget turns the short way
(`cast-armageddon`).

### Life

**Burning.** A person of a tribe with turns left to burn (`0xa4`) smokes
at the end of its turn, after looking for work (`0x4d9200`): debris
(model 3, of no tribe, its set-up giving it 4 on the count and speed
20) is made `0x10` above it, held (flag `0x4000`), and with 9 or more
turns left a glow (model 10) beside it, held too; then a turn less is
left. That is all `0x4d9200` does.

Every turn, after its state's code, a person looks to its life
(`0x4d43a0`), but not in states 2, 3, 22, 24, 27, 28, 37, 40, 42 and
44. First, on its feet, no higher than the ground and where there is no
ground to stand on (`0x4eeff0`, `0x44f980`), it drowns: state 2, which
stops it and makes a splash (type 7, model `0x41`, of its tribe, there
for 16 turns; `0x4d295f`). But for the wild and angels, whose flag
`0x800000` of `0x10` (set as anyone is made, `0x4d5920`) is cleared as
they are made (`0x4d23d0`), one in a vehicle (`0x9f`) is spared, and so
is one on a cell of the shore (flag `0x3c` of its kind's row at
`0x5aa328`) with flag `0x1000000` of `0x10`: set as it gets out of a
vehicle (`0x4659d0`) and cleared once it stands where there is ground
(`scenarios/boat-wait.jsonl`, turn 238). Then, not off its feet, with no life left it dies (state 3, which sets its life
to 0). Going into state 2, 3 or 27 sets flag `0x100000` of `0x0c`: past
saving, the person is not put in its default state again by a new order
(flag `0x10`, `0x4d42a0`) or by finding its feet (`0x4e9160`), nor set
on fire when scorched. Every eighth world turn (`0x89d188`, counted before the things
take their turns) a kind with flag 8 gets back 4, or 6 for warriors and
firewarriors, 32 for the shaman, up to its most.

**Drowning.** Going into state 2 stops the person (`0x4ef100`: flags
`0x80` of `0x10` and `0x10002` of `0x0c`, speed 0). Flag 2 of `0x0c`
lets it sink below the ground: the steps that move a person
(`0x4e6d9f`, `0x4e7b07`, `0x4e9611`) leave its height where it is
rather than lifting it to the ground, so one thrown while drowning
falls on through the sea floor. Going into any state takes the flag
off again (`0x4d27eb`). On its turn in state 2 (`0x4d5b60`) it turns
to its tribe's player (`0x4eec80`) and drifts `0x28` along
(`0x4e6a70`): on a shore cell the way of the cell's kind out to sea
(`0x465580`, the column at `0x5aa329` of the kind's row), on any other
the way it faces turned by half a turn. The cell is the one its kind
was given when it was last set up (`0x8a03f0`), not what the heights
say now: a quake that has just sunk the land round it leaves it
drifting along the old shore. Then (`0x4ef140`) if the place it has
come to is ground by that kind (`0x44f980`), it goes into its kind's
default state (the shaman into 39 in Armageddon); otherwise it sinks
by 16 (`0x06` of its kind's row in the people table at `0x5a7064`, the
same for every kind), and at -256 (`0x08`) or deeper it dies (state
3). In `scenarios/cast-quake-huts.jsonl` two braves bounced into the
sea by the split go under on turn 163, drift for two turns, and come
up on land that has risen under them; one is thrown on the way and
ends 384 under the ground, from where the walking step lifts it the
turn after.

The soul of one of a tribe's people who fell on land (`0x4eeff0`: not in
the sea) does not rise at once. Stage 0 (4 turns), it falls; 1 (`0x80`
turns), it lies on the ground; 2 (3 turns), it fades, and each turn of
that over the sea (`0x44f980`) makes a splash (type 7, model `0x41`,
on the ground there). Then it rises as a
wild man's does. What the person carried is dropped as piles of wood once
the soul is `0x200` above the ground (not ported). Done waiting, a
shaman's comes back at her tribe's site (see below); any other's goes
when there is no room for a wild man to come back in its place.
One still off its feet as its soul rises (`0x4eeff0` looks at that
first) counts as having fallen on land, whatever is under it.

Checked with `pop-oracle turns` on `fight-braves`: a warrior of the
blue tribe set upon by red braves near their huts, the melee, joiners,
deaths and souls over 400 turns, and with `play`.

## Spells

### Casting

Packet `0x6e` (`a` = the spell's model, with `0x80` set to cast it; `b`
= the point) tells the tribe's shaman (the tribe's `0x89d`, unless bit
`0x80` of her `0x10`) what to cast and where: the point goes to her goal
(`0x4f`), the spell to `0xa8`, and she goes into state 38 the way any
state is entered (`0x4ed640`, `0x4d2740`), so with a new speed. Its
entry clears her waiting order (bit `0x10` of `0x0c`) and begins stage
0.

**State 38**, going to cast (`0x4df670`):

* **0**, on her way. Newly begun, she draws a speed (`0x4d6660`, as for
  walking) and is sent straight to the goal (`0x4e9dd0`; with something
  at `0x9f`, by route instead). Every fourth turn of hers (`0x2e`) she
  looks whether she is near enough (`0x4c24f0`); if so the stage
  becomes 2 with bit `0x80` of the spell, 1 without.
* **2**, casting. Newly begun, if the spell may be cast (`0x4c29a0`)
  and has a charge (`0x4c2b40`), a spell (type 11, its model the
  spell's) is made on the middle of the two-cell square of the goal
  (`((byte & 0xfe) + 1) << 8` of x and of z), at the ground's height
  there; the tribe's `0xa09` is set to her cell (not ported); one charge is taken
  (`0x4c2b60`) and one of the high four bits of the charges' byte, if
  any (`0x4c2a50`). Making the spell puts her in state 22 (below), and
  she then counts 8 (`0x70`), one already this turn. (Were the count
  to end in this state, the stage would become 1.)
* **1**, done. Newly begun, with an order where her queue is she counts
  8 at speed 0; without one she rests in the cell she stands in
  (`0x402e70`), goes into the default state of her kind there and then,
  is stopped, sent to where she stands and turned to her heading
  (`0x4d3e00`), and the count of 2 goes on in that state. At 0 she goes
  into the default state.

**Near enough** (`0x4c24f0`, with no special mode): the tribe has a
shaman, not in state 22 or 3, the tribe's wait (`0xc5e`) is 0, she is
not in the air (`0x400` of `0x10`) nor has bit 1 or 2 of `0x0c` (not
understood, not ported), and for a
computer player the tribe's `0x5bd` is 0; and her distance (`0x4503f0`)
to the point is no more than her reach (`0x4c2e30`). The reach is the
spell's (the `i32` at `0x1e` of its row, which the balance file sets
from `SP_W_RANGE_<name>`: Blast's 2048 is 3072 as the game comes, and
Burn has none there) times a factor by her height, interpolated between
the `i32`s at `0x5aa538` for each 128 of height, over 256, and the
last's from 896 up. Built in they are all 256; the balance file has
them as percentages (`ALT_BAND_0_SPELL_INCR` to `_7_`, 80 to 150 by tens
as the game comes), turned into 256ths as its other percentages are. From a guard tower (bit `0x80` of
`0x0e`, the building of her cell a tower in state 2) a third more.
Land bridge (12) is not near enough either (`-3`) when the cell of the
point is sea (bit 2 of its kind's row at `0x5aa328`), or when her `0x9f`
is set (not understood, not ported).

**The spell** is set up by `0x4c14c0` (and `0x4c1b80` for models 1 to
21): its state is its model, `0x6c` (x, z) and `0x70` (height) where it
is. With a shaman, she goes into **state 22**: its entry (`0x4d2740`)
stops her (speed 0, the velocity along x and z 0 and upward no less
than 0) and counts 10; she is turned to the spell (`0x586074` of the
difference), her heading, the angle shown and, if she aims by a
direction, her aim. The spell begins stage 3. A tribe a person plays
(`0xc1f` not 1) then has to wait 12 turns to cast again (`0xc5e`,
counted down for every tribe in play at the start of every world update,
`0x461510`). Also the tribe's count of casts of the spell
(`0xc26 + model`, for models below `0x16`) goes up, and the computer
players take note of a human's cast (`0x4f3ef0`), not ported; and a tribe a person does not play
(`0xc1f` not 2), with flag `0x40000` of `0x596`, counts the casts of the
spell (`0x89d706 + 4 × model`) up to the most charges it can have, and
if its bucket was not emptying (`0x89d708`) it starts to, from its size
times 64 (`0x4f20b0`). A cost handed to it (`0x892443`) is taken from
the tribe's mana (`0x41a4f0`), unless bit 8 of `0x93d`.

In **state 22** (case 21 of `0x4d32b0`) she counts down; at 0 she is
stopped as at its entry, sent to where she stands (`0x4e9dd0`), and,
with a spell at `0xa8`, rests in her cell and turns to her heading;
then she forgets going round things (`0x4e9b40`) and goes into the
default state of her kind (`0x4d3e30`).

A spell's turn (`0x4c1940`, `0x4c1d10` for models 1 to 21) removes it
when its tribe has no shaman (unless the tribe's `0x93f` has bit 8). A
spell whose row has flag `0x40` at `0x1b` follows the thing it is cast
at (`0x6a`), if any. In stage 3 it counts 6 (`0x68`) and then sends its
shot (`0x4c21e0`, the shot's model at `0x27` of the spell's row, only
Blast's ported): the spell keeps where it set off from (`0x72`, `0x76`),
what it was sent at (`0x57`), the shot's slot (`0x68`), and goes to
stage 2. The shot lifts the shaman 48 (`0x30` onto her height), unless
she has something at `0x9f` or stands in a building's cell
(`0x40a3f0`); she then falls as anyone in the air does. If no shot is
made the spell is removed. In stage 2 it waits while its shot is there.

Sending the shot, the spell's `0x57` (and `0x5b`) gets where it is cast
at, and the shot is made where the caster stands. For Lightning (3) the
place the shot goes to and the spell's own are first moved `0x600`
towards the caster (`0x4e6a70` at the angle from there to her,
`0x586074`), and both heights, the spell's `0x5b` too, are `0x400`
higher. A shot of model 1, as all but Blast's are, is set up
(`0x4bab10`) as the shaman's for a stone of her site: speed 1400 over 20
steps, its puffs lasting 4 turns (`0x7f`), and nothing to make where it
lands. It is given what the spell was cast at (`0x98`), and follows it
(bit 4 of `0x6e`, see "Shots") when the spell's row has flag `0x40` at
`0x1b`: a Lightning cast at a person sets off for the place short of her
and above, and from its next turn on goes for her.
Once the shot is gone, unless the spell's row has `0x2f` set (Burn,
Blast, Lightning, Whirlwind and Plague) and a shielded person (bit
`0x8000` of `0x14`) not of the spell's tribe is in the cell of its place,
the spell makes the effects of its row (`0x28` to `0x2c`, 0 for none) at
its place and height (`0x6c`, `0x70`) with its `0x57` given to each.

With such a one there (the first in the cell's list), the shield sends
the shot off again (`0x4c1fe4`): a new shot of the spell's model, of the
shielded one's tribe, from the spell's place and height (`0x60` above,
as ever) to `0x1000` from there the way drawn (`rand & 0x7ff`) at the
same height, at no thing. The spell keeps it as it kept the first and
waits for it in stage 2, to look again where it comes down
(`cast-armageddon`, a Blast at a shielded shaman). Model
24 is made at where it set off from instead, and model 20 is given that
place. Then the spell is removed. See "Effects" for Blast's.

## The reincarnation site

A shaman's opening order (kind 18; `0x433a10`) makes her tribe's site
where she stands. Its stages, by the same byte and flag as a state's:

* **0.** Just begun: she is no longer held, draws a speed, and is sent to
  the order's place. Once within 120 of it on both axes, stage 1; but
  if bit `0x10000` of the tribe's flags (`0x93d`) is set the order is
  done there and then, the site made where it was. A computer player's
  script sets that bit (command `0x88`, below "The scripts").
* **1.** Just begun: speed 0 and 12 on the countdown. At its end,
  stage 2.
* **2.** Just begun: 10 on the countdown, and she is held still (flag
  `0x4000`). The lie of the land is taken: the mean height of the cells
  of a square of ten by ten that starts three cells before hers on both
  axes, each cell counted by the corner it is numbered by, plus 10; it
  is kept in the tribe's record. If she is near enough to the place, a
  levelling (see "Effects") is made there at that height, rounded as a
  levelling's is, and its slot kept as the thing she is at work on. It
  also gets bit 0 of `0x76`, which has it turn wild men to the tribe.
  Then every turn, while she is near enough: her height is set to the
  ground's, and the countdown runs; at its end she goes to stage 3 as
  soon as the thing in that slot is gone. Not near enough, she is back
  in stage 0.
* **3.** Just begun: the site in the tribe's record becomes the order's
  place and its height the rounded lie of the land; the cells round the
  old site lose the tribe's mark and those round the new get it
  (`0x44ff80`, below); 8 on the countdown. Then, on every other turn of hers,
  she calls up a stone: for countdown `n` the cell is the site's plus,
  for 8 down to 1, (-2, 2), (-3, 0), (-2, -2), (0, -3), (2, -2), (3, 0),
  (2, 2), (0, 3). She is turned to face its middle at once, a shot (see
  "Shots") is made there that sets off from where she stands and is to
  raise stone `n - 1` in that cell, and the countdown goes down. On the
  first such turn with the countdown at 0 the order is done: she is no
  longer held and the tribe's flag 2 is set.

Done, she rests in the cell of the place, which she is in; see state 17
under "Followers". On map 84 that is on turn 51 or 52.

**The cells about a site** are marked by `0x44ff80(site, tribe, on)`:
for every cell of rings 0 to 3 round the site's cell, the nine cells of
the square round it that no building or shape has taken get the tribe
plus one in the low four bits of `0x0b` of their record, and flag
`0x10000` set if `on` is 1, else cleared. Taking the mark away is done
with tribe -1, which leaves 0 there. A building may not cover such a
cell, and the tribe's own mark counts as a building of the tribe for
whether a new one is near enough (see "May it stand there"). Not
recorded: `pop-oracle` marks the cells again for every tribe whose site
is made when it puts a turn together.

**Raising a stone** (effect model 7, made by the shot as it lands, with
the stone's number and place). The tribe's record has the slots of its
eight stones. If the one with that number is standing it is removed, in
a burst (see "Effects") made where it stood. Then a new stone is made at
the place, its slot kept, and another burst made where it is, at the
height it then has, though no effect starts below the ground.

**A stone** is scenery model 12 (set up at `0x4a7d80`, turn at
`0x4a7eb0`), in state 6. It is put in the middle of its cell, at the
angle of the direction from the site to it, and the cell is closed to
walkers. It starts in stage 1, rising, and takes a turn of it as it is
set up:

* **1, rising.** Just begun: 16 on its countdown (`0x86`); its height is
  256 below the ground; 256 at `0x6c`, which is how much of it is still
  buried; and dust (effect model 51) is made at its foot. Every turn 32
  comes off what is buried, it rises by 16, and the countdown goes down;
  at 0 it is in stage 0, flagged as jolted.
* **0, standing.** Nothing, unless it is jolted (flag 4, see "Jolts"):
  then it is put at the ground's height.
* **2, sinking**, 8 a turn for 32 turns with dust of twice the life, and
  then it is removed. Armageddon puts the stones in this stage.

`pop-sim` does all of this but mark and close cells, which it has no
way to yet. On the opening of map 84, where two tribes do it, every turn
of both shamans, their 16 stones and what is known of the tribes comes
out the same.

### Celebrating

The player having won (see "Beaten" under "Tribes"), its people
celebrate: state 41, turn at `0x4e0af0`. Going into it (`0x4d2740`),
one not a shaman has flag `0x80` of `0x10` set and is let go of
(`0x445750`, the interface's), and it is at stage 0, begun, and has its
first turn there and then.

In a game of one player that is over, one whose orders run out
celebrates too rather than resting (`0x4e32a0`): with the player beaten,
once no more than one tribe is left, any of the people; with the player
the winner, the player's. The same is asked of one with no orders at all
(the routine of `0x432590` runs on to it with none), which otherwise goes
to rest.

What it is shown doing (`0x4d4040`, rows of
`0x5a6d50` by model) only goes by the drawing, but for one off its feet
on the ground, which is no longer shown facing backwards. `0xa8` is the
step, `0xa9` how many times it has chosen, `0xaa` a count, `0x70` a
countdown, `0x72` the leader it follows, `0x74` the next behind it in a
line, and flag `0x10` of `0x76` that the step is fresh. Each turn, by
stage:

* 0, as it begins: `0x87`, `0x72` and `0x74` are 0, it drops what wood
  it carries as piles (not ported), stops, and (one in a building's
  cells, `0x0e` flag `0x80`, comes out of it, `0x407490`, with no new
  order) goes to stage 8 if
  it is the shaman, else 7 in a vehicle (`0x9f`) or 1, the step 0 and
  fresh.
* 1, milling about. As it begins, step 0, fresh, `0x70` and `0xa9` 0.
  * Step 0, skipping: fresh, a count and `0x70` of a draw `& 7` and 8,
    and a speed drawn (`0x5a7b94`, doubled in a bloodlust).
  * Step 1, walking: fresh, a count of a draw `& 0xf` and 16, and a
    speed drawn and a third of it.
  * Step 2, cheering: fresh, it stops and has a count of a draw `& 0xf`
    and 16; every fourth turn (by its age) it turns to its tribe's
    shaman, if there is one.
  * The count goes down each turn. Skipping or walking, `0x70` goes
    down too; at 0, or as it set off skipping, `0x70` is a draw `& 0xf`
    and 6, and it turns (route given up) to where it rests (`0x68`) and
    a draw `% 0x58e` less `0x2c7`.
  * Walking with its count not run out, it looks through its cell for
    its tribe's celebrating: those milling about skipping or walking,
    one in stage 3, those in stage 4. With 6 or fewer in stage 4, and
    one in stage 3 or 3 or more milling about, it stops and goes to
    stage 4 (to join that ring) or 3 (to make one).
  * With its count run out it chooses a step. `0xa9` goes up; had it
    chosen 4 times before, or is nobody near, it chooses at random
    (`0xa9` back to 0): from skipping, walking on a draw `& 7` of 3 or
    less, else cheering; from the others, skipping. Otherwise those of
    its tribe milling about within 400 of it in the nine cells round
    its own are counted by their step, skipping and walking 1 each and
    cheering 4 (`0x5d4858`), and it takes the least (sorted from step
    0 up, a later one only if less). The step is fresh. A firewarrior
    then goes to stage 2 on a draw `& 3` of 0.
* 2, a firewarrior shooting into the air. As it begins, step 1,
  fresh. Step 1, fresh: speed 0, its drawing set (`0x4d4040`, row 15
  of its group; 12 or 2 sliding, as in stage 1), `0x70` the turns the
  drawing takes (its frames, `0x5a6afb` + 1, times a byte of the table
  at `0x59df44`), and it shoots (`0x51fbf0`) at the place `0x500` the
  way it heads (`0x5d`) and `0xc00` above it. `0x70` goes down; at 0,
  step 2, fresh. Step 2, fresh: its drawing set again, `0x70` is
  `0x10`; at 0 it goes to stage 1.

  A firewarrior's shot (`0x51fbf0`): a spy is seen again
  (`0x4da170`), then twice, for either hand, a shot of model 6 is made
  where it stands and set up (`0x4bbcf0`, handed the hand, the
  firewarrior, a thing to shoot at and a place): it faces the way the
  firewarrior heads, has a speed (`0x5f`) of `0x200`, and goes to the
  place (`0x76`, its height `0x7a`; a thing's place and its `0x1c` and
  `0x10` more, or a building's front on the ground). It is moved `0x60`
  a quarter turn to that hand's side, put no lower than the ground
  there (it starts as high as the firewarrior, so in a vehicle as its
  seat) and its `0x1c` and `0x10` higher, which is where it sets off
  from (`0x70`). Shooting from a vehicle, the vehicle bobs (`0xa0` 1). The second has a light (`0x4010b0`) and `0x7c` says
  what it goes for (1 a thing, 2 a place); each plays a sound and goes
  into state 6. The firewarrior then waits (`0xb2`) before it shoots
  again: `SW_FIRE_RATE` turns (`0x5aa46c`, 25 in the balance file as
  the game comes), `0x5aa474` in a guard tower (36; the file's
  `SW_BLAST_RATE_TOWER` is not its name: it is `SW_FIRE_RATE_TOWER`), shifted down by `0x5aa5b4`
  (2) in a bloodlust (bit 8 of `0x16`). At the start of each of its
  turns (`0x4d42a0`, for kinds with flag `0x40` of `0x5a7090`: only
  the firewarrior) the wait goes down by one; from 1 it goes to 0 only
  on a turn whose age (`0x2e`) is a multiple of 4.

  At a thing (`0x8a`), each goes for its place (a building's front on
  the ground, else where it is and as high), its `0x1c` and `0x10`
  above; the second (`0x7c` 1) hits it as it arrives.

  Its turn (state 6, `0x4bbf30`): it follows the thing it goes for if
  that is still there; else the place is raised to the ground. Within
  `0x407` of the place along x, z and in height and nearer than its
  speed, it arrives, at a sixteenth short of how far it is. It leaves a
  piece of debris (model 3) where it is, and goes its speed straight at
  the place (`0x4e6ac0`), no lower than the ground. Those of its tribe
  in the nine cells about it that are fighters (flag `0x80` of `0x5a7090`
  for the kind), not celebrating, not inside or held and not moving get
  flag `0x400000` of `0x10` (not ported). Arrived, at a place it plays a
  sound and is gone; at a thing it is put at its head first and
  `0x514410` does what it does to it: a building of the shot's cell
  that is the thing takes `SW_BLAST_DAMAGE` (`0x5aa470`, 100 as the game
  comes; `SW_BLAST_DAMAGE_TOWER`, `0x5aa478`, 400, from a shooter in a
  guard tower's cells, `0x40a3f0`, as in `tower-fire`) by `0x409200`, as
  the shooter's tribe's doing; but for a shot from a guard tower, a
  computer player's tribe notices it first
  (`0x4f1d00`): its shaman hit sets flag `0x1000` of `0x596`, and
  anything hit on its land (the tribe's bit of the cell's `0x0f`) with
  `0x80000` not yet set sets it and keeps the half cells, made even, of
  what was hit (`0x5bf`) and of the shot (`0x5c1`). Before that, each
  person of an enemy tribe in the cell (`0x416d70`: not of none, not
  allied) loses 100 life (`0x4da080`; twice in a bloodlust, `0x5aa5ac`,
  bit `0x80000` of the shot's `0x14`) as the shooter's tribe's doing, is
  noticed by its computer player, and is marked (flag `0x10` of `0x0c`,
  the bit that also says it has a new order);
  one killed gives the shooter's task credit (`0x4f3190`). A vehicle of
  another tribe's loses 100 (`0x466f00`, but not with bit 4 of
  `0x895da7`); a tree (flag 4 of its row at `0x5a79c6`) not yet so gets
  `0x65` 1 and `0x61` the cell, to be drawn shaken (see "How a thing
  looks"; not ported). A person it went for, if
  found there so, loses besides `0x5aa470` (`0x5aa478` from a guard
  tower) times its kind's 256ths (the short at `0x1c` of its row,
  `0x5a708c`: 256, but 25 for the angel of death; a shaman in a vehicle
  by her `0x6c` times `0x5aa5e8`, not ported), over 256, twice in a
  bloodlust, is noticed, gets out of a vehicle it dies in (`0x466c80`),
  and turns on the shooter as a firewarrior (`0x520610`, below) or the
  angel of death does (`0x4de570`, below). Last, everyone in the
  cell with the mark, struck or with a new order it has not begun, has
  it taken off: one whose new order so loses it goes on as it was, and
  until it begins the order (`0xa7` still 0) counts as idle for its
  tribe's mana. One that may be pushed (bit `0x100` of `0x10`: all but
  those inside a building, whom the wave passes by) is thrown, unless it is alive and in a
  vehicle (which is marked shaken, `0xa0` 1, not ported) or of a kind
  with flag 2 at `0x5a7091` (the warrior and the shaman), when its
  upward speed is only set to `0x24`: flags `0x2000`
  and `0x80000` of `0x0c`, `0x8` of `0x14`, pushed `0x40` (`0x4e93f0`)
  the way from the shooter (`0x88`; or the shot) to it, `0x6e` faster
  up; and it is posed (`0x4d3ea0`). The shot takes this
  turn in step 3 of the turn loop, not with the things: the end of
  turn count (`0x4ecac0`) puts it on the list at `0x890360`
  (`0x4ed1e5`), so it first moves in the turn after it is made, after
  every thing's turn, and the oldest shot moves first.

  A firewarrior **turns on its shooter** (`0x520610`) if it is alive,
  not waiting to shoot again (`0xb2` 0) and in a state with bit 8 at
  `0x5a6f7a` of its row (10, 17, 18, 19 and 43), in state 10 under an
  order whose kind has flag `0x40` at 8 of its row (walking, building,
  fetching wood, going in, laying wood, guarding, attacking, fighting,
  boarding and patrolling): it gets bit `0x10000` of `0x14` and the
  shooter at `0x72`. At the start of its turn it forgets both once the
  shooter is gone (`0x4d32b0`). When it finds its feet from the shot's
  throw (`0x4e9160`) the bit goes, and if it may shoot the shooter from
  there with two half cells more than its reach (`0x51f990` with 1),
  is not waiting to shoot again and is not past saving (`0x51fcd0`),
  it goes into state 36 instead of its default state; otherwise it
  stays in the state it was in. State 36 (`0x4df220`): with the
  shooter gone it goes to its default state; at stage 0 it turns at
  once to face it; at stage 1 it stops, is shown shooting and shoots
  at it once as when it fights; at stage 2 it waits as long as that is
  shown, then goes to its default state. In `fire-back` red's
  firewarrior, shot and thrown on turn 7, shoots back on turn 14.

  The angel of death shot at (`0x4de570`) counts it as a turn blocked
  (`0x7b`, up to 200). Unless the shooter is inside a building other
  than a guard tower (bit `0x80` of `0x0e`, `0x40a3f0`), its own life is
  below 3, it is spent (bit 1 of `0x93`), or it is at stage 1, 7 or 8,
  or at stage 6 swooping or pulling up (`0xa8` 1 or 2), it goes for the
  shooter: unless the one at its `0x72` is a firewarrior already, the
  shooter goes there and it begins stage 6 afresh. In `angel-fire` a
  red angel shot on turn 14 by a blue firewarrior turns on it, takes it
  up on turn 56 and lets it fall.
* 3, a ring. As it begins, a count of a draw `& 0x1f` and 40, a way
  `0x70` of a draw `& 0x7ff`, and a speed drawn. Each turn those of its
  tribe celebrating in its cell in stages 3 and 4, it too, are spread
  evenly round the middle of the cell, `0x80` out, from that way, in
  the order of the cell's list: one more than 11 off its place on
  either axis goes straight there (`0x4e9dd0`), slowing to a stop and
  turning at once, with a speed drawn if it has none; one there stops
  and is turned at once to face the middle. Six or more, and it goes to
  stage 5; none, and the count is 0. Every eighth turn the way turns by
  `0x5b`. Its count run out, stage 1.
* 4, joining a ring in its cell: with no stage 3 there, or 7 or more in
  stage 4, it goes to stage 1; as it begins, a speed drawn.
* 5, leading a dance. As it begins, `0x70` of a draw `& 0xff` and 256,
  the step 0, fresh, `0x74` 0. The steps (`0x5d4868`): 0 for 11 turns,
  the line following and the leader turning; 1, 2 and 3 for 2, 2 and 4.
  Fresh, the count is the step's; it goes down, and run out the next
  step is fresh. Fresh, it takes the new step (`0x4e2610`: 0 walks, at
  `0x28` leading and `0x50` in line; 1 stands; 2 and 3 clap), and on
  step 0 turns (route given up) to its heading and a draw `% 0x471`
  less `0x238`. Then along its line (each naming the next at `0x74`),
  while each is celebrating at stage 6: fresh, it takes the old step;
  on a step the line follows, it goes straight to `0x60` from the one
  ahead, the way from that one to it, slowing to a stop and turning at
  once; otherwise it is turned at once to the one ahead. With the whole
  line so, as it began and every eighth turn, those of its tribe in
  the cells of the line milling about, shooting or in rings go to stage
  6 with it as their leader; else `0x70` is 0. `0x70` goes down, and at
  0 it goes to stage 1, `0x74` 0.
* 6, in a line: as it begins it goes on the end of its leader's line,
  unless it is in it already. Once the leader no longer leads (stage 5)
  it goes to stage 1, `0x72` and `0x74` 0.
* 7, in a vehicle: as it begins it is shown as group 3 of `0x5a6d50`
  has it (`0x5a6d86`; not kept). Every fourth turn of its (`0x2e & 3`
  0), if its tribe has a shaman (`0x89da65`), its route is given up and
  it aims at her (`0x57`, flags `0x1080`). Once out of the vehicle it
  goes to stage 1, step 0, fresh.
* 8, the shaman: as she begins she stops and `0x70` is 0. `0x70` goes
  down, and at 0 it is a draw `& 0x1f` and 32 and she turns (route
  given up) a way drawn `& 0x7ff`.

Checked with `pop-oracle turns` and `play` on the long angel run, where
blue wins on turn 1935 and celebrates to turn 2700.

## Building

A building is laid out as a *shape* on the ground, a thing of its own
(type 9, model 1). The braves told to build it gather there, and the
shape shares the work out among them: fetching wood, levelling the
ground, clearing what stands in the way. When nothing is left wanting it
makes the building, and the work goes on on that.

### Footprints

`objects/SHAPES.DAT` has 64 records of 48 bytes and then the cells of
every footprint, a byte each, row by row along x. A model in the object
bank names four footprints, one for each way it can face.

| Offset | What |
| --- | --- |
| 0, 1 | Cells along x and along z |
| 2, 3 | The cell the building is placed by, in half cells from the footprint's first |
| 4, 5 | The *front*: where its builders gather, before the door (`0x4ba130`) |
| 6, 7 | The *yard*: where the wood for it is laid down (`0x4b9fc0`) |
| 8 to 16 | Three places on the building, each across, up and along (`0x404540`; see "The guard tower" and "Smoke") |
| 17 to 25 | The three places a hut's add-on can stand in, each across, (unused) and along |
| `0x2c` | Where its cells start |

The front and the yard are in steps of 64 units from the corner of the
footprint's first cell. In a cell's byte, 1 says the building covers the
cell, 2 that the cell's own corner is brought level for it, 4 that the
cell has to be clear of trees, `0x20` that it is the cell before the door
and `0x80` that it lies in the water (for the boat hut).

The small hut facing 0 has footprint 39: five cells by five, placed by
(4, 4), front (17, 28), yard (20, 6), and the cells

```
04 04 04 04 04
04 03 03 03 06
04 03 03 03 06
04 03 03 03 06
04 06 26 06 06
```

so it covers three cells by three, and the sixteen corners of those are
levelled.

### Laying one out

Packet `0x0e` (see "Command packets") gives the model, the way it faces
and a cell in half cells. `0x4b9a20` looks whether it may stand there
(see "May it stand there" below), and `0x4b9190` makes the shape:

* Its footprint is the one its model (the first tribe's, the first look)
  names for the way it faces, and the first cell of the footprint is the
  cell less the footprint's placing cell.
* The shape is made at `cell << 8` on both axes, and its set-up
  (`0x4b8220`) keeps that at `0x49` and `0x4d`, where the building will
  be put by it, and moves the shape to the middle of its footprint: the
  first cell, made even, `<< 8`, plus `0x100` times the footprint's width
  or depth.
* Its height, at `0x41`, is the height the ground will be levelled to. It
  is the mean (`0x44fd80`, a whole number, rounded towards nothing) of
  the heights of the corners its footprint has levelled (the cells with
  bit 2), taken to the nearer multiple of 64, down when half way, and
  kept between 64 and 1024. Models 13 and 14, by the water, get 1, and
  model 10 none. With bit `0x40` of the byte at `0x89c66a` set, which no
  recording has, it is the height of the ground at the shape's yard
  instead, rounded the same way.
* Every cell the footprint covers gets the shape's slot in the low ten
  bits of the `u16` at 8 of the cell's record, the tribe's number plus
  one in the low four bits of the byte at 11, and flags `0x410`.
* The people the player has picked are told (`0x4ba9b0`), the oldest
  first, if the tribe's count at `0xc5c` is 7 or less; then the count
  goes up. It counts the buildings laid out one after another for the
  same people, and packet `0x7a` starts it again. When it is 0, each has
  the order it had taken away (which takes it out of a group, with a draw)
  and gets flag `0x10` at `0x0c`, which has it drop what it is doing on
  its next turn. Each then gets an order of kind 6 at the count's place
  in its queue, with the shape's slot and the cell of the shape's front
  for parameters; at 0 that is the first place, in a queue emptied.
* Then (`0x4e3300`, handed the shape's position and 4) everyone in the
  cells from four before the shape's cell to three after it, on both
  axes, row by row along x, whose state has flag 8 (states 1, 13, 17,
  18, 19, 21 and 30: standing about, resting, inside) and who is not
  dying (flag `0x100000`) is put in state 35, whatever its tribe. As
  read, that takes in those just picked if they stand there: they keep
  their new order and take it up on their next turn.

What a shape keeps, besides what every thing does:

| Offset | Size | What |
| --- | --- | --- |
| `0x68` | 2 | The first cell of its footprint, in half cells |
| `0x6a` | 2 × 20 | The slots of its workers, each in the place it took |
| `0x92` | 2 | The slot of the building, once it has been begun |
| `0x96` | 2 | The wood brought for it, a hundred to the log |
| `0x9a` | 1 | How many workers it has |
| `0x9b` | 1 | Its footprint |
| `0x9c` | 1 | Bit 1: a worker has gone from one stage to another since the work was last shared out |
| `0x9d` | 1 | How many times it has been found with no workers |
| `0x9e` | 1 | The model of the building |
| `0x9f` | 1 | Which way it faces |

What building takes is in a table of rows of 76 bytes at `0x5a7228`, one
for each model of building:

| Offset | Size | What | Small, medium, large hut | Tower | Temple | Trainers | Boat, balloon hut |
| --- | --- | --- | --- | --- | --- | --- | --- |
| `0x12` | 2 | The fewest workers that get any work | 1 | 1 | 1 | 1 | 1 |
| `0x14` | 2 | The most workers | 6, 8, 10 | 12 | 20 | 16 | 16 |
| `0x16` | 2 | Fewer workers than this, and one standing idle near may join | 4, 6, 8 | 9 | 14 | 12 | 12 |
| `0x18` | 2 | The wood to have before it is begun | 100 | 100 | 100 | 100 | 100 |
| `0x1a` | 2 | The wood it takes in all | 300 | 500 | 800 | 800 | 500, 800 |
| `0x1f` | 1 | How many level the ground at once | 6, 8, 10 | 8 | 16 | 11 | 8 |
| `0x22` | 2 | How far from the front the workers spread out | 256 | 32 | 512 | 512 | 256 |
| `0x42` | 2 | How much a corner is dug at a go | 40, 24, 24 | 24 | 24 | 24 | 24 |

(The trainers are the spy's, the warrior's and the firewarrior's, in the
order of their models.) The wood a building takes in all is not what the
executable has in the table: starting up, the game puts the numbers of
its balance file, `constant.dat`, in their place (`P3CONST_WOOD_HUT_1`
and so on), and those are the ones given here. The same goes for the
wood of trees and what a person carries, below.

Each name of the balance file goes with the address it is written to
(`0x5a7xxx`, the `i16` at `0x1a` of a row for the wood). `WOOD_BOAT_1`
goes to the boat hut's row, but `WOOD_AIR_1` to the row after the
balloon hut's (model 16), so the balloon hut (model 15) keeps the 1100
built in: its shape shows a quarter more built at 300, 600 and 900 of
wood, as the build-balloon run has it.

### May it stand there

`0x4b9a20(cell, model, facing, tribe)` says whether a building may be
laid out. The tribe's buildings and shapes (counted at `0x925` and
`0x929` of its record) have to be fewer than 80. Then the cells of the
footprint are gone through row by row, and it stops at the first cell
that will not do:

* A cell the building covers (bit 1) has to be fit for it
  (`0x44ee50`, below), handed what the footprint says of it but for the
  lowest three bits.
* A cell with bit 4 may not have anything on it that nothing is built
  over (`0x44fa50`): scenery whose model has flag `0x200000`, looked for
  only if the cell has flag 2 (scenery that fills it). That is the stone
  head, the stones of a site, the portal and models 15, 16, 18 and 19.
* Unless the model is 4 (the guard tower), 10 or 11, some covered cell
  has to be *near* the tribe (`0x44eca0`): on the square ring of cells
  `NEAR_BLDG_CELLS` + 1 round it (3 + 1 in the balance file; 1 built in)
  there is a cell that a building of the tribe has taken, which is not
  model 10 and is finished or of a model with bit 1 of its byte at
  `0x5a7271` (the medium and large huts), or a cell about the tribe's
  reincarnation site (flag `0x10000` and the tribe plus one in the low
  bits of `0x0b`; see "The reincarnation site"). Only that ring counts,
  not the cells within it. For model 13 the ring `NEAR_BLDG_CELLS` + 3
  is tried as well.

With every cell done and the building near, its yard (the footprint's,
from its first cell made even) is looked at (`0x518200`): it is refused
if a building stands in the cell, if the cell has flag 4, if it is not
land all over, or if any of its four quarters cannot be walked on.
For model 10 neither the yard nor whether a cell failed is looked at
here, but as read the cell test itself never passes it, so it is never
laid out; that part may be misread.

A cell is fit (`0x44ee50`) unless:

* scenery that nothing is built over stands on it (as above);
* it has flag `0x10000` (it is about a reincarnation site, anyone's) or
  `0x4000000` (not known);
* a player who is not the computer has bit 4 of `0x895da8` set and the
  cell lacks flag 8: the fog, it seems, taken to be off;
* a building or a shape has taken it, unless the cell has flag `0x400`
  and what took it is the shape of another tribe's guard tower;
* but for model 10: the highest of its corners is more than
  `BUILD_ALT_DIFF2` (160) above the lowest (`BOAT_HUT_ALT_DIFF2`, 160,
  for models with bit 2 at `0x5a7271`, the boat huts); for the computer
  that goes for the eight cells round it too;
* a building or a shape has taken one of the eight cells round it,
  unless that cell has no building standing on it (flag `0x200`) and
  what took it is the shape of another tribe's guard tower;
* the footprint says no more of it than that it is covered, and it or
  one of the eight round it is not land all over. For a boat hut's cell
  at the water's edge (bit 8 of its byte in the footprint) `0x44ebe0`
  decides instead: the cell has to be land all over, with a cell that
  is not within two cells of it either way, and a refusal sets no
  reason bit.

Each refusal sets a bit at `0x93d` of the tribe's record, which is what
the player is told: `0x20000000` something stands there, `0x4000000`
and `0x8000000` by the cell's flags, `0x800000` taken, `0x10000000` too
steep, `0x1000000` not land, `0x40000000` unseen. Those bits are not
ported, nor are flags `0x4000000`, `0x400` and 8 of the cell.

Checked with `pop-oracle turns` and `play` on three scenarios where a
small hut is refused, each for its own reason, as the bits the original
sets show: `build-refused`, by the shore, for the land (`0x1000000`);
`build-steep`, on a slope, for the steepness (`0x10000000`); and
`build-far`, on flat land twelve cells from the site, for not being near
(no bit). Every turn comes out the same, and no shape is made. In
`build-hut` and `build-on-tree` the hut is let stand.

A shape that is jolted looks again (`0x4b8470`): at the start of its
turn, with flag 4 at `0x0c` set, it clears the flag and puts each cell
it covers to `0x44ee50`, its own having taken them counting for
nothing. If one is no longer fit, the shape is taken away as one given
up is (`0x4b9190` mode 3), and its workers find their order gone and
rest. The yard and nearness are not looked at again. A leveller clears
the flag on its shape after its own dig (`0x4974c3`), so that digging
does not set this off; a shape with a building only clears it
(`0x4b8bb0`).

### The order to build

Kind 6 (`0x495520`) is for braves only. A person told to build keeps the
shape's slot in `0x89`. Three more of a person's places are used by this
order and the like: the byte at `0xa8` says which part of a stage it is
at (the *activity* below), bit `0x10` at `0x76` that the activity is new
and has yet to be set about, and the byte at `0xaa` is a small count the
stages use each in their own way. Taking up any order sets the activity
and the count to 0 and marks the activity new. The `i16` at `0x78` is
the wood a person carries.

Outside the default state these three are driven by what shows a
follower at ease looking at its shaman (`0x4d6b10`), with random numbers
of their own, so they say nothing there.

The stages of the order, by the byte and the flag that a state's stages
go by. Whenever a stage names another to go on to, the person no longer
counts as walking in a group, and bit 1 at `0x9c` of the shape is set.
The order is done when the shape is gone.

**0, joining.** The person takes the first free place among the shape's
workers, if there is one within the most the model takes, and will rest
in the cell of the yard. On to stage 1. With no room for it, an order
to walk to the shape's yard (kind 3, `0x4b9fc0`; to a building's,
`0x4044b0`) is put in the first free place of its queue from where it
is (`0x436be0`, `0x436d00`), and the order is done; in level 3 two
braves of the computer's sent to a full shape at turn 2778 do so.
Where a building stands on a cell it would rest in, here or at stage 1,
it rests by that building's yard instead (`0x4044b0`): on level 21 a
site's yard falls on a hut's cells, and its builders rest by the hut.

**1, going there.** Set up: it will rest, when the order is done, in the
cell of the place 512 units from the yard, on along the way the shape
faces plus a quarter turn. It is sent, by route, to the yard if it
carries wood or the building is begun, and else to somewhere about the
front: the front moved a way along an angle (a draw, masked to a full
turn), as far as the model's spread, or half of that while there is no
building. It turns that way at once, and if it is `0x670` or more from
there on either axis it counts as walking in a group. Then, every other
turn of its age, it looks whether it is within `0x70` of where it was
sent on both axes; if so it lays down the wood it carries (`0x4d58c0`,
see "Laying wood down") and goes on to stage 2. The speed for the walk is drawn on the first
turn.

**2, waiting** (`0x4958f0`). Set up: the count at `0xaa` is 1; the
activity is 54 if the building is begun and the person is not standing on
a cell that a building or shape has taken, else 23.

* 23: the count is 0. New, it goes straight (not by route) to somewhere
  about the front, drawn as before, turning that way at once. Once it is
  within `0x70` (looked at every other turn, the speed drawn on the first
  turn): activity 4.
* 4: new, with no building begun, it stands, draws a count of 8 to 15
  turns and turns to face its tribe's player: towards the place `0x4000`
  behind what the player is looking at (the position at `0x24` of the
  tribe's record and the angle at `0x32`). Where the players look is
  therefore part of what the simulation goes by. With a building begun
  it draws 16 to 31 turns and turns to the front. Then each turn the
  count at `0xaa` goes down if it is not 0, and when the turns are up:
  activity 23 again.
* 54: by route to the yard; within `0x438` of it: activity 1.
* 1: by route to the yard; within `0x70`: activity 3.
* 3: to the front, by route if the yard is `0x138` or more away on
  either axis and straight otherwise; within `0x70`: activity 23.

Two of these look at only the low byte of a slot, so that a shape or
building in slot 256, 512 or 768 does not count: the cell taken under
the person, and the shape's building on setting up.

### The shape's turn

A shape that has no building yet (`0x4b8470`) first strikes off the
workers that are gone, are no longer in the default state, are at work
on something else or belong to another tribe. Then it counts the rest by
stage. Those at stage 2 are *free* if their count at `0xaa` is 0; the
others at stage 2 are counted apart.

Every 16th turn of its age, if it has workers, and bit 1 at `0x9c` is
set or someone is free or everyone is free or at stage 9, it clears the
bit and looks for what is wanting, in this order:

| Wanting | Stage | How many at once |
| --- | --- | --- |
| Wood: it has less than the model needs to begin | 7 | 1 |
| Level ground: some corner the footprint names is more than 1 from the shape's height | 8 | the model's levellers |
| No scenery in the cells it covers | 3 | 1, or half the model's levellers if any of it is a tree |
| None of its tribe there who is not a worker | 4 | 1 |
| None of another tribe there | 5 | 1 |
| No creatures there | 6 | 1 |
| None of its workers there | 9 | |

For each of the first six in turn, while someone is free and fewer are
at the stage than may be at once, the next free worker, in the order of
their places, is put to the stage, just begun. If after that everyone is
free or at stage 9 and workers stand in the covered cells, everyone is
put to stage 9. (And if everyone was at stage 9 and none of them stood
there, the first worker is put back to stage 2.)

If nothing at all is wanting and some worker is at stage 9 with activity
6, the building is made instead; see "Beginning the building".

A shape with no workers counts up at `0x9d` on every 128th turn of its
age, and at 51 it is given up (see "Giving a shape up").

### Levelling the ground

Stage 8 (`0x497030`). Each turn the flags for slowing to a stop and for
turning at once are cleared first. Set up: activity 4.

* 4, a rest: a count of 8 turns, standing. On every 32nd turn of the
  person's age it turns to a drawn direction. Then activity 7.
* 7, to a corner: turning at once. New, it draws a number and looks
  through the corners the footprint names, from that one on, for the
  first that is 2 or more from the shape's height; with none left it
  goes on to stage 2. Which corner it is goes in the count at `0xaa`.
  It goes straight to the place 128 units from the corner, diagonally in
  under the building: into the corner's own cell if the building covers
  that, else into the first covered one of the cells at -z, at -x and
  -z, and at -x. A speed is drawn. Slowing to a stop, once it is within
  `0x20` of there on both axes: activity 21.
* 21: a count of 3 turns, standing, then activity 28.
* 28, the dig: a count of 4 turns (as long as a brave is shown digging),
  then activity 9.
* 9: if it is still within `0x20` of its place, the corner's height is
  brought nearer the shape's by the model's dig, or all the way if that
  is as near (`0x44fde0`), and every thing in the nine cells round is
  told the ground changed, as for the levelling of a site. The person
  is put at the ground's height. A corner that is level now sends it to
  activity 4 for a rest and another corner; otherwise to 21 to dig
  again. If the ground has carried it off, it is sent back with
  activity 7.

### Clearing the ground

Stage 3 (`0x495d70`) takes away the scenery that stands where the
building is to stand. Which scenery, and how, the flags of its model's
row (`0x5a79c4`) say: flag `0x40` that it is in the way; then `0x80`
that it is pulled up (the plants, and model 24), `0x10` that it is
felled (the trees), and model 11 that it is taken up (a pile of wood).
Set up: activity 4 and 0 at `0xaa`. Wherever an activity names another
to go on to, that one is new.

* 4, standing: new, a count of 16 and nothing it is after (`0x72`); it
  rests as a leveller does, and then goes on to 10.
* 10, looking: on every 8th turn of its age it goes through the cells
  the building covers, in order, and the things in each for the first
  scenery that is in the way. Found, that is what it is after, and on
  to 11. Else it goes back to stage 2. (A person with bit 4 of `0x90`
  set would pass over all of it, which looks like a slip for the
  scenery's own byte; no person is seen with it.)
* 11: by route to what it is after, as stage 7 goes to wood; there
  (within `0x70`, every other turn), 21. With that gone, 4.
* 21, getting ready: with what it is after gone, 4. Else a count of 6,
  standing; then 20, 51 or 29 by what it is after. (Other scenery would
  leave it here.)
* 51, felling: new, it stands with a count of 20 for a brave (the byte
  at `0x5a707d` of its model's 50 bytes). Each turn: not within `0x70`
  of where it went, 10; with the tree gone, 4; carrying all it can, 1.
  Else the count goes down, and at 0 it takes what it can carry from
  the tree (`0x4a7860`, see "Fetching wood") and goes on to 1.
* 29, taking up a pile: not within `0x70`, 10; with the pile gone, 4.
  Else, if it has room, it takes what it can carry from it; then 1.
* 1: to the yard, as in stage 2; there, it lays down what it carries
  (`0x4d58c0`, as a follower at ease does; see "Laying wood down") and
  goes on to 4.
* 20, pulling up: not within `0x70`, 10; with it gone, 4. Else it sets
  the plant alight (`0x4a7b60`, see "Fire") and goes on to 13.
* 13, stepping back (`0x4393d0`): new, a count of 5, a speed drawn
  (`0x4d4f40`), its route given up (`0x4ea460`) and its aim the way
  opposite its heading (flags `0x80` and `0x1000`). Every turn it is
  shown back to front (flag `0x8000`), so that it walks away still
  facing the plant, and the count goes down. At 0 it stands
  (`0x4d4ee0`), is shown the right way round, its aim, heading and
  angle all its heading, and goes on to 4.

A tree takes a few fellings, a brave carrying 100. With 99 or less
left it is gone, and what it leaves behind is not in the cell's list,
so the shape no longer finds scenery there.

Checked with `pop-oracle turns` on `build-on-tree`, a small hut laid
out over a tree: the tree comes down with the levelling, three braves
fell it and take the wood to the yard, and the building is begun on the
same turn as in the original. Every thing, the land, the routes and the
searches for wood come out the same on all 700 turns. `build-on-plant`
does the same over a plant, which a brave pulls up on turn 416; it
burns, and everything, the fire and its smoke too, comes out the same
on all 500 turns in `turns` and in `play`.

Stages 5 and 6, which a shape gives out for a person of another tribe
or a creature on its ground, have no handler (`0x495854`, `0x495858`):
each returns 2 at once, so the worker is waiting again in the same turn.
A wild man standing on a site keeps one worker taken so over and over.

### Sending people off

Stage 4 (`0x496220`) gets the tribe's own people off the ground. A
person *stands in the way* if it is of the shape's tribe and is not in
state 10, or is in state 10 but is a preacher standing still (speed 0)
or carries out an order of kind 11 or 25 (`0x4df1c0`, also for state
33). The workers themselves, in state 10 with order 6, do not. Set up:
activity 4. Wherever an activity names another to go on to, that one
is new.

* 4, standing: new, a count of 12; it rests as a leveller does
  (`0x4391a0`), and then goes on to 14.
* 14, looking: on every 8th turn of its age it goes through the cells
  the building covers, in order, and the things in each, for the first
  that stands in the way. With none, it goes back to stage 2. Else it
  is sent by route (`0x4e9d80`) to the middle of that one's cell
  (position masked with `0xfe00`, plus `0x100`), and on to 15.
* 15: there (within `0x70`, every other turn, the speed drawn on the
  first, `0x439480`): 5.
* 5, looking about: new, a count of 16. On every 8th turn of its age it
  turns to a drawn direction, giving up its route, as a leveller's rest
  does on every 32nd; then it rests as a leveller does (so on every
  32nd turn there are two draws). Then 16.
* 16, sending: not within `0x238` of where it was sent, on either axis,
  14. Else it goes through the cells of rings 0 to 16 ahead of it
  (`0x49a2f0` in its mode 2: each ring begun at the cell in the
  direction of its heading, `0x5d`; see "Rings of cells") for the first
  cell that is not taken by a shape (flag `0x400`) and that people may
  be sent to (`0x4d55a0`): flags 2, 4, `0x200` and `0x4000` clear, land
  all over (the cell's kind is land, bit 1 of its row at `0x5aa328`),
  and nobody there in state 10 or 33 under an order of kind 24, nor a
  vehicle without flag 1 at `0x5a794d` (a boat; a balloon has it).
  People standing about choose their cells by the same test
  (`boat-beached-aboard`). With none, or no free order (`0x436c20`),
  activity 4. Else its own cell gets flag `0x4000`, and everyone in it
  that stands in the way (and lacks flag `0x1000000`, that of one
  picked; the looking at 14 does not mind it) is given a new
  order of kind 3, flags `0x20`, to walk to the middle of that cell
  (`0x438730`): its orders are taken away (`0x436ca0`), the new one put
  first in its queue (`0x436d00`), it forgets what it knew of going
  round things (`0x4e9b40`) and, unless it is dying, it is put in its
  default state, with the state it was in kept at `0x7d`. Then
  activity 4.

So the one sent off walks to a cell next to the building, in the
direction the worker happened to face, and goes to rest there. The
shape puts a worker to this stage only when one is free of wood and
levelling, so with few workers on ground that wants levelling the
people stand there until that is done.

Checked with `pop-oracle turns` and `play` on `build-send-off`: one
brave is sent to stand where five others lay out a small hut. It stops
to look up as the hut is laid out, and when the ground is level a
worker sends it off to the first cell beside the hut, after which the building is
begun. Every turn comes out the same in `turns`, and `play` keeps every
thing in its place.

### Fetching wood

Stage 7 (`0x496750`). Whenever the stage or an activity of it is new,
the person first sees to it that there is a search for wood for the
shape's yard (see "Finding wood"). Set up: activity 2. Wherever an
activity names another to go on to, that one is new.

* 2, starting out: with no building begun, straight on to 17. With one,
  it sets off (a speed is drawn) by route for the yard, turning that
  way at once, and within `0x70` of it (looked at every other turn of
  its age): 22.
* 17, asking: new, it stands, with a count of 8. One that carries wood
  goes on to 5. Otherwise, on every 8th turn of its age, it asks the
  search. Given a tree or a pile, that is what it is after (the slot at
  `0x72`), bit `0x1000` at `0x14` of the shape is cleared, and it goes
  on to 24. Given nothing, the bit is set, it turns to a drawn
  direction (giving up its route), and rests as a leveller does: a
  drawn direction on every 32nd turn of its age and the count down by
  one, to activity 27 when the count is used up. (Asking only every
  8th turn, that takes 64 turns.)
* 24, going to the wood: new, a count of `0x400`; it sets off by route
  for where the wood is, turning that way at once (the speed is drawn
  before the route is looked for), and tells the tree it is coming
  (see "Trees"); but if no way was found, activity 27. Then each turn
  the count goes down: used up, activity 50. Else, with the wood gone,
  50; within `0x70` of where it was sent (every other turn), 4.
* 4, taking wood: with what it was after gone, back to 2. New, at a
  tree (scenery whose model has flag `0x10`), it stands with a count of
  20 for a brave (the byte at `0x5a707d` of its model's 50 bytes); at
  anything else the count is 3. It rests as before, and when the count
  is used up it takes what it can carry from the tree (`0x4a7860`).
  With no building begun it goes on to 3. With one, to 1, or to 3 if
  it is within `0xf8` of the yard on both axes.
* 1: by route to the yard (as in stage 2); within `0x70`: 3.
* 3: to the front (as in stage 2); there: 5.
* 5, handing over: a count of 8, resting as before; then what it
  carries goes to the shape, as far as the shape wants more
  (`0x4a7860` again), and the person goes back to stage 2.
* 22, by the yard: new, if there is wood in the yard's cell, that is
  what it is after, and on to 24. Else it turns to its heading plus a
  draw (masked to `0x1ff`) less `0x100`, sets off, and has a count of
  3, which only goes down while it does not stand on a cell that a
  building or shape has taken; then 17.
* 27, at a loss: new, a count of 16; it turns to the yard if that is
  1025 or more away, else to a drawn direction. It sets off, and when
  the count is used up, or it is within `0x70` of where it was last
  sent: 17.
* 50, back with nothing: new, it sets off by route for the yard. Within
  `0x438` of it on both axes (every 4th turn): 17.

Wood changes hands in `0x4a7860(from, to, most)`: as much as the giver
has, the taker has room for, and `most` allows. A person has room up to
what its kind carries (`P3CONST_WOOD_BRAVE`, 100; the other kinds 0),
kept at `0x78`. A shape has room up to the wood its building takes in
all, kept at `0x96`.

### Laying wood down

A follower settling at ease (stage 4 of state 19, at the end of its
countdown), or one standing alone as it begins to (stage 8), puts down
what wood it carries: a pile (type 5, model 11, `0x4ed8a0`) for each
hundred, until it has none or no pile can be made. A pile is set up
(`0x4a6cc0`) with no owner, in the middle of the first cell of rings 0
to 15 round the person's (`0x4a8660`) that takes it: one of the sea, or
of land whose cell has none of the flags `0x606` (2 for some scenery,
trees among it, as last worked out: a reincarnation pillar made in play
does not keep a pile out; `0x200` a building; `0x400` a shape; 4, not read, taken
never to be set) and whose four quarters can be walked on, whatever
stands there. With none, the middle of the person's own cell. If that
cell is the yard of the building or shape on one of the four cells next
to it, looked at in the order z + 1, x + 1, z − 1, x − 1, the pile is
moved 200 towards that one (`0x4a8ce0`). Then a draw each moves it by
32 less the draw's low six bits along x and then z. It gets a log of
wood, and its block is put on the list of every search whose yard's
middle is within 16 cells of it as the crow flies (`0x494f50`), as far
away as a search's ring puts a block.

After its state's turn, every turn of a pile (`0x4a6669`, the end of
scenery's turn) counts up `0x99`, the turns it has lain, from 0 as it is
made. At `0x2a30` (10800, a quarter of an hour) it rots away
(`0x4a6e20`): it is removed (`0x4edcf0`) and its cell's flags 2 and
`0x80000` worked out again (`0x44fad0`). That routine has more for
model 9 (see "A stone head") and for scenery whose row has bit 0 at
`0x5a79c5`, neither of which a pile is.

A pile lies in state 4 (`0x4a73d0`), not in a tree's state 1, and does
not look at what a tree looks at. Jolted (flag 4), it comes down `0x50`
a turn until it is at the ground or below it, where it is put and the
flag is cleared; that is how a pile left where Earthquake sank the land
goes down after it. Hot ground (flag 8) does nothing to it, and the flag
stays. On a cell that is not land (`0x44f980`), unless bit `0x10` of
its `0x0e`, it goes to state 2 and sinks (`0x4a6fd0`). Going into that
state (`0x4a6287`) any scenery is put at the ground's height. A pile's
row has it sink by 0 a turn and be gone 0 under the ground, so on its
first turn there, unless the cell is land again, it rots away as above;
back on land it goes into a tree's state 1, which no recording has
shown. In `pile-quake` the Earthquake of `cast-quake-huts` sinks the
cell under one of four piles, and it is gone on turn 160 as in the
original.

### The finished hut

A building's turn is `0x403280`; in state 2, finished, it goes by the
flags at `0x48` of its row in the building table (`0x5a7228`, `0x4c`
bytes a model): the huts, with `0x20`, take `0x4055f0`.

Every sixteenth turn of a hut (its counter at `0x2e`, counted before the
turn, a multiple of 16) it writes the game's turn into `0x7e` and, if
those in it (`0xa6`) and those coming (`0xad`) are fewer than it holds
(the byte at `0x20` of its row: 3, 4 and 5 for the three sizes), looks
for a brave to call in. It looks in the nine cells round the one its
yard is in once moved `0x200` at a quarter turn on from the way it faces
(`0x4e6a70` with the angle plus `0x200`): first the eight round it, as
(x, z) from it (−1, 1), (0, 1), (1, 1), (1, 0), (1, −1), (0, −1),
(−1, −1), (−1, 0), then that cell itself, and in each the things on its
list in order. The first that will do is called in: a person of the hut's tribe,
a brave, in one of the states of having nothing to do (flag 8 of its
row of the states table at `0x5a6f79`: 1, 13, 17, 18, 19, 21 and 30),
standing still (speed 0), that has stood at ease for more than 16 turns
(`0x87`), and with none of a few things set that `pop-sim` does not
keep (`0x9f`, `0xaf`, bit `0x80` of `0x0e`). Calling it in (`0x43b180`)
makes an order of kind 8 for the hut and gives it in place of what it
had, the way the player's orders are given, and the brave turns to it at
the start of its next turn: in the long hut run the hut calls brave 1780
on turn 649 and it is in state 10 that same turn, later in the order of
turns. Order kind 8 sets nothing up as it begins but the target at
`0x72`, the hut.

State 10 hands order kind 8 to `0x434610` (its switch at `0x432590` is
on the kind less 3, through the table at `0x432d18`; `0x519f10`, which
reads like a way into a building, is kind 11's). Its stage is `0x2d`.
Every turn it first clears the bit of looking for company (8 of `0x76`)
and gives up, with the order done, if the hut is gone or not finished.

* Stage 0, in the same turn the order begins: the hut goes into `0x89`,
  the countdown `0x70` is set to `0x100` (nothing counts it), and the
  stage becomes 1. If the person stands in a cell of the hut it goes on
  to stage 4 at once; otherwise it is sent to the hut's yard with a
  route (`0x4e9d80`) and draws a speed (`0x4d4f40`), so that turn has
  two draws, the first from going into state 10. It goes on into stage 1
  in the same call.
* Stage 1, to the yard: it sets the bit of looking for company again, so
  that it looks for company at the end of the turn, and on a turn its
  counter (counted already) is even and it is, after the turn's step,
  within `0x70` of the yard on both axes, goes to stage 4 (laying down
  any wood it carries, `0x4d58c0`).
* Stage 4, the next turn: stage 5, a speed is drawn, it turns at once to
  the hut's front (the middle of the hut's own cell for the small hut),
  may now go into finished buildings it works at (bit 2 of `0x10`), and
  is sent straight there, its route dropped (`0x4e9dd0`). If as many
  have come as the hut holds (`0xad`) it gives up; otherwise, unless the
  hut is crowded (bit `0x40` of `0x14`), `0xae` is set to 16 and `0xad`
  counted up (to `0x78` at most), the hut becoming crowded with more
  than it holds.
* Stage 5, to the front, gone on into from stage 4 on the same turn:
  on an even turn within `0x70` of it, the
  person goes in (`0x407150`): into the first free of six places at
  `0x86` of the hut, counted at `0xa6`. Its orders are taken away
  (`0x4d80e0`, with `0x436ca0`, for a building whose row at `0x5a7270`
  has neither flag 1 nor `0x40`: the huts and the guard tower, whereas
  a trainer or a boat or balloon hut keeps them), those queued after
  this one too, so that one sent for wood comes back in to stay, it is held still and inside (bits `0x4000` and
  `0x800000` of `0x0c`), and it is taken off its cell's list of things
  (`0x4ee4f0`), though it keeps its slot and takes its turns.
* In stages 4 and 5 it gives up if the hut is full (`0xa6`).

Done, in or not, it rests in the middle of the cell it stands in, or of
the yard's if a building stands there, and goes to state 17. One inside
is turned from there to state 21 at once (`0x4d6f90`), with another draw
for each of the two states. Going into state 21 marks it as having a
spot (bit 0 of `0x76`), though it stands on none. In state 21 it stands, `0x70` set to the
length of its walking animation (`0x4d3250`: the frames of the sprite
`0x5a6858` gives for the animation `0x5a6e3a` gives for its model,
times one more than `0x5a6afb` gives for its drawing's speed row; 6
for every follower, whose walk is the same, but 12 for a firewarrior,
whose drawings are slowed, and 5 for a shaman) and counted down to 0.
One of a computer player's counts its turns inside at `0x83`, from
whatever is there (where it kept the half cell it was sent to fight
from); once that comes to `0x400` and its slot's low byte, the count is
0 again and, but for the shaman, it is sent (`0x43b3c0`) to build the
first site of its tribe's (the list at `0x890324`) with fewer workers
than a quarter of those it takes (`0x9a`; `0x14` of the row at
`0x5a7228`) (`0x4d9b50`).

A building's turn, finished or not, forgets those come to its door: if
it is crowded, one every eighth turn of its own until none are left,
then it is not crowded; otherwise when `0xae` counts down to 0, `0xad`
goes to 0. The hut counts neither down when someone goes in.

In the long hut run 1780 comes to the yard on turn 663, to the front on
664, and is in on turn 681; 1778 is called on 665 and in on 699, 1777 in
on 716. The hut also smokes; see "Smoke".

### The tribe's numbers

At the end of every turn (`0x4ecac0`) the game counts everything anew.
The tribes' records are at `0x89d1c8`, `0xc65` bytes each. For each
tribe it counts the people of each model 2 to 7 at `0xa29` plus twice
the model, and the buildings that stand finished at `0xb7d` plus twice
the model; every building, finished or not, at `0xbaf` plus twice the
model, and all of them at `0x925`. Vaults of knowledge and prisons
(models `0x12`, `0x13`) are not counted but put on the list at
`0x890360` (see "The turn loop"). Wild men (model 1) and the angel (8) are not counted with a
tribe. The wild men are kept on a list at `0x890334`, whose head is the
last counted, the oldest; when the world's turn (`0x89d188`) is a
multiple of 8 they are also counted by the square of 16 cells by 16
they stand in (`0x8e03e4`, a byte each, 8 along x to a row). `0x91d` is everyone in the tribe but its
angels of death: for an angel the count goes past it (`0x4ecf02`). A
person made during a turn is counted up as it is made.

`0x921` is room a tribe has besides its huts: 6 for every tribe from
the start of the level (`0x42b428`). `0xc20` says whether the tribe is
in the game. `0x96aa7e` is how many wild men there were at the start, as
counted once an Atlantis set has sunk its island (so none on level 10,
whose 20 are all on it).

Whether a tribe may grow (`0x41b240`): what its people count for is
the sum of each kind's count times its weight (the byte at `0x1b` of
its row of the people table). The executable has brave 1, warrior,
preacher and spy 3 and firewarrior 6 there, but the balance file's
`CONV_BRAVE`, `CONV_WARR`, `CONV_PREACH`, `CONV_SPY` and `CONV_SWARR`
make them all 1 (read from the original's memory on map 84). That, and one more, must be less than the room of its
finished huts (the `i16` at `0x3a` of a building's row, or
`MAX_POP_VALUE__HUT_n`: 3, 5 and 7) and `0x921` together, but never
more than 200.

How long a hut takes to make a brave (`0x41b3f0`): what the tribe's
people count for, h, gives a band (h·4 + 4)·5 / 200, held to 0..19.
The time is the band's share of the hut's time (the `i16` at `0x3c` of
its row, `HUTn_SPROG_TIME`: 4000, 3000, 2000), shifted down by 8. The
shares are `SPROG%_POP_BAND_xx_yy%`, each read as a percent and turned
into v·256 / 100 (record kind 1 of the constants): so 30% is 76.

### Making braves

As a hut is finished (`0x4049d0`) its `0xa4` is set to its time less
`0x36`, and `0xa0` to 0. A finished hut's turn (`0x403280`, state 2)
calls braves in (see above), then grows (`0x4050c0`), then makes braves
(`0x404c80`), then, every 32nd turn of its age, sees to its smoke
(`0x40c4e0`, see "Smoke").

A hut the level comes with is finished while the level loads, when the
tribe's counts by kind hold only its people that the level's file lists
before the hut. On level 21 the second tribe's warriors, preachers,
spies and firewarriors, 43 of them, come before its huts, which start by
the time for so many; on a level listing its huts first, they start by
the time for nobody.

* Growing: every 16th turn of its age `0xa0` goes up by 8 for each one
  inside, and at 2400 (`0x36` of its row) the hut grows; see "A hut
  growing".
* Making braves: every 4th turn, if the tribe may grow, `0xa4` goes up
  by twice one more than those inside; if it may not, `0xa4` is set to
  0. When `0xa4` reaches the hut's time it is set to 0 and a brave is
  made at the hut's front, facing as the hut faces. The oldest wild man
  is made to die then (state 3, through `0x4ed640` and `0x4d2740`, the
  way any state is entered, which draws a speed), unless he is in state
  32, the level spared him (bit 2 of `0x7f`), or he is past saving (bit
  `0x10` of `0x0e`), as when another hut had him die already. A spark (model 60, state 47, `0x6c` = 16) is made at the yard. The
  brave rests (`0x68`) in the middle of the cell where it would rest
  from the point `0x200` beyond the yard, at the hut's angle plus
  `0x200`.

A person is set up (`0x4d5920`) with two draws: which way it faces
(`& 0x7ff`) and how long it lives (`rand % (L/4) + 3L/4`). It goes into
its kind's state for having nothing to do (state 10, with no order,
keeps its speed and so draws nothing). Its goal and rest are the middle
of the cell it stands in, or of the yard's if a building stands there.

Dying (state 3, `0x4d5cf0`): if its stage is above 0 it counts it down;
else a soul is made where it stands and the person is removed, its
route given up as for anyone removed. Going
into state 3 (`0x4d5c70`) sets its speed and `0x6e` to 0 and forgets
its target.

A soul is type 10, model 12, set up at `0x502910` and turned at
`0x5029d0`. It starts at stage 3, just begun, and has its first turn as
it is made.

* Stage 3: as it begins, a countdown of `0x20`. It rises 40 a turn;
  at 0 it goes to stage 4. A wild man's soul also turns by `0x5b`.
* Stage 4: as it begins, a countdown of 300; below 1 it goes to stage
  5. A shaman's soul (`0x75` is 7, and `0x68` her tribe; any other's
  `0x75` is 1, a wild man), when the countdown is at 5 before it is
  counted down, starts a levelling at her tribe's site (`0x911`, at
  `0x915`) with flag 2 (see "Levelling"), if the tribe has no shaman
  (`0x89d`) and has people (`0x91d`).
* Stage 5, for a shaman: unless her tribe has a shaman by then, when
  the soul waits on, she is made again at the site (`0x4da0f0`, which
  makes the person and a burst, effect 9, there), facing 0 (`0x5d`),
  and the soul is removed. (For the local tribe a sound is played.)
* Stage 5, for any other: if there is room for a wild man to come back
  (`0x4da9e0`: the wild men and everyone, `0x91d`, in all the tribes in
  the game are fewer than the wild men at the start and the room
  `0x921` of each of those tribes), one is made as above (`0x4da0f0`,
  with the soul's `0x68`, 0, for the tribe: the wild man is nobody's,
  but the burst is blue's), at height 0, and the soul is removed;
  otherwise the soul is removed. Where he comes back (`0x5022d0`): two
  draws, the first giving a cell (its low byte x, the next z, in half
  cells), the second `& 3` a way to step, (0, 2), (2, 2), (2, 0) or
  (2, -2) half cells; from that cell it steps up to `0x80` times that
  way, round the world, for the first cell free to rest in
  (`0x518200`), and failing that tries the next way, from the same
  cell. He is in the middle of that cell; with none, where the soul is.
  A wild man made (`0x4d23d0`) draws his way to face and a speed, as
  one does, and then his waits for a tree (`0x7b`) and for water
  (`0x7c`), as the level's are drawn.

In the long hut run the first brave is made on turn 665, and the first
wild man dies with it. In the long angel run red's shaman's soul starts
the levelling on turn 1259 and she comes back on turn 1264; no other
tribe's people are in its reach. A red brave's soul brings a wild man
back on turn 1599, while blue's angel lives (left out of everyone, it
leaves room), and another on turn 2092.

### Finding wood

A builder does not look about for a tree. For every yard that wood is
fetched to there is a *search*: a list of the places with wood near it,
the nearest first. The list is put together over several turns, and a
way is looked for to one place a turn or so. Which tree a builder goes
to, and when, hangs on every step of this.

There are 120 searches, of 24 bytes each, at `0x93a7a0`:

| Offset | Size | What |
| --- | --- | --- |
| `0x00` | 1 | How many goes at the rings round the yard it has had |
| `0x01` | 1 | How many it gets: 5 |
| `0x02` | 1 | The tribe of whoever asked last, `0xff` for none |
| `0x03` | 1 | Flags: 1 in use, 2 still going through the rings, 8 to be dropped, `0x10` some place on the list can be got to, `0x20` and one of them is not the yard's own cell |
| `0x04` | 2 | The yard's cell, in half cells masked with `0xfefe`, x in the low byte |
| `0x06` | 2 | The angle of the shape |
| `0x08` | 2 | How many places are on its list |
| `0x0a` | 2 | How many of them no way has been looked for to yet |
| `0x0c` | 2 | Turns since a place was last asked for (nothing reads it) |
| `0x0e` | 2 | Turns since anything was asked of it; at 321 it is dropped |
| `0x10` | 2 | The slot of the person who asked last, 0 once that one is gone |
| `0x14` | 4 | Pointer to the first place on its list |

The places are records of 14 bytes, 7680 of them at `0x93b2e0`, shared
by all the searches; a new one is the first that is free. A place is a
*block* of two cells by two: the `u16` at 0 has the half-cell
coordinates of its first cell masked with `0xfcfc`, the `i16` at 2 how
far it is, the byte at 4 flags (1 in use, 2 a way has been looked for,
4 none was found, 8 to be put in order again), and pointers to the
place before and after it on its list are at 6 and 10. A list is kept
with the nearest first: a new place goes in behind the last one that is
nearer.

Twelve `i32` at `0x93a770` are the book-keeping: how many searches are
in use, how many of them are still going through their rings, how many
places on all the lists have not been checked, every how many turns the
rings are worked on (1), every how many turns places are checked (3),
how many goes at the rings there are a time (2), how many places are
checked a time (1), the two countdowns for those, and the search whose
turn is next for either. Whenever a search is begun, finishes its rings
or is dropped the four rates are set again, and with 300 or more places
unchecked, places are checked every turn; with 500 or more, two a turn;
with 1000 or more, three.

**Asking for a search** (`0x4935c0`) with the shape's byte at `0x66`,
which remembers the search it was last time: that one if it is still in
use for this yard's cell, else any that is, else the first free one,
which is begun: zeroed, 5 goes to come, the cell and the shape's angle.
The asker's tribe and slot go in each time.

**The searches' turn** (`0x493af0`) comes once a turn, before the
things take theirs (called from `0x4ec6f0`). When the first countdown
runs out, the searches still going through their rings get the goes
there are between them, a search at a time from the one whose turn it
is. When the second runs out, places are checked. Then every search in
use counts a turn at `0x0c` and at `0x0e`, forgets an asker that is
gone, and at 321 turns of nothing being asked is dropped with all its
places.

**A go at the rings** (`0x493fa0`) takes the next few rings of cells
round the yard (see "Rings of cells"; each ring is begun in the
direction of the shape's angle): rings 0 to 6 the first time, then 7 to
10, 11 to 13, 14 and 15, and 16. Every cell with wood in it (scenery
whose model has flag 4: the trees, models 1 to 6, and the pile of wood,
model 11) gives its block, each block once and no more than 128 a go.
A block is as far away as the longer of the distances along x and z
between its first cell and the yard's cell, in half cells and the short
way round the map, plus half the shorter. The blocks not yet on the
list are put on it. After the fifth go the search is done with rings.

**Checking** (`0x494a20`) takes the searches in turn, from where it
left off, until it has done as many places as there are a time. A
search with nobody asking uses one up without doing anything. Of one
with an asker, the first place that has not been checked is (`0x494d10`):
the block's four cells are taken nearest the yard first (in the order
x and z, z + 1, both + 1, x + 1 where they are as near), and the first
that the asker could stand in the middle of (`0x5178d0`) and that has
wood is searched for a way to, from the yard's cell, as a route for the
asker would be (see "Routes"), going into the buildings the asker may,
but without making one. (An asker among a building's cells may stand in
any cell a building stands on, so for him such a cell is one to look
for a way to.) The search counts
among the tribe's. If a way is found, how far the place is becomes the
length of that way; a place with no cell that a way is found to is
marked as not to be got to. (So is one whose way leads over cells that
some mask of tribes at byte `0xf` of the cell record marks, with tribes
passing `0x419480` left out; what that is has not been read, and it is
not ported.) A place whose distance changed is taken off the list and
put back where it belongs. Flags `0x10` and `0x20` of the search are
worked out anew each time (`0x495390`).

**Asking where to go** (`0x493910`) notes the asker and sets the turns
of nothing asked to 0. While the search is still going through its
rings there is no answer. Otherwise the places whose blocks have no
wood left are struck off, and the list is gone through twice, leaving
out the places not to be got to: the answer is the first thing with
wood, in a place's cells taken nearest first, that is not spoken for
(see "Trees"). The first time through, a cell is passed over if its
wood is wanted where it lies (`0x494490`): if the cell is the yard of a
shape or building standing on one of the four cells next to it, and
that still wants at least as much wood as lies there: as `0x40b4f0`
says, all it takes less what it has, so all of it for a building still
being built (in level 3 a pile by a small hut being built is left
there at turn 3223).

**A change to the land** jolted two cells or more either side of a
point (`0x4951b0`, from `0x44f2f0`; so not a builder's digging, but a
building keeping its ground) has the searches look again, if any is
live. For a reach of 7 or more it measures from four points, (x − r,
z + r), (x + r, z + r), the point itself and (x − 2r, z); otherwise
from the point. Every search in use whose yard's middle is nearer one
of them than its last ring (`0x5ca2de`, 16 cells for five rings) times
`0x200` has each of its places unchecked again, counted as unchecked
in the search and in the finder, and no longer marked as not to be
got to.
Everywhere a cell is looked at for wood there is also a test that
leaves it out when the tribe is the player's own in a game for one,
bit 4 of `0x895da8` is set and the cell lacks flag 8: fog, it seems.
It is taken to be off.

### Trees

What wood there is in a tree or a pile is the `i16` at `0x84`: a new
tree has `P3CONST_TREEn_WOOD_VALUE` (400 for all six). Every 16th turn
of its age a tree with less than that grows by `P3CONST_TREEn_WOOD_GROW`
(2).

Wood is added and taken with `0x4a79f0(tree, by, tribe)`, which keeps
it between 0 and the full amount. Taking some also clears the flag
below and counts one off the byte at `0x31`. With 99 or less left the
tree is gone (`0x4ef180`); a tree, but not a pile, then leaves a thing
of type 5, model 17 in its place, set up with a time (from the row of
its model; 4000 as the game comes, five eighths of that, 2500, when
the tribe it is taken by is a computer player's, `0xc1f` 1) after which
a new tree grows. Else its size (`0x68`) is set by how much is left, which is not
ported.

Scenery takes its turn by its state (`0x4a6450`, a table at
`0x4a6680`): 1 `0x4a6f40`, 2 `0x4a6fd0` (sinking), 3 `0x4a7170`, 4
`0x4a73d0`, 5 `0x4a7bd0` (burning), 6 `0x4a7eb0`, 7 sliding (`0x4e7a80`
and more), 8 nothing, 9 `0x4a8370`, 10 `0x4a8b00`, 11 and 12
`0x4a8950`, 13 `0x4f1530`. The state a model starts in is the byte at
`0x5a79c1` of its row: 1 for trees, plants and portals (14);
10 for stone heads and the decorations (18, 19); 8 for models 15 and
16. (The table ends with model 19: what would be the rows of 20 and
21 is the table of movement at `0x5a7b90`.) State 10 with the jolt flag clears it and puts the thing on the
ground; then, unless its row has flag `0x800000`, it is on no land and
flag `0x100000` is clear, it goes into state 2 to sink. A head does
more (`0x4a8ed0`, and the land about it is set up again). The debug
packet's scenery (`0x4a67d0`) is moved to the middle of its cell, owned
by nobody, put in its row's state, and with flag `0x100` of its row
(portals) given flag `0x40` and its cell barred (`0x403c10`); then
jolted and put on the ground (`level-portal`).

On its turn (scenery state 1, `0x4a6f40`) a tree at height 0 is taken
to be jolted (flag 4 at `0x0c`, see "Jolts"), and a jolted one is put
at the ground's height and the flag cleared (`0x4a80b0`), before it
grows. One that hot ground has scorched (flag 8, a jolt with flag 2) is
set alight there, as the scenery whose row has flag `0x20` is (trees,
plants and piles; a fire instead gets bit 4 of `0x90`): state 5, unless
bit 4 of `0x90` or flag `0x100000` is set. The turn then counts down
`0x7c` as it does for any lying scenery, which is now the time it has
to burn, so it starts one short. (Scenery whose row has flag `0x800` at `0x5a79c4` might fall
instead, state 7; no tree does. Then what was jolted or scorched and
stands off the land, by its cell as last set up (`0x44f980`), sinks,
state 2, unless its row says it may stand there, flag `0x80` at
`0x5a79c6`, or it is airborne, bit `0x400` of `0x10`.) So a tree on
ground that is being levelled for a building comes down with the
ground.

Sinking (`0x4a6fd0`), scenery that is on land again stands (state 1);
otherwise it goes down by the word at `0x08` of its row (16 for trees
and plants) and is gone (`0x4a6e20`) once it is as far under the ground
as the word at `0x0a` says (500 for a tree, 192 for a plant; for a
stone head by its kind, as in "A stone head"). It then leans towards
the last of the eight ways about it, half a cell off, that has land
(`0x503e60` into `0x6c` and `0x6e`; not ported). It does not grow, but
those who set out for it are still forgotten. On level 8 three trees
stand in the sea on the first turn, already sinking.

The thing left behind is made before the tree is removed, with the
tree's type and model and the time as what its set-up is handed: it
keeps them at `0x68`, `0x6a` and `0x6c` and is in state 9, where
(`0x4a8370`) the time is counted down by one a turn. It is not put
among the things of its cell, so nothing looking through the cell
finds it (flag `0x20000` at `0x0c` says a thing is in its cell's list).
When the count, taken down first, is below 1, `0x4a8440` looks for a
cell for the tree: rings 0 to 16 round the stump's cell (`0x49a2f0` in
mode 2 with angle 0), the first cell whose kind is land (bit 1 of its
row at `0x5aa328`), with none of the flags `0x10606`, nothing in its
list that is scenery (a stump would not count, but none is in a list)
or of type 10 and model 16 (unless bit 8 of `0x89c661` is set), and
that `0x518200` passes: no building (`0x200`) nor flag 4, land, and all
four quarters fit to stand on. With such a cell a tree of the stump's
model (`0x6a`) is made there (`0x4ed8a0`, owned as the stump is at
`0x2f`), which puts it in the middle of the cell; its growth (`0x86`)
is that of its row (`0x5a79b6`), its wood 0, and a log is added
(`0x4a79f0`). The stump is then removed. With no cell, or no free slot,
the count is set to 256 and it tries again then. Being made, the tree
(as any scenery whose model has flag 4 of its row at `0x5a79c4`,
`0x4a6210`) has its block put on the lists of the searches near it, as
a new pile does (`0x494f50`); in level 3 one grows so at turn 2904.

One who sets out for a tree tells it (`0x4a8e20`): the byte at `0x32`
is set to 64 and the byte at `0x31`, how many are coming, goes up by
one. When that is as many as the tree has logs (its wood by 100, at
least 1), flag `0x100000` at `0x10` is set and nobody else is sent to
it. The byte at `0x32` goes down by one each turn of the tree; at 1 the
flag is cleared, and from then on one of those coming is forgotten each
turn until there are none, when it goes to 0.

A wild man's blow (see "Wild men") takes 1.

A plant (models 7 and 8) has wood too, 100 at most, and grows by 20,
from the same table (`0x5a79b4` and `0x5a79b6` of its row); constant.dat
changes neither. Plants take the same turn as trees, and leave nothing
behind when they are gone (the time at `0x5a79b8` of their row is 0).

### Fire

What a builder pulls up is set alight (`0x4a7b60(thing, keep, time)`):
anything but a fire (model 10) that is not burning already (bit 4 of
`0x90`) goes into scenery state 5 (set up at `0x4a6210`): bits 2 and 4
of `0x90` cleared and 4 set, 76 on its count (`0x7c`), and its height
the ground's. (With `keep` set, bit 2 is set again, and a `time` of 1 or
more goes on the count; pulling passes 0 for both.)

In state 5 (`0x4a7bd0`), the first turn (stage `0x2d` 0) it goes to
stage 1 and makes a fire where it stands (type 5, model 10, owned by
nobody), handing its set-up `1, 0, 0x20, 1` (see below), and sets the
fire's count to 76 (`0x4a8c60`). From then on the count goes down every
turn. While it is 0 or more, a thing whose row has flags 1 or 4 and that
has 8 or more wood loses 4 (`0x4a79f0`, see "Trees"), so that a plant,
with 100, is gone on the turn after it made its fire; and a jolted one
is put back on the ground (one that is then not on land, unless its row
says it may be, sinks: state 2, not ported). Below 0 it is removed
(`0x4ef180`), unless bit 2 of `0x90` keeps it, when it goes back to the
state its row names (`0x5a79c1`) with 5 wood: not ported.

A fire (set up at `0x4a6b20`) is in state 3 and owned by nobody. Its
set-up may be handed four numbers by whatever makes it; without, they
are 1, 1, 16 and 0. The first plays a sound. The second moves it to the
middle of its cell. The third is how big it grows, in sixteenths of its
picture's size: that and a tenth of it, how fast it grows, go in `0x7e`
and `0x82`, and its size (`0x68`) starts at 1. The fourth sets bit
`0x10` of `0x90`, that it leaves a mark. One draw from the other seed
(`0x89bc72`) picks its first frame.

Its turn (`0x4a7170`):

* A jolted fire is put back on the ground, and one that is then not on
  land gets 10 on its count. (The jolt's flag is cleared here, so a
  fire that is jolted every turn, as by a vent's hot ground, shows it
  set after every turn.)
* On every 8th turn of its age it turns to the player at this machine:
  its angle (`0x26`) is the bearing (`0x4eebc0`) from it to the place
  `0x4000` behind what that player looks at, as for state 35 (see
  "People").
* While the count is not 0 it goes down by one, and bit 4 of `0x90` is
  set. From 28 on, the fire shrinks (`0x82` the size by -28); at 4 it
  leaves its mark (below), and at 0 it goes out.
* Its size grows or shrinks by `0x82`, between 1 and `0x7e`. Only seen.
* Unless bit 1 of `0x90` is set, smoke: two draws, `x + (r & 0x3f) - 32`
  and `z + (r & 0x3f) - 32`, give where a particle of model 3 (owned by
  nobody) is made, `0x6e` above the fire; if there was room for it, one
  more draw gives its speed, `(r & 0x1f) + 4`. It rises straight up,
  as debris does (see "Particles"), for 4 turns, and fades. (On the last
  turn of the fire the particle also gets flag `0x20000` at `0x10`,
  which only the drawing reads.)
* The mark is an effect of model 76 at the fire, with the fire's owner.
  Its set-up (`0x5119d0`) puts it in state 62 and draws its time,
  `(r & 0x3f) + 96`; each turn (`0x50be00`) the time goes down, and it
  is removed at 0. Its size grows by 16 a turn up to 256, and shrinks
  over its last 16 turns: only seen.
* Gone out, it is removed (`0x4a6e20`).

### Beginning the building

Stage 9 (`0x497690`) is for getting everyone off the ground. Set up:
activity 3 if the person stands on a cell with flag `0x200` (a
building), else 19.

* 19, stepping off: new, it draws a direction, sets off (a speed is
  drawn) and turns that way, giving up its route (`0x439580`). (For the
  boat huts, models 13 and 14, which alone have bit 2 at `0x49` of
  their row, the direction is from the front to the yard, plus a draw
  masked to `0x3ff`, less `0x200`.) On every 4th turn of its age, if
  the cell under it is not taken by a building or shape: 21.
* 21: a count of 1; it turns at once to the front; then 5.
* 5: a count of 6, standing; then 6.
* 6, ready: standing. On every 32nd turn of its age, if the cell under
  it is taken after all: 2.
* 3: to the front (as in stage 2); there: 4.
* 4: a count of 1 to 8, drawn, resting as a leveller does; then 2.
* 2: by route to the yard; within `0x70`: 18.
* 18: a count of 5; it turns to its heading plus a draw modulo 796
  less 398, and sets off; then 21.

When the shape, sharing the work out, finds nothing wanting and one of
its workers at activity 6 of this stage, it makes the building
(`0x4ed8a0` with type 2, the shape's model and tribe, and the position
the shape keeps at `0x49`), which is given the way the shape faces, the
shape's slot and its height. The building's slot goes to `0x92` of the
shape, whose state becomes 2. Every worker is put back to stage 2, just
begun, with activity 21. Setting the building up (`0x402ec0`, not read)
draws once for a small hut: the look, it seems, as when a level is
loaded, and it comes to stand where a level's would (see "Where a
building stands"). Its setting up gives it the cells the footprint
covers (`0x403a00`: flag `0x200` and its slot), and from then on only
those who may go into it walk there or find a way through them (see
"Into a building" under "One step").

The same set-up (`0x403610`) then sets the building's ground
(`0x403f00`; for a level's buildings it is done as the level loads, for
one made in the game straight away, so flag `0x8000000` at `0x0c`, which
asks for it on the building's next turn, is never seen set). Every
corner of the cells its footprint covers comes to one height: the
lowest of them, or, with bit `0x20000` of the flags at `0x48` of its row
(the vault of knowledge and the prison), their average; at least 1.
Those two (bit `0x40000`) also set the corners of the cells to be
cleared of trees. For the boat huts, a cell with bit 8 in its byte has
the two corners on the side the building faces one lower. Then the cells within half the footprint's longer side of the
cell it was placed by are queued to be set up again (`0x44ddf0`), which
judges their ground afresh. The heights are written straight into the
height map, so the cells keep their folds until the land is set up at
the end of the turn: a thing that settles on the ground later in the
same turn finds it by the old folds. Levelling usually leaves the corners at one
height already; the spy trainer's levelling leaves one at 255 and the
rest at 256, and they all come to 255 here. Last, `0x40afd0` queues
the points within half the footprint's longer side, rounded up, of the
cell it was placed by, to be set up at the end of the turn, and gives
the marks of fire (model 76) in its cells that have a life of 1 or more
16 turns of it.

What is made is a building under way: state 1. It keeps the corner
of the cell it was placed by at `0x7a` (x, z: the shape's position
masked with `0xfe00`), the slot of its shape at `0x82`, and how much of
it stands at `0x78`, 0 to begin with. Its front (`0x404420`) and yard
(`0x4044b0`) are those of its footprint as it faces, from that corner:
the corner plus 64 for each step the footprint names, less 256 for each
half cell of the footprint's origin.

A cell two buildings cover is the one's whose cells were set last
(`0x403a00` writes the building's slot into the cell record whatever is
there).

**A building made out of nothing** (packet `0x86`, `0x4ed8a0` with
type 2) is set up by `0x402ec0` and `0x403610` with nothing handed to
it (`0x89243a` clear). It draws its look (`0x40b170`) as one a shape
makes, keeps the corner of the cell of the point it is made at, stands
where a level's building would by that point (see "Where a building
stands"), faces angle 0 and is at the ground's height there. It is
finished, state 2, with 4 at `0x78`: going into state 2 (`0x4030c0`)
finishes it as wood would (`0x4049d0`), so a hut gets its head start
towards its first brave (see "Making braves") and the land about it is
queued to be set up (`0x40afd0`, as far as half the longer side of its
footprint, rounded up); a medium or large hut (`0x5a7266`
of the row not 0) gets an add-on six times in sixteen, drawn as the one
a hut that grows gets. Its ground is not set up then but flagged
(`0x8000000` of `0x0c`), and on its first turn, which it takes in the
same turn as the newest thing, `0x403280` clears the flag, gives it its
cells (`0x403a00`, finished) and sets its ground (`0x403f00`, for every
model but 10).

**A level's building** is set up the same way as the level is loaded:
finished, with the corner of the cell of its point, the model of a shut
vault for a vault of knowledge, and a hut's head start (from the
tribes' counts once all is loaded); its ground is set, and its cells
given it, before the first turn.

### Finishing the building

Wood brought to a shape (`0x4ba2c0`) is added to what it has at `0x96`.
If it has a building, that is told how far it has come: with all the
wood the model takes in all (300 for a small hut) or more, `0x78` is 4
and the building goes into state 2, finished (`0x4049d0`). A boat hut
whose way out to sea is shut (`0x40b860`) makes effect 83 where it
stands to dig it (see "Effects"). Then the land round it is queued to
be set up as when it was begun (`0x40afd0`), it takes its cells again
(`0x403a00`), and the search for wood at its yard is dropped
(`0x493770`). Else `0x78`
is the wood times four, less one, over the wood in all less one, held
to 0 to 3.

The shape's turn once there is a building (`0x4b8bb0`, with the row of
the model at `0x5a7228`) sees to its workers as before. Every 16th turn
of its age, if wood is still wanting, it puts free workers to stage 7,
as many as are wanting, but no more than half of the workers (at least
one) less those fetching already. When none is wanting it puts everyone
not at stage 1 or 9 to stage 9, and once all are at stage 9 with
activity 6 it clears `0x82` of the building and is removed
(`0x4ba410`), which drops the search for wood at its yard (`0x493770`)
and clears flag `0x4000` of its cell (not ported). The workers
find their shape gone and their order done (see "The order to build").

### Giving a shape up

The player gives a shape up with packet `0x11` on one of its cells. The
handler (`0x43e8e0`) takes the thing whose slot the cell holds; each of
its workers (the 20 slots from `0x6a`) without flag `0x10` at `0x0e`
goes into state 35, stopping to look up, with the state it was in kept
at `0x7d` (`0x4ba940`). Then `0x4b9190` with mode 3 takes the shape away:
it is removed (`0x4ef180`, which for a shape is `0x4ba410`: the search
for wood at its yard is dropped, `0x493770`), and each cell of its
footprint is free again. A shape that nobody works on is given up the
same way.

The workers' orders to build are cancelled at the start of the next
turn, as the shape is gone (see "Cancelled orders"). After their 24
turns of looking up they go into state 10, where the order is not
begun, and on the turn after they let it go and go to rest.

Checked with `pop-oracle turns` and `play` on `build-given-up`: everyone
is picked, a small hut is laid out, and on turn 150 it is given up.
They look up until turn 173 and then go to rest. Every turn comes out
the same in `turns`, and `play` keeps every thing in its place.

### A hut growing

The small and medium huts grow (`0x4050c0`, from the finished hut's
turn). Every 16th turn of its age a hut with nobody inside clears bit
`0x1000` of `0x14` (no wood to be had) and is done. Otherwise `0xa0`
goes up by 8 for each one inside, to 2400 at most. At 2400, if the wood
the next size takes (`Rules::wood_for`) is all lying at its yard
(`0x40b4f0`, which counts the piles in the yard's quarter), it grows.
Otherwise, every 128th turn of its age, the bit is cleared again, and
if `0xa0` is three quarters of 2400 or more and wood is still wanted,
the first brave inside is sent for some: the hut has the search for
wood at its yard (see "Finding wood") asked as that brave. A search
that has found nothing but what lies at the yard, or that has no wood
for it, sets the bit; one that is still measuring its ways waits. Given
wood, the brave gets three orders in place of what it had: fetch the
wood about where that wood is (kind 7), go into the hut (kind 8), and
build the hut (kind 3, which for a finished building only sends it to
the yard).

Beginning such an order (`0x432df0`), a person first lays down what
wood it carries (`0x4d58c0`, see "Laying wood down"), unless bit 15 of
`0x76` is set: taking a fetch order away sets it (`0x4364d0`), and
beginning any order clears it. So one called from carrying wood to a
computer player's task leaves its wood where it stands (`vault-pray`),
and one given wood to fetch after wood to fetch keeps it.

**Fetching wood under orders** (kind 7, `0x4340a0`, stage at `0x2d`):

* 0: it sets off for the place; as it is told, and on every even turn
  of its age, within `0x837` of the place on both axes it goes on to 1.
* 1: it looks for the nearest tree or wood lying about (`0x4a74e0`): 8
  rings of cells round the place, each ring from the cell the person
  faces, the first thing whose scenery row grows or is wood lying. A
  route there is asked for as though it were going (that is what the
  finder's draws come from). Finding nothing, the order is done.
* 2: it sets off for the wood; within `0x70` on an even turn, 3. If the
  wood is gone in stages 2 or 3, back to 1.
* 3: it stands, no longer to be found in a group, with a count of 20 at
  a tree and 3 at a pile; at 0 it takes what it can carry
  (`0x4a7860`). If an order not cancelled follows in its queue, this
  one is done. Otherwise, 4.
* 4: the first time, a marker (type 10, model 18, set up at `0x500a30`,
  state 17) is made at the order's place and kept at `+4` of the order;
  it lists where wood is wanted. The marker picks a place (`0x5034e0`,
  below), which goes into `0x72`, and the person sets off for its yard
  (`0x4044b0` for a building, `0x4b9fc0` for a shape). Each turn after,
  on a turn whose age is a multiple of 16 the wood the place still wants
  is worked out; with none wanted, or the place gone, the marker is told
  to look again (`0x66` set) and stage 4 starts over. On an even turn
  within `0x70` of the yard: 5. Nothing picked, the order is done.
* 5: it lays its wood down as one at ease does (`0x4d58c0`, see "Laying
  wood down") and is sent to a point `0x200` beyond the yard at the
  place's angle plus `0x200` (`0x409dd0`). On an even turn within `0x70`
  of it, the order is done.

When an order is let go (`0x4364d0`) and no one uses it any more, the
thing at its `+4` is removed: so the marker goes with the order.

The marker's list (`0x5032a0`) is of the shapes of its tribe whose
building is not begun (`0x92` is 0; the tribe's list at `+0x889`), then
the tribe's buildings (`+0x885`), each list newest first, within
`0x2800` of the marker as the crow flies. For each `0x40b4f0` says what
it takes in all, what it has, what lies at its yard, and how much more
it wants (never below 0): for a shape its building's wood and the wood
at `0x96`; for a building under way its kind's wood and none; for a
finished hut that grows, the next size's wood. One that takes none is
left out. They are sorted, a bubble sort, by distance times a weight, 3
for a finished hut that grows and 1 for the rest. Then up to 16 go into
the list at `0x68`, four bytes each (the thing's slot, the loads wanted
and the loads sent, as signed bytes): first those still wanting, with
the loads wanted the wood wanted in hundreds rounded up, none sent; then
all of them again, none wanted, with what they have and what lies there
in hundreds rounded up as sent. The count at `0x61` is the number found,
16 at most, whatever the list holds. On its turn (`0x500f67`) the marker
makes its list again if `0x66` is set, clearing it, and forgets every
thing of the list that is gone. Picking (`0x5034e0`) takes the first of
the count whose sent is below its wanted, else the one sent fewest, and
counts one more sent.

**Growing** (still `0x4050c0`). The look of the next size is drawn but
the hut's own kept (`0x40b170`). A building of the next size is made at
the hut's corner, set up finished (so it gets a hut's head start at
making braves, `0xa0` 0) and then made to be built, and the search for
wood at its yard is ended. The hut's add-on (`0x94`) is handed to the
new building in the set-up's parameters, and cleared on the hut; with no
add-on, a medium or large hut draws for one as a level's huts do (six in
sixteen). The hut is then removed (`0x403860`, which removes what stands
at `0x82`, `0x84`, `0x92` and `0x94`): unless it was crowded, those
inside come out first, and its cells are freed. The new building's shape
is made (`0x498140`) with its workers not stirred (on level 5 red's
hut 593 grows on turn 2643 with nobody inside), its yard marked, the cells
are the building's and have a building standing on them again (flag
`0x200`, which freeing the hut's cells cleared), and it has a log to
begin with. The shape's set-up
is handed the footprint, first cell, model and the way it faces, but
leaves its own angle (`0x26`) at 0, as every shape's is, whichever way
the hut faced: so the search for wood at its yard begins its rings at
angle 0 (in level 3 a hut facing `0x400` grows at turn 3862). The braves who were
inside are told to build it. A builder told to build a medium or large
hut while standing on it (bit 1 at `0x49` of the building's row, `0x35`
for these) goes to its front rather than its yard, and is no longer
taken to be among the building's cells.

A shape's yard cell has flag `0x4000` from when the shape is made until
it is removed (`0x4ba410` clears it). `0x4d55a0`, whether people may be
sent to a cell, passes over cells with any of `0x4206`, and a follower
at ease will not take a spot there.

The mana (see "Mana") counts as busy one carrying out an order: the kind
being carried out (`0xa7`) is set only when the order is begun, so one
given an order this turn still counts as idle. One whose order is
cancelled lets it go before it looks for company.

In `build-hut-grow` the hut asks for wood on turn 1944, the brave sent
takes its log where it is wanted from turn 2588, and the hut grows on
turn 4119.

### Keeping its ground

A building that has been jolted (flag 4 at `0x0c`) sees to its ground in
its turn (`0x403280`, with `0x408080`) before anything else, on turns
where its age is a multiple of 4 (on every turn, for the vault and the
prison, with bit `0x80` of byte `0x49` of the row).

* Its height becomes the average of the points of the cells its
  footprint keeps level (bit 2), at least 1. A boat hut keeps its own.
* The points at sea level or below are counted at `0x5f`. When the
  count changes, a countdown at `0x67` is set to 8; it goes down a turn
  at a time to 1. With more than 20 in 32 of the points low the
  building is brought down (2 at `0x2d`; see "Brought down") and
  nothing more is done.
* Each point that is not at the height (a boat hut's in the water: not
  at sea level) is dug a step of `0x44` of the row (2) nearer, set up,
  unless it is at sea level while the countdown is above 1. One more
  than `0x46` of the row (200) off brings the building down (1 at
  `0x2d`), once the point it was found at is done with. Every building
  that can be built has 2 and 200.
* If any point was off, a boat hut on every 32nd turn of its age looks
  at its way to sea: with no effect 83 in its cell and the way shut, it
  makes one. Once all are level, the cells it keeps level lose flag
  `0x20000` (see "Jolts"), the countdown and flag 4 are cleared, the
  building's add-on is put on the ground, and a boat hut looks at its
  way to sea the same.

A building coming down (state 3) does none of this.

### Shaken by Earthquake

Earthquake shakes a building by making an effect 14 at it (set up at
`0x50fe60`, and removed in the same breath). It takes the building of
its cell (flag `0x200`) and has it lose a log (`0x4980a0` with 1):

* A building with no shape gets one (`0x498140`), with its workers not
  stirred and all the wood the building takes (`0x5a7242` of its row);
  one that was finished (state 2) is being built again (state 1), and
  its cells are taken as those of a building being built (`0x403a00`),
  so the last building to take a cell two share has it.
* For each log, while the shape has wood: a pile of wood of no tribe is
  laid down at the building as a person lays one (see "Laying wood
  down"), and the shape has 100 less (`0x4ba2c0`). With no wood left
  the shape and the building are removed (`0x40b130`, as when a
  building burns down: see "Burning"); the shape's cells are first
  pinned (`0x40b230`; see "Pinned cells").

If the building is gone, or how much of it stands (`0x78`) has changed,
pieces of it break off (`0x407860`, with the progress it had) and a
sound is played.

**Pieces.** Every face of the building's model whose byte at `0x3b`
says it belongs to the part that went makes a piece (type 10, model 7):
for progress 0 the faces with bit 1; for 1, those with bits 2 and `0x20`
or 1 and `0x10`; for 2, 4 and `0x40` or 2 and `0x20`; for 3, 8 and
`0x80` or 4 and `0x40`; for 4, those with none of the low four bits, or
8 and `0x80`. A point over a cell with flag `0x20000` (see "Jolts") is
raised or lowered by how far the ground there (`0x44e940`) is from the
building's height, unless the building has bit `0x100000` of `0x14`. A
piece is made at the middle of the face's corners (the
model's points scaled by its size, `>> 8`, and turned by the building's
angle, which was 0 for every one seen: not ported), twice that along x
and z from the building and that above the ground, and keeps the face
(`0x94`). Its set-up (`0x502460`) puts it in state 7 and draws its
heading (`& 0x7ff`), speed (`& 0xff`, plus `0x40`), rise (`& 0x7f`, plus
`0x80`, kept at `0x96` as the bounce to come) and three spins (each
`% 0xaa` plus `0x16`), pitched up `0x200`; it then takes its first turn
at once (`0x502660`). A piece made with a whirlwind (`a4` of
`0x407860`) has it at `0x9f`, is off the ground (`0x400` of `0x10`) and
starts at the stage `0x2d` its slot gives (`& 7`). Pieces made gently (`a5` of `0x407860`, as a
building losing wood to damage makes them) are drawn the same, then
before that first turn get a speed of `0x20`, a rise of `(r & 0x1f) +
0x40`, a bounce of `0x18` and spins of `r & 0x15`, `r & 0xa9` and
`r & 0x15`. A piece with a whirlwind does not move by itself
(`0x4a8220`): while the whirlwind is there and its stage is below
`0x13`, it is put round it as a person caught up in it is (`0x49bcf0`,
see "Whirlwind") and its stage goes on; past that nothing is done. At stage
`0x13`, or once the whirlwind is gone (when it first draws a stage, `&
7`), it is thrown out: flags `0x82000` of `0x0c`, a way drawn (`& 0x7ff`)
and pushed `0xc0` that way from standing (`0x4e93f0`), rising at `0xe6`,
held no longer, and its stage goes on; `0x9f` is cleared. Thrown
(`0x2000`), the mover first moves it by its velocity, kept within
192 and 512 (`0x4e7980`), pulls it down by 32, backs it out of a
building's cells (`0x4e9be0`) and keeps it out of the ground; then,
sliding (`0x80000`), as a rock slides: on the ground it bounces if it
came down faster than `0x40` (a quarter of that, up), is pushed downhill
(`0x4ebc20`) and slowed by 28 on a cell of land all over and by 72 on any
other (sea among them); in the air it is pulled down and slowed by 2;
it moves, is backed out of a building's cells turning back, and stops
sliding where it may stand once it slides no faster than its pace, 40,
and a quarter (`0x4e9160`). A piece thrown and no longer sliding is
then sent as any other. Each turn it moves as the effects do
(`0x4e7a80`, movement row 0) and turns by its spins; once it comes down
it bounces: on the sea it is removed, and a splash (model `0x41`, of
its tribe, there for 16 turns) is made where it came down (on the
ground there: a thrown piece that bounced as it came down on the sea
has its splash at sea level, though how is not found); on land it raises dust (model 3) and draws, and on an even draw
with a bounce of `0x20` or more it rises again at half that bounce; else
it is removed.

In `scenarios/cast-quake-huts.jsonl` a medium hut placed over two small
ones by the debug packet is shaken on turn 122: it is begun again with a
shape, a pile of wood falls from it, and about thirty pieces fly off.
When the land splits on turn 158, braves stuck among the huts' cells
are bounced out (see "In the air"), and the pile left on the sunken
side comes down after the ground. On turn 159 the cracks' hot ground
sets both huts burning (state 4, see "Burning"), and they are brought
down (state 3, see "Brought down") and gone by turn 162.

### Burning

A building is set burning (state 4) by Lightning striking its cell
(`0x408cb0`, with the strike's tribe) or by hot ground: a jolt with
flag 2 gives it flag 8 (see "Jolts"), and its next turn (`0x403280`,
after keeping its ground) takes the flag off and sets it burning. The
vault of knowledge and the prison never burn (flag `0x10000` of the row
at `0x5a7270`), nor does one burning already; one coming down (flag
`0x100000` of `0x0c`) is not set burning, but the tribe is kept at
`0xaf` all the same.

Going into state 4 (`0x4030c0`, `0x408840`) it has `0x7f` turns at
`0xa7`. Its footprint (the one its look and angle give, as for its
cells) names up to six places it burns at, from `0x1a`: x, a size and
z, skipped when all three are 0. Each is the corner of the cell it was
placed by (`0x7a`), less the footprint's first cell (bytes 2 and 3)
times 256, plus x and z times 32, on the ground there. A fire is made
there (scenery model 10, of no tribe; see "Fire") handed the sound for
the first, not moved to the middle of its cell, the size plus one, and
a mark; it sends up no smoke (bits 1 and 4 of `0x90`) and burns `0x87`
turns. Then each person of the building's tribe in that fire's cell,
but the shaman and the angel of death (bit 1 at `0x2d` of the people
table's row), runs off as one stung (state 26, the state it was in kept
at `0x7d`), unless past saving, and burns (`0xa4`) for `(r & 7) + 8`
turns. Being no longer in state 2 it loses the hull at `0x84` and its
smoke at `0x92` (as on leaving state 2 for any other), and lets nobody
in (bit 8 of `0x9c`, cleared as it leaves any state; the order to go
in is done with at once).

Its turn in state 4 (`0x408ab0`) counts `0xa7` down:

* At `0x77`, those inside come out (`0x407490`), lose the new order
  coming out gives them (flag `0x10` of `0x0c`), burn for `0x18` turns
  and run off stung, unless past saving.
* Until `0x50` it makes a sound (not ported).
* At `0x4f` it has its shape again if it had none (`0x498140`, holding
  all the wood it takes, but staying in state 4), and the shape loses
  100 wood (`0x4ba2c0`). If that took it down a stage or left no wood,
  one of its places to burn is drawn (`r %` how many come before the
  first with no z, from those at `0x1c`) and a mark (effect 76) is left
  there, its own life drawn at its set-up and then `(r & 0xff) + 6000`.
  The shape then sends nobody for wood for `SW_BLDG_DAMAGE_DELAY` turns
  (`0x94`, 1200 here) and is marked as burned by `0xaf` (`0xa0`, not
  ported). With no wood left the shape and the building are removed
  (`0x4ef180`): the shape's cells are freed (`0x4ba410`); the building,
  unless more came to it than it holds, is pulled down (`0x403820`,
  which calls `0x403860`, see "Brought down"), and a count of buildings
  burned down is kept (`0x41b550`, which adds to the tribe's tally).
* At 0 it goes into state 1, under way again, with its shape.

The shape of a building, once begun (`0x4b8bb0`), counts `0x94` down by
one every turn down to 1, and on a 16th turn with workers by one more;
while it is not 0 it sends nobody for wood and is not done with. (Run
out, the marks on its cells with time left get 16 turns, `0x40afd0`;
not ported.) While its building burns, every 16th turn each of its
workers flees: one on a cell taken by a building or shape runs off
stung; any other forgets its way (`0x4e9b40`) and goes into its kind's
default state; one past saving stays as it is. It then counts as
having no workers.

**Dismantling** (packet `0x40`, `0x40a0c0`) sets bit `0x80` of a
building's `0x9d`, or clears it. An order of a kind with `0x80000` in
its flags (6, to build, and 8, to go in) about a building with the bit
is made one of kind 10, to dismantle it: as it is made (`0x438730`),
and, as the bit is set, for every order in use; a person of the
building's tribe carrying one out has it as a new order. Those inside
come out one by one, their orders taken away, each with an order of
kind 10, in the default state. Cleared, the orders of kind 10 about it
are cancelled.

A turn of kind 10 (`0x497a30`, in state 10) first clears the low three
bits of `0x10`, and in every stage but 3 sets 4 there (it may walk into
its building). Each stage sets itself up on its first turn (flag
`0x40000000` of `0x0c`).

* Told, one not a brave of the building's tribe is done. It rests at
  the yard (`0x4044b0`). On a cell of the building with no wood it is
  at stage 2, else 1.
* 1: it walks to the yard (a new speed drawn); within `0x70` of it, on
  an even turn, it lays down what it carries and goes to 2.
* 2: it walks straight to the front (`0x404420`); within `0x238`, to 5.
* 5: it lets out all inside; it steps off to the place a drawn way
  (`& 0x7ff`) from the front, as far as the word at `0x22` of the
  building's row (`0x100` for a hut), drawing the way and then a speed;
  there, to 3.
* 3: it stands chopping for a draw `& 0x1f` and `0x20` turns. Then,
  with the shape's `0x94` 2 or more, back to 2; with all the wood it
  can carry, to 1; else the building has its shape again, holding all
  the wood it takes, and is under way (`0x498140`), and the brave takes
  what it can carry from the shape (`0x4a7860`). With wood left it
  goes to 1; with none the shape and the building are removed, and it
  goes to 4.
* 4: it walks straight to the yard and is done; the building gone, it
  is done at once.

A shape removed frees its yard: cells are no longer marked as one
(`0x4000`). `turns` and `play` match on all 2400 turns of
`dismantle.jsonl`.

Checked with `pop-oracle turns` and `play` on `cast-lightning-hut`: the
blue shaman casts Lightning on a small hut with one brave inside on
turn 90. It burns from turn 101: six fires and Lightning's own, the
brave runs out on turn 109, the hut loses a log on turn 149 (down to
progress 2, with a mark), and on turn 228 it is under way again. Every
turn comes out the same in `turns` up to 300, and `play` keeps every
thing in its place.

### Brought down

A building whose ground moved too far, or too much of which went under
water (see "Keeping its ground"), comes down: unless it has flag
`0x100000` of `0x0c` it goes into state 3 (`0x4030c0`), which sets that
flag, 2 turns at `0x67`, and, leaving its state, takes away its hull
and smoke; whether or not, it gets flag `0x40000000` and keeps why at
`0x2d`. It does so from any state but 3, burning or under way too. Its
turn (`0x403280`) goes on to its state's code in the same turn, so it
has its first turn in state 3 at once (`0x406f40`):

* `0x67` goes down by one. At 1, those inside come out (`0x407490`).
* At 0, one that stood too far off its ground (1) breaks up: every face
  of its model makes a piece (`0x407860` with a progress of -1, see
  "Pieces"), but below progress 4 (`0x78`) only the faces with that
  progress's bit at `0x3b`; then it sends out a wave (effect 1 of its
  tribe, set up with `0x50b6f0` as Lightning's: 3 turns, 2 rings, 5 at
  most, lift `0x62`, push `0x8c`). One the sea took (2) is handed
  (`0x892443`) to a ruin made where it stands (type 10, model 19, of its
  tribe). Unless more came to it than it holds (`0x40` of `0x14`), it is
  then pulled down (`0x403860`): those inside come out, its cells are
  freed (`0x403a00` modes 0 and 4: no tribe, no slot, flags `0x200` and
  `0x20000` cleared), it no longer marks the land its tribe may build on
  (`0x4f6cc0`), and its shape, hull, smoke and add-on are removed (what
  a guard tower, temple or prison does to its tribe is not ported); and a count of
  buildings brought down is kept for the tribe at `0xaf` (`0x41b550`).
  Then it is removed.

**The ruin** (set up at `0x500d1b`) takes the model, look (`0x33` to
`0x3c`), angle and the rest of the record from `0x68` on of the
building handed to it; it has `0x50` turns at `0xa7`, stage 0 at `0x2d`,
and goes into state 18. (It also tells how much is left of others,
`0x89ce61`, which is not ported.) Its turn (`0x503550`):

* `0xa7` goes down by one; at 0 it is removed.
* Its front (`0x404420`), moved to the middle of its cell, is where it
  looks from. Each cell of its footprint with bit 1 or 4, and round one
  with bit 4 the eight about it as well (the first looked at being that
  at -x and +z), that is sea (bit 2 of its kind's row at `0x5aa328`)
  votes for the eighth of a turn (`((angle & 0x7ff) + 0x80 & 0x700) >>
  8`) its middle lies in from there. Each eighth then counts its votes
  and those of the two beside it, and the first with the most is the
  way. If as many of the first looked at as there are cells were sea,
  it keeps the way it had (`0x92`); else, unless that many votes is
  what it had (`0x94`), the way is the new one, kept with its votes.
  (The building's add-on is at `0x94` to begin with.)
* Once it leans (`0x6c` or `0x6e`, taken as no more than `0x400` either
  way) more than `0x38`, it slides (stage 2).
* Stage 0: it heads (`0x86`) and faces (`0x88`) the way, sinks at 1
  (`0x8c`), and turns (`0x90`) by which side of its angle the way is
  (`0x4e9ba0`), or, if it is that way or more than `0x3ff` from it, by
  its age: -1 on an even turn, else 1. It then leans (below) and is done
  for the turn, in stage 1.
* Stage 2: it slides faster (`0x8a` up by 2, to `0x1a`), the corner it
  was placed by (`0x7a`) and its place both moved by that much the way
  it heads.
* It faces the way, sinks 2 faster every eighth turn of its age (up to
  `0x14`) and sinks that much, turns its heading toward the way by 5
  at most (`0x4e6c80`), and spins (`0x8e`) 2 faster while its heading
  is on the side of its angle that it turns, else 6 slower; once it
  stops it turns the other way. Its spin is at most `0x38`, and its
  angle turns by it.
* It leans (`0x503e60`): by its heading's eighth, x and z of (2, 0),
  (1, -1), (0, -2), (-1, -1), (-2, 0), (-1, 1), (0, 2), (1, 1), times 8,
  are added to how far it leans about x and z, kept from `0x272` to
  `0x58d`.

Checked with `pop-oracle turns` and `play` on `cast-quake-huts`: the
huts set burning by the cracks come down on turns 160 and 161, the
small one taken by the sea and the medium one off its ground; the
pieces of the one, the wave, and every turn of the other's ruin come
out the same. A brave thrown into the sea there drowns on turn 163 (state
2's turn, `0x4d5b60`, is not ported), where the recording stops; run on
to 260 turns, every one of the ruin's 80 turns matches.

### Training

The temple and the spy's, warrior's and firewarrior's trainers (bit 1
at `0x48` of the row) hold one each (`0x20` of the row, as for every
building: the executable has 5 there, but in the game it is 1, and what
sets it has not been found) and train those sent into them to be the
kind at `0x31` of the row: preacher, spy, warrior and firewarrior.
Others sent in meanwhile wait in a line at the door.

**Going in.** One is sent with order kind 8, as to a hut, and goes in
at the door in the same way (`0x407150`). It takes its place among
those inside, but it is only marked inside (bit `0x800000` of `0x0c`,
`0x4d80e0` with mode 3): it keeps its order and its place on the map,
and stands where it is. Its stage becomes 12, and on its next turn 13,
when it stops; there it stays.

**What is asked.** As one goes in or comes out, the trainer works out
what those inside are worth (`0x408d20`): the sum of what each counts
for in its tribe (see "The tribe's numbers") but for those already of
the kind it trains, or nothing if that is less than one of the kind
counts for. With something, bit `0x80` of `0x9c` says it is training,
and its price at `0x96` is the mana for that many of the kind
(`0x41b0c0`): the cost of one for the tribe's player (`0x20` of the
people table's row for a human, `HUMAN_TRAIN_MANA_WARR` and so on:
3500 for a warrior or a preacher, 4000 for a spy or a firewarrior;
`0x24` for the computer, `CP_TRAIN_MANA_*`: 1000), times the band for
how many of the kind the tribe has (`0x5aa578`: fewer than 4, 8, 12,
16 and 21, and more, `TRAIN_MANA_BAND_*`: 100% to 250%), held to
`0xffff`. In its turn while training (`0x405b80`) it works the price out
again with none yet or on every sixteenth turn of its own.

**Being paid.** When a tribe's mana is shared out (`0x41a590`), before
the spells: each of its trainers, its buildings' list newest first, has
bit `0x1000` of `0x14` cleared. One not training gives back what it has
been given (`0x98`), up to 100 a turn. Half of the mana come in is
shared among those training, each having no more than a 32nd of its
price nor more than it still wants (when it has a share of 32 or less
and wants more, bit `0x1000` of `0x14` is set). On map 84 blue's warrior
trainer is given 40 every fourth turn.

**Trained.** Once it has been given its price, what those inside are
worth over what one of the kind counts for is how many it makes
(`0x4ed8a0`), at its front and facing as it faces, and braves for what
is left over. Each is given an order to walk to the place beyond its
yard where a hut looks for braves (kind 3, flag `0x20`), and bit `0x10`
of `0x0c`. Those who went in, but any of the kind it trains already,
come out (`0x407490`), lose their orders and are removed. A computer
player's tribe (`0xc1f` 1) is given back what it was given (`0x41a4f0`).
Its price and what it was given go back to 0, bit 4 of `0x9d` is set and the game's
turn written at `0x7e`.

**The line at the door.** A building whose row has `0x800` at `0x48`
(the temple and the trainers) keeps a line at its door: its first at
`0xa2`, each in it naming the one behind (`0x85`), marked as in a line
(bit `0x20` of `0x14`) and keeping its place in the line at `0xaa`.
Going in (order kind 8, `0x434610`) goes on from what is described for
the hut:

* Told (stage 0), one already in the line keeps its place: stage 3, its
  place looked up, stopped if within `0xc` of where it was going, and
  sent (a route, no draw) to the spot of its place; one not found in
  the line has `0xa9` set to 1. Otherwise it goes straight to stage 4
  only if it stands in a cell of the building, the line is empty and
  fewer are in and coming than the building holds.
* Stage 1: if the line has changed (bit `0x2000` of `0x9c`, below), or
  this is the turn it was told, it is sent to the spot of the last in
  the line's place. On an even turn, within `0x537` on both axes of
  where it is going, with anyone in the line or as many in or coming as
  the building holds, it goes to stage 2.
* Stage 2: it joins the end of the line (`0x409b10`), its place one more
  than the last's, is sent to that place's spot and draws a speed, and
  goes on into stage 3.
* Stage 3, every turn: bit `0x200000` of `0x0c` is set. If it is first
  in the line, stands still, the building has room and its countdown at
  `0xab` is 0, it goes to stage 6 and the countdown is set to 16.
  Otherwise: `0xa9`, if set, is counted down, and at 0 the one behind
  gets 2 there and this one takes the place after the one ahead of it
  (`0x409bd0`), or 0, is sent to its spot and draws a speed. Within `0xc`
  of where it is going, on both axes, one still moving stops and faces
  the spot of the place ahead, or the front for place 0 (aim facing,
  bits `0x80` and `0x1000`); and on a turn its age is a multiple of 16,
  with `0xa9` at 0, one already of the kind the building trains changes
  places in the line with the one behind if that one is not (each sent
  to the other's spot with a draw, both with `0xa9` at 1). Further off,
  one moving counts `0x70` down and at 0 begins again (stage 0); one
  standing draws a speed and sets `0x70` to `0x100`.
  Leaving stage 3, the line is tidied (`0x409580`).
* Stages 4 and 5 are those of the hut, but one turned away, the building
  being full or as many coming as it holds, goes to stage 8 rather than
  give up.
* Stage 6 draws a speed and sends it to the yard, stage 7; there, on an
  even turn within `0x70`, it goes to stage 4 to go in.
* Stage 8 clears the bits of how it enters (`0x10`), draws a speed and
  sends it to the yard, stage 9; there it begins again at stage 0.

Tidying the line (`0x409580`) takes out of it everyone who does not
belong there any more: anyone not under orders (state 10 or 14) with an
order of kind 8 for the building, not cancelled, and in stage 3
(`0x409500`). Each taken out loses its mark and the one it named. The
first place one was taken from, or 0, is written at `0xac`, and bit
`0x2000` of `0x9c` set. The first of those going in to take its turn
after that clears the bit and gives the one now at that place `0xa9` of
2, so that it and those behind it move up two turns apart. The
building's own turn (`0x403280`) tidies the line when anyone in it does
not belong (for the rows with bit 8 at `0x49`), counts its `0xab` down
first of all, and one coming out (`0x407490`) sets `0xab` to 12.

The spot of each place (`0x409710`) is worked out from the yard. Place
0 is the yard itself. The way from the yard to the front, rounded to a
quarter turn, says where the line starts: beside the yard, on the
nearest odd multiple of 64 below the yard across that way and at `0x40`
or `0x1c0` into the yard's cell along it, heading a quarter turn back
from it. Each next place is a step of `0x80` on: first it turns a
quarter towards the building if the cell a step that way is not
covered by it (bit 1 of the footprint's cell), then back a quarter if
the cell a step ahead is not ground kept clear for it (bit 4). The
cells are looked up by how far off the footprint's first cell a step
is, either way and across the map's edge, a whole cell to `0x200`, with
no care for where the footprint ends.

### The guard tower

A guard tower of a human player calls nobody in. A computer player's
does (`0x4055f0`, its own branch for model 4): on every sixteenth turn
of its own, with room, it looks only in the cell its yard is in (not
moved beyond it, as a hut's look is) and calls in the first of its
tribe's people there that is not a brave, on the same terms as a hut
calls a brave. On level 22 green's tower calls in a firewarrior
standing at ease by it on turn 31. One sent to it goes in as into a hut
(`0x407150`), and it holds one. That one is not taken off its cell: as its
orders are taken away (`0x4d80e0`), a person standing in a cell of a
guard tower (`0x40a3f0` with model 4) is moved (`0x4ee580`) to the
tower's second place, and the height of that place goes into its
`0x1c`, while its own height stays the ground's.

The three places on a building are worked out by `0x404540`: across,
`0x7a` of the building less its footprint's placing cell times `0x100`,
plus the place's first byte times 32; along, the same with `0x7c` and
the third byte; and up, the second byte times 16. For places 0 to 2 the
building's smoke offset is added, times 4 each way (`0x4047b0`). The
offsets are read from `data/smoke.txt` (`0x404640`), lines of `SMOKE`,
an index, a facing and x, y and z; the index of a building is looked up
by its record (`0x404990`, for records `0x50` to `0x8e`), and only the
other tribes' buildings have one. Blue's tower, on footprint 1 facing 0,
has its second place at (26, 30, 24): in `tower-watch` brave 1775 goes
in on turn 619, to (20288, 5888), 480 above the ground.

### Smoke

A building of the tribe played at this computer (`0x89c6f0`) smokes
while anyone is in it, if its row has bit `0x10` at `0x49`: the three
huts and the guard tower. `0x40c4e0` sees to it as one goes in
(`0x407150`) or comes out (`0x407490`), and on every 32nd turn of the
building's age. The smoke is an effect only shown, its slot kept at
`0x92` of the building: model 74 when as many are in as the building
holds (the byte at `0x20` of its row), model 75 when fewer. Smoke of the
wrong kind is taken away first, and 74 is wrong unless exactly as many
are in; then, with none there and anyone in, the right one is made. It
is set up in state 61 (`0x50c150`) at the place on the building that
`0x33` of its row names (`0x404540`; 0 for the small hut and the tower,
1 for the medium hut and 2 for the large), at that height above the
ground. Nothing in it draws from the game's seed.

Model 74 puts up a puff of model 75 now and then (`0x50c260`): on a turn
its age is a multiple of 8, when a draw from the sounds' seed
(`0x89bc72`) has its low five bits at most 1. Such a puff goes after 16
turns. A lone 75 comes and goes by draws from the same seed but is never
removed.

`pop-sim` shows the smoke for the tribe a human plays, but makes no
puffs, as they go by the sounds' seed. `pop-oracle play` gives our
world those the recording has (a 75 no building has at `0x92`), so
that each takes its slot.

### Boat and balloon huts

One sent into a building whose row has bit `0x40` at `0x48`, a boat or
a balloon hut, goes in as into a hut (`0x407150`), but keeps its orders
and stays on the map, as one going into a trainer does (`0x4d80e0` with
3). Reaching the door in stage 5 it goes on to stage 10, which clears
`0xa9`, sets bit `0x100` of `0x76` (what it does there begins anew) and
goes on to stage 11 (`0x4da5b0`) in the same turn. In stage 11 the
order is done only once the hut is gone.

With `0xa9` clear it works at the vehicle. Beginning anew it goes to
activity `0x2f`, with `0x70` at 0, and may walk into finished buildings
(2 at the bottom of `0x10`). Every turn it stands `0x26` of the hut's
row above the ground (`0x1c`; 70 in a boat hut, 116 in a balloon hut).

* `0x2f`: new, it sets off (a speed is drawn) straight for the hull
  (`0x409f90`): the hut's front (`0x404420`) moved the way the hut
  faces by `0x200` in a boat hut, and a quarter turn less by `0x500` in
  a balloon hut. Within `0x238` of it on both axes (every other turn):
  `0x30`.
* `0x30`: new, it draws a direction and goes straight to the place
  `0x80` from the hull that way (`0x24` of the row), facing that way
  at once; no speed is drawn. Within `0x70` (every other turn): `0x31`.
* `0x31`, hammering: new, it stands, with `0xaa` at 16 plus a draw's
  low five bits. Each turn `0x70` goes up by one and `0xaa` down by
  one; used up, `0x2f`.
* `0x1f`, sent out: new, it sets off straight for the front. Within
  `0x70` (every other turn) it sets `0xa9` to 1 and begins anew.

With `0xa9` at 1 it is out for wood. Beginning anew it stands at the
ground (`0x1c` 0), goes to activity 2 and may walk into no building;
then it fetches wood for the hut as stage 7 of building does for a
shape (`0x496750`, see "Fetching wood"), the building begun, the yard
and front the hut's, the search the hut's `0x66`, and on the way to the
front it may walk into the hut (4 at the bottom of `0x10`). Having
handed the wood over it clears `0xa9` and begins anew. The wood goes to
`0xa4` of the hut (`0x4a7860`), as far as the vehicle wants more: the
word at `0x5a794b` of its model's 23 bytes, the model at `0x31` of the
hut's row. The balance file sets those (`WOOD_VEHICLE_BOAT1`, 400, and
`WOOD_VEHICLE_AIRSHIP_1`, 300) over the exe's 600 and 1000.

The hut's turn (`0x406600`) counts those inside and those of them out
for wood. With two or more, and fewer than half of them (rounded up)
out, the first that is not is sent out (`0xa8` to `0x1f`, new). With
only one, it is sent out once its `0x70` is `0x50` or more and it is
not out already. With two or more, one of them not out, some wood at `0xa4`
and nothing at `0x84`, the hut puts up what shows the vehicle being
made: a thing of type 6 and model 7 at the hull, of no tribe, its slot
kept at `0x84`; standing in a building's cell it is as high as those
at work there (`0x4fc200`). Should that thing be gone, `0x84` is
cleared.

### The vehicle a hut makes

Once the hut's wood at `0xa4` is as much as its vehicle takes, and one
of those inside is idle and the hut has a way out, the rest of
`0x406600` makes the vehicle. The wood goes to 0. Where it comes out is
the middle of the first cell of the footprint with flag `0x10`, the
footprint laid out from the building's corner (`0x7a`, `0x7c`) as the
way it faces turns it. The shallows (`0x1000000`) of the cells in rings
0 to 4 round the hut are cleared (`0x40b6d0`), and the vehicle is made
and set up (`0x4631b0`, `0x463ba0`):

* flags `0x92` get `0x200000` (made by a hut) and `0x80`, and `0xa1` the
  hut's tribe;
* it is put in the nearest cell that fits it (`0x464ae0`, below, with
  no driver), at the height of the ground, facing the way to land there
  (`0x465580`: the shore's way to the water and `0x400`, or 0 with no
  shore);
* its life `0x98` is the model's (`VEHICLE_LIFE_BOAT`,
  `VEHICLE_LIFE_BALLOON`, both 8000), and it goes into state 1. Going
  into state 1 (`0x463370`) clears flags 1, `0x100` and `0x10000` and
  sets `0x4000`, and clears `0x5f` and `0x9f`.

The thing showing the hull is taken away, and the vehicle is moved to
where it comes out, at the height of the ground and still. It faces
the way to land there and `0x400`, and gets flags 4 and `0x8000` (of
`0x0c` and `0x92`). The idle one inside leaves the hut (`0x407490`) and
gets in (`0x4657d0`): the first free seat (`0x7a` on, a word each) is
its, flag `0x200` of `0x92` is cleared and 2 set, `0x9a` is 7, `0x9e`
counts one more aboard, and `0xa1` and the vehicle's tribe are the
person's. (`0xa2` is the task of a computer player's that holds the
vehicle, its index and 1: a boat so held is not one to board on the
way, `0x4663c0`.) The person is in the air (`0x10` and `0x400`), held (`0x4000`
of `0x0c`, `0x4d8250`), with `0x9f` the vehicle; its fidget `0x7e`
ends. Everyone aboard is put in their seat (`0x465ea0`): from the
vehicle along its facing by the seat's second number, then a quarter
turn on by its first, and up by its third, facing as the vehicle does
(`0x5d`, and `0x26`, half a turn on for one facing backwards); one
turning to a way (flag `0x80` of `0x0c`) turns to that way (`0x57`).
The seats (`0x5a89e0`) of a boat are at (-40, -128, 48), (-40, -64, 48),
(-40, -16, 48), (-40, 64, 48) and (-40, 128, 48); of a balloon at
(0, -64, 60) and (0, 64, 60).

The driver is then sent off: to where `0x464ae0` finds for the vehicle
with it as driver, or, failing that, to a cell of the sea or of the
shallows (`0x464ce0`) round the point `0xc00` from where it came out
the way the hut faces. The order is a walk (kind 3) to that place
(`0x438730`: a cell along the shore is gone to `0x200` out to sea from
its middle), given as the only one (`0x436ca0`, `0x436d00`).

In a computer player's hut (`0xc1f` of its tribe 1) everyone still
inside then comes out (`0x407490`) and lets go of their orders
(`0x436ca0`: the queue and what is put before it emptied, `0xa6` 0,
flag `0x8000000` of `0x0c` and `0x200` of `0x10` cleared). One coming
out of a vehicle hut keeps standing as high as it did inside while it
is on that hut's cells.

A balloon hut (a row without flag `0x200`) differs. The balloon comes
out where its hull was being made, not on the marked cell, which the hut
needs all the same; it stands as high above the ground as the hull did
(116); and the driver is sent to what `0x464ae0` finds, with no driver,
for a point `0xc00` from there, the way drawn from the game's seed
(`& 0x7ff`). A boat's driver has bit 1 of `0x77` cleared as it takes the
boat out; a balloon's keeps it.

A vehicle fits a cell (`0x464f90`) that has no other vehicle in it; a
boat besides one with no building standing in it, in the shallows, and
with one or two of its corners near land. `0x464ae0` looks for one
from the place asked, then in rings 0 to 16 round it (from their
middles). With a driver and a boat, the driver must have a way there:
a route from the vehicle to the cell's middle `0xa2` and then `0x200`
out to sea; four cells without one and it gives up. For a boat the
place found is `0xa2` out to sea from the cell's middle.

A cell's kind (the table at `0x5aa318`) is from which of its corners
are near land, 1 for its own, 2 for the one along z, 4 for the one
across and 8 for the one along x: kind 0 is land all over, 1 sea all
over, 2 to 5 have two corners side by side near land, 6 to 9 one, 10
to 13 three, and 14 and 15 two across from each other. The way out to
sea (`0x4655f0`) is the column of its row; `0x4ec630` moves a point a
way along it, or along `0x700` where there is no shore.

The finder (`0x420840`, `0x421130`, `0x422020`) looks over land and
water at once: each spot it reaches says whether it is afloat. Afloat,
a cell may be gone through if it is sea all over or has one or two
corners near land, and no other vehicle is in it (`0x465510`); one
there is reached within a quarter. One in a vehicle is routed from
the vehicle, with no shift inland (`0x4ea6b0`).

Anyone in a vehicle sent somewhere (`0x4e9d80`) is first sent
elsewhere (`0x4ec3f0`): in a balloon, or in a boat sent to a cell that
was sea all over when last set up (flag 2 of the kind's row), to the
middle of the nearest cell, in rings 0 to 31 about that one (mode 2 of
`0x49a2f0`), that no other vehicle is in (`0x465510`), for a boat sea
all over, and not on the list at `0x969d92` (three bytes each: the
cell in half cells and a count, how many at `0x969d8e`); the cell goes
on the list with a count of 1 while it holds fewer than 16. With no
such cell, the place itself. In the things' update, after the computer
players and before the groups, every count goes down and those at 0
leave the list (`0x4ec3b0`). On level 12 a boat's driver sent off from
its hut on turn 637 so goes to the middle of a cell of the sea.

The vehicle's own turn (`0x463780`) does not come on the turn it is
made; see "Vehicles" for what it does after.

### What is not ported

None of this has been read closely; the addresses are where to start.

* Of whether a building may stand where it is laid out (see "May it
  stand there"): the reasons told the player, and cell flags `0x4000000`,
  `0x400` and 8.
* Of clearing the ground: stages 5 and 6, for others' people and for
  creatures, which do nothing in the original but send the worker back
  to stage 2. Of fire: what sinks or goes out sooner off the land, what
  burns and is kept (bit 2 of `0x90`), and the sizes of a fire and its
  mark.
* Of sending people off (stage 4): flags 4 and `0x1000000`, and the orders
  of kinds 11, 24 and 25 and the vehicles that it looks at. The order
  given is kept as a walk, without its flags `0x20`; a person who stops
  to look up turns to the first player, as the player at this machine.
* The building's own turn (`0x403280`) but for a hut calling braves in
  and making them, and how it is set up (`0x402ec0`). Of a hut: a few checks before
  it makes a brave (bit `0x10` of `0x0e`, bit 4 of `0x89c668`), and a
  wild man's soul making him again. Of the shape's turn once there is a building: the
  countdown at `0x94`, the workers fleeing a building in state 4, and
  what is done with fewer workers than the model's fewest (`0x12` of
  its row: one for every building).
* More wood for a building that is begun: the paths of stage 7 for a
  shape with a building (`0x438f20`, `0x439030`), and buildings asking
  for wood in the finder (`0x494490`). Of the marker's list, the other
  kinds of building that want wood by a flag of their row.
* On giving a shape up: `0x42cfc0`, called when `0x9e` is 10, the bits of the
  tribe's record at `0x89db05` that `0x4b9190` clears, and workers with
  flag `0x10` at `0x0e`, which are left alone.
* Of trees: a tree's size at `0x68`; of where a new one grows from a
  stump, cell flag `0x10000` and things of type 10, model 16.
* Of a building keeping its ground: being brought down (state 3) with a
  point too far off or too much of it under water. Of the way out to
  sea: with another building beside it, that building is jolted in the
  end instead of the land round the hut.
* Of training: going in when the row has `0x40` at `0x48` (stages 10
  and 11, `0x4da5b0`); bit 8 of `0x77` set as one is sent to a trainer;
  bits `0x2004` of `0x0c` sending one in the line back to stage 2;
  people already of the kind it trains being sent out of a
  trainer that is not training, every sixteenth turn; one trained
  taking over the orders still queued for the first who went in
  (`0x43b120`); mana given back to a computer player (`0x41a4f0`); and
  the player's panel for a building that is
  training (`0x509290`, `0x504060`), a thing of type 10 and model 3 that
  takes a slot, so that `play` has one thing fewer than the original
  while its trainer trains.
* Of boat and balloon huts: the dead taken out of the hut (`0x407490`
  from its turn); a balloon made, which is not snapped to the shore the
  same way (only another vehicle and cell flag 2 keep it from a cell);
  the finder's moves between land and water, getting in and out; and
  the driver's own turn aboard, which on the turn the boat is made sets
  its `0x49` and `0x4d` and ends its work at the hut.
* The puffs of a full building's smoke, which draw from the sounds'
  seed (`0x89bc72`), so that `play` has one thing fewer than the
  original for 16 turns at a time once a building is full.
* Of the finder: the test for fog,
  the mask of ways that are not safe (byte `0xf` of a cell, `0x419480`),
  and `0x5178d0` in full (whether one can stand in a cell; `pop-sim`
  asks only for ground that can be walked on).
* Flag `0x200` that a cell gets as stage 9 is entered.

### How this is checked

`scenarios/build-hut.jsonl` has six braves lay out a small hut on map
84, and runs for 420 turns: one fetches a log, the others level the
ground, everyone steps off it, and on turn 408 the hut is made. Every
turn of every person, of the shape and of the trees comes out the same,
and so do the land on each of the 54 turns that change it, the routes,
the searches for wood and their book-keeping, and the random seed. The
recording ends before more wood is fetched for the hut.

`pop-oracle turns` gives each building of the recording the cells its
footprint covers, from its corner and the way it faces, as the land of
the recording does not say which cells are whose.

That is `pop-oracle turns`, which starts every turn from the recording
and so cannot see what a packet does before the turn: the shape being
laid out, with its height. `pop-oracle play`, which runs on its own from
the level file, shows that too, and it ends all 420 turns with every
thing where the recording has it.

`scenarios/build-boat.jsonl` makes four trees and has everyone lay out
a boat hut facing 2 at the shore. It is begun on turn 425 and finished
on turn 780; its way out to sea is dug on turns 784 to 786, and its
ground is then kept level. All 1500 turns come out the same in `turns`,
land included, and `play` keeps every thing in its place.

`scenarios/train-warrior.jsonl` builds a warrior trainer as
`build-warrior` does, and on turn 1152 sends one brave into it. It goes
in on turn 1170 and comes out a warrior on turn 1521, once the trainer
has been given its 3500 mana; the warrior walks out beyond the yard and
rests. All 1700 turns come out the same in `turns`, and `play` keeps
every thing in its place, but for the panel above.

`scenarios/train-queue.jsonl` builds a warrior trainer as
`build-warrior` does, and on turn 1157 sends all six braves into it. The
first goes in on turn 1176; the others line up along the trainer's wall
from turn 1159, and one at a time, as the one before comes out a
warrior, the first of the line goes in: on turns 1395, 1636, 1900, 2191
and 2599. One of them, sent back to the yard as the trainer filled,
begins again and joins the line's end. All 4000 turns come out the same
in `turns`; `play` keeps every thing in its place, but for the panel
above.

`scenarios/tower-watch.jsonl` builds a guard tower as `build-tower`
does, and on turn 602 sends one brave into it. It goes in on turn 619
and stands on watch at the top, and the tower smokes. All 1000 turns
come out the same in `turns`; `play` keeps every thing in its place,
but has one thing fewer than the original while a puff of the full
tower's smoke is up.

How high one stands on a tower (`0x1c`, from `0x404540` as it goes in,
`0x4d80e0`) goes as it comes out, or moves: `0x4e6d00` sets it to 0
unless its cell is a building's whose row has a word at `0x5a724e`,
which only the boat huts' (70) and the balloon huts' (116) have. It does
so at the start of each turn of anyone not inside a building, moving or
not; coming out does not itself (`0x407490`), so one let out after its
turn keeps the height until the next. On level 5 red's preacher who
comes out of a tower on turn 1827 so has it 0 that turn.

`scenarios/boat-work.jsonl` builds a boat hut as `build-boat` does,
and on turn 805 sends four braves into it. They go in on turns 807 to
815, walk to the hull and hammer, and two at a time are sent out for
wood, the first on turn 815. With the first 100 wood in, on turn 1022,
the boat being made shows; on turn 1443 the hut has the 400 it takes.
Recorded for 2300 turns, on turn 1443 the boat is made with one of
them at the helm and sent off; see "Vehicles" for the rest.

## Vehicles

A vehicle (type 4: model 1 a boat, 2 a balloon) keeps, besides what a
hut sets up (see "The vehicle a hut makes"):

| Offset | What |
| --- | --- |
| `0x26` | The way it faces |
| `0x2c` | Its state: 1 standing (a balloon 2), 3 going, 5 sinking, 7 empty and adrift, 8 beached |
| `0x2d` | Adrift, 1 while on its way to a place |
| `0x49` | How fast it is thrown along x, up and along z (to `0x4d`) |
| `0x4f` | Where it drifts to, adrift |
| `0x57` | Where it comes in to land, with flag 1 |
| `0x5d` | The way it goes |
| `0x5f` | Its speed |
| `0x61` | How far it turns round a turn, thrown |
| `0x6e` | How far it leans, shown |
| `0x7a` | Who sits in each seat, the first the driver |
| `0x92` | Flags: 1 coming in to land, 2 put those aboard in their seats again, `0x80` just set up, `0x100` in the cell it lands in, `0x4000` look round, `0x8000` take a step though standing, `0x4_0000` thrown too low to leave the ground |
| `0x98` | Its life |
| `0x9a` | Turns before it sets off |
| `0x9c` | How far it swings a turn to get round something |
| `0x9e` | How many are aboard |
| `0x9f` | Turns it holds back, having nearly run into another vehicle |
| `0xa4` | Turns it has swung round something |
| `0xa6` | Turns before those aboard may ask the way again for that |

The row of the movement table is `0x30`: 12 for a boat, 13 for a
balloon; a boat's top speed is 110 and its least 12.

### Going into a vehicle

A packet `0x57` with order kind `0x16` and a vehicle's slot, and its
half cell in `b`, sends those picked into it. A turn of the order
(`0x435160`, case `0x16` of `0x432590`) is done, and the person's speed
0, when the vehicle is gone, or has gone 10 half cells or more from
where it was told (squared distance 100, `0x450590`), or for a human
player's person already in a vehicle of the same model, or once the
vehicle may not be got into (`0x4666f0`: flag `0x1_0000`, full, not at
rest by `0x465650`, or with someone in it whose first seat is not one
of the person's tribe). Otherwise:

* Begun anew (flag `0x4000_0000` of `0x0c`, cleared), it walks
  (`0x4d4f40`) to the place by the vehicle (`0x466190`), or for a
  balloon (bit 1 at `0x0d` of the vehicle's row at `0x5a7940`) on a
  cell free to rest in by `0x518200` with 1, to the balloon itself.
  `0x466190`: in a cell part land and part sea as last set up, a place
  by the corner of its cell (`x & 0xfe00`, `z & 0xfe00`) by the byte at
  1 of the cell kind's row at `0x5aa328`, the way to the water: 1
  (-`0x80`, -`0x80`), 2 (-`0x80`, `0x100`), 3 (-`0x80`, `0x280`), 4
  (`0x100`, `0x280`), 5 (`0x280`, `0x280`), 6 (`0x280`, `0x100`), 7
  (`0x280`, -`0x80`), 0 (`0x100`, -`0x80`), facing (that and 4) `& 7`
  eighths; elsewhere `0x200` (a balloon `0x400`) out the way the
  vehicle faces. Not free to rest in (`0x518200` with 1, which takes a
  cell part land too), each next eighth of a turn round it is tried,
  `0x300` (`0x400`) out; with none, where the vehicle is.
* Near enough (a balloon within its size, the `i16` at 9 of its row,
  and `0x38`, of the balloon; otherwise within `0x137` of where it is
  going on both axes), not in a vehicle and not fidgeting (`0x7e`), it
  gets in (`0x4657d0`), and one of a human player's gives up the other
  orders of kind `0x16` in its queue for a vehicle of the same model
  (`0x43dc20`).
* In a vehicle (`0x9f`) other than this one and within `0x237` of it,
  it gets out (`0x4659d0`) at a place `0x300` out towards it (or by
  `0x466190` where that is not free) and gets in (not ported).
* In this vehicle and done fidgeting, it is done.

Getting in (`0x4657d0`) takes the first free seat: besides what
"Made by a hut" says, it is shown getting in (`0x4d4040` with the row
of `0x5a6dce` for its model, 96 for those but the shaman, or `0x5a6d98`
carrying wood, 80; the shaman 424), its `0x7e` is that drawing's
frames times a byte of its row at `0x5a6afb` and 1 (4 for a brave,
5 for a shaman, 8 for a firewarrior; 1 carrying wood, whose drawing
has one frame, so that it is in its seat on the vehicle's next turn),
flag `0x80` of `0x76` is set, a balloon gives it flag `0x200_0000` of
`0x10`, and `0x1000_0000` is cleared. One not in the first seat, with
the driver (`0x4668b0`, the first aboard moved up to the first seat if
it is empty) another, a route of its own (`0x63`) other than the
driver's and going within `0x1b7` of where the driver goes on both
axes, gives up its route and takes up the driver's (`0x4ea460`,
`0x4ea3b0`, which counts a walker on it even when that is 0, no route)
as far along as the driver is (`0x67`). One who gets in on the way along its
route (`0x4eadc0`) then goes on by its route as it is after getting
in, so one that has taken up the driver's steers for the place after
the driver's, and is put back in step with the driver as the driver
goes on: each time the driver's place on its route steps on, everyone
aboard on the same route is given the driver's place (`0x67`) and
waypoint (`0x53`, `0x57`), with flag `0x1000` of `0x0c` set and `0x80`
cleared.

While its `0x7e` is not 0 one getting in is not put in its seat but
brought towards it (`0x465ea0`), and the vehicle gets flag 2: it goes
the way to the seat by the distance (`0x4503f0`) over `0x7e`, turns
from the way it faces towards the vehicle's by the angle between
(`0x4e9b70`, `0x4e9ba0`) over `0x7e`, and is as high as the seat and
the height between over `0x7e`, and `0x14`, 100, 100 and `0x28` more
at `0x7e` 4 to 1. At 3 it is no longer in the air (`0x400` of `0x10`),
and at 1 or less the vehicle bobs (`0xa0` 1).

### Getting out of a vehicle

An order of kind `0x17` (case `0x14` of `0x432590`) gets one out at
once and is done (`0x435160` with 1): in no vehicle, it is just done,
resting where it meant to before (flag `0x100`). Otherwise it means to
land `0x300` out from where it is the way to the order's place (the
angle by `0x586074`, the place by `0x4e6a70`); where that cell is not
free to rest in (`0x518200` with 0), at the place by the vehicle
(`0x466190`, height 0). It gets out (`0x4659d0`) towards there, and is
to rest there (`0x68`), or by the yard of a building there (`0x4044b0`;
then `0x405090`), its spot in its cell (`0x82`) none.

`0x4659d0`, with someone aboard (`0x9e`), finds the person's seat;
then:

* the person's `0x9f` is 0, flag `0x200_0000` of `0x10` cleared and
  `0x400` (in the air) and `0x100_0000` set;
* its speed (`0x5f`) is drawn anew as for walking (the movement row's
  speed at `0x5a7b94` and up to a quarter more, doubled with flag 8 of
  `0x16`);
* its velocity is cleared (`0x4e9700`), it is flung `0xa0` the way to
  the place (`0x4e94f0`) and `0x3c` up (`0x4b`);
* flag `0x4000` of `0x0c` (held) is cleared (`0x4d8250` with 1);
* it is shown as getting in (the row of `0x5a6d98` carrying wood, of
  `0x5a6dce` otherwise, which also clears `0x39` and sets `0x37`), flag
  `0x80` of `0x76` is set and `0x7e` is as for getting in.

The vehicle: `0x9e` goes down by one, the seat is emptied, flag 2 is
set (those aboard are seated again), `0xa0` is 2 (it bobs from the
third step) and `0xa1` is the person's tribe. With others still aboard
and the first seat the one left, the next one sitting moves up to it
(`0x4668b0`).

### Its turn

The vehicle's turn (`0x463780`):

1. Thrown (`0x49` to `0x4d`, or a spin at `0x61`), it flies first
   (`0x4ebec0`; see "Thrown and adrift").
2. Standing (states 1 and 2): with flag `0x8000` it is cleared, the
   vehicle takes its step (below; standing still, that is only its
   height), and everyone aboard is put in their seat again. `0x9a`
   counts down. Then (`0x463e80`) the driver is looked for: those gone
   from the seats are let go, and with the first seat empty, the next
   one sitting moves up to it (`0x466760`, `0x4668b0`). Then the first
   aboard with an order of its own (`0x8b` + 2 × `0xa6`), but for one
   to get into this vehicle (kind `0x16`, its vehicle `0x9f` that of
   the order, `0x72`), or a shaman in state 38, takes the helm: it
   changes seats with the one in the first, and with no route asks the
   way (flag `0x80000000`). With a driver
   that has a speed and is not fidgeting, `0x9a` counts down once more,
   and at 0 the vehicle goes into state 3, unless someone of its side
   is walking to get in within 6 rings (`0x465c50`), when it waits 20
   more. That is so while it has a seat left: anyone in a cell within 6
   rings that is not sea all over, of the tribe of the first aboard, one
   allied with it or of no tribe (anyone at all while it is empty),
   walking a route that for a balloon goes to a vehicle (flag 2), and
   for a boat goes partly over water (flag 1) and has the boat's cell
   among the places it has yet to come to. (`scenarios/boat-wait.jsonl`
   has a boat wait for a second brave three times.) So it sets off on the fifth of its turns. Flag 2
   puts everyone in their seats (`0x465ea0`). Every 32nd turn of its
   own (`0x466d90`), standing still, it settles into a cell it may rest
   in (below) and turns towards the land there, 11 a turn; moving, it
   stops.
3. Going (state 3, `0x463f20`): flag `0x8000` and `0x9a` as standing;
   `0x9f` counts down, and at 0 the driver asks the way again. With a
   driver that has a speed, or a speed of its own of 2 or more, it
   gathers way (`0x466a20`): held back it slows to 24/32 of its speed,
   no less than 6; with a driver that means to go it goes from 10 by
   56/32 a turn up to its top speed (a balloon to a quarter of it while
   the way to the driver's next place is `0x38` or more off the way it
   faces); with none it slows by 22/32 a turn, to 1 once it is 5 or
   less. Then it takes its step. Otherwise, at the middle of a cell it
   may rest in (no building, no other vehicle, and the sea all over
   only with someone aboard) it stops and goes into state 1; elsewhere
   it moves 12 a turn towards the middle of the nearest such cell,
   within 16 rings (`0x466fc0`, `0x4651b0`). Everyone aboard is put in
   their seat.
4. As someone lands in it or leaves it, it bobs (`0x466be0`): while
   `0xa0` is not 0 it gets flag `0x8000` (so it is set on the water
   again on its next turn) and `0xa0` goes up by one; at 2, 3 and 4 its
   height goes down by `0x10`, 8 and 4, and at 5 `0xa0` is 0 again. At
   4 a boat (bit 1 of the byte at `0x0d` of its row at `0x5a7940` clear)
   no higher than 0 makes a splash there (type 7, model `0x41`, owned
   by nobody). `0xa0` is set to 1 as one getting in lands in its seat
   (below) and to 2 as one gets out (`0x4659d0`).
5. Every turn (`0x463cb0`) its life counts down, but is the model's
   again while it moves or has someone aboard; at none a boat goes into
   state 5, sinking (a balloon 6). Going into it (`0x463370`) the
   speed is 0, those aboard get out (`0x4659d0`, each given where it
   lands as its resting place and flag `0x10`), and flag `0x1_0000` is
   set. In state 5 a vehicle on the water tips 8 more a turn (`0x6c`,
   while 397 or less) and goes down 8, and is gone at -192
   (`boat-wrecked`); on land (`0x44f980`) it breaks up into all its
   faces (`0x407860`, gently with flag `0x40_0000`, which a vehicle
   wrecked beached has), sends out a wave as a fallen building does
   and is gone (`boat-beached`). The model's points are turned first
   when the thing's angle is not 0 (`0x47fab0` about the upright by
   minus the angle): x' = (c·x + s·z) >> 14, z' = (c·z − s·x) >> 14,
   with s and c the sine and cosine of the angle itself (tables at
   `0x5ddde8` and `0x5de5e8`) over 4. A balloon in state 6 rises `0x50` a turn
   and at `0x400` breaks up the same way. Otherwise, unless
   flag `0x2_0000`, it gets flag `0x4000` every 64th turn of its own and
   any turn it has flown or been thrown (flags 4 or `0x2000` of `0x0c`).
   With it, one not adrift or beached, with nobody aboard and not by the
   shore (`0x465650`: a cell part land, going slower than its top speed)
   goes into state 7. A boat on land all over goes into state 8, looked
   at every 16th turn and any turn it has flown or been thrown (state 8
   is ported: `boat-beached`). Going into state 8 (`0x464710`) the
   speed is 0, those aboard get out (`boat-beached-aboard`: each, the
   first seat first, towards the place by the vehicle, `0x466190`; it
   is to rest in the middle of its cell or its yard's, `0x4044b0`, with
   no spot, and gets flag `0x10`, so it goes into its default state and
   on to rest; still fidgeting from getting out, `0x7e`, it stays in
   state 17 until in the cell), flag `0x1_0000` is set, its life
   is drawn anew from the game's seed, `0xa0` and up to 127 more, and
   with no lean (`0x6e`) another draw gives it 1 or -1 (even), kept to
   `0x7ff`. In state 8 (`0x4648a0`), jolted it is kept on the ground;
   on a cell of land all over (flag 1 of its kind's row at `0x5aa328`)
   a lean below `0x200` grows by 8 and one above `0x600` shrinks by 8,
   else it goes back into its own state (`0x5a7942`). Its life then
   runs down as any vehicle's, and wrecked it breaks up on land. In
   states 1 and 2 a jolt (flag 4 of `0x0c`, which every vehicle gets
   as the ground moves about it) sets flag `0x8000`, so it takes its
   step and rides on the ground as it moves.
6. Flags 4 and `0x2000` of `0x0c` are cleared.

Going into state 1 (`0x463370`) the speed and `0x9f` go to 0, flags 1
and `0x100` are cleared and `0x4000` set; into state 3, `0x9c` goes to
0, flags 1 and `0x100` are cleared, and the way it goes is the way it
faces, or with flag `0x80` (cleared then) the other way.

### Its step

With a speed of 2 or more and a driver (`0x4e7fb0`): `0xa4` counts down
every eighth turn, `0xa6` every turn. The step is its speed along the
way it goes. A step into a cell of land all over is in the way, and so
is one within `0x180` of another boat that is going and not holding
back, in the cells about (`0x517b10`). Then: near another vehicle
`0xa4` and `0x9c` go to 0; into land the step is halved until it can
be taken. Coming in to land, already in the cell, a step out of the
cell counts as one into land, and the speed is what was left of it.
Otherwise, with `0x9c` at 0, it looks a sixteenth either way at a time
for a way round, swings that way `0x44` a turn and loses a quarter of
its speed; near another vehicle it holds back 12 turns, 38 within 64 of
where it lands. It moves (`0x4ee580`).

Swinging, both its ways turn by `0x9c`, and every 25 turns with no
holding back those aboard with a route ask the way again (`0xa6` then
32). Otherwise the way it goes turns towards the driver's next place
(`0x53`), by 7/32 of how far off it is, at least `0x11`; the way it
faces follows by 10/32, at least `0xb`. Coming in to land it steers to
`0x110` past where it lands, the way to the land there, at most `0x4f`
a turn, and turns to face that way, at most `0x38` (with no shore there,
it faces `0xaa` more). As the two differ it leans half as far, up to
`0xaa`. Then the driver's route goes on (below), and its height is the
ground's.

The player's own vehicles uncover the land ahead (`0x450610`; not
ported).

### The driver's route

A person in a vehicle is held, and does not walk; the vehicle takes its
route on for it (`0x4eadc0`). One aboard beginning an order, cancelled
or not (`0x432df0`), clears the vehicle's flag `0x200`, that a computer
player sent it home (kind `0x13`). So does finding a route for anyone
aboard, driver or not (`0x4e9e80`, with `0x9f` set and bit 2 of `0x13`
clear): the route is followed at once, as by the vehicle, which so stops coming in to land where the last route
ended before its own turn steers it. Each place of a route says whether it is
over water; with the vehicle within `0xe0` (on both axes) of a place
over water whose next is too, the driver goes on to the next. Before
the last over water, whose next is on land or that is the last of all,
and while it is within `0x280`, the vehicle comes in to land at the
middle of its cell (`0x57`, flag 1, and `0x100` once in that cell).
Within `0x240` of one followed by land, the driver goes on to the next.
Within `0x240` of the last, if it may land there (`0x4650d0`: no
building, no other vehicle, and sea all over or shallows with one or
two corners near land) the route is done with and the driver's goal is
that place; if not (looked at every fourth turn on the way too, for
either) another is looked for and everyone aboard asks the way again.
Within `0x240` of a place on land, it goes on to the next, and those
aboard get out: towards the middle of the next place's cell if that is
on land too, else of this one's, or, where one may not rest there
(`0x518200`), the place by the vehicle (`0x466190`). Those aboard on
the same route go on with it, steering for that (`0x53`, `0x57`); then
over and over, until none does, each on it gets out (`0x4659d0`) and
any other asks the way again. (With flag `0x8000000` of `0x0c`, those
aboard so flagged are let go of their orders instead: not ported.) A
route with no places is taken to be over the water.

Aboard a vehicle, an order to walk (kind 3, `0x4336c0`) is looked at
every fourth turn as ever, but is done with the vehicle within `0x160`
(on both axes) of the goal (`0x4f`), taken to the middle of its cell
for the driver (bit 2 of `0x13`) or a goal in a cell that was sea all
over as last set up. (Bit 4 of `0x13` instead asks `0x237` of the
person itself: not ported.)

With the route done the driver's order is done as ever, and it rests:
going into state 17 one in a vehicle goes on to state 30 (`0x4d6f90`),
in which it has its spot (bit 1 of `0x76`), a speed of 0 and no route,
and does nothing more.

### Thrown and adrift

A wave (a Blast's: from Lightning, or from a whirlwind over a vehicle)
throws a vehicle in its rings, whatever its side, as it throws people,
and one of another tribe loses 50 of its life (`0x466f00`). It sets
flag `0x2000` of `0x0c` and, on the wave's first turn, flag 8 of
`0x14`.

Flying (`0x4ebec0`), with flag 8 of `0x14` (cleared) it starts
spinning: the larger of how fast it is thrown along x and z, times
`0x155` over `0xc0`, and a draw from the game's seed `% 0xaa`, the other
way if odd; thrown up slower than `0x50` it gets flag `0x4_0000`, else
loses it. It turns by its spin, which goes to 28/32 (to zero) each turn.
With flag `0x4_0000` the ground pushes it downhill (`0x4ebc20`). Its
row of the movement table holds it to `0xc0` along x and z and `0x200`
up or down; it moves by that, no lower than the ground, and falls 40
faster. Falling and on the ground it stops falling. On the ground it
slows by 100 on land all over, where its spin halves too, else by 18;
in the air by 2. With flag `0x4_0000` it stays on the ground. On the
ground, moving along both x and z, not just come down and on an even
turn (`0x2e`), it scrapes: an effect is made where it now is
(`0x4ed8a0`), dust (model 3) on land (flag 1 of the cell's kind at
`0x5aa328`), else spray (model `0x41`); it is of the vehicle's tribe.
(A balloon instead bounces, coming down at `0x28` or faster, back up at
half its speed, and raises the same.) It gets flags `0x4000` and
`0x8000`, and 4 of `0x0c`.

Adrift (state 7, `0x464480`): flag `0x8000` (or 4 of `0x0c`) and `0x9a`
as standing; with nobody aboard and `0x2d` at 0, it picks a place, as a
hut's boat does (`0x464ae0`, with no one to take it there), for `0x80`
turns in `0x9a`, else somewhere `0x1000` off a way drawn from the
game's seed, for `0x40`; flag `0x4000` is cleared, `0x2d` goes to 1 and
flag `0x4000_0000` of `0x0c` is set. Then each turn the flag (cleared)
gives it a speed of 8, `0x9a` counts down once more (at 0 `0x2d` goes to
0 again, with the flag), and it heads for the place and moves its speed
that way if nothing is in its way (`0x4e8900`). By the shore within
`0x50` of the place, or with someone aboard, it goes into state 1.

Its step with nobody aboard (`0x4e7fb0`) goes the way it faces (or,
coming in to land, out from the shore there), unless something is in
its way; its height is the ground's only while it is not thrown up or
down.

**Balloons** (models 3 and 4: flag 1 at `0x5a794d`, ported for the
states below in `balloon-drift`). Set up, one goes into its own state
(`0x5a7942`), 2, which sets its speed to 0 and its height to the
ground's and 200 (`0x5a7947`; flag `0x4000` is not set as for state 1,
so it looks round first when its age comes to `0x40`). Every turn after
the life countdown (`0x463cb0`), unless wrecked or beached (flag
`0x1_0000`), it hovers: with `p` its age (`0x2e`) & 15, folded at 8
(16 − p), its height and that of those aboard goes up by p / 2, down
with bit `0x10` of the age. Where a boat steps (`0x4e7fb0`, flag
`0x8000`) a balloon steps up or down instead (`0x4e8f00`): towards the
height it keeps over where it is (`0x466cf0`: the ground's and 200, or
560, `0x5a7945`, over a cell with flags `0x202`, a tree or a building
standing), or with a speed, the most of three steps of twice its speed
ahead along its heading; at most 22 up or 16 down a turn (`0x5a7b9a`,
`0x5a7ba2` of its row `0x30`, 13). Held back, it gets flag `0x8000`
again; there, it loses flag 4. Drifting (state 7, `0x464480`) it picks
its place with `0x4651b0` rather than `0x464ae0`: none if its own cell
fits, else the middle of the first cell of rings 0 to 16 with no flag
`0x200`, 4 or 2, no other vehicle and, with nobody aboard, some land
(flags `0x3d` of its kind's row). It is kept from a cell only by
another balloon in it (`0x517e50`) that is not held back (`0x9f` 0),
and drifted there it goes back into
state 2. It is never beached: the life countdown beaches only a vehicle
without flag 1. Its life run out (`balloon-rise`), it goes into state
6, as a boat into 5: speed 0, those aboard put out, flag `0x1_0000`.
In state 6 it rises `0x50` a turn, and at `0x400` or higher breaks up
as a vehicle wrecked on land does (pieces of model 144, a wave).

People get into one from within `0x438` of it on both axes (`0x435160`:
the `i16` at `0x5a7949` of its row, `0x400`, and `0x38`), and getting
in each gets flag `0x200_0000` of `0x10` (bit 2 of `0x13`), which
getting out clears. With it, one aboard finds no route (`0x4e9e80`):
sent somewhere it goes straight for its place (`0x4ec3f0`). The driver
going, the balloon goes into its going state (`0x5a7943`), 4: its
heading is its angle. In state 4 (`0x4641d0`) it is as a boat in 3,
but steps as a balloon (`0x4e89a0`): not held back (`0x9f`), it goes on
along its heading at its speed, and another balloon in that cell holds
it back 9 turns (flag `0x8_0000`); out of the cell of the driver's next
place it turns towards that, at most 170 a turn (`0x5a7b90` of its
row). Held back, with flag `0x8_0000` (cleared) it slows to 24/32 and
picks a way to swing (`0x9c`): from another balloon in the cell, not
held back, a quarter of a turn from straight away (a draw, odd one way),
else any way (a draw & `0x7ff`); it goes that way at its speed. Without
a driver it goes on only into a cell a vehicle may be in, else stops.
Either way it then rises or falls. The driver takes it on (`0x4eb9a0`):
within `0x40f` of the driver's next place (each axis subtracted as a
signed `i16`, not the short way round the map), a driver with flag
`0x800_0000` of `0x10` has it come in to land (flag 1) where a balloon
may be (`0x464f90`), else moves the place to the nearest that fits
(`0x464ae0`), or failing that has all aboard take up their orders
again; any other driver gets out towards its goal. Driven no more and
barely moving, at the middle of a cell it may stop in (as it drifts
there) it stops, in state 2; otherwise it moves 12 a turn towards the
middle of the nearest (`0x466fc0` with `0x4651b0`).

### What is not ported

* A thrown balloon bouncing as it comes down hard, with the dust or
  spray it raises.
* A balloon driver's flag `0x800_0000` of `0x10` (set as an order of a
  kind with flag `0x4000` begins, `0x432df0`, for the shaman flag
  `0x10_0000`, and cleared as any other begins) is not kept: it is
  taken to be set while the driver holds such an order. The kinds are a
  walk (3) and going into a vehicle (`0x16`); for the shaman a walk,
  going to fight (19), fighting (21), going for a thing (28) and kind
  29, which is not ported.
* Those aboard shown as they go (`0x4d3ea0`) and bobbing (`0xa0`).

### How this is checked

`scenarios/boat-work.jsonl` recorded for 2300 turns has the boat made
on turn 1443 with one of the hut's braves at the helm; it sets off on
turn 1447, gathers way to 110, goes by the two places of its driver's
route, comes in to land and creeps the last of the way, and from turn
1491 stands. On turn 1898 the hut makes a second boat, with the first
still lying off the shore. Every turn of every thing comes out the same
in `turns` and `play`, all 2300.

`scenarios/cast-whirlwind-boat.jsonl` makes a red boat by the shore
(the debug packet, set up as a hut's but without flag `0x20_0000`) and
has the blue shaman cast Whirlwind at it. The boat stands, settling,
until on turn 216 the whirlwind comes over it: its waves hurt it and
throw it off the shore, spinning, and once down it drifts off empty.
Every turn of every thing comes out the same in `turns` and `play`
over the 400 turns.

## Sounds

The game plays a sound with `0x48a050(thing, sound, flags)` (211 calls,
almost all with the number written out). Its row of 12 bytes at
`0x5acf60` + 12 × sound gives the first of its samples (`u16` at 0), how
many to choose among at random (byte 5), and how loud it is (byte 10,
of 127); with an option (`0x895db6`) and byte 11 set, the `u16` at 2 and
byte 6 instead. Samples count from 1 in the order of `soundd2.sdt`: sound
1 is `chop1` to `chop5`, 4 is `drink1` to `drink7`, 20 `build1` to
`build5`, 83 a building burning, 161 Blast's shot, 162 Lightning, 178 a
burst. With a thing, the sound is heard by how far it is from where the
player looks (`0x450450`, not at all past `0x9000000`), its loudness
scaled by that; bit 1 of the flags plays it without a thing. (Its
channels and the rest are the mixer's, `QMixer.dll`.)

Of up to ten channels (`0x48abb0`) the quietest, by loudness and how
many of its sound play (byte 9 of the row, doubled with flag `0x40` or
2), gives way to a louder sound; but a sound does not start again
within 250 ms of its last start (flag `0x100`, which every sound gets).
Played at a thing, the channel keeps its slot and the thing is marked
sounding (flag `0x10` of `0x10`) until the channel ends (`0x48ada3`).
The sounds that go on are played every turn their thing is not
sounding: a building burning (`0x53`, every turn until it loses a log),
Erosion (`0xa9`), a swarm (`0xa4`), a swamp (`0xaa`), a whirlwind
(`0xa3`), an earthquake's rumble (`0xad`) and a volcano's (`0xaf`), a
vent (`0xb5`, stopped, `0x48a770`, with 8 turns of cooling left), one
on fire or stung (`0x51`), one praying to a head (`0x52`, but the
shaman). With flag `0x10` the channel keeps the thing's `0x33`; pitch
is 100 give or take a draw up to byte 8 of the row.

Some are spoken for a tribe, one sound for the tribe the player plays
(`0x89c6f0`) and another for the others: a spell's name as the shaman
casts it (`0x74` on from the spell's model; `0x8a` on for another
tribe's shaman), a shaman caught up in a whirlwind or thrown into the
air (`0x1a`, `0x89`), a preacher calling out to those listening
(`0x33`, `0xbd`). A hut making a brave is heard by its tribe's player
alone (`0x28`).

Ported, besides those: a firewarrior's shots as they are made (`0xa1`)
and the second arriving at a thing (`0xb2`); one starting to chop or
to take from a pile (1, flag `0x10`; on a pile `0xa` every turn); a log
laid down (`0xb`); the angel's spell (`0xac`), its beacon (`0xd9`), the
angel made (`0xd8`) and bursting (`0x22`); Hypnotise (`0x2a`); a
ripple (`0xda`); Blast's shot (`0xa1`) and wave (`0xa1`); Flatten
(`0xae`); Convert (`0xb4`) and one converted (5); an earthquake
splitting the land (`0x15`); a volcano bursting (`0xb0`); a person
caught in a whirlwind (`0xd2`) and leaves torn off (`0xd4`); one going
under the water (`0x11`); one thrown up fast (`0xc4`, rising more than
`0x5a`) and coming down hard (9, the shaman `0x1b`, at 100 or more).

Effects are heard as they are set up (`0x509c10`): the ghost army
(`0xa8`), a land bridge (`0xab` and `0x29`), Lightning's strike
(`0xa2`), a blow's flash, blood, scorch and blaze (`0xb2`); a splash, a
gust on the sea (`0x2c`); a fireball coming down, on the sea `0x55`,
else `0xb6` (`0x511800`). Also: Invisibility taking anyone (`0x31`); a
builder at work (`0x14`, flag `0x10`); a volcano's thrown shot
(`0xbc`); a boat breaking up (`0x4d`), a balloon (`0x4c`), each going
on its way (`0x4f`, `0x4e`, flag `0x40`, unless sounding); a building
worn down losing wood while at stage 1 or more (`0x34`); a shaken one
losing a stage (`0x12`); a boat hut finished (`0xd7`); a vault opening,
closing and sinking, every 32nd turn (`0x9f`); a blow as the swing ends
(`0xd`); a piece coming down on land (`0x13`); Armageddon made
(`0xaf`), its arena beginning to rise (`0xb0`), each thing it clears
away (`0x22`), a tribe cheering as its people are sent in (`0x2d`, from
6 there `0x2e`, from 18 `0x2f`, when a draw modulo a quarter of the
rest, at least 2, is 1) and as the fight begins or, on an even draw,
while the crowd cheers (`0x30`, and every tribe after it too); the
angel breathing fire (`0xdc`), rising (`0xb2`) and every turn of its
end (`0xb2`, with no thing). One found no way (`0x4d9580`) tells its
own player so (`0xe1`, a shaman `0xe2`), out of Armageddon, if the
player told their people to walk at most two turns before (`0x89bc22`,
set as the walk is ordered, `0x4aa8b0`). Not followed: the angel's
wings (`0xdb`, by its frames).

Of the 62 calls with no thing, most are the interface's: `0x6a` is
the click as the player gives an order, after its packet is sent (a
walk, `0x4aa8b0`, which also puts a marker where it was clicked,
effect 61; a cast, `0x4ac45b`; and orders about a thing, packets
`0x2a`, `0x2b`, `0x40`, `0x60`, `0x67`).

## Loading a level

Checked by `pop-oracle check` on every level that starts. Of those 38
levels, all come out of our loader with the original's things in the
original's places and with its seed:

* People, scenery, creatures, triggers and discoveries start exactly where
  the level file puts them, with the file's type, model and owner. The
  file's positions are already cell centres.
* Buildings are moved on load, as described below.
* A discovery (`General` model 2) whose third extra byte is 1 gets a
  mark (`General` model 10) on the same spot, owned by nobody.
* Level 10's `Effect` 89 ("Atlantis set") sinks its island before turn
  0 and the 40 things standing on it are gone. Made, the effect goes
  into state 74 (its setup, `0x509c10`, goes by model: `0x478c00`); its
  turn (`0x478c60`) keeps a record of the 25 by 25 cells about its own
  (`0x96a4bf`: each point's height, up to 254, and up to 50 of the
  things there, by type, model, place in the square, height and angle
  over 16), lowers each of those points to 0, removes the things in
  those cells (but one with bit `0x40000000` of `0x10`), sets the land
  up anew about it (`0x44ddf0` with 13) and is gone itself, after the
  things of the square, which decides the order their slots are freed
  in. Ours sinks it as the level begins (`pop_sim::atlantis`). Raising
  it again is below. On level 10's first turn the
  original's player then has no site of its own: its script begins
  with `0xa5`.
* Level 10's `Effect` 90 ("Atlantis rise", set up at `0x478c30` into
  state 75, which does nothing) is linked to the trigger under the
  stone head on the islet at cell (18, 29), and so put away. Copied out,
  it is on the list of things that take a turn after the others
  (`0x890360`, made as a turn ends: so the turn after), and there
  (`0x478ee0`) brings the sunken island up about its own cell, by its
  stage (`0x2d`):
  * 0: heard (`0xaf`, flag 2); the tribe it works for (`0x72`) is its
    own, 0 for none; `0x6c` 0; `0x1c`, how far down it is, -1100; the
    points next to a point of the record that have none, but on the
    square's edge, are marked its shore (`0xff`); then stage 1.
  * 1: the buildings and the scenery of the record are made again. A
    building (`0x4ed8a0` with a record, `0x403610`) faces its angle over
    512, goes into state 6, sets its cells and ground at once, and may
    get an add-on (state 10); it has its shape again (`0x498140`), short
    of the wood at `0x1c` of its row (`0x4ba2c0`). Scenery (but the
    models with `0x400000` of their flags) is nobody's, in the middle of
    its cell, in state 13. Each rides on the effect (`0xa4`, `0x95`),
    with how high it stood at `0x1c` (an add-on, how high its cell was);
    then stage 3.
  * 3: `0x1c` goes up 4, until 0 (stage 4).
  * 4: what rides on it is let go (`0x4f1590`: a building to state 1,
    scenery to its row's state); the rest of the record is made, of its
    tribe (a wild man of nobody's), at the corner of its cell, with
    `0x26` its angle over 512; stage 5.
  * 5: it is gone.

  In stages 0, 1 and 3 each point of the record is set to its height
  (0 for the shore) plus `0x1c`, no lower than 0, the land about it
  queued to be set up when it changes (not in stage 0); the first point
  above the sea is heard (`0xb0`, once, `0x70`). The things in the square
  but those with `0x40000000` of `0x10`: scenery not riding goes; in
  stage 0 shapes go too and buildings go into state 3 (ours: not
  ported). Stages 0 and 5 queue the land about it to be set up. Its
  turns count up at `0x6c`, and the view shakes by them (see "The view
  shaken"). What rides takes its turn as it does (a building after
  the opening of its turn, `0x403280`): it stands at `0x1c` plus the
  effect's, a turn behind, and goes if the effect has (`0x4f1530`).
  Ours: `pop_sim::atlantis`, `atlantis-rise` in the scenarios.
* A vehicle in the file (a boat on levels 5, 10 and 22) is set up as
  one made is (`0x4631b0`, `0x463ba0`): it goes to the nearest place
  for it (`0x464ae0`, with nobody to take it there), a boat off the
  middle of its cell out over the water, on the ground, facing out to
  sea, and gets the record a new one has (`0x463370`: a boat in state
  1, looking round, a balloon in state 2). (Ours does so as the game
  begins, `pop_sim::begin`.)
* A channel in the file (an effect of model 83; level 10 has one)
  digs as one a boat hut makes does, reaching nowhere yet.
* A hut in the file is finished as the level loads, while its tribe's
  count of people (`0x91d`) is still cleared: its time to the first
  brave is that of a tribe of nobody, less the head start.
* Each tribe below the header's number of players is in play (`0xc20`
  set by the tribe reset, `0x42b660`). The loader counts the things of
  the file by owner (owners below that number; an effect of model
  `0x51` and a general thing of model 6 count as the first tribe's),
  and after the Atlantis sets have sunk gives each tribe with none
  `0x949` = `0x61`: it is out from the start (levels 2, 3, 4, 6, 7, 9,
  10, 11, 13 and 15 have such tribes). Its start mana is given but
  never shared, and the check for the beaten (every 16th turn) passes
  it by.

### The seed

Loading a level sets the random seed to `0x9d78afe`, then makes the things
of the file in file order, and making a thing draws numbers. Level 4 draws
346 before turn 0. In order:

| Thing | Draws |
| --- | --- |
| Hut | One, modulo 3, for which of its three looks it gets. |
| Medium or large hut | One more; 10 or above in its low four bits gives the hut an add-on (`General` model 9). The add-on draws its kind (modulo 3, plus 1) and, unless that is 3, which of two places it stands in. |
| Person | One, of which the low 11 bits are the angle it turns to. It starts out facing angle 0 and turns there in its first turns, a quarter turn every two turns. |
| Wild man | One for its speed, as any state but 10, 22 and 40 draws when it is gone into, then one each for his waits for a tree and for water (see "Wild men"). |
| Brave to shaman | One for its life: between three and four quarters of the model's. |
| Person, by the loader | One, kept in a byte at `0x87`. A wild man is then put in its state once more, which draws his speed again. |
| `Effect` 18 or 26 | One. |

When everything is made, whatever a trigger (`General` model 6) is linked
to is put away until the trigger goes off: it enters state 0 and leaves
its map cell's list. This goes for people, effects, discoveries, stone
heads and other triggers alike. A person draws once when that happens:
its speed, as entering state 0 draws it (`0x4d2740`), and it is shown
as `0x28`, its idle count 0. They are put away trigger by trigger, the
last trigger in the file first, each in the order of its links (on level
79 the 22 people would otherwise draw one another's speeds). The copy a
trigger makes takes the state with the rest (`0x4ede10`), and a person's
turn in state 0 does nothing (`0x4d32b0`), so it stands there. The links are ten thing numbers at offset 6 of the
trigger's extra bytes, one more than the index in the file. Last, each
shaman is given an order (kind 18, to its reincarnation site), which draws
her speed: tribe by tribe, not in file order (on level 22 the two would
otherwise swap speeds). This is `0x419880`, for the tribe's shaman
(`0x89d`): one inside a prison (model 19, `0x40a3f0`) is given no
order but goes into state 42, her state before kept at `0x7d`, and her
tribe gets bit `0x10000` of its flags at `0x93d` (`0x44ff80` follows).
Level 15's shaman stands on a prison's cell, so she is given no order
and asks no way: she goes into state 42 (see `0xa5`), which draws her
speed where the order would have, and keeps what she was made with:
she steers by a facing and walks on at it on turn 0. Ours gives the
loaded shamans no order on a prison's cells (`World::from_level`) and
holds them as the level begins (`pop_sim::prison::hold_loaded`, which
`check` runs too).

A person made on a building's cells (bit 2 at `0x8a03e5` of the cell)
rests, and has its goal, in the middle of the cell of the building's
yard (`0x4d5920`, `0x4044b0`), not of its own: level 15's held shaman,
and a wild man on level 25 standing on a building's cells.

`World::from_level` makes the same draws, and `pop-oracle check` compares
the seed it ends with to the original's at turn 0: the same on all 38
levels that start in the oracle. It also compares what each person
starts out doing (state, stage, waits, speed, what it steers by): the
same for all but a few people on some levels, which have not been looked
into. The add-ons in a level file are not
loaded; the game makes its own.

An add-on stands at the corner of its hut's cell, less the footprint's
origin cell, plus the two bytes at `0x11 + 3 × place` and
`0x13 + 3 × place` of the footprint record times 32. Its three kinds are
shown by model records 51 to 53. It faces as its hut does and belongs to
the hut's tribe.

Tables in the executable that this goes by: buildings at `0x5a7228`
(76 bytes a model: first model record at 0, capacity at `0x20`, whether it
gets an add-on at `0x3e`, flags at `0x49` with `0x20` for huts and `0x40`
for a model per tribe), people at `0x5a7064` (50 bytes a model: resting
state at 0, life at `0x0c`, flags at `0x2c` with 8 for a life that
varies), states at `0x5a6f78` (5 bytes a state, flags from byte 1).

### Where a building stands

The model record of the object bank has more than the mesh
(`objs0-N.dat`, 54 bytes a model):

| Offset | Size | What |
| --- | --- | --- |
| `0x20` | 2 × 3 | Least x, y, z of the model's points |
| `0x26` | 2 × 3 | Greatest x, y, z |
| `0x2c` | 1 × 4 | Footprint for each of the four facings, an index into `SHAPES.DAT` |
| `0x30` | 2 × 3 | An offset, zero for most models |

`SHAPES.DAT` is 64 footprints of 48 bytes followed by their cells: width
and depth in cells, then the origin cell (x, z), 40 bytes not understood,
and the offset of the footprint's width × depth cell bytes within the
cell data.

A building of model record `m`, footprint `f` and facing `q` (angle / 512)
whose file position is in the cell with corner `c` stands at

```
q = 0:  c + (m.offset.x - m.min.x,        m.offset.z - m.min.z)
q = 1:  c + (m.offset.z - m.min.z,        m.min.x - m.offset.x + 512)
q = 2:  c + (m.min.x - m.offset.x + 512,  m.min.z - m.offset.z + 512)
q = 3:  c + (m.min.z - m.offset.z + 512,  m.offset.x - m.min.x)

plus 256 × (-ox, -oz), (-ox, h - oz), (w - ox, h - oz), (w - ox, -oz)  for q = 0..3
where w = 2 × f.width - 6, h = 2 × f.depth - 6, ox = f.origin.x - 2, oz = f.origin.z - 2
```

`pop-oracle check` finds every building of every level where this says,
to the unit. The model record is kept at `0x33` of the thing, so a
hut's look can be read back from it: (record − 107) / 12, with the
tribe's 3 × tribe falling away in the rounding. A vault of knowledge is placed by model record 152 although
record 154 shows it.

The model record a building uses, in the layout of the 158-model banks:

| Building | Model record |
| --- | --- |
| Small, medium, large hut | 107, 108, 109, plus 3 × tribe, plus 12 × look (0 to 2, drawn at random) |
| Guard tower, boat hut, balloon hut | 79, 83, 87, plus tribe |
| Spy, temple, firewarrior, warrior training | 91, 95, 99, 103, plus tribe |
| Vault of knowledge, prison | 154, 156 |

The game always has a 158-model bank in memory, also for the levels whose
header says bank 0.

A building placed in play goes through the same steps: the `Shape` stands
on the cell centre and the hut that replaces it is put where the formula
says for that cell.

**Going for wood that has just gone.** One walking to what it is after
(`0x4392a0`) sets off for where the slot's thing stands before it looks
whether the slot still holds one: a pile taken up earlier in the same
turn is still walked towards, and the walk ends at once.

## What a game of several players does differently

Bit 8 of `0x89c661` marks such a game. Besides who is beaten and who
has won (see above), it changes these rules (read from the
disassembly). Level 84 (400 turns) and level 120 (600) have been
recorded with the flag set (`pop-oracle record --several`) and match,
which checks what such a game does as it is set up and in its first
turns with nobody giving orders; the rest is not checked.

* The level's creatures are not made, and everyone it places but the
  shamans is a wild man (`0x484a10`).
* The alliances are made from the teams set up before the game
  (`0x516eb0`, team bytes `0x8956b7`; a 1 is no team), in place of the
  level header's.
* The spells and buildings are those set up before the game, by default
  the header's, for every player. Options there (`0x89bc61`) can add a
  spell (bit 2 teleport, 4 bloodlust, 8 Armageddon, `0x10` one of them
  drawn), limit how often a shaman may die (bit `0x20`, 1, 4 or 10
  times at `0x89bc60`, counted in the tribe's `0xc5b`; with none left
  her death that takes the last, the stones sink, the cells about the
  site are nobody's, no soul rises and bit `0x10000` of `0x93d` is set,
  which keeps any later one from rising, `0x4d5cf0`) and begin the game with an opening phase (bit
  `0x80`, see "The opening phase").
* Only as many tribes are in the game as there are players
  (`0x96eabf`), what the level places for the others is not made
  (`0x484a10`), and so no computer player is set up (`0x42b660`).
* No tribe has a building or spell once, or a spell kept from charging:
  what is set up gives only the spells and buildings (`0x486160`).
* The ghost army (spell 9) may be had (`0x4c3200`, `0x42ca00`).
* Mana owed waits 50 turns, not 1000 (`0x41a500`), and none is cut
  short as it is seen to arrive (`0x482290`).
* A spy is not unmasked as it sabotages, though the draw is made
  (`0x439d30`).
* An angel of death goes hunting without showing itself first, and
  makes no blood (`0x4db980`).
* One turning to face its player (`0x4eec80`) faces that way at once,
  keeping its route; one waiting for a task does so every turn
  (`0x4d361d`). One of no tribe is left as it is, route and all.
  Looking up (`0x4eee50`) goes by the view at the machine itself.
* Armageddon can be cast, and goes on, once the game is won or lost
  (`0x477060`, `0x4772e0`), and nobody goes back to celebrating
  (`0x4e32a0`).

### The opening phase

The level's load begins it where it was chosen (`0x42b513`, `0x41c140`;
bit `0x20` of `0x89d17c`), after the people have brought their mana for
the first time. It lasts the balance file's `LSME_DURATION_SECS` (120
seconds, 30 built in) of 12 turns each, to the turn in `0x96aa92`. For
each tribe in the game, in turn:

* The cells about its site are marked as nobody's, and its shaman is
  taken away. Its site goes to where she stood, from a height 10 above
  how the land lies there (`0xa0b`).
* The ground is levelled there (as by a shaman making a site, turning
  nobody to the tribe), the cells about it are marked as the tribe's,
  and the eight stones are made standing about it.
* What the tribe holds of every spell is kept (`0xc3c`), and each spell
  is given the charges at `0x2e` of its row: 5 of each that shapes land,
  none of any other.

While it runs no mana is brought (`0x4ecac3`), a player's spells hold
what they were given and take no more (what is come by is lost; a
computer player's tribe keeps its mana), no computer player does
anything (`0x46155c`), no trigger is looked at (`0x4fb285`) and nobody
is beaten (`0x4ec794`).

At the end of a turn with less than 12 of its turns left (`0x41c6d0`,
after the mana is shared), each tribe's shaman appears at its site, the
ground is levelled there again, turning the wild to the tribe, and what
was kept of the spells is given back (`0x41c520`). A command packet
(kind `0x83`, `0x441fc0`) ends it early if it runs and begins it
otherwise, as the level's load does (`0x41c140`); nothing else ends it
early. In `opening-toggle` it ends the phase on turn 40, begins it on
60 and ends it on 80.

**Casting in the phase.** A cast as a game's click gives it (packet
`0x6e`) needs a shaman, and without one nothing happens. A spell with
charges is instead cast at once (packet `0x84`: the spell in the top
five bits of `a`, the two-cell square it comes from in its low 16,
the point in `b`; for a person's tribe it needs a charge, takes one
and begins the 12 turns' wait). Read, not seen done by a click, which
the oracle cannot give: the interface takes that square from `0x1000`
behind what the player looks at (`0x4bb160`, the angle at `0x32` of
the tribe turned `0x400`; outside the phase `0x1c00` and a little to
one side), and allows only a point within the word at `0x22` of the
spell's row (7168) of the tribe's site, for Land bridge the square
too (`0x4c24f0`).

Recordings of level 84 with the phase match throughout, one with no
orders given (1500 turns) and `cast-opening`. Not looked into: what
else the bit changes in casting (`0x49ddaa`, `0x49e868`), in
buildings (`0x40353d`; there are none) and on the screen. Our viewer
casts as above while it runs.

A player who leaves has all its tribe's people hurt by all the life
they have, to nobody's credit, and the tribe is in play no more
(`0x4996b0`). The original learns of it from its network library; ours
carries it as a packet of a type of our own, `0xff`, so that a save
gives it again.
