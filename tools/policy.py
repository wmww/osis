#!/usr/bin/env python3
"""Policy checks (notes/gate.md, Policy checks), each failure naming its rule: workspace lints on
(so the compiler forbids unsafe; app/android denies it and keeps its one block), every external
dependency has its line in notes/architecture.md §5, no target marked `test = false` /
`doctest = false` has tests that would silently not run,
core/base/testenv-known.txt lists exactly the `OSIS_*` variables the sources name (`env_vars`),
fork queries stay in their places (`fork_types`), no test binds the real LAN port or announces on the
real LAN (`real_lan_tests`), a test peer ticks through its wake (`peer_ticks`), world copies stay
test-only (`test_copies`), hooks committing past the writer's rules stay test-only (`hostile_hooks`), only the engine's `apply::checked` vouches for checked delta bytes
(`checked_bytes`), signature verdicts are read back only where kept (`kept_verdicts`), no new field keeps
stamps beside a plain value (`bare_stamps`), the engine's tests reach past its boundary no more than they do
(`test_reach`), a pending
copy leaves the store only at its chokepoints (`pending_removals`), sync keeps
no hashed collection (`sync_hashed`), sync's tests pin no harness seed (`pinned_seeds`),
tools/test_cost.txt's lines are well formed, at least its floor and name workspace packages (`test_cost`), an
`#[ignore = "..."]` naming an issue names an existing issues/ file that names the test (`ignore_issues`),
union-merged lists have no duplicate and a stale-line check (`union_lists`), a notes section
marked `<!-- registry -->` numbers its items uniquely and increasingly (`registries`), store row keys and sync's
record tags are distinct and never literals (`row_prefixes`, `record_tags`), every pointer into
notes/, issues/ or spec/ names an existing file and section (tools/doc_refs.py), and every code name
notes/ and issues/ cite in backticks exists (tools/code_refs.py), no text uses a removed
concept's word (`dead_words`), and notes, issues and spec keep their bookkeeping lines, issue tags from
a fixed list, no decision headings and no brief/plan/state note names (`bookkeeping`), and every
`// promise: <id>` names a promise of notes/promises.md (tools/promises.py).
Usage: python3 tools/policy.py [--baseline [REF]]   (every workspace member, the GUI's included;
vendored crates under libs/kit/patches/ are not ours and are skipped; exit 1 on any violation).
--baseline prints and fails on only the violations REF (default origin/main) does not have, matched
by message with line numbers dropped; REF's own policy runs on its tree beside this one's checks, its
output cached per commit under policy-baseline/ in the common git dir."""
import collections, functools, glob, itertools, multiprocessing, os, re, shutil, stat, subprocess, sys, tempfile

sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))
import code_refs, doc_refs, gate_failures, promises
from rustsrc import ROOT, has, members as workspace_members, read, rs_files, toml as load

errs = []
ws = load(os.path.join(ROOT, "Cargo.toml"))
internal = {n for n, d in ws["workspace"]["dependencies"].items() if isinstance(d, dict) and "path" in d}
members = sorted(workspace_members())


def code(text):
    """`text` without its `//` comments."""
    return re.sub(r"//[^\n]*", "", text)


@functools.cache
def code_of(path):
    """`path`'s text without its `//` comments, made once per run."""
    return code(read(path))


CODE_TOPS = ("core", "cli", "libs", "app")


@functools.cache
def all_files():
    """(path, path from the root) of every file under CODE_TOPS, schema/ and tools/, not under
    target/ or vendored patches/: the one walk every check filters."""
    out = []
    for top in CODE_TOPS + ("schema", "tools"):
        for dirpath, dirs, files in os.walk(os.path.join(ROOT, top)):
            dirs[:] = sorted(d for d in dirs if d not in ("target", "patches"))
            for f in sorted(files):
                out.append((os.path.join(dirpath, f), os.path.relpath(os.path.join(dirpath, f), ROOT)))
    return out


def walk(tops, exts):
    """The files of `all_files` under the `tops` dirs ending in one of `exts`."""
    tops = tuple(t + "/" for t in tops)
    return [(p, rel) for p, rel in all_files() if rel.startswith(tops) and rel.endswith(exts)]

arch = open(os.path.join(ROOT, "notes/architecture.md")).read()
allow = arch.split("## 5. Dependency allowlist", 1)[-1].split("\n## ", 1)[0]

def dep_tables(manifest):
    for key in ("dependencies", "dev-dependencies", "build-dependencies"):
        yield manifest.get(key, {})
    for t in manifest.get("target", {}).values():
        for key in ("dependencies", "dev-dependencies", "build-dependencies"):
            yield t.get(key, {})

# app/android's unsafe blocks (one allowed)
android_unsafe = []
external = {n: "workspace" for n, d in ws["workspace"]["dependencies"].items() if n not in internal}
UNSAFE = re.compile(r"\bunsafe\s*(\{|fn\b|impl\b|trait\b|extern\b)")
DOCTEST = re.compile(r"^\s*//[/!]\s*```(?!text)")  # an opening fence rustdoc compiles

def test_off_violations(m, rel, man):
    """Targets with tests turned off must have none (notes/gate.md, Policy checks)."""
    lib = man.get("lib", {})
    srcs = glob.glob(os.path.join(m, "src/**/*.rs"), recursive=True)
    lib_srcs = [s for s in srcs if "/src/bin/" not in s and not s.endswith("/src/main.rs")]
    if lib.get("test") is False and any("#[cfg(test)]" in read(s) for s in lib_srcs):
        yield f"{rel}: [lib] test = false but src/ has #[cfg(test)]"
    if lib.get("doctest") is False:
        for s in lib_srcs:
            fences = [l for l in read(s).split("\n") if "```" in l and re.match(r"^\s*//[/!]\s*```", l)]
            if any(DOCTEST.match(l) for l in fences[::2]):
                yield f"{os.path.relpath(s, ROOT)}: doctest = false but it has a doctest"
    for b in man.get("bin", []):
        paths = [b["path"]] if "path" in b else [f"src/bin/{b['name']}.rs", "src/main.rs"]
        path = next((os.path.join(m, p) for p in paths if os.path.exists(os.path.join(m, p))), None)
        if b.get("test") is False and path and "#[cfg(test)]" in read(path):
            yield f"{rel}: bin {b['name']} has test = false but #[cfg(test)]"

for m in members:
    rel = os.path.relpath(m, ROOT)
    man = load(os.path.join(m, "Cargo.toml"))
    lints = man.get("lints", {})
    is_model = rel.startswith(("core/test/crdt-model", "core/test/roles-model"))
    # app/android: the workspace lints with unsafe_code at deny, for its one unsafe call (the NDK
    # makes a native window of the view's Surface only through a raw JNI call; notes/android.md)
    is_android = rel == "app/android"
    if is_android:
        want = {"rust": {"unsafe_code": "deny"}, "clippy": ws["workspace"].get("lints", {}).get("clippy", {})}
        if lints != want:
            errs.append(f"{rel}: needs the workspace lints with [lints.rust] unsafe_code = \"deny\"")
    elif is_model:
        if lints.get("rust", {}).get("unsafe_code") != "forbid":
            errs.append(f"{rel}: model needs [lints.rust] unsafe_code = \"forbid\"")
    elif lints.get("workspace") is not True:
        errs.append(f"{rel}: needs [lints] workspace = true")
    errs.extend(test_off_violations(m, rel, man))
    for table in dep_tables(man):
        for name, spec in table.items():
            if name in internal or (isinstance(spec, dict) and "path" in spec):
                continue
            external.setdefault(name, rel)
    # elsewhere the workspace lint (or a model's own) forbids unsafe: the compiler refuses it
    for src in rs_files(m, members) if is_android else []:
        srel = os.path.relpath(src, ROOT)
        lines = read(src).splitlines()
        for i, line in enumerate(lines, 1):
            if UNSAFE.search(code(line)):
                # app/android's one unsafe block, under its SAFETY comment
                if line.strip().startswith("unsafe {") and any(l.strip().startswith("// SAFETY:") for l in lines[max(0, i - 4):i - 1]):
                    android_unsafe.append(srel)
                    continue
                errs.append(f"{srel}:{i}: unsafe code")

