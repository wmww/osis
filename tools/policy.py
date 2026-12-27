#!/usr/bin/env python3
"""Policy checks (notes/gate.md, Policy checks): what no compiler or test would catch. Each failure
names its rule; each check says beside its code what it holds.

  python3 tools/policy.py   (exit 1 on any violation)

Every workspace member is read, the GUI's included; vendored crates under libs/kit/patches/ are not."""
import functools, glob, multiprocessing, os, re, stat, subprocess, sys

sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))
import code_refs, doc_refs, promises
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

external = {n: "workspace" for n, d in ws["workspace"]["dependencies"].items() if n not in internal}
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
    if rel == "app/android":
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

for name, where in sorted(external.items()):
    if f"`{name}`" not in allow:
        errs.append(f"dependency `{name}` ({where}) has no line in notes/architecture.md §5")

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

# notes/sync-driver.md (Failures): in osis-sync an engine, store or ground call's error is returned, taken
# by `FromEngine`, or failed where no `Result` can carry it (`types::OrFail`), never read as an answer
# (a default, a `false`, a skip): a failed read is no answer, and a store failure closes the node.
CALL = r"\b(?:engine|store|ground)\.\w+\((?:[^()]|\([^()]*\))*\)"
SWALLOWED = re.compile(CALL + r"(?:\s*\.and_then\((?:[^()]|\([^()]*(?:\([^()]*\))*[^()]*\))*\))*\s*\.(?:ok\(\)|unwrap_or\w*\(|is_ok\(\)|is_err\(\))"
                       r"|\blet _ = [^;]*\b(?:engine|store)\.\w+\(|\bOk\((?:[^()]|\([^()]*\))*\)[^=]*= [^;]*\b(?:engine|store)\.\w+\(")

def swallowed_failures():
    for rel, n in product_lines(SWALLOWED, lambda rel: not rel.startswith("core/sync/src/")):
        # a line saying why it is no answer (a debug trace) is let through
        if "// not an answer:" not in read(os.path.join(ROOT, rel)).split("\n")[n - 1]:
            yield f"{rel}:{n}: an engine or store call's error read as an answer (types::OrFail, FromEngine)"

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
# Tess's files (CLAUDE.md, Ownership): agents never edit them, so no word check reads them.
HUMAN_OWNED = ("README.md", "CLAUDE.md", "AGENTS.md", "vision/")
OLD_WORDS = "tools/old-words.toml"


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


# The thing a commit is signed as is its author (notes/terms.md, What the project adds).
SIGNER_IDENT = re.compile(r"(?i)\w*(?<![a-z])signers?(?![a-z])\w*")
STRING = re.compile(r'"(\\.|[^"\\])*"')


def signer_idents():
    for path, rel in walk(CODE_TOPS + ("tools",), ".rs"):
        text = STRING.sub(lambda m: re.sub(r"[^\n]", " ", m.group()), code_of(path).replace("'\"'", "' '"))
        for m in SIGNER_IDENT.finditer(text):
            tok, at = m.group(), m.start()
            yield f"{rel}:{text.count(chr(10), 0, at) + 1}: identifier `{tok}`: the thing signed as is its author (notes/terms.md, What the project adds)"


# What a text names as the code has it, and file names: no use of a word refused in texts alone.
AS_NAMED = re.compile(r"`[^`\n]*`|[\w./-]+\.(?:md|rs|py|tla|toml)\b")


def old_words():
    words = []  # (old, now, pattern, prefilter, paths let through, paths it is refused in: none, everywhere)
    for old, e in load(os.path.join(ROOT, OLD_WORDS)).items():
        if "find" in e:
            pat = re.compile(e["find"], re.A)
            words.append((old, e["now"], pat, prefilter(pat), tuple(e.get("ok", ())), tuple(e.get("in", ()))))
    tracked = subprocess.run(["git", "ls-files"], cwd=ROOT, capture_output=True, text=True, check=True).stdout.split("\n")
    skip = ("docs/", "notes/complaints/", "libs/kit/patches/", "issues/deprecated-terms.md", "tools/policy.py", OLD_WORDS) + HUMAN_OWNED
    for rel in tracked:
        if not rel or rel.startswith(skip) or not os.path.exists(os.path.join(ROOT, rel)):
            continue
        text = read(os.path.join(ROOT, rel))
        low = text.lower()
        # a file's lines are scanned only with the words its whole text may hold (one fast search each)
        pats = [(old, now, p, where) for old, now, p, pre, ok, where in words
                if (not where or rel.startswith(where)) and not rel.startswith(ok) and (pre is None or pre.search(low))]
        for n, line in enumerate(text.split("\n") if pats else [], 1):
            for old, now, pat, where in pats:
                if pat.search(line) and (not where or pat.search(AS_NAMED.sub("``", line))):
                    yield f"{rel}:{n}: uses \"{old}\", an old word. Now: {now} ({OLD_WORDS})"


# The issue tags (CLAUDE.md, Bookkeeping): a new tag is added here, deliberately.
TAGS = {"security", "tests", "tess-call", "performance", "spec", "api", "app", "kit", "cli", "chat", "accounts",
        "android", "base", "bench", "blob", "commit", "core-ask", "crdt", "crypto", "data-model", "engine", "ephemeral",
        "keys", "memo", "naming", "notes", "osis", "perm", "proto", "purge", "retention", "schema",
        "status", "store", "sync", "tools", "transport", "wire", "workflow"}
# A note states the design; who decided it is in git (notes/agents/standing-jobs.md, Prose editor).
DECISION_HEADING = re.compile(r"^#+ .*(?i:\bdecided\b|\bsettled\b|\btess'?s decisions?\b)|^#+ .*\bTaken\b")
# A brief, plan or state record lives in the scratchpad or an issue, never as a note.
NOTE_NAME = re.compile(r"-(brief|plan|state)\.md$")


def bookkeeping():
    """Every note, issue and spec file has a `> Summary:` line under its title; an issue has its
    Priority and Tags lines, its tags from TAGS; no note or spec heading records a decision
    (DECISION_HEADING); no note is named as a brief, plan or state record (NOTE_NAME)."""
    files = []
    for top in ("notes", "issues", "spec"):
        for dirpath, dirs, names in os.walk(os.path.join(ROOT, top)):
            dirs[:] = sorted(d for d in dirs if d != "complaints")
            files += [os.path.relpath(os.path.join(dirpath, f), ROOT) for f in sorted(names) if f.endswith(".md")]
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
                    yield f"{rel}:{n}: heading records a decision ({l.strip()!r}): state the design; who decided is in git"
        if rel.startswith("notes/") and NOTE_NAME.search(rel):
            yield f"{rel}: a note named as a brief, plan or state record: a brief lives in the scratchpad, open work in issues"


# the slowest first, so the pool balances
CHECKS = [doc_refs.check, code_refs.check, swallowed_failures, row_prefixes, ignore_issues, sync_hashed, pinned_seeds, real_lan_tests, env_vars, signer_idents, old_words, bookkeeping, promises.check]

def run(check):
    return list(check())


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


for e in errs:
    print(e)
verdict(bool(errs), f"{len(errs)} violations ({len(members)} members, {len(external)} external deps)")
