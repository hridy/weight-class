"""Talks to the Rust fight server over its line protocol."""

import json
import subprocess
from pathlib import Path

ENGINE_DIR = Path(__file__).resolve().parents[2] / "engine"
SERVER = ENGINE_DIR / "target" / "release" / "fight_server"


def ensure_server(path=SERVER):
    """Build the fight server if it has not been built yet."""
    path = Path(path)
    if not path.exists():
        print("building the engine (first run only)...")
        subprocess.run(["cargo", "build", "--release", "--bin", "fight_server"], cwd=ENGINE_DIR, check=True)
    return path


class FightServer:
    """One running match. Iterate over `messages()` and call `reply()` once
    for every message of type "observe"."""

    def __init__(self, p1="external", p2="external", seed=1, out=None, options=None, server=None):
        args = [str(ensure_server(server or SERVER)), "--p1", p1, "--p2", p2, "--seed", str(seed)]
        if out:
            args += ["--out", str(out)]
        for flag, value in (options or {}).items():
            if value is not None:
                args += ["--" + flag.replace("_", "-"), str(value)]
        self.proc = subprocess.Popen(args, stdin=subprocess.PIPE, stdout=subprocess.PIPE, text=True, encoding="utf-8")
        self.hello = self._read()
        if self.hello is None or self.hello.get("type") != "hello":
            raise RuntimeError(f"fight server did not start: {self.hello}")

    def _read(self):
        line = self.proc.stdout.readline()
        if not line:
            return None
        message = json.loads(line)
        if message.get("type") == "error":
            raise RuntimeError("fight server: " + message["message"])
        return message

    def messages(self):
        while True:
            message = self._read()
            if message is None:
                return
            yield message
            if message["type"] == "result":
                return

    def reply(self, action, tokens, thinking=None):
        line = json.dumps({"action": action, "tokens": int(tokens), "thinking": thinking})
        self.proc.stdin.write(line + "\n")
        self.proc.stdin.flush()

    def close(self):
        if self.proc.poll() is None:
            self.proc.kill()
        self.proc.wait()

    def __enter__(self):
        return self

    def __exit__(self, *exc):
        self.close()
