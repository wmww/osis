#!/bin/sh
# Tests tools/logrun: CMD's exit comes back, its output goes to LOG, the verdict lines print. Exit 1 on a mismatch.
tools=$(cd "$(dirname "$0")" && pwd)
d=$(mktemp -d)
trap 'rm -rf "$d"' EXIT
out=$("$tools/logrun" "$d/sub/log" sh -c 'echo noise; echo "test result: FAILED. 1 passed; 1 failed"; exit 101')
rc=$?
[ "$rc" = 101 ] || { echo "FAIL exit: $rc"; exit 1; }
[ "$(grep -c noise "$d/sub/log")" = 1 ] || { echo "FAIL log"; exit 1; }
[ "$out" = "test result: FAILED. 1 passed; 1 failed
logrun: exit 101 ($d/sub/log)" ] || { echo "FAIL output: $out"; exit 1; }
# a filtered `cargo test` that ran nothing, or an `--exact` name that ran nowhere, exits 1
zero='echo "test result: ok. 0 passed; 0 failed; 0 ignored; 0 measured; 9 filtered out"'
"$tools/logrun" "$d/z" sh -c "$zero" test -- --skip x a::b > "$d/out"; rc=$?
[ "$rc" = 1 ] && grep -q "ran no test" "$d/out" || { echo "FAIL zero: $rc"; cat "$d/out"; exit 1; }
one='echo "test a::b ... ok"; echo "test result: ok. 1 passed; 0 failed"; echo "test result: ok. 0 passed; 0 failed"'
"$tools/logrun" "$d/e" sh -c "$one" test -- --exact a::b a::c > "$d/out"; rc=$?
[ "$rc" = 1 ] && grep -q -- "--exact a::c ran in no binary" "$d/out" && ! grep -q "a::b ran" "$d/out" || { echo "FAIL exact: $rc"; cat "$d/out"; exit 1; }
"$tools/logrun" "$d/f" sh -c "$one" test -- --exact a::b > "$d/out" || { echo "FAIL exact all ran"; cat "$d/out"; exit 1; }
"$tools/logrun" "$d/g" sh -c "$zero" build > "$d/out" || { echo "FAIL no filter"; exit 1; }
# a failing `cargo test` marks each failing test as the gate does
r=$d/root; mkdir -p "$r/tools" "$r/issues"; cp "$tools/logrun" "$tools/gate_failures.py" "$r/tools/"; touch "$r/issues/x.md"
echo 'c/a::listed - issues/x.md boom' > "$r/tools/known_failures.txt"
printf '%s\n' "     Running tests/it/main.rs (target/debug/deps/it-1)" "test a::listed ... FAILED" "test a::other ... FAILED" "" \
    "failures:" "" "---- a::listed stdout ----" "boom" "---- a::other stdout ----" "bang" "" "failures:" "    a::listed" "    a::other" "" \
    "test result: FAILED. 0 passed; 2 failed" "error: test failed, to rerun pass \`-p c --test it\`" "error: 1 target failed:" > "$d/run.txt"
"$r/tools/logrun" "$d/k" sh -c "cat '$d/run.txt'; exit 101" test > "$d/out"; rc=$?
[ "$rc" = 101 ] && grep -qx "logrun: KNOWN a::listed (issues/x.md)" "$d/out" && grep -qx "logrun: NEW a::other" "$d/out" || { echo "FAIL marks: $rc"; cat "$d/out"; exit 1; }
echo "logrun_test: ok"
