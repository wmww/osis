#!/usr/bin/env python3
"""Tests tools/policy.py (doc_refs.py and code_refs.py with it) by planting violations, at least one
per check, in a copy of the working tree and asserting each is reported, and a near miss is not.
A check that silently stops finding violations would otherwise pass every gate. Exit 1 on a mismatch."""
import os, re, shutil, subprocess, sys, tempfile

sys.dont_write_bytecode = True
TOOLS = os.path.dirname(os.path.abspath(__file__))
ROOT = os.path.dirname(TOOLS)
fails = 0


def fail(msg):
    global fails
    print(f"FAIL {msg}")
    fails = 1


ISSUE = "issues/sync-unbuilt.md"
OLD = "tools/old-words.toml"
V = "OSIS" + "_"  # split, so this file names no variable env_vars would count
# (path, old text or None to append, new text)
PLANTS = [
    # lints, test = false, android, dependencies
    ("core/base/Cargo.toml", "[lints]\nworkspace = true\n", ""),
    ("core/test/crdt-model/Cargo.toml", 'unsafe_code = "forbid"', 'unsafe_code = "deny"'),
    ("app/android/Cargo.toml", 'unsafe_code = "deny"', 'unsafe_code = "allow"'),
    ("core/test/crdt-model/src/lib.rs", None, "\n#[cfg(test)]\nmod planted {}\n"),
    ("core/schema/src/lib.rs", None, "\n/// ```\n/// planted();\n/// ```\nfn planted_doc() {}\n"),
    ("core/schema/src/bin/osis-schema-gen.rs", None, "\n#[cfg(test)]\nmod planted {}\n"),
    ("core/crypto/Cargo.toml", "[dependencies]\n", '[dependencies]\nplanted-dep = "1"\n'),
    # env_vars
    ("core/base/src/format.rs", None, f'\nconst _P: &str = "{V}PROBE_PLANTED";\n'),
    ("tools/gate.sh", None, f"\n# {V}PLANTED_UNKNOWN\n"),
    ("core/base/testenv-known.txt", None, f"{V}PLANTED_UNUSED\n"),
    # real_lan_tests
    ("core/sync/tests/it/flows.rs", None, "\nfn planted_lan() { Lan::bind(4242); }\n"
     "fn planted_bare() { let _ = Config { runtime: Runtime::Own, x: 1 }; }\n"
     "fn planted_default() { let mut cfg = Config::default(); cfg.runtime = Runtime::Tokio; }\n"
     "fn near_miss() { Lan::bind(0); Lan::bind(s.port()); }\n"),
    ("core/transport/src/lib.rs", None, "\n#[cfg(test)]\nmod planted_lan { fn f() { Lan::bind(4243); } }\n"),
    ("cli/tests/it/cli.rs", None, "\nfn planted_cli() { Command::new(OSIS).arg(\"x\"); }\n"),
    # ignore_issues: an issue that does not exist, one not naming the test
    ("core/base/src/planted_ignore.rs", None, "#[test]\n#[ignore = \"issues/planted-missing.md\"]\nfn planted_ignored_gone() {}\n"
     f"#[test]\n#[ignore = \"{ISSUE}\"]\nfn planted_ignored_unnamed() {{}}\n"),
    # row_prefixes
    ("core/sync/src/life.rs", None, '\nconst PLANTED_ROW: &[u8] = b"zq/";\nconst PLANTED_SUB: &[u8] = b"zq/x";\nfn planted_inline() -> &\'static [u8] { b"zr/k" }\n'),
    # swallowed_failures, sync_hashed; near misses: a line saying why, a comment
    ("core/sync/src/life.rs", None, "\nfn planted_swallowed() { let _x = engine.peers(3).unwrap_or_default(); }\n"
     "fn planted_said() { let _x = engine.peers(4).ok(); } // not an answer: a trace\n"
     "struct PlantedMap(HashMap<u8, u8>);\n// planted HashSet\n"),
    # signer_idents; near miss: a string
    ("core/base/src/format.rs", None, '\nfn planted_sig' 'ner() { let _ = "sig' 'ner"; }\n'),
    # promises: an id the board lacks
    ("core/base/src/planted_promise.rs", None, "// promise: planted-promise\n#[test]\nfn planted_promised() {}\n"),
    # pinned_seeds
    ("core/sync/tests/it/faults.rs", None, "\nfn planted_seed() { let _ = World::new(77); let _ = world(0, 3); let _ = w.history(5); }\n"),
    # doc_refs
    ("notes/build.md", None, "\nSee notes/no-such-planted.md and notes/gate.md, Planted Nonexistent Section.\n"),
    # code_refs: a stale name, a listed name now in the code, a duplicate listed line
    ("notes/build.md", None, "\nSee `Engine::planted_gone_fn` and `planted_listed_name`.\n"),
    ("tools/code_refs_allow.txt", None, "planted_listed_name  placeholder\nEngine  placeholder\nplanted_listed_name  placeholder\n"),
    # files made after the `git add`, untracked: cited, they count (a near miss)
    ("core/base/src/planted_fresh.rs", None, "fn planted_fresh_fn() {}\n"),
    # code_refs in doc comments: a name only a comment keeps, a type's member it lacks
    ("core/base/src/planted_doc.rs", None, "/// `planted_doc_gone` and `PlantedDoc::gone`.\npub struct PlantedDoc {\n    pub here: u8, // planted_doc_gone\n}\n"),
    ("notes/planted-fresh.md", None, "# Fresh\n> Summary: planted.\n"),
    ("notes/build.md", None, "\nSee notes/planted-fresh.md, `core/base/src/planted_fresh.rs` and `planted_fresh_fn`.\n"),
    # old_words, whose lines git finds first: mixed case, a case-sensitive word, a lookahead's `$` at a line's end
    # (split, so this file names none)
    ("notes/testing.md", None, "\nThey came the Way " "In\nand left.\n"),
    ("core/base/src/format.rs", None, "\nstruct Wall" "Ms;\n"),
    # an old word in a file its entry's `ok` does not name; one it names (a near miss)
    ("notes/build.md", None, "\nBy a grant sig" "nal.\n"),
    ("issues/what-ephemeral-means.md", None, "\nA kee" "per.\n"),
    # a word refused in texts alone: a use, and near misses: the code's name, a file's, and the code itself
    ("notes/fast.md", None, "\nIts fron" "tier.\n"),
    ("notes/sync.md", None, "\nIts `fron" "tier`.\n"),
    ("core/base/src/format.rs", None, "\n// a planted fron" "tier\n"),
    # role words: a CamelCase compound; crdt keeps its cycle-break sense; Tess's files are not read
    ("core/base/src/format.rs", None, "\nenum Dem" "oteLink {}\n"),
    ("core/crdt/src/lib.rs", None, "\n// a cycle's edge is de" "moted\n"),
    ("spec/overview.md", None, "\n- Dem" "oting the author on one thing, by a min" "ter.\n"),
    ("vision/abstract-model.md", None, "\n- Dem" "oting the author.\n"),
    # bookkeeping
    ("notes/planted-nosummary.md", None, "# Planted\n\nNo summary.\n"),
    ("issues/planted-tags.md", None, "# Planted\n> Summary: planted.\n> Priority: normal\n> Tags: engine, perf\n"),
    ("issues/planted-noprio.md", None, "# Planted\n> Summary: planted.\n> Tags: engine\n"),
    ("spec/wire.md", None, "\n## Planted (decided)\n"),
    ("notes/engine-lost-access.md", None, "\n## Nothing taken here\n"),
    ("notes/planted-plan.md", None, "# Planted\n> Summary: planted.\n"),
]

