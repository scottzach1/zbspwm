#!/usr/bin/env python3
"""Makes the animations in docs/gifs, which the README shows.

The layouts come from zbspwm: each animation runs its commands in a private river
without a screen, and draws what `zbspc query -T` says after each one. The
movement in between is drawn here, and is not what `animation_duration` does.
Needs river, wlr-randr, and Python with cairo and Pillow.
Usage: dev/make-gifs.py [NAME...]
"""
import json, math, os, shlex, subprocess, sys, tempfile, time
from collections import Counter
from concurrent.futures import ProcessPoolExecutor
from pathlib import Path

import cairo
from PIL import Image

REPO = Path(__file__).resolve().parent.parent
BIN = REPO / "target/debug"
OPEN = "a window opens"
# The commands before the first frame, and those that are shown. A loop has to end
# as it began. The picture is that of the monitor, and has the same shape.
GIFS = {
    "split": {
        "monitor": (1280, 720), "picture": (400, 225), "hold": 0.95,
        "before": ["zbspc config window_gap 16", OPEN],
        "steps": [OPEN, OPEN, OPEN, "zbspc node north --close", "zbspc node --close", "zbspc node --close"],
    },
    "emphasis": {
        "monitor": (2560, 720), "picture": (480, 135), "hold": 1.6, "shares": True,
        "before": ["zbspc config window_gap 26", OPEN, OPEN, OPEN, "zbspc node -f west", "zbspc node @/ --balance"],
        "steps": ["zbspc node --emphasis 2", "zbspc node @/ --balance"],
    },
    "more": {
        "monitor": (1280, 720), "picture": (400, 225), "hold": 0.95,
        "before": ["zbspc config window_gap 16", "zbspc config tab_height 22", OPEN, OPEN, OPEN],
        "steps": ["zbspc node --presel-dir west", OPEN, "zbspc node @/ --rotate 90", "zbspc node --tab north",
                  "zbspc node --close", "zbspc node @/ --rotate 270"],
    },
}
# The backgrounds are those of GitHub.
THEMES = {
    "light": {"back": "#ffffff", "line": "#c4ccd4", "fill": "#f6f8fa", "text": "#59636e",
              "focus": "#0969da", "focus_fill": "#e3f1fd"},
    "dark": {"back": "#0d1117", "line": "#444c56", "fill": "#161b22", "text": "#9198a1",
             "focus": "#4493f8", "focus_fill": "#14253d"},
}
# Everything is drawn for this width, with two pixels for each.
WIDTH, SCALE, MARGIN, CAPTION = 720, 2, 4, 34
STEP, MOVE, COLORS = 0.04, 0.48, 32
FONT = "DejaVu Sans Mono"


# What zbspwm does.

def leaves(node):
    if node is None:
        return []
    if node["firstChild"] is None:
        return [node]
    return leaves(node["firstChild"]) + leaves(node["secondChild"])


