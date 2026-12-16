# Priorities
> Summary: The coordinator's plan: the work now (getting the project into shape for a new attempt at alpha), then the list that attempt starts from, the questions waiting on Tess, and what not to build.

## Now: getting into shape
Tess is rethinking keys and permissions and writing the result into vision/ (issues/keys-permissions-rethink.md). Until that lands the job is not features or bugs. It is to leave code, spec and notes small, clear and easy to change, whatever design comes:
1. **Understand**: how the pieces fit, where faults come from (notes/studies/bug-causes.md), written where a reader will look.
2. **Cut**: code, tests, rules and notes nothing needs. Notes not yet cut: app, accounts, chat, client-port, cli, networking, and the keys, permissions, forks, stubs and opens notes. `tools/loc.py` at the start: core 120,839 lines and 142,140 of tests. Total volume goes down, never up.
3. **Fewer concepts**: vision's words first; a named concept that is undefined, redundant or used once goes.
4. **Structure**: crates and abstractions that make sense under any keys design; shared systems in place of hand-kept state (the memo system is the example).

Rules for this phase:
- Behaviour stays much the same. A small change is fine where the code gets better; a new problem is recorded.
- Leave what the rethink will replace: claims, step keys, opens by credential, certificate epochs, stubs, lost access, fork sides. Cut around it, polish nothing inside it.
- A large refactor gets a design first; Tess sees it only where it is dramatic and not plainly better.
- Nothing is built at *Removed is never held*. Branches `never-held-2` (wt23), `never-held` (wt20), `forks-model` (wt2) and `joint-properties` (wt3) are kept, local to this machine.

### What the issues show
Counts by `keys-rethink`, `purge` (the purge design decides it) or neither tag, at this writing: 62, 5 and 92 issues. Each was held against the code or spec it names, and every core test disabled on one was run and still fails. The 44 whose claim that does not settle say "Not checked since" and a hash.

**92 stand whatever the rethink decides**, 42 of them above low. Less the test, spec and umbrella ones, few causes are behind them:
1. **Single inputs are bounded, what they add up to is not.** A stranger evicts honest records, a dial list aims nodes at a victim, a peer that keeps answering holds up waits (issues/resource-limits.md, issues/dial-candidates.md, issues/stall-rule-reads-one-connection.md). Sync was never read as an attacker would (issues/sync-security-review.md).
2. **An absence is taken for an answer.** A missing seed reads as "link ended", a disk error as "no reference", a value too large as a failed list, a blind store's lag as "synced" (issues/end-link-before-its-seed.md, issues/store-failures-swallowed.md, issues/field-rows-too-large.md, issues/waits-skip-kept-units-carrying.md).
3. **Judged on one moment and not again** (issues/diverged-while-held.md, issues/sync-unbuilt.md, issues/verdict-remnants.md).
4. **Cost and memory follow what is held, not what changed**: node starts, a follower per commit, whole snapshots, rows left behind (issues/work-grows-past-change.md, issues/memory-per-commit.md, issues/zero-growth.md).
5. **Ephemeral data has no settled meaning** (issues/ephemeral-signals.md, issues/connection-lived-data.md); issues/keep-alive-never-sheds.md and issues/superseded-entries-at-blind-stores.md come from that.
6. **A call with several steps checks too late or too little**: issues/set-role-self-with-own-link.md, issues/close-leaves-adminless.md.

**Behind the 62 that wait on the rethink**: the roster is locked by a secret it controls (opens, claims, certificates, stubs), a removal reaches back into writes others took in, and who may see what was never settled.

**The worst that needs no rethink**: one hostile writer's snapshot makes every other writer of an aspect loop without end (issues/false-copies-loop-covers.md). The purge design does not close it. The candidate that rested on history breaks in a model, and what is left waits on when a replaced body may go (notes/studies/removal-reach.md).

**Sound**: no open issue touches a promise in the commit format and what is refused of a peer's bytes (osis-commit, osis-proto, osis-blob), the crypto, schemas, things and their aspects, or the merge rule itself. The merge has cost issues and one fault no API reaches; the store has one gap, erasing its root key. 27 of 75 lines in notes/promises.md hold with no exception.

Everything below is the list the next attempt starts from; nobody works on it now.

