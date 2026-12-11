# Progress

A modern engine for Populous: The Beginning in Rust/Bevy. The map viewer
works; the goal now is to make the whole campaign playable. This file is
the hand-over note: what exists, why it is shaped the way it is, and what
to do next.

## Running

The game's data is not in the repository. Point the viewer at the GOG
installer (needs `innoextract` on the PATH; extracted once into `gamedata/`)
or at an installed game directory:

```bash
cargo run -- "/path/to/setup_populous_the_beginning_….exe" --level 4
```

After the first run `cargo run -- --level 4` is enough. Controls: WASD/arrows
pan, Q/E or right-drag rotate, R/F tilt, wheel zooms, PageUp/PageDown change
level. Click one of the blue tribe's people to pick it (shift-click for
more), click the ground to send them there, right-click to let them go.
For unattended checks:

```bash
cargo run -- --level 4 --focus 22,2 --distance 6 --pitch 35 --yaw 200 --screenshot shot.png --frames 60
cargo run -- --level 84 --commands crates/pop-oracle/scenarios/walk.jsonl --turns 240 --screenshot shot.png
cargo run -- --level 84 --click 20:1075,738 --click 40:900,450 --frames 400 --screenshot shot.png
```

`--commands` gives a scenario's packets to our simulation, `--turns` plays
that many turns before the first frame (frames are not turns), `--click`
clicks a pixel on a frame.

Build with `cargo build --workspace`: `pop-oracle` is not a default member,
so a plain `cargo build` leaves `target/debug/pop-oracle` stale.

`cargo run -p pop-dump -- gamedata <out-dir> [styles|textures|sprites|levels|models|anims]`
writes PNG/text dumps of the original data, which is how every format below
was checked.

## Architecture

| Crate | Role | Depends on |
| --- | --- | --- |
| `pop-assets` | Reads the original files. No engine types. | – |
| `pop-world` | World state: land heights, where one can walk and which cells a building has taken, things, the routes walkers have found, the searches for wood, each tribe's record, the numbers from the game's balance file (`Rules`), integer torus coordinates. | assets |
| `pop-sim` | Deterministic fixed-tick step driven by commands, which mirror the original's packets. Groups of walkers take their turns, then the searches for wood, then every thing in the original's order: people by their state (finding their way by routes, building), the shapes of buildings laid out, trees, effects, shots, the stones of a site. | world |
| `pop-render` | Bevy plugin that *observes* a `World` and draws it. | assets, world |
| `poptb` | The app: CLI, camera, lighting, level switching, the turn loop (`game.rs`, 12 turns a second), orders with the mouse (`orders.rs`). | all |
| `pop-dump`, `pop-texbake` | Developer tools. | assets |
| `pop-oracle` | Runs the original in Drydock and records its state turn by turn; compares our loader, each thing's turn and whole simulation with recordings. | assets, world, sim |

Decisions that the rest leans on:

* **The simulation never knows the renderer.** `Land::revision` is bumped on
  every change; the renderer compares it and rebuilds its own data. Integer
  only state, no floats, so lockstep multiplayer stays possible.
* **Render detail is independent of the 128×128 simulation grid.**
  `RenderLand` (`land_field.rs`) turns the grid into a 1024×1024 float field
  (height, gradient, signed distance to shore) with Catmull-Rom
  interpolation, a noise-warped and rounded coastline, and an invented sea
  bed. Terrain, water and object placement all read that field, on the GPU
  as a texture and on the CPU as arrays. Deforming the land only re-uploads
  that texture.
* **The planet is drawn around the camera.** The map is a flat torus; render
  space has the view focus at the origin on top of a sphere and everything
  is wrapped onto it (`globe.rs`, `common.wesl`). Terrain and water are
  camera-centred grids displaced in the vertex shader; things are placed on
  the CPU each frame with `ViewFocus::place`. Radius is 1.5× the radius at
  which the map would close exactly; any value in 1–2× tiles seamlessly.
* **Styles are interpreted, not replaced.** `StyleTables::derive` reads the
  original `bigf/cliff/pal` tables into an albedo ramp over altitude and
  weights of eight PBR layers (grass, sand, dirt, rock, snow, gravel, ash,
  moss) by classifying the ramp's colours. The shader blends the layers by
  those weights, slope and shore, then pulls their colour to the ramp, so
  all 36 styles keep their palette without any per-style authoring.
* Units: 1 render unit = 1 cell = 512 world units. Heights are drawn at 256
  height units per cell (2× exaggeration, judged by eye against the models).
  Model coordinates are world units after `scale / 160`.

## Done

* Formats: levels (`.dat`/`.hdr`), landscape styles, palettes, PSFB sprite
  banks, animations (`VSTART/VFRA/VELE`), 3D models (`objs/pnts/facs`),
  object textures (`BL320`), sky images. GOG installer extraction.
* Terrain: layered PBR with fal-generated textures (see
  `assets/textures/terrain/README.md`; about $0.53 of the $20 budget was
  spent), height blending, two tiling scales against repetition, triplanar
  cliffs, wet shoreline, casts and receives shadows.
* Water: swell and ripples that wrap with the map, depth colour from the
  style's sea row, shore foam, the sky's cube map mirrored.
* Sky: the style's cloud image on a dome around the viewer, drifting; fog
  and ambient light take the sky's colour (`poptb/src/camera.rs`).
* Grass: one mesh of blades on a lattice that follows the camera; the
  vertex shader reads the land field and the style's layer weights, so
  blades appear wherever the style paints grass and move with the land.
* Things: buildings, trees, stone heads, decorations and vehicles as the
  original models with the style's textures (index 0 cut-outs for fences);
  people as composed original sprites (tribe colours, follower outfits,
  per-tribe shamans) on camera-facing quads with eight view directions.
* Viewer: orbit camera, level switching, a small HUD (H hides it),
  `--screenshot` for unattended checks.

Looked at so far: levels 1, 2, 3, 4, 9, 14 and 20. The other styles load
through the same code but nobody has judged them by eye.

## Open questions

* Which faces are colour-keyed. For now a texture tile that is more than
  1/8 palette index 0 is treated as a cut-out (`models.rs`).
* Object banks: `objs0-0` has 194 slots, `objs0-2..7` have 158 with the
  same models at other indices (`things.rs::to_large_bank`). The level
  header's bank number picks the file; whether the original did exactly
  that is unverified.
* Facing of models (sign of the angle, possible mirroring) is unverified.
* Only standing animations are mapped (`sprites.rs` constants: groups 8,
  80 and 648 + 8 × tribe; a group is eight view directions). The contact
  sheets from `pop-dump … anims` show the rest.
* When a building is made by the debug packet on ground it levels, the
  original's bitmap of where one may stand (`0x96aa74`) seems not to be
  worked out again for the cells next to it whose corners moved: an
  angel's line to its victim (`0x4db280`) went over such a cell that is
  too steep now and was not stopped, where ours, judging the ground as
  it is, stops (seen on turn 433 of a first try at `beaten-hut`, with
  the hut where `cast-blast-hut` makes it). Which writes keep that
  bitmap up to date is not worked out.

## Towards a playable game

The original executable is the specification. `pop-oracle` runs it
unmodified in Drydock (`~/coding/drydock86`), on any level or hand-made
level file, with orders injected as command packets, and writes the state
before every turn as JSON lines. `pop-sim` is to be ported system by system
until it produces the same lines. `docs/original-engine.md` holds what is
known about the original's memory and code, and how to run the oracle.

Decisions:

* **Tick-exact where feasible.** Same turn length (12 a second), same
  random generator and draw order, same integer state, so that a
  comparison with the oracle is pass or fail. The generator is known:
  `seed = (seed * 9377 + 9439).rotate_right(13)`.
* **Commands are the original's packets.** One 15-byte packet per player
  per turn is the only way input reaches the original's simulation;
  `pop-sim`'s `Command` should mirror its types.
* **Nothing derived from the executable is committed.** No disassembly, no
  translated code; only our own description of observed behaviour.
  Recordings and checkpoints live in `target/oracle/`.