def record(gif):
    """The desktop before the first step and after each one."""
    with tempfile.TemporaryDirectory() as folder:
        folder = Path(folder)
        init, display = folder / "init", folder / "display"
        size = "x".join(map(str, gif["monitor"]))
        init.write_text(f"#!/bin/sh\nwlr-randr --output HEADLESS-1 --custom-mode {size}\n"
                        f'echo "$WAYLAND_DISPLAY" >{display}\nexec {shlex.quote(str(BIN / "zbspwm"))}\n')
        init.chmod(0o755)
        # Nothing here may reach the session this is started from.
        env = {k: v for k, v in os.environ.items() if k not in ("DISPLAY", "WAYLAND_DISPLAY", "BSPWM_SOCKET")}
        env |= {"XDG_RUNTIME_DIR": str(folder), "XDG_CONFIG_HOME": str(folder), "SHELL": "/bin/sh",
                "WLR_BACKENDS": "headless", "WLR_RENDERER": "pixman", "WLR_LIBINPUT_NO_DEVICES": "1"}
        quiet = {"stdout": subprocess.DEVNULL, "stderr": subprocess.DEVNULL}
        river = subprocess.Popen(["river", "-c", init], env=env, **quiet)

        def wait_for(what, check):
            for _ in range(500):
                if found := check():
                    return found
                time.sleep(0.02)
            raise RuntimeError(f"timed out waiting for {what}")

        def desktop():
            reply = subprocess.run([BIN / "zbspc", "query", "-T", "-d"], env=env, capture_output=True, text=True)
            return json.loads(reply.stdout) if reply.returncode == 0 else None

        try:
            name = wait_for("river", lambda: display.exists() and display.read_text().strip())
            env |= {"WAYLAND_DISPLAY": name, "BSPWM_SOCKET": str(folder / f"zbspwm-{name}.sock")}
            wait_for("zbspwm", desktop)
            monitor = [BIN / "zbspc", "query", "-T", "-m"]
            wide = lambda: json.loads(subprocess.check_output(monitor, env=env))["rectangle"]["width"]
            wait_for("the monitor", lambda: wide() == gif["monitor"][0])
            states = []
            for i, command in enumerate(gif["before"] + gif["steps"]):
                if i == len(gif["before"]):
                    states.append(desktop())
                before = desktop()
                if command == OPEN:
                    subprocess.Popen([BIN / "examples/window"], env=env, **quiet)
                else:
                    subprocess.run([BIN / "zbspc", *shlex.split(command)[1:]], env=env, check=True)
                if " config " not in command:
                    wait_for(command, lambda: desktop() != before)
                if states:
                    states.append(desktop())
            return states
        finally:
            river.terminate()
            river.wait()


# Where things are drawn, for one state.

class Scene:
    def __init__(self, gif, desktop, numbers):
        monitor, picture = gif["monitor"], gif["picture"]
        self.scale = picture[0] / monitor[0]
        self.focus = desktop["focusedNodeId"]
        self.windows, self.strips, self.presel = {}, {}, {}
        self.nodes, self.edges, self.near = {}, set(), {}
        root = desktop["root"]
        self.root = root["rectangle"]
        # zbspwm leaves the gap at the right and the bottom of each place.
        gap = desktop["windowGap"]
        self.gap = gap

        def rect(r, gap=gap):
            return tuple(v * self.scale for v in (r["x"], r["y"], r["width"] - gap, r["height"] - gap))

        def walk(node, depth, sibling, tabs):
            area = rect(node["rectangle"])
            if node["firstChild"] is None:
                numbers.setdefault(node["id"], min(set(range(1, 9)) - set(numbers.values())))
                # Among tabs, the one with the focus is the one on screen.
                shown = tabs is None or self.focus == node["id"]
                self.windows[node["id"]] = (area, sibling and rect(sibling["rectangle"]), shown)
                if presel := node["presel"]:
                    x, y, w, h = area
                    ratio = presel["splitRatio"]
                    self.presel[node["id"]] = {
                        "west": (x, y, w * ratio, h), "east": (x + w * ratio, y, w * (1 - ratio), h),
                        "north": (x, y, w, h * ratio), "south": (x, y + h * ratio, w, h * (1 - ratio)),
                    }[presel["splitDir"]]
                at = self.count * 50
                self.count += 1
                self.nodes[node["id"]] = (at, depth * 48, None)
                return at
            first, second = node["firstChild"], node["secondChild"]
            tabbed = node.get("tabbed", False)
            if tabbed:
                below = leaves(node)
                height = below[0]["rectangle"]["y"] - node["rectangle"]["y"]
                x, y, w, _ = area
                part = w / len(below)
                self.strips[node["id"]] = [
                    ((x + part * i, y, part, height * self.scale), leaf["id"] == self.focus)
                    for i, leaf in enumerate(below)]
            inside = node if tabbed else tabs
            at = (walk(first, depth + 1, second, inside) + walk(second, depth + 1, first, inside)) / 2
            self.nodes[node["id"]] = (at, depth * 48, "tabbed" if tabbed else node["splitType"])
            self.edges |= {(node["id"], first["id"]), (node["id"], second["id"])}
            self.near[node["id"]] = [first["id"], second["id"]]
            self.near[first["id"]] = self.near.get(first["id"], []) + [second["id"], node["id"]]
            self.near[second["id"]] = self.near.get(second["id"], []) + [first["id"], node["id"]]
            return at

        self.count = 0
        walk(root, 0, None, None)
        middle = (WIDTH + 2 * MARGIN + picture[0]) / 2
        shift = middle - (self.count - 1) * 25
        deepest = 48 * (3 if picture[1] > 200 else 2)
        top = MARGIN + (picture[1] - deepest) / 2
        self.nodes = {k: (x + shift, y + top, kind) for k, (x, y, kind) in self.nodes.items()}

    def place(self, node, other):
        """Where a node of the other scene that is not here comes from or goes to."""
        if node in self.nodes:
            return self.nodes[node][:2]
        seen, queue = {node}, [node]
        for at in queue:
            if at in self.nodes:
                return self.nodes[at][:2]
            new = [n for n in other.near.get(at, []) if n not in seen]
            seen.update(new)
            queue += new
        raise RuntimeError(f"node {node} has no place")

    def middle(self, window, rect):
        """Of the part of a window that a preselection leaves free."""
        x, y, w, h = rect
        if window in self.presel:
            left, top, wide, high = self.presel[window]
            if wide < w:
                x, w = (x if left > x else x + wide), w - wide
            else:
                y, h = (y if top > y else y + high), h - high
        return x + w / 2, y + h / 2

    def edge(self, window):
        """The window without a size, at the side away from its sibling."""
        (x, y, w, h), sibling, _ = self.windows[window]
        if sibling is None or sibling[:2] == (x, y):
            return x, y, w, h
        if sibling[0] != x:
            return (x if x < sibling[0] else x + w), y, 0, h
        return x, (y if y < sibling[1] else y + h), w, 0


