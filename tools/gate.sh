#!/bin/sh
# The merge gate (notes/gate.md: steps, selection, summary, exit codes), run by tools/merge-branch.
# Usage: tools/gate.sh [--all] [--base REV] [--plan]   (from a worktree rebased on origin/main; never
# under tools/heavy: it takes the lock itself)
# Exit 0 passed, 1 failed, 2 refused. The checks before the tests fail fast; every test stage runs to
# its end. --plan prints what would run.
set -e
tools=$(cd "$(dirname "$0")" && pwd)
cd "$(git rev-parse --show-toplevel)"
gd=$(git rev-parse --git-dir)
if [ -d "$gd/rebase-merge" ] || [ -d "$gd/rebase-apply" ] || [ -f "$gd/MERGE_HEAD" ]; then
  echo "gate: a rebase or merge is in progress; finish it first" >&2; exit 2
fi
held= all= base= plan=
while [ $# -gt 0 ]; do
  case "$1" in
    --held) held=$2; shift 2 ;;
    --all) all=1; shift ;;
    --plan) plan=1; shift ;;
    --base) base=$(git rev-parse --verify "$2^{commit}") || exit 2; shift 2 ;;
    *) echo "usage: $0 [--all] [--base REV] [--plan]" >&2; exit 2 ;;
  esac
done
tmp=$(mktemp -d)
trap 'rm -rf "$tmp"' EXIT
# Children's CPU seconds so far: under load wall time says little. `times` in the shell itself: a
# subshell's children start at 0.
cpu() { times > "$tmp/times"; cpu=$(awk 'function s(t) { split(t, a, /[ms]/); return a[1] * 60 + a[2] } NR == 2 { printf "%d", s($1) + s($2) }' "$tmp/times"); }
timed() {
  local s c; s=$(date +%s); cpu; c=$cpu; "$@"; cpu
  step_wall=$(( $(date +%s) - s )); step_cpu=$(( cpu - c )); printf '   (%ss, %s CPU-s)\n' $step_wall $step_cpu
}
step() { printf '== %s\n' "$*"; timed "$@"; }
# A test stage, `tested STAGE LOG CMD...`: its output also saved to LOG, and `STAGE EXIT LOG` appended
# to $results; it returns 0 whatever CMD did, so no failure ends a later stage. Its stdin is
# /dev/null: a CMD reading stdin would eat the held runner's later lines.
saved() { { rc=0; "$@" < /dev/null || rc=$?; echo "$rc" > "$log.rc"; } 2>&1 | tee "$log"; }
tested() {
  local stage log; stage=$1 log=$2; shift 2
  printf '== %s\n' "$*"; timed saved "$@"
  echo "$stage $(cat "$log.rc") $log" >> "$results"
}
# `beside FN...`: the shell functions FN side by side, each output printed whole in order once all
# ended; fails, after printing all, if any did. For steps that each use a core or two: an all-core run
# goes in the hold.
beside() {
  local f p rc failed pids; pids= failed=
  for f in "$@"; do ( "$f" ) > "$tmp/beside.$f" 2>&1 < /dev/null & pids="$pids $f:$!"; done
  for p in $pids; do
    f=${p%:*} rc=0; wait "${p#*:}" || rc=$?
    cat "$tmp/beside.$f"
    [ "$rc" = 0 ] || failed="$failed $f"
  done
  [ -z "$failed" ] || { echo "gate: failed:$failed" >&2; return 1; }
}
# Inside the heavy-lock hold (the gate calls itself so, at its end): each `run STAGE CMD` line of the
# selection file, all side by side, each output printed whole in order once all ended; results in
# SEL.res, logs SEL.N.log. The stages share one pool of a slot per hardware thread (`GATE_SLOTS`,
# tools/targets.py): one stage's tail leaves cores to the others.
if [ -n "$held" ]; then
  [ -n "$HEAVY_HELD" ] || { echo "gate: --held is internal: only the gate's tools/heavy hold runs it" >&2; exit 2; }
  mkfifo "$held.slots"
  exec 3<> "$held.slots"
  rm "$held.slots"
  printf "%$(nproc)s" '' | tr ' ' . >&3
  export GATE_SLOTS=3,3
  i=0 pids= results=$held.res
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
trunk=$(git config osis.trunk || echo main)  # tools/claim
# The base is the merge base with origin's trunk, fetched: a local main lags, and diffing against it
# counts other branches' merged work as this one's.
if git remote get-url origin > /dev/null 2>&1; then
  timeout 60 git fetch -q origin "$trunk" 2>/dev/null || echo "gate: fetching origin $trunk failed; using the last fetched one" >&2