if len(android_unsafe) > 1:
    errs.append(f"app/android: {len(android_unsafe)} unsafe blocks; it may have one ({', '.join(android_unsafe)})")

for name, where in sorted(external.items()):
    if f"`{name}`" not in allow:
        errs.append(f"dependency `{name}` ({where}) has no line in notes/architecture.md §5")

REGISTRY = "<!-- registry -->"


def registries():
    """A notes section marked as a registry (REGISTRY on the line under its heading: its items are
    cited by number elsewhere, `OPEN 10`, finding 31) numbers its top-level items uniquely and in
    increasing order: two branches each adding the next number collide, and a reader of either
    citation finds the wrong item. A new item takes the next number at rebase time."""
    for path in glob.glob(os.path.join(ROOT, "notes", "**", "*.md"), recursive=True):
        rel = os.path.relpath(path, ROOT)
        lines = read(path).splitlines()
        for i, line in enumerate(lines):
            if line.strip() != REGISTRY:
                continue
            if i == 0 or not lines[i - 1].startswith("#"):
                yield f"{rel}:{i + 1}: {REGISTRY} belongs on the line under a section's heading"
                continue
            last = None
            for n, item in enumerate(lines[i + 1:], i + 2):
                if item.startswith("#"):
                    break
                m = re.match(r"(\d+)\. ", item)
                if not m:
                    continue
                k = int(m[1])
                if last is not None and k <= last:
                    yield f"{rel}:{n}: registry item {k} after {last} in {lines[i - 1].strip()}: numbers unique and increasing (take the next free number at rebase time)"
                last = k


def env_vars():
    """core/base/testenv-known.txt names every `OSIS_*` variable the repo's sources name, and no other
    (a set variable it lacks fails the harnesses as a typo). Each finding by file:line: a stale name
    at its line in the list, an unlisted one where it is first named."""
    listed = "core/base/testenv-known.txt"
    known = {}
    for n, line in enumerate(open(os.path.join(ROOT, listed)), 1):
        for v in line.split():
            known.setdefault(v, n)
    used = {}  # each name, where it is first named
    for path, rel in walk(CODE_TOPS + ("tools",), (".rs", ".sh", ".py", ".toml")):
        text = read(path)
        # a name ending in `_` is a prefix (a filter over the environment)
        # the `\b` as a lookbehind after the literal, for speed (`has`)
        for m in re.finditer(r"OSIS_(?<!\wOSIS_)[A-Z0-9_]+", text):
            if not m[0].endswith("_") and m[0] not in used:
                used[m[0]] = f"{rel}:{text.count(chr(10), 0, m.start()) + 1}"
    for v in sorted(v for v in used if v not in known and v.startswith("OSIS_PROBE_")):
        yield f"{used[v]}: {v} is a throwaway probe (notes/build.md): remove it before committing"
    for v in sorted(v for v in used if v not in known and not v.startswith("OSIS_PROBE_")):
        yield f"{used[v]}: {v} is read but not in {listed}"
    for v in sorted(v for v in known if v not in used):
        yield f"{listed}:{known[v]}: {v} is listed but nothing reads it"

# notes/forks.md, the coherence rule: the fork queries are private to osis-perm and
# the API layer; nothing else names a side or asks whether a fork is open.
# The trust store (core/engine/src/sides.rs) is the rule's second exception: durable sides, fed
# to the walk; its end-to-end tests are core/engine/tests/it/forks.rs, and over real
# connections core/sync/tests/it/forks.rs.
FORK_DIRS = ("core/perm/", "core/osis/", "core/engine/src/sides.rs", "core/engine/tests/it/forks.rs", "core/sync/tests/it/forks.rs")
FORK_CALLS = re.compile(r"\.(set_trust|forks|seed_commits|defeated)\s*\(")
# The engine's own fork names (the store and its event) outside the store itself: only its
# hooks (the `Core` field and the update, commit and rollback calls, the load at open, the
# event's definition and the module's export).
SIDES_NAMES = re.compile(r"\bsides::|\bForkInfo\b|\bForkDetected\b|\.choose\s*\(")
SIDES_HOOKS = ("core/engine/src/engine/mod.rs", "core/engine/src/engine/filing.rs", "core/engine/src/engine/stamped.rs", "core/engine/src/apply/mod.rs", "core/engine/src/events/mod.rs", "core/engine/src/lib.rs")

def fork_types():
    for path, rel in walk(("core",), ".rs"):
        if rel.startswith(FORK_DIRS) or rel.startswith("core/test/"):
            continue
        # the public `osis` calls (`forks`, `choose_side`) are for every app; the names
        # are checked inside core only
        if has(FORK_CALLS, code_of(path)):
            yield f"{rel}: calls a fork query of osis-perm (private to osis-perm and the API layer)"
        elif not rel.startswith(SIDES_HOOKS) and has(SIDES_NAMES, code_of(path)):
            yield f"{rel}: names the trust store or its fork event (engine sides.rs, its hooks and the API layer only)"

# notes/testing.md (Conventions): agents run tests side by side, so none binds the real LAN port or
# announces on the real network. `Lan::bind` in tests takes a free port (0, or another socket's);
# `osis` from a CLI test runs with `--no-lan`; a node a test builds starts from
# `internals::Opening` (LAN off), never a bare `Config` with a runtime.
LAN_BIND = re.compile(r"\bLan::bind\(\s*(?!0\s*\)|\w+\.port\(\)\s*\))")
CLI_RUN = re.compile(r"CARGO_BIN_EXE_osis|\bCommand::new\(OSIS\)|\bmain_with\(|\brun\(\[")
NODE_RUNTIME = r"(osis::)?Runtime::(Own|Tokio)"
BARE_NODE = re.compile(r"\bConfig\s*\{[^}]*\bruntime:\s*" + NODE_RUNTIME + r"[^}]*\}")
DEFAULT_CFG = re.compile(r"let mut (\w+)\s*=\s*(osis::)?Config::default\(\)")

def real_lan_tests():
    for path, rel in walk(CODE_TOPS, ".rs"):
        text = code_of(path)
        if "/tests/" not in "/" + rel:
            if "#[cfg(test)]" not in text:
                continue
            text = text.split("#[cfg(test)]", 1)[1]
        for m in BARE_NODE.finditer(text):
            if not re.search(r"\blan:", m[0]):
                yield f"{rel}: a test node from a bare Config is on the real LAN: {' '.join(m[0].split())[:80]} (use internals::Opening)"
        for m in DEFAULT_CFG.finditer(text):
            if re.search(rf"\b{m[1]}\.runtime\s*=\s*{NODE_RUNTIME}", text) and not re.search(rf"\b{m[1]}\.lan\s*=", text):
                yield f"{rel}: a test node from a bare Config is on the real LAN: {m[0]} (use internals::Opening)"
        for line in text.splitlines() if "Lan::bind(" in text or rel.startswith("cli/tests/") else []:
            if LAN_BIND.search(line):
                yield f"{rel}: Lan::bind in a test on a fixed port: {line.strip()[:80]} (use 0 or another socket's port)"
            if rel.startswith("cli/tests/") and CLI_RUN.search(line) and "--no-lan" not in line and "const OSIS" not in line:
                yield f"{rel}: runs osis without --no-lan: {line.strip()[:80]}"

# notes/engine-apply.md (Unjudgeable commits and parts): a test peer runs what is due through `Peer::tick`/`Peer::reexamine`,
# which fetch again what the step woke, as node-sync does; `<peer>.engine.tick()` skips that.
PEER_TICK = re.compile(r"(?<!\bself)\.engine\.(tick|reexamine)\(")

