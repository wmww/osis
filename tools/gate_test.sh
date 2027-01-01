#!/bin/sh
# Tests tools/gate.sh's hold runner (--held), its check that the tree stays as it is, and tools/test_watch.py's hang bound under it, in a
# throwaway repo. Exit 1 on a mismatch.
set -e
gate=$(cd "$(dirname "$0")" && pwd)/gate.sh
dir=$(mktemp -d)
trap 'rm -rf "$dir"' EXIT
cd "$dir"
git init -q
fail=0 n=0
# the hold's runner (--held): only under tools/heavy (HEAVY_HELD), every `run LIMIT CMD` line side by side
# with stdin closed, each output printed in order, `LIMIT EXIT LOG` per run added to runs.res (the gate's,
# its GUI tests' line already in it); exit 1 if any failed; `build` lines are not its. `ran` and the
# results are in the order the runs ended: compared sorted
held() {
  name=$1 want=$2; shift 2
  rm -f ran runs.res; rc=0; got=$(env "$@" sh "$gate" --held runs 2>&1) || rc=$?
  got="exit $rc: $(printf '%s\n' "$got" | grep -v -e '^   (' | tr '\n' '|')ran: $(sort ran 2>/dev/null | tr '\n' ' ')res: $(cut -d' ' -f1,2 runs.res 2>/dev/null | sort | tr '\n' ' ')"
  n=$((n + 1)); if [ "$got" = "$want" ]; then :; else echo "FAIL held $name: got '$got', want '$want'"; fail=1; fi
}
printf '%s\n' "build echo b >> ran" "run t echo 1 >> ran" "run t cat; echo 2 >> ran" "run t echo 3 >> ran" > runs
held "unlocked" "exit 2: gate: --held is internal: only the gate's tools/heavy hold runs it|ran: res: " -u HEAVY_HELD
held "every run, stdin closed" "exit 0: == sh -c echo 1 >> ran|== sh -c cat; echo 2 >> ran|== sh -c echo 3 >> ran|ran: 1 2 3 res: t 0 t 0 t 0 " HEAVY_HELD=1
printf '%s\n' "run a echo 1 >> ran" "run b echo out; exit 7" "run c echo 3 >> ran" > runs
held "a failure ends nothing" "exit 1: == sh -c echo 1 >> ran|== sh -c echo out; exit 7|out|== sh -c echo 3 >> ran|ran: 1 3 res: a 0 b 7 c 0 " HEAVY_HELD=1
[ "$(cat runs.2.log)" = out ] || { echo "FAIL held: runs.2.log is '$(cat runs.2.log)', want 'out'"; fail=1; }
# side by side: the first run waits (up to 5 s) for the second's file; the pool holds a slot per thread
printf '%s\n' "run a i=0; until [ -e go ] || [ \$i -gt 50 ]; do sleep 0.1; i=\$((i + 1)); done; rm go" "run b touch go" \
  "run c python3 -c 'import os; os.set_blocking(3, False); print(len(os.read(3, 4096)))'" > runs
