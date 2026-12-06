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
| `pop-world` | World state: land heights and where one can walk, things, the routes walkers have found, integer torus coordinates. | assets |
| `pop-sim` | Deterministic fixed-tick step driven by commands, which mirror the original's packets. Groups of walkers take their turns, then every thing in the original's order: people by their state (finding their way by routes), effects, shots, the stones of a site. | world |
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
  cliffs, wet shoreline, receives shadows.
* Water: swell and ripples that wrap with the map, depth colour from the
  style's sea row, shore foam, sky reflection by fresnel.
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
  Proposed, not built yet: the tables of building, person, spell and order
  models sit in the executable's data (addresses in
  `docs/original-engine.md`). `pop-assets` can read them from
  `D3DPopTB.exe` at start-up, checked by its SHA-256, like any other game
  file.

Tools on this machine: `llvm-objdump` (Homebrew LLVM) disassembles the
executable. Kuna (`~/.local/bin/kuna`, from github.com/Noelo-Lab/kuna)
decompiles one function at a time:
`kuna decompile gamedata/D3DPopTB.exe 0x4d23d0 --addr`. It wants the
function's first address and takes anything else as one too, so find the
start first (the instruction after the padding before it). Its whole-file
export only finds a sixth of the code. Keep its output out of the
repository.

How a piece of the original gets found: record a scenario
(`crates/pop-oracle/scenarios/`), see which bytes change, put a watchpoint
on them in Drydock to get the code that writes them, decompile that,
write down what it does in `docs/original-engine.md`, write our own code
for it, and compare with a recording. Reading a few functions and
writing down what they do is work a cheaper helper does well when it is
told the addresses, the record layout and where a recording is; its
notes are a lead to check with `pop-oracle turns`, not the truth.

Order of work, each step checked against the oracle:

1. Done: oracle, level writer, command injection.
2. Done: the command packets are mapped (the ones a game needs are
   checked in the original, the rest read from the handler), the tribes'
   records and the orders table are in the recordings.
3. Level load in `pop-world`. Done: buildings stand where the original
   puts them, the loader makes the original's random draws, so the seed at
   turn 0 is the original's, and it makes the huts' add-ons and the marks
   on discoveries. `pop-oracle check` compares all of it on the 38 levels
   the oracle can start. Things a trigger is linked to are kept out of the
   world (nothing sets a trigger off yet). Left: keep what the draws
   decide (life, facing, timers) in the things; boats
   (levels 5 and 22); "Atlantis set" (level 10); stones of a site that
   are in a level file (the original raises them as it loads).
4. Things table and movement. Done, each exact against the recordings
   of the five scenarios in `crates/pop-oracle/scenarios` on map 84:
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

   **The measure is `pop-oracle turns`.** A recording holds, for every
   turn, which things took a turn, in what order and from what seed, and
   the pools new things get their slots from. `turns` puts our world
   together as the original's was before each thing's turn, runs our
   `take_turn` for that one thing with that seed, and at the end of the
   turn compares every thing, the land, the routes and the tribes with
   the next line; `--commands` gives it the scenario's packets too. The tally it
   prints, by type, model and state, is the list of what is left to
   port. Porting something means: write it in `pop-sim`, teach
   `Raw::thing` in `crates/pop-oracle/src/turns.rs` to read the fields
   it uses out of a recorded thing, and run the tally until "differ" and
   "seed differs after" are zero for it. On all five recordings they
   are zero for everything that takes a turn (the same three commands
   with the other scenarios' names, and the turns that
   `scenarios/README.md` gives for each):

   ```bash
   export DRYDOCK=~/coding/drydock86/target/release/drydock
   ./target/debug/pop-oracle record --level 84 --turns 160 --commands crates/pop-oracle/scenarios/walk.jsonl --out target/oracle/walk.jsonl
   ./target/debug/pop-oracle turns --recording target/oracle/walk.jsonl --commands crates/pop-oracle/scenarios/walk.jsonl
   ./target/debug/pop-oracle play --recording target/oracle/walk.jsonl --commands crates/pop-oracle/scenarios/walk.jsonl
   ```

   `play` runs our whole simulation from the level file beside the
   recording, and it too ends every turn of all five with every thing
   in the same place, the same seed and the same routes. Those
   scenarios are exhausted; the next things to port need new ones
   (walking into water, round buildings, to somewhere there is no way
   to), which is where to start. A scenario can give one packet a turn
   for each player. (`pop-oracle steps` is the older check of the
   walking step alone and can go. `build-hut.jsonl` is not one of the
   five: its recording is from before routes were recorded and has to
   be made again.)

   Left of finding the way, none of it met on map 84 yet (see "What is
   not ported" under "Routes" in `docs/original-engine.md`): a
   building's cells stopping the search, and a search from inside one;
   what someone does for whom no way is found (state `0x4d9650`); ways
   over water; the portal that can be walked through. Where the
   original wipes a stretch of its gentle map by mistake we do the
   same, but when that stretch heals is a guess.

   Left besides, roughly in this order: the queue of eight orders;
   being thrown, drowning; an idle
   follower finding work (only its giving up is ported); reading the
   lengths of the fidgets from the animation file
   (`Rules::fidget` has them for the stock files); trees' and other
   scenery's own turns; what the
   levelling does besides the land (it turns wild men to the tribe and
   sets trees alight); a stone sinking away.

   In the app the site is made as the game starts, but the renderer
   does not draw effects or shots, and draws a stone at its full height
   while it is still rising.
5. Wood, building, huts, population and mana
   (`scenarios/build-hut.jsonl`).
6. Combat, training, conversion.
7. Spells one at a time, with terrain deformation
   (`scenarios/spawn-blast.jsonl`).
8. Vehicles, towers, stone heads, vaults, triggers.
9. The computer players' script interpreter (`cpscr`/`cpatr`),
   `constant.dat`.
10. Win conditions, level progression, saves.

In parallel in the Bevy front end, with no reverse engineering needed.
Done: picking people and sending them places with the mouse. Left:
dragging a box to pick many, walking and working animations (people
slide for now), the spell and building panels, minimap, sounds.

## Viewer: next

1. Terrain shadow casting (needs a prepass/shadow vertex shader that
   repeats the displacement). Hills do not shade the land behind them yet.
2. Lighting from the level's sunlight values; an environment map from the
   sky image so that water and wet ground mirror the real clouds.
3. Terrain state texture (scorched/lava rows of `cliff0`) for spells.
4. Remaining things: plants, fires, wood piles, discoveries, triggers
   (as editor markers), creatures; walking/working animations.
5. Sounds (`Sound/`).
6. Grass is thin close up; a denser near ring or textured cards would help.