def peer_ticks():
    for path, rel in walk(("core",), ".rs"):
        if ".engine." not in code_of(path):
            continue
        for n, line in enumerate(code_of(path).split("\n"), 1):
            if PEER_TICK.search(line):
                yield f"{rel}:{n}: engine.tick()/reexamine() on a peer skips its wake (use Peer::tick/reexamine)"

# notes/test-harnesses.md (Copied worlds): a test copy is the same node twice (identity, session, rng
# stream), so product code never makes one. Product sources name the copy hooks only in the
# files that define them; tests, the test crates and the LocalPeer harness may use them freely.
COPY_HOOKS = re.compile(r"\btest_copy\w*|\bcopying::|\btest_subscribe_with\b")
COPY_DEFS = {"core/base/src/copying.rs", "core/crypto/src/rng.rs", "core/store/src/memory.rs", "core/store/src/root.rs",
             "core/store/src/backend.rs", "core/store/src/pager.rs", "core/store/src/store.rs", "core/engine/src/engine/testing.rs",
             "core/engine/src/engine/mod.rs", "core/base/src/memo/mod.rs", "core/base/src/memo/effects.rs", "core/engine/src/events/mod.rs",
             "core/engine/src/local_peer.rs", "core/engine/src/engine/commits.rs",
             "core/store/src/cipher.rs", "core/store/src/lib.rs",
             "core/sync/src/driver/mod.rs", "core/sync/src/store/mod.rs", "core/sync/src/store/cipher.rs",
             "core/osis/src/internals.rs", "core/osis/src/manual_net.rs"}

def product_lines(pat, skip):
    """(file, line number) of each line of a member's src/ (core/test's and files `skip(rel)` aside)
    whose code matches `pat`."""
    for m in members:
        for path in glob.glob(os.path.join(m, "src/**/*.rs"), recursive=True):
            rel = os.path.relpath(path, ROOT)
            # `pat` matches within a line, so a file it misses has no line it matches
            if not skip(rel) and not rel.startswith("core/test/") and has(pat, code_of(path)):
                for n, line in enumerate(code_of(path).split("\n"), 1):
                    if pat.search(line):
                        yield rel, n

# notes/node-closure.md (Fetched again): a stored pending copy leaves the store in two engine
# functions alone, `apply::unpend` (applied, or through `drop_pending`) and
# `retention::rewrite_stored` (through `take_parts` and the slot edits), so no path forgets one
# around `Core::unreceived_on`.
PENDING_REMOVED = re.compile(r"\bremove_pending\(")
PENDING_REMOVED_USES = {"core/engine/src/apply/mod.rs": 1, "core/engine/src/retention/pending.rs": 1}

def pending_removals():
    uses = PENDING_REMOVED_USES
    for rel, n in product_lines(PENDING_REMOVED, lambda rel: rel in uses or not rel.startswith("core/engine/src/")):
        yield f"{rel}:{n}: a stored pending copy removed outside its chokepoint (notes/node-closure.md, Fetched again)"
    for rel, want in uses.items():
        n = len(PENDING_REMOVED.findall(code_of(os.path.join(ROOT, rel))))
        if n != want:
            yield f"{rel}: {n} uses of {PENDING_REMOVED.pattern}, want {want} (notes/node-closure.md, Fetched again)"

# notes/sync-driver.md (Failures): in osis-sync an engine, store or ground call's error is returned, taken
# by `FromEngine`, or failed where no `Result` can carry it (`types::OrFail`), never read as an answer
# (a default, a `false`, a skip): a failed read is no answer, and a store failure closes the node.
CALL = r"\b(?:engine|store|ground)\.\w+\((?:[^()]|\([^()]*\))*\)"
SWALLOWED = re.compile(CALL + r"(?:\s*\.and_then\((?:[^()]|\([^()]*(?:\([^()]*\))*[^()]*\))*\))*\s*\.(?:ok\(\)|unwrap_or\w*\(|is_ok\(\)|is_err\(\))"
                       r"|\blet _ = [^;]*\b(?:engine|store)\.\w+\(|\bOk\((?:[^()]|\([^()]*\))*\)[^=]*= [^;]*\b(?:engine|store)\.\w+\(")

# The engine alike: a fallible call's error (a store read, the engine's own `Result` functions,
# named from their signatures: a name also declared infallible is left out) is returned, never
# read as an answer. Its tests, `testing.rs` and the LocalPeer harness aside.
ENGINE_SRC = ("core/engine/src/", "core/store/src/")
ENGINE_SKIP = ("core/engine/src/engine/testing.rs", "core/engine/src/local_peer.rs")
FN_DECL = re.compile(r"\bfn (\w+)\b[^;{]*?[;{]", re.S)
FALLIBLE = re.compile(r"\)\s*->\s*(?:crate::(?:error::)?)?Result<")
ARGS = r"\((?:[^()]|\((?:[^()]|\([^()]*\))*\))*\)"
SWALLOW = r"\s*\.(?:ok\(\)|unwrap_or\w*\(|is_ok\(\)|is_err\(\))"

def product_code(rel):
    """`rel`'s code before its test module."""
    return code_of(os.path.join(ROOT, rel)).split("#[cfg(test)]", 1)[0]

def engine_swallowed():
    files = [os.path.relpath(p, ROOT) for top in ENGINE_SRC for p in glob.glob(os.path.join(ROOT, top, "**/*.rs"), recursive=True)]
    fallible, plain = set(), set()
    for rel in files:
        for m in FN_DECL.finditer(product_code(rel)):
            (fallible if FALLIBLE.search(m[0]) else plain).add(m[1])
    names = "|".join(sorted(fallible - plain))
    call = rf"(?:\b(?:self|tx|j|engine)\.(?:{names})|\bself\.(?:read|run)|\b(?:txn|rows|blobs)\.\w+){ARGS}"
    pat = re.compile(call + SWALLOW + rf"|\blet _ = [^;]*\b(?:self|tx|j|engine)\.(?:{names})\(")
    for rel in files:
        if not rel.startswith("core/engine/src/") or rel in ENGINE_SKIP or os.path.basename(rel).startswith("tests"):
            continue
        for n, line in enumerate(product_code(rel).split("\n"), 1):
            if pat.search(line):
                yield rel, n

def swallowed_failures():
    sync = product_lines(SWALLOWED, lambda rel: not rel.startswith("core/sync/src/"))
    for rel, n in itertools.chain(sync, engine_swallowed()):
        line = read(os.path.join(ROOT, rel)).split("\n")[n - 1]
        # a line saying why it is no answer (a debug trace) is let through, as is one an open
        # issue names (`// swallowed: issues/<name>.md`) while that issue stands
        if "// not an answer:" in line:
            continue
        m = re.search(r"// swallowed: (issues/[\w-]+\.md)", line)
        if m and os.path.exists(os.path.join(ROOT, m[1])):
            continue
        yield f"{rel}:{n}: an engine or store call's error read as an answer (types::OrFail, FromEngine; engine: return it)"

def test_copies():
    for rel, n in product_lines(COPY_HOOKS, lambda rel: rel in COPY_DEFS):
        yield f"{rel}:{n}: a world-copy hook outside tests (notes/test-harnesses.md, Copied worlds)"

# notes/test-harnesses.md (Forged writes): the hooks that commit past the writer's rules are
# test-only; no product code calls them or sets `skip_writer_rules`.
HOSTILE_HOOKS = re.compile(r"\.(?:commit_hostile|commit_forged|take_forged|rotate_boxing_only|rotate_boxing_junk|rotate_leaving_out)\(|\bskip_writer_rules\s*=[^=]")
HOSTILE_DEFS = {"core/engine/src/engine/testing.rs", "core/engine/src/local_peer.rs"}

