#!/usr/bin/env python3
"""Records what the real bspwm does, for crates/core/tests/golden.rs.

Each run has its own Xvfb display, chosen by Xvfb because it is free, and its own
bspwm socket, so it cannot touch the session it is started from. Runs go in
parallel. Needs Xvfb, bspwm, bspc, xterm, xmodmap and xprop.
Usage: dev/record-golden.py OUTPUT [FIRST_SEED]
"""
import json, os, random, re, subprocess, sys, tempfile, time
from concurrent.futures import ThreadPoolExecutor

RUNS, STEPS, MOST_WINDOWS = 12, 150, 9
MODES = ["tiled", "pseudo_tiled", "floating", "fullscreen"]
DIRECTIONS = ["west", "south", "north", "east"]
NAMES = ["a", "b", "c", "d", "e"]
# The first one alone in some runs, and more of them in others.
SCREENS = [("one", [0, 0, 1280, 1024]), ("two", [1280, 100, 1000, 700]), ("three", [300, 1024, 801, 603])]


class Stop(Exception):
    """bspwm is in a state that zbspwm does not copy."""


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


def sticky(n):
    return n is not None and (n["sticky"] or sticky(n["firstChild"]) or sticky(n["secondChild"]))


def hidden(n):
    if n is None:
        return []
    below = hidden(n["firstChild"]) + hidden(n["secondChild"])
    return below + [n["id"]] if n["hidden"] else below


def monitor_selector(rng, recent=("older", "newer", "last", "newest")):
    """A random monitor selector, with a reference and modifiers now and then."""
    text = rng.choice([*DIRECTIONS, "next", "prev", *recent, "any",
                       "focused", "^1", "^2", "^3", "one", "two"])
    for _ in range(rng.choice([0, 0, 0, 1, 2])):
        text += "." + rng.choice(["", "!"]) + rng.choice(["occupied", "focused"])
    return f"{monitor_selector(rng)}#{text}" if rng.random() < 0.1 else text


def desktop_selector(rng):
    """A random desktop selector, with a reference and modifiers now and then."""
    text = rng.choice(["next", "prev", "older", "newer", "last", "newest", "any", "focused",
                       "^1", "^2", "^3", "^4", "^6", *NAMES])
    for _ in range(rng.choice([0, 0, 0, 1, 1, 2])):
        text += "." + rng.choice(["", "", "!"]) + rng.choice([
            "occupied", "occupied", "focused", "active", "local", "tiled", "monocle",
            "user_tiled", "user_monocle", "urgent"])
    if rng.random() < 0.1:
        return f"{desktop_selector(rng)}#{text}"
    if rng.random() < 0.1:
        return f"{monitor_selector(rng)}:" + rng.choice(["focused", "^1", "^2", "^3.occupied"])
    return "%" + rng.choice(NAMES) if rng.random() < 0.05 else text


def selector(rng):
    """A random node selector, with a reference and modifiers now and then."""
    if rng.random() < 0.1:
        return f"@{desktop_selector(rng)}:" + rng.choice(["/", "/", "", "/1", "parent", "/2.!marked"])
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
            "focused", "active", "descendant_of", "ancestor_of", "same_class", "floating", "normal",
            "pseudo_tiled", "fullscreen", "hidden", "sticky", "above", "below"])
    return f"{selector(rng)}#{text}" if rng.random() < 0.1 else text


def receptacles(n):
    """Whether there is one from a node down."""
    if n is None:
        return False
    is_one = n["client"] is None and n["firstChild"] is None
    return is_one or receptacles(n["firstChild"]) or receptacles(n["secondChild"])


def follow(rng):
    return ["--follow"] if rng.random() < 0.5 else []


