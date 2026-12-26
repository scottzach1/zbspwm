#!/usr/bin/env python3
"""Records how sxhkd reads random configs and reacts to keys, for
crates/hotkeys/tests/golden.rs. Needs cc, the xcb headers and sxhkd's source.
Usage: dev/record-hotkeys.py SXHKD_SOURCE OUTPUT [FIRST_SEED]
"""
import json, os, random, subprocess, sys, tempfile

CONFIGS, EVENTS = 150, 120
KEYS = ["a", "b", "q", "x", "Return", "space", "Left", "Tab", "F5", "1", "comma", "bracketleft",
        "XF86AudioMute", "exclam", "Escape"]
MODIFIERS = ["super", "alt", "ctrl", "control", "shift", "mod1", "mod4", "mod5"]


def alternatives(rng, items):
    """A `{a,b}` sequence, sometimes with a range or an empty item."""
    items = [rng.choice(items) for _ in range(rng.randint(1, 4))]
    if rng.random() < 0.3:
        items[0] = "_"
    if rng.random() < 0.3:
        items.append(rng.choice(["1-4", "a-c", "x-z", "9-7", "a-", "3-3"]))
    return "{" + rng.choice([",", ",", ", ", " ,", ",,"]).join(items) + "}"


def chord(rng):
    plus = rng.choice([" + ", " + ", "+", " +"])
    held = rng.sample(MODIFIERS, rng.choice([0, 1, 1, 1, 2]))
    text = plus.join(held)
    if rng.random() < 0.25:
        text += (plus if held else "") + alternatives(rng, [m + " + " for m in MODIFIERS])
        text = text.replace(" + ,", " +,")
    elif held:
        text += plus
    text += rng.choice(["", "", "", "", "@", "~", "~@"])
    text += alternatives(rng, KEYS) if rng.random() < 0.35 else rng.choice(KEYS)
    return text + (plus + rng.choice(["nonsense", "a", "super"]) if rng.random() < 0.05 else "")


def command(rng):
    words = ["bspc node -f", "west", "echo", "$((`x` + 5))", "a,b", "\\{", "\\}", "\\\\", "\\,", "^", "'q'", "-", "# no"]
    text = rng.choice(["", "", "", ";", "; "]) + " ".join(
        alternatives(rng, words) if rng.random() < 0.3 else rng.choice(words) for _ in range(rng.randint(1, 5)))
    return text


def config(rng):
    lines = []
    for _ in range(rng.randint(1, 6)):
        keys = chord(rng)
        while rng.random() < 0.3:
            keys += rng.choice([" ; ", ";", " : ", ":", "; "]) + chord(rng)
        lines.append(rng.choice(["", "# comment", "  ", "\t# not a comment"]) if rng.random() < 0.3 else "")
        if len(keys) > 1 and rng.random() < 0.1:
            split = rng.randrange(1, len(keys))
            keys = keys[:split] + "\\\n" + keys[split:]
        lines.append(keys)
        for _ in range(rng.choice([0, 1, 1, 1, 1, 1, 1, 2])):
            text = rng.choice(["\t", "  ", " "]) + command(rng)
            lines.append(text + (rng.choice([" \\\n\t", "\\\n\t"]) + command(rng) if rng.random() < 0.15 else ""))
    return "\n".join(lines) + rng.choice(["\n", ""])


def events(rng, hotkeys):
    """Keys that the config knows, mostly following one of its chains."""
    chains = [[chord.split(",") for chord in line.split("| ")[0].split()] for line in hotkeys]
    known = [chord for chain in chains for chord in chain] + [["65307", "0", "0", "0"], ["100", "0", "0", "0"]]
    keys = []
    while len(keys) < EVENTS:
        follow = rng.choice(chains) if chains and rng.random() < 0.7 else [rng.choice(known)]
        for symbol, held, release, _ in follow[:rng.randint(1, len(follow))]:
            if release == "1" and rng.random() < 0.8:
                keys.append(f"{symbol},{held},0")
            keys.append(f"{symbol},{held},{release if rng.random() < 0.9 else 1}")
    return keys[:EVENTS]


def main():
    source, output = sys.argv[1:3]
    first = int(sys.argv[3]) if len(sys.argv) > 3 else 0
    here = os.path.dirname(os.path.abspath(__file__))
    with tempfile.TemporaryDirectory() as work:
        program = os.path.join(work, "reference")
        subprocess.run(
            ["cc", "-w", "-fsanitize=address", "-I", f"{source}/src", "-Dmake_chord=original_make_chord",
             "-c", f"{source}/src/types.c", "-o", f"{work}/types.o"], check=True)
        subprocess.run(
            ["cc", "-w", "-fsanitize=address", "-I", f"{source}/src", "-Dmake_chord=named_chord",
             f"{source}/src/parse.c", f"{work}/types.o", f"{here}/sxhkd-reference.c", "-o", program], check=True)
        path = os.path.join(work, "sxhkdrc")

        def run(text, keys):
            with open(path, "w") as f:
                f.write(text)
            r = subprocess.run([program, path], input="\n".join(keys), capture_output=True, text=True,
                               env={**os.environ, "ASAN_OPTIONS": "detect_leaks=0"})
            if r.returncode != 0:
                return None
            hotkeys, results = r.stdout.split("=\n")[0].splitlines(), r.stdout.rsplit("=\n", 1)[1].splitlines()
            return hotkeys, results

        recorded, crashes = [], 0
        for seed in range(first, first + CONFIGS):
            rng = random.Random(seed)
            text = config(rng)
            parsed = run(text, [])
            if parsed is None:
                crashes += 1
                continue
            if len(parsed[0]) > 200:
                # sxhkd counts equal hotkeys in one byte.
                continue
            keys = events(rng, parsed[0])
            hotkeys, results = run(text, keys)
            recorded.append({"config": text, "hotkeys": hotkeys, "keys": keys, "results": results})
    with open(output, "w") as f:
        f.write("[\n" + ",\n".join(json.dumps(case) for case in recorded) + "\n]\n")
    print(f"recorded {len(recorded)} configs, sxhkd crashed on {crashes}")


main()