def hostile_hooks():
    # a member's src/ before its test module (`product_code`), its test files aside
    for m in members:
        for path in glob.glob(os.path.join(m, "src/**/*.rs"), recursive=True):
            rel = os.path.relpath(path, ROOT)
            if rel in HOSTILE_DEFS or rel.startswith("core/test/") or os.path.basename(rel).startswith("tests"):
                continue
            for n, line in enumerate(product_code(rel).split("\n"), 1):
                if HOSTILE_HOOKS.search(line):
                    yield f"{rel}:{n}: a hook committing past the writer's rules outside tests (notes/test-harnesses.md, Forged writes)"

# notes/engine-paged.md (Checked once): `osis_crdt::Checked` vouches that bytes passed the full
# check on this node, and the decode-only readers trust it. Product code builds one only in the
# engine's `apply::checked` (a part `examine` accepted, of a stored record, or a stored state); test modules may
# build them freely.
CHECKED = re.compile(r"\bChecked::verified\b|\bChecked\(")
CHECKED_DEFS = {"core/crdt/src/stream.rs", "core/engine/src/apply/mod.rs"}

def checked_bytes():
    for rel, n in product_lines(CHECKED, lambda rel: rel in CHECKED_DEFS or os.path.basename(rel).startswith("tests_")):
        yield f"{rel}:{n}: osis_crdt::Checked built outside the engine's apply::checked (notes/engine-paged.md, Checked once)"
    # within the engine's file, the one helper
    n = len(CHECKED.findall(code_of(os.path.join(ROOT, "core/engine/src/apply/mod.rs"))))
    if n != 1:
        yield f"core/engine/src/apply/mod.rs: {n} Checked::verified uses, want 1 (apply::checked)"

# notes/engine.md (Signature verdicts): `osis_commit::Signed` vouches that signature bytes verified
# on this node. Product code reads one back from bytes only where this node kept it: a commit
# record's head (`engine/index.rs`) and a pending copy's row (`apply/mod.rs`, `kept_verdict`).
FROM_KEPT = re.compile(r"\bSigned::from_kept\b")
FROM_KEPT_USES = {"core/engine/src/engine/index.rs": 1, "core/engine/src/apply/mod.rs": 1}

def kept_verdicts():
    for rel, n in product_lines(FROM_KEPT, lambda rel: rel in FROM_KEPT_USES or rel == "core/commit/src/header.rs" or os.path.basename(rel).startswith("tests_")):
        yield f"{rel}:{n}: osis_commit::Signed read back outside where this node keeps verdicts (notes/engine.md, Signature verdicts)"
    for rel, want in FROM_KEPT_USES.items():
        n = len(FROM_KEPT.findall(code_of(os.path.join(ROOT, rel))))
        if n != want:
            yield f"{rel}: {n} Signed::from_kept uses, want {want}"

# notes/engine.md (Derived values): a write nobody stamps leaves every verdict that read it stale. A
# container stamps its own writes (`JMap`, `Stamped`, `StampedSet`, `Facts`); a `Stamps` field beside
# a plain one relies on each writer calling `wrote`. These are the ones left, by file: the count
# only falls (issues/core-structure.md, Memo).
BARE_STAMPS = re.compile(r"^\s+(?:pub(?:\([a-z]+\))? )?\w+: (?:(?:osis_base::)?memo::)?Stamps,", re.M)
BARE_STAMPS_LEFT = {
    "core/engine/src/engine/held.rs": 10,
    "core/engine/src/engine/mod.rs": 1,
    "core/engine/src/engine/tree_refs.rs": 1,
    "core/engine/src/engine/view.rs": 1,
    "core/engine/src/per_unit/evidence/mod.rs": 1,
    "core/sync/src/opens/mod.rs": 9,
    "core/sync/src/store/memory.rs": 6,
    "core/sync/src/streams/known.rs": 1,
    "core/sync/src/streams/pull.rs": 1,
    "core/sync/src/streams/want.rs": 1,
}
STAMP_CONTAINERS = ("core/base/src/", "core/store/src/", "core/engine/src/engine/maps.rs", "core/engine/src/engine/commits.rs")

def bare_stamps():
    for path, rel in walk(CODE_TOPS, ".rs"):
        if rel.startswith(STAMP_CONTAINERS):
            continue
        n, want = len(BARE_STAMPS.findall(code_of(path))), BARE_STAMPS_LEFT.get(rel, 0)
        if n > want:
            yield f"{rel}: {n} bare `Stamps` fields, at most {want}: keep the value in a container that stamps its writes (`Stamped`, `JMap`)"
        elif n < want:
            yield f"{rel}: {n} bare `Stamps` fields, {want} allowed: lower its line in tools/policy.py (bare_stamps)"

# notes/test-design.md (What keeps it small): an engine test reads what a user can, and hands a node
# commits. These counts of what the tests still do instead only fall, over all of the engine's test
# code. A count may drift this far below its line before the line must follow.
TEST_REACH_SLACK = 20
TEST_REACH = [
    (re.compile(r"\.core\."), 1088, "reads of `Core` in its tests: claim what a read, listing or roster shows"),
    (re.compile(r"\blp\.(?:sync_all|tell|refer|sealable|hold|show)\("), 1197, "calls in its tests of what `LocalPeer` imitates of sync: write a history (core/engine/tests/it/history)"),
]

def test_reach():
    texts = []
    for path, rel in walk(("core/engine",), ".rs"):
        text = code_of(path)
        if not (rel.startswith("core/engine/tests/") or re.match(r"tests(_\w+)?\.rs$", os.path.basename(rel))):
            text = text.partition("#[cfg(test)]\nmod ")[2]
        texts.append(text)
    for pat, want, what in TEST_REACH:
        n = sum(len(pat.findall(x)) for x in texts)
        if n > want:
            yield f"core/engine: {n} {what} (at most {want}, tools/policy.py TEST_REACH)"
        elif n < want - TEST_REACH_SLACK:
            yield f"core/engine: {n} {what}; {want} allowed: lower it in tools/policy.py (TEST_REACH)"

# notes/sync-test-harness.md (Determinism): a world replays from its seed, so sync's order never comes
# from a hash seed. Sync's product code keeps no hashed collection (BTreeMap/BTreeSet).
HASHED = re.compile(r"\b(HashMap|HashSet)\b")

def sync_hashed():
    for rel, n in product_lines(HASHED, lambda rel: not rel.startswith(("core/sync/src/", "core/engine/src/sync/", "core/engine/src/per_unit/", "core/engine/src/closure/", "core/engine/src/waits/"))):
        yield f"{rel}:{n}: a hashed collection in sync (its order varies per run; use BTreeMap/BTreeSet)"


# notes/principles.md (Never pin a seed of a random test): a bug a random test finds gets a
# hand-written reproducer at seed 0, never its random history replayed on its world seed. Sync's
# harness `world`, `history` and `World::new` take a seed first; in tests a literal one is 0.
PINNED_SEED = re.compile(r"(?<![\w.])(world|history|World::new)\(\s*(0*[1-9][0-9_]*)\s*[,)]")

def pinned_seeds():
    for path, rel in walk(("core/sync/tests",), ".rs"):
        for n, line in enumerate(code_of(path).split("\n"), 1):
            m = PINNED_SEED.search(line)
            if m:
                yield f"{rel}:{n}: {m[1]}({m[2]}, ..) pins a seed (notes/principles.md, Never pin a seed: a hand-written reproducer at seed 0)"


def test_cost():
    lines, bad = gate_failures.budgets(ROOT)
    yield from bad
    crates = set(workspace_members().values())
    for name, g in lines.items():
        if name.split("/")[0] not in crates:
            yield f"{gate_failures.COST}: {name}: want CRATE/NAME, CRATE a workspace package"
        if g < gate_failures.FLOOR:
            yield f"{gate_failures.COST}: {name}: a line under {gate_failures.FLOOR} G holds nothing (gate_failures.FLOOR): drop it"