# Drawing.

def mix(a, b, t):
    return tuple(p + (q - p) * t for p, q in zip(a, b))


def ease(t):
    return 4 * t**3 if t < 0.5 else 1 - (2 - 2 * t) ** 3 / 2


def color(text):
    return tuple(int(text[i:i + 2], 16) / 255 for i in (1, 3, 5))


class Painter:
    def __init__(self, gif, theme, numbers):
        self.gif, self.numbers = gif, numbers
        self.theme = {name: color(value) for name, value in theme.items()}
        self.size = (WIDTH * SCALE, (gif["picture"][1] + 2 * MARGIN + CAPTION) * SCALE)

    def box(self, rect, fill, line=None, alpha=1.0, radius=3.0):
        """A rounded box on whole pixels, with its border inside."""
        x, y, w, h = rect
        x, y = self.c.get_matrix().transform_point(x, y)
        x, y = x / SCALE, y / SCALE
        left, top = round(x * SCALE), round(y * SCALE)
        right, bottom = round((x + w) * SCALE), round((y + h) * SCALE)
        if right - left < 4 or bottom - top < 4 or alpha <= 0:
            return
        c, inset = self.c, 1 if line else 0
        c.save()
        c.identity_matrix()
        x, y, w, h = left + inset, top + inset, right - left - 2 * inset, bottom - top - 2 * inset
        r = min(radius * SCALE, w / 2, h / 2)
        c.new_sub_path()
        for cx, cy, turn in ((x + w - r, y + r, -1), (x + w - r, y + h - r, 0), (x + r, y + h - r, 1), (x + r, y + r, 2)):
            c.arc(cx, cy, r, turn * math.pi / 2, (turn + 1) * math.pi / 2)
        c.close_path()
        if fill:
            c.set_source_rgba(*fill, alpha)
            c.fill_preserve()
        if line:
            c.set_source_rgba(*line, alpha)
            c.set_line_width(2)
            c.stroke_preserve()
        c.new_path()
        c.restore()

    def text(self, text, x, y, size, ink, alpha=1.0, centered=True):
        c = self.c
        c.set_font_size(size)
        if centered:
            x -= c.text_extents(text).x_advance / 2
            y += size * 0.36
        c.move_to(x, y)
        c.set_source_rgba(*ink, alpha)
        c.show_text(text)

    def frame(self, a, b, t, caption):
        """From scene a to scene b. The caption is a text and how visible it is."""
        surface = cairo.ImageSurface(cairo.FORMAT_RGB24, *self.size)
        self.c = c = cairo.Context(surface)
        options = cairo.FontOptions()
        options.set_antialias(cairo.ANTIALIAS_GRAY)
        c.set_font_options(options)
        c.select_font_face(FONT)
        c.set_source_rgb(*self.theme["back"])
        c.paint()
        c.scale(SCALE, SCALE)
        width, height = self.gif["picture"]
        c.save()
        c.translate(MARGIN, MARGIN)
        self.box((0, 0, width, height), None, self.theme["line"], radius=5)
        self.screen(a, b, t)
        c.restore()
        self.tree(a, b, t)
        self.text(caption[0], MARGIN + 1, MARGIN + height + 25, 13, self.theme["text"], caption[1], centered=False)
        return Image.frombuffer("RGB", self.size, bytes(surface.get_data()), "raw", "BGRX", surface.get_stride(), 1)

    def inks(self, name, a, b, t):
        focus = (name == a.focus) * (1 - t) + (name == b.focus) * t
        theme = self.theme
        return (mix(theme["fill"], theme["focus_fill"], focus), mix(theme["line"], theme["focus"], focus),
                mix(theme["text"], theme["focus"], focus))

    def screen(self, a, b, t):
        order = sorted(a.windows.keys() | b.windows.keys(), key=lambda w: (w == b.focus, w == a.focus))
        for w in order:
            start = a.windows[w][0] if w in a.windows else b.edge(w)
            end = b.windows[w][0] if w in b.windows else a.edge(w)
            x, y, wide, high = mix(start, end, t)
            # A window that opens or closes grows or shrinks, or fades among tabs.
            opaque = [s.windows[w][2] if w in s.windows else start != end for s in (a, b)]
            alpha = opaque[0] * (1 - t) + opaque[1] * t
            fill, line, ink = self.inks(w, a, b, t)
            self.box((x, y, wide, high), fill, line, alpha)
            room = max(0.0, min(1.0, (min(wide, high) - 16) / 24))
            middle = mix(a.middle(w, start), b.middle(w, end), t)
            number = str(self.numbers[w])
            if self.gif.get("shares"):
                whole = mix(*((s.root["width"] * s.scale, s.root["height"] * s.scale) for s in (a, b)), t)
                gap = b.gap * b.scale
                share = (wide + gap) * (high + gap) / (whole[0] * whole[1])
                self.text(number, middle[0], middle[1] - 9, 15, ink, alpha * room)
                self.text(f"{share:.0%}", middle[0], middle[1] + 11, 11, self.theme["text"], alpha * room)
            else:
                self.text(number, *middle, 15, ink, alpha * room)
        for scene, alpha in ((a, 1 - t), (b, t)) if a is not b else ((a, 1),):
            for strip in scene.strips.values():
                for (x, y, w, h), shown in strip:
                    self.box((x, y, w - 1, h - 1.5), self.theme["focus" if shown else "line"], None, alpha, radius=1.5)
            for x, y, w, h in scene.presel.values():
                self.box((x, y, w, h), mix(self.theme["focus_fill"], self.theme["focus"], 0.3), None, alpha)

    def tree(self, a, b, t):
        c = self.c
        places = {n: mix(a.place(n, b), b.place(n, a), t) for n in a.nodes.keys() | b.nodes.keys()}
        c.set_line_width(1)
        for edge in a.edges | b.edges:
            alpha = (edge in a.edges) * (1 - t) + (edge in b.edges) * t
            c.set_source_rgba(*self.theme["line"], alpha)
            for i, node in enumerate(edge):
                (c.line_to if i else c.move_to)(*places[node])
            c.stroke()
        for n, (x, y) in places.items():
            kinds = [(s.nodes[n][2], part) for s, part in ((a, 1 - t), (b, t)) if n in s.nodes]
            alpha = sum(part for _, part in kinds)
            if n in self.numbers:
                fill, line, ink = self.inks(n, a, b, t)
                self.box((x - 12, y - 12, 24, 24), self.theme["back"], None, alpha, radius=12)
                self.box((x - 12, y - 12, 24, 24), fill, line, alpha, radius=12)
                self.text(str(self.numbers[n]), x, y, 12, ink, alpha)
                continue
            # A small picture of the split.
            self.box((x - 8, y - 7, 16, 14), self.theme["back"], self.theme["text"], alpha, radius=2)
            for kind, part in kinds:
                lines = {"vertical": [(0, -6, 0, 6)], "horizontal": [(-7, 0, 7, 0)],
                         "tabbed": [(-7, -2, 7, -2), (0, -6, 0, -2)]}[kind]
                c.set_source_rgba(*self.theme["text"], part)
                for x1, y1, x2, y2 in lines:
                    c.move_to(x + x1, y + y1)
                    c.line_to(x + x2, y + y2)
                    c.stroke()


