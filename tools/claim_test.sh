#!/bin/sh
# Tests tools/claim against a temp repo with a bare origin and a fake `wt` (claim: a git worktree
# of BRANCH, made from BASE when new; list: path and branch): a new branch starts at origin/main, a
# stale local branch is reset to its pushed copy (naming the refs still holding what it dropped), an ancestor fast-forwards, a local
# branch without a pushed copy that origin/main contains (landed earlier) fast-forwards to origin/main, a branch a worktree holds is handed back, a worktree's name is refused, a dirty worktree moves
# nothing, and the fuzz target loses its release profiles. Exit 1 on a mismatch.
set -eu
claim=$(cd "$(dirname "$0")" && pwd)/claim
d=$(mktemp -d)
trap 'rm -rf "$d"' EXIT
fail=0
check() { [ "$2" = "$3" ] || { echo "FAIL $1: got '$2', want '$3'"; fail=1; }; }
mkdir "$d/bin"
cat > "$d/bin/wt" <<'EOF'
#!/bin/sh
set -e
top=$(git rev-parse --show-toplevel)
case $1 in
claim)
    n=$(ls "$top/.wts" 2> /dev/null | wc -l); p="$top/.wts/w$n"
    if git rev-parse -q --verify "refs/heads/$2" > /dev/null; then git worktree add -q "$p" "$2"; else git worktree add -q -b "$2" "$p" "$3"; fi
    [ -z "${FAKE_DIRTY:-}" ] || echo x > "$p/junk"
    echo "$2" > "$top/.wtclaim$n"; echo "$p" ;;
list) for c in "$top"/.wtclaim*; do n=${c##*.wtclaim}; echo "$top/.wts/w$n $(cat "$c") (claimed)"; done ;;
esac
EOF
chmod +x "$d/bin/wt"
PATH="$d/bin:$PATH"
git init -q --bare -b main "$d/origin.git"
git clone -q "$d/origin.git" "$d/a" 2> /dev/null
cd "$d/a"
git config user.email t@t && git config user.name t
echo base > f && git add f && git commit -qm base && git push -q origin HEAD:main
# a worker's branch pushed as coord-task, then rebased and pushed again: the local copy is stale
git checkout -qb task && echo one > g && git add g && git commit -qm one
git push -q origin task:coord-task
git checkout -q main && echo two >> f && git commit -qam two && git push -q origin HEAD:main
git checkout -q task && git rebase -q main && git push -q -f origin task:coord-task
git reset -q --hard HEAD~1 && echo old > g && git add g && git commit -qm "pre-rebase one"
git checkout -q main
git branch other task
w=$("$claim" task 2> "$d/err")
check "stale local reset to the pushed copy" "$(git -C "$w" rev-parse HEAD)" "$(git rev-parse origin/coord-task)"
check "dropped commits named where kept" "$(grep -c 'each is still on other' "$d/err")" "1"
# a new branch starts at origin/main as fetched
w2=$("$claim" fresh 2> /dev/null)
check "new branch at origin/main" "$(git -C "$w2" rev-parse HEAD)" "$(git rev-parse origin/main)"
w2b=$("$claim" fresh 2> "$d/err")
check "held branch: its worktree handed back" "$w2b $(grep -c 'is held by' "$d/err")" "$w2 1"
# a worktree's name is refused, naming the branch it holds; no branch is made
"$claim" "$(basename "$w2")" > /dev/null 2> "$d/err" && rc=0 || rc=$?
check "worktree name: refused with its branch" "$rc $(grep -c 'tools/claim fresh' "$d/err") $(git branch --list "$(basename "$w2")" | wc -l)" "1 1 0"
# an ancestor of the pushed copy (here pushed under its own name) fast-forwards; a dirty worktree moves nothing
git branch behind origin/main~1
git push -q origin "$(git rev-parse origin/main)":refs/heads/behind
w3=$("$claim" behind 2> /dev/null)
check "ancestor fast-forwarded" "$(git -C "$w3" rev-parse HEAD)" "$(git rev-parse origin/behind)"
git branch dirty origin/main~1
git push -q origin "$(git rev-parse origin/main)":refs/heads/coord-dirty
FAKE_DIRTY=1 "$claim" dirty > /dev/null 2>&1 && rc=0 || rc=$?
check "dirty: refused, nothing moved" "$rc $(git -C "$d/a/.wts/w3" rev-parse HEAD)" "1 $(git rev-parse origin/main~1)"
# a landed branch kept locally, no pushed copy: fast-forwarded to origin/main
git branch landed origin/main~1
w4=$("$claim" landed 2> "$d/err")
check "landed branch fast-forwarded to origin/main" "$(git -C "$w4" rev-parse HEAD) $(grep -c 'fast-forwarded landed to origin/main' "$d/err")" "$(git rev-parse origin/main) 1"
# the fuzz target: release profiles dropped
w5=$("$claim" fuzzed 2> /dev/null)
t=$w5/core/test/fuzz/target
mkdir -p "$t/release/build" "$t/x86_64-unknown-linux-gnu/release" "$t/x86_64-unknown-linux-gnu/debug" "$t/debug"
python3 -c 'import importlib.machinery as m, sys; m.SourceFileLoader("claim", sys.argv[1]).load_module().fuzz_target(sys.argv[2])' "$claim" "$w5" 2> /dev/null
check "release profiles dropped" "$(cd "$t" && find . -mindepth 1 | sort | tr '\n' ' ')" "./debug ./x86_64-unknown-linux-gnu ./x86_64-unknown-linux-gnu/debug "
# another trunk (git config osis.trunk): a new branch starts there
rm .wtclaim3  # room under the cap
git push -q origin "$(git rev-parse task)":refs/heads/big && git config osis.trunk big
w6=$("$claim" onbig 2> /dev/null)
check "another trunk: new branch starts there" "$(git -C "$w6" rev-parse HEAD)" "$(git rev-parse task)"
git config --unset osis.trunk
# the cap on worktrees: a claim that would make a seventh is refused and makes no branch; a free one is taken
room() { python3 -c 'import importlib.machinery as m, sys; m.SourceFileLoader("claim", sys.argv[1]).load_module().room()' "$claim" > /dev/null 2>&1 && echo ok || echo refused; }
mkdir "$d/full"
printf '#!/bin/sh\ncat "%s/list"\n' "$d" > "$d/full/wt"
chmod +x "$d/full/wt"
held() { for i in "$@"; do echo "/r/.worktrees/wt$i b$i (claimed)"; done; }
held 1 2 3 4 5 6 > "$d/list"
check "six held: refused" "$(PATH="$d/full:$PATH" room)" "refused"
PATH="$d/full:$PATH" "$claim" seventh > /dev/null 2>&1 || true
check "refused: no branch made" "$(git branch --list seventh | wc -l)" "0"
held 1 2 3 4 5 > "$d/list"
check "five held: room" "$(PATH="$d/full:$PATH" room)" "ok"
{ held 1 2 3 4 5; echo "/r/.worktrees/wt6 free"; } > "$d/list"
check "six, one free: room" "$(PATH="$d/full:$PATH" room)" "ok"
check "no branch: usage" "$("$claim" > /dev/null 2>&1 && echo 0 || echo $?)" "1"
exit $fail
