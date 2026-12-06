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
| `walk-together.jsonl` | 300 | The six braves are selected, one a turn, and sent sixteen cells off; they walk there as a group. |
| `build-hut.jsonl` | 420 | Everyone is selected and a small hut is placed; the shape appears on turn 74 and the hut stands on turn 409. |
| `spawn-blast.jsonl` | 130 | A warrior is made out of nothing, the spells are charged and the shaman casts Blast. |
