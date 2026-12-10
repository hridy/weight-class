"""Run a local ranked ladder.

    python -m wc_runner.ladder --fighters fighters

Every fighter folder in the directory (a folder holding a `fighter.json`, as
written by `wc_runner.train`) joins the ladder, together with the built-in
bots. Each entry plays placement matches against opponents rated close to it.
Ratings are plain Elo: everyone starts at 1000, K is 32, and one best-of-3
match counts as one game.

The output folder holds `ladder.json` (ratings and every match played),
`replays/` (one log per match) and `leaderboard.html`. Running the command
again continues the same ladder, so new fighters can be added at any time.
"""

import argparse
import html
import json
import os
import random
import re
from pathlib import Path

from .engine import FightServer
from .play import load_side

START_RATING = 1000.0
K_FACTOR = 32.0
DEFAULT_BOTS = "rule,rule:3,random"
REPO_DIR = Path(__file__).resolve().parents[2]


# ---------------------------------------------------------------- ratings


def expected_score(rating, opponent_rating):
    """The share of the points Elo expects `rating` to take."""
    return 1.0 / (1.0 + 10.0 ** ((opponent_rating - rating) / 400.0))


def elo_update(rating_a, rating_b, score_a, k=K_FACTOR):
    """New ratings after one game. `score_a` is 1 for a win by A, 0 for a
    loss and 0.5 for a draw."""
    delta = k * (score_a - expected_score(rating_a, rating_b))
    return rating_a + delta, rating_b - delta


# ---------------------------------------------------------------- entries


def find_fighters(directory):
    """Fighter files in `directory`: `NAME/fighter.json` folders, and loose
    `NAME.json` files. Returns {entry id: path}."""
    found = {}
    if not directory:
        return found
    directory = Path(directory)
    if not directory.is_dir():
        raise SystemExit(f"no such fighters directory: {directory}")
    paths = sorted(directory.glob("*/fighter.json")) + sorted(directory.glob("*.json"))
    for path in paths:
        try:
            config = json.loads(path.read_text())
        except (OSError, ValueError) as error:
            print(f"skipping {path}: {error}")
            continue
        if not isinstance(config, dict) or "model" not in config:
            print(f"skipping {path}: not a fighter file")
            continue
        fallback = path.parent.name if path.name == "fighter.json" else path.stem
        name = str(config.get("name") or fallback)
        if name in found or is_bot(name):
            name = fallback
        if name in found or is_bot(name):
            print(f"skipping {path}: the name {name!r} is already taken")
            continue
        found[name] = path
    return found


def is_bot(spec):
    return spec in ("rule", "random") or re.fullmatch(r"rule:\d+", spec) is not None


def new_entry(kind, source):
    return {
        "kind": kind,
        "source": source,
        "rating": START_RATING,
        "games": 0,
        "wins": 0,
        "losses": 0,
        "draws": 0,
    }


# ---------------------------------------------------------------- matches


class Arena:
    """Plays one match between two ladder entries. Models are loaded on first
    use and kept, so a bots-only ladder never imports torch."""

    def __init__(self, device=None, options=None, server=None):
        self.device = device
        self.options = options or {}
        self.server = server

    def play(self, sources, seed, out):
        """`sources` are the two sides, each a bot spec or a fighter file
        path. Returns the fight server's result message."""
        sides = [load_side(source) for source in sources]
        # A fighter file may name its character; bots and the rest play the brawler.
        options = dict(self.options)
        for flag, (_, config) in zip(("c1", "c2"), sides):
            options.setdefault(flag, (config or {}).get("character"))
        with FightServer(sides[0][0], sides[1][0], seed=seed, out=out, options=options, server=self.server) as server:
            brains = [self._brain(config, server.hello, i, seed * 2 + i) for i, (_, config) in enumerate(sides)]
            for message in server.messages():
                if message["type"] == "observe":
                    choice = brains[message["fighter"]].decide(message["text"])
                    server.reply(choice.action, choice.tokens, choice.thinking)
                elif message["type"] == "result":
                    return message
        raise RuntimeError("the fight server stopped before the match ended")

    def _brain(self, config, hello, side, seed):
        if config is None:
            return None
        from .brain import Brain, LoadedModel  # imported late: loading torch is slow

        lm = LoadedModel.get(config["model"], self.device)
        return Brain(
            lm,
            hello["rules"][side],
            hello["actions"],
            prompt=config.get("prompt", ""),
            think_tokens=config.get("think_tokens", 0),
            temperature=config.get("temperature", 0.7),
            seed=seed,
            adapter=config.get("adapter"),
            include_rules=config.get("include_rules", True),
        )


