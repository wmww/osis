#!/usr/bin/env python3
"""Time limits (notes/gate.md, Time limits): what a gate and a hold of the heavy lock may take. A run past
one is named, never failed.

  tools/limits.py check NAME CPU WALL   judge a measured run (tools/gate.sh, tools/heavy)"""
import os, sys

# (CPU-s, wall s) on ostrich, the slowest box: a little above what a run takes there. `gate` and
# `gate.hold` are Tess's 10-minute cap, raised only by her.
LIMITS = {
    "gate": (8188, 598),        # the whole gate, its builds and its lock wait left out
    "gate.hold": (7233, 460),   # its hold of the heavy lock: every test
    "heavy": (5060, 598),       # any other hold: past it, stopped while a gate waits
    "heavy.short": (115, 230),  # tools/heavy --short: a cap, past which the run goes to a hold
}


def check(name, cpu, wall):
    lim = LIMITS[name]
    over = [k for k, v, l in (("CPU", cpu, lim[0]), ("wall", wall, lim[1])) if v > l]
    line = f"{name}: CPU {cpu:.0f}/{lim[0]} s, wall {wall:.0f}/{lim[1]} s"
    print(f"LIMIT {line}, over in {' and '.join(over)} at load {os.getloadavg()[0]:.0f} (notes/gate.md, Time limits)" if over else f"   limit {line}")


if __name__ == "__main__":
    a = sys.argv[1:]
    if a[:1] != ["check"] or len(a) != 4 or a[1] not in LIMITS:
        sys.exit(__doc__)
    check(a[1], float(a[2]), float(a[3]))
