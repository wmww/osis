# Nodes stay diverged while another node holds the data
> Summary: Broken at the root: Convergence (spec/overview.md). Several paths leave a node lacking data another node still holds, with nothing that makes it fetch it again, so the two read differently for good: a drop made on a judgement that later changes, a node never given the secret or route it needs, a refused entry never offered again, and a dozen unbuilt sync rules. Users see a device or member that never catches up, though the data exists. A drop where no copy is left, gone at every node alike, is fine. The umbrella of the faces below.
> Priority: normal
> Tags: sync, engine, spec

The promise: nodes that exchange what they hold come to read alike, at the latest once a writer of that data has synced with them. Its allowed loss: a delta dropped and later valid again "is fetched from any holder; with none it stays gone, at every node alike" (spec/history.md §10 Invalid deltas). So the worry is never that data is gone, only that it is gone at some nodes while others still hold it.

## Root cause and design
A node fetches what it counts missing now. The keep and drop rules decide on today's judgement (a verdict, a cover, the secrets held, a stamp), several changes to those inputs raise no want for what they turn wanted again, a stream passes for good any entry declined on arrival, and some cases give the node no route to the secret or entry it needs. Proposal: notes/convergence-design.md (every refusal a standing verdict re-judged as its inputs move, against rows of every entry a source shows; an incarnation rule; a routes rule), with each face below classified there and model core/test/tla/converge.

## Faces: missing while a copy exists (the problem)
- **A grant write let go, later valid**: no void lowering or late grant brings it back (issues/role-commit-let-go-needed.md, A grant write that later gives).
- **A keyset carrying a dropped lowering**: never counts as arrived, so a removed party stays sealed to; the harm stays even once no copy is left (issues/role-commit-let-go-needed.md, A keyset carrying a dropped lowering).
- **A late purge of a replacer**: the node that dropped A under a cover never counts it missing while a node given the purge first holds and reads it (issues/covered-drop-final.md, tess-call on which reading is right).
- **A cover written before its commit**: arrival order decides whether a part is stripped; whether a copy stays elsewhere is unchecked (issues/covered-drop-final.md).
- **A restore from backup with no cursor**: the acknowledged statement it lost is never sent again (issues/restore-without-cursor-never-relists.md).
- **A sync grantee told by a locator**: never reaches the thing (issues/told-sync-grantee-never-reaches.md).
- **A stamp fixed while its refused entry is in hand**: never taken (issues/restamp-in-hand-not-taken.md).
- **A thing moving from read to kept unread**: its own role commits are logged under neither unit (issues/kept-unit-not-its-own.md).
- **An ended holder never served what ends it**: a link race's loser keeps its grant by its view (issues/ended-holder-untold.md).
- **Differential classes**: a caught-up reader lacking a must-hold body; store entries under a thing not held; a storm past the delivery cap; a paired node with no role on its account (issues/differential-classes.md, undiagnosed).
- **Unbuilt rules**: stale copies not reopened on new secrets of a thing, freed links, pieces left under an old unit, a source dropping S and keeping it again, two stamps on one entry, wraps, ephemeral refused for the cap, fill order (issues/sync-unbuilt.md, Convergence).

## Faces: gone everywhere alike (fine)
- **Writes gone under a cover that turned invalid**: no valid body is left at any node; only the differential's missing excuse remains, a test gap (issues/covered-drop-final.md, Writes gone alike under a cover that turned invalid).

## Not a problem
- Data gone at every node alike, whatever judgement dropped it and whether that judgement later reverses.
- Waits the promise allows: a left-out holder converges once a writer of the thing and one of its nodes sync (issues/left-out-holder-waits-for-a-writer.md); its lack of a bound is issues/waits-on-a-designated-node.md.
- Reads that differ by arrival order and then settle alike (determinism, not convergence).

## What deciding needs
- Tess: the questions in notes/convergence-design.md (Questions for Tess): the late purge of a replacer (also issues/covered-drop-final.md), a setting putting history back, rows charged to sources.
- Diagnosis of the undiagnosed differential classes against the proposal.