* The reference build is `D3DPopTB.exe` (GOG 1.02). A Theseus translation
  of it (`~/coding/theseus`, another session's work) will allow hooks
  inside the game; Drydock already covers observation and injection.

* **The original's tables are read from the user's executable, not copied.**
  The tables of building, person, spell and order models sit in the
  executable's data (addresses in `docs/original-engine.md`).
  `pop-assets::executable` reads the bytes at an address from the user's
  `D3DPopTB.exe` (by the sections of its PE image); a table read that way
  is taken into `Rules` at start-up. An executable whose SHA-256 is not
  the reference build's is not read. Read from it so far: the spells'
  table (but for what the balance file sets), the flags of scenery, how
  fast people run at the least, how much life they get back, and what
  of the people table the balance file does not set, and every number
  the balance file may name and does not (from the game's table of
  names at `0x5aa5f0`: each name's size and where its number is built
  in, `Constants::fill_in`; about a hundred, such as the burn spell's
  cost and `MANA_BUSY_BRAVES`, which no rule read yet had relied on, so
  every recording plays as before). The smaller tables kept as constants
  in `pop-sim` are small observed numbers the project keeps.

Tools on this machine: `llvm-objdump` (Homebrew LLVM) disassembles the
executable. Kuna (`~/.local/bin/kuna`, from github.com/Noelo-Lab/kuna)
decompiles one function at a time:
`kuna decompile gamedata/D3DPopTB.exe 0x4d23d0 --addr`. It wants the
function's first address and takes anything else as one too, so find the
start first (the instruction after the padding before it). Its whole-file
export only finds a sixth of the code. Keep its output out of the
repository.

### How a piece of the original gets ported

Everything in the simulation so far was done by this loop, and the next
pieces can be too:

1. Pick or write a scenario in `crates/pop-oracle/scenarios/` in which
   the thing happens, on map 84 if it can be (small, no script), and
   record it. A scenario can give one packet a turn for each player; the
   packets are in "Command packets" in `docs/original-engine.md`.
2. Run `pop-oracle turns` on it. Its tally, by type, model and state,
   says which things' turns come out different, and `--show N` (with
   `--slot S` for one thing) prints the fields that differ in the first
   cases.
3. Find the code. `docs/original-engine.md` names the routines that set a
   new thing up, enter a state and take a turn for each type, so the
   routine for a state is a decompile or two from there. For a byte
   nobody knows the writer of, a watchpoint in Drydock finds it (see
   "The oracle").
4. Decompile it with Kuna, into a directory outside the repository, and
   read it. Where a value seems to come from nowhere, read the
   instructions themselves (`kuna disassemble`): the decompiler loses
   things kept on the stack.
5. Write down what it does in `docs/original-engine.md`, in our own
   words, with the addresses and offsets. That file is the only lasting
   record: working notes and decompiles are not kept.
6. Write it in `pop-sim`, and teach `Raw::thing` in
   `crates/pop-oracle/src/turns.rs` to read the fields it uses out of a
   recorded thing. A table the recording lacks (as the searches for wood
   were) is added in `crates/pop-oracle/src/layout.rs` and `main.rs`, and
   the scenario recorded again.
7. Run `turns` until "differ" and "seed differs after" are zero, then
   `play`.

What has cost time before:

* **`turns` is not enough on its own.** It puts the world together from
  the recording before every turn, so it never sees a mistake in
  something the recording is not decoded for, or in what a packet does
  before the turn. `play` runs on its own from the level file and does;
  when things drift it names the first that are astray and the first
  point of the land that differs. Trace back from there.
* **`constant.dat` replaces numbers in the executable's tables** (wood,
  speeds and so on). Take them from `pop-world::Rules`, not from a table
  read out of the executable.
* **The order of the random draws is part of the behaviour.** A draw too
  many or too few shows as "seed differs after" on the thing that made
  it.
* A cheaper helper reads a few functions and writes down what they do
  well, when it is told the addresses, the record layout and where a
  recording is. Its notes are a lead to check with `turns`, not the
  truth.

Rules for the repository: nothing derived from the executable is
committed (see above); no tests are written at this stage, the
comparisons with the oracle are the check; one topic a commit.

```bash
export DRYDOCK=~/coding/drydock86/target/release/drydock
./target/debug/pop-oracle record --level 84 --turns 160 --commands crates/pop-oracle/scenarios/walk.jsonl --out target/oracle/walk.jsonl
./target/debug/pop-oracle turns --recording target/oracle/walk.jsonl --commands crates/pop-oracle/scenarios/walk.jsonl
./target/debug/pop-oracle play --recording target/oracle/walk.jsonl --commands crates/pop-oracle/scenarios/walk.jsonl
```

The same three commands with the other scenarios' names, and the turns
that `scenarios/README.md` gives for each. Recordings are large and live
in `target/oracle/`; 420 turns take about 45 seconds to record.

### Where it stands

Ten scenarios on map 84 (`walk`, `walk-again`, `walk-together`,
`walk-far`, `round-stone`, `build-hut`, `build-send-off`,
`build-on-plant`, `build-joined`, `build-two`) come out the same as the
original on every turn (and so does `build-hut` run on to 1943 of 2000
turns), both in
`turns` (every thing that takes a turn, the land, the routes, the
searches for wood, the tribes and their mana, the seed) and in `play` (every thing in the same place, the same seed, the same
routes). Between them they cover walking alone and in a group, finding
the way, wild men, the shaman raising her site, and six braves building
a small hut until it is finished, a brave in the way being sent off
the ground, a plant in the way pulled up and burning, idle braves
joining a building site by themselves, two huts laid out one after
the other, and the hut calling braves in and making more. Nothing else of the game
is simulated yet.

### Order of work

Each step is checked against the oracle.

1. Done: oracle, level writer, command injection.
2. Done: the command packets are mapped (the ones a game needs are
   checked in the original, the rest read from the handler), the tribes'
   records and the orders table are in the recordings.
3. Level load in `pop-world`. Done: buildings stand where the original
   puts them, the loader makes the original's random draws, so the seed at
   turn 0 is the original's, and it makes the huts' add-ons and the marks
   on discoveries. `pop-oracle check` compares all of it on the 38 levels
   the oracle can start. Things a trigger is linked to are kept out of the
   world until it goes off. A follower starts out shown standing, the
   shaman walking, and a level's boats are set up where the original
   puts them (levels 5 and 22). One made on a building's cells rests at
   its yard (level 25's wild man), and a shaman on a prison's cells is
   held in it (level 15), and a trigger's people are put away in state 0
   (level 79). Every thing a level begins with starts at the original's
   height but three: a hut's add-on on the ground, a discovery in a vault
   set up before it at the vault's second place, a bolt `0x400` above the
   ground, an effect no lower than sea level, a building at the ground
   of where it is placed, a balloon 200 above it. The land is set up as
   the loader does it, in batches over the whole map twice, and the
   things are placed on it before every cell is folded again, so level
   24's wild man stands by the fold his cell had before its corner was
   lifted. What the draws decide for people (life,
   facing, timers) is kept in them, and every level's people start out as
   the original's, all of their record compared. (On level 10 the player
   has no site of its own from the first turn: its script begins with
   `0xa5`.) (No level of the
   game has stones of a site in its file, so how the original raises
   such stones as it loads is left.)