fi
om=$(git rev-parse -q --verify "refs/remotes/origin/$trunk" || true)
[ -n "$base" ] || [ -z "$om" ] || base=$(git merge-base HEAD "$om" 2>/dev/null || true)
if [ -n "$all" ] || [ -z "$base" ] || [ "$base" = "$(git rev-parse HEAD)" ]; then
  core=1 gui=1 unify=1 tooling=1 from=--all
else
  s=$(python3 "$tools/test_select.py" --steps "$base") || exit 2
  eval "$s"
  from="--base $base"
fi
if [ -n "$plan" ]; then
  echo "core=$core gui=$gui unify=$unify tooling=$tooling"
  # shellcheck disable=SC2086
  [ -z "$core$gui" ] || python3 "$tools/test_select.py" $from
  exit
fi
if [ -n "$om" ] && ! git merge-base --is-ancestor "$om" HEAD; then
  echo "gate: HEAD does not contain origin/$trunk ($(git rev-list --count "HEAD..$om") commits behind): git rebase origin/$trunk" >&2; exit 2
fi
# Every step builds from this tree, the hold too, often minutes from now. So it refuses one that is not as it was
# (notes, spec, issues and docs aside): what it passed would not be what is landed.
began=$(git rev-parse HEAD)
changed() { git diff "$@" "$began" -- . ':!notes' ':!spec' ':!issues' ':!docs'; }
was=$(changed | cksum)
same_tree() {
  [ "$(changed | cksum)" = "$was" ] || { echo "gate: failed: the tree changed while the gate ran ($(changed --name-only | tr '\n' ' ')): commit it and gate again" >&2; exit 1; }
}
t0=$(date +%s)
sel=$tmp/sel results=$tmp/sel.res
: > "$sel"

# the tools' own tests, all at once (each works in its own scratch dirs)
tools_tests() {
  local t failed; failed=
  for t in tools/*_test.*; do
    ( rc=0; case $t in *.sh) sh "$t" ;; *) python3 "$t" ;; esac > "$tmp/${t#tools/}.out" 2>&1 < /dev/null || rc=$?; echo "$rc" > "$tmp/${t#tools/}.rc" ) &
  done
  wait
  for t in tools/*_test.*; do
    [ "$(cat "$tmp/${t#tools/}.rc")" = 0 ] || { cat "$tmp/${t#tools/}.out"; failed="$failed $t"; }
  done
  [ -z "$failed" ] || { echo "gate: the tools' own tests failed:$failed" >&2; return 1; }
}
tooling() { step tools_tests; }
policy() { step python3 tools/policy.py; }
step sh tools/locks
beside policy ${tooling:+tooling}
if [ -z "$core$gui" ]; then
  echo "== gate passed, nothing to build ($(( $(date +%s) - t0 ))s)"
  exit 0
fi

# What runs, as `build CMD`, `run STAGE CMD`, `gui PKGS`, `guicheck PKGS` and `fuzz` lines
# shellcheck disable=SC2086
step python3 tools/test_select.py $from --emit "$sel"
picked() { sed -n "s/^$1 //p" "$sel"; }
gui_tested=$(picked gui)
gui_checked=$(picked guicheck)
[ -z "$gui_tested" ] || echo "build cargo test $gui_tested --locked --no-fail-fast --no-run" >> "$sel"

# Feature unification (notes/build.md): after a build of the whole workspace, building the default
# members, or any one member alone, compiles nothing.
unification() {
  local bad p out c; bad=0
  for p in '' $(cargo metadata --no-deps --format-version 1 --locked | python3 -c 'import json, sys; print(" ".join(p["name"] for p in json.load(sys.stdin)["packages"]))'); do
    out=$(cargo build ${p:+-p "$p"} --all-targets --locked 2>&1) || { printf '%s\n' "$out"; return 1; }
    c=$(printf '%s\n' "$out" | sed -n 's/^ *Compiling \([^ ]*\).*/\1/p' | tr '\n' ' ')
    [ -z "$c" ] || { echo "   ${p:-the default members} alone compiles: $c"; bad=1; }
  done
  return $bad
}
# every binary the tests run, built unlocked, so the hold only runs
builds() {
  if [ -n "$unify" ]; then
    step cargo deny check
    # duplicates in core's graph alone: the skip-trees deny.toml has for the GUI would hide them
    step cargo deny --exclude osis-kit --exclude osis-app --exclude osis-android check bans -A unmatched-skip-root
    step cargo build --workspace --all-targets --locked --quiet
    step unification
  fi
  picked build > "$tmp/builds"
  while IFS= read -r l; do step sh -c "$l" < /dev/null; done < "$tmp/builds"
}
timed builds
build_cpu=$step_cpu build_wall=$step_wall
[ -z "$core" ] || step sh -c 'for f in schema/*.osis; do printf "%s: " "$f"; cargo run --locked --quiet --bin osis -- schema check "$f" || exit 1; done'

