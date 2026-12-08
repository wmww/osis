#!/bin/sh
# Tests tools/locks against a temp repo holding a workspace and a fuzz crate outside it (path
# dependencies only, so cargo needs no network): current locks pass; a stale fuzz lock fails naming
# it and the fix, committing nothing; --fix refreshes and commits it alone, after which the check
# passes; another cargo error (a broken manifest) is not reported as stale. Exit 1 on a mismatch.
set -eu
locks=$(cd "$(dirname "$0")" && pwd)/locks
d=$(mktemp -d)
trap 'rm -rf "$d"' EXIT
fail=0
check() { [ "$2" = "$3" ] || { echo "FAIL $1: got '$2', want '$3'"; fail=1; }; }
mkdir "$d/r" && cd "$d/r"
git init -q -b main && git config user.email t@t && git config user.name t
mkdir -p a/src b/src core/test/fuzz/src
printf '[workspace]\nmembers = ["a", "b"]\nresolver = "2"\n' > Cargo.toml
for p in a b; do printf '[package]\nname = "%s"\nversion = "0.1.0"\nedition = "2021"\n' $p > $p/Cargo.toml; : > $p/src/lib.rs; done
printf '[package]\nname = "f"\nversion = "0.1.0"\nedition = "2021"\n[dependencies]\na = { path = "../../../a" }\n[workspace]\n' > core/test/fuzz/Cargo.toml
: > core/test/fuzz/src/lib.rs
cargo metadata -q --format-version 1 > /dev/null
cargo metadata -q --format-version 1 --manifest-path core/test/fuzz/Cargo.toml > /dev/null
git add -A && git commit -qm base
"$locks" 2> /dev/null && rc=0 || rc=$?
check "current: pass" "$rc" "0"
# a dependency added to a, the workspace lock refreshed (as any build does), the fuzz lock not
printf '[dependencies]\nb = { path = "../b" }\n' >> a/Cargo.toml
cargo metadata -q --format-version 1 > /dev/null
git commit -qam dep
head=$(git rev-parse HEAD)
"$locks" 2> "$d/err" && rc=0 || rc=$?
check "stale fuzz lock: fails" "$rc" "1"
check "stale fuzz lock: names it and the fix" "$(grep -c 'stale: core/test/fuzz/Cargo.lock; fix: tools/locks --fix' "$d/err")" "1"
check "stale: nothing committed" "$(git rev-parse HEAD) $(git status --porcelain | wc -l)" "$head 0"
"$locks" --fix 2> /dev/null && rc=0 || rc=$?
check "--fix: one commit of the fuzz lock alone, clean tree" "$rc $(git rev-list --count "$head..HEAD") $(git diff --name-only "$head" HEAD) $(git status --porcelain | wc -l)" "0 1 core/test/fuzz/Cargo.lock 0"
"$locks" 2> /dev/null && rc=0 || rc=$?
check "after --fix: pass" "$rc" "0"
echo 'garbage' >> b/Cargo.toml
"$locks" --fix 2> "$d/err" && rc=0 || rc=$?
check "broken manifest: fails, not stale, nothing committed" "$rc $(grep -c 'not a stale lock' "$d/err") $(git rev-list --count "$head..HEAD")" "1 1 1"
exit $fail