held "side by side, one pool" "exit 0: == sh -c i=0; until [ -e go ] || [ \$i -gt 50 ]; do sleep 0.1; i=\$((i + 1)); done; rm go|== sh -c touch go|== sh -c python3 -c 'import os; os.set_blocking(3, False); print(len(os.read(3, 4096)))'|$(nproc)|ran: res: a 0 b 0 c 0 " HEAVY_HELD=1
# a result written before the hold (the GUI tests') kept
printf 'gate.gui-tests 0 g\n' > runs.res
printf '%s\n' "run t echo 1 >> ran" > runs
rc=0; got=$(env HEAVY_HELD=1 sh "$gate" --held runs 2>&1) || rc=$?
n=$((n + 1)); [ "$rc" = 0 ] || { echo "FAIL held: got $rc '$got'"; fail=1; }
n=$((n + 1)); [ "$(cut -d' ' -f1,2 runs.res | tr '\n' ' ')" = "gate.gui-tests 0 t 0 " ] || { echo "FAIL held: earlier results not kept: $(cat runs.res)"; fail=1; }
# a default-tests stage whose target hangs (a fake cargo: target a's "binary" sleeps after
# libtest's 60-second notice): stopped after GATE_HANG_S, its running test named, target b still run
mkdir fakebin
cat > fakebin/cargo <<'FAKE'
#!/bin/sh
printf '     Running tests/a.rs (a-1)\n\nrunning 2 tests\ntest a::fine ... ok\n'
sh -c 'echo $$ > hung.pid; echo "test a::spin has been running for over 60 seconds"; exec sleep 300'
printf 'error: test failed, to rerun pass `--test a`\n     Running tests/b.rs (b-2)\n\nrunning 1 test\ntest b::fine ... ok\n\ntest result: ok. 1 passed; 0 failed; 0 ignored; 0 measured; 0 filtered out; finished in 0.00s\n\nerror: 1 target failed:\n    `--test a`\n'
exit 101
FAKE
chmod +x fakebin/cargo
echo "run default-tests python3 $(dirname "$gate")/test_watch.py cargo test --no-fail-fast" > runs
rm -f runs.res; s0=$(date +%s); rc=0; env HEAVY_HELD=1 GATE_HANG_S=1 PATH="$PWD/fakebin:$PATH" sh "$gate" --held runs > /dev/null 2>&1 || rc=$?
took=$(( $(date +%s) - s0 ))
got="exit $rc, res $(cut -d' ' -f1,2 runs.res), hung $(grep -c '^gate: hung test: a::spin$' runs.1.log), b ran $(grep -c '^test b::fine \.\.\. ok$' runs.1.log)"
n=$((n + 1)); [ "$got" = "exit 1, res default-tests 101, hung 1, b ran 1" ] || { echo "FAIL held hang: got '$got'"; fail=1; }
n=$((n + 1)); [ "$took" -lt 60 ] || { echo "FAIL held hang: took ${took}s"; fail=1; }
n=$((n + 1)); ! kill -0 "$(cat hung.pid)" 2>/dev/null || { echo "FAIL held hang: the hung process $(cat hung.pid) still runs"; fail=1; kill "$(cat hung.pid)"; }
n=$((n + 1)); [ "$(python3 -c 'import sys; sys.path.insert(0, sys.argv[1]); import gate_failures; print([x[0] for x in gate_failures.cargo_failures(open("runs.1.log").read())])' "$(dirname "$gate")")" = "['a::spin']" ] || { echo "FAIL held hang: the summary does not name a::spin"; fail=1; }
# a one-thread target (`test NAME ... ` printed at its start) whose cargo dies, its test orphaned
# holding the output pipe: the watcher (their subreaper) still stops it and names the test
cat > fakebin/cargo <<'FAKE'
#!/bin/sh
printf '     Running tests/a.rs (a-1)\n\nrunning 1 test\ntest a::spin ... '
sh -c 'echo $$ > hung.pid; exec sleep 300' &
while [ ! -s hung.pid ]; do :; done
kill -9 $$
FAKE
rm -f hung.pid
rc=0; out=$(env GATE_HANG_S=1 PATH="$PWD/fakebin:$PATH" python3 "$(dirname "$gate")/test_watch.py" cargo test 2>&1) || rc=$?
n=$((n + 1)); [ "$rc $(printf '%s\n' "$out" | grep -c -e '^gate: hung test: a::spin$' -e '^gate: hung: stopped [0-9].*, 1 processes$')" = "137 2" ] || { echo "FAIL orphan hang: rc $rc, out '$out'"; fail=1; }
n=$((n + 1)); ! kill -0 "$(cat hung.pid)" 2>/dev/null || { echo "FAIL orphan hang: $(cat hung.pid) still runs"; fail=1; kill "$(cat hung.pid)"; }
rm -rf runs runs.* ran fakebin hung.pid
# a whole gate over fakes: one whose hold edits the tree fails, notes aside (a build in it would be of the edit)
mkdir -p tools notes fakebin
cp "$gate" tools/gate.sh
echo 'import sys; print("core=1 gui= unify= tooling=") if "--steps" in sys.argv else open(sys.argv[-1], "a").write("run t true" + chr(10))' > tools/test_select.py
touch tools/none_test.py tools/policy.py tools/locks tools/limits.py tools/gate_failures.py src notes/n
printf '#!/bin/sh\nshift; "$EDIT" && HEAVY_HELD=1 "$@"\n' > tools/heavy
printf '#!/bin/sh\necho x >> %s\n' src > fakebin/edit-src
printf '#!/bin/sh\necho x >> %s\n' notes/n > fakebin/edit-notes
printf '#!/bin/sh\n' > fakebin/cargo
chmod +x tools/heavy fakebin/*
git add -A && git -c user.name=t -c user.email=t@t commit -qm one
for c in "edit-src 1" "edit-notes 0" "true 0"; do
  rc=0; out=$(EDIT=${c% *} PATH="$PWD/fakebin:$PATH" sh tools/gate.sh --all 2>&1) || rc=$?
  n=$((n + 1)); [ "$rc $(printf '%s\n' "$out" | grep -c 'the tree changed while the gate ran (src )')" = "${c#* } ${c#* }" ] || { echo "FAIL tree, ${c% *}: rc $rc, out '$out'"; fail=1; }
  git checkout -q .
done
echo "gate: $n cases, $([ $fail = 0 ] && echo ok || echo FAILED)"
exit $fail
