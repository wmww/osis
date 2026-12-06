# Admin rank
> Summary: Design (Tess's direction, modelled, not built): every admin grant carries a rank; an admin may touch only grants of holders it outranks, so no two admins can remove each other and admin disputes (forks) disappear. Verdict of the model, the rules (with what the model added), what follows, the deletion plan with what replaces each piece, the spec text for permissions §1-§2, the API and account shapes, open points. Replaces the forks proposal (issues/forks.md).

## Verdict
Rank works, with five walk rules the notes lacked. roles-model `paths::rank` (300,000 worlds with backdating, lists, holders and recovery commits; README, Rank) finds no failure: every node reads one roster from the commits alone (no trust set), no lowering's fate is a choice, a junior's backdated acts never survive a senior's lowering that did not list them, the abilities below work, and honest histories read as today's wherever rank did not act. Each of eight weakened rules fails a property. The trust set, sides, disputes and everything resting on them can go; nothing replaces them.

## Rules
- An admin grant carries a **rank**: an unsigned integer (u32), **0 the most senior**. A mint admin's record grant and a record's key are rank 0. Say **outranks**, **senior**, **junior**; never above/higher/lower for rank.
- A write may touch a grant (lower, remove, re-rank, set `until`) only if its author outranks that grant's holder, or is that holder (a holder may lower or remove its own grant, its rank included: only to a junior rank). A holder below admin has no rank: any admin touches it.
- A grant of admin gives any rank up to the granter's own. Default for a plain admin grant: the granter's rank + 10 (an admin you add, you can remove; Tess: user-facing, "put this new admin at 15" beats re-ranking).
- A commit's grant writes are judged against the state before it, so one commit may grant or re-rank another at its author's rank and lower its author: the way to put someone senior to yourself (a recovery key senior to the mint admin).
- Acting through a holder H, a party's rank on T is H's grant's rank on T (the path's last hop); a write is judged by its stated path's. A party's rank on T (what an app shows) is the most senior over its paths.