# Line lists under git's union merge (.gitattributes `merge=union`): a hunk both sides changed keeps
# both, so a line both sides added comes twice (`union_lists` refuses it) and a line one side removed
# beside the other's change comes back: each list needs a check that refuses a stale line, named here.
UNION_STALE = {
    "tools/code_refs_allow.txt": "code_refs: in the code, or cited nowhere",
    "core/base/testenv-known.txt": "env_vars: nothing reads it",
}

def union_lists():
    for line in read(os.path.join(ROOT, ".gitattributes")).splitlines():
        f = line.split()
        if not f or f[0].startswith("#") or "merge=union" not in f[1:]:
            continue
        path = f[0]
        if path not in UNION_STALE:
            yield f".gitattributes: {path} has merge=union but no stale-line check (UNION_STALE in tools/policy.py)"
        if not os.path.isfile(os.path.join(ROOT, path)):
            yield f".gitattributes: {path}: no such file"
            continue
        seen = {}
        for n, item in enumerate(open(os.path.join(ROOT, path)), 1):
            item = item.strip()
            if not item or item.startswith("#"):
                continue
            if item in seen:
                yield f"{path}:{n}: duplicate of line {seen[item]} (drop one)"
            else:
                seen[item] = n

def find_all(text, sub):
    i = text.find(sub)
    while i >= 0:
        yield i
        i = text.find(sub, i + 1)

# Local-row keys share one namespace per store (the engine's, sync's): each kind of row is a byte
# constant, `const NAME: &[u8] = b"...";`, written nowhere else as a literal, and no key constant is
# a prefix of another (a scan of one would read the other's rows). The engine's `node/` names are
# index tables, a namespace of their own.
ROW_STORES = {"engine": ("core/engine/src/",), "sync": ("core/sync/src/",)}
ROW_CONST = re.compile(r'const (\w+): &(?:\'static )?\[u8\] = b"([^"]*)";')
ROW_INLINE = re.compile(r'b"[A-Za-z]{1,3}/')

def row_prefixes():
    for store, tops in ROW_STORES.items():
        keys = []
        for path, rel in all_files():
            if not rel.startswith(tops) or not rel.endswith(".rs"):
                continue
            text = code_of(path)
            for m in ROW_CONST.finditer(text):
                if not m.group(2).startswith("node/"):
                    keys.append((m.group(2), f"{rel}:{text.count(chr(10), 0, m.start()) + 1} {m.group(1)}"))
            for m in ROW_INLINE.finditer(ROW_CONST.sub("", text)):
                yield f"{rel}: a row key `{m.group(0)}...` written as a literal (name it as a `const`, tools/policy.py row_prefixes)"
        for i, (a, wa) in enumerate(keys):
            for b, wb in keys[i + 1:]:
                if a.startswith(b) or b.startswith(a):
                    yield f"{store} store: row key {a!r} ({wa}) and {b!r} ({wb}) collide (one is a prefix of the other)"

# A peer record's rows are keyed by a one-byte tag per kind (sync's `store::rows::tag`): each tag
# is its own byte, named there and nowhere written as a literal.
RECORD_TAGS = "core/sync/src/store/rows.rs"
RECORD_TAG = re.compile(r"const (\w+): u8 = b'(.)';")
RECORD_CALL = re.compile(r"record_(?:put|get|remove)_(?:wide_)?rows?\([^,]*,\s*b'")

def record_tags():
    text = code_of(os.path.join(ROOT, RECORD_TAGS))
    block = text.split("mod tag", 1)[1].split("\n}", 1)[0] if "mod tag" in text else ""
    seen = {}
    for m in RECORD_TAG.finditer(block):
        if m.group(2) in seen:
            yield f"{RECORD_TAGS}: record tags {seen[m.group(2)]} and {m.group(1)} are both b'{m.group(2)}'"
        seen.setdefault(m.group(2), m.group(1))
    for path, rel in all_files():
        if rel.startswith("core/sync/src/") and rel.endswith(".rs") and RECORD_CALL.search(code_of(path)):
            yield f"{rel}: a record row written with a literal tag (name it in {RECORD_TAGS}'s `tag`)"

# An ignored test waits on an issue: its reason names the issue's file, which must exist and name the
# test, so deleting the issue fails until the test runs again or names what it now waits on. A reason
# naming an issue only by word ("issue", a bare slug, `issues/x` without `.md`) names no file to check.
IGNORE = re.compile(r'#\[ignore\s*=\s*"([^"]*)"\]')
ISSUE_FILE = re.compile(r"issues/([A-Za-z0-9_-]+)\.md")
TEST_FN = re.compile(r"^\s*(?:pub\s+)?(?:async\s+)?fn\s+(\w+)")

def ignore_issues():
    for path, rel in walk(CODE_TOPS, ".rs"):
        text = read(path)
        if "#[ignore" not in text:
            continue
        lines = text.split("\n")
        for n, line in enumerate(lines, 1):
            m = IGNORE.search(line)
            if not m or not re.search(r"\bissues?\b", m[1]):
                continue
            files = ISSUE_FILE.findall(m[1])
            if not files:
                yield f"{rel}:{n}: #[ignore = \"{m[1]}\"] names an issue but no issues/<name>.md file"
            fn = next(filter(None, (TEST_FN.search(l) for l in lines[n:n + 10])), None)
            for f in files:
                issue = os.path.join(ROOT, "issues", f + ".md")
                if not os.path.isfile(issue):
                    yield f"{rel}:{n}: #[ignore] names issues/{f}.md, which does not exist (run the test, or name what it waits on)"
                elif fn and not re.search(rf"\b{fn[1]}\b", read(issue)):
                    yield f"{rel}:{n}: #[ignore] names issues/{f}.md, which does not name the test {fn[1]}"


