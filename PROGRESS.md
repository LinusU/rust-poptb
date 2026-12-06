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
level. For unattended checks:

```bash
cargo run -- --level 4 --focus 22,2 --distance 6 --pitch 35 --yaw 200 --screenshot shot.png --frames 60
```

`cargo run -p pop-dump -- gamedata <out-dir> [styles|textures|sprites|levels|models|anims]`
writes PNG/text dumps of the original data, which is how every format below
was checked.

## Architecture

| Crate | Role | Depends on |
| --- | --- | --- |
| `pop-assets` | Reads the original files. No engine types. | – |
| `pop-world` | World state: land heights, things, integer torus coordinates. | assets |
| `pop-sim` | Deterministic fixed-tick step driven by commands. Only a land-edit command so far. | world |
| `pop-render` | Bevy plugin that *observes* a `World` and draws it. | assets, world |
| `poptb` | The viewer: CLI, camera, lighting, level switching. | all |
| `pop-dump`, `pop-texbake` | Developer tools. | assets |
| `pop-oracle` | Runs the original in Drydock and records its state turn by turn. | assets, world |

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
* People have no facing in level files; they are scattered pseudo-randomly.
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
for it, and compare with a recording.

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
   (levels 5 and 22); "Atlantis set" (level 10); the opening
   reincarnation sequence.
4. Things table and movement. Done: the land as the original sets it
   up (how each cell is folded, exact ground height, the shore, what is
   too steep), and the walking step in `pop-sim::motion`: turning,
   stepping over slopes, slowing to a stop, stopping at what is in the
   way and stepping round it. `pop-oracle steps` replays every person's
   every turn of a recording through it; all plain walking in
   `scenarios/walk.jsonl` comes out the same. Left, roughly in this
   order: nothing calls the step yet, so the things need their states
   (10 walking under orders, 17 and 19 going to rest, 8 a wild man
   wandering), orders and the per-thing turn counter; buildings' cells
   being in the way; the route search (`0x420840`; across open ground a
   route is just the middle of the last cell, then the place itself);
   walking as a group (see the end of "Walking" in the engine notes);
   being thrown and falling; the levelling of the ground round each
   reincarnation site on turns 17 to 30.
5. Wood, building, huts, population and mana
   (`scenarios/build-hut.jsonl`).
6. Combat, training, conversion.
7. Spells one at a time, with terrain deformation
   (`scenarios/spawn-blast.jsonl`).
8. Vehicles, towers, stone heads, vaults, triggers.
9. The computer players' script interpreter (`cpscr`/`cpatr`),
   `constant.dat`.
10. Win conditions, level progression, saves.

In parallel in the Bevy front end, with no reverse engineering needed:
selection and orders, the spell panel, minimap, walking and working
animations, sounds.

## Viewer: next

1. Terrain shadow casting (needs a prepass/shadow vertex shader that
   repeats the displacement). Hills do not shade the land behind them yet.
2. Lighting from the level's sunlight values; an environment map from the
   sky image so that water and wet ground mirror the real clouds.
3. Terrain state texture (scorched/lava rows of `cliff0`) for spells.
4. Remaining things: plants, fires, wood piles, discoveries, triggers
   (as editor markers), creatures; walking/working animations.
5. Sounds (`Sound/`), selection and orders, the simulation proper.
6. Grass is thin close up; a denser near ring or textured cards would help.
