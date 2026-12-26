#!/usr/bin/env python3
"""Records what the real bspwm does, for crates/core/tests/golden.rs.

Each run has its own Xvfb display, chosen by Xvfb because it is free, and its own
bspwm socket, so it cannot touch the session it is started from. Runs go in
parallel. Needs Xvfb, bspwm, bspc and xterm. Usage: dev/record-golden.py OUTPUT
"""
import json, os, random, subprocess, sys, tempfile, time
from concurrent.futures import ThreadPoolExecutor

RUNS, STEPS, MOST_WINDOWS = 8, 100, 9


def wait_for(what, check):
    for _ in range(1000):
        found = check()
        if found:
            return found
        time.sleep(0.01)
    raise RuntimeError(f"timed out waiting for {what}")


def rect(r):
    return [r["x"], r["y"], r["width"], r["height"]]


def leaves(n):
    if n is None:
        return []
    return [n["id"]] if n["client"] else leaves(n["firstChild"]) + leaves(n["secondChild"])


class Session:
    def __init__(self, work):
        self.work = work
        self.processes = []
        self.windows = {}  # Live X window id to (number, process).
        self.opened = 0

    def run(self, *args, **options):
        process = subprocess.Popen(args, **options)
        self.processes.append(process)
        return process

    def start(self):
        read, write = os.pipe()
        self.run(
            "Xvfb", "-displayfd", str(write), "-screen", "0", "1280x1024x24",
            pass_fds=[write], stderr=subprocess.DEVNULL)
        os.close(write)
        with os.fdopen(read) as f:
            number = f.readline().strip()
        if not number:
            raise RuntimeError("Xvfb did not start")
        socket = os.path.join(self.work, "socket")
        self.env = {**os.environ, "DISPLAY": f":{number}", "BSPWM_SOCKET": socket}
        config = os.path.join(self.work, "bspwmrc")
        with open(config, "w") as f:
            f.write("#!/bin/sh\n")
        os.chmod(config, 0o755)
        self.run("bspwm", "-c", config, env=self.env)
        wait_for("bspwm", lambda: self.bspc("query", "-M")[0])
        # The pointer must not choose the focus. That is the default, and bspc
        # fails when asked to set a value that is already set.
        assert self.bspc("config", "focus_follows_pointer")[1].strip() == "false"

    def bspc(self, *args):
        r = subprocess.run(["bspc", *args], env=self.env, capture_output=True, text=True)
        return r.returncode == 0, r.stdout

    def desktop(self):
        return json.loads(self.bspc("query", "-T", "-d")[1])

    def open(self):
        before = set(self.windows)
        process = self.run("xterm", env=self.env, stderr=subprocess.DEVNULL)
        new = wait_for("a window", lambda: set(leaves(self.desktop()["root"])) - before)
        self.windows[new.pop()] = (self.opened, process)
        self.opened += 1

    def close(self, node):
        """Ends the process. bspwm can miss the event for a while after `node -k`."""
        number, process = self.windows.pop(node)
        process.terminate()
        process.wait()
        wait_for("a window to close", lambda: node not in leaves(self.desktop()["root"]))
        return number

    def tidy(self, n):
        if n is None:
            return None
        cell = rect(n["rectangle"])
        if n["client"]:
            return {"window": self.windows[n["id"]][0], "cell": cell,
                    "tiled": rect(n["client"]["tiledRectangle"])}
        return {"axis": n["splitType"], "ratio": n["splitRatio"], "cell": cell,
                "first": self.tidy(n["firstChild"]), "second": self.tidy(n["secondChild"])}

    def step(self, rng):
        count = len(self.windows)
        op = rng.choices(["open", "close", "focus", "swap", "split_ratio", "window_gap",
                          "border_width"], [6, 3, 8, 4, 3, 1, 1])[0]
        if count == 0 and op == "close":
            op = "open"
        if count == MOST_WINDOWS and op == "open":
            op = "close"
        entry = {"op": op}
        if op == "open":
            self.open()
        elif op == "close":
            entry["arg"] = self.close(rng.choice(sorted(self.windows)))
        else:
            entry["arg"] = {
                "split_ratio": lambda: round(rng.uniform(0.02, 0.98), 3),
                "window_gap": lambda: rng.choice([-1, 0, 6, 10, 40]),
                "border_width": lambda: rng.choice([0, 1, 5, 30]),
            }.get(op, lambda: rng.choice(["west", "south", "north", "east"]))()
            command = {"focus": ["node", "-f"], "swap": ["node", "-s"]}.get(op, ["config", op])
            entry["ok"] = self.bspc(*command, str(entry["arg"]))[0]
        d = self.desktop()
        focused = self.windows.get(d["focusedNodeId"])
        entry["focused"] = focused[0] if focused else None
        entry["root"] = self.tidy(d["root"])
        return entry

    def stop(self):
        for process in reversed(self.processes):
            process.terminate()
            process.wait()


def record(seed):
    with tempfile.TemporaryDirectory() as work:
        session = Session(work)
        try:
            session.start()
            monitor = json.loads(session.bspc("query", "-T", "-m")[1])
            rng = random.Random(seed)
            return rect(monitor["rectangle"]), [session.step(rng) for _ in range(STEPS)]
        finally:
            session.stop()


with ThreadPoolExecutor(RUNS) as pool:
    results = list(pool.map(record, range(RUNS)))
with open(sys.argv[1], "w") as f:
    json.dump({"area": results[0][0], "runs": [r for _, r in results]}, f, separators=(",", ":"))
    f.write("\n")
print(f"recorded {RUNS * STEPS} steps")
