# Handoff
> Summary: For the next coordinator: where main stands after the stub rewrite and its follow-ups, the jobs in flight and what each leaves, what waits on Tess, how to run work (reviews per session, gating by judgement), what not to build, and parked items. Written by Sheave, who wound down with every job landed.

## Tess's direction (standing)
- Stay focused and moving; simple and correct. Modify plans and process freely.
- Fix major behaviour bugs first; perf, model and design review, API, wire and app work come after, in any order as Tess's time allows. No "alpha candidate" framing, no smoke passes for now.
- Principle first; carve-outs are a smell. A special case for one signal, one role or one path is the pattern to refuse (notes/principles.md). Never reason from how a thing was minted.
- Talk to her in plain words; no stage or job numbers.

## How work is run (learned this session)
- **Every worker session gets its own reviewer once it lands** (Tess): per-session reviews caught real bugs nearly every time (card wipes, a removal-evidence gap, a fix whose test passed without it); two batched reviews over ~250 commits missed them. A fix a review finds gets its own reviewer too.
- **Split**: two on the primary workstream (workers and their reviewers), two on cleanup and workflow, while forward work runs.
- **Gating by judgement** (Tess): a change that can affect other crates goes through `tools/merge-branch gate` and `land`; a contained or test-only change may land on its crates' tests. Either way main ends red only with listed failures. The gate replays a NEW failing seed on the merge base and marks it ON-BASE.
- notes/coordination.md holds the brief rules gathered from complaints (a fix's test asserts its own effect; an engine change runs osis-sync's tests; undo or retention changes run osis's undo tests; an issue's repro quotes its failing assertion and says whether a cause was probed or guessed; tests deleted or replaced are named in commits; one agent per worktree; cd to the path `tools/claim` printed).
- Design studies before big changes: brief the problem and Tess's model, not a conclusion; challenge a study that reasons from the implementation (the first cards study tied reachability to admin structure and was rejected).