## How to use and maintain
- **The target** (Tess): an alpha: a core that works, is simple, and has every big design decision made, in roughly its final design. Speed and hardening come after. No scenario stands for it: any scenario is far easier to pass without a sound build of the model, so a target one invites shortcuts.
- **Four agents**, about half forward progress and half cleanup and workflow; a review counts as the kind of work it reviews (notes/agents/coordinator.md, Job mix). One worker owns a line of work end to end; one reviewer reads it at the end.
- **Re-read, don't follow**: reorder as things land and findings come in. Spinning that points at a bigger problem pauses the work for Tess.
- **Don't fix what is about to change**: where a failure sits in code an active refactor drops or rewrites, do that refactor rather than patch the old code.
- **Simplify at agent cost freely**; bring Tess only trade-offs touching what she cares about (API-visible behaviour, promised properties, significant performance), each as the situation in a user's terms with its options.
- **Failures are indicators, not the oracle** (Tess): look for the design problem a run of failures points at. Count bugs, never failing tests. A fix states why the design was broken in a way that holds whether or not the test exists.
- Keep items a few lines with pointers; detail lives in notes and issues.

## The work
Toward an alpha candidate: every big design decision made, built in roughly its final form, working. The bar for a candidate: dogfood runs on current main and is used; every promise on the board is tested or disabled on a named issue; the adversarial review is done. Decisions waiting on Tess: Waiting on Tess, below.
**Waits on the rethink** (tag `keys-rethink`); build none of it before:
1. **Keys and epochs**: an epoch's rotation commit taken by a backdated re-write (issues/backdated-rewrite-takes-an-epoch.md); Carried against what is sent (issues/carried-logging-unbuilt.md); a secret's status as a verdict (issues/void-grant-secret-status.md).
2. **Opens** (issues/opens-as-a-verdict.md, issues/record-own-statements.md): a claimant through a third node's thing opens nothing (issues/claimants-moved-while-away.md); a node wanting a thing opens it on its own proof (issues/granted-strong-target-unfound.md).
3. **Forks** (vision/forks.md, spec/validity.md §5, notes/forks.md): stores judging by an epoch's own side (issues/store-sides-found.md); a default side by own admin (issues/default-side-by-own-admin.md); a fork's network-wide end; the rules' own model fails in a few worlds (issues/roles-model-defeat-dropped.md).
4. **Removal**: the list's bound and cost (issues/removal-list-cost.md); its result names what it dropped (issues/removal-result.md); a removed key's overlap voids honest writes (issues/overlap-among-valid-commits.md).
5. **Evidence as the spec says** (issues/stated-path-certificates.md, issues/spec-code-gaps.md), and no designated node (issues/waits-on-a-designated-node.md).
6. **Open bugs there**: issues/honest-run-stranded-left-out.md (fails on main), issues/public-role-stale-certificate.md, issues/stale-role-entries-while-wants-unanswered.md, issues/batch-removal-check-mid-batch.md, issues/key-grant-forks-unlisted.md.

**The purge design's** (tag `purge`): issues/purge-history-expiry.md, beside issues/false-copies-loop-covers.md, which closes issues/strip-behind-a-gap.md and issues/rotations-first-or-last-pends.md, or must be shown not to.

**Stands either way**:
1. **What a hostile party can add up to** (What the issues show, 1), then the security review, begun with issues/leaving-node-trusts-one-reader.md.
2. **Answers from an absence** (2): issues/end-link-before-its-seed.md, issues/store-failures-swallowed.md, issues/field-rows-too-large.md, issues/waits-skip-kept-units-carrying.md, issues/set-role-self-with-own-link.md, issues/close-leaves-adminless.md.
3. **Convergence faces left** (notes/pending.md; issues/diverged-while-held.md): the restamped refused entry's test; the Convergence rows of issues/sync-unbuilt.md; issues/verdict-remnants.md; issues/differential-classes.md.
4. **Work and memory in proportion to change**: issues/start-cost-grows-with-held.md (a goal by vision/perf.md), issues/many-things-cost.md, issues/memory-per-commit.md.
5. **Reads never wait on sync** (issues/ui-thread-waits-on-node.md): engine views finished, then osis and kit on views.
6. **A fault in peer data closes the node** where a local sync write meets it (issues/local-engine-calls-without-set-aside.md).
7. **Other open bugs**: issues/daemon-pair-join-unanswered.md (once, under load), issues/seq-cold-written-in-place.md, issues/told-grantee-storage.md, issues/keep-alive-never-sheds.md, issues/superseded-entries-at-blind-stores.md.
8. **Two nodes that cannot dial each other** never connect, and a link names no address (issues/p2p-own.md).
9. **Dogfood on main** (notes/dogfood.md: no channel runs).

