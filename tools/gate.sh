#!/bin/sh
# The merge gate (notes/gate.md: steps, selection, summary, exit codes).
# Usage: tools/gate.sh [--all] [--base REV] [--plan]   (from the worktree root, after
# `git fetch && git rebase origin/main`; never under tools/heavy: it takes the lock itself)
# Exit 0 passed, 1 failed, 2 bad use or refused. The checks before the
# tests fail fast; every test stage runs to its end. --plan prints the step selection (tested by
# tools/gate_select_test.sh).
set -e
tools=$(cd "$(dirname "$0")" && pwd)
cd "$(git rev-parse --show-toplevel)"
# a gate on a half-rebased tree passes on the wrong code
gd=$(git rev-parse --git-dir)
if [ -d "$gd/rebase-merge" ] || [ -d "$gd/rebase-apply" ] || [ -f "$gd/MERGE_HEAD" ] || [ -n "$(git diff --name-only --diff-filter=U)" ]; then
  echo "gate: a rebase or merge is in progress or conflicts remain; finish it first" >&2; exit 2
fi
held=
all=
base=
plan=
while [ $# -gt 0 ]; do
  case "$1" in
    --held) held=$2; shift 2 ;;
    --all) all=1; shift ;;
    --plan) plan=1; shift ;;
    --base) base=$(git rev-parse --verify "$2^{commit}") || exit 2; shift 2 ;;
    *) echo "usage: $0 [--all] [--base REV] [--plan]" >&2; exit 2 ;;
  esac
