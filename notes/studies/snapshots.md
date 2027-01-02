# What a snapshot speaks for
> Summary: Study: what a snapshot is for, why it is content like any other and trusted for values alone (Design 1, to be built), what that loses, and the two other designs: one that says when its writer received what it carries, and one that carries its writer's own writes alone.

The design: issues/design-pass.md, Snapshots. To do: issues/snapshots-as-plain-content.md. What is left open: issues/covered-drop-final.md and issues/false-copies-loop-covers.md.

**Run** = played in the engine's history tests, not landed. **Read** = from the spec or code. **Argued** or **guess** = neither. Nothing here was modelled.

## What it takes the place of
**A snapshot puts its writer's word in place of what made each write count by itself: its author's signature, when it was received, and its own fate under a revoke.** Of a write it carries, a node that lacks the original can check none of these.

| | smallest story | lost |
|---|---|---|
| late write | Alice revokes Bob. Bob writes to Carol, who has not heard. Carol compacts: the write counts at every node for good. Without the snapshot it falls (run) | when it was received |
| altered copy | Carol's snapshot holds Bob's write with another text. Who lacks Bob's commit reads hers, and others too where hers sorts higher (run: engine `a_writers_false_copy_counts_until_its_writer_falls`) | the signature |
| issues/covered-drop-final.md | Carol, revoked and not knowing, compacts Erin's honest write. The others drop it under her snapshot, then hear of the revoke: the snapshot falls, and nobody has the write (read; the issue has a seed) | its own fate |

**The first two are no faults**: whoever may write may change a value, and a snapshot is trusted for the value. Nobody may take from it who wrote a thing, or when. Bob can force the first: he marks his late write purge on replace and writes again, and Carol's node then has to write a snapshot in the same transaction (run).

**Another cause**: issues/strip-behind-a-gap.md. A node lacking a part asks a snapshot's tables whether it is covered, and these tell by counters what the snapshot's *writer* had applied, not what the snapshot stands in for. No design below touches it.

## What a snapshot is for
- New nodes read the state without every commit ever made; storage does not grow with rewrites.
- An actor granted without history reads the state and no earlier commit (spec/keys.md §11).
- Replaced content marked purge on replace goes at once, by any writer, its author gone or not.

Each needs a snapshot to carry what *others* wrote. None needs it to count by another rule than content does. Two rules of today serve none of them: the **own cover** (spec/validity.md §1.7, §2.4), made before anybody could vouch, and **Copies** (§2.4), by which a list naming a snapshot names the commits it carries.

## Design 1: a snapshot is content like any other
It counts by its author's role, a list or a vouch, and by nothing else. The own cover and Copies go.

- **Goes**: both rules, the header's flag (spec/wire.md §4, field 12), the exception in spec/history.md §5, the clause in spec/validity.md §5.3. In code `receipt::own_cover`, `carried_only`, `others_own_cover`, `snapshot::carried` and `carriers`, and in osis-perm the index of which snapshot carries what, with the verdict `Copied`. A revoke writes no snapshots.
- **Storage**: less. At most more IDs in vouches, 32 B each, for bodies not forgotten yet that no list names.
- **Checked**: with no own cover written or counted, and lists naming no copies, every default test of osis-perm and osis-engine passes (run). That also says that no test shows what either is for.
- **Fails**: Bob's old text lives only in Carol's snapshot. Alice revokes Bob. Dave, who has Alice's revoke but not yet the snapshot, revokes Carol and Alice, naming Alice's revoke. No other writer had the snapshot in time. Bob's text is lost; the own cover keeps it today where somebody holds one. It takes a node that synced a thing in part, and is the ordinary rule: what nobody still in had falls.
- **Also better**: an own cover is of its writer's whole state, so each revoke now speaks anew for whatever late writes came to the revoker in somebody's snapshot (read).
- **Beside new keys**: a snapshot by an actor whose keys were replaced, and that nobody has spoken for, hides everybody's writes in it, where their own commits were dropped. An app may then write a default over what looks empty (argued). So a node that had the snapshot before goes on reading it, and a writer folds nothing late into a new one (issues/design-pass.md, Snapshot guard).
- **To show first**, in a model that plants both rules as controls: nodes that heard everything read alike with both gone, for forks, false copies, and settings (`retention^.0`, where a cut setting could move history); and a write is lost only where no writer still in had it, or a snapshot with it, in time.

**The loss under a cut snapshot** can wait: a node keeps its own last snapshot while it holds a live write of its own, as it keeps its own bodies. Today that stops at snapshots (read: `own_kept_under`), so an honest author's text can go even from its own node.

## Not taken
**Design 2: a snapshot says when its writer received what it carries.** A revoke then takes a carried write as it takes a commit. It mends late writes, on the writer's word, and neither false copies nor the loss under a cut snapshot. It needs a time and an author for each commit that still has a write in the snapshot (perhaps a third more on its entry: guess), and snapshots judged again, write by write, at each revoke. Bob can still blank an aspect: all who had the old value took in his late write and dropped it before the revoke came.

**Design 3: a snapshot carries its own author's writes alone.** Each write is then always judged by its author's own signature. It breaks promises of vision/:
- Bob writes two keys of one map in one commit marked purge on replace, and never comes back. Carol replaces one. Nobody may take it out of Bob's signed delta, so it stays at every node. Anybody forces that by going away.
- An actor is granted without history. Bob is away, and his body from before the grant also holds what was replaced since. The newcomer gets the past, or lacks Bob's live text.

**Also tried**
- **Carol replaces her snapshot once she hears of the revoke.** Dave compacted it meanwhile, and cannot tell whether Carol had the write in time.
- **Compact only what another writer has too.** With nobody else up, storage grows with every rewrite, and the forced snapshot may not wait.
- **A revoke names which carried writes stand.** It could name them by stamp alone, as their commits are forgotten, and Bob can sign another text under an old stamp.