## State on main
- **The stub rewrite and its follow-ups**: grants belong to the granted thing (signal → reference → sync → permissions); a node follows any stub; opening a sync ID by claims carried in the commits that box holders, one open rule, `Head`, claim pages for any number of holders (notes/stubs.md, notes/sync-opens.md, notes/sync-access.md); the local part's log (handed role commits enter nothing); chain stubs at every hop; one read path for the secrets index; removal evidence wrapped by rank so a removed reader judges its removal whatever rotations follow; cards as one entry per node, no card snapshot off its path; a grant signal is values plus a held-history weak (other signal rules removed; one kept: the weak brings a stub without a role, see Waiting on Tess).
- **Sync IDs fixed at minting** (a genesis seed chained from the mint admin's): built to make concurrent promotions converge, but never designed well (issues/sync-ids-at-minting-design.md).
- **Terms cleaned**: claim (not entry for the per-holder item), grant (not edge), record grant, lowering and removal, role (not rights), rotator, sharer, minting; policy refuses the old words (issues/deprecated-terms.md lists what remains, including "under" for minting).
- **Tests**: the sync differential failed 5 of 100 full-size seeds at last count (issues/differential-full-size-classes.md); every red on main is a tools/known_failures.txt line with its issue. Test cost rose with the engine changes (issues/test-time.md); the gate often runs past its wall cap at high box load.

## In flight at this writing
Nothing: Sheave wound down here and launches no more agents.

## Reviews owed
- sheave-p18-seeds (0e92e10f27 certificate-blob wait read inside its memo; 328624d1b6 a body dropped from the fetch queue as unwanted is settled; 62b837391a a thing a unit holds whole is synced before its box arrives). Full size then failed 1 of 100 (seed 18, a stub the model does not follow, undiagnosed, from another landing); small seeds 881276323559, 684376802703 and 229264942808 listed. Seed 229264942808 needs a call (issues/differential-reads-unlike-reference.md): a node that released a dependent thing on its only path to another never enters it, as spec/sync-set.md §2 Carriers says; the worker's pick is the stub carrying the dependent's record, which belongs with the dependent/independent pass. The seed-9 corrupt delta no longer reproduces and is unexplained (the classes issue says how to bring it back).
- sheave-p19-reach (3b33d1d2a6 StepKeys.tla, fae31dd86e and 79abf02df6 grants need no keys). Known gap it leaves: a holder left out at its grant (the granter lacked its keys) sends no stranded report, since reporting needs a sync ID the node already reads, so it gets in only once its keys reach the granter otherwise (a card today); before, such a grant was refused. Its held-model change (a grant fire read as a locator, role only by claim, a "roles by claims" property and its failing control) is done but not landed, since the sync differential would go red without the engine half: the patch is kept at /home/ai/osis-profiles/held-model-fire-as-locator.patch, and notes/reachability-design.md describes it and the engine plan (delete the fire cut and the fire stub clause; held signals in their own index following the named sync ID and trying the named holder's claim keys).
- sheave-f4-oracle (6b75725066, 799b452352, cb072e2d0c, 4dc5caf29e): oracle corner tests, `take_claims` reopening its secret's dependents in the same transaction, `Engine::check_every_tx` for every crate's tests, and a new normal bug filed: issues/stranded-store-regrant.md (a store granted sync again two steps past its head never re-enters).

Other than those, none landed unreviewed besides the in-flight jobs above once they land. Delete each as its review lands; if winding down leaves some unreviewed, they stay listed here for the next coordinator.

## Waiting on Tess
- **Sync IDs at minting** (issues/sync-ids-at-minting-design.md): a minted thing's sync ID depends on its mint admin, a writer minting with X as mint admin cannot compute it, and minting differs from granting admin. Reachability's card removal and the dependent/independent pass wait on it. Related: issues/tid-and-sync-id-one.md (tid and sync ID may be one id; not now).
- **The grant-signal stub rule** (issues/grant-signal-stub-rule.md): a grant fire's weak brings a stub without any role. Recommended: a fire is a locator delivered by fire, a role only by claim; the p19 job builds that, so this closes when it lands.
- **Reachability's remaining decisions** (notes/reachability-design.md): carry for a referenced thing a reader holds no role on (Tess leaned to the stub holding the thing's sync ID); fork handling; steps binding keysets; the signal bit. All wait on the sync-ID design.
- **Lowered-writer deletes at stores** (issues/lowered-writer-deletes-at-stores.md): both options broken; a design pass.
- **Link sharer address** (issues/link-sharer-unreachable.md): links list the sharer with no address; a privacy choice.
- **Chain holders at sync**: a reader of a unit learns its own chain's holders of a thing it reaches at sync. Sheave reads that as the requirements' "who granted it"; a strict reading wants her word.
- **Dispute sides end with the removal held** (spec/permissions.md §5.1): releasing a thing ends its recorded side; Sheave reads "sides stick" as while the thing is held.
- **Wording in spec/requirements.md and README.md**: three requirements lines and one README line still use the old role and removal words, plus one wording in notes/principles.md (issues/deprecated-terms.md).
- Every other tess-call issue is listed in notes/priorities.md, Parked on Tess.

## The route
1. Review the sessions under Reviews owed, one reviewer each; then main's reds (notes/priorities.md First).
2. The sync-ID design with Tess, then reachability's rest (cards go), then the dependent/independent pass (issues/behaviour-depends-on-own-keys.md, and the record-grant leftovers noted in notes/stub-rewrite.md).
3. The structural items of notes/priorities.md, Core: reads never waiting on applies (issues/ui-thread-waits-on-node.md), coarse tracking of settled commits (issues/memory-per-commit.md), the evidence-rank rule (issues/cert-rank-walks-per-change.md, chosen: count only evidence not causally after a commit), slimming's remaining jobs (notes/slim-design.md).
4. Then known issues, dogfooding, and simplification beside them.

## Not to build on the way
- No grant list with the holder, no taken or accepted grant, no fire kept as proof (notes/stubs.md, Rejected).
- No reachability tied to admin structure (the profile minted with the inbox as mint admin was rejected), and no "person" concept: accounts are not people.
- No stub bent to carry what cards carry: a stub is a thing's role entries cut to what the unit's readers open.
- No rule for one signal: a grant signal's values are core's to read; retention, firing and ending come from the general rules.
- No fix sized by its label: probe each failing test first.

## Parked
- Low follow-ups from the last reviews: issues/reading-refused-untested.md (four untested parts of the reading-budget retry), the test-design Small items (mutate.py has no per-mutant timeout outside seeded tests).
- `windlass-wiring-1` on GitHub has nothing to land; delete it when Tess says.
- Cleanup items not started: issues/strip-rule-gaps.md (untested rules), two later shrunk-script replays in the sync differential test file, the test-design Small items list.

## Habits that saved time
- Run `tools/gate.sh --plan` from a worktree for what a change selects; never pass a flag where `merge-branch` wants a branch name.
- Long by-hand runs from a copied test binary; storms traced by hand, never shrunk.
- This note names no code in backticks and no issue by path that a landing may delete: either fails policy.