4. Things table and movement. Done:
   * the land as the original sets it up (how each cell is folded, exact
     ground height, the shore, and which quarters of cells can be
     walked on, `Land::footing`, at the two slopes the original keeps a
     map of);
   * finding the way (`pop-sim::routes`, the table in
     `pop-world::Routes`): someone under orders asks for a route, shares
     one that others walk the same way or has one searched for, walks
     from place to place of it, and asks again when it ends short or
     something has been in the way. The table is kept slot for slot as
     the original's;
   * things kept as the original keeps them (`pop-world::Things`): the
     same slots and ages, turns taken newest first, the slot of a thing
     that is gone held back three turns, each cell's things in the order
     they came;
   * the walking step (`pop-sim::motion`): turning, slopes, slowing to a
     stop, stopping at what is in the way and stepping round it, being
     carried off when the ground sinks away;
   * people's states (`pop-sim::people` enters and dispatches them):
     wild men in all of theirs (`wild.rs`); a tribe's people under
     orders, going to rest and standing at ease on a spot of their own
     in the cell, turning to watch the shaman, fidgeting
     (`followers.rs`). Walking speeds come from the game's balance file
     (`pop-world::Rules`);
   * orders: picking people and sending them walking takes effect when
     the packet arrives, as in the original;
   * walking in a group (`groups.rs`): people sent the same way form a
     group, a thing of its own that takes its turn before the others,
     and keep to their places about it; one walking alone forms and
     loses a group of itself every 24 turns, which changes its speed;
   * the shaman's opening order (`site.rs`): she waits, has the land
     levelled (`effects.rs`, which jolts whoever stands there), and
     calls up the eight stones, each by a shot (`shots.rs`) that raises
     a stone where it lands, in a burst of debris and dust;
   * what is known of each tribe's record (`TribeState`).

   A computer player's brave whose way goes over the water by a boat
   gets in and crosses (`boat-across`, 1200 turns), and one with a boat
   off its way walks past it (`boat-passed`, 900 turns), and one going
   far with a balloon near by gets into it first (`balloon-near`, 400
   turns; a boat near by is never got to on foot), all as the
   original. (The portal that
   can be walked through is never made: nothing sets its byte `0x88`.)
   Where the original wipes a stretch of its gentle
   map by mistake we do the same, but when that stretch heals is a
   guess. New scenarios are needed for each: walking into water, round a
   level's buildings, to somewhere there is no way to.

   The cells of the buildings a level comes with stop the search as a
   building begun in the game does (`l1-round-hut`, 400 turns, all the
   same), and one sent out of a building looks for its way from it
   (`out-of-hut`, 800 turns, all the same). One for whom no way is found stops trying (state 33, `pop-sim::stuck`),
   looks again now and then, and starves (`walk-nowhere`, 1500 turns:
   `turns` and `play` match on every turn).

   Being thrown (`pop-sim::motion`, the mover's flying branch) is checked
   wherever a wave, a whirlwind, the angel or a quake throws someone
   (`cast-whirlwind`, `cast-firestorm`, `cast-angel-long`,
   `cast-quake-huts`), and an idle brave looking for a site to work on
   (`0x4d9bd0`) in `build-joined`.
   A levelling sets alight the trees, plants and wood in reach
   (`level-tree`), and turns wild men to the tribe.
   Any order a player gives can be added to the picked people's queues
   (packets `0x58` to `0x5e`: `walk-queued` and `l1-queued-enter`, 500
   turns each, all the same).

   How long people fidget is read from the animation file
   (`Rules::take_animations`): the original counts every kind's by the
   brave's fidget, 712 (the word at `0x5a6adc`), which is why the
   warrior's is 12 frames and the firewarrior's twice that.
   The packets `0x37` to `0x3e`, which keep those picked, are read as
   their `0x57` to `0x5e` with the flag set (`walk-kept`), and a walk
   without that flag lets go of those it sends (`walk-unpicked`).

   Scenery other than trees takes its turns as the original's
   (`0x4a6450`, by state): a portal (state 1) and a decoration (state
   10) are put back on the ground as the land moves (`level-portal`);
   models 15 and 16 (state 8) do nothing. A decoration then off land
   sinks (state 2, `0x4a6fd0`), 16 a turn until 500 under the ground,
   and stands again if the land comes back (no recording shows it).
   (There are no models 20 and 21: the scenery table ends with 19, and
   what would be their rows is the table of movement at `0x5a7b90`.) (A stone sinking away is ported: a site's
   stones under Armageddon and a beaten tribe's, `cast-armageddon`, and a
   rock sinking into the sea, `pop-sim::rocks`.) (`pop-oracle steps` is the older check of the walking
   step alone and can go.)
5. Wood, building, huts, population and mana. **This is where the work
   is.** Done, in `pop-sim::build` and `pop-sim::wood`, described under
   "Building" in `docs/original-engine.md`, and exact over
   `scenarios/build-hut.jsonl`:
   * laying a building out: the shape, its footprint and the cells it
     takes, the height the ground is to be brought to, the order to
     build given to those picked;
   * the order to build: joining the shape's workers, walking there as a
     group, waiting about the site;
   * the shape's turn, which every sixteenth turn looks at what is
     wanting and shares the free workers out;
   * levelling the ground a corner at a time;
   * finding wood (`pop-world::WoodFinder`): a search for each yard that
     lists the places with wood ring by ring and measures the way to
     each, a few a turn;
   * fetching wood: going to the tree, taking a log, carrying it to the
     shape; trees losing wood, growing it back, and keeping count of who
     is coming for it;
   * beginning the building: everyone steps off the ground, and the
     building is made, its cells closed to walkers;
   * the building while it is being built: how far it has come, the
     shape's turn once it has a building, more wood fetched for it, the
     building finished once its wood is in and its shape dropped;
   * trees cut down to stumps, and a tree growing again from a stump
     4000 turns later; people at ease laying the wood they carry down as
     piles, which rot away after 10800 turns;
   * the finished hut: calling braves in, their going in, the tribe's
     numbers counted every turn, the hut making braves while the tribe
     has room, and a wild man dying for each, his soul rising.
   * mana: what the people bring every fourth turn, busy or idle, and
     how it is shared out among the tribe's spells, which buy charges
     with it (`pop-sim::mana`, "Mana" under "Tribes" in the doc). The
     advisor reckons for a tribe not the computer's what its spells
     charging want (`0x961`: the dearest's cost times how many, over
     its balance-file `SPELL_X_OPT_S` seconds at 12 turns a second, with
     the trainers' half), set to 0 when the people bring mana; from turn
     1440, the player's people bringing no more than 38 256ths of it,
     the player is told once that the charge rate is too low (text
     `0x25d` of the language file, shown across the top of the screen
     with the pop-up's sound `0xe3`, `poptb/src/told.rs`; the original's
     box for it is not built). Every recording's tribes agree.
   * what the guard towers watch (`pop-sim::lookout`, from the
     disassembly; no recording has a manned tower): a tower with someone
     in its first place marks the cells in as many rings round it as
     that one's kind sees (`0x1e` of its row of the people table) and
     more the higher it stands (`0x502090`, `0x40b450`), each turn after
     the census (the original only when a tribe's towers change). At
     the end of a person's turn, every 16th of its own (`0x4da2a0`), one
     of a tribe not allied to the player where the player's towers
     watch sets off the alarm (`0x23`, every 32nd turn, four times as
     often where a warrior of the player's watches; forgotten after 96
     turns, `0x4f0e00`), unless a spy disguised as the player's own; and
     a spy disguised as a tribe whose tower with a spy inside watches is
     found out.
   * clearing the ground of trees and piles of wood (stage 3): felled,
     the wood taken to the yard; a tree on ground being levelled comes
     down with it; what a felled tree leaves is in no cell's list.
     Plants are pulled up, and the puller steps back: the plant burns
     away, making a fire that sends up smoke and leaves a mark
     (`pop-sim::fire`, "Fire" under "Building" in the doc).
   * whether a building may stand where it is laid out: not too many,
     every covered cell fit (nothing unbuildable, not about a site, not
     taken or next to what is, not too steep, land all round), near a
     building of the tribe or its site, and a yard to bring wood to.
     The cells about a reincarnation site are marked as the tribe's.
   * sending the tribe's own people off the ground (stage 4): a worker
     goes to one standing there and sends everyone of the tribe in that
     cell to the first free cell ahead of it; and those standing about
     near a building as it is laid out stopping to look up (state 35).
   * braves standing idle for 256 turns joining a building site of
     their tribe's within 16 cells by themselves (`0x4d9bd0`, "Looking
     for something to do" under "Followers" in the doc). A computer
     player's people going into its buildings the same way is not
     ported.
   * several buildings laid out one after another: each person keeps a
     queue of eight orders and goes on to the next as one is done; a
     builder lays down the wood it brings to a site.
   * a shape given up by the player (packet `0x11`) or for want of
     workers: its workers stop to look up, and orders about a thing
     that is gone are cancelled at the start of the next turn.
   * a hut growing: it sends a brave for wood, who fetches it under
     orders and takes it where a marker of the tribe's wanting says,
     and at 2400 the hut becomes the next size, to be built, keeping
     its add-on. A shape's yard is kept free of those at ease.

   `build-hut` run on for 2000 turns (`target/oracle/build-hut-long.jsonl`,
   see `scenarios/README.md`) comes out the same in `turns` and `play`
   to the end, but for the puffs of the hut's smoke once it is full,
   which draw from the sounds' seed: from turn 736 `play` has one thing
   fewer than the original while a puff is up, and every thing of ours
   stays in its place. Run on for 5000 (`build-hut-grow`), in which the hut
   grows and a stump grows into a tree again, `turns` comes out the
   same to the end. (Recordings used to stop at
   turn 1443, where a hint paused the game; the oracle now marks every
   hint shown.)

   `build-on-tree`, `build-refused`, `build-steep`, `build-far`,
   `build-send-off`, `build-on-plant`, `build-joined`, `build-two` and
   `build-given-up` come out the same on every turn, and so does
   `pile-rots`, 10850 turns of a pile of wood lying until it rots.
   So do the guard tower, the temple, the three trainers and the
   balloon hut, each laid out where the small hut is and built to the
   end (`build-tower`, `build-temple`, `build-spy`, `build-warrior`,
   `build-firewarrior`, `build-balloon`): a new building sets its
   ground as it is set up, and the balloon hut takes the 1100 wood the
   executable has, as the balance file's number goes to another row.
   None of these runs shows what they do once finished.
   The boat hut too (`build-boat`, 1500 turns): it is laid out at the
   shore, its cells at the water's edge set a little lower, and once
   finished its way out to sea is dug; its ground is then kept level
   as a jolted building keeps it, and the searches for wood look again
   where the land changed.

   Training too (`train-warrior`, 1700 turns, `pop-sim::train`): a brave
   sent into a trainer waits there while the trainer is given the mana
   it asks for, then comes out a warrior.

   The guard tower's watchman too (`tower-watch`, 1000 turns): a brave
   sent into the tower stands on watch at its top, and the player's
   huts and towers smoke while people are in them.

   The line at a trainer's door too (`train-queue`, 4000 turns): the
   temple and the trainers take one at a time, and those sent in
   meanwhile line up along the wall and go in one by one.

   The boat hut's workers too (`boat-work`, 1440 turns,
   `pop-sim::vehicles`): braves sent into a boat hut stay on the map,
   walk round the hull and hammer, and go out by turns to fetch wood
   for the boat; with wood in, the boat being made shows. A cell is
   shallows by what the land was when it was last set up.

   The boat the hut makes once it has the wood (`boat-work` recorded
   for 2300 turns): set up in the shallows, its driver boarded and
   seated and sent out to sea, with the finder looking over water for
   one in a boat.
6. Combat and conversion. Fighting on foot is done (`fight-braves`,
   400 turns, `pop-sim::fights` and `pop-sim::melee`): watching for
   enemies, the order to fight and choosing what to go for, a fight
   between two with its charge, swing and knock back, the melee with its
   places, blows and joiners, being knocked off one's feet, life,
   healing and dying, and the soul of one who fell. `turns` and `play`
   match on every turn. Fighting at a building (`fight-hut`, 600 turns,
   `pop-sim::siege`): choosing one, going to its yard and front, waiting
   at the door, beating at it from spots about it, its being beset and
   marked as fought at, and setting on one who stands among its cells,
   who is shoved off them first. `turns` and `play` match on every
   turn. A building lets one of those inside out to fight one waiting
   at its door, who sets on it (`fight-trainer`, 400 turns). One going
   for a prison beats at it from a place about it (`fight-prison`, 300
   turns). Firewarriors in a boat shoot from it at enemies on the
   shore, told to fight out to sea from a shore cell, the boat coming
   in to land and bobbing with each shot; nobody goes for those aboard
   (`fight-boat`, 600 turns, `turns` and `play` matching on every
   turn). The shaman watches for enemy preachers and shamans only under
   an order to attack or follow (kinds 4, 19 and 28), and is
   shown fighting as herself (`shaman-attack`, 400 turns, `turns` and
   `play` matching on every turn). Sent after a thing (kind 28,
   `attack-thing`, 400 turns) she walks after the red shaman and fights
   her, and told to follow her (kind 4, `follow-thing`, 400 turns) she
   walks after her until her watch sees her; `turns` and `play` match on
   every turn of both. A firewarrior fights from afar
   (`pop-sim::fights`, `fire-hut`): it watches for what it may shoot at
   as far as its height lets it, stops where it may, and shoots, the
   others in its cell taking turns, choosing what to shoot at its own
   way (`fight-fire`); its shots do a building damage, hurt and throw the
   enemy people about the one shot at, and hurt vehicles, and a computer
   player notices its things hit on its land. Its drawings take twice as
   long. A computer player hit on its land sends four firewarriors
   there (`pop-sim::attacked`). From a guard tower's cells it sees and
   shoots further, waits longer and hurts as a tower does
   (`tower-fire`); inside one it stays in to fight (`tower-stay`, 300
   turns, `turns` and `play` matching on every turn). A firewarrior shot and thrown turns on its shooter,
   and as it finds its feet shoots back (`fire-back`, 300 turns, `turns`
   and `play` matching on every turn); the angel of death shot at
   goes for its shooter (`angel-fire`, 300 turns, matching on every
   turn). (What a shot marks on a tree or building only makes
   it wobble as drawn; see "Viewer: next".) A preacher preaches where he
   comes to rest (`pop-sim::preach`), kneeling, preaching and drawing
   enemies about him to listen; those who listen gather round him
   (`pop-sim::listeners`) and now and then one is converted. He watches
   for enemy preachers his own way, preaches where he stands to one he
   finds about him, and goes to help a preacher of his whom someone
   listens to. A preachers' raid on level 3
   (`scenarios/l3-preachers.jsonl`, `turns` on 1800 turns) matches but
   for a few people for a turn; one by yellow's huts
   (`scenarios/l3-convert.jsonl`) converts four of them, and those
   converted see the shape of a hut yellow lays out and trample it away
   (the shapes of enemies' buildings are seen and fought at); `turns`
   matches on all 800 turns. (Coming back from a soul, the
   shaman at her site and anyone else as a wild man, is under spells:
   Angel of death.)
   `scenarios/spawn-blast.jsonl` shows how to make a person of any kind
   out of nothing with a packet, which saves training one to get a
   scenario.
7. Spells one at a time, with terrain deformation
   (`scenarios/spawn-blast.jsonl` charges the spells and has the shaman
   cast Blast). Ported: the charging cheat (`Command::FillSpells`), and
   casting (`Command::Cast`, `pop-sim::spells`): the shaman going until
   she is near enough, the spell made, her standing with her arms up,
   the tribe's wait to cast again, Blast's shot, and what Blast does
   where it comes down (`effects.rs`: the wave that throws and hurts,
   thrown debris, the kindling and the flash), and Lightning
   (`scenarios/cast-lightning.jsonl`: its shot, the bolt, the strike
   that comes down three turns with its streaks, the fire and the wave
   it starts; with `scenarios/cast-lightning-hut.jsonl`, the hut it sets
   burning, its fires, the people who run out burning, the log it loses
   and its being built again), Flatten (`scenarios/cast-flatten.jsonl`), Erosion
   (`scenarios/cast-erosion.jsonl`), Whirlwind
   (`scenarios/cast-whirlwind.jsonl`: its funnel, the gusts it leaves,
   the people it catches up and throws out, and its dying down),
   Swarm (`scenarios/cast-swarm.jsonl`: its insects, the people it
   stings, who run about, and its end), Firestorm
   (`scenarios/cast-firestorm.jsonl`: the fireballs it rains with their
   glows, where they come down with the debris, fire and wave, the
   people the waves knock off their feet and set burning, and its end)
   Land bridge (`scenarios/cast-landbridge.jsonl`: the way of land
   it raises across a bay, with its dust) and Earthquake
   (`scenarios/cast-quake.jsonl`: the land sinking, the cracks and the
   vent, the people the cracks set on fire, and its end; with
   `scenarios/cast-quake-huts.jsonl`, the huts it shakes, the pile of
   wood and the pieces that fall from them, the people it bounces
   out from among their cells, and the huts brought down by the land
   under them: the one breaking up into pieces with a wave, the other a
   ruin sliding into the sea), Volcano's
   cone, mouth, vent, rocks, shots and flowing fire
   (`scenarios/cast-volcano.jsonl`), Invisibility
   (`scenarios/cast-invisible.jsonl`: whom it makes invisible, and what
   that hides them from), Shield (`scenarios/cast-shield.jsonl`: whom it
   shields, and what that keeps off), Bloodlust
   (`scenarios/cast-bloodlust.jsonl`, its effect made by the debug
   packet: whom it takes, and their speed, blows and wounds), Teleport
   (`scenarios/cast-teleport.jsonl`, the same way: its beacon, motes
   and ripples, and the shaman brought to it), Ghost army
   (`scenarios/cast-ghosts.jsonl`, the same way: the ghosts it makes,
   and how they are counted), Hypnotise
   (`scenarios/cast-hypnotise.jsonl`, its effect made among people of
   another tribe: whom it takes, how they are remade, and their time
   running out), Angel of death
   (`scenarios/cast-angel.jsonl`: its beacon, the angel rising, flying
   to show itself to the player and breathing fire, picking whom to
   hunt, hunting about there, and, over 2700 turns, swooping on its
   victims, carrying them off and throwing them, the shaman it threw
   coming back at her site, the braves it threw coming back as wild
   men, the player winning, and the angel fading out with a burst at the
   end of its time), Armageddon (`scenarios/cast-armageddon.jsonl`, its effect
   made by the debug packet: the world cleared, the tribes gathered at
   their sites, their stones and the stone head sinking, the arena
   raised, everyone brought into it, the fight there, the shamans
   shielded and casting at each other, Lightning striking down blue's
   shaman, and blue beaten with nobody left), Swamp
   (`scenarios/cast-swamp.jsonl`: those it sinks), Convert
   (`scenarios/cast-convert.jsonl`: the wild men it converts, their
   halos, its sparkles, and the braves walking back), and Blast's wave
   on an enemy hut (`scenarios/cast-blast-hut.jsonl`: the damage it
   does and the hut mending);
   Firestorm on an enemy hut (`scenarios/cast-firestorm-hut.jsonl`:
   a fireball setting the building it lands on burning, a building
   losing wood once much damaged, and one burned down freeing its
   cells);
   Whirlwind on an enemy hut (`scenarios/cast-whirlwind-hut.jsonl`:
   the hut torn at, its pieces caught up and thrown out, and the hut gone
   with no wood left); Whirlwind on a tree and a pile of wood
   (`scenarios/cast-whirlwind-tree.jsonl`: leaves torn from the tree
   caught up and thrown out, the tree losing its wood, and the pile
   caught up and thrown into the sea); Swarm on an enemy hut
   (`scenarios/cast-swarm-hut.jsonl`: the swarm finding the hut and its
   insects flying about it); Volcano by an enemy hut
   (`scenarios/cast-volcano-hut.jsonl`: rocks bouncing off the hut);
   `turns`
   and `play` match on every turn, but for the original's query marker
   under the mouse in `cast-erosion`, which is the interface's. Not
   yet:
   the splashes about a hut going into the sea (`pile-quake`, where a
   pile of wood sinking off land matches), what else a ghost or a hypnotised person does differently, the Angel of
   death being struck down,
   and the other spells. The site's
   levelling in `effects.rs` and its shots in `shots.rs` are effects and
   shots of the same machinery, and the pattern to follow.
8. Vehicles, towers, stone heads, vaults, triggers. Worshipping a stone
   head (order kind 27, `pop-sim::heads`), its trigger (`pop-sim::triggers`)
   and the discovery of a spell it copies out (`pop-sim::discoveries`) are
   ported (`trigger-near`, 1700 turns): six braves kneel at the head
   until the trigger goes off, and blue is given the spell. `turns` and
   `play` match on every turn but for the query marker. A shaman praying
   at a vault of knowledge (order kind 33, `pop-sim::vaults`) is ported
   on map 4 (`vault-pray`, 1000 turns): its trigger of kind 4, the vault
   opening, emptied and sinking, the discovery of a building and its
   mark match on every turn in `turns`. A spy sabotaging a building
   (order kind 15, `pop-sim::sabotage`) is ported (`spy-sabotage`, 600
   turns): it walks to the hut's door, crouches, lays its charge, steps
   back and sets the hut burning, and `turns` and `play` match on every
   turn. A trigger of kind 2 goes off once a tribe is beaten (from the
   disassembly; level 18's waits as in the original). A discovery of
   mana is given, from the disassembly; none can be reached to see it
   in a recording. Finding a discovery by
   an order of kind 29 is ported from the disassembly
   (`Order::Find`, `pop-sim::discoveries::finder`): every discovery in
   the game is found as its trigger goes off, so it is never reached. A
   boat with a driver is
   ported (`pop-sim::drive`, `boat-work` recorded for 2300 turns): it
   sets off, goes the way its driver's route takes it, comes in to land
   and stands, and a second boat from the same hut after it, all as the
   original on every turn (see "Vehicles" in the doc for what else is
   not ported). What a wave does to a vehicle
   is ported too (`cast-whirlwind-boat`, 400 turns): a whirlwind over a
   boat sends waves out from it, which hurt it and throw it; it flies,
   spinning, and comes down, and empty it drifts off and looks for a
   place by the shore. `turns` and `play` match on every turn. People
   sent into a boat (order kind `0x16`, `board-boat`, 500 turns) walk
   to it, get in and are seated as in the original on every turn, and
   told to get out (kind `0x17`, `leave-boat`, 400 turns) they leap out
   to the land and rest there as in the original. A boat left empty
   runs its life down and, wrecked, sinks on the water until it is gone
   (`boat-wrecked`, 5200 turns, all the same). One the land rises under
   is beached, and wrecked there breaks up into pieces with a wave
   (`boat-beached`, 600 turns, all the same). Those aboard get out as
   it is beached, rest by it and stand about off the boat's cell
   (`boat-beached-aboard`, 450 turns, all the same), and as it is
   wrecked. A balloon waits in its own state, hovering over the ground
   as it bobs, and empty drifts to land (`balloon-drift`, 1500 turns,
   all the same); its life run out, it rises and breaks up
   (`balloon-rise`, 5200 turns, all the same). People board one from
   as far as its place to get in by, and sent somewhere go straight
   with no route while it flies them there under its driver and comes
   down (`balloon-fly`, 700 turns, all the same). Vehicles are ported;
   left of them are the details listed in the doc.
9. The computer players' script interpreter (`cpscr`/`cpatr`). Each
   player's record and script are loaded by the number the header gives
   it, and the script runs every turn (`pop-sim::scripts`): its blocks,
   conditions, `EVERY`, its variables and attributes, the game's values
   it reads, and the commands that only set what the player keeps
   (what it is to be doing, its buckets and the like). On level 1
   (`script-level-1`, 1000 turns) red's attributes and variables match on
   every turn. Of the commands that act, sending people to markers
   (`0x3f`, `0x40`) is ported, as a task (`pop-sim::tasks`) that picks
   the nearest free people by how busy the player reckons them
   (`pop-sim::busy`), gathers them and sends them to guard or walk
   there. Its ideas for new tasks (`pop-sim::ideas`) make tasks of the
   kinds it is to be doing, and the land its tribe may build on, which
   its buildings reach, is marked (`pop-sim::territory`). Tasks of
   kinds 3 (someone idle into a hut, `pop-sim::to_hut`) and 9 (watching
   its land for enemies, `pop-sim::watch`) take their steps, as do 0
   (laying a building out and building it, `pop-sim::to_build`), 1
   (bringing wood to it, `pop-sim::to_wood`; boat huts too, tried
   every way round by the water), 2 (its shaman after
   wild men, `pop-sim::to_wild`), 6 (training people,
   `pop-sim::to_train`, also made by the script's command `0x43`), 11
   (a preacher sent to preach at a marker, `pop-sim::to_preach`, made by
   the command `0x2e`, or about its land by watching it, which also
   sends warriors to guard about the land, kind `0xf`,
   `pop-sim::to_guard`) and 8 (sending people after an enemy found on
   its land, `pop-sim::to_attack`) and `0x10` (braves into its boat
   huts to come out with boats, `pop-sim::to_crew`) and `0x13` (its boats
   sent home over the water, also every 16 turns, `pop-sim::to_sail`),
   and its shaman goes
   to defend where the script says (`pop-sim::defend`). Its people
   standing idle go into its huts, and every 64 turns its huts' people
   are shared out among them (`pop-sim::huts::share_out`). Before its
   script runs, its tasks whose things are gone are given up
   (`pop-sim::tasks::mark_gone`). Every 32 turns its shaman looks for
   enemies by the water to blast into it (`pop-sim::shore_blast`; it
   never does on level 12), and every turn she casts at enemies she
   finds about her, at the chosen tribe's shaman and its guard towers
   (`pop-sim::shaman_spells`; on level 12 she keeps her list and the
   places she found as the original does, and never casts). Every 256
   turns its first boat hut has the sea before it counted, to tell
   whether it stands on a lake (`pop-sim::boat_sea`), when it may be
   dismantled (`pop-sim::dismantle`; the command checked in
   `dismantle`). On level 12
   its tribes match the
   original on all 3000 turns recorded. The script's attacks (`pop-sim::to_war`) gather,
   march and fight: on level 14 red's spy goes off disguised and comes
   back as in the original, and the tribes match on every turn of the
   first 3700 but one; from 3876 yellow attacks by boat
   (`pop-sim::to_war_aboard`): it takes a boat, has a driver kept
   aboard, picks its people, loads them and sends them over, and the
   tribes match the original until 4471 but for a turn of mana. Its
   people's kills and the logs they knock off buildings count for the
   attack, and a brave left stranded there (state 33, `pop-sim::stuck`)
   is fetched home by boat (kind `0x11`, `pop-sim::to_fetch`) as in the
   original. Its second attack, by boat, spreads its people out by the
   middle of the land and has its shaman cast over them as the
   original's does; of all 6000 turns recorded the tribes differ on
   three, each for a turn. On level 9 the script has wood brought to the middle
   of the land (idea `0xb`) and people sent to worship a stone head
   (kind `0x1a`, `pop-sim::to_worship`); and guard towers built where it
   says; its tribes match on all 3000 turns recorded.
   On level 6 too they match on all 3000.
   A level's own buildings are set up as it loads. On level 1 `turns`
   and `play` match the original on all 1000 turns, and on level 3, with
   two computer players, `turns` has the tribes, the seed and the routes
   the same on all 4000 turns recorded (four people differ for a turn
   now and then, without it spreading). On level 10 `turns` matches on
   all 400 turns recorded (`script-level-10`), and `play` until splashes
   the original's drawing makes on turn 272. Level 10's green has its shaman
   cast at a marker (kind `0xe`, `pop-sim::to_cast`) and reads how many
   times she has cast. A player takes boats and balloons lying idle
   (kind `0x12`, `pop-sim::to_take`): with a script of our own on level 22
   the task looks for one and, finding no driver, ends as the original's
   does; the crewing itself has not been seen. Ghosts sent to haunt tribe
   0 (kind 4, `pop-sim::to_haunt`) are checked with a script of our own
   (no level's script uses command `0x2f`). A script asks after its spells, how many are
   listening to a preacher and whether its shaman is free (commands
   `0x31`, `0x46`, `0x4e`, `0x8c` and `0x6b`, all checked; see below),
   and sets off or takes away
   triggers (`0x7b`, `0x8f`), checked on level 5 with a script of our
   own. Found by that and ported: the effect level 5's trigger links
   (model 91), which has an Angel of death hatch out of a stone head
   and let four more out of itself. The test follows it for 330 turns
   and the angel parts from the original on two of 2332 angel turns.
   The head is drawn with what is left of it as it breaks up. On levels 3, 5 and 7
   the tribes match on all 3000 turns recorded, and on level 4 too. Nearly beaten, from
   level 3 on, it makes a last stand (`0xc1`, `pop-sim::last_stand`):
   it thinks and grows no more and all its people go for the player's
   shaman, sent again as they change state, none stopping to fight (in
   step with the original for 347 turns in a free run). Its script sends all its
   people to a marker (`0x3a`, task `0x19`, `pop-sim::to_marker`,
   checked). It gives its shaman bodyguards, who follow her (order
   kind 30), who ring her where she stands, and calls them home (`0x4a`,
   `0x4b`, task `0x1c`, `pop-sim::to_escort`, checked). It sends firewarriors in boats
   or balloons round four markers (`0x49`, task `0x1b`,
   `pop-sim::to_patrol`, checked with balloons and a script of our own). A raid on an enemy's building by one of its spies
   (kind `0xd`, `pop-sim::to_raid`) is ported and checked with a script of our own
   (no level makes one): the task matches throughout, though a spy
   taking up its second order differs for a turn.
   An attack's preachers preach at places about where it is going and,
   every 64 turns, by the first enemy (`pop-sim::to_war`): level 14's
   yellow preachers, sent over by boat on turn 4069, go as in the
   original from then on. Its spies go after the enemy's buildings
   (a test of our own matches, but no spy sabotages in it). An attack
   (`0x14`, `pop-sim::to_war`) on a shaman goes after her, and its shaman
   casts at the enemy on the way (checked with a script of our own up to
   turn 854). Casting at a
   marker on the way has not been seen. A spy in disguise is
   passed over by those it looks like (`spy-disguise`; J disguises the
   picked spies). Its messages are shown (`0x92`
   to `0x95`, `poptb/src/told.rs`). A message `0x98` marks is
   thrown away as its box is shut. A box of
   help in a fly-by (`0xb9`) has the original's text about the head or the
   building at its place (`poptb/src/flyby.rs`; the box about a building
   seen on level 1). Messages are marks at the
   foot of the right side that open and shut by a click, open of
   themselves (`0x9f`) or go after a time (`0x97`); the marks' look,
   their falling and the box are not the original's.
   The camera is put at a place (`0x53`), flown about (`0xb1` to
   `0xb7`, `0xba`) and the player held off (`0x54`, `0x55`;
   `poptb/src/flyby.rs`), eased and zoomed by our own rule, a positive
   zoom taken to move out; seen on level 1, not compared with the
   original.
   Guarding between markers (commands `0x37`, `0x38`), which levels 13,
   21 and 38 use (checked), makes a task of kind `0x18`, and so do its people hit
   on its land (`pop-sim::attacked`). (`0x4c6680`, an attack on tribe 0's
   shaman, never acts.)
   What no level's recording reaches is checked with test scripts of our
   own, run in the original in place of a computer player's
   (`pop-oracle record --script TRIBE:FILE`): on level 3, 1600 turns each,
   the queries, guarding and the shaman's followers end with every thing
   where the original has it, and the same seed, routes and mana, as does
   the shaman attacking and hunting (`test-hunt`, 1200 turns).
   Played free from the start, level 21's script test matches
   (`script-level-21`), as does its longer run on all 6000 turns
   (`script-level-21-long`): every thing in its place, and the same
   seed, routes and mana. Compared a turn at a time it still differs in
   things that move nothing there: walking drawings, effects of kinds
   30 and 51, the activity of those waiting for a task (which goes by
   the sounds' seed), the routes on one turn, and tribe records on 48
   turns (an attack's count of what its people did is one such: kills
   by shots are not counted). Level 13's matches on all 3000 turns.
   A game of several players on level 84 with both given orders
   matches over 900 turns (`several-orders`), as does casting in its
   opening phase (`cast-opening`). Not ported: the packet that ends the
   phase early (`0x441fc0`). The recorder does not set the flag for
   several players where each tribe's record is readied (`0x42b660`):
   with it there the level does not start. Levels 100 and 131 cannot
   be recorded.
10. Win conditions, level progression, saves. A tribe left with nobody
   is beaten (`pop-sim/src/defeat.rs`: its stones sink, its site is
   nobody's, its ghosts and its shaman's soul go), and a shaman's death
   costs her tribe a quarter of its mana, owed to her killer; seen in
   `cast-armageddon`. When every other tribe is beaten the player has
   won and its people celebrate (state 41, `pop-sim/src/celebrate.rs`),
   seen in the long `cast-angel`, and its firewarriors shooting into
   the air in `celebrate-fire`, and those in a vehicle turning to their
   shaman (stage 7, `celebrate-boat`).
   A computer player's script may also say the player has lost or won
   (tokens `0x491`, `0x492`): lost, its people lose all their life and
   it is beaten at the next look at the tribes, as green's script has
   blue on level 10 in `atlantis-rise` (turn 591).
   A game is saved as the level, the turn and every order given until
   then, the original's packets one to a line (`poptb/src/saves.rs`, F5
   and F9); loading plays the level again from its start. A level won
   or lost shows what was done in it under the original's words, and the
   space bar opens the next level or begins it again
   (`poptb/src/ending.rs`, `levels.rs`; not the original's panel: what
   vaults gave is named rather than pictured). A beaten tribe's buildings
   fall, damaged more every turn until they are gone (`beaten-hut`).
   Games of several human players (`poptb/src/net.rs`): one copy hosts
   (`--host PORT --players N`) and the others join (`--join HOST:PORT`);
   the host gives each its tribe and the level, and passes on each
   player's orders (the original's packets) and where it looks. Every
   turn waits for all the players' orders, given three turns ahead, so
   every copy plays the same game: on map 84, a blue and a red player
   giving `fight-prison`'s orders had the same seed and things at every
   hundredth turn. The tribes they play are played as the first is
   (`pop_sim::players`), and who is beaten and who has won goes as in
   the original's games of several players (`0x418e30` with bit 8 of
   `0x89c661`): a tribe with nobody left is beaten, the first too, and
   those left win once one is left or all are allied. A while after,
   the level begins again for every player on the same turn. When a
   player leaves, the host tells the rest the last turn it gave orders
   for, and on the turn after every copy kills its tribe's people and
   takes the tribe out of the game (the host leaving ends the game). F5 saves such a game, with how many played and
   where each looked, and the save plays again the same. What else the
   original does differently in such a game is in the docs; ported from
   its code, of which levels 84 and 120 recorded by these rules
   (`pop-oracle record --several`) check the set-up and the first
   hundreds of turns with no orders given: the level opens with no creatures, only shamans
   as followers (the rest wild) and nobody allied, mana owed waits less,
   the ghost army may be had, spies are not unmasked, angels hunt at once and people turn to face
   at once. Of what its set-up screen
   chooses, the host can give teams (`--teams`) and an added spell
   (`--spell`), limit how often a shaman may die
   (`--lives`) and begin with the opening phase (`--opening`; level 84
   recorded with it matches for 1500 turns with no orders given). The
   host can choose which spells and buildings every tribe has (`--spells`,
   `--buildings`). Only the
   players' tribes are in the game.

### The front end

In parallel in the Bevy front end, with no reverse engineering needed.
Done: picking people and sending them places with the mouse, one by one
or by dragging a box round them (`--drag` drags one unattended). A building
made during the game is drawn (seen with `--commands
crates/pop-oracle/scenarios/build-hut.jsonl --turns 420`). The player
looks where the camera does: the place it turns about and the way it
faces go to `TribeState::view` and `view_angle` every turn
(`poptb/src/game.rs`), and a saved game keeps them, a line for each
change. A map of the world in the corner (`poptb/src/minimap.rs`)
shows the land, the people and buildings, and where the camera looks,
kept in its middle; a click on it looks there. A building is laid out
with B (or a button of the panel, `poptb/src/panel.rs`), T and a click,
the cells it
would cover shown green where it may stand (`poptb/src/laying.rs`). A
panel below the map lists the spells the tribe has with their charges;
a click on one with a charge and then on the land has the shaman cast
it there (`poptb/src/spells.rs`). Sounds are played by the original's
own numbers for them (its samples and loudness read from the original's
row for each), as loud as they are near where the camera looks
(`poptb/src/sounds.rs`). The simulation keeps those it plays where the
original does (`pop-sim::sounds`, about 135 of the original's 211
calls: shots, chopping and building, buildings burning, worn or
shaken, spells and their effects as they are set up, Flatten,
Armageddon, the angel, vehicles, vaults, sinking heads, a site's
stones, blows, people thrown, drowning, dying, on fire, stung or
converted, praying and preaching, wood laid down, fires crackling, a
spy's charge, the invisible coming into sight, a discovery given at
once, a shaman's return, a soul's wood falling, wild men roaming or at a tree or in the water
(by draws from the sound seed, drawn every turn: the original draws at
a tree or in the water only while the wild man is not sounding, which
only the front end knows), the answers of people told an order, a leveller's dig (`0x4974e9`),
the crowd cheering once the player has won, on a draw of the sound
seed every turn, `0x41c050`, the alarm of an intruder where the
player's towers watch, `0x23`), with the mixer's
rules for sounds that go on, sounds spoken for a tribe and a sound not
started again within 250 ms. The front end plays those, the click of
an order given, a building laid out, refused where it cannot stand or
turned, something told popping up (`0xe3`), one let out of the
player's vehicle under the pointer with U (action `0x75`: packet
`0x60`, `Command::Unload`, ported from the handler at `0x440514` and
tried on `boat-across`, which the original was never sent; then packet
`0x67`, `Command::PickIn`, `0x4405ca`, picking the rest aboard), and one let out of the player's building
under the pointer with Y (action `0x74`: packet `0x2b`,
`Command::LetOut`, `0x407490` with no one named, tried on
`fight-trainer`), and those in the player's building or vehicle under
the pointer picked with I (action `0x76`: packet `0x67`), the building
under the pointer set to be dismantled, or kept, with K (packet `0x40`,
`Command::Dismantle`, `0x40a0c0`; the original does it from the
building's panel), the person
under the pointer picked or let go with O (action `0x7d`: packet
`0x2a`, `Command::Toggle`), the picked stored as a group with Ctrl and
a digit 1 to 5 and a group picked with the digit (actions `0x8a` to
`0x8e` by `0x47c350`: packets `0x46` and `0x47`, the group bits 1 to 6
of a person's `0x7a`, mapped), the player's swamp under the pointer
dried up with G (action `0xb3`: packet `0x78`, the list of swamps at
`0x890374`; tried on `fight-trainer`), a spell's effects made at once
without the shaman with Ctrl and a click (action `0xc4`: packet `0x84`,
`0x4c2100`; tried on `fight-trainer`), and the land under the pointer
raised or lowered with `]` and `[` (actions `0xc3` and `0xc2`: packet
`0x85`, effect models 44 and 45 set up at `0x513d20`), and the player's
guard towers called to arms with V (action `0xbf`: packet `0x7c`,
`0x40bd20`: a tower with a warrior first inside that sees an enemy sends
the tribe's people where it watches, and those in its buildings there,
to fight about its yard; no recording sends it); the panel turning to
those picked (`0x62`, `0x47a550` to page `0xc`, as the player comes to
have someone picked), a shaman killed (`0xd1` the player's, `0xd0` by
the player, `0x481da0` from `0x4d5fe0`) and a discovery told
(`0xcc` and `0xcb` for a building, `0x71` else, `0x481550`) (`0x25`, `0x24`, `0x26`, in cases `0x77` and `0x7b` of the
panel's actions at `0x4aab80`,
whose jump table is at `0x4ad814` by `0x4ad8dc`) and the answer of the people the player picks (by how
many spies, preachers, shamans and others are picked, `0x489c40`); the
calls in parts of the original not yet ported are not heard: most are
the interface's (its panel buttons and message boxes), some go by
frames drawn (the angel's wings, mana flying to the panel). A stone
head's `0xc1` (`0x4a8b00`) is heard as its look turns past its second
shape: the looks a trigger gives it and how it holds them are kept
(`pop_world::Head::show`, checked against the original), the shapes'
frames are read from `objects/morph0-N.dat` (`pop_assets::morph`), and
the front end turns each head in view a frame per frame drawn
(`poptb/src/ambient.rs`). Of the 194 calls, 48 are not yet named in the port, and a
few of those are played under another routine's name (a wreck's
`0x4c`/`0x4d` in `pop-sim::drive`, a pile's `0xb` in `pop-sim::wood`).
The ambient sounds (`0x489770`, called from the frame at `0x411212`)
go by what was last drawn: counts the drawing keeps (`0x87cb74`,
`0x87cbc0`, `0x87cbbc`, `0x87cb4c`, copied to `0x895dc1` to `0x895dcb`
at `0x467342`) and the level's look (`0x895dcd`, set at `0x42a473`):
`0x50` by a draw when two of the counts agree, but in look 30; one in
128 draws, with the third count, `0xc2` in look 22, `0xc6` in 30, `0x1c`
in others; `0xc3` kept going while the fourth count is not 0; `0x54`
one in 128 outside the game; and the three loudest of five kinds of
thing in view (`0x489a30`). The counts are the land points drawn in
the nearer half of the view and those of them at sea, the trees drawn,
and the shielded things drawn: the sea's and the trees' sounds are
played (`poptb/src/ambient.rs`, the land near the view's middle and the
trees within its reach standing for what is drawn); the shield's hum
(`0xc3`, kept going while a shielded person is within the view's reach)
and the land's ambience are kept going too, and `0x54` is not. The
ambience (`0x489a30`, with bit
`0x4000000` of `0x895da8` set): five loops, `0x1d`, `0x1e`, `0x1f`,
`0x21` and `0x20` (`0xd5` in land style 16; `199` to `202` and `0x21`
in style 30), their loudness from the counts (256 times the count at
`0x74a2f4`, the land drawn near at sea and the count at `0x87cb48`, each
over the land drawn near), the three loudest started with flag 5 when
not already going (`0x5acf69`); `0x74a2f4` and `0x87cb48` are the land
drawn near not at sea, low (to `0x200`) and high. Here the points near
the view's middle stand for those drawn.
Of the calls in the game's own turns, a wild man won over (state 32,
`0x4d9420`, sound 5 as the brave is made; `pop-sim::convert::won_over`)
and internal model 16 in state 15 (`0x502eb0`, `0xc0` going on, gone
after 3000 turns or off land, its count renewed by a patrol;
`pop-sim::glimmer`, its sparkles not followed) are ported from the
disassembly, but never reached, as kind 29 is not:
nothing writes state 32 (only `0x4eced6` reads it), the internal models
the code makes are 1, 7, 8, 9, `0xa`, `0xc`, `0x12` and `0x13`, and no
level's things are internal. The rest are the menus' widgets (`0x44bf50`: `0x60`,
`0x73`, `0x6a`), the multiplayer and options screens (`0x45ea00`,
`0x47b1d0`), and the boxes the interface opens. Every panel action that
sends a packet now has a key. Also heard: a click on the map (`0x64`,
`0x451150`); the noise of fighting (`0x6c`, `0x489e50`, every melee but
the first six of a turn adding by how near it is to the view); views
kept and gone back to (`0xdd`, `0xde`; Ctrl+Alt+1-4 and Alt+1-4,
`poptb/src/views.rs`); a tribe's fall (`0xa2`, twice, by the count at
`0x89d166` that `0x41b8b0` sets); a building picked on the panel
(`0x6a`). Not heard: a panel page opened by a key (`0x6d`), the boxes'
bounce (`0xe4`) and the discovery's banner (`0xce`, `0xcd`), which the
port does not draw; the shaman conjured at her site (effect 91, `0xc5`,
`0xb2`), which nothing found makes. The island of Atlantis is raised
again (`0x478ee0`, `0xaf`, `0xb0`), on level 10 when a trigger goes off:
`atlantis-rise` matches the rise but for a few points by the new shore
that the original's setting up of the land lifts. A stone head a
trigger copies out rises out of the ground (state 11, `0x4a8950`), and
a trigger used up sinks the heads in its cell (`0x4ef382`). What was left of the
drawing is done:

* a building under way is drawn by the faces its stage shows (bits 0
  to 3 of a face's second flags, `pop-render::things`; the player's own
  shapes laid out and the building being placed are marked on the land
  with the original's tiles, `pop-render::plans`, the yard's marker
  turned with the building); the effects seen in the
  recordings play their own animation, the run of `hfx0-0` sprites
  their look names, stepped about three a turn as the original steps
  it on each frame it draws, those that play once then gone
  (`pop-render::effects`); they are drawn solid but for debris and
  puffs, drawn at a third as the original draws a look with bit
  `0x4000` of its flags; the others are tinted by their shade as the
  original tints them, by the style's `al0-X` table (cream, brown, pale
  blue, black for a burn mark; the shades are those the recordings
  show for each model, and 15, which reads past the table, untinted),
  and
  by their model (the recordings show no other effect changing its
  look with its state: what does change it is the maker, as a hut's
  sparkle as a brave is made is given look 41, `0x404f53`, which is
  followed); those the original hides (look 0, bit `0x10` of its
  flags: bursts, impacts, Blast, Lightning's strike and bolt and more)
  are not drawn. A fire is drawn as its own object model, 5, which
  only banks 2 to 6 have, so on other levels only its smoke and glow
  show, as in the original; a burning building's flames are the fires
  it sets. Shots play their own looks, and so do the effects no
  recording shows (a blaze, an ember, a scorch, torn leaves), as their
  set-up gives them; a swarm keeps the hidden look, and its insects are
  drawn as the original's six small squares each (`0x46ef46`), in the
  palette's colour nearest (12, 12, 12) as the original's (its turns
  in its tribe's colour, one in sixteen by a draw only seen, are not
  followed)
  (Lightning's bolt is drawn as the original draws its legs, each a
  line in colour `0x2f` to where the next begins, `0x46fc30`);
* followers carry wood in their arms, swing at a tree or a building
  under way, crouch to dig, kneel to a head or at a vault, fight hand
  to hand, listen to a preacher, celebrate and struggle in an angel's
  claws as the original's animation groups have them, and a preacher
  kneels, preaches, raises his arms and waves as the simulation sets
  his drawing, and a shaman casts (`pop-render::sprites`). The wild
  are drawn standing, walking or in an angel's claws: the original has
  no other drawing for them (the rest of their groups are `0xffff`).

## Viewer: next

1. Terrain shadow casting: done; the terrain's prepass vertex shader
   (`assets/shaders/terrain_prepass.wesl`) repeats the displacement, so
   hills shade the land behind them in the sun's shadow maps.
2. Done: lighting from the level's sunlight values: the sun stands as high as
   the level's inclination says (`poptb/src/camera.rs`); what its shade
   start and range do is not used (every level has the same). The
   sky dome's image, put on a cube map, lights the land through Bevy's
   run-time filtered environment map (`pop-render/src/sky.rs`), which
   the water mirrors too.
3. Done: hot ground. A map of each cell's heat (steepness held at `0x80` or
   more by a volcano or a crack, as the original's glowing `cliff0` rows
   go by steepness over four) chars the terrain and glows through
   crawling cracks as it cools (`pop-render/src/terrain.rs`).
4. Done: things. No creature is drawn, as none comes up: no level holds one,
   and no call of the original's maker of things (`0x4ed8a0`) asks for
   one outright (the few whose type is worked out are not looked into).
   Triggers and discoveries, unseen in the game, are marked with the editor's flag and "i" (F3, or
   `--markers`). Plants and wood piles are drawn with the sprite of
   `hfx0-0` their look names (see "How a thing looks" in
   `docs/original-engine.md`). Fires and working animations are drawn.
5. Done: sounds (`Sound/`), played where the simulation keeps them, as the
   original plays them (see "The front end"), by the original's own
   sound numbers.
6. Done: grass close up. A finer ring of tufts within 5 cells of where the
   camera looks fills it out (`pop-render/src/grass.rs`).
7. Done: trees and buildings shaken by a shot or a Blast's wave are
   drawn with their points pushed away from the marked cell for three
   frames, halving each, as the original's drawing does (`0x4762b0`;
   see "How a thing looks" in `docs/original-engine.md`). The mark is
   cleared by the drawing, so the oracle never sees it at a turn's end.
