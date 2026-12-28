# CRDTs and commits: rationale
> Summary: Why spec/crdt.md and spec/commits.md are as they are: the one conflict rule, reasons by area, known anomalies, rejected alternatives, how osis-crdt is built, worked examples.

**One conflict rule**: every state element is a write carrying a stamp and its author's dot, the later write wins, and removal is a reset. The state is the join of the writes held. So every read is a function of the valid writes held, whatever order they arrived in.

## What the rule fixes
- Apps see plain values, never CRDT details. A lost concurrent write looks like any last-writer-wins loss. Composites merge down to leaf registers; enum cases never merge with each other.
- **Removal is final.** An edit made offline inside an entry someone else deleted is dropped without notice. An add the remover never saw survives. Undoing a removal adds afresh.
- **A gone write has no effect on the read** (expired or purged): what it replaced shows again where held.
- A plain `set` diffs against the value there; an explicit replace resets it.
- A writer gaming its clock to win is out of scope: it could write the value anyway.

## Reasons by area
**Stamps and identity**
- An ephemeral commit uses a second session, so forgetting it leaves no gap a snapshot's `Frontiers` could not pass.
- Dots have a second form (commit ID, index) for nodes that sign with one shared key. With counters, whoever has the key could reuse another's dot.
- There is no commit DAG: causality is tracked within an aspect only.
- A node never parks its own commit, though its clock may run ahead of its wall clock.

**Join and un-merge**
- **Un-merge is defined by the held set.** A node that merged a later-removed author's writes and one that never applied them must read the same. So removing writes is always a rebuild from bodies (`apply::rebuild`), never an edit of the joined state.
- **Death is per write, not per delta**: one surviving character must not keep a paragraph's deleted text alive.
- An expiring snapshot is cut from the state as it reads just before it expires. Cutting it from the state as it reads now loses every write an expiring write superseded.
- Records with no write left are dropped in every collection; keeping them as bare anchors grew without bound.

**Writing**
- **A diff takes the writer's view of the schema.** Otherwise an old app's save of a `set<struct>` removes every element a newer app extended and adds a stripped copy.
- A chunk repair is an ordinary write with a fresh stamp. It can override an unseen edit, so it is limited to positions whose chunks are gone.

**Removal**
- A removal in a role aspect's map names its key. Elsewhere a tombstone names only dots, since an app's key is user content that must not outlive the entry.
- A removal takes what its writer held, a reference as any value: an add it knew only by its header shows once it arrives, and is removed again.
- **Hidden writes go by a sweep**, which a writer commits before a snapshot, never in the join: a join that prunes them depends on order. What a later arrival could still show is not swept.

**Map entries**
- **A map entry is identified by its dot and key together.** With the dot alone, what a removal removed would depend on which bodies a node holds.
- One key may have several records, made concurrently. A write to the key goes into all of them, so removing one record takes exactly what its remover saw. Cost: such writes are repeated per record until the key is removed.

**Sets, bags, enums**
- Payloads are filed per enum case. Otherwise an edit of case A's payload beside a switch to B would flip the value back to A half written.
- A counter's contributions are set elements, so undoing an increment is safe to repeat.
- A tombstone is kept for good: it keeps a removal final against a late copy of the add (issues/zero-growth.md).

**Sequences**
- **Text deletes by a flag, lists by resetting the element.** Text content never changes, so clearing the flag restores it. A list element's content merges, and a flag would hide newer nested writes from nodes that started from a snapshot.
- **Order comes from valid writes only.** An element anchored at an invalid one lands at the end. Keeping the invalid one as a hidden anchor let a revoked writer keep steering the order.
- A move writes positions only for the moved range's roots. A cycle of moves is broken by demoting the oldest, the one the other movers did not know about.
- **Paste of cut text** (`Op` in `ops.rs`; no API yet) brings back the elements a cut deleted: a move of their slice, then an undelete. It applies only where they still lie in the placement order in the clipboard's order with no visible element between them; else the text is inserted anew.
- **Sibling keys**: undoing a move carries the restored write's old key, so the element returns exactly where it was.
- Siblings sort newest first, so a newer insert lands nearer its anchor.

## What a reader takes
A reader checks what a delta says, not how it is written: runs may be short, tables in any order, pages cut anywhere. Nothing compares the bytes of two encodings. Where this node compares states by bytes (covers), it encoded both itself, and its encoder is a function of the state.
- Items ascend, so that a page is read, checked and joined alone.
- A delta carries nothing its own join would drop: a dropped write would still count for un-merge and `Frontiers`, giving one delta two meanings.
- A looser form gains a hostile writer nothing: each page is an item-capped blob it delivers, as any value's is, and link pages of two links or more keep fetch rounds near the log of the pages.
- The tests' model also writes a loose form (`Ctx::loosely`), and both decoders read it alike.
- The depth limit is on the value as read, not on how the fragment nests.
- Links compare by bytes here, though values compare them by content hash.

## Known anomalies
All converge.
- A move displaces a concurrent insert made right after the moved range's predecessor (Worked examples).
- An enum payload edit beside a case change stays hidden.
- A field write beside a reset of its struct shows that field alone, as a struct has no creation to be removed. In a map entry or list element the removal wins.
- While a text aspect moves between encodings, each save by an old app that only knows registers wipes concurrent older text edits.
- A changed list entry the diff does not pair becomes a delete and an insert, losing concurrent edits to it. Apps that edit list entries concurrently use path ops.
- Undo steps back through repeated edits of one position without judging which are in effect: a later edit by anyone to an equal value is overwritten.
- Un-merge restores what an invalid write replaced only from bodies still held somewhere.
- Forged copies of one write join by a fixed order, so every node agrees on the forger's pick. That is no more than writing a new value.

