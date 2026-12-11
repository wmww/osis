# Readers learn rosters the promise keeps from them
> Summary: Broken at the root: Who sees the roster (spec/permissions.md, Properties): readers learn who holds roles on a thing, and nothing of rosters that give no role on it. Today a writer can show its readers rosters of other things, a removed holder opens later grant writes, a unit's readers learn its chains' holders, and copies holding more than a unit's excerpt stay readable. Each is filed low or as a "strict model violation" while the promise stays as written. Users: sharing one thing can tell its readers who holds what elsewhere, and leaving a thing does not stop learning who joins it. The umbrella of the faces below.
> Priority: normal
> Tags: tess-call, security, perm, crypto, sync, spec

spec/sync-judgement.md Evidence is not judged lists the first face as something a writer can do, beside the promise unchanged. A rule that states a limit of a promise is a broken promise until Tess accepts the weaker one (notes/agents/coordinator.md, Limits written as rules).

## Root cause (as far as known)
What role data reaches a reader is decided by what a body names and how a commit is wrapped, not by what the reader's own role on a thing allows. Evidence of a commit takes every write on its stated path's grants, whatever their order or validity (spec/validity.md §3 Evidence of a commit); a certificate blob is whose certificate epoch its givers' evidence sets (spec/crypto.md §4); a commit giving an epoch wraps its role parts under the epoch it supersedes, so recipients holding only that one find their box; a unit's excerpts name its chains' holders so its readers can follow them. Each choice serves judging or delivery; none was made against this promise.

## Faces
- **A writer shows its readers a roster giving no role**, by stating a path through grants it holds no role by (issues/cert-epoch-walks-per-change.md, Leak to a sync-only holder's readers; rule: spec/sync-judgement.md Evidence is not judged).
- **A removed holder opens later grant writes** on its remover's path, through the certificate epoch (issues/cert-epoch-walks-per-change.md, Leak to a removed holder).
- **A departed party reads later role parts** (Removed party reads later role parts, below).
- **A unit's readers learn the holders on its chains**: a reader of a unit whose chain to X runs through sync hops learns the holders on that chain from X's sync-only excerpt, never X's other grants. Either the promise allows its own chain's holders, or the chain needs another way to be found (notes/stubs.md, Rejected: testing the claim keys of every holder whose keys the node holds).
- **Holders of an old epoch open later role commits** (readable excerpts, spec/sync-judgement.md §1; notes/convergence-design.md Routes, Q4; `Engine::readable_excerpt`, kept apart so it can change): a role commit on a thing whose body lies under an epoch its certificate epoch does not reach goes also as a certificate copy at that epoch (the wrap epoch of the oldest commit giving epochs whose evidence holds it), so every holder of that epoch, departed ones included, learns whom it changes and its frontier's commit IDs.
- **A copy holding more than S's excerpt stays**, readable to S's later readers (issues/account-evidence-per-unit.md, Copies holding more than S's excerpt).
- **A sharing point's peers keep learning a roster it left**: an open of P covers X in the stub class once a grant ever gave a thing P covers sync or above on X, whatever followed, so the lowering reaches a reader behind on it (spec/sync-opens.md §4 Covers); P's peers naming X are served X's later role entries too, and a Found of X answered by that coverage names its record chain (§4 Wanted). The holders judged grow with X's grant history, never shrinking (`stub_covering_now`). Narrower: serve each role entry of X only where P covered X just before it (per entry, as superseding entries are judged); not small: serving would judge P's coverage of X as of each entry, through holders, and a node keeping X in a blind store cannot.

## Not a problem
- Readers learning a thing's holders, directly or through other things, and the path of each change to it: the promise allows it. Hiding readers from each other is a separate option (issues/readers-see-readers.md).
- Content and secrets: no face exposes content or a box's secret, only who holds what.
- Storage the same evidence rule lets a writer grow, and its walk cost: issues/work-grows-past-change.md and the bounded input promise.
- What a node keeping data in a blind store learns: issues/blind-store-learns-past-promise.md, another promise.

## What deciding needs
- Tess: hold the promise as written, or weaken it, and to what (for the departed party she called it a violation not to act on before shipping, fixed only if a way with no added complexity or trade-off comes up). Each face is then a bug, or a case the weaker promise names.
- If held: for each face, whether evidence, certificate epochs, wraps and excerpts can carry only what the reader's role allows while still letting every node judge and deliver; the issues name what each would touch.

## Removed party reads later role parts
Role parts of commits giving epoch e (spec/crypto.md §4, Who wraps under what, the exception) are wrapped under the epoch e supersedes, whose roles secret a party X removed at e still holds, until the rotation to e reaches the peers X uses. Smallest: X removed from S at the rotation minting e; Y grants Z read on S; X opens the grant's role parts (Z's name, the box keys; never a box or content). In practice a lag: any rotation moves a peer's head as it takes the rotation commit, and a peer at e serves X's older credential only that epoch's superseding entries (spec/sync-opens.md §6), so it shows only through a peer whose head is behind e, or a grant made before the rotation spreads.

The wrap exists because a recipient may hold only an older epoch. A recipient lacking e learns e only from its box, inside `secrets.0` inside the role section inside the blob the wrap keys, so the wrap and that section must open with something every such recipient holds and X does not: only their own KEM key. Candidates studied:
- Plain rule plus sealed delivery: every rotation becomes one sealed delivery per holder, and core delivers nothing to a holder outside the thing (notes/keys-holders.md).
- Role parts under the new epoch, boxes outside (`secrets.0` under the superseded roles secret, `roles.0` and `keys.0` under the new one): hides who was granted and the keysets, not the box keys; a shrink, and a section class every reader and copy path must know.
- Per-holder KEM wrap of the blob key outside the blob: by holder tid it shows X who was boxed; anonymous, it needs trial decapsulation by every recipient (O(holders²) per rotation).

Any design where a recipient lacking e finds its box without X learning it was boxed needs anonymous per-holder delivery and trial decryption: judged too costly now.

## Question for Tess
The privacy promises, one question for this issue, issues/blind-store-learns-past-promise.md, issues/readers-see-readers.md, issues/per-thing-headers.md and issues/privacy.md. Today a thing's readers can learn who holds roles on other things, and a node keeping data in a blind store learns which kept things carry which, every member's device list and churn, and what else a role commit wrote. For alpha: (1) hold both promises as written, each leak a bug, at a cost (per-thing headers, more storage at stores, no cheap fix yet for a removed party seeing later role changes); (2) state weaker promises naming what leaks; or (3) hold the blind-store promise and weaken the roster one?
Then, once that is answered: a per-thing hide-readers setting (readers stop seeing each other, and stop serving and granting each other), yes or no; and whether the two privacy defaults built the reversible way (issues/privacy.md) stay.