**Rank and the walk** (what the model needed; each fails a property without it, controls in its module doc):
1. **A re-rank junior is a lowering**: a write takes its hop down in rank as in role, and is judged with its list. Without it a junior re-ranked junior keeps its backdated acts at its old rank (`-rerank-free`).
2. **Reach**: an author reaches the values one rank junior to its own and below. A lowering puts in question only what the hop as restored gave within its author's reach: no list voids what its author could not have touched (`-no-reach`: a junior, by having a holder it administers leave, then lowering that holder, voids a senior's act through it).
3. **Restoring within reach**: an explicit write resets the hop as restored only where the restored value is within its author's reach; what it could not judge stays for a senior's lowering to judge (`-full-restore`: a junior's lowering, kept by reach from voiding the grant it holds by, then shields that grant from the senior's later removal).
4. **An applied verdict never lands on a holder that outranks its author** there (a later pass can raise the holder back, its self-removal dropped) (`-verdict-any`).
5. **An unapplied part needs the hop as restored**, not the least it could apply by (today's "least need" is admin, which a junior rank still meets) (`-least-need`). A self-removal needs the value it lowered.

Today's judged-once verdicts, drops, `keeps` and passes stay as they are (a void verdict standing for the walk or for its pass alone changes no property).

## What follows
- Removal power is a strict order at each point of the timeline, so no fight: a counter-removal by a junior is invalid whatever its timestamp. Every node computes one result; no sides.
- Backdating is handled by the lowering's list, as for writers today: a lowering names the commits resting on its hop that its author had received, and the lowered party's unlisted acts ordered before it within its author's reach are dropped. With rank only the senior's lowering is valid, so the list voids the junior's backdated acts and nothing voids the senior's.
- A holder that moved itself junior still acted as the senior it was at an earlier `ts`: a backdated act from then stands against those it then outranked (the model's properties exclude it; it is the holder's own choice to move junior while keeping its key).
- Equal ranks with nothing senior are permanent peers: an account either sets up a senior recovery holder or cannot remove its devices remotely (Tess: either may be right by context).
- Keys are unaffected: every admin holds admin secrets; every rotation boxes every current holder. A key's admin grant carries a rank like any grant.
- Taking the most senior rank's key takes the thing: keep it offline (recovery key). A thief holding a junior admin can make nothing senior to its own rank, which answers most of issues/recovery-design.md.

## The model
roles-model `paths::rank` (core/test/roles-model/src/paths/rank.rs): self-contained, grant writes only (no `until`, may-grant, keys or content). Properties: `order` (any arrival order reads alike; the reading has no other input), `dispute` (trusting a lowering as today's trust set does, its seeds limited to authors it outranked, never changes whether it applies), `undone`, `survived`, `kept` (a lowering's lowered party's later acts never undo it, never apply with a need it took, never undo what it listed), `honest` (honest histories read as today's where rank did not act). Hand worlds: one per ability and per rule above.

The abilities (hand worlds): 1. a senior lowers or removes a junior, and the junior's counter-removal is void at any `ts`; 2. a holder moves itself junior (never senior) and is then touchable by those now senior; 3. a grant gives a rank up to the granter's own, default + 10, and the granter removes the default-ranked admin but not an equal one; 4. one commit grants a recovery holder at the author's rank and moves the author junior, after which the holder removes the author and not the reverse; 5. rank through a holder is the last hop's, a party's rank the most senior over its paths.

## Deletion plan
Every piece below exists only for admin fights; with rank there are none. Delete, then build rank in the walk (Rank and the walk). Nothing replaces a deleted piece unless named.

| Piece | Replaced by |
|---|---|
| spec/permissions.md §5.1 Trust set (seeds, sides, held first, no order, choosing, what a node keeps of another side, the counter-removal told, disputes, reach-back) | Nothing: the walk is a function of the held commits. §5.1 gains the rank rules 1-5 above in steps 2-4 |
| spec/permissions.md §5 opening, spec/overview.md Determinism ("and its trust set") | "a function of the held commits" |
| spec/permissions.md §1 "Admins are equal and may remove each other" | the rank lines (spec text below) |
| spec/crypto.md §4 Foreign (foreign epochs, keysets held invalid by fight) and Forks of a fight; spec/commits.md, spec/wire.md, spec/crdt.md mentions of disputes or sides | Nothing; concurrent rotations by honest rotators stay (ordinary forks of key epochs) |
| notes/disputes.md (whole note: ground rules, coherence rule, detection, sides, scan bound, coming back after erasing, rotations and storage under a fork, testing, why no top authority, measured) | This note; its "Why no top authority" is answered by rank |
| issues/forks.md, issues/dispute-scan-cost.md, issues/dispute-writes-kept-uncharged.md, issues/held-first-only-at-disputes.md, issues/key-grant-disputes-unlisted.md | Deleted with the layer; recovery-design.md rewritten around a senior recovery holder |
| engine `sides.rs` (detection, default sides, choices, recorded sides, kept contested writes) and its calls in `apply`, `engine` | Nothing |
| osis-perm trust input: `Timeline::new(trust)`, `set_trust`, `trust`, `disputes`; `Paths::new/single(.., trust)`; walk `settle(trust, switched)`, `void_trusted`, `candidates` | The walk without trust, with rank (rules 1-5) |
| osis `disputes.rs`: `Dispute`, `DisputeId`, `Side`, `Osis::{disputes, on_dispute, choose_side}`; the lib doc's dispute paragraph; port codec entries | Nothing; `grant` and `Grant` carry rank (API below) |
| CLI dispute commands (cli/src/args.rs, cmd.rs, write.rs) and their tests | A rank argument on grant |
| Storage under a fork (designed, not built) and the coherence rule's items | Nothing |
| TLA: `rotation/ForkRot.tla`, `ForkDepth.tla`, `ForkCarry.tla` and their cfgs (FR_*, FD_fork*, FC_*, MC_fork*, H_fork, ON_side, X_hostile_beside), `sides/Sides.tla`; mentions in net and depcarry models | Nothing; rows go from the TLA READMEs |
| roles-model `paths`: trust in `judge`, `Sides`, `disputes`, `disputes_by`, `choose`, `countered`, `against`, `seeds`, `seeds_once`, the story's side recording and the side controls (`-no-own`, `-no-receipt`, `-unapplied`, `-choice-*`, `-key-own`, `-untold`, `-told-all`, `-all-candidates`, `-seeds-all`); held-model and osis-perm differentials reading them | `paths` judged without trust, rank added from `paths::rank`; the story's honest nodes need no sides |
| Tests: engine `it::disputes`, osis `it::sharing` and `it::port` dispute cases, osis-perm `paths::` dispute and trust differentials, sim dispute checks | Rank tests: the five abilities and rules 1-5 as engine and osis-perm tests, the differential against `paths::rank` |
| notes naming sides or trust (write-path §1 F1-F5, permissions "Admins are equals", mint-admins "nothing outranks the admins", terms (a key "outranks nothing"), accounts (pairing hands over no trust entries), reference-models, perm-paths, engine-validity, growth rows for recorded sides) | Restated for rank |

## Spec text (permissions §1-§2)
Replaces §1's "Admins are equal and may remove each other, the mint admin included, and a key holding admin among them":
- **Rank**: an admin grant carries a rank, an unsigned 32-bit integer, 0 the most senior; a grant below admin carries none. The record grant and the record's key are rank 0. A party **outranks** another on T where its rank there is the smaller.
- A write's **rank** on T is the rank of its stated path's last grant (the key hop where S acts as itself). A party's rank on T is the most senior over its paths.

§2 gains, under Grant writes:
- An explicit grant write on another holder's grant applies only where its rank outranks that grant's rank in the state before its commit (a grant below admin, or none, has none), and an admin value it writes carries its rank or a junior one. A self-removal lowers in rank only to a junior one.
- A commit's grant writes are judged against the state before the commit.
- A lowering carries a frontier where it takes the grant down in role or in rank; a writer knows only its own view, so every explicit write on another holder's grant carries one.

§5.1 gains rules 1-5 (Rank and the walk) in its terms: takes h down (rank as a component, junior below senior), a part's need (admin at the most junior rank still allowing it on the path's last grant; a self-removal, the value it lowered; an unapplied part, the hop as restored), reach in steps 3 and the grant as restored, and the applied verdict's holder check in step 2.

