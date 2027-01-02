# What a snapshot speaks for
> Summary: Study, not a design: whether the snapshot issues have one cause, what a snapshot is for, and three designs: a snapshot as content like any other, one that says when its writer received what it carries, and none that carries another's write. Recommended: the first now, the second for late writes later.

**Run** = played in the engine's history tests, not landed. **Read** = from the spec or code. **Argued** or **guess** = neither. Nothing here was modelled.

**What came of it** (issues/design-pass.md, Snapshots): Design 1. A snapshot is trusted for values and nothing else, and whoever may write may change a value. So the first two rows below are no faults, and Design 2 is not wanted. What is left: issues/covered-drop-final.md and issues/false-copies-loop-covers.md.

## One cause, and a smaller one
**A snapshot puts its writer's word in place of what made each write count by itself: its author's signature, when it was received, and its own fate under a revoke.** Of a write it carries, a node that lacks the original can check none of these. Three issues are this, one for each thing lost:

| issue | smallest story | lost |
|---|---|---|
| late write | Alice revokes Bob. Bob writes to Carol, who has not heard. Carol compacts: the write counts at every node for good. Without the snapshot it falls (run) | when it was received |
| altered copy | Carol's snapshot holds Bob's write with another text. Who lacks Bob's commit reads hers, and others too where hers sorts higher (run: engine `a_writers_false_copy_counts_until_its_writer_falls`) | the signature |
| issues/covered-drop-final.md | Carol, revoked and not knowing, compacts Erin's honest write. The others drop it under her snapshot, then hear of the revoke: the snapshot falls, and nobody has the write (read; the issue has a seed) | its own fate |

**The first needs no luck.** Bob marks his late write purge on replace and writes again. Carol's node then MUST write a snapshot in the same transaction (spec/history.md §4, A writer covers it), and the second write counts for good (run). He need not date anything back.

**Another cause**: issues/strip-behind-a-gap.md, and one case that stood in issues/covered-drop-final.md. A node lacking a part asks a snapshot's tables whether it is covered, and these tell by counters what the snapshot's *writer* had applied, not what the snapshot stands in for. No design below touches it.

**No fault of reads**: a list naming a snapshot the node does not hold. The commits are cut, but what they wrote reads through the snapshot, or through what covers it, once the node has synced. It goes with the rule that made it (Design 1).

## What a snapshot is for
- New nodes read the state without every commit ever made; storage does not grow with rewrites.
- An actor granted without history reads the state and no earlier commit (spec/keys.md §11).
- Replaced content marked purge on replace goes at once, by any writer, its author gone or not.

Each needs a snapshot to carry what *others* wrote. None needs it to count by another rule than content does. Two rules of today serve none of them:
- **The own cover** (spec/validity.md §1.7, §2.4). It was made before anybody could vouch. Now a writer still in who had a snapshot in time vouches for it, as for a text.
- **Copies** (§2.4): a list naming a snapshot names the commits it carries. Where the snapshot counts, its copies read already.

## Design 1: a snapshot is content like any other
It counts by its author's role, a list or a vouch, and by nothing else. The own cover and Copies go.

- **Goes**: both rules, the header's flag (spec/wire.md §4, field 12), the exception in spec/history.md §5, the clause in spec/validity.md §5.3. In code `receipt::own_cover`, `carried_only`, `others_own_cover`, `snapshot::carried` and `carriers`, and in osis-perm the index of which snapshot carries what, with the verdict `Copied`. A revoke writes no snapshots.
- **Users notice** nothing, but for the case below.
- **Storage**: less. At most more IDs in vouches, 32 B each, for bodies not forgotten yet that no list names.
- **Checked**: with no own cover written or counted, and lists naming no copies, every default test of osis-perm and osis-engine passes (run). That also says that no test shows what either is for.
- **Fails**: Bob's old text lives only in Carol's snapshot. Alice revokes Bob. Dave, who has Alice's revoke but not yet the snapshot, revokes Carol and Alice, naming Alice's revoke. No other writer had the snapshot in time. Bob's text is lost; the own cover keeps it today where somebody holds one. So it takes a node that synced a thing in part, and is the ordinary rule: what nobody still in had falls. A hostile party can only keep nodes apart (argued).
- **Also better**: an own cover is of its writer's whole state, so each revoke now speaks anew for whatever late writes came to the revoker in somebody's snapshot (read).
- It mends none of the three issues.

## Design 2: a snapshot says when its writer received what it carries
Beside each commit it carries writes of, a snapshot states when its writer received it, or the earlier time that a snapshot it took the write from states. A revoke takes a carried write as it takes a commit: unless received by the revoke's time. So a snapshot is a bundle of vouches, each on its writer's word.

