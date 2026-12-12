# Forgetting a write that gives nothing moves what is observed
> Summary: roles-model `-- 1000000 paths-tiny` fails `forgotten` in world 753708 (grant-class parts only): forgetting Z's removal of N5 moves what node 6 observes.
> Priority: normal
> Tags: perm, tests

The `forgotten` check (`story.rs`, `forget_moves`): forgetting a write that gives nothing must read alike. One world of a million fails it, under `fixed` and under `-list-own-cut` alike (no content in the world, so §2.1's answers play no part). Shrunk (trust {4}, node 6 holding 0-4):

```
0: H ts 3 (commit 0): B := None listing []
1: H ts 3 (commit 0): N5 := Admin listing []
2: H ts 3 (commit 0): Z := Admin listing []
3: Z ts 6: N5 := None listing [2]
4: N5 ts 10: H := None listing [0, 3]
5: H ts 4 (commit 5): N5 := None listing [3, 4]
6: H ts 4 (commit 5): Z := Admin until 6 listing [0, 2]
```

Forgetting 3 moves what is observed. Untraced: start with `cargo run -p roles-model --bin roles-model -- 0 paths-tiny --only 753708`. Either the check's notion of "gives nothing" misses a write a trusted lowering's list names (4 lists 3), or the walk reads a forgotten write's absence differently from its presence. The 20,000-world runs in the README table never reach it.
