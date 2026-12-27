#!/bin/sh
# Tests tools/land against a temp repo with a bare origin and a stub tools/policy.py (runs
# $POLICY_HOOK, exits $POLICY_RC; each run appends a line to $d/policy-runs): it pushes only from a
# clean tree whose policy passes; behind origin/main it rebases and goes on, unless the rebase conflicts (nothing
# moved) or brought code under the branch's code (stops, naming the files both sides changed); main
# moving while policy runs rebases and reruns policy; a push changing a manifest is refused while
# tools/locks (a stub exiting $LOCKS_RC) fails; `--delete BRANCH` deletes only after a push; a
# commit undoing main's later change to a code file (a reset onto a moved main) is refused, unless
# its message names the commit it undoes; one putting back a notes line is pushed.
# Exit 1 on a mismatch.
set -eu
land=$(cd "$(dirname "$0")" && pwd)/land
d=$(mktemp -d)
trap 'rm -rf "$d"' EXIT
fail=0
check() { [ "$2" = "$3" ] || { echo "FAIL $1: got '$2', want '$3'"; fail=1; }; }
git init -q --bare -b main "$d/origin.git"
git clone -q "$d/origin.git" "$d/a" 2> /dev/null
cd "$d/a"
git config user.email t@t && git config user.name t
mkdir tools notes
printf 'import os, subprocess, sys\nopen(os.environ["RUNS"], "a").write("x\\n")\nif os.environ.get("POLICY_HOOK"): subprocess.run(os.environ["POLICY_HOOK"], shell=True, check=True)\nsys.exit(int(os.environ.get("POLICY_RC", "0")))\n' > tools/policy.py
printf 'echo x >> "$RUNS.locks"; exit "${LOCKS_RC:-0}"\n' > tools/locks
printf '1\n2\n3\n4\n5\n' > c
printf '1\n2\n3\n' > notes/n.md
git add -A && git commit -qm base && git push -q origin HEAD:main
export RUNS="$d/policy-runs"
tip() { git --git-dir="$d/origin.git" rev-parse main; }
runs() { wc -l < "$RUNS" | tr -d ' '; }
# a commit on main from the second clone
other() { (cd "$d/b" && git pull -q --rebase origin main && eval "$1" && git add -A && git commit -qm other && git push -q origin HEAD:main); }
git clone -q "$d/origin.git" "$d/b" 2> /dev/null
(cd "$d/b" && git config user.email t@t && git config user.name t)
base=$(tip)
echo x > f && sed -i 1s/1/one/ c && git add f c && git commit -qm one
POLICY_RC=1 "$land" 2> /dev/null && rc=0 || rc=$?
check "policy fails: refused" "$rc $(tip)" "1 $base"
echo y >> f
"$land" 2> /dev/null && rc=0 || rc=$?
check "dirty: refused" "$rc $(tip)" "1 $base"
git checkout -q f
# main moves under code with code: rebased, then stopped naming the file both sides changed
other "echo z > g && sed -i 5s/5/five/ c"
git push -q origin HEAD:refs/heads/coord-x
: > "$RUNS"
"$land" --delete coord-x 2> "$d/err" && rc=0 || rc=$?
check "code under code: stopped, not pushed" "$rc $(git merge-base --is-ancestor origin/main HEAD && echo rebased)" "1 rebased"
check "code under code: names the file both sides changed" "$(grep -c '(c )' "$d/err")" "1"
check "code under code: no policy run, branch kept" "$(runs) $(git ls-remote "$d/origin.git" coord-x | wc -l)" "0 1"
"$land" --delete coord-x 2> /dev/null && rc=0 || rc=$?
check "after the owed checks: pushed" "$rc $(tip)" "0 $(git rev-parse HEAD)"
check "pushed, --delete: branch deleted" "$(git ls-remote "$d/origin.git" coord-x | wc -l)" "0"
# main moves under a notes-only branch, also while policy runs: rebased each time, policy rerun, pushed
sed -i 1s/1/one/ notes/n.md && git commit -qam notes
other "echo z > h"
: > "$RUNS"
POLICY_HOOK="[ \$(wc -l < $RUNS) -gt 1 ] || (cd $d/b && git pull -q --rebase origin main && echo w > k && git add k && git commit -qm during && git push -q origin HEAD:main)" "$land" 2> "$d/err" && rc=0 || rc=$?
check "notes under code, twice: pushed" "$rc $(tip)" "0 $(git rev-parse HEAD)"
check "notes under code, twice: policy ran on each rebased tree" "$(runs) $(git ls-files k h | wc -l)" "2 2"
# code under notes only: rebased and pushed
echo y > f && git commit -qam code
other "sed -i 3s/3/three/ notes/n.md"
"$land" 2> /dev/null && rc=0 || rc=$?
check "code under notes: pushed" "$rc $(tip)" "0 $(git rev-parse HEAD)"
# a conflict: rebase aborted, nothing moved
sed -i 2s/2/two/ notes/n.md && git commit -qam mine
other "sed -i 2s/2/deux/ notes/n.md"
head=$(git rev-parse HEAD)
"$land" 2> "$d/err" && rc=0 || rc=$?
check "conflict: refused, nothing moved" "$rc $(git rev-parse HEAD) $(git status --porcelain | wc -l)" "1 $head 0"
check "conflict: names the file" "$(grep -c 'conflicts in: notes/n.md' "$d/err")" "1"
git reset -q --hard origin/main
echo z >> f && git commit -qam last
"$land" --delete main 2> /dev/null && rc=0 || rc=$?
check "--delete main: refused" "$rc" "1"
locks() { cat "$RUNS.locks" 2> /dev/null | wc -l | tr -d " "; }
check "no manifest pushed: locks never checked" "$(locks)" "0"
# a manifest pushed: a stale lock refused, a current one pushed
mkdir -p sub && echo m > sub/Cargo.toml && git add sub && git commit -qm manifest
LOCKS_RC=1 "$land" 2> "$d/err" && rc=0 || rc=$?
check "manifest, stale lock: refused, names the fix" "$rc $(tip) $(grep -c 'tools/locks --fix' "$d/err")" "1 $(git rev-parse origin/main) 1"
"$land" 2> /dev/null && rc=0 || rc=$?
check "manifest, current locks: pushed" "$rc $(tip) $(locks)" "0 $(git rev-parse HEAD) 2"
# a commit made on the older tree after a reset onto a moved main: refused, naming the file it
# restores and the one it deletes; a revert (naming the commit) pushed, its code files printed
echo w >> notes/n.md && git commit -qam wip
other "sed -i 4s/4/vier/ c && echo z > m"
git fetch -q && git reset -q --soft origin/main && git commit -qm squashed
before=$(tip)
"$land" 2> "$d/err" && rc=0 || rc=$?
check "reset onto a moved main: refused" "$rc $(tip)" "1 $before"
check "reset onto a moved main: names what it undoes" "$(grep -c '^  restores c as before .* other$' "$d/err") $(grep -c '^  deletes m, changed since' "$d/err")" "1 1"
git reset -q --hard origin/main && git revert --no-edit HEAD > /dev/null
"$land" 2> "$d/err" && rc=0 || rc=$?
check "a revert: pushed" "$rc $(tip)" "0 $(git rev-parse HEAD)"
check "a revert: its code files printed" "$(sed -n '/^land: code files changed:/,/^land: main/p' "$d/err" | sed '1d;$d' | tr '\n' ' ')" "c m "
# a branch going back on its own commit's code: main lost nothing, pushed
cp f "$d/f0"; echo v >> f && git commit -qam forth && cp "$d/f0" f && git commit -qam back
"$land" 2> "$d/err" && rc=0 || rc=$?
check "a branch's own commit undone: pushed" "$rc $(tip)" "0 $(git rev-parse HEAD)"
# a commit putting back a notes line main changed, naming no hash: not a code file, pushed
other "sed -i 1s/.*/later/ notes/n.md"
git pull -q --rebase origin main && sed -i 1s/.*/one/ notes/n.md && git commit -qam "notes line back"
"$land" 2> "$d/err" && rc=0 || rc=$?
check "a notes line put back: pushed" "$rc $(tip)" "0 $(git rev-parse HEAD)"
exit $fail