# Lints, checks and the GUI's tests side by side, unlocked, before the hold: a lint failure found after
# minutes of tests wastes them.
lints() {
  [ -z "$core" ] || step cargo clippy --all-targets --locked -- -D warnings
  # shellcheck disable=SC2086
  [ -z "$gui_tested" ] || step cargo clippy -p osis-kit -p osis-app -p osis-android --all-targets --locked -- -D warnings
}
# osis-android is empty off Android, so it is linted again for one Android triple, in a target dir of its own
android() { step app/android/with-ndk aarch64-linux-android cargo clippy -p osis-android --target aarch64-linux-android --locked -- -D warnings; }
# shellcheck disable=SC2086
gui_check() { step cargo check $gui_checked --all-targets --locked; }
# shellcheck disable=SC2086
gui_tests() { echo "expect gate.gui-tests" >> "$sel"; tested gate.gui-tests "$tmp/gui.log" python3 "$tools/targets.py" --watch cargo test $gui_tested --locked --no-fail-fast; }
# what a debug build alone declares, used outside one: no other step builds without debug assertions
release() { step cargo check --release --locked -p osis-cli -p osis-chat-cli; }
# the fuzz targets are a workspace of their own: nothing else compiles them
fuzz() { cd core/test/fuzz; step cargo +nightly fuzz check --dev --fuzz-dir .; }
beside ${gui_tested:+gui_tests} lints ${core:+release} ${gui_tested:+android} ${gui_checked:+gui_check} $(grep -x fuzz "$sel" || true)

# The tests, in one hold of the box-wide heavy lock (notes/build.md, Heavy lock), ahead of waiting
# by-hand holds; its lock wait goes to $HEAVY_WAIT_FILE. A failing stage ends neither the hold nor the
# gate: the summary follows, and counts a stage that never ran as failed.
wait_s=0
if grep -q '^run ' "$sel"; then
  export HEAVY_WAIT_FILE="$tmp/wait" OSIS_MEMO_KINDS="$tmp/kinds"
  mkdir "$OSIS_MEMO_KINDS"
  same_tree
  step tools/heavy --gate sh tools/gate.sh --held "$sel" || :
  wait_s=$(cat "$tmp/wait" 2>/dev/null || echo 0); wait_s=${wait_s%.*}
  # every kind of derived value those tests computed was compared with a fresh run
  echo "expect gate.memo-kinds" >> "$sel"
  tested gate.memo-kinds "$tmp/kinds.log" python3 "$tools/memo_kinds.py" "$OSIS_MEMO_KINDS"
fi
cpu
python3 "$tools/limits.py" check gate $(( cpu - build_cpu )) $(( $(date +%s) - t0 - wait_s - build_wall )) || true
python3 "$tools/gate_failures.py" "$sel" "$results"
same_tree
echo "== gate passed ($(( $(date +%s) - t0 ))s, ${wait_s}s of it waiting for the heavy lock)"
