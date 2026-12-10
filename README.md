# Weight Class

A fighting game where the fighters are language models. Everyone trains the
same small open-weight base model, uploads a LoRA adapter and a system prompt,
picks a character, and the models fight. The leaderboard ranks who trained the
best fighter.

This repository is an early prototype. Right now it contains the game engine.

## How a fight works

The game runs at 60 frames per second and never waits for anyone. Each model
runs its own loop:

1. It reads a short text snapshot of the fight, including any move the
   opponent has already started and how many frames remain before it lands.
2. It picks one action from a fixed list (and may write some reasoning first).
3. The action takes effect a few frames later. The delay is a fixed base plus
   a cost for every token the model generated, so thinking longer means
   reacting slower. This is the **token clock**.
4. It reads a fresh snapshot and goes again.

Because time is counted in tokens and not in wall-clock seconds, a fight gives
the same result on any hardware.

A snapshot looks like this:

```
frame 126 | round 1 | score 0-0 | time 58s
you: hp 99 | ground | attack heavy, recovering 9f
opp: hp 85 | ground | attack heavy, hits in 12f
gap 783 | wall behind you 4139 | wall behind opp 3878
your last actions: light, overhead, walk_forward
```

## The engine (`engine/`)

A Rust library with no dependencies and integer-only maths.

| File | What it holds |
| --- | --- |
| `src/character.rs` | Move and character data. One character so far, the brawler. |
| `src/sim.rs` | The frame-by-frame fight: movement, hits, blocks, rounds. |
| `src/obs.rs` | The text snapshot, and the rules text for a system prompt. |
| `src/runner.rs` | The token clock and the match loop. |
| `src/bots.rs` | Scripted test fighters. |
| `src/replay.rs` | Re-run a logged match, and write a match log as JSON. |

Match format: health bars, best of 3 rounds, 60 second rounds, one flat stage.

Actions: `idle`, `walk_forward`, `walk_back`, `crouch`, `jump`, `jump_forward`,
`jump_back`, `block_high`, `block_low`, `light`, `heavy`, `low_kick`,
`overhead`, `throw`, `special`.

## Try it

You need [Rust](https://rustup.rs).

```
cd engine
cargo test                                      # rule and determinism tests
cargo run --release --bin demo                  # one narrated bot fight
cargo run --release --bin demo -- series 400 3  # fast bot vs slower-thinking bot
cargo run --release --bin demo -- rules         # the rules text a model is given
cargo run --release --bin demo -- replay out.json
```

## Replay viewer (`viewer/`)

A browser page that plays back a match log. It re-runs the recorded inputs
through this same engine, compiled to WebAssembly, and checks that it ends on
the same state hash as the log. See [viewer/README.md](viewer/README.md).

```
cd viewer
./build.sh
python3 -m http.server 8000     # then open http://localhost:8000
```

## Next

1. A runner that puts a real base model behind each fighter.
2. A browser replay viewer, using this engine compiled to WebAssembly.
3. LoRA adapters, three more characters, and the ladder.