done
# Children's CPU seconds so far (user + system); a step prints the difference: under load wall time says little.
# `times` in the shell itself: a subshell's children start at 0.
tmp=$(mktemp -d)
trap 'rm -rf "$tmp"' EXIT
tf=$tmp/times
cpu() { times > "$tf"; cpu=$(awk 'function s(t) { split(t, a, /[ms]/); return a[1] * 60 + a[2] } NR == 2 { printf "%d", s($1) + s($2) }' "$tf"); }
step() {
  printf '== %s\n' "$*"; local s c; s=$(date +%s); cpu; c=$cpu; "$@"; cpu
  step_wall=$(( $(date +%s) - s )); step_cpu=$(( cpu - c )); printf '   (%ss, %s CPU-s)\n' $step_wall $step_cpu
}
# A step with time limits (notes/time-limits.md, Limits): over one prints a `LIMIT` or `over share:` line and logs
# the hit; it never fails the gate.
limited() { local n; n=$1; shift; step "$@"; python3 "$tools/limits.py" check "$n" $step_cpu $step_wall || true; }
# A test stage, `tested LIMIT LOG CMD...` (one external command): timed and checked against its
# limit like `limited`, its output also saved to LOG, and `LIMIT EXIT LOG` appended to $results;
# it returns 0 whatever CMD did, so no failure ends a later stage. Its stdin is /dev/null: one
# reading stdin would eat the held runner's later lines. Every test stage runs its targets side by
# side (tools/targets.py); a stage of default tests each under tools/test_watch.py (`--watch`),
# which stops a target where no test finishes for a multiple of the `test` limit and names its
# running tests "hung" (notes/gate.md, Hung tests), and counts each test binary's instructions for
# the summary's test cost (notes/gate.md, The summary).
tested() {
  local n log s c; n=$1; log=$2; shift 2
  printf '== %s\n' "$*"; s=$(date +%s); cpu; c=$cpu
  { rc=0; "$@" < /dev/null || rc=$?; echo "$rc" > "$log.rc"; } 2>&1 | tee "$log"
  cpu; step_wall=$(( $(date +%s) - s )); step_cpu=$(( cpu - c )); printf '   (%ss, %s CPU-s)\n' $step_wall $step_cpu
  python3 "$tools/limits.py" check "$n" $step_cpu $step_wall || true
  echo "$n $(cat "$log.rc") $log" >> "$results"
}
# `beside FN...`: the shell functions FN side by side, each in its own subshell (its steps time
# themselves: a subshell's `times` starts at 0), each output saved and printed whole in order once
# all ended; fails, after printing all, if any did. For steps that each use a core or two: an
# all-core run goes in the hold.
beside() {
  local f p rc failed pids s c
  printf '== beside: %s\n' "$*"; s=$(date +%s); cpu; c=$cpu
  pids=
  for f in "$@"; do
    ( "$f" ) > "$tmp/beside.$f" 2>&1 < /dev/null &
    pids="$pids $!"
  done
  failed=
  for f in "$@"; do
    p=${pids# }; p=${p%% *}; pids=${pids# }; pids=${pids#"$p"}
    rc=0; wait "$p" || rc=$?
    cat "$tmp/beside.$f"
    [ "$rc" = 0 ] || failed="$failed $f"
  done
  cpu; printf '   (beside: %ss, %s CPU-s)\n' $(( $(date +%s) - s )) $(( cpu - c ))
  [ -z "$failed" ] || { echo "gate: failed:$failed" >&2; return 1; }
}
# Inside the one heavy-lock hold (the tests step at the end): each `run LIMIT CMD` line of the
# selection file SEL as a test stage, every one run, all side by side, each output printed whole
# in order once all ended; results in SEL.res, logs SEL.N.log; exits 1 if any failed. The stages
# share one pool of a slot per hardware thread (`GATE_SLOTS`, tools/targets.py): each stage's
# tail leaves cores to the others' runs. Internal: the gate calls itself this way under
# tools/heavy, which sets HEAVY_HELD; without it this would run the tests unlocked.
if [ -n "$held" ]; then
  [ -n "$HEAVY_HELD" ] || { echo "gate: --held is internal: only the gate's tools/heavy hold runs it" >&2; exit 2; }
  mkfifo "$held.slots"
  exec 3<> "$held.slots"
  rm "$held.slots"
  printf "%$(nproc)s" '' | tr ' ' . >&3
  export GATE_SLOTS=3,3
  i=0
  pids=
  results=$held.res
  while IFS= read -r l; do
    case "$l" in
      "run "*) l=${l#run }; i=$((i + 1))
        ( tested "${l%% *}" "$held.$i.log" sh -c "${l#* }" ) > "$held.$i.out" 2>&1 < /dev/null &
        pids="$pids $!" ;;
    esac
  done < "$held"
  i=0
  for p in $pids; do i=$((i + 1)); wait "$p" || :; cat "$held.$i.out"; done
  awk '$2 != 0 { f = 1 } END { exit f }' "$held.res"
  exit
fi
# origin's main, fetched: the base of the selection and what HEAD must contain. Local main lags (the
# coordinators push from worktrees): diffing against it counts other branches' merged work as this one's.
if git remote get-url origin > /dev/null 2>&1; then
  timeout 60 git fetch -q origin main 2>/dev/null || echo "gate: fetching origin main failed; using the last fetched one" >&2
fi
om=$(git rev-parse -q --verify refs/remotes/origin/main || true)
[ -n "$base" ] || [ -z "$om" ] || base=$(git merge-base HEAD "$om" 2>/dev/null || true)
core=1
gui=1
unify=1
tooling=1
every=1
doc=
if [ -z "$all" ] && [ -n "$base" ] && [ "$base" != "$(git rev-parse HEAD)" ]; then
  every=
  # the steps the paths changed since the merge base (committed or not) select: core= gui= unify= doc= tooling=
  paths=$(python3 "$tools/gate_paths.py" "$base") || exit 2
  eval "$paths"
fi
# what tools/test_select.py selects from: every crate when everything runs, else the diff from base
if [ "$core" != 1 ]; then
  select=none
elif [ -n "$every" ]; then
  select=all
else
  select=diff
fi
if [ -n "$plan" ]; then echo "core=${core:-0} gui=${gui:-0} unify=${unify:-0} select=$select${doc:+ doc=$doc}${tooling:+ tooling=1}"; exit 0; fi
# a branch not on origin's main gates code other than what merges: refuse it
if [ -n "$om" ] && ! git merge-base --is-ancestor "$om" HEAD; then
  echo "gate: HEAD does not contain origin/main ($(git rev-list --count "HEAD..$om") commits behind): git rebase origin/main" >&2; exit 2
fi
# Feature unification is selection-invariant (notes/build-internals.md, Feature unification): after the
# whole-workspace build (GUI included), building the default members, or any one member alone,
# compiles nothing. Before the lints and builds, so a break fails fast: the workspace build is most of
# the builds' own work, so it costs nothing extra, and it counts as build (left out of `gate`).
unify_check() {
  if [ -z "$unify" ]; then
    echo "== unification check skipped (no Cargo.toml, Cargo.lock or .cargo/ change since origin/main)"
    return 0
  fi
  step cargo build --workspace --all-targets --locked --quiet
  ws_cpu=$step_cpu ws_wall=$step_wall
  limited gate.unify unification_check
}
ws_cpu=0
ws_wall=0
unification_check() {
  bad=0
  for p in '' $(cargo metadata --no-deps --format-version 1 --locked | python3 -c 'import json, sys; print(" ".join(p["name"] for p in json.load(sys.stdin)["packages"]))'); do
    out=$(cargo build ${p:+-p "$p"} --all-targets --locked 2>&1) || { printf '%s\n' "$out"; return 1; }
    c=$(printf '%s\n' "$out" | sed -n 's/^ *Compiling \([^ ]*\).*/\1/p' | tr '\n' ' ')
    [ -z "$c" ] || { echo "   ${p:-the default members} alone compiles: $c"; bad=$((bad + 1)); }
  done
  echo "   $bad offenders"
  [ "$bad" -eq 0 ]
}
# system76-scheduler puts any cargo it sees (60 s refresh) and everything it spawns after in
# SCHED_IDLE: builds then crawl 10-20x beside any test run (notes/build-internals.md, Scheduler)
if systemctl is-active --quiet com.system76.Scheduler.service 2>/dev/null; then
  echo "gate: WARNING: system76-scheduler is running; builds here run at idle priority and take many times their cost (notes/build.md)" >&2
fi
t0=$(date +%s)
# the selection (`run` lines: the test stages expected) and every test stage's result
sel=$tmp/sel
results=$sel.res
# The whole gate against its limit (`gate`, Tess's cap: `LIMIT CAP`), its lock wait (seconds, $1)
# and its build stage left out (the cap bounds test cost; a rebuild after a rebase over a low crate
# swings a gate by up to 1,300 CPU-s and is no test cost: `build` has its own limit), naming each
# stage over its share when over; then every test stage's failure, and the pass line or the
# summary's exit.
build_cpu=0
build_wall=0
passed() {
  cpu
  echo "== the gate without its build and lock wait, against its cap (build: $build_cpu CPU-s, ${build_wall}s, left out)"
  python3 "$tools/limits.py" check gate $(( cpu - build_cpu )) $(( $(date +%s) - t0 - $1 - build_wall )) --since "$t0" || true
  # once a stage is expected (`$sel` exists), the summary decides: a hold that never ran (a
  # refused or failed tools/heavy) leaves its stages unrun, which the summary counts failed
  stale=
  if [ -e "$sel" ] || [ -e "$results" ]; then
    rc=0; python3 "$tools/gate_failures.py" "$sel" "$results" > "$tmp/summary" || rc=$?
    cat "$tmp/summary"
    [ "$rc" = 0 ] || exit "$rc"
    # a stale test-cost line: the pass line (the one read) says so; `tools/merge-branch land` applies it
    n=$(grep -c '^   STALE-COST:' "$tmp/summary" || true)
    [ "$n" = 0 ] || stale="; $n STALE-COST to lower (above; the landing applies it)"
  fi
  echo "== gate passed$2 ($(( $(date +%s) - t0 ))s)$stale"
}
# The GUI packages: built, linted and tested only when named (not default members). Every lint
# and build here reuses core's artifacts for the core crates (Feature unification).
gui_pkgs="-p osis-kit -p osis-app -p osis-android"
# A lint in target/ waits for the GUI tests' cargos to pass cargo's lock on the build directory
# (`--started`: tools/targets.py), so it runs beside them rather than ahead of them
gui_started() {
  [ -n "$gt" ] || return 0
  until [ -e "$tmp/gui.started" ] || [ -e "$tmp/gui.log.rc" ]; do sleep 1; done
}
# shellcheck disable=SC2086
gui_lint() { gui_started; limited gate.gui-lint cargo clippy $gui_pkgs --all-targets --locked -- -D warnings; }
# osis-android is empty off Android, so the line above lints nothing of it: clippy again for one
# Android triple, in with-ndk's own target dir (target/android/: its lock is not target/'s, so this
# runs beside the lints and tests there). No rust target or NDK fails here with what to install.
android_lint() { limited gate.android app/android/with-ndk aarch64-linux-android cargo clippy -p osis-android --target aarch64-linux-android --locked -- -D warnings; }
# the GUI packages whose tests run: every one on a GUI-only change, else the selection's (`gui` line);
# gt names their stage once it runs (`gui_started`)
gui_tested=$gui_pkgs
gt=
# the GUI's test binaries, built in the build stage so gate.gui-tests measures only the tests
gui_build_cmd() { echo "cargo test $gui_tested --locked --no-fail-fast --no-run"; }
# shellcheck disable=SC2086
gui_test() { echo "expect gate.gui-tests" >> "$sel"; tested gate.gui-tests "$tmp/gui.log" python3 "$tools/targets.py" --watch --started "$tmp/gui.started" cargo test $gui_tested --locked --no-fail-fast; }
# A change of the GUI and docs alone: no core build or test. Called from `if` bodies only: in an
# `a || f` list `set -e` is off inside f.
gui_only() {
  limited gate.deny cargo deny check
  unify_check
  limited build sh -c "$(gui_build_cmd)"
  build_cpu=$((step_cpu + ws_cpu)) build_wall=$((step_wall + ws_wall))
  gt=gui_test
  beside gui_test gui_lint android_lint
  passed 0 ", $1: core build and tests skipped"
  exit 0
}
# both lockfiles (the fuzz crate's too), in about two seconds, so a stale one fails here rather than
# at the first `--locked` build or the fuzz check (tools/merge-branch gate refreshes them first)
step sh tools/locks
# instant checks first (policy.py above holds the spec map's): the tools' own tests (every
# tools/*_test.*) only when what they read changed (tooling), all at once (each works in its own
# scratch dirs; one at a time, the stage's wall is their sum), then each one's output in order
instant() {
  local t pids rc failed
  pids=
  for t in tools/*_test.*; do
    case $t in *.sh) sh "$t" ;; *) python3 "$t" ;; esac > "$tmp/${t#tools/}.out" 2>&1 < /dev/null &
    pids="$pids $!"
  done
  failed=
  set -- $pids
  for t in tools/*_test.*; do
    rc=0; wait "$1" || rc=$?; shift
    printf '== %s: exit %s\n' "$t" "$rc"; cat "$tmp/${t#tools/}.out"
    [ "$rc" = 0 ] || failed="$failed $t"
  done
  step python3 tools/limits.py split
  [ -z "$failed" ] || { echo "gate: the tools' own tests failed:$failed" >&2; return 1; }
}
policy() { step python3 tools/policy.py; }
checks() { limited gate.checks instant; }
if [ -n "$tooling" ]; then beside policy checks; else policy; fi
if [ -z "$core" ]; then gui_only "GUI-only change"; fi
if [ "$core" = docs ]; then
  if [ -n "$gui" ]; then gui_only "docs and GUI change"; fi
  passed 0 ", docs or tools-own change: builds, tests, lints and deny skipped"
  exit 0
fi
# comments only: no test reads one; clippy catches a comment that broke the code, the doctests a
# changed doc comment's example
if [ "$core" = comments ]; then
  limited gate.clippy cargo clippy --all-targets --locked -- -D warnings
  if [ -n "$doc" ]; then
    echo "expect gate.doctests" >> "$sel"
    # shellcheck disable=SC2046
    tested gate.doctests "$tmp/doc.log" cargo test --doc --locked --no-fail-fast $(printf -- '-p %s ' $doc)
  fi
  if [ -n "$gui" ]; then gui_only "comments and GUI change"; fi
  passed 0 ", comments-only change: builds, tests but doctests, and deny skipped"
  exit 0
fi
# the tests the gate runs, as `build CMD`, `run CMD`, `gui PKGS`, `guicheck PKGS` and `fuzz` lines:
# the branch's selection (default tests, GUI tests or check, properties and sim scenarios at small
# size, on one random offset, the fuzz check)
: > "$sel"
offset=$(python3 -c 'import random; print(random.randrange(10**12))')
if [ "$select" = all ]; then from=--all; else from="--base $base"; fi
# shellcheck disable=SC2086
step python3 tools/test_select.py $from --offset "$offset" --emit "$sel"
gui_tested=$(sed -n 's/^gui //p' "$sel")
gui_checked=$(sed -n 's/^guicheck //p' "$sel")
[ -z "$gui_tested" ] || echo "build $(gui_build_cmd)" >> "$sel"
# deny and the unification check before the lints and builds: a new advisory or a unification
# break found after them wastes them
deny() {
  step cargo deny check
  # duplicates in core's graph alone: deny.toml's GUI skip-trees would hide a core duplicate that
  # has one copy in the GUI stack (their roots are absent here, so their warnings are allowed)
  step cargo deny --exclude osis-kit --exclude osis-app --exclude osis-android check bans -A unmatched-skip-root
}
limited gate.deny deny
unify_check
# the fuzz targets (core/test/fuzz, its own workspace, lock and target dir; nightly): nothing
# else compiles them. Dev profile: incremental, so a branch's edit to a crate below them rechecks in
# about 2 s (release, cargo-fuzz's default, is not incremental: 15 CPU-s, 20-50 s wall).
fuzz_check() {
  (cd core/test/fuzz && cargo +nightly fuzz check --dev --fuzz-dir .) || {
    echo "gate: the fuzz targets do not compile (above; needs the nightly toolchain and cargo-fuzz)" >&2; return 1; }
}
fuzz() { step fuzz_check; }
# a core change reaching the GUI packages without touching libs/kit/ or app/: no GUI tests, lints or
# Android check, only this, so a core API change that breaks the app still fails
# shellcheck disable=SC2086
# A target's first check builds every GUI dependency (about 870 CPU-s): a setup cost, judged as
# `build` until a check has passed in this target.
gui_check() {
  local n=gate.gui-check; [ -e target/.gui-checked ] || n=build
  limited $n cargo check $gui_checked --all-targets --locked; touch target/.gui-checked
}
# every binary the tests run, built unlocked with the runs' own cargo arguments, so the hold only runs
builds() {
  while IFS= read -r l; do
    case "$l" in "build "*) step sh -c "${l#build }" < /dev/null ;; esac
  done < "$sel"
}
limited build builds
build_cpu=$((step_cpu + ws_cpu)) build_wall=$((step_wall + ws_wall))
# every selected property in a built target (`check` lines, tools/test_select.py --listed): a name
# no target compiles would match nothing and pass silently
while IFS= read -r l; do
  case "$l" in "check "*) step sh -c "${l#check }" < /dev/null ;; esac
done < "$sel"
step sh -c 'for f in schema/*.osis; do printf "%s: " "$f"; cargo run --locked --quiet --bin osis -- schema check "$f" || exit 1; done'
# The lints, the fuzz check and the GUI tests side by side, unlocked: each uses a core or two. Lints
# before the hold: a lint failure found after minutes of tests wastes them. Core's clippy, then, on a
# GUI change or --all, the GUI's on the same artifacts (the core crates are linted already); they
# wait for the GUI tests' start (`gui_started`). The GUI's lints and the Android check run only
# with its tests (tools/test_select.py: a change under libs/kit/ or app/, or --all).
gt= gl= al= gc= fz=
if [ -n "$gui_tested" ]; then gt=gui_test al=android_lint gl=1
else echo "== GUI tests, GUI lints and the Android check skipped (no libs/kit/ or app/ path)"; fi
[ -z "$gui_checked" ] || gc=gui_check
if grep -qx fuzz "$sel"; then fz=fuzz; else echo "== fuzz check skipped (the change reaches no crate the fuzz targets use)"; fi
lints() { gui_started; limited gate.clippy cargo clippy --all-targets --locked -- -D warnings; [ -z "$gl" ] || gui_lint; }
beside $gt lints $al $gc $fz
# The tests, in one hold of the box-wide heavy lock (tools/heavy, notes/build.md, Heavy lock): two
# all-core runs at once each take about twice as long. Doctests compile inside it, at run time.
# tools/heavy --gate goes ahead of waiting by-hand holds, checks the hold against `gate.hold` and
# writes its lock wait to $wf, which the gate's own limit leaves out.
# A failing stage ends neither the hold nor the gate: the summary follows.
wf=$tmp/wait
export HEAVY_WAIT_FILE="$wf"
step tools/heavy --gate sh tools/gate.sh --held "$sel" || :
wait_s=$(cat "$wf" 2>/dev/null || true); wait_s=${wait_s:-0}
passed "${wait_s%.*}" ", ${wait_s%.*}s of it waiting for the heavy lock"