def desktop_action(rng):
    """One random `bspc desktop` or `bspc monitor` command."""
    names = rng.sample(NAMES, rng.randint(1, 5))
    target = [desktop_selector(rng)] if rng.random() < 0.3 else []
    monitor = [monitor_selector(rng)] if rng.random() < 0.3 else []
    return rng.choices([
        ["monitor", "-f", monitor_selector(rng)],
        ["monitor", *monitor, "-s", monitor_selector(rng)],
        ["desktop", *target, "-m", monitor_selector(rng), *follow(rng)],
        ["desktop", "-f", desktop_selector(rng)],
        ["desktop", *target, "-f"],
        ["desktop", *target, "-a"],
        ["desktop", "-a", desktop_selector(rng)],
        ["desktop", *target, "-s", desktop_selector(rng), *follow(rng)],
        ["desktop", *target, "-b", rng.choice(["next", "prev"])],
        ["desktop", *target, "-n", rng.choice(NAMES)],
        ["desktop", *target, "-l", rng.choice(["next", "prev", "tiled", "monocle"])],
        ["desktop", *target, "-r"],
        ["monitor", *monitor, "-d", *names],
        ["monitor", *monitor, "-a", *names[:2]],
        ["monitor", *monitor, "-o", *names],
    ], [12, 3, 12, 40, 5, 4, 8, 5, 5, 3, 12, 4, 4, 6, 4])[0]


def action(rng):
    """One random `bspc node` action."""
    pick = rng.choice
    return pick([
        lambda: ["-f", selector(rng)],
        lambda: ["-f"],
        lambda: ["-s", selector(rng), *follow(rng)],
        lambda: ["-n", selector(rng), *follow(rng)],
        lambda: ["-d", desktop_selector(rng), *follow(rng)],
        lambda: ["-d", desktop_selector(rng), *follow(rng)],
        lambda: ["-m", monitor_selector(rng), *follow(rng)],
        lambda: ["-p", pick(["", "", "~"]) + pick(DIRECTIONS)],
        lambda: ["-p", "cancel"],
        lambda: ["-o", str(round(rng.uniform(0.02, 0.98), 2))],
        lambda: ["-z", pick(["left", "right", "top", "bottom", "top_left", "bottom_right"]),
                 str(pick([-150, -20, 0, 20, 90])), str(pick([-150, -20, 0, 20, 90]))],
        lambda: ["-t", pick(["", "~"]) + pick(MODES)],
        lambda: ["-t", pick(["~", *MODES])],
        lambda: ["-v", str(pick([-150, -20, 0, 30])), str(pick([-150, -20, 0, 30]))],
        lambda: ["-y", pick(["horizontal", "vertical", "next"])],
        lambda: ["-r", pick(["0.3", "0.71", "+0.1", "-0.1", "+30", "-45"])],
        lambda: ["-F", pick(["horizontal", "vertical"])],
        lambda: ["-R", pick(["90", "-90", "180", "270"])],
        lambda: ["-E"],
        lambda: ["-B"],
        lambda: ["-C", pick(["forward", "backward"])],
        lambda: ["-g", pick(["hidden", "hidden", "sticky"]) + pick(["", "", "=on", "=off"])],
        lambda: ["-l", pick(["below", "normal", "above", "above"])],
        lambda: ["-a"],
        lambda: ["-a", selector(rng)],
        lambda: ["-i"],
        lambda: ["-g", pick(["marked", "locked", "private"]) + pick(["", "", "=on", "=off"])],
    ])()


def rule(rng):
    """Random arguments for `bspc rule`."""
    pick = rng.choice
    if rng.random() < 0.2:
        return ["rule", "-r", pick(["head", "tail", "^1", "^2", "*:*:*", "first:*:*"])]
    effects = rng.sample([
        "desktop=" + pick(["^1", "^2", "^3", "a", "next", "last", "any.!occupied", "none"]),
        "monitor=" + pick(["next", "two", "^3", "none"]),
        "node=" + pick(["@/", "biggest", "last", "@parent", "@/2", "@^2:/", "west", "newest.marked"]),
        "state=" + pick(MODES), "state=" + pick(MODES), "state=wrong",
        "hidden=on", "sticky=on", "follow=on", "focus=off",
        "private=on", "locked=on", "marked=on",
        "border=off", "layer=" + pick(["below", "normal", "above"]),
        "split_dir=" + pick(DIRECTIONS), "split_ratio=" + pick(["0.2", "0.7", "2"]),
    ], pick([1, 1, 2, 3]))
    names = pick(["first", "second", "*"]), pick(["", "", "*", "first"]), pick(["", "", "*", "title"])
    return ["rule", "-a", ":".join(names), *pick([[], ["-o"]]), *effects]