def pick_match(entries, active, rng, placement):
    """Choose the next pairing: the active entry with the fewest games, against
    one of the two active entries rated closest to it."""
    fewest = min(entries[name]["games"] for name in active)
    if placement is not None and fewest >= placement:
        return None
    name = rng.choice([n for n in active if entries[n]["games"] == fewest])
    rating = entries[name]["rating"]
    others = sorted((n for n in active if n != name), key=lambda n: (abs(entries[n]["rating"] - rating), n))
    return name, rng.choice(others[:2])


def safe_name(name):
    return re.sub(r"[^A-Za-z0-9._-]+", "-", name).strip("-") or "fighter"


def run_ladder(state, active, out_dir, arena, placement=30, matches=None, seed=1, log=print):
    """Play matches and update `state` in place. Stops when every active entry
    has played `placement` games, or after `matches` matches if that is set.
    The state file is saved after every match."""
    entries = state["entries"]
    replay_dir = out_dir / "replays"
    replay_dir.mkdir(parents=True, exist_ok=True)
    rng = random.Random(seed * 1_000_003 + len(state["matches"]))
    played = 0
    while matches is None or played < matches:
        pair = pick_match(entries, active, rng, None if matches is not None else placement)
        if pair is None:
            break
        number = len(state["matches"]) + 1
        # Swap sides on alternate matches so that neither entry always starts on the left.
        p1, p2 = pair if number % 2 else pair[::-1]
        match_seed = seed + number
        replay = replay_dir / f"{number:04d}_{safe_name(p1)}_vs_{safe_name(p2)}.json"
        result = arena.play([entries[p1]["source"], entries[p2]["source"]], match_seed, replay)

        winner = result["winner"]
        score = 0.5 if winner is None else 1.0 - winner
        before = [entries[p1]["rating"], entries[p2]["rating"]]
        after = list(elo_update(before[0], before[1], score, state["k"]))
        for side, name in enumerate((p1, p2)):
            entry = entries[name]
            entry["rating"] = after[side]
            entry["games"] += 1
            entry["draws" if winner is None else "wins" if winner == side else "losses"] += 1
        state["matches"].append(
            {
                "number": number,
                "seed": match_seed,
                "p1": p1,
                "p2": p2,
                "winner": winner,
                "rounds": result["wins"],
                "frames": result["total_frames"],
                "hash": result.get("final_hash"),
                "before": before,
                "after": after,
                "replay": replay.relative_to(out_dir).as_posix(),
            }
        )
        save_state(state, out_dir)
        played += 1
        outcome = "draw" if winner is None else f"{(p1, p2)[winner]} wins"
        log(
            f"match {number}: {p1} ({before[0]:.0f}) vs {p2} ({before[1]:.0f})  "
            f"{result['wins'][0]}-{result['wins'][1]}  {outcome}  "
            f"-> {after[0]:.0f} / {after[1]:.0f}"
        )
    return played


# ---------------------------------------------------------------- storage


def load_state(out_dir):
    path = out_dir / "ladder.json"
    if path.exists():
        return json.loads(path.read_text())
    return {"version": 1, "start_rating": START_RATING, "k": K_FACTOR, "entries": {}, "matches": []}


def save_state(state, out_dir):
    path = out_dir / "ladder.json"
    temporary = path.with_suffix(".json.tmp")
    temporary.write_text(json.dumps(state, indent=1) + "\n")
    os.replace(temporary, path)


def standings(state):
    """Entries from best to worst, as (name, entry) pairs."""
    return sorted(state["entries"].items(), key=lambda item: (-item[1]["rating"], item[0]))


