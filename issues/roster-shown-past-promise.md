# Readers learn rosters the promise keeps from them
> Summary: Broken at the root: Who sees the roster (spec/permissions.md, Properties): readers learn who holds roles on a thing, and nothing of rosters that give no role on it. Today a writer can show its readers rosters of other things, a removed holder opens later grant writes, a unit's readers learn its chains' holders, and copies holding more than a unit's cut stay readable. Each is filed low or as a "strict model violation" while the promise stays as written. Users: sharing one thing can tell its readers who holds what elsewhere, and leaving a thing does not stop learning who joins it. The umbrella of the faces below.
> Priority: normal
> Tags: tess-call, security, perm, crypto, sync, spec

spec/sync-hostile.md §2 lists the first face as something a writer can do, beside the promise unchanged. A rule that states a limit of a promise is a broken promise until Tess accepts the weaker one (notes/agents/coordinator.md, Limits written as rules).

## Root cause (as far as known)
What role data reaches a reader is decided by what a body names and how a commit is wrapped, not by what the reader's own role on a thing allows. Evidence of a commit takes every write on its stated path's grants, whatever their order or validity (spec/permissions.md §4 Evidence of a commit); a certificate blob is whose certificate epoch its givers' evidence sets (spec/crypto.md §5); a commit giving an epoch wraps its role parts under the epoch it supersedes, so recipients holding only that one find their box; a unit's cuts name its chains' holders so its readers can follow them. Each choice serves judging or delivery; none was made against this promise.

## Faces
- **A writer shows its readers a roster giving no role**, by stating a path through grants it holds no role by (issues/cert-epoch-walks-per-change.md, Leak to a sync-only holder's readers; rule: spec/sync-hostile.md §2).
- **A removed holder opens later grant writes** on its remover's path, through the certificate epoch (issues/cert-epoch-walks-per-change.md, Leak to a removed holder).
- **A departed party reads later role parts** through the wrap under the superseded epoch (issues/removed-node-reads-later-grants.md; Tess: a violation, not to act on before shipping, the promise unchanged).
- **A unit's readers learn the holders on its chains** from a sync-only cut (issues/unit-readers-learn-chain-holders.md).
- **A copy holding more than S's cut stays**, readable to S's later readers (issues/account-evidence-per-unit.md, Copies holding more than S's cut).
- **A sharing point's peers keep learning a roster it left**: an open of P covers X in the stub class once a grant ever gave a thing P covers sync or above on X, whatever followed, so the lowering reaches a reader behind on it (spec/sync-opens.md §4 Covers); P's peers naming X are served X's later role entries too, and a Found of X answered by that coverage names its record chain (§4 Wanted). The holders judged grow with X's grant history, never shrinking (`stub_covering_now`). Narrower: serve each role entry of X only where P covered X just before it (per entry, as ending entries are judged); not small: serving would judge P's coverage of X as of each entry, through holders, and a node keeping X unread cannot.

## Not a problem
- Readers learning a thing's holders, directly or through other things, and the path of each change to it: the promise allows it. Hiding readers from each other is a separate option (issues/readers-see-readers.md).
- Content and secrets: no face exposes content or a box's secret, only who holds what.
- Storage the same evidence rule lets a writer grow, and its walk cost: issues/work-grows-past-change.md and the bounded input promise.
- What a node keeping data unread learns: issues/keeper-learns-past-promise.md, another promise.

## What deciding needs
- Tess: hold the promise as written, or weaken it, and to what. Each face is then a bug, or a case the weaker promise names.
- If held: for each face, whether evidence, certificate epochs, wraps and cuts can carry only what the reader's role allows while still letting every node judge and deliver; the issues name what each would touch.