def setting(rng):
    """Random arguments for `bspc config`, with a value unless that depends on the old one."""
    pick = rng.choice
    border = str(pick([0, 2, 9]))
    side = pick(["top", "right", "bottom", "left"])
    where = pick([[], ["-m", monitor_selector(rng, [])], ["-d", desktop_selector(rng)]])
    return pick([
        lambda: ["automatic_scheme", pick(["longest_side", "alternate", "spiral"])],
        lambda: ["automatic_scheme", pick(["alternate", "spiral"])],
        lambda: ["initial_polarity", pick(["first_child", "second_child"])],
        lambda: ["removal_adjustment", pick(["true", "false"])],
        lambda: ["directional_focus_tightness", pick(["high", "low"])],
        lambda: ["borderless_singleton", pick(["true", "false"])],
        lambda: ["center_pseudo_tiled", pick(["true", "false"])],
        lambda: ["single_monocle"],
        lambda: [*where, side + "_padding", str(pick([-5, 0, 0, 17, 60]))],
        lambda: [side + "_monocle_padding", str(pick([-5, 0, 0, 17, 60]))],
        lambda: [*where, "border_width", border],
        lambda: ["-n", selector(rng), "border_width", border],
        lambda: ["status_prefix", pick(["W", "", "X:"])],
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

    def start(self, screens):
        read, write = os.pipe()
        self.run(
            "Xvfb", "-displayfd", str(write), "-screen", "0", "2400x1700x24",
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
        def size(area):
            return "{2}x{3}+{0}+{1}".format(*area)
        assert self.bspc("monitor", "-n", screens[0][0], "-g", size(screens[0][1]))[0]
        for name, area in screens[1:]:
            assert self.bspc("wm", "-a", name, size(area))[0]

    def bspc(self, *args):
        try:
            r = subprocess.run(
                ["bspc", *args], env=self.env, capture_output=True, text=True, timeout=5)
        except subprocess.TimeoutExpired:
            # Some searches from an empty desktop never end.
            self.processes[1].kill()
            raise Stop from None
        return r.returncode == 0, r.stdout

    def monitors(self):
        """Every monitor, and the one that has the focus."""
        state = json.loads(self.bspc("wm", "-d")[1])
        monitors = state["monitors"]
        return monitors, next(m for m in monitors if m["id"] == state["focusedMonitorId"])

    def desktops(self):
        """Every desktop, and which one has the focus."""
        monitors, focused = self.monitors()
        desktops = [d for m in monitors for d in m["desktops"]]
        ids = [d["id"] for d in desktops]
        return desktops, ids.index(focused["focusedDesktopId"])

    def leaves(self):
        return [n for d in self.desktops()[0] for n in leaves(d["root"])]

    def settle(self):
        """Rotates by 0 degrees until nothing changes.

        That computes minimum sizes again, which bspwm forgets when a window
        closes, and repeats the layout. bspwm also repeats it when xterm changes
        its size hints, so without this the result depends on the timing.
        """
        # bspwm can leave a focus event waiting until the next event arrives. Every
        # client hears about a changed key.
        subprocess.run(["xmodmap", "-e", "keycode 255 = F24"], env=self.env, check=True)
        before = None
        for _ in range(50):
            if before == (after := self.desktops()):
                return after
            before = after
            for i in range(len(after[0])):
                self.bspc("node", f"@^{i + 1}:/", "-R", "0")
        # It can go on moving windows back and forth by a pixel.
        raise Stop

    def open(self, name, title):
        before = set(self.windows)
        process = self.run(
            "xterm", "-class", name, "-name", name, "-T", title,
            # A shell would change the title.
            "-e", "sleep", "infinity",
            env=self.env, stderr=subprocess.DEVNULL)
        new = wait_for("a window", lambda: set(self.leaves()) - before)
        node = new.pop()
        self.windows[node] = (self.opened, process)
        self.opened += 1
        client = json.loads(self.bspc("query", "-T", "-n", str(node))[1])["client"]
        return rect(client["floatingRectangle"])

    def close(self, node):
        """Ends the process. bspwm can miss the event for a while after `node -k`."""
        number, process = self.windows.pop(node)
        process.terminate()
        process.wait()
        wait_for("a window to close", lambda: node not in self.leaves())
        return number

    def tidy(self, n):
        if n is None:
            return None
        node = {"cell": rect(n["rectangle"])}
        node.update({flag: True for flag in ["marked", "locked", "private", "hidden", "sticky"] if n[flag]})
        if n["presel"]:
            node["presel"] = [n["presel"]["splitDir"], n["presel"]["splitRatio"]]
        if n["client"]:
            node["window"] = self.windows[n["id"]][0]
            client = n["client"]
            node["mode"], node["last"] = client["state"], client["lastState"]
            node["layers"] = [client["layer"], client["lastLayer"]]
            is_floating = client["state"] == "floating"
            node["frame"] = rect(client["floatingRectangle" if is_floating else "tiledRectangle"])
        elif n["firstChild"]:
            node["axis"], node["ratio"] = n["splitType"], n["splitRatio"]
            node["first"], node["second"] = self.tidy(n["firstChild"]), self.tidy(n["secondChild"])
        return node

    def path(self, n, wanted, at="/"):
        """Where a node is, as in "/12" for the second child of the first."""
        if n is None or n["id"] == wanted:
            return n and at
        return self.path(n["firstChild"], wanted, at + "1") or self.path(n["secondChild"], wanted, at + "2")

    def step(self, rng, steps_before):
        count = len(self.windows)
        op = rng.choices(
            ["open", "close", "find", "node", "wm", "config", "desktop", "list", "rule"],
            [20, 9, 25, 60, 6, 14, 25, 10, 8])[0]
        if not steps_before:
            return self.finish({"op": "desktop", "arg": ["monitor", "-d", "a", "b", "c", "d"]})
        if count == 0 and op in ["close", "node"]:
            op = "open"
        if count == MOST_WINDOWS and op == "open":
            op = "close"
        entry = {"op": op}
        before, shown = self.desktops()
        if op == "open":
            entry["name"], entry["title"] = rng.choice(["first", "second"]), rng.choice(["title", "other"])
            entry["floating"] = self.open(entry["name"], entry["title"])
        elif op == "close":
            history = self.history()
            entry["arg"] = self.close(rng.choice(sorted(self.windows)))
            left = {0, *self.leaves()}
            if any(node in left for _, node in history - self.history()):
                # Closing a window can lose other places too, as in finish().
                raise Stop
        elif op == "find":
            entry["arg"] = selector(rng)
            found = self.bspc("query", "-N", "-n", entry["arg"])[1]
            entry["found"] = self.where(before, int(found, 16)) if found else None
        elif op == "list":
            mods = "." + desktop_selector(rng).partition(".")[2].partition(":")[0]
            pick = rng.choice([[], ["-d"], ["-d", desktop_selector(rng)], ["-m", monitor_selector(rng, [])]])
            pick += [] if mods == "." or "#" in mods else ["-d", mods]
            what = rng.choice(["-D", "-N"])
            # With the recent ones, `-m` means only the desktop that had the focus.
            if re.search(r"(older|newer|last|newest)[^#]*( |$)", " ".join(pick)):
                # With these, -N lists only the node that had the focus there.
                what = "-D"
            # Where the selectors start.
            start = rng.choice([[], [desktop_selector(rng) if what == "-D" else selector(rng)]])
            if re.search("older|newer|last|newest", " ".join(start)):
                start = []
            entry["arg"] = ["query", what, *start, *pick]
            found = self.bspc(*entry["arg"])[1].split()
            ids = [d["id"] for d in before]
            entry["found"] = [
                ids.index(int(i, 16)) if "-D" in entry["arg"] else self.where(before, int(i, 16))
                for i in found]
        else:
            if op == "node":
                target = [selector(rng)] if rng.random() < 0.4 else []
                actions = [action(rng) for _ in range(rng.choice([1, 1, 1, 2]))]
                if before[shown]["root"] is None or any(":" in t for t in target):
                    # bspwm does nothing to the root of an empty desktop, and
                    # calls it a success.
                    actions = [a for a in actions if a[0] in "-f-s-n-d"] or [["-f", selector(rng)]]
                args = ["node", *target, *(a for action in actions for a in action)]
                some_hidden = "hidden" in " ".join(args) or any(hidden(d["root"]) for d in before)
                if "-C" in args and some_hidden:
                    # bspwm lets a hidden window trade places if it is the first.
                    args = ["node", "-E"]
                if not before[shown]["focusedNodeId"] and re.search("older|newer", " ".join(args)):
                    # A failing command still moves on in bspwm's paused history.
                    args = ["node", "-E"]
                if "-t" in args and re.search("-z|west|east|north|south", " ".join(args[args.index("-t"):])):
                    # bspwm still measures with the old size of the window.
                    args = args[:args.index("-t") + 2]
                if "hidden" in " ".join(args) and any(receptacles(d["root"]) for d in before):
                    # bspwm can hide a receptacle, which then keeps no place.
                    args = ["node", "-E"]
                flag = next((i for i, arg in enumerate(args) if arg.startswith("sticky")), None)
                if flag:
                    # A window that was elsewhere comes to the desktop on screen,
                    # but the rest of the command still looks for it there.
                    args = args[:flag + 1]
                # Windows have a ratio in bspwm too, although nothing uses it.
                # zbspwm has none, so only record what happens to splits.
                if "-r" in args:
                    args[1:] = ["@parent"] + args[args.index("-r"):][:2]
            elif op == "rule":
                args = rule(rng)
            elif op == "wm":
                args = ["wm", "-h", rng.choice(["on", "on", "off"])]
            elif op == "desktop":
                args = desktop_action(rng)
                if any(sticky(d["root"]) for d in before) and args[-1] != "-f" and "-f" not in args[:-1]:
                    # bspwm loses sticky windows with their desktop, and moves
                    # them twice when it changes the order.
                    args = ["desktop", "-f", desktop_selector(rng)]
                if "-o" in args:
                    # bspwm takes further names for commands.
                    fewest = min(len(m["desktops"]) for m in self.monitors()[0])
                    args = args[:args.index("-o") + 1 + fewest]
            elif rng.random() < 0.1:
                args = ["config", "-m", monitor_selector(rng, []), "window_gap", str(rng.choice([0, 4]))]
            elif rng.random() < 0.3:
                args = ["config", "-d", desktop_selector(rng), "window_gap", str(rng.choice([0, 3, 25]))]
            elif rng.random() < 0.7:
                args = ["config", *setting(rng)]
                if args[1] == "single_monocle":
                    # bspc fails when asked to set a value that is already set.
                    old = self.bspc("config", args[1])[1].strip()
                    args.append("false" if old == "true" else "true")
                if args[1] == "-n" and not self.bspc("query", "-N", "-n", args[2])[1]:
                    # bspwm can take a path that leads nowhere for the whole desktop.
                    args = ["config", "status_prefix", "Y"]
            else:
                args = ["config", *rng.choice([
                    ("split_ratio", str(round(rng.uniform(0.02, 0.98), 3))),
                    ("window_gap", str(rng.choice([-1, 0, 6, 10, 40]))),
                    ("border_width", str(rng.choice([0, 1, 5, 30]))),
                    ("borderless_monocle", rng.choice(["true", "false"])),
                    ("gapless_monocle", rng.choice(["true", "false"])),
                ])]
            entry["arg"] = args
        return self.finish(entry)

    def history(self):
        """The places that had the focus. Those on a desktop itself have node 0."""
        history = json.loads(self.bspc("wm", "-d")[1])["focusHistory"]
        return {(h["desktopId"], h["nodeId"]) for h in history}

    def finish(self, entry):
        if entry["op"] in ["node", "wm", "config", "desktop", "rule"]:
            before = self.history()
            shown = {m["id"]: m["focusedDesktopId"] for m in self.monitors()[0]}
            entry["ok"] = self.bspc(*entry["arg"])[0]
            exists = {d["id"] for d in self.desktops()[0]}
            lost = {h for h in before - self.history() if h[0] in exists}
            if lost and (entry["op"] == "desktop" or any(node == 0 for _, node in lost)):
                # bspwm can forget most of its history when it forgets one place.
                raise Stop
            monitors, focused = self.monitors()
            if {"-s", "-b", "-o"} & set(entry["arg"]) and any(
                    m is not focused and m["focusedDesktopId"] != shown[m["id"]]
                    and any(d["id"] == shown[m["id"]] for d in m["desktops"]) for m in monitors):
                # A monitor without the focus shows the desktop that takes the
                # place of another one. zbspwm goes on showing the same one.
                raise Stop
        desktops, entry["shown"] = self.settle()
        if any(d["root"] and not d["root"]["hidden"] and not d["focusedNodeId"] for d in desktops):
            # A focused split was dissolved from outside. zbspwm focuses a window.
            raise Stop
        if any(d["focusedNodeId"] in hidden(d["root"]) for d in desktops):
            # Swapping can focus a hidden window. zbspwm focuses another one.
            raise Stop
        stack = subprocess.run(
            ["xprop", "-root", "_NET_CLIENT_LIST_STACKING"],
            env=self.env, capture_output=True, text=True, check=True).stdout
        stack = [int(i, 16) for i in re.findall("0x[0-9a-f]+", stack)]
        entry["stack"] = [self.windows[i][0] for i in stack if i in self.windows]
        entry["report"] = self.bspc("subscribe", "-c", "1")[1]
        entry["gaps"] = [m["windowGap"] for m in self.monitors()[0]]
        entry["desktops"] = [{
            "name": d["name"],
            "gap": d["windowGap"],
            "layout": d["layout"],
            "focused": self.path(d["root"], d["focusedNodeId"]),
            "root": self.tidy(d["root"]),
        } for d in desktops]
        return entry

    def where(self, desktops, wanted):
        """The number of a node's desktop, and where it is there."""
        paths = [self.path(d["root"], wanted) for d in desktops]
        return next(f"{i}:{path}" for i, path in enumerate(paths) if path)

    def stop(self):
        for process in reversed(self.processes):
            process.terminate()
            try:
                process.wait(5)
            except subprocess.TimeoutExpired:
                # bspwm misses a signal that comes just before it starts to wait.
                process.kill()
                process.wait()


def record(seed):
    with tempfile.TemporaryDirectory() as work:
        session = Session(work)
        try:
            screens = SCREENS[:1 + seed % 3]
            session.start(screens)
            rng = random.Random(seed)
            steps = []
            try:
                while len(steps) < STEPS:
                    steps.append(session.step(rng, steps))
            except (json.JSONDecodeError, UnicodeDecodeError, Stop):
                # Or bspwm divides by zero when a node has no size, and prints "nan".
                print(f"run {seed} ends after {len(steps)} steps")
            return {"screens": screens, "steps": steps}
        finally:
            session.stop()


FIRST_SEED = int(sys.argv[2]) if len(sys.argv) > 2 else 0
with ThreadPoolExecutor(RUNS) as pool:
    results = list(pool.map(record, range(FIRST_SEED, FIRST_SEED + RUNS)))
with open(sys.argv[1], "w") as f:
    json.dump({"runs": results}, f, separators=(",", ":"))
    f.write("\n")
print(f"recorded {sum(len(run["steps"]) for run in results)} steps")
