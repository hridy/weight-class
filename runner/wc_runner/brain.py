"""A fighter's brain: a base model plus that fighter's prompt.

Two things here matter for fairness and are worth knowing:

- The action is chosen by constrained decoding. Only tokens that continue a
  valid action name can be picked, so the output is always a legal action.
- The token clock charges every thinking token, plus exactly one token for
  the action whatever its name. Otherwise `walk_forward` would cost more
  reaction time than `light` just because it is spelled with more tokens.
"""

import copy
import time
from dataclasses import dataclass

import torch
from transformers import AutoModelForCausalLM, AutoTokenizer

OBS_MARK = "@@OBSERVATION@@"

ACT_FORMAT = "Reply with only the name of one action and nothing else."
THINK_FORMAT = (
    "First write one short line of reasoning. Your action is then chosen on the next line. "
    "Every token of reasoning delays your action, so keep it brief."
)

_models = {}


def pick_device():
    if torch.cuda.is_available():
        return "cuda"
    if getattr(torch.backends, "mps", None) and torch.backends.mps.is_available():
        return "mps"
    return "cpu"


class LoadedModel:
    """A base model in memory. Fighters that use the same base share it."""

    def __init__(self, model_id, device=None):
        self.model_id = model_id
        self.device = device or pick_device()
        dtype = torch.float32 if self.device == "cpu" else torch.float16
        self.tok = AutoTokenizer.from_pretrained(model_id)
        try:
            model = AutoModelForCausalLM.from_pretrained(model_id, dtype=dtype)
        except TypeError:  # older transformers
            model = AutoModelForCausalLM.from_pretrained(model_id, torch_dtype=dtype)
        self.model = model.to(self.device).eval()
        self.end_id = self.tok.eos_token_id

    @classmethod
    def get(cls, model_id, device=None):
        key = (model_id, device)
        if key not in _models:
            _models[key] = cls(model_id, device)
        return _models[key]

    def ids(self, text):
        return self.tok(text, add_special_tokens=False).input_ids

    @torch.no_grad()
    def forward(self, ids, cache=None):
        """Run tokens through the model. Returns (logits for the next token, cache)."""
        x = torch.tensor([ids], device=self.device)
        try:
            out = self.model(x, cache=cache, use_cache=True)
            new_cache = out.cache
        except TypeError:  # older transformers name
            out = self.model(x, past_key_values=cache, use_cache=True)
            new_cache = out.past_key_values
        return out.logits[0, -1].float().cpu(), new_cache


@dataclass
class Choice:
    action: str
    tokens: int
    thinking: str | None
    seconds: float


class Brain:
    def __init__(self, lm, rules, actions, prompt="", think_tokens=0, temperature=0.7, seed=0):
        self.lm = lm
        self.actions = list(actions)
        self.think_tokens = int(think_tokens)
        self.temperature = float(temperature)
        self.rng = torch.Generator().manual_seed(int(seed))

        system = rules.strip() + "\n\n" + (ACT_FORMAT if self.think_tokens == 0 else THINK_FORMAT)
        if prompt.strip():
            system += "\n\n" + prompt.strip()
        self.system = system
        messages = [{"role": "system", "content": system}, {"role": "user", "content": OBS_MARK}]
        rendered = lm.tok.apply_chat_template(
            messages, tokenize=False, add_generation_prompt=True, enable_thinking=False
        )
        prefix, self.suffix = rendered.split(OBS_MARK)

        # Everything before the observation is the same for every decision,
        # so it is run through the model once and reused.
        self.prefix_ids = lm.ids(prefix)
        _, self.prefix_cache = lm.forward(self.prefix_ids)

        # Action names as token sequences, each closed by the end-of-turn
        # token so that `jump` is not a prefix of `jump_forward`.
        self.bare = {a: lm.ids(a) + [lm.end_id] for a in self.actions}
        self.after_label = {a: lm.ids(" " + a) + [lm.end_id] for a in self.actions}

    def _sample(self, logits, allowed=None):
        if allowed is not None:
            mask = torch.full_like(logits, float("-inf"))
            mask[allowed] = 0.0
            logits = logits + mask
        if self.temperature <= 0:
            return int(torch.argmax(logits))
        probs = torch.softmax(logits / self.temperature, dim=-1)
        return int(torch.multinomial(probs, 1, generator=self.rng))

    def _choose_action(self, logits, cache, sequences):
        """Walk the tree of valid action spellings one token at a time."""
        remaining = dict(sequences)
        pos = 0
        while len(remaining) > 1:
            allowed = sorted({seq[pos] for seq in remaining.values()})
            token = self._sample(logits, allowed)
            remaining = {a: seq for a, seq in remaining.items() if seq[pos] == token}
            pos += 1
            if len(remaining) > 1:
                logits, cache = self.lm.forward([token], cache)
        return next(iter(remaining))

    def decide(self, observation):
        start = time.perf_counter()
        lm = self.lm
        cache = copy.deepcopy(self.prefix_cache)
        logits, cache = lm.forward(lm.ids(observation + self.suffix), cache)

        if self.think_tokens == 0:
            action = self._choose_action(logits, cache, self.bare)
            return Choice(action, 1, None, time.perf_counter() - start)

        thought = []
        while len(thought) < self.think_tokens:
            token = self._sample(logits)
            if token == lm.end_id:
                break
            thought.append(token)
            if "\n" in lm.tok.decode(thought):
                break
            logits, cache = lm.forward([token], cache)
        text = lm.tok.decode(thought, skip_special_tokens=True).strip()
        # Rebuild the turn as "<reasoning>\nAction:" and pick the action.
        cache = copy.deepcopy(self.prefix_cache)
        turn = observation + self.suffix + text + "\nAction:"
        logits, cache = lm.forward(lm.ids(turn), cache)
        action = self._choose_action(logits, cache, self.after_label)
        return Choice(action, len(thought) + 1, text or None, time.perf_counter() - start)
