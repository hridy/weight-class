# Replay viewer

A browser page that plays back a Weight Class match log.

The page does not trust the log's story of the fight. It takes only the
recorded inputs, runs them through the real engine (compiled to WebAssembly)
and draws what the engine says happened. When the replay finishes it compares
the engine's state hash with `final_hash` in the log, so you can see at a
glance whether the browser reproduced the match exactly.

## Build and open

You need [Rust](https://rustup.rs) and Python 3 (only to serve the folder).

```
cd viewer
./build.sh                      # compiles the engine to engine.wasm
python3 -m http.server 8000     # any static file server works
```

Open <http://localhost:8000> and press **Play the sample**, or drop your own
log onto the page. The page has to be served over HTTP: browsers will not load
its scripts or the engine from a `file://` address.

To open a log by address, add `?log=`, for example
`http://localhost:8000/?log=sample/sample.json`.

## What you see

- The two fighters, drawn in code as jointed figures (`rig.js`). Each engine
  state has its own pose, and during an attack the striking hand or foot
  lands on the far edge of the engine's hit area, so what you see reaching is
  what the engine tests. The text above each fighter names its state and the
  frames left in it.
- Shots from a ranged character, as a bolt in the owner's colour.
- A look for each character, set in `STYLES` in `rig.js`: the brawler has a
  headband, the duelist is thin with a topknot and scarf, the grappler is
  broad with a mask and shoulder pads, and the slinger wears a brimmed hat
  and a poncho.
- Hit areas, when the toggle is on: a dashed box is an attack starting up, a
  solid box is an attack that can hit right now, and a dotted box is
  recovery.
- The "Fighters" menu switches the look: "Drawn" (the default), "Pixel
  sprites" when a skin exists for the character, or plain "Boxes", which
  show the engine's body rectangle exactly.
- Health bars, round wins, the round timer, and a banner between rounds.
- A timeline of the whole match. Fighter 1's hits point up and fighter 2's
  point down, blocked hits are short, and dots on the edges mark decisions
  that came with thinking text. Click or drag it to scrub.
- A panel for each fighter listing its decisions, newest first: the action,
  the tokens it cost, the frame it looked on and the frame it landed on, and
  the thinking text if there was any. A decision shows as "still deciding"
  between those two frames.

Sprite skins are described in [skins/README.md](skins/README.md).

Keys: Space plays and pauses, the left and right arrows step one frame (ten
with Shift), Home and End jump to the start and finish.

## Getting a log

A log is the JSON written by `MatchLog::to_json` in `engine/src/replay.rs`.

```
cd engine
cargo run --release --bin demo -- replay out.json      # bots, no thinking text
```

`sample/sample.json` was made by `wasm/examples/sample.rs`. Its two bots
sometimes write a line of reasoning and pay for it on the token clock, so the
thinking panels have something to show. That text is scripted; no model was
involved. To regenerate it:

```
cd viewer/wasm
cargo run --release --example sample -- ../sample/sample.json 1
```

## Check a log without a browser

```
cd viewer
node verify.mjs sample/sample.json
```

This runs the same WebAssembly engine and the same replay code as the page,
prints both hashes, and exits with an error if they differ.

## Files

| File | What it holds |
| --- | --- |
| `wasm/` | A small Rust crate that wraps the engine for the browser. It has no dependencies besides the engine and does not use wasm-bindgen. |
| `replay.js` | Loads the engine and re-simulates a log, keeping the state after every frame. |
| `viewer.js` | Drawing, playback controls and the decision panels. |
| `rig.js` | The jointed figures: poses for every state and the code that draws them. |
| `skins.js`, `skins/` | Optional pixel sprite skins. |
| `verify.mjs` | The command-line hash check. |
| `index.html`, `style.css` | The page. |

The engine crate itself is unchanged: `wasm/` depends on it by path, so the
engine stays dependency-free.

If the engine adds a character or changes its rules, run `./build.sh` again.
A log from a different engine version will show a hash mismatch.
