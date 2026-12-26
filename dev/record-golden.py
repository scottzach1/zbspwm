#!/usr/bin/env python3
"""Records what the real bspwm does, for crates/core/tests/golden.rs.

Each run has its own Xvfb display, chosen by Xvfb because it is free, and its own
bspwm socket, so it cannot touch the session it is started from. Runs go in
parallel. Needs Xvfb, bspwm, bspc and xterm. Usage: dev/record-golden.py OUTPUT
"""
import json, os, random, subprocess, sys, tempfile, time
from concurrent.futures import ThreadPoolExecutor

RUNS, STEPS, MOST_WINDOWS = 12, 150, 9
DIRECTIONS = ["west", "south", "north", "east"]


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


def selector(rng):
    """A random node selector, with a reference and modifiers now and then."""
    text = rng.choice(DIRECTIONS + [
        "next", "prev", "older", "newer", "last", "newest", "biggest", "smallest", "any",
        "first_ancestor", "focused", "@/", "@", "@parent", "@brother", "@first", "@second",
        "@parent/parent", "@/1", "@/2/1", "@/first/brother", "@parent/second", "@west", "@/2/north"])
    if rng.random() < 0.1:
        # Windows have a direction in bspwm too, although nothing uses it. The
        # first modifier of a name counts, so this never matches a window.
        text += ".!leaf." + rng.choice(["vertical", "horizontal", "!vertical"])
    for _ in range(rng.choice([0, 0, 0, 1, 1, 2])):
        text += "." + rng.choice(["", "", "!"]) + rng.choice([
            "window", "leaf", "marked", "private", "locked", "automatic", "local", "tiled",
            "focused", "active", "descendant_of", "ancestor_of", "same_class", "floating", "normal"])
    return f"{selector(rng)}#{text}" if rng.random() < 0.1 else text


def action(rng):
    """One random `bspc node` action."""
    pick = rng.choice
    return pick([
        lambda: ["-f", selector(rng)],
        lambda: ["-f"],
        lambda: ["-s", selector(rng)],
        lambda: ["-n", selector(rng)],
        lambda: ["-p", pick(["", "", "~"]) + pick(DIRECTIONS)],
        lambda: ["-p", "cancel"],
        lambda: ["-o", str(round(rng.uniform(0.02, 0.98), 2))],
        lambda: ["-z", pick(["left", "right", "top", "bottom", "top_left", "bottom_right"]),
                 str(pick([-150, -20, 0, 20, 90])), str(pick([-150, -20, 0, 20, 90]))],
        lambda: ["-y", pick(["horizontal", "vertical", "next"])],
        lambda: ["-r", pick(["0.3", "0.71", "+0.1", "-0.1", "+30", "-45"])],
        lambda: ["-F", pick(["horizontal", "vertical"])],
        lambda: ["-R", pick(["90", "-90", "180", "270"])],
        lambda: ["-E"],
        lambda: ["-B"],
        lambda: ["-C", pick(["forward", "backward"])],
        lambda: ["-g", pick(["marked", "locked", "private"]) + pick(["", "", "=on", "=off"])],
    ])()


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

    def settle(self):
        """Rotates by 0 degrees until nothing changes.

        That computes minimum sizes again, which bspwm forgets when a window
        closes, and repeats the layout. bspwm also repeats it when xterm changes
        its size hints, so without this the result depends on the timing.
        """
        before = None
        while before != (after := self.desktop()):
            before = after
            self.bspc("node", "@/", "-R", "0")
        return after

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
        node = {"cell": rect(n["rectangle"])}
        node.update({flag: True for flag in ["marked", "locked", "private"] if n[flag]})
        if n["presel"]:
            node["presel"] = [n["presel"]["splitDir"], n["presel"]["splitRatio"]]
        if n["client"]:
            node["window"] = self.windows[n["id"]][0]
            node["tiled"] = rect(n["client"]["tiledRectangle"])
        else:
            node["axis"], node["ratio"] = n["splitType"], n["splitRatio"]
            node["first"], node["second"] = self.tidy(n["firstChild"]), self.tidy(n["secondChild"])
        return node

    def path(self, n, wanted, at="/"):
        """Where a node is, as in "/12" for the second child of the first."""
        if n is None or n["id"] == wanted:
            return n and at
        return self.path(n["firstChild"], wanted, at + "1") or self.path(n["secondChild"], wanted, at + "2")

    def step(self, rng):
        count = len(self.windows)
        op = rng.choices(["open", "close", "find", "node", "wm", "config"], [20, 9, 25, 60, 6, 8])[0]
        if count == 0 and op != "config":
            op = "open"
        if count == MOST_WINDOWS and op == "open":
            op = "close"
        entry = {"op": op}
        before = self.desktop()
        if op == "open":
            self.open()
        elif op == "close":
            entry["arg"] = self.close(rng.choice(sorted(self.windows)))
        elif op == "find":
            entry["arg"] = selector(rng)
            found = self.bspc("query", "-N", "-n", entry["arg"])[1]
            entry["found"] = self.path(before["root"], int(found, 16)) if found else None
        else:
            if op == "node":
                args = ["node"] + ([selector(rng)] if rng.random() < 0.4 else [])
                args += [a for _ in range(rng.choice([1, 1, 1, 2])) for a in action(rng)]
                # Windows have a ratio in bspwm too, although nothing uses it.
                # zbspwm has none, so only record what happens to splits.
                if "-r" in args:
                    args[1:] = ["@parent"] + args[args.index("-r"):][:2]
            elif op == "wm":
                args = ["wm", "-h", rng.choice(["on", "on", "off"])]
            else:
                args = ["config", *rng.choice([
                    ("split_ratio", str(round(rng.uniform(0.02, 0.98), 3))),
                    ("window_gap", str(rng.choice([-1, 0, 6, 10, 40]))),
                    ("border_width", str(rng.choice([0, 1, 5, 30]))),
                ])]
            entry["arg"] = args
            entry["ok"] = self.bspc(*args)[0]
        d = self.settle()
        entry["focused"] = self.path(d["root"], d["focusedNodeId"])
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
            steps = []
            try:
                while len(steps) < STEPS:
                    steps.append(session.step(rng))
            except json.JSONDecodeError:
                # bspwm divides by zero when a node has no size, and prints "nan".
                print(f"run {seed} ends after {len(steps)} steps")
            return rect(monitor["rectangle"]), steps
        finally:
            session.stop()


FIRST_SEED = int(sys.argv[2]) if len(sys.argv) > 2 else 0
with ThreadPoolExecutor(RUNS) as pool:
    results = list(pool.map(record, range(FIRST_SEED, FIRST_SEED + RUNS)))
with open(sys.argv[1], "w") as f:
    json.dump({"area": results[0][0], "runs": [r for _, r in results]}, f, separators=(",", ":"))
    f.write("\n")
print(f"recorded {sum(len(steps) for _, steps in results)} steps")
