"""Train a LoRA adapter that imitates recorded decisions.

    python -m wc_runner.train --data data/rule.jsonl --out fighters/imitator

Each line of the data file is {"obs": ..., "action": ...} (the engine's
`dataset` binary writes these from scripted-bot fights). The adapter learns
to answer an observation with that action. The result is a folder holding
the adapter (safetensors) and a `fighter.json` that the runner can play.

By default the rules text is left out of the prompt: a trained fighter
learns the rules from examples, and a short prompt makes both training and
play much faster.
"""

import argparse
import json
import random
import time
from pathlib import Path

import torch

from .brain import pick_device, prompt_parts, system_text
from .engine import FightServer


def main(argv=None):
    ap = argparse.ArgumentParser(description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter)
    ap.add_argument("--data", required=True)
    ap.add_argument("--out", required=True, help="folder for the adapter and its fighter.json")
    ap.add_argument("--model", default="Qwen/Qwen3-1.7B")
    ap.add_argument("--steps", type=int, default=300)
    ap.add_argument("--batch", type=int, default=8)
    ap.add_argument("--lr", type=float, default=2e-4)
    ap.add_argument("--rank", type=int, default=16)
    ap.add_argument("--prompt", default="", help="the fighter's own system prompt")
    ap.add_argument("--include-rules", action="store_true", help="keep the full rules text in the prompt")
    ap.add_argument("--character", default="brawler", help="the character the data was recorded for")
    ap.add_argument("--opponent", help="the opponent's character, for the rules text (default: the same)")
    ap.add_argument("--seed", type=int, default=0)
    ap.add_argument("--device")
    args = ap.parse_args(argv)

    from peft import LoraConfig, get_peft_model
    from transformers import AutoModelForCausalLM, AutoTokenizer

    random.seed(args.seed)
    torch.manual_seed(args.seed)
    device = args.device or pick_device()

    matchup = {"c1": args.character, "c2": args.opponent or args.character}
    with FightServer("rule", "rule", options=matchup) as server:
        rules = server.hello["rules"][0]

    examples = [json.loads(line) for line in Path(args.data).read_text().splitlines() if line.strip()]
    random.shuffle(examples)
    print(f"{len(examples)} examples, training on {device}")

    tok = AutoTokenizer.from_pretrained(args.model)
    dtype = torch.float32 if device in ("cpu", "mps") else torch.bfloat16
    model = AutoModelForCausalLM.from_pretrained(args.model, dtype=dtype).to(device)
    config = LoraConfig(
        r=args.rank,
        lora_alpha=2 * args.rank,
        lora_dropout=0.0,
        target_modules=["q_proj", "k_proj", "v_proj", "o_proj", "gate_proj", "up_proj", "down_proj"],
        task_type="CAUSAL_LM",
    )
    model = get_peft_model(model, config)
    model.print_trainable_parameters()

    system = system_text(rules, args.prompt, 0, args.include_rules)
    prefix, suffix = prompt_parts(tok, system)
    prefix_ids = tok(prefix, add_special_tokens=False).input_ids
    end_id = tok.eos_token_id
    pad_id = tok.pad_token_id if tok.pad_token_id is not None else end_id

    def encode(example):
        context = prefix_ids + tok(example["obs"] + suffix, add_special_tokens=False).input_ids
        answer = tok(example["action"], add_special_tokens=False).input_ids + [end_id]
        # Only the action is learned; the prompt is masked out of the loss.
        return context + answer, [-100] * len(context) + answer

    def batch_at(step):
        rows = [encode(examples[(step * args.batch + k) % len(examples)]) for k in range(args.batch)]
        width = max(len(ids) for ids, _ in rows)
        ids = torch.full((len(rows), width), pad_id)
        labels = torch.full((len(rows), width), -100)
        mask = torch.zeros((len(rows), width), dtype=torch.long)
        for r, (row_ids, row_labels) in enumerate(rows):
            ids[r, : len(row_ids)] = torch.tensor(row_ids)
            labels[r, : len(row_labels)] = torch.tensor(row_labels)
            mask[r, : len(row_ids)] = 1
        return ids.to(device), mask.to(device), labels.to(device)

    optimizer = torch.optim.AdamW([p for p in model.parameters() if p.requires_grad], lr=args.lr)
    model.train()
    started = time.perf_counter()
    running = None
    for step in range(args.steps):
        ids, mask, labels = batch_at(step)
        lr = args.lr * min(1.0, (step + 1) / 10) * max(0.1, 1 - step / args.steps)
        for group in optimizer.param_groups:
            group["lr"] = lr
        loss = model(input_ids=ids, attention_mask=mask, labels=labels).loss
        loss.backward()
        torch.nn.utils.clip_grad_norm_(model.parameters(), 1.0)
        optimizer.step()
        optimizer.zero_grad()
        running = loss.item() if running is None else 0.9 * running + 0.1 * loss.item()
        if step % 10 == 0 or step == args.steps - 1:
            elapsed = time.perf_counter() - started
            print(f"step {step:>4}/{args.steps}  loss {running:.3f}  {elapsed:.0f}s", flush=True)

    out = Path(args.out)
    out.mkdir(parents=True, exist_ok=True)
    model.save_pretrained(out / "adapter")
    fighter = {
        "name": out.name,
        "model": args.model,
        "character": args.character,
        "adapter": "adapter",
        "prompt": args.prompt,
        "include_rules": args.include_rules,
        "think_tokens": 0,
        "temperature": 0.7,
    }
    (out / "fighter.json").write_text(json.dumps(fighter, indent=2) + "\n")
    print(f"saved {out / 'adapter'} and {out / 'fighter.json'}")


if __name__ == "__main__":
    main()
