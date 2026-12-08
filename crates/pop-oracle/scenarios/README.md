# Scenarios

Orders for `pop-oracle record --commands`, one packet per line; the packet
types are described in `docs/original-engine.md`. All are for map 84, a
small multiplayer map without a script, where blue's six braves have the
slots 1775 to 1780 and its shaman 1784:

```bash
cargo run -p pop-oracle -- record --level 84 --turns 420 \
    --commands crates/pop-oracle/scenarios/build-hut.jsonl --out target/oracle/build-hut.jsonl
```

| File | Turns | What happens |
| --- | --- | --- |
| `walk.jsonl` | 160 | One brave is selected and sent to another cell. |
| `round-stone.jsonl` | 220 | One brave is sent through the cell of a stone of the reincarnation site, far enough to form a group of itself on the way. |
| `walk-again.jsonl` | 300 | The same, but on the way they are sent somewhere else. |
| `walk-far.jsonl` | 600 | One brave is sent to the far side of the map. The short way is over the map's edge and is sea, so the search for a route fails that way before it finds the long one. |
| `walk-together.jsonl` | 300 | The six braves are selected, one a turn, and sent sixteen cells off; they walk there as a group. |
| `build-hut.jsonl` | 420 | Everyone is selected and a small hut is placed; the shape appears on turn 74 and the hut stands on turn 409. |
| `build-hut.jsonl`, long | 2000 | The same run on (`--turns 2000 --out target/oracle/build-hut-long.jsonl`): the hut is finished on turn 560, calls a brave in on turn 649 and makes braves on turns 665 and 1285. The hut asks for wood to grow on turn 1944. |
| `build-hut.jsonl`, grow | 5000 | The same run on further (`--turns 5000 --out target/oracle/build-hut-grow.jsonl`): the hut sends a brave for wood on turn 1944, who takes its log where it is wanted from turn 2588; the hut grows into a medium hut on turn 4119, and a stump grows into a tree again on turn 4505. |
| `spawn-blast.jsonl` | 130 | A warrior is made out of nothing, the spells are charged and the shaman casts Blast. |
| `cast-lightning.jsonl` | 200 | As `spawn-blast.jsonl`, but the shaman casts Lightning. It strikes the cell she cast at three turns running from turn 100, starts a fire there and throws the debris round it. |
| `cast-flatten.jsonl` | 200 | As `spawn-blast.jsonl`, but the shaman casts Flatten, which brings the land round the cell she cast at level from turn 99 to 113. |
| `cast-erosion.jsonl` | 200 | As `spawn-blast.jsonl`, but the shaman casts Erosion, which wears the land away round the cell she cast at from turn 99 to 161. A brave walks under the recorder's mouse on turns 126 and 161, and the original makes its query marker (type 10, model 3) for him, which we do not. |
| `cast-whirlwind.jsonl` | 360 | As `spawn-blast.jsonl`, but the shaman casts Whirlwind. It goes about the land from turn 99, catches up the warrior on turns 110 and 123, and some braves, and throws them out again; it dies down from turn 298 to 322. |
| `cast-swarm.jsonl` | 330 | As `spawn-blast.jsonl`, but the shaman casts Swarm. It makes its insects on turn 99, goes about near where it was cast, stings a wild man to death on turn 123, loses its insects from turn 284 and is gone on turn 298. |
| `cast-firestorm.jsonl` | 340 | As `spawn-blast.jsonl`, but the shaman casts Firestorm among braves of her own tribe. From turn 99 it rains a fireball every fourth turn, the first coming down on turn 109; the waves knock braves off their feet and set them burning, one stung runs to the shore and is thrown there, and the storm is gone on turn 319. |
| `cast-landbridge.jsonl` | 400 | As `spawn-blast.jsonl`, but the shaman casts Land bridge on turn 64 at the land across the bay south of the tribe's island. She walks until she is near enough and casts on turn 312; the bridge is made where she stands on turn 324, raises a way of land across the water with dust at every point it raises, and is gone on turn 387. |
| `cast-quake.jsonl` | 240 | As `spawn-blast.jsonl`, but the shaman casts Earthquake among braves of her own tribe. It is made on turn 99 and splits the land on turn 159: half the ground round it sinks, a line of cracks opens along its edge with a vent at one end, the cracks set three braves on fire, the vent throws up gusts, and the earthquake is gone on turn 219. |
| `cast-volcano.jsonl` | 300 | As `spawn-blast.jsonl`, but the shaman casts Volcano among braves of her own tribe. It is made on turn 99, raises its cone with a crater from turn 180, throws up rocks from turn 204, opens its mouth with a vent on turn 209, scorching the braves near it, throws up shots and flowing fire, and is gone on turn 259. `turns` and `play` match on every turn, but for the fidget of a warrior on turn 135 (12 turns in the original, 14 in ours). |
| `cast-convert.jsonl` | 400 | As `spawn-blast.jsonl`, but the shaman casts Convert among wild men. It is made on turn 109 and converts one wild man on turn 109 and another on turn 117, each into a brave with a halo, sparkling all the while; the braves later walk back towards their tribe's site. `turns` and `play` match on every turn. |
| `cast-swamp.jsonl` | 300 | As `spawn-blast.jsonl`, but the player is first given every spell (packet `0x44`) and the shaman casts Swamp among braves of her own tribe. It is made on turn 99 and sinks three of them on turn 100, who are gone on turn 101. `turns` and `play` match on every turn. |
| `cast-invisible.jsonl` | 300 | As `cast-swamp.jsonl`, but the shaman casts Invisibility, which makes a warrior and two braves of hers near where it comes down invisible on turn 99. `turns` and `play` match on every turn, but for the warrior's fidget on turn 135 as in `cast-volcano.jsonl`. |
| `cast-shield.jsonl` | 300 | As `cast-swamp.jsonl`, but the shaman casts Shield, which shields a warrior and two braves of hers near where it comes down on turn 99. `turns` and `play` match on every turn, but for the warrior's fidget on turn 135 as in `cast-volcano.jsonl`. |
| `cast-bloodlust.jsonl` | 300 | As `cast-shield.jsonl`, but with no casting: Bloodlust is not a spell the cheat gives, so its effect is made where the shaman would cast it by the debug packet `0x86` on turn 99. It puts a warrior and two braves near it in a bloodlust for 180 eighths of their turns. `turns` and `play` match on every turn. |
| `cast-teleport.jsonl` | 200 | Teleport's effect is made by the debug packet `0x86` two cells from the shaman on turn 99. It makes a beacon on turn 100 with 42 motes going round it, which sends two ripples through the land as it reaches the ground on turns 107 and 108 and is gone on turn 109, the motes flying off. On turn 110 the shaman is brought to it, with 81 pieces of debris where she stood. `turns` and `play` match on every turn. |
| `cast-ghosts.jsonl` | 300 | A warrior is made among the tribe's braves on turn 62, and Ghost army's effect is made by the debug packet `0x86` near them on turn 99 (the cheat does not give the spell). It throws up debris on turn 100 and makes three ghost warriors on turn 104, which stand at ease. `turns` and `play` match on every turn. |
| `cast-hypnotise.jsonl` | 300 | Two braves and a warrior of the red tribe are made by the debug packet `0x86` sent as its player on turns 62 to 64, on land some six cells from anyone, and Hypnotise's effect is made among them for the blue tribe on turn 99. On turn 104 it remakes all three as blue, hypnotised, and the rest of the things have no turn that turn; it goes on turn 115. `turns` and `play` match on every turn. |
| `cast-angel.jsonl` | 400 | As `cast-swamp.jsonl`, but the shaman casts Angel of death on land near her tribe. It is made on turn 99 and sends down a beacon on turn 100; the angel is made on turn 109 and its figure on turn 110. It rises, flies out to the side of where the player looks from, hovers there breathing fire, flies off, and on turn 229 picks whom to hunt. `turns` and `play` match on every turn until then; the hunt is not ported. |
| `cast-reach.jsonl` | 140 | The spells are charged and the shaman is told to cast Burn at a tree 3584 away. She walks until she is within reach, which goes by the balance file's range and her height, on turn 110, and casts nothing: Burn is not a spell her tribe has. |
| `build-on-tree.jsonl` | 700 | Everyone is selected and a small hut is placed over a tree. The ground is levelled under it, three braves fell it and take the wood to the yard, and the building is begun on turn 408. |
| `build-refused.jsonl` | 600 | A small hut is laid out by the shore, where not all the land round it is land: it is refused. |
| `build-steep.jsonl` | 300 | A small hut is laid out on a slope that is too steep: it is refused. |
| `build-far.jsonl` | 300 | A small hut is laid out on flat land twelve cells from the reincarnation site, too far from it: it is refused. |
| `build-send-off.jsonl` | 700 | One brave is sent to stand where the other five then lay out a small hut. It stops to look up at it (state 35); once the ground is level a worker sends it off, to the first cell beside the hut, on turn 424, and the hut stands on turn 498. |
| `build-on-plant.jsonl` | 500 | A plant is made (debug packet `0x86`) where everyone then lays out a small hut. Once the ground is level a brave pulls it up on turn 416 and steps back; it burns, and its fire smokes until it leaves its mark on turn 490. |
| `build-joined.jsonl` | 700 | One brave lays out a small hut. The other five, idle at the reincarnation site, join it by themselves on turn 258; the building is begun on turn 585. |
| `build-two.jsonl` | 1000 | Everyone is selected and two small huts are laid out one after the other. The first is begun on turn 409; once its shape is gone, on turn 617, everyone goes on to the second, and a brave carrying wood lays it down there. |
| `build-given-up.jsonl` | 500 | Everyone is selected and a small hut is laid out, then given up on turn 150. The workers look up until turn 173 and then go to rest. |
| `build-tower.jsonl` | 1200 | As `build-hut.jsonl`, but a guard tower (model 4): begun on turn 249, finished on turn 560. |
| `build-temple.jsonl` | 1600 | A temple (model 5): begun on turn 569, finished on turn 1244. A brave fetching wood finds its way round it over the stretch of gentle ground the original wipes at load. |
| `build-spy.jsonl` | 1600 | A spy trainer (model 6): begun on turn 329, when its ground is set to the lowest of its corners, and finished on turn 902. |
| `build-warrior.jsonl` | 1500 | A warrior trainer (model 7): begun on turn 457, finished on turn 1110. |
| `build-firewarrior.jsonl` | 1600 | A firewarrior trainer (model 8): begun on turn 585, finished on turn 1290. |
| `build-balloon.jsonl` | 2600 | A balloon hut (model 15), which takes 1100 wood: begun on turn 665, finished on turn 1616 (`--out target/oracle/build-balloon-long.jsonl`). |
| `build-boat.jsonl` | 1500 | Four trees are made (debug packet `0x86`) and a boat hut (model 13) is laid out facing 2 at the shore: begun on turn 425, finished on turn 780. Its way out to sea is dug on turns 784 to 786. |
| `train-warrior.jsonl` | 1700 | As `build-warrior.jsonl`, then one brave is sent into the finished warrior trainer (order kind 8) on turn 1152. It goes in on turn 1170, and on turn 1521 a warrior comes out in its place. |
| `train-queue.jsonl` | 4000 | As `build-warrior.jsonl`, then all six braves are sent into the finished warrior trainer on turn 1157. It takes one at a time: the first goes in on turn 1176, the others line up along its wall from turn 1159, and the first of the line goes in each time the one before comes out a warrior, the last on turn 2599. |
| `tower-watch.jsonl` | 1000 | As `build-tower.jsonl`, then one brave is sent into the finished guard tower on turn 602. It goes in on turn 619 and stands on watch at the top, and the tower smokes. |
| `boat-work.jsonl` | 1440 | As `build-boat.jsonl`, then four braves are sent into the finished boat hut on turn 805. They go in on turns 807 to 815 and work at the boat; two at a time are sent out for wood, and with the first 100 in, on turn 1022, the boat being made shows. On turn 1443 the hut has the 400 a boat takes, and on turn 1444 the boat is made, which is not ported (the recording ends before it). |
| `pile-rots.jsonl` | 10850 | A pile of wood is made (debug packet `0x86`) on turn 2 and lies untouched until it rots away on turn 10802 or so. |
| `fight-braves.jsonl` | 400 | A blue warrior is made (debug packet `0x86`) by six red braves. They see it, one sets on it on turn 3 and they come to blows hand to hand on turn 13; the others join the melee from turn 15. The warrior kills five of them, the first on turn 42, before it dies on turn 203; the last brave goes to rest in the cell it was sent to. |