## Tests
Beside the work above: the path in notes/test-design.md (Path): the history harness now, an area's tests replaced as it is rewritten, the keys design's tests deleted when the rethink's build starts, the sync `World` after it. Plant faults as an audit of a rewritten module. Ask of each gate check on tests what it has caught. Slow tests are fixed, never turned down; the gate is CPU-bound (issues/test-time.md).
- **Debug checks proportional to change**: the whole index check is not yet (issues/index-check-not-per-transaction.md).
- **Models earn their keep**: the fork TLA models go as their designs are built; crdt-model and roles-model stay.
- **Over-complex machinery**: the memo extension behind chain costs (issues/record-chain-depth-cost.md), the order gaps (issues/order-gaps.md).

## Waiting on Tess
Everything on keys, permissions, rosters and who sees what is in issues/keys-permissions-rethink.md. *Removed is never held* is paused with it (issues/removed-holds-what-never-held-lacks.md). The rest, most important first; each issue gives the choice and its cost.
1. **What may cost more with what is held** (issues/work-grows-past-change.md): removing someone (a list kept for good), changing keys (a box per holder). Allowed, or a goal to build to?
2. **How much others can make a node store** (notes/resource-limits-design.md, Questions for Tess): may a node refuse a busy writer past its fair share, though it then no longer has everything?
3. **Deleted entries leave a trace for good** (issues/zero-growth.md): accept the growth, remember writers instead, or let a long-gone node bring an old entry back? vision/perf.md (Zero growth) promises none and leaves the deeper cases open.
4. **When a fork ends for everyone** (issues/fork-ends-when-a-party-is-removed-everywhere.md): vision ends it once a party is removed on every side, but the removed party can then reopen it. Fine, or only when a party leaves by itself?
5. **A leaving node trusts one reader** to have its last writes (issues/leaving-node-trusts-one-reader.md): promise less?
6. **What ephemeral means** (issues/connection-lived-data.md, issues/ephemeral-signals.md). Parked by Tess.
7. **Writes an old build cannot read** (issues/parked-kept-for-good.md): pass them on only while their writer shows them, or longer?
8. **Fork state as data** on the node thing, in place of a call of its own (issues/fork-state-on-the-node-thing.md)?
9. **Reading while sync works** shows the state before the round (issues/ui-thread-waits-on-node.md). Fine?
10. **Vision edits**: issues/vision-inconsistencies.md.

Not before alpha: recovery (issues/recovery-design.md), three picked durations (issues/magic-number-review.md), waking phones (issues/push-wake-ups.md), schema templates (issues/schema-templates.md), the two privacy defaults (issues/privacy.md).

## Pending
- Branch `never-held-2` (wt23, a4f97c0de9, local; claimed, do not release) holds the paused build. Where it stands: issues/removed-holds-what-never-held-lacks.md.
- tools/policy.py reads untracked files, so a stale one in a reused worktree failed two gates. `tools/claim` should leave a worktree clean of them; tracked files only is no answer, since a new file must count.

## Later
Grants without history through holders (issues/history-less-grant.md); the leaks that block nothing (issues/keys-strict-model-leaks.md), each fixed where a practical way appears; slimmer things (notes/thing-cost.md, Open); what the model promises and the build lacks (issues/zero-growth.md, issues/addenda-gaps.md).

## Not to build
- A role or relation giving one thing standing to find another, and a request/accept exchange for first contact.
- Outsiders verifying a thing's keys or head without reading it.
- A list on a holder of what it holds roles on (grants belong to things).
- No grant list with the holder, no taken or accepted grant, no fire kept as proof; no reachability tied to admin structure; no "person" concept: accounts are not people.
- A weaker keys promise for removals from a holder; dropping addenda; dropping "No gain by a fork".
- A store keeping one side; a peer or a rotation stating its side to a store; a node following another node's or an account's choice of side.
- A grant waiting whole on the other side of a fork (keys would feed the walk; no fixpoint).
- A rank among admins, or any authority above them.
- A removal's list by counters or hash-chained tips.