# ---------------------------------------------------------------- the page

PAGE = """<!doctype html>
<html lang="en">
<head>
<meta charset="utf-8">
<meta name="viewport" content="width=device-width, initial-scale=1">
<title>Weight Class ladder</title>
<style>
  :root { color-scheme: light dark; --line: #8884; --dim: #888; --win: #2a9d4b; --loss: #d0453a; }
  body { font: 15px/1.45 system-ui, sans-serif; max-width: 980px; margin: 2rem auto; padding: 0 1rem; }
  h1 { margin-bottom: 0.2rem; }
  p.note { color: var(--dim); margin-top: 0; }
  table { border-collapse: collapse; width: 100%; margin: 0.6rem 0 2.2rem; font-variant-numeric: tabular-nums; }
  th, td { text-align: left; padding: 0.35rem 0.6rem; border-bottom: 1px solid var(--line); white-space: nowrap; }
  th { font-size: 0.8rem; text-transform: uppercase; letter-spacing: 0.04em; color: var(--dim); }
  td.num, th.num { text-align: right; }
  .tag { font-size: 0.75rem; color: var(--dim); border: 1px solid var(--line); border-radius: 4px; padding: 0 0.3rem; margin-left: 0.4rem; }
  .win { color: var(--win); font-weight: 600; }
  .up { color: var(--win); } .down { color: var(--loss); }
  .scroll { overflow-x: auto; }
</style>
</head>
<body>
<h1>Weight Class ladder</h1>
<p class="note">__SUMMARY__</p>
<h2>Standings</h2>
<div class="scroll"><table>
<tr><th class="num">#</th><th>Fighter</th><th class="num">Rating</th><th class="num">Games</th><th class="num">Won</th><th class="num">Lost</th><th class="num">Drawn</th></tr>
__STANDINGS__
</table></div>
<h2>Matches</h2>
<div class="scroll"><table>
<tr><th class="num">#</th><th>Left</th><th>Right</th><th>Rounds</th><th class="num">Length</th><th>Rating change</th><th>Replay</th></tr>
__MATCHES__
</table></div>
</body>
</html>
"""


def viewer_link(out_dir, viewer_dir, replay):
    """A link that opens `replay` in the browser viewer, or None when there
    is no viewer. Both paths are relative, so the link works when one web
    server serves a folder that contains the ladder and the viewer."""
    if viewer_dir is None or not (viewer_dir / "index.html").exists():
        return None
    to_viewer = Path(os.path.relpath(viewer_dir, out_dir)).as_posix()
    to_replay = Path(os.path.relpath(out_dir / replay, viewer_dir)).as_posix()
    return f"{to_viewer}/index.html?log={to_replay}"


def render_page(state, out_dir, viewer_dir=None, placement=30):
    esc = html.escape
    rows = []
    for rank, (name, entry) in enumerate(standings(state), 1):
        tags = ""
        if entry["kind"] == "bot":
            tags += '<span class="tag">bot</span>'
        if entry["games"] < placement:
            tags += '<span class="tag">placing</span>'
        rows.append(
            f'<tr><td class="num">{rank}</td><td>{esc(name)}{tags}</td>'
            f'<td class="num">{entry["rating"]:.0f}</td><td class="num">{entry["games"]}</td>'
            f'<td class="num">{entry["wins"]}</td><td class="num">{entry["losses"]}</td>'
            f'<td class="num">{entry["draws"]}</td></tr>'
        )

    def change(before, after):
        delta = after - before
        return f'<span class="{"up" if delta >= 0 else "down"}">{delta:+.0f}</span>'

    match_rows = []
    for match in reversed(state["matches"]):
        names = []
        for side in (0, 1):
            name = esc(match["p1" if side == 0 else "p2"])
            names.append(f'<span class="win">{name}</span>' if match["winner"] == side else name)
        links = [f'<a href="{esc(match["replay"])}">log</a>']
        watch = viewer_link(out_dir, viewer_dir, match["replay"])
        if watch:
            links.insert(0, f'<a href="{esc(watch)}">watch</a>')
        match_rows.append(
            f'<tr><td class="num">{match["number"]}</td><td>{names[0]}</td><td>{names[1]}</td>'
            f'<td>{match["rounds"][0]}-{match["rounds"][1]}{" draw" if match["winner"] is None else ""}</td>'
            f'<td class="num">{match["frames"] / 60:.0f}s</td>'
            f'<td>{change(match["before"][0], match["after"][0])} / {change(match["before"][1], match["after"][1])}</td>'
            f'<td>{" · ".join(links)}</td></tr>'
        )

    summary = (
        f'{len(state["entries"])} fighters, {len(state["matches"])} matches. '
        f'Elo from {state["start_rating"]:.0f}, K {state["k"]:.0f}, one best-of-3 match is one game. '
        f"A fighter is placing until it has played {placement} games."
    )
    page = PAGE.replace("__SUMMARY__", esc(summary))
    page = page.replace("__STANDINGS__", "\n".join(rows))
    page = page.replace("__MATCHES__", "\n".join(match_rows))
    path = out_dir / "leaderboard.html"
    path.write_text(page, encoding="utf-8")
    return path


