#!/usr/bin/env python3
"""Whether each crate's tests compared every kind of derived value of its own with a fresh run
(osis_base::memo::Kind; notes/test-harnesses.md, The comparisons).

  tools/memo_kinds.py DIR   DIR: what test runs with OSIS_MEMO_KINDS=DIR wrote, a file per crate

Prints each crate's kinds computed and compared. Exit 1 when a crate's tests computed a kind made in its
own sources and never compared one: no kept value of it is asked for after a change, so a read it makes
without its stamp is found by nothing. A kind of another crate is that crate's to compare; osis-base's own
are its tests'."""
import os, re, sys

NAME = re.compile(r'^name = "(.*)"', re.M)


def crate_of(path):
    """The package whose sources hold `path`."""
    d = os.path.dirname(path)
    while d:
        m = os.path.join(d, "Cargo.toml")
        if os.path.exists(m):
            return NAME.search(open(m).read()).group(1)
        d = os.path.dirname(d)
    return None


def read(path):
    """{what: {kind: file}} of one crate's file."""
    out = {"computed": {}, "compared": {}}
    for l in open(path).read().splitlines():
        what, kind, at = l.split("\t")
        if not kind.startswith("test "):
            out[what].setdefault(kind, at)
    return out


def main(d):
    bad = []
    for crate in sorted(os.listdir(d)):
        if crate == "osis-base":
            continue
        r = read(os.path.join(d, crate))
        print(f"{crate}: {len(r['computed'])} kinds computed, {len(r['computed'].keys() & r['compared'].keys())} compared")
        bad += [(crate, k, at) for k, at in sorted(r["computed"].items()) if k not in r["compared"] and crate_of(at) == crate]
    for crate, k, at in bad:
        print(f"memo_kinds: no test of {crate} compares `{k}` ({at}): one asks for a kept value of it after something else changed, on a thread that counts no costs")
    return 1 if bad else 0


if __name__ == "__main__":
    if len(sys.argv) != 2:
        sys.exit(__doc__)
    sys.exit(main(sys.argv[1]))