# issues/deprecated-terms.md (Gone): a fully removed concept whose word has no other sense, so no
# text may use it again. The registry itself and history logs are exempt. ASCII patterns (`re.A`), so
# `prefilter` can lower the text.
DEAD_WORDS = {w: re.compile(p, re.A) for w, p in {
    "key actor": r"(?i)\bkey[ _-]?actors?\b",
    "account root": r"(?i)\baccount[ _-]?roots?\b",
    "node root": r"(?i)\bnode[ _-]?roots?\b",
    "account side": r"(?i)\baccount[ _-]?sides?\b",
    "account epoch": r"(?i)\baccount[ _-]?epochs?\b",
    "signing chain": r"(?i)\bsigning[ _-]?chains?\b",
    "chain write": r"(?i)\bchain[ _-]?writes?\b",
    "node card": r"(?i)\bnode[ _-]?cards?\b",
    "reach.0": r"\breach\.0\b",
    "client actor": r"(?i)\bclient[ _-]?actors?\b",
    "main actor": r"(?i)\bmain[ _-]?actors?\b",
    "own actor": r"(?i)\bown[ _-]?actors?\b",
    "link actor": r"(?i)\blink[ _-]?actors?\b",
    "UnknownActor": r"\bUnknownActor\b|\bUNKNOWN_ACTOR\b",
    # a role named as a right (notes/terms.md, Right); "the admin right" alone is a purge right's class
    "rights": r"(?i)(sync|read|write|admin)[ _-]?rights|\bright[ _]to[ _](sync|read|write|admin|administer|grant|rotate)\b",
    "public link": r"(?i)\bpublic[ _-]?links?\b|\bPUBLIC_LINKS?\b",
    # any case and inside identifiers (`MakerFl`, `X_hostile_nomaker`): no sense of it is ours
    "maker": r"(?i)maker",
    # a role grant is a grant (notes/terms.md, Grant); "edge" alone keeps its graph sense
    "edge write": r"(?i)\bedge[ _-]?writes?\b",
    "record edge": r"(?i)\brecord[ _-]?edges?\b",
    "edge-class": r"(?i)\bedge[ _-]class\b",
    "edge departure": r"(?i)\bedge[ _-]departures?\b",
    "admin edge": r"(?i)\badmin[ _-]edges?\b",
    "direct edge": r"(?i)\bdirect[ _-]edges?\b",
    "EdgeWrite": r"\bEdge(Write|Op|Log)\b",
    "Reason::Edge": r"\bReason::Edge\b",
    # a holder is a holder (notes/terms.md, Actor): an actor is a thing with the actor aspect
    "holder actor": r"(?i)\bholder[ _-]?actors?\b",
    "actor grant": r"(?i)\bactor[ _-]grants?\b",
    # "actor" for the thing whose keys, secrets or units are meant, or a proven thing; the aspect
    # sense ("an actor's epochs are random") stays
    "secret actor": r"(?i)\bsecret[ _-]actors?\b|\bunit'?s actor\b|\(actor, (role|epoch|walk|holder)\b",
    "proven actor": r"(?i)\bprov(en|ed|ing) (an? |no )?actors?\b",
    "ActorEpochs": r"ActorEpochs|held_actors|forget_actor\b|MAX_READING_ACTORS|\bby_actor\b|\bactor_(run|role)\b|per_unit::actors|\b(drop|boxed)_actors\b",
    # a thing on a path, or a thing whose secrets are meant (notes/terms.md, Actor, Path)
    "path actor": r"(?i)\b(through|via) (an? |another |the |its )?(ungranted |foreign )?actors?\b|\bforeign[ _-]actors?\b|\breading[ _-]only[ _-]actors?\b",
    "actor chain": r"(?i)\bactor[ _-]?chains?\b",
    # a grant without history (spec/keys.md §8) and a copy's excerpt (spec/sync-judgement.md §2
    # Copies); "cut" keeps its validity sense (spec/validity.md §2.1)
    "cut grant": r"\btests_cut\b|\bCut(To|Granted|Of)\b|\bCut\.tla\b|OSIS_CUT_|\bX_cut|\bcopy_cut\b|\bcut[ _-]cop(y|ies)\b|\bwalk'?s cut\b|\bcut to keys\b",
    # a thing's role-class data is its role parts; a role entry is a store's (spec/sync-store.md §6)
    "role entry data": r"(?i)\brole[ _-]entr(y|ies) (alone )?(gives?|giving|standing|deciding)\b|\bminted with its role entr",
    # keys through holding (notes/keys-holders.md) and steps under the tid (spec/sync-store.md §2)
    "contact card": r"(?i)\bcontact[ _-]?cards?\b",
    "externally grantable": r"(?i)\bexternally[ _-]grantable\b",
    "grant signal": r"(?i)\bgrant[ _-]signals?\b|\bgrant@~0\b",
    "inbox": r"(?i)\binbox(es)?\b",
    "genesis seed": r"(?i)\bgenesis[ _-](seed|step)s?\b",
    "Owner rule": r"(?i)\bowner[ _-]rule\b",
    # minting (notes/terms.md, Mint admin): "under" keeps its unit, epoch and lock senses
    "minted under": r"(?i)\b(minted|mints) under\b",
    # a kept gap is a violation of the strict model (notes/terms.md, Accept)
    "accepted leak": r"(?i)\baccepted (leak|limit)s?\b",
    # a key signs, a thing is signed as: its author (notes/terms.md, Signed as)
    "signer": r"\b[Ss]igners?\b",
    # a thing's epochs are derived or random, internal (notes/terms.md, Derived epoch)
    "dependent thing": r"(?i)\b(in)?dependent things?\b|\b(made|making|makes|make|becoming|became) (\w+ )?independent\b|\ba dependent of\b|\bits independent\b",
    # a model's weaker property is stated as that property, never a named limit
    "named limit": r"(?i)\b(ignorant[ _-]rotation|carried|member|depth[ _-]0|removal) limit\b|\bNoLeakLimit\b",
    # only a thing's writers fire its signals; a stranded node sends a Stranded message
    "external signal": r"(?i)\bexternal[ _-](signal|fire)s?\b",
    "sealed fire": r"(?i)\bsealed[ _-]fires?\b",
    "stranded notice": r"(?i)\bstranded[ _-]notices?\b|\bstranded@~0\b|\bSTRANDED_LIFETIME",
    "read key in force": r"(?i)\bread[ _-]key[ _-]in[ _-]force\b",
    # a unit is under its thing's tid (spec/sync-store.md §2); inside identifiers too
    "sync ID": r"(?i:sync[ _-]?ids?)(?![a-z])",
    # one term per sense (issues/deprecated-terms.md, Gone): untimed admin, judged again, taken in
    # for keys, outdated open, superseding entries, readable excerpt
    "standing admin": r"(?i)\bstanding[ _-]admins?\b",
    "standing judgement": r"(?i)\bstanding[ _-]judge?ments?\b",
    "standing for keys": r"(?i)\bstanding[ _-]for[ _-]keys\b",
    "ended open": r"(?i)\bended[ _-](open|member)s?\b",
    "ending entries": r"(?i)\bending[ _-](entr(y|ies)|marks?)\b",
    "readable end": r"(?i)\breadable[ _-]ends?\b",
    # a removed admin or hostile party, never a scenario (notes/terms.md, Removed admin); inside
    # identifiers too
    "thief": r"(?i)thie(f|ves)|\btheft",
    "stolen": r"(?i)\bstolen\b|\bsteal(s|ing)?\b",
    "accomplice": r"(?i)\baccomplices?\b",
    "ex-admin": r"(?i)\bex-(admin|writer|holder|member)s?\b",
    "malicious": r"(?i)\bmalicious\b",
    # a lowering to write with the may-grant flag, never a named example
    "kiosk": r"(?i)kiosk",
    # a fork, an open fork (notes/terms.md, Fork); inside identifiers too
    "dispute": r"(?i)disput",
    "fight": r"(?i)fight",
    # concurrent epochs, never forks (notes/terms.md, Concurrent epochs): a fork is of a thing
    "epoch fork": r"(?i)\bforks?[ _-]stand\b|\b(epoch|ignorant|read|write|sync)[ _-]forks?\b|\bforked[ _-]roles?\b|\brotations?[ _-]fork(s|ed)?\b"
                  r"|\bfork(s|ed|ing)?[ _-](the|an?|its)[ _-](\w+[ _-])?epochs?\b|\bforks?[ _-]of[ _-](an?[ _-]|the[ _-])?(\w+[ _-])?epochs?\b",
    # a thing in a blind store (notes/terms.md, Blind store); keeper's other senses are allowed where
    # DEAD_WORDS_OK names them
    "kept unread": r"(?i)\b(kept|keeps?|keeping)([ _-][\w'`.]+){0,3}?[ _-]unread\b",
    "keeper": r"(?i)\bkeepers?\b|_keepers?\b|\bkeepers?_",
    # holders are things, keys and the public (notes/terms.md, Holders); "group" keeps its other senses
    "group holder": r"(?i)\bgroup'?s[ _-]members\b|\bthrough[ _-]an?[ _-]groups?\b|\bgroups?[ _-](as[ _-](an?[ _-])?(role[ _-])?)?holders?\b|\bgroup[ _-]grants?\b",
}.items()}
# Files a DEAD_WORDS word stays in until the change its row in issues/deprecated-terms.md (Still in the
# repo) names lands.
DEAD_WORDS_OK = {"actor chain": ("issues/vision-inconsistencies.md",),
                 "node root": ("issues/vision-inconsistencies.md",),
                 "signer": ("issues/vision-inconsistencies.md", "notes/terms.md"),
                 "dependent thing": ("core/engine/tests/it/refs.rs", "core/engine/tests/it/validity.rs", "issues/vision-inconsistencies.md",
                                     "notes/representation.md", "notes/sync-unit-scope.md", "notes/thing-cost.md"),
                 **{w: ("notes/terms.md",) for w in ("thief", "stolen", "accomplice", "ex-admin", "malicious", "kiosk", "dispute", "fight", "kept unread", "group holder")},
                 "keeper": ("notes/terms.md", "issues/connection-lived-data.md", "issues/ephemeral-signals.md", "notes/accounts.md",
                            "notes/committed-views.md", "core/engine/tests/it/setting.rs")}
