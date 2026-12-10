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
| `src/character.rs` | Move and character data for the four characters. |
| `src/sim.rs` | The frame-by-frame fight: movement, hits, blocks, shots, rounds. |
| `src/obs.rs` | The text snapshot, and the rules text for a system prompt. |
| `src/runner.rs` | The token clock and the match loop. |
| `src/bots.rs` | Scripted test fighters. |
| `src/replay.rs` | Re-run a logged match, and write a match log as JSON. |
| `src/bin/fight_server.rs` | Runs a match and asks another process for each decision. |
| `src/bin/dataset.rs` | Writes training examples from scripted-bot fights. |
| `src/bin/tune.rs` | Searches for character numbers that even out the matchups. |

Match format: health bars, best of 3 rounds, 60 second rounds, one flat stage.

Actions: `idle`, `walk_forward`, `walk_back`, `crouch`, `jump`, `jump_forward`,
`jump_back`, `block_high`, `block_low`, `light`, `heavy`, `low_kick`,
`overhead`, `throw`, `special`.

## Characters

Every character has the same 15 actions. What differs is the numbers behind
them, and what `special` does.

| Character | Health | Walk speed | In short | `special` |
| --- | --- | --- | --- | --- |
| `brawler` | 100 | 45 | All-rounder. | A lunging strike that knocks down. |
| `duelist` | 90 | 56 | Fast and fragile: the quickest attacks, the shortest reach. | A fast dash strike that knocks down. |
| `grappler` | 120 | 30 | Slow and heavy: hits hardest, and its throw reaches further. | A charging grab that cannot be blocked. Jump it, or hit first. |
| `slinger` | 92 | 40 | Ranged. | Fires a shot across the stage. |

The slinger's shot flies level, so it can be jumped over but not ducked.
Either block stops it for 1 damage. A fighter can have one shot out at a
time, and two shots that meet cancel each other. While a shot is in flight
the snapshot gains a line:

```
opp shot: gap 1840, reaches you in 18f
```

Each fighter's system prompt lists its own moves, and the opponent's moves
too when the two characters differ.

### Matchups

Win rate of the row character against the column character, in percent, over
400 matches per pairing between two copies of the scripted rule bot, with
sides alternated. A draw counts as half.

| | brawler | duelist | grappler | slinger |
| --- | --- | --- | --- | --- |
| **brawler** | 49.5 | 52.2 | 48.0 | 52.2 |
| **duelist** | 47.8 | 52.8 | 49.2 | 50.2 |
| **grappler** | 52.0 | 50.8 | 49.0 | 48.8 |
| **slinger** | 47.8 | 49.8 | 51.2 | 52.9 |

Over 4,000 matches per pairing every cell is between 48.3 and 51.7.

Reproduce the table with `cargo run --release --bin demo -- matchups 400`.
The numbers were found by `cargo run --release --bin tune`, which nudges the
three new characters' health, speed and damage until the bot's results are
even (the brawler is never changed). This says the characters are even **for
this one scripted bot**. It says little about how they compare in the hands
of a trained model, so expect to re-tune once real fighters exist.

## The model runner (`runner/`)

A thin Python layer that puts a language model behind a fighter. It holds no
game logic: the engine's `fight_server` runs the fight and asks, one line at a
time, "here is the state, what do you do?", and the runner answers.

- The action is picked by constrained decoding, so the answer is always one of
  the 15 legal actions.
- A fighter may think first. Every thinking token is charged to the token
  clock. The action itself always costs one token, whatever its name.
- A seed fixes every random choice, so a match can be repeated.

A fighter is a small JSON file (see `runner/fighters/`):

```json
{"name": "thinker", "model": "Qwen/Qwen3-1.7B", "prompt": "Block what you see coming.",
 "think_tokens": 12, "temperature": 0.7}
```

```
cd runner
python -m venv .venv && . .venv/bin/activate && pip install -r requirements.txt
python -m wc_runner.play --p1 fighters/base.json --p2 rule --out replays/first.json
python -m wc_runner.play --p1 fighters/base.json --p2 fighters/thinker.json --seed 2
python -m wc_runner.play --p1 fighters/base.json --p2 rule --c1 slinger --c2 grappler
```