## Rejected
- Dropping tombstones after some time, or once every writer has seen them: nodes away longer diverge or lose edits, and an offline node stalls the second.
- Sets and maps with a causal context in place of tombstones: the one structural fix for their growth. It changes the merge principle and needs long-lived sources (issues/zero-growth.md).
- Removing set elements by value: drops adds the remover never saw.
- A marker that ends an old encoding for good: representation changes are new IDs (notes/versioning.md).
- Columnar or bit-packed encodings: 20 to 30% smaller, not worth leaving CBOR.

## Implementation (osis-crdt)
Each module's doc describes it. What they do not say:
- **One walk over a fragment's writes** (`walk.rs`) feeds winners, copies, dots and ranges. Presence, reads, undo and stripping are not walks of writes and stand apart.
- **Values as read** (`Fragment::each_read_value`) are what a read shows, without hidden writes. A join changes them only within `Fragment::reach`. The engine's reference index rests on that.
- **Range records** (`seq_span.rs`): one record covers consecutive elements of one source. Joins never merge ranges, only decoding and `Fragment::compact` do, so equality stays per element.
- **Wire**: bytes are read and written in place, with every array and table paged, so memory is about a page per open position. `Checked` is made only by the engine's `apply::checked` (policy enforces it).
- **Paging**: collections have no size limit. One could not be enforced, since writers each under it can pass it together.
- **Page items**: `MAX_PAGE_ITEMS` 2^21 bounds what decoding one page costs. `MAX_RUN` is 2^12 so that the worst honest page stays under it.
- **Placement cache** (`seq_lin::Lin`): an ordinary edit never falls back to a whole pass, which would load a paged text whole.
- **Commit floor**: a minimal content commit is about 340 bytes, plus a 57-byte wrap per unit.
- Chunk trees cap the visits a read makes, since a hostile tree may repeat links.

## Reference model
`core/test/crdt-model/` is a small, slow implementation written from the spec, and the oracle of osis-crdt's default tests. Not modelled: the schema's part in the diff, and links.

## Text size
The target is 1.5 to 3 times the plain text. On a trace of 260,000 single-character edits the ratio is 44 at one edit per commit, 6.6 at ten and 3.2 at a hundred. So clients commit per editing pause, never per keystroke.

## Worked examples
Dots `a1`, `b3` (source letter, counter); stamps `(t, dot)`. osis-crdt `tests_seq.rs` states these.
- **Typing**: a at t=1 types `FOOBAR`: run `[1, 6, [0, [[0, 6]]], "FOOBAR", [], []]`. F=a1→HEAD, O₁=a2→a1, O₂=a3→a2, B=a4→a3, A=a5→a4, R=a6→a5.
- **Concurrent inserts at one anchor**: b at t=2 inserts `x` after O₂ (`[1, 1, [[1,3], [[0, 1]]], "x", [], []]`, sources `[a]`); c at t=3 inserts `y` after O₂. Children of O₂: y, x, B → FOOyxBAR.
- **Move with a concurrent insert**: from FOOBAR, b at t=2 inserts x after O₂ (x=b1→a3); a at t=3 moves FOO to the end: roots [F], pred HEAD, outside [B]. Writes B→HEAD (3,a7), F→R (3,a8). Read: BARFOOx.
- **Range with several roots**: abc built by inserting c, b, a at HEAD (t=1..3). Move `ab` after c (t=4): a→c, b→a. Read: cab.
- **Concurrent moves of one element**: from `abc`, a→c at t=5 and a→b at t=4. Read: bca; nothing duplicated.
- **Cycle**: from `acb` (a=a1→HEAD, c=a2→a1, b=a3→a2), B at t=5 moves a after b: c→HEAD (5,b1), a→b (5,b2); C at t=4 moves b after a: b→a (4,c1). Cycle a→b→a: b's edge (4) is oldest, b falls to prev (→c). Read: cba. Adjacent swaps do not cycle, since the mover re-anchors the outside successor to pred.
- **Reset against a newer insert**: from `abc` (t=1), A replaces with `xyz` at t=5 while B inserts `q` after b at t=6. a, b, c go; q sits at b's virtual anchor on END. Read: `xyzq` in either order. An insert at t=3 is dropped. `remove_aspect` at t=5 instead: absent until q arrives, then `q`.
- **Move displaces a concurrent insert** (a known anomaly): from `abcd`, B at t=5 moves b to the end: c→a (5,b1), b→d (5,b2); C at t=4 inserts x after a. Children of a: c (5) before x (4). Read: `acdbx`; C intended `axcdb`. A move by position register cannot avoid rewriting the successor's anchor.
- **Delete vs move**: b deleted at t=4, moved after c at t=5. Read: ac; a later insert anchored at b appears after c.
- **Unknown anchor**: x (t=2) after O₂ arrives before FOOBAR: reads `x`, at O₂'s virtual place on END, until O₂ arrives. A reset of FOOBAR at t=5 prunes x; y (t=6) after O₂ survives it: `Zy`.