# ---------------------------------------------------------------- command


def main(argv=None):
    ap = argparse.ArgumentParser(description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter)
    ap.add_argument("--fighters", help="directory of fighter folders (each holding a fighter.json)")
    ap.add_argument("--bots", default=DEFAULT_BOTS, help=f"built-in bots to include, comma separated (default: {DEFAULT_BOTS}; pass '' for none)")
    ap.add_argument("--out", default="ladder", help="folder for ladder.json, replays/ and leaderboard.html (default: ladder)")
    ap.add_argument("--placement", type=int, default=30, help="games each entry plays before it stops (default: 30)")
    ap.add_argument("--matches", type=int, help="play exactly this many matches now, whatever the placement counts")
    ap.add_argument("--seed", type=int, default=1, help="fixes the pairings and every match")
    ap.add_argument("--viewer", help="path to the replay viewer folder, for 'watch' links (default: viewer/ in this repository, if present)")
    ap.add_argument("--device", help="cuda, mps or cpu (default: best available)")
    ap.add_argument("--round-seconds", type=int)
    ap.add_argument("--rounds-to-win", type=int)
    ap.add_argument("--base-latency", type=int, help="frames every decision costs")
    ap.add_argument("--frames-per-token", type=int)
    args = ap.parse_args(argv)

    out_dir = Path(args.out).resolve()
    out_dir.mkdir(parents=True, exist_ok=True)
    viewer_dir = Path(args.viewer).resolve() if args.viewer else REPO_DIR / "viewer"
    state = load_state(out_dir)

    sources = {}
    for bot in filter(None, (b.strip() for b in args.bots.split(","))):
        if not is_bot(bot):
            raise SystemExit(f"unknown bot: {bot} (use rule, rule:N or random)")
        sources[bot] = ("bot", bot)
    for name, path in find_fighters(args.fighters).items():
        sources[name] = ("model", str(path.resolve()))
    if len(sources) < 2:
        raise SystemExit("a ladder needs at least two entries")

    for name, (kind, source) in sources.items():
        entry = state["entries"].setdefault(name, new_entry(kind, source))
        entry["kind"], entry["source"] = kind, source
    active = sorted(sources)

    options = {
        "round_seconds": args.round_seconds,
        "rounds_to_win": args.rounds_to_win,
        "base_latency": args.base_latency,
        "frames_per_token": args.frames_per_token,
    }
    arena = Arena(device=args.device, options=options)
    try:
        played = run_ladder(state, active, out_dir, arena, args.placement, args.matches, args.seed)
    finally:
        save_state(state, out_dir)
        page = render_page(state, out_dir, viewer_dir, args.placement)

    print()
    print(f"{played} matches played, {len(state['matches'])} in total")
    for rank, (name, entry) in enumerate(standings(state), 1):
        print(f"{rank:>3}  {name:<24} {entry['rating']:>6.0f}   {entry['wins']}-{entry['losses']}-{entry['draws']}")
    print(f"leaderboard: {page}")
    return state


if __name__ == "__main__":
    main()