EXPECT = [  # regexes the output must hold
    r"core/base: needs \[lints\] workspace = true",
    r"core/test/crdt-model: model needs \[lints.rust\] unsafe_code",
    r"app/android: needs the workspace lints",
    r"core/test/crdt-model: \[lib\] test = false but src/ has #\[cfg\(test\)\]",
    r"core/schema/src/lib\.rs: doctest = false but it has a doctest",
    r"core/schema: bin osis-schema-gen has test = false",
    r"dependency `planted-dep` \(core/crypto\) has no line",
    r"core/base/src/format\.rs:\d+: OSIS[_]PROBE_PLANTED is a throwaway probe",
    r"tools/gate\.sh:\d+: OSIS[_]PLANTED_UNKNOWN is read but not in",
    r"core/base/testenv-known\.txt:\d+: OSIS[_]PLANTED_UNUSED is listed but nothing reads it",
    r"core/sync/tests/it/flows\.rs: Lan::bind in a test on a fixed port: fn planted_lan",
    r"core/sync/tests/it/flows\.rs: a test node from a bare Config is on the real LAN: Config \{ runtime",
    r"core/sync/tests/it/flows\.rs: a test node from a bare Config is on the real LAN: let mut cfg",
    r"core/transport/src/lib\.rs: Lan::bind in a test on a fixed port",
    r"cli/tests/it/cli\.rs: runs osis without --no-lan: fn planted_cli",
    r"core/base/src/planted_ignore\.rs:2: #\[ignore\] names issues/planted-missing\.md, which does not exist",
    r"core/base/src/planted_ignore\.rs:5: #\[ignore\] names issues/sync-unbuilt\.md, which does not name the test planted_ignored_unnamed",
    r"sync store: row key 'zq/x' \(core/sync/src/life\.rs:\d+ PLANTED_SUB\) and 'zq/' \(core/sync/src/life\.rs:\d+ PLANTED_ROW\) collide|sync store: row key 'zq/' \(core/sync/src/life\.rs:\d+ PLANTED_ROW\) and 'zq/x' \(core/sync/src/life\.rs:\d+ PLANTED_SUB\) collide",
    r"core/sync/src/life\.rs: a row key `b\"zr/\.\.\.` written as a literal",
    r"core/sync/src/life\.rs:\d+: an engine or store call's error read as an answer",
    r"core/sync/src/life\.rs:\d+: a hashed collection in sync",
    r"core/base/src/format\.rs:\d+: identifier `planted_sig" "ner`",
    r"core/base/src/planted_promise\.rs: test planted_promised names promise 'planted-promise'",
    r"core/sync/tests/it/faults\.rs:\d+: World::new\(77, \.\.\) pins a seed",
    r"notes/build\.md:\d+: notes/no-such-planted\.md does not exist",
    r"notes/build\.md:\d+: notes/gate\.md, \"planted nonexistent section\": no such section",
    r"notes/build\.md:\d+: `planted_gone_fn`: no such name",
    r"core/base/src/planted_doc\.rs:1: `planted_doc_gone`: no such name",
    r"core/base/src/planted_doc\.rs:1: `PlantedDoc::gone`: no `gone` in the code's `PlantedDoc`",
    r"tools/code_refs_allow\.txt:\d+: `Engine` is in the code",
    r"tools/code_refs_allow\.txt:\d+: `planted_listed_name` listed twice",
    r'notes/testing\.md:\d+: uses "way in"',
    r'core/base/src/format\.rs:\d+: uses "Wall' 'Ms"',
    r'notes/build\.md:\d+: uses "grant sig' 'nal"',
    r'notes/fast\.md:\d+: uses "fron' 'tier"',
    r'core/base/src/format\.rs:\d+: uses "dem' 'ote"',
    r'spec/overview\.md:\d+: uses "min' 'ter"',
    r'spec/overview\.md:\d+: uses "dem' 'ote"',
    r"notes/planted-nosummary\.md: no `> Summary",
    r"issues/planted-tags\.md: tag `perf` is not in",
    r"issues/planted-noprio\.md: no `> Priority",
    r"spec/wire\.md:\d+: heading records a decision",
    r"notes/planted-plan\.md: a note named as a brief",
]
ABSENT = [  # near misses: what the plants show must not be reported
    r"core/sync/tests/it/flows\.rs: Lan::bind in a test on a fixed port: fn near_miss",
    r"core/transport/src/lib\.rs:\d+: `",
    r"notes/build\.md:\d+: `eager",
    r"complaints/planted",
    r"Account\.tla",
    r"faults\.rs:\d+: (world|history)\(",
    r"planted.fresh",
    r"(?s)(read as an answer.*){2}|(a hashed collection.*){2}|(identifier `.*){2}",
    r'core/crdt/src/lib\.rs:\d+: uses "de' 'mote"',
    r'issues/what-ephemeral-means\.md:\d+: uses "kee' 'per"',
    r'(notes/sync\.md|format\.rs):\d+: uses "fron' 'tier"',
    r'vision/abstract-model\.md:\d+: uses "dem' 'ote"',
    r"engine-lost-access\.md:\d+: heading",
    r"issues/planted-tags\.md: tag `engine`",
]