# Tess's files (CLAUDE.md, Ownership): agents never edit them, so no word check reads them.
HUMAN_OWNED = ("README.md", "CLAUDE.md", "AGENTS.md", "vision/")

# a lowering and a removal (notes/terms.md); "demote" keeps crdt's cycle-break sense there
ROLE_WORDS = {w: re.compile(p, re.A) for w, p in {
    "demote": r"(?i)demot(e|ing)",
    "demotion": r"(?i)demotions?",
    "revoke": r"(?i)revok(e|ing)",
    "revocation": r"(?i)revocations?",
}.items()}
DEMOTE_CRDT = ("core/crdt/", "core/test/crdt-model/", "spec/crdt.md", "notes/crdt.md")

# Words of what the stub design replaced (notes/stubs.md; issues/deprecated-terms.md, Gone): refused
# as DEAD_WORDS are.
STUB_DEAD_WORDS = {w: re.compile(p, re.A) for w, p in {
    "edge piece": r"(?i)\bedge[ _-]?pieces?\b",
    "key part": r"(?i)\bkey[ _-]parts?\b|\bkey_part\w*",
    "public piece": r"(?i)\bpublic[ _-]pieces?\b",
    "held for keys": r"(?i)\bheld[ _-]for[ _-]keys\b",
    "keys-open travel": r"(?i)\bkeys[ _-]open[ _-]travel\b",
    "sync alone": r"(?i)\bsync[ _-]alone\b",
    "follows_public": r"\bfollows_public\b",
    "by_public": r"\bby_public\w*",
    "deliver_copy": r"\bdeliver_copy\b",
    "sealed copy": r"(?i)\bsealed[ _-]cop(y|ies)\b",
    "EdgePiece": r"\bEdgePiece\b",
    "claims_hash": r"\bclaims_hash\b",
    "ClaimSet": r"\bClaimSet\w*",
    "StaticEntry": r"\bStaticEntr\w*",
    "EntryBox": r"\bEntryBox\w*",
    "sync copy": r"(?i)\bsync[ _-]?cop(y|ies)\b",
    "claim walk": r"(?i)\bclaim[ _-]walk\b",
    "greatest wins": r"(?i)\bgreatest wins\b",
    "read-secret credential": r"(?i)\bread[ _-]secret credentials?\b",
    "sync-key credential": r"(?i)\bsync[ _-]key credentials?\b",
    "holders by copies": r"(?i)\bholders? by copies\b",
    "ByRole": r"\bByRole\w*",
    "Departed rule": r"(?i)\bdeparted (rule|clause)\b",
    "static entry": r"(?i)\bstatic[ _-]entr(y|ies)\b",
    "entry box": r"(?i)\bentry[ _-]box(es)?\b",
    "entry block": r"(?i)\bentry[ _-]?blocks?\b|\bENTRY_BLOCK\w*",
    "entry page": r"(?i)\bentry[ _-]?pages?\b|\bENTRY_PAGE\b",
    "EntryKeys": r"\bEntryKeys\b",
    "WallMs": r"\bWallMs\b",
    "minter": r"(?i)\bminters?\b",
    "making commit": r"(?i)(\b|_)making[ _-]commits?(\b|_)",
    "way in": r"(?i)\bways? in\b(?=\s*([.,;:()]|$|\b(from|is|are|at|to|for|it|they|of)\b))",
}.items()}
STUB_DEAD_WORDS_OK = ()


def prefilter(pat):
    r"""A pattern matching a text's `lower()` wherever ASCII `pat` matches the text, scanned fast
    (no `(?i)` or `\b` hides its leading literal from sre): lowering keeps an ASCII match's letters
    in place, and dropping an assertion only widens. None (scan with `pat`) where the rewrite could
    narrow: a lookaround but `(?=`, an escape but `\b \s \w \. \( \)`, a class range or escape, a bare `.`."""
    s = pat.pattern.removeprefix("(?i)")
    bare = re.sub(r"\[[^]]*\]", "", s)
    if re.search(r"\(\?[^:=]|\\[^bsw.()]|\[[^]]*(\w-\w|\\)", s) or re.search(r"(?<!\\)\.", bare):
        return None
    return re.compile(s.replace(r"\b", "").lower(), re.A | re.M)


# No Limit items (notes/terms.md, Writing about them): a weakened property is stated in its weaker
# form.
STATED_LIMIT = re.compile(r"(?i)stated[ _-]?limit", re.A)  # inside identifiers too

DEAD = [(w, p, prefilter(p), DEAD_WORDS_OK.get(w, ())) for w, p in DEAD_WORDS.items()] + \
    [(w, p, prefilter(p), STUB_DEAD_WORDS_OK) for w, p in STUB_DEAD_WORDS.items()] + \
    [("stated limit", STATED_LIMIT, prefilter(STATED_LIMIT), ())] + \
    [(w, p, prefilter(p), DEMOTE_CRDT if w.startswith("demot") else ()) for w, p in ROLE_WORDS.items()]


# The thing a commit is signed as is its author (notes/terms.md, Signed as).
SIGNER_IDENT = re.compile(r"(?i)\w*(?<![a-z])signers?(?![a-z])\w*")
STRING = re.compile(r'"(\\.|[^"\\])*"')


def signer_idents():
    for path, rel in walk(CODE_TOPS + ("tools",), ".rs"):
        text = STRING.sub(lambda m: re.sub(r"[^\n]", " ", m.group()), code_of(path).replace("'\"'", "' '"))
        for m in SIGNER_IDENT.finditer(text):
            tok, at = m.group(), m.start()
            yield f"{rel}:{text.count(chr(10), 0, at) + 1}: identifier `{tok}`: the thing signed as is its author (notes/terms.md, Signed as)"


def dead_words():
    tracked = subprocess.run(["git", "ls-files"], cwd=ROOT, capture_output=True, text=True, check=True).stdout.split("\n")
    skip = ("docs/", "notes/complaints/", "libs/kit/patches/", "issues/deprecated-terms.md", "tools/policy.py") + HUMAN_OWNED
    for rel in tracked:
        if not rel or rel.startswith(skip) or not os.path.exists(os.path.join(ROOT, rel)):
            continue
        text = read(os.path.join(ROOT, rel))
        low = text.lower()
        # a file's lines are scanned only with the words its whole text may hold (one fast search each)
        pats = [(w, p) for w, p, pre, ok in DEAD if not rel.startswith(ok) and (pre is None or pre.search(low))]
        for n, line in enumerate(text.split("\n") if pats else [], 1):
            for word, pat in pats:
                if pat.search(line):
                    yield f"{rel}:{n}: uses \"{word}\", a removed concept (issues/deprecated-terms.md, Gone)"


# The issue tags (CLAUDE.md, Bookkeeping): a new tag is added here, deliberately.
TAGS = {"security", "tests", "tess-call", "performance", "spec", "api", "app", "kit", "cli", "chat", "accounts",
        "android", "base", "bench", "blob", "commit", "core-ask", "crdt", "crypto", "data-model", "engine", "ephemeral",
        "keys", "keys-rethink", "memo", "naming", "notes", "osis", "perm", "proto", "purge", "retention", "schema",
        "status", "store", "sync", "tools", "transport", "wire", "workflow"}
