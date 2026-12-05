# Nodes stay diverged while another node holds the data
> Summary: Broken at the root: Convergence (spec/overview.md). Several paths leave a node lacking data another node still holds, with nothing that makes it fetch it again, so the two read differently for good: a drop made on a judgement that later changes, a node never given the secret or route it needs, a refused entry never offered again, and a dozen unbuilt sync rules. Users see a device or member that never catches up, though the data exists. A drop where no copy is left, gone at every node alike, is fine. The umbrella of the faces below.
> Priority: normal
> Tags: tess-call, sync, engine, spec

The promise: nodes that exchange what they hold come to read alike, at the latest once a writer of that data has synced with them. Its allowed loss: a delta dropped and later valid again "is fetched from any holder; with none it stays gone, at every node alike" (spec/permissions.md §6 Invalid deltas). So the worry is never that data is gone, only that it is gone at some nodes while others still hold it.

## Root cause (as far as known)
A node fetches what it counts missing now. The keep and drop rules decide on today's judgement (a verdict, a cover, the secrets held, a stamp), and several changes to those inputs raise no want for what they turn wanted again; other cases give the node no route at all to the secret or entry it needs. Whether the faces share one structural cause, or only this shape, is not known; several are undiagnosed.

## Faces: missing while a copy exists (the problem)
- **A grant write let go, later valid**: no void lowering or late grant brings it back (issues/role-commit-let-go-needed.md, A grant write that later gives).
- **A keyset carrying a dropped lowering**: never counts as arrived, so a removed party stays sealed to; the harm stays even once no copy is left (issues/role-commit-let-go-needed.md, A keyset carrying a dropped lowering).
- **A late purge of a replacer**: the node that dropped A under a cover never counts it missing while a node given the purge first holds and reads it (issues/covered-drop-final.md, tess-call on which reading is right).
- **A cover written before its commit**: arrival order decides whether a part is stripped; whether a copy stays elsewhere is unchecked (issues/covered-drop-final.md).
- **A sync grantee told by a locator**: never reaches the thing (issues/told-sync-grantee-never-reaches.md).
- **The second of two grantees**: ends without its keys (issues/second-grantee-loses-keys.md, unreproduced).
- **A stamp fixed while its refused entry is in hand**: never taken (issues/restamp-in-hand-not-taken.md).
- **Carriage left open by the dependent-things build** (notes/dependence-proposal.md Build order): a store apart from a reader while the head moved never reopens (issues/store-apart-never-reopened.md); a reader stops its kept unit at a head move (issues/kept-unit-at-reader-dropped-at-head-move.md); a unit stops at once when a thing's class moves (issues/units-stop-at-once.md); a locator's target dropped before it is reached (issues/locator-target-dropped-before-reached.md).
- **Differential classes**: a thing kept unread behind its readers' head; a caught-up reader lacking a must-hold body; a stub the model does not follow (issues/differential-classes.md, undiagnosed).
- **Unbuilt rules**: stale copies not reopened on new secrets of a thing, freed links, pieces left under an old unit, a source dropping S and keeping it again, two stamps on one entry, wraps, ephemeral refused for the cap, fill order (issues/sync-unbuilt.md, Convergence).

## Faces: gone everywhere alike (fine)
- **Writes gone under a cover that turned invalid**: no valid body is left at any node; only the differential's missing excuse remains, a test gap (issues/covered-drop-final.md, Writes gone alike under a cover that turned invalid).

## Not a problem
- Data gone at every node alike, whatever judgement dropped it and whether that judgement later reverses.
- Waits the promise allows: a left-out holder converges once a writer of the thing and one of its nodes sync (issues/left-out-holder-waits-for-a-writer.md); its lack of a bound is issues/waits-on-a-designated-node.md.
- Reads that differ by arrival order and then settle alike (determinism, not convergence).

## What deciding needs
- Tess: the late purge of a replacer (issues/covered-drop-final.md, the question for Tess).
- For each input the keep and drop rules read, whether a change to it that turns a dropped or never-taken entry wanted again is a rule-level event, and what a hostile writer could then make honest nodes keep or fetch (the reason role commits giving nothing are let go at all).
- Diagnosis of the undiagnosed faces, to learn whether they share the cause.