# (path, text or None to delete the file, new text, what is reported of a file the landing leaves alone)
LANDINGS = [
    ("issues/schemas.md", None, "", r"^notes/versioning\.md:\d+: issues/schemas\.md does not exist"),
    ("notes/gate.md", "## Time limits", "## Limits", r"^tools/limits\.py:\d+: notes/gate\.md, \"time limits"),
    ("notes/architecture.md", "`blake3`", "blake3", r"^dependency `blake3`"),
    ("notes/promises.md", "- [", "- x[", r"^core/.*names promise"),
    (OLD, "# ---- refused everywhere ----\n", "# ---- refused everywhere ----\n\"planted\" = { now = \"x\", find = '\\bBLAKE3\\b' }\n", r'^spec/data-model\.md:\d+: uses "planted"'),
]


def main():
    files = subprocess.run(["git", "ls-files", "-co", "--exclude-standard", "-z"], cwd=ROOT, check=True,
                           capture_output=True).stdout.decode().split("\0")
    with tempfile.TemporaryDirectory(prefix="policy-test-") as d:
        for f in files:
            if f and os.path.isfile(os.path.join(ROOT, f)) and not os.path.islink(os.path.join(ROOT, f)):
                os.makedirs(os.path.dirname(os.path.join(d, f)), exist_ok=True)
                shutil.copyfile(os.path.join(ROOT, f), os.path.join(d, f))

        def policy():
            r = subprocess.run([sys.executable, "-B", "tools/policy.py"], cwd=d, capture_output=True, text=True)
            return r.returncode, r.stdout + r.stderr

        git = lambda *a: subprocess.run(["git", *a], cwd=d, check=True, capture_output=True)
        git("init", "-q")
        git("add", "-A")  # doc_refs reads `git ls-files`
        for path, old, new in PLANTS:
            p = os.path.join(d, path)
            # an appended plant needs no file: a deleted fixture file is planted afresh
            text = open(p).read() if old is not None or os.path.exists(p) else ""
            os.makedirs(os.path.dirname(p), exist_ok=True)
            if old is None:
                text += new
            elif text.count(old) != 1:
                fail(f"plant {path}: {old!r} is not there once")
                continue
            else:
                text = text.replace(old, new)
            open(p, "w").write(text)
        code, out = policy()
        if code == 0:
            fail("policy.py passed the planted tree")
        for e in EXPECT:
            if not re.search(e, out):
                fail(f"not reported: {e}")
        for e in ABSENT:
            if re.search(e, out):
                fail(f"reported a near miss: {e}")
        # landings that leave what they make wrong elsewhere: policy reads the tree, not the change
        git("-c", "user.name=x", "-c", "user.email=x", "commit", "-qm", "clean")  # the index: the tree before the plants
        for path, old, new, want in LANDINGS:
            git("reset", "-q", "--hard")
            git("clean", "-fdq")
            p = os.path.join(d, path)
            if old is None:
                os.remove(p)
            else:
                text = open(p).read()
                if old not in text:
                    fail(f"landing {path}: {old!r} is not there")
                open(p, "w").write(text.replace(old, new))
            git("add", "-A")
            code, one = policy()
            if code == 0 or not re.search(want, one, re.M):
                fail(f"landing {path}: not reported: {want}")
        if fails:
            print(out)
    print("policy_test: " + ("FAILED" if fails else f"ok, {len(EXPECT)} planted violations found, {len(ABSENT)} near misses passed, {len(LANDINGS)} landings found wrong elsewhere"))
    return fails


if __name__ == "__main__":
    sys.exit(main())