# A note states the design; who decided it is in git (notes/agents/standing-jobs.md, Prose editor).
DECISION_HEADING = re.compile(r"^#+ .*(?i:\bdecided\b|\bsettled\b|\btess'?s decisions?\b)|^#+ .*\bTaken\b")
# Notes still carrying such headings, for the area-note rewrites: remove a file once rewritten.
DECISION_HEADINGS_OK: set[str] = set()
# A brief, plan or state record lives in the scratchpad or an issue, never as a note.
NOTE_NAME = re.compile(r"-(brief|plan|state)\.md$")
NOTE_NAMES_OK: set[str] = set()


def bookkeeping():
    """Every note, issue and spec file has a `> Summary:` line under its title; an issue has its
    Priority and Tags lines, its tags from TAGS; no note or spec heading records a decision
    (DECISION_HEADING); no note is named as a brief, plan or state record (NOTE_NAME). An allowlist
    entry whose file no longer needs it fails, so the lists only shrink."""
    files = []
    for top in ("notes", "issues", "spec"):
        for dirpath, dirs, names in os.walk(os.path.join(ROOT, top)):
            dirs[:] = sorted(d for d in dirs if d != "complaints")
            files += [os.path.relpath(os.path.join(dirpath, f), ROOT) for f in sorted(names) if f.endswith(".md")]
    heading_hits = set()
    for rel in files:
        lines = read(os.path.join(ROOT, rel)).splitlines()
        if not any(l.startswith("> Summary: ") for l in lines[1:6]):
            yield f"{rel}: no `> Summary: ...` line under the title (CLAUDE.md, Bookkeeping)"
        if rel.startswith("issues/"):
            if not any(re.fullmatch(r"> Priority: (critical|normal|low)", l) for l in lines[:8]):
                yield f"{rel}: no `> Priority: critical|normal|low` line (CLAUDE.md, Bookkeeping)"
            tags = [l for l in lines[:8] if l.startswith("> Tags: ")]
            if not tags:
                yield f"{rel}: no `> Tags: ...` line (CLAUDE.md, Bookkeeping)"
            for tag in (x.strip() for l in tags for x in l[len("> Tags: "):].split(",")):
                if tag not in TAGS:
                    yield f"{rel}: tag `{tag}` is not in tools/policy.py TAGS: use an existing tag, or add it there"
        else:
            for n, l in enumerate(lines, 1):
                if DECISION_HEADING.search(l):
                    heading_hits.add(rel)
                    if rel not in DECISION_HEADINGS_OK:
                        yield f"{rel}:{n}: heading records a decision ({l.strip()!r}): state the design; who decided is in git"
        if rel.startswith("notes/") and NOTE_NAME.search(rel) and rel not in NOTE_NAMES_OK:
            yield f"{rel}: a note named as a brief, plan or state record: a brief lives in the scratchpad, open work in issues"
    for rel in sorted(DECISION_HEADINGS_OK - heading_hits):
        yield f"tools/policy.py DECISION_HEADINGS_OK: {rel} has no decision heading (or is gone): remove it from the list"
    for rel in sorted(NOTE_NAMES_OK - set(files)):
        yield f"tools/policy.py NOTE_NAMES_OK: {rel} is gone: remove it from the list"


# the slowest first, so the pool balances
CHECKS = [doc_refs.check, code_refs.check, swallowed_failures, row_prefixes, record_tags, test_cost, union_lists, registries, test_copies, hostile_hooks, ignore_issues, checked_bytes, kept_verdicts, bare_stamps, test_reach, pending_removals, sync_hashed, pinned_seeds, real_lan_tests, peer_ticks, env_vars, fork_types, signer_idents, dead_words, bookkeeping, promises.check]


def run(check):
    return list(check())


LINE_NO = re.compile(r"(\.\w+):\d+\b")  # `path.ext:12` (and `:12:3`): the key drops line numbers


def baseline(ref):
    """REF's violations, as a function waiting for them: its own tools/policy.py run on its tree
    (read-tree into a scratch index, checkout-index into a temp dir; the git dir and index stand in
    for a checkout), cached by commit in the common git dir (a few bytes per commit checked).
    Started before this tree's checks, so the two runs overlap."""
    def git(*args, env=None):
        return subprocess.run(["git", *args], cwd=env["GIT_WORK_TREE"] if env else ROOT, env=env, check=True,
                              capture_output=True, text=True).stdout.strip()

    try:
        commit = git("rev-parse", "--verify", "--quiet", f"{ref}^{{commit}}")
    except subprocess.CalledProcessError:
        sys.exit(f"policy: no commit {ref!r}")
    # one cache for every worktree: each lands on the same mains
    cache_dir = os.path.join(ROOT, git("rev-parse", "--git-common-dir"), "policy-baseline")
    cache = os.path.join(cache_dir, commit)

    def cached():
        with open(cache) as f:
            return [l for l in f.read().splitlines() if not l.startswith("policy: ")]

    if os.path.exists(cache):
        return cached
    os.makedirs(cache_dir, exist_ok=True)
    tmp = tempfile.mkdtemp(dir=cache_dir)
    try:
        env = dict(os.environ, GIT_DIR=os.path.abspath(os.path.join(ROOT, git("rev-parse", "--git-dir"))),
                   GIT_WORK_TREE=os.path.join(tmp, "tree"), GIT_INDEX_FILE=os.path.join(tmp, "index"))
        os.mkdir(env["GIT_WORK_TREE"])
        git("read-tree", commit, env=env)
        git("checkout-index", "-a", env=env)
        proc = subprocess.Popen([sys.executable, "tools/policy.py"], cwd=env["GIT_WORK_TREE"], env=env,
                                stdout=subprocess.PIPE, stderr=subprocess.PIPE, text=True)
    except BaseException:
        shutil.rmtree(tmp, ignore_errors=True)
        raise

    def wait():
        try:
            out, err = proc.communicate()
            if proc.returncode not in (0, 1):
                sys.exit(f"policy: {ref}'s policy run failed:\n{err}")
            with open(cache + f".{os.getpid()}", "w") as f:
                f.write(out)
            os.replace(cache + f".{os.getpid()}", cache)
        finally:
            shutil.rmtree(tmp, ignore_errors=True)
        return cached()
    return wait


ref = None
if "--baseline" in sys.argv:
    i = sys.argv.index("--baseline")
    ref = sys.argv[i + 1] if i + 1 < len(sys.argv) else "origin/main"
    ref_errs = baseline(ref)

# the checks are independent: forked workers share what is read so far, each check's output kept in order
with multiprocessing.get_context("fork").Pool(min(4, os.cpu_count() or 1)) as pool:
    for out in pool.map(run, CHECKS, chunksize=1):
        errs.extend(out)


def verdict(failed, what):
    """The last line, then the exit: FAILED or ok first, so a tail of the output shows which. A pipe
    gives the shell its last command's exit, not policy's, so `policy.py | tail && git commit`
    commits past a failure: piped, a failure says so."""
    piped = stat.S_ISFIFO(os.fstat(1).st_mode)
    hide = "; exit 1, which this pipe hides from `&&`: run policy.py unpiped" if failed and piped else ""
    print(f"policy: {'FAILED' if failed else 'ok'}: {what}{hide}", flush=True)
    sys.exit(1 if failed else 0)


if ref:
    old = collections.Counter(LINE_NO.sub(r"\1", e) for e in ref_errs())
    new = []
    for e in errs:
        k = LINE_NO.sub(r"\1", e)
        if old[k]:
            old[k] -= 1
        else:
            new.append(e)
    for e in new:
        print(e)
    verdict(bool(new), f"{len(errs)} violations, {len(new)} new against {ref}, {len(errs) - len(new)} already there")

for e in errs:
    print(e)
verdict(bool(errs), f"{len(errs)} violations ({len(members)} members, {len(external)} external deps)")
