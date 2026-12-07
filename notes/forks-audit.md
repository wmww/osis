# Forks audit: the filter design
> Summary: Audit of "forks as a filter" (branch `Binnacle-filter-design` at 53cdc0615c; its forks-design note and the Forks section of its spec/permissions.md): its principle, where it holds and where rules patch cases, the true count of fork-only rules outside the subsystem, the two blockers' causes, and the verdict (not salvageable as stated: a commit's side is not a function of signed data, and the filter deletes its own inputs).

## The principle
A node's sides pick a subset of its held commits that reads as a history with no fight; every other rule runs over that subset ("what exists") unchanged. For that to work the subset must be (a) closed under every way one commit refers to another, (b) a function of what the node holds, and (c) well defined. The design meets none of the three by construction; each gap is closed by a rule added where a test found it.

Code names below are the branch's, not main's.
## Where it holds, where it patches
- **Holds**: switching is a re-read of a different subset (no in-place switch logic); the walk lost its trust input; Foreign keysets and box records are gone. In an honest history nothing is filtered.
- **(a) Closure is approximated, not derived.** Which side a commit is on is a fact about its writer's local view, which nothing signed records. The filter guesses it from what a commit names, so every naming path needs its own rule: keysets carrying a lowering (hence carried lowerings widened), boxes and lists at a keyset, a write naming an epoch (hence a new signed header field written only for the filter), derivation chains, frozen keysets, "a mark goes only once every writer of it is out" (so a hostile re-write of a keyset cannot take honest commits with it), a contested lowering the walk drops anyway taking nothing with it. What still leaks is the cases with no naming path: writes under a shared pre-fork epoch count on both sides, the race, a removed party keeping its epoch alive by re-writing its keyset. Snapshot copies are a naming path nobody covered (blocker 1).
- **(b) The filter deletes its own inputs.** The filter is computed from held commits (contested sets, names), and the keep rule says filtered commits are dropped. Dropping one would change the filter, so the design records derived state at release time (gone marks, the evidence's side, clear_gone exceptions). Readings then depend on when commits were let go, not only on what is held, marks and choices: the branch's issue fork-release-records-sides is structural, not a bug. The only in-design fixes are keeping every filtered commit's naming facts forever (attacker-fed storage, against "neither keeps") or restating determinism over a recorded per-node set, which is the old trust set back (control `-received`, sides recorded as fights open, is the design's own failing control).
- **(c) No meaning beyond the algorithm.** T reads "contested over what exists", and what exists is what T leaves: T is not monotone, so fixpoints may be absent (a sided-with lowering whose own take makes it not apply: `p :- not p`) or several. Iterate-from-none with "union of the cycle" is a deterministic tie-break, not a definition; the union is not a fixpoint; void then re-reads. The stratified alternative (contested over the held set) is the control `-contested`, which fails `idle side`, so the circularity is load-bearing. Stacked: sides worked out to a fixpoint over disputes, F to a fixpoint, void to a fixpoint, over the walk's own pass fixpoint. "Two fixpoints: none in 104,000 worlds" is evidence, not a proof. Excluding "a lowering contesting its own commit" (the reviewer's lead) would be one more case.

## Fork-only rules outside the subsystem
The design counts 1 by excluding facts other rules "produce without knowing why". Counting every rule that exists only because of forks, outside perm's filter and engine `sides/`:
1. Wire: a per-thing write epoch in every commit header (spec/wire.md §4 field 7), with its writer rule (write::write_epochs, Core::derivation).
2. Keys: carried lowerings widened to anything below M, judged on the lowered grant's own target (spec/crypto.md §4 Holders' keysets).
3. Keys: Stale counts a keyset written only by a let-go filtered commit as invalid (Core::invalid_keyset_writers reads Sides::gone).
4. Keys: Stale reads every box the node's own commits put, of any validity, filtered or let go; `Indexes::boxed` carries a `valid` flag and `role_boxed` reads only valid ones.
5. Storage: own_boxed rows (`ob/`), an event log not derived from held commits.
6. Storage: the names index (`records::NAMES`, `Indexes::names`/`namers`) for every held commit at every node, honest or not.
7. Storage: evidence rows (a let-go R's commit and blobs) and the gone set, kept outside the held set.
8. Walk: a frontier names only what exists at its writer (spec/validity.md §1.7 Frontier; `receipt::frontier_and_requests`).
9. Walk: the list's `end(F)` is read sided with R (§1.8 The list).
10. Validity: point queries (`Timeline::judge`, `judge_right`) answer a filtered commit as absent; a commit starting or stopping existing is re-judged (Changed::exists).
11. Retention: `release_entry` lets go any commit that does not exist, own included, with hooks in `retention::release` and `sync/held.rs`.
12. Sync: an entry opening to a commit that does not exist is charged to its bringer and dropped (spec/sync-store.md §5).
13. Sync: never delete at a source what does not exist here (the branch's Forks section, What a node keeps).
14. Sync: switching pulls anew the reach's units (the branch's Forks section, Switching).
15. Opens: a verifier judges proofs with the sides taking them in would record (spec/sync-opens.md; predates the branch).
16. Content: snapshot copies of a commit that does not exist, unspecified (blocker 1).

And one global change: spec/overview.md Determinism is now "held data and sides", and by (b) in fact also release history.

## Blockers
1. **"The walk reads behind an input"** (`order::held_set_decides_exhaustive`, `OSIS_ORDER_SEED=574307737913`; replayed, cause checked by probe). Snapshot b4b9… carries commit 0997…, which becomes filtered. The walk forgets 0997 and drops it from the snapshot's carried set, but `Exists` (perm `timeline.rs`) hides filtered commits from `commit()` and from a commit's `carriers` only, not from a snapshot's own `carries` list, and `refilter` re-takes only the commits that moved, not those whose reading names them. So the snapshot's reading (`carries` = [0997, 4b15, eab6]) differs from what the walk holds ([4b15, eab6]) with nothing marking it. Locally fixable (filter `carries`, re-take the carriers of moved commits), but it is the same class as the earlier Changed::exists bug: the filter is a second held-set layer beside the incremental walk's touch tracking, so every "among those held" relation must be mirrored in `Exists` and every dependent re-taken by hand. The spec also never says what a copy of a commit that does not exist means (§5.2 Copies).
2. **roles-model 21.6 G** against main's 1.7 (cause guessed, not measured): stable_filter runs contested_by (several walks per round) once over E and once more per filtered commit per iterate, and the fixpoint probe runs it again from everything filtered.

## Verdict
Not salvageable as stated. The failed assumption: **that which side a commit belongs to can be read from the signed data a node holds**, so a filter over held commits can carve out one side. It cannot: a commit's side is its writer's local view, unsigned. Every rule above is a proxy for that missing fact (names, write epochs, widened carried lowerings, own boxes) or a repair of a consequence (gone marks for (b), cycle union for (c)), and more will follow wherever a naming path is missed. A second assumption fails with it: that the other side's commits can be discarded while the filter stays a function of what is held.
