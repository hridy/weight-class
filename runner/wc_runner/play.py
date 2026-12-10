"""Play one match.

    python -m wc_runner.play --p1 fighters/base.json --p2 rule --out replays/first.json

Each side is either a fighter file (a model plus a prompt) or a built-in
scripted bot: `rule`, `rule:N` (N tokens per decision) or `random`.

Characters: brawler, duelist, grappler, slinger. A fighter file may name its
character ("character": "slinger"); `--c1` and `--c2` override that. The
default is the brawler.
"""

import argparse
import json
import time
from collections import Counter
from pathlib import Path

from .engine import FightServer


def load_side(spec):
    """Returns (server_spec, fighter_config_or_None)."""
    if spec == "random" or spec == "rule" or spec.startswith("rule:"):
        return spec, None
    config = json.loads(Path(spec).read_text())
    config.setdefault("name", Path(spec).stem)
    if config.get("adapter"):
        # Adapter paths are relative to the fighter file.
        config["adapter"] = str((Path(spec).parent / config["adapter"]).resolve())
    return "external", config


def main(argv=None):
    ap = argparse.ArgumentParser(description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter)
    ap.add_argument("--p1", required=True, help="fighter file, or rule / rule:N / random")
    ap.add_argument("--p2", required=True, help="fighter file, or rule / rule:N / random")
    ap.add_argument("--c1", help="fighter 0's character (default: the fighter file's, else brawler)")
    ap.add_argument("--c2", help="fighter 1's character")
    ap.add_argument("--seed", type=int, default=1, help="fixes every random choice in the match")
    ap.add_argument("--out", help="where to write the replay log (JSON)")
    ap.add_argument("--device", help="cuda, mps or cpu (default: best available)")
    ap.add_argument("--round-seconds", type=int)
    ap.add_argument("--rounds-to-win", type=int)
    ap.add_argument("--base-latency", type=int, help="frames every decision costs")
    ap.add_argument("--frames-per-token", type=int)
    ap.add_argument("--quiet", action="store_true", help="do not print hits as they happen")
    args = ap.parse_args(argv)

    sides = [load_side(args.p1), load_side(args.p2)]
    if args.out:
        Path(args.out).parent.mkdir(parents=True, exist_ok=True)
    options = {
        "round_seconds": args.round_seconds,
        "rounds_to_win": args.rounds_to_win,
        "base_latency": args.base_latency,
        "frames_per_token": args.frames_per_token,
        "c1": args.c1 or (sides[0][1] or {}).get("character"),
        "c2": args.c2 or (sides[1][1] or {}).get("character"),
    }

    with FightServer(sides[0][0], sides[1][0], seed=args.seed, out=args.out, options=options) as server:
        brains = [None, None]
        for i, (_, config) in enumerate(sides):
            if config is None:
                continue
            from .brain import Brain, LoadedModel  # imported late: loading torch is slow

            print(f"loading fighter {i}: {config['name']} ({config['model']})")
            lm = LoadedModel.get(config["model"], args.device)
            brains[i] = Brain(
                lm,
                server.hello["rules"][i],
                server.hello["actions"],
                prompt=config.get("prompt", ""),
                think_tokens=config.get("think_tokens", 0),
                temperature=config.get("temperature", 0.7),
                seed=args.seed * 2 + i,
                adapter=config.get("adapter"),
                include_rules=config.get("include_rules", True),
            )

        stats = [{"decisions": 0, "tokens": 0, "seconds": 0.0, "actions": Counter()} for _ in range(2)]
        started = time.perf_counter()
        result = None
        for message in server.messages():
            kind = message["type"]
            if kind == "observe":
                i = message["fighter"]
                choice = brains[i].decide(message["text"])
                server.reply(choice.action, choice.tokens, choice.thinking)
                s = stats[i]
                s["decisions"] += 1
                s["tokens"] += choice.tokens
                s["seconds"] += choice.seconds
                s["actions"][choice.action] += 1
            elif kind == "event" and not args.quiet:
                print(f"  f{message['frame']:>5}  {message['text']}", flush=True)
            elif kind == "result":
                result = message

    wall = time.perf_counter() - started
    names = [c["name"] if c else spec for spec, c in sides]
    characters = server.hello["characters"]
    print(f"fighter 0 played the {characters[0]}, fighter 1 the {characters[1]}")
    winner = result["winner"]
    print()
    print("draw" if winner is None else f"winner: fighter {winner} ({names[winner]})")
    print(f"rounds {result['wins'][0]}-{result['wins'][1]}, {result['total_frames'] / 60:.1f}s of game time, {wall:.0f}s to compute")
    for i, s in enumerate(stats):
        if not s["decisions"]:
            continue
        top = ", ".join(f"{a} {n}" for a, n in s["actions"].most_common(6))
        print(
            f"fighter {i} ({names[i]}): {s['decisions']} decisions, "
            f"{s['tokens'] / s['decisions']:.1f} tokens each, "
            f"{1000 * s['seconds'] / s['decisions']:.0f} ms each | {top}"
        )
    if args.out:
        meta = {
            "seed": args.seed,
            "characters": characters,
            "fighters": [c if c else {"name": spec, "bot": spec} for spec, c in sides],
            "result": result,
        }
        Path(str(args.out) + ".meta.json").write_text(json.dumps(meta, indent=2))
        print(f"replay written to {args.out}")
    return result


if __name__ == "__main__":
    main()