def frames(gif, painter, scenes):
    """Each frame and its hundredths of a second."""
    captions = [("", 0.0)] + [(step, 1.0) for step in gif["steps"]]
    # The last state is the first one again.
    ticks, hold = round(MOVE / STEP), round(gif["hold"] * 100)
    delay = round(STEP * 100)
    first = scenes[0]
    yield painter.frame(first, first, 0, captions[0]), hold
    for i, (a, b) in enumerate(zip(scenes, scenes[1:])):
        for tick in range(1, ticks):
            t = tick / ticks
            text = captions[i + 1][0]
            yield painter.frame(a, b, ease(t), (text, min(1, t * 3))), delay
        yield painter.frame(b, b, 0, captions[i + 1]), hold
    for left in (0.66, 0.33):
        yield painter.frame(first, first, 0, (captions[-1][0], left)), delay


def palette(theme, pictures):
    """The colours of the theme as they are, and the most used ones between them."""
    seen = Counter()
    for picture in pictures:
        seen.update({c: n for n, c in picture.getcolors(1 << 24)})
    chosen = [tuple(round(v * 255) for v in color(value)) for value in theme.values()]
    # Pillow mixes up colours that are nearly the same.
    for found, _ in seen.most_common():
        if len(chosen) < COLORS - 1 and all(math.dist(found, c) > 12 for c in chosen):
            chosen.append(found)
    image = Image.new("P", (1, 1))
    image.putpalette([v for c in chosen for v in c])
    return image


