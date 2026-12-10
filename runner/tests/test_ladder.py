"""Ladder tests. They use the scripted bots only, so they need the Rust
engine but no model and no GPU.

    cd runner && python -m unittest discover tests
"""

import json
import tempfile
import unittest
from pathlib import Path

from wc_runner import ladder


def bots_only(directory, seed, bots=("rule", "rule:3", "random"), placement=30):
    state = ladder.load_state(directory)
    for bot in bots:
        state["entries"][bot] = ladder.new_entry("bot", bot)
    ladder.run_ladder(state, sorted(bots), directory, ladder.Arena(), placement, None, seed, log=lambda *_: None)
    return state


class EloTest(unittest.TestCase):
    def test_even_match(self):
        a, b = ladder.elo_update(1000, 1000, 1.0)
        self.assertAlmostEqual(a, 1016)
        self.assertAlmostEqual(b, 984)

    def test_draw_between_equals_changes_nothing(self):
        self.assertEqual(ladder.elo_update(1000, 1000, 0.5), (1000, 1000))

    def test_upset_moves_more_and_points_are_conserved(self):
        a, b = ladder.elo_update(1000, 1400, 1.0)
        self.assertAlmostEqual(a - 1000, 32 * (1 - 1 / 11))
        self.assertAlmostEqual(a + b, 2400)


class LadderTest(unittest.TestCase):
    def test_bots_are_ordered(self):
        # rule beats the others almost every time, so it must always be first.
        # rule:3 beats random about two matches in three, which 30 games at
        # K 32 gets right most of the time but not always.
        runs = 12
        correct = 0
        for seed in range(1, runs + 1):
            with tempfile.TemporaryDirectory() as tmp:
                entries = bots_only(Path(tmp), seed)["entries"]
            self.assertGreater(entries["rule"]["rating"], entries["rule:3"]["rating"])
            self.assertGreater(entries["rule"]["rating"], entries["random"]["rating"])
            correct += entries["rule:3"]["rating"] > entries["random"]["rating"]
        self.assertGreater(correct, runs / 2)

    def test_files_and_resume(self):
        with tempfile.TemporaryDirectory() as tmp:
            out = Path(tmp)
            state = bots_only(out, seed=1, placement=4)
            page = ladder.render_page(state, out, None, 4).read_text()
            saved = json.loads((out / "ladder.json").read_text())
            self.assertEqual(saved, state)
            self.assertTrue(all(entry["games"] >= 4 for entry in state["entries"].values()))
            self.assertAlmostEqual(sum(e["rating"] for e in state["entries"].values()), 3000)
            for match in state["matches"]:
                self.assertTrue((out / match["replay"]).exists())
                self.assertIn(f'href="{match["replay"]}"', page)
            # A second run has nothing left to play.
            before = len(state["matches"])
            self.assertEqual(ladder.run_ladder(state, sorted(state["entries"]), out, ladder.Arena(), 4, log=lambda *_: None), 0)
            self.assertEqual(len(state["matches"]), before)

    def test_same_seed_gives_same_ladder(self):
        with tempfile.TemporaryDirectory() as a, tempfile.TemporaryDirectory() as b:
            self.assertEqual(bots_only(Path(a), 7, placement=6), bots_only(Path(b), 7, placement=6))

    def test_finds_fighter_folders(self):
        with tempfile.TemporaryDirectory() as tmp:
            root = Path(tmp)
            (root / "ace").mkdir()
            (root / "ace" / "fighter.json").write_text('{"name": "ace", "model": "m"}')
            (root / "loose.json").write_text('{"model": "m"}')
            (root / "notes.json").write_text('{"hello": 1}')
            self.assertEqual(sorted(ladder.find_fighters(root)), ["ace", "loose"])


if __name__ == "__main__":
    unittest.main()