Characters are picked with `--c1` and `--c2`, or by a `"character"` entry in
the fighter file. The default is the brawler.

Each side is a fighter file or a scripted bot (`rule`, `rule:N`, `random`). The
first run downloads the model (about 4 GB for Qwen3 1.7B, Apache 2.0). It uses
a GPU when one is present and falls back to the CPU, where a decision takes
about a second.

### Training a fighter

The unmodified base model does not play: it picks the same action every time,
whatever the prompt says. The skill comes from the adapter.

```
cd engine && cargo run --release --bin dataset -- --matches 40 --out ../runner/data/rule.jsonl
cd ../runner && pip install -r requirements.txt
python -m wc_runner.train --data data/rule.jsonl --out fighters/imitator --steps 300
python -m wc_runner.play --p1 fighters/imitator/fighter.json --p2 fighters/base.json
```

`dataset` and `train` are for the brawler unless told otherwise: pass
`--c1 slinger --c2 brawler` to `dataset` and `--character slinger --opponent
brawler` to `train` to make a fighter for another character.

`dataset` records what the scripted bot read and chose. `train` fits a LoRA
adapter that imitates it and writes `fighters/imitator/` with the adapter
(safetensors, about 40 MB) and a `fighter.json`. Imitating the bot is only a
starting point: better data, such as fights your fighter won, makes a better
fighter.

In a first test on the smaller Qwen3 0.6B, 200 training steps (25 minutes on a
4-core CPU) were enough for the trained fighter to beat its own base model 2-0
in both matches played, and to take 1 match of 3 from the bot it imitates.

### The local ladder

```
cd runner
python -m wc_runner.ladder --fighters fighters --out ladder
python -m unittest discover tests     # bots only: needs Rust, no model, no GPU
```

This ranks every fighter folder in `fighters/` (a folder holding a
`fighter.json`, as `train` writes) together with three built-in bots: `rule`,
`rule:3` and `random`. Leave out `--fighters` for a bots-only ladder, which
needs no model and finishes in under a second.

- Ratings are plain Elo. Everyone starts at 1000, K is 32, and one best-of-3
  match is one game.
- Each entry plays 30 placement matches (`--placement`). The entry with the
  fewest games goes next, against one of the two entries rated closest to it.
  Sides swap on alternate matches.
- The output folder holds `ladder.json` (ratings and every match),
  `replays/` (one log per match) and `leaderboard.html`, which lists the
  standings and links every match to its replay log.
- Running the command again continues the same ladder, so a new fighter can
  join later. `--matches N` plays N more matches after placement is done.
- `--seed` fixes the pairings and every match, so a ladder can be repeated.

When the repository has the replay viewer (`viewer/`), each match also gets a
"watch" link. Those need a web server, because the viewer fetches the log:

```
python3 -m http.server 8000      # from the repository root
# then open http://localhost:8000/runner/ladder/leaderboard.html
```

Thirty games at K 32 is a noisy measurement. `rule:3` beats `random` in about
two matches of three, and a bots-only ladder puts those two in the right order
in roughly 5 runs of 6. `rule` wins almost every match and is always first.

## Try the engine

You need [Rust](https://rustup.rs).

```
cd engine
cargo test                                      # rule and determinism tests
cargo run --release --bin demo                  # one narrated bot fight
cargo run --release --bin demo -- series 400 3  # fast bot vs slower-thinking bot
cargo run --release --bin demo -- rules         # the rules text a model is given
cargo run --release --bin demo -- --c1 slinger --c2 grappler   # pick characters
cargo run --release --bin demo -- rules slinger grappler       # a slinger's prompt against a grappler
cargo run --release --bin demo -- matchups 400  # the matchup table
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

1. Shots drawn in the replay viewer, and a look for each character.
2. Fighters trained for the new characters, and character choice on the ladder.
