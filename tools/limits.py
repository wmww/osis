#!/usr/bin/env python3
"""Time limits (notes/gate.md, Time limits): what a timed run may take. A run past one is named and
logged, never failed.

  tools/limits.py check NAME CPU WALL   judge a measured run (tools/gate.sh, tools/heavy)
  tools/limits.py run NAME CMD...       run CMD, then judge it
  tools/limits.py summary [HOURS]       this box's hits (~/.cache/osis/limits.log), and which call
                                        for an investigation
  tools/limits.py tests [--jobs N] [--part I/N]
                                        every default test against `test` (under tools/heavy;
                                        --part: the I-th of N slices, one hold each)
"""
import json, os, resource, subprocess, sys, time

ROOT = os.path.dirname(os.path.dirname(os.path.abspath(__file__)))
LOG = os.path.expanduser("~/.cache/osis/limits.log")
# (CPU-s, wall s) on ostrich, the slowest box: a little above what a run takes there. `gate` and
# `gate.hold` are Tess's 10-minute cap, raised only by her.
LIMITS = {
    "gate": (8188, 598),        # the whole gate, its builds and its lock wait left out
    "gate.hold": (7233, 460),   # its hold of the heavy lock: every test
    "heavy": (5060, 598),       # any other hold
    "heavy.short": (115, 230),  # tools/heavy --short: a cap, past which the run goes to a hold
    "test": (10.4, 15),         # one default test alone
}
# When a hit is investigated (Tess's policy): this many of one limit in this many hours, or a run
# this many times over.
REPEAT, WINDOW_H, FAR = 5, 3, 2


def check(name, cpu, wall, what=""):
    """Judge one run, `what` naming it within `name` (a test); true when it is past a limit."""
    lim = LIMITS[name]
    over = [k for k, v, l in (("CPU", cpu, lim[0]), ("wall", wall, lim[1])) if v > l]
    line = f"{name} {what}".strip() + f": CPU {cpu:.0f}/{lim[0]:.0f} s, wall {wall:.0f}/{lim[1]:.0f} s"
    if over:
        print(f"LIMIT {line}, over in {' and '.join(over)} at load {os.getloadavg()[0]:.0f}: say why (notes/gate.md, Time limits)")
    elif not what:
        print(f"   limit {line}")
    try:
        os.makedirs(os.path.dirname(LOG), exist_ok=True)
        with open(LOG, "a") as f:
            f.write(json.dumps(dict(t=round(time.time()), name=name, what=what, cpu=round(cpu, 1), wall=round(wall, 1), cpu_lim=lim[0],
                                    wall_lim=lim[1], load=round(os.getloadavg()[0], 1), over=over, who=os.getcwd()), separators=(",", ":")) + "\n")
    except OSError as e:
        print(f"limits: log: {e}", file=sys.stderr)
    return bool(over)


def jsonl(paths, since=0):
    """The objects of JSON-lines logs (this one's, tools/heavy's) from epoch second `since` on."""
    out = []
    for path in paths:
        try:
            lines = open(path).readlines()
        except OSError:
            continue
        for line in lines:
            try:
                o = json.loads(line)
            except ValueError:
                continue
            if o.get("t", 0) >= since:
                out.append(o)
    return out


def summary(hours):
    ev = [o for o in jsonl([LOG], time.time() - hours * 3600 if hours else 0) if o["name"] in LIMITS]
    by = {}
    for o in ev:
        for k in o["over"]:
            v, l = o[k.lower()], o[k.lower() + "_lim"]
            far = v > FAR * l
            print(f"{time.strftime('%Y-%m-%d %H:%M', time.localtime(o['t']))} {o['name']} {o.get('what', '')} {k} {v:.0f}/{l:.0f} s at load {o['load']:.0f}"
                  + (": investigate" if far else ""))
            by.setdefault((o["name"], o.get("what", ""), k), []).append(o["t"])
    for (name, what, k), ts in sorted(by.items()):
        if any(b - a <= WINDOW_H * 3600 for a, b in zip(ts, ts[REPEAT - 1:])):
            print(f"investigate: {name} {what} {k}: {REPEAT} hits within {WINDOW_H} h")
    print(f"{len(ev)} runs, {sum(1 for o in ev if o['over'])} past a limit")


def run(name, cmd):
    t0, r0 = time.time(), resource.getrusage(resource.RUSAGE_CHILDREN)
    rc = subprocess.call(cmd)
    r1 = resource.getrusage(resource.RUSAGE_CHILDREN)
    check(name, r1.ru_utime + r1.ru_stime - r0.ru_utime - r0.ru_stime, time.time() - t0)
    return 128 - rc if rc < 0 else rc


def tests(jobs, part):
    """Every default test as its own process, `jobs` at a time; the ones near a limit again alone,
    as this concurrent run inflates wall."""
    from concurrent.futures import ThreadPoolExecutor
    from pertest import default_tests, test_env, timed
    env = test_env()
    todo = sorted(default_tests([], set(), ROOT), key=lambda t: (t[2], t[3]))[part[0] - 1::part[1]]
    print(f"{len(todo)} default tests in {len({t[2] for t in todo})} binaries, {jobs} at a time")

    def one(t):
        exe, cwd, _, n = t
        return t, *timed([exe, "--exact", n, "--test-threads=1"], cwd, env)[:3]
    with ThreadPoolExecutor(jobs) as ex:
        res = list(ex.map(one, todo))
    failed = [t[3] for t, rc, _, _ in res if rc]
    again = [(cpu, t) for t, _, cpu, wall in res if cpu > LIMITS["test"][0] / 2 or wall > LIMITS["test"][1] / 2]
    print(f"{sum(r[2] for r in res):.0f} CPU-s in all; {len(failed)} failed: {' '.join(failed[:10]) or 'none'}; {len(again)} near a limit, timed again alone:")
    hits = 0
    for _, t in sorted(again, key=lambda x: -x[0]):
        _, _, cpu, wall = one(t)
        hits += check("test", cpu, wall, f"{t[2]} {t[3]}")
    print(f"{hits} tests past a limit")


if __name__ == "__main__":
    a = sys.argv[1:]
    if a[:1] == ["run"] and len(a) > 2 and a[1] in LIMITS:
        sys.exit(run(a[1], a[2:]))
    elif a[:1] == ["check"] and len(a) == 4 and a[1] in LIMITS:
        check(a[1], float(a[2]), float(a[3]))
    elif a[:1] == ["summary"] and len(a) < 3:
        summary(float(a[1]) if len(a) == 2 else 0)
    elif a[:1] == ["tests"]:
        part = tuple(map(int, a[a.index("--part") + 1].split("/"))) if "--part" in a else (1, 1)
        tests(int(a[a.index("--jobs") + 1]) if "--jobs" in a else max(1, os.cpu_count() // 2), part)
    else:
        sys.exit(__doc__)