- **Mends** late writes, forced ones too. A writer still in who lies gains nothing over writing the text itself; a snapshot made up after its writer's revoke falls whole (argued).
- **Does not mend** false copies or the loss under a cut snapshot.
- **Comes in**: a time per entry of `Commits`, and the author of each, which `Facts` gives only for some. Snapshots are judged again, write by write, at each revoke of an author in them, and cut writes stripped as expired ones are. What a strip uncovers is fetched again, as today.
- **Storage**: a few bytes per commit that still has a write in the snapshot, perhaps a third more on its entry (guess). Text made of very many small commits feels it. Rounding the times would drop honest writes.
- **Fails**: all nodes with `old` took in Bob's late write and dropped `old` before the revoke came. Then the aspect reads empty. Bob can force it by reaching them first. That is so without snapshots too (notes/studies/revoke-reach.md, 3), and this study promises nothing there.

## Design 3: nobody speaks for another's write
A snapshot carries its own author's writes alone. Another's body drops once all its writes are dead.

- **Mends** all three: each write is always judged by its author's own signature. The own cover, Copies, `Facts` and the payload rule go.
- **Fails, first**: Bob writes two keys of one map, `k` and `d`, in one commit marked purge on replace, and never comes back. Carol replaces `k`. Nobody may take `k` out of Bob's signed delta, so it stays at every node. Anybody forces that by going away.
- **Fails, second**: an actor granted without history. Bob is away, and his body from before the grant also holds what was replaced since. The newcomer gets the past or lacks Bob's live text.
- **Storage** is bounded, as each author compacts its own, but a text by a thousand authors holds a thousand signatures of 3.3 KB.
- Letting others carry writes in those two cases alone brings the three issues back there, beside a second mechanism.

Not taken: both failures are promises of vision/.

## Also tried
- **Carol replaces her snapshot once she hears of the revoke.** Dave compacted it meanwhile. He cannot tell whether Carol had the write in time, so his snapshot keeps it.
- **Compact only what another writer has too.** With nobody else up, storage grows with every rewrite, and the forced snapshot may not wait.
- **A revoke names which carried writes stand.** It could name them by stamp alone, as their commits are forgotten, and Bob can sign another text under an old stamp.

## Recommended
1. **Design 1 with the next rebuild of osis-perm**: it is smaller than today, changes the header, and spares that rebuild two rules: issues/snapshots-as-plain-content.md. To show first, in a model that plants both rules as controls: nodes that heard everything read alike with both gone, for forks, false copies, and settings (`retention^.0`, where a cut setting could move history); and a write is lost only where no writer still in had it, or a snapshot with it, in time.
2. **The loss under a cut snapshot**: a node keeps its own last snapshot while it holds a live write of its own, as it keeps its own bodies. Today that stops at snapshots (read: `own_kept_under`), so an honest author's text can go even from its own node. In issues/covered-drop-final.md; can wait.
3. **Design 2 for late writes, later**, unless Tess answers below that they may count. It adds to the rules, and is the only way found that gives up no promise. To show: what a hostile writer gains by a false time or author, and that nodes that took a write from several snapshots read alike.
4. **False copies** stay as their issue says: revoking the writer heals the thing where the original is still held.

## What hangs on the vouch design
Any design that hides all content by an actor's replaced keys until a vouch for it is held also **hides everybody's writes inside a snapshot by that actor.** F compacted a page that ten people wrote, and the others dropped their bodies. F's keys are replaced. Until the vouch comes the page lacks all ten, though nine have nothing to do with F, and an app may write a default over what looks empty (argued from spec/validity.md §2.4, §4: what is hidden gives and covers nothing). notes/studies/whose-commit.md is such a design (What stays wrong, Texts). Design 3 alone avoids it.
- Design 1 stands whichever way that goes.
- A vouch for a whole path key keeps every snapshot signed with it at 32 B, and makes the gap short, not gone.
- Design 2 needs each carried write to say by which path key it was signed: else a write by a replaced key, carried, counts as the late one does now.

## For Tess
Bob is revoked while Carol is offline. He reaches her first, and she takes in what he wrote. When she hears of the revoke, should that go?
- **Yes** is the rule now. Snapshots break it, and mending that costs some storage on everything many people write, and more rules (Design 2).
- **No** makes a revoke bind each person from when they hear of it. It is simpler, and snapshots and vouches could go by one rule. But whoever is revoked can go on writing through anybody who has not heard, for as long as that lasts, and it stays.