## API
Proposed (not in the code):
- `GrantOpts` gains **rank** (an optional u32): an admin grant's rank; none the granter's rank + 10; `Invalid` on a grant below admin. `Grant` gains **rank** (set for admin).
- Re-rank: `grant` again with the new rank (a grant write puts the whole grant). One's own rank only junior.
- **rank on** a target beside `role_on`: this node's rank there, the most senior over its paths.
- An **outranked** error where the holder is not outranked, or the rank is senior to the author's own.
- Gone: `disputes`, `on_dispute`, `choose_side`, `Dispute`, `DisputeId`, `Side`.

## Accounts (osis-account)
- **Peer devices** (no recovery holder): the first node mints A (rank 0) and pairs each new node at its own rank. No device removes another; a device leaves by itself. Fits a user who keeps every device.
- **Senior recovery holder**: `Account::make` also makes a recovery key, kept offline, and in one commit grants it rank 0 and moves the first node to 10; paired nodes come in at 10. The recovery key removes any device; devices never remove each other or the key.
- `Account::remove_node` succeeds only from a senior holder; with peer devices it is refused (outranked), and the app says so.

## Build state (branch `binnacle-rank-build`, on hold)
Stopped by Tess's call: rank alone does not solve one authority equivocating about its own past (two backdated handovers by one key), so whether the dispute layer goes is open. Nothing here is on main.
- Built: the spec (permissions §1, §2, §5.1 rank rules, trust set out; grant `rank` field in schema/core.osis and data-model §9; wire `rank` in grants/grant/role on, error 17 outranked, dispute rows out; certificate "rank" renamed wrap epoch in crypto §5). osis-perm, roles-model `paths`, held-model with trust out (perm/model differential agrees: the `_plain` properties pass); the stolen-node story deleted with its tests. Engine: sides.rs, trust store, `DisputeDetected` out; compiles with its tests, suite not run.
- Parked, not pushed into the branch: osis-perm's walk with rank (rules 1-5, `Pow` levels, pre-commit judging, `keeps` reading kept values) on local branch `rank-build-walk` in worktree wt2 (commit 856abd16a9; also pushed as `binnacle-rank-build-walk`). It needs rank in roles-model `paths` before the differential means anything.
- Left: osis (`disputes.rs`, port codec rows, watch filter 8) and CLI dispute commands out, `rank` on `GrantOpts`/`Grant`, re-rank, `rank on`, outranked error; rank in roles-model `paths` and the walk; osis-account shapes; spec/crypto.md §4 Foreign (kept: invalid keysets also arise from ordinary lowerings, unclear it is fight-only); TLA fork models; notes (disputes.md, forks.md, the dispute issues, reference-models, roles-model README still describe sides and the story); code names `cert_ranks`/`Rank::Never` for the wrap epoch; a rank-era replacement for the story's honest-history coverage.
- Didn't work as planned: none of the five rules failed when coded in the walk, but untested; the story could not be kept (its properties are about sides), so content/addenda coverage in realistic histories dropped to tiny and purge worlds.

## Open
- Which account shape is the default (Tess).
- `until` and may-grant with rank are not modelled: a timed admin grant carries a rank like any; a may-grant grant gives no admin, so no rank.
- The build: the walk in osis-perm and the engine, the API, osis-account and the app.