def make(name, theme, states):
    gif, numbers = GIFS[name], {}
    scenes = []
    for state in states:
        # A number is free again once its window has closed.
        here = {leaf["id"] for leaf in leaves(state["root"])}
        used = {k: v for k, v in numbers.items() if k in here}
        scenes.append(Scene(gif, state, used))
        numbers |= used
    if scenes[0].nodes != scenes[-1].nodes or scenes[0].windows != scenes[-1].windows:
        raise RuntimeError(f"{name} does not end as it began")
    painter = Painter(gif, THEMES[theme], numbers)
    sample = [picture for i, (picture, _) in enumerate(frames(gif, painter, scenes)) if i % 6 == 0]
    colors = palette(THEMES[theme], sample)
    pictures, delays = [], []
    for picture, delay in frames(gif, painter, scenes):
        pictures.append(picture.quantize(palette=colors, dither=Image.Dither.NONE))
        delays.append(delay * 10)
    path = REPO / "docs/gifs" / f"{name}-{theme}.gif"
    path.parent.mkdir(exist_ok=True)
    pictures[0].save(path, save_all=True, append_images=pictures[1:], duration=delays, loop=0, optimize=True)
    return f"{path.relative_to(REPO)}: {path.stat().st_size // 1000} kB, {sum(delays) / 1000:.1f} s"


def main():
    names = sys.argv[1:] or list(GIFS)
    if unknown := set(names) - set(GIFS):
        sys.exit(f"make-gifs: there is no {', '.join(unknown)}, only {', '.join(GIFS)}")
    subprocess.run(["cargo", "build", "--quiet", "--locked", "--bins", "--examples"], cwd=REPO, check=True)
    with ProcessPoolExecutor() as pool:
        recorded = dict(zip(names, pool.map(record, [GIFS[name] for name in names])))
        jobs = [pool.submit(make, name, theme, recorded[name]) for name in names for theme in THEMES]
        for job in jobs:
            print(job.result())


if __name__ == "__main__":
    main()
