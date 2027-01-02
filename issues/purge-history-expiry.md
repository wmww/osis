# Bring purge to vision
> Summary: The design for vision's Purge, not built: a purge is an edit placed where the purged delta was, plus a request that makes replaced content go. The rules as the spec would state them, what a model showed, what falls away, the build order.
> Priority: normal
> Tags: spec, engine, retention, api, crdt, purge

Built already: purge on replace as a bit on the delta, no purge by author, accessible history by settings and stamps alone, expiry per delta (spec/history.md §2, §3, §9, §13, §14).

## Principle
**A purge is an edit, and a request that what is replaced goes now.** The edit alone decides every read, by the ordinary merge. The request only makes replaced content leave at once and never be history. Dropping replaced content changes no read, so no read turns on who compacted, who could judge the request, or what arrived first.

Today a purge removes writes from the merge at each node (spec/crdt.md §4.7), so what they had replaced reads again wherever a body of it is still held. Leftovers, `Facts`, the kept name, judging without the header, falling and the re-snapshot duty all repair that.

**The edit merges right after the purged delta D, not at the purge's time.** So it beats exactly what D beat and loses to exactly what beat D, and a purge of a delta that shows nothing changes nothing. At the purge's own time, an edit made after D that the purger had not received loses to the purge, and D under an expiring write cannot be undone without hiding that write. D's time plus one is not enough, as another commit can hold that stamp (all modelled).

**A purge brings nothing back**: purging the current value leaves it empty, and an app that wants the old value undoes first, then purges. A copy of the old value would show after that value's own purge, would be copied on by a node that had not heard of one, and would beat a removal the purger had not received.

## Rules, as the spec would state them
**Merge** (spec/crdt.md)
1. A source `After(D, U)`: the writes commit U places after delta D. Its stamps have D's `ts` and order above every stamp of D's source at that `ts`, below everything else greater, among themselves by U; an `After` of an `After` nests. They are U's writes for attribution and validity. Only a purge's delta holds them.
2. A register anywhere may hold a reset and no value, as an aspect root may today.

If the key becomes the entry (issues/what-a-map-entry-is.md), a reset that names how far it reaches does for rule 1 at keys, fields and list items, and rule 6 goes by piece where somebody else's older value shows beside the purged one (notes/studies/map-entries.md, The neighbours).

**Purge** (spec/history.md)

5. A **purge request** has two forms. **Deltas**: it names deltas of one aspect by stamp, all ending together. **Replaced**: it names the aspect.
6. **Deltas.** The commit holds one delta on that aspect, with the named deltas' expiry, whose writes are placed after them and supersede every write of theirs that carries a value: a register by a reset, a case by a reset of its enum, a set, bag, map or list element by its removal, a character by a delete. Resets, removals, deletes and positions written by a named delta stay as they are. A fire is named with no edit.
7. A node signs such a request only for deltas in its accessible history whose bodies it holds.
8. A node holding the request and a named delta's header marks the delta purged on replace if the request may purge it by its purge-by (§2). With no header it holds no history of the delta and marks its copies so. Where the request may not purge, its edit stands as any edit and the delta is ordinary history.
9. **Replaced** needs admin. Every delta on the aspect stamped at or before the request is purged on replace, those current then too: replaced later, they go at once and are never history. The whole aspect is this request in a commit that resets the aspect's root. `created.0` keeps its own item (§11).
10. The purger writes the covering snapshot in the same transaction: purge on replace's duty, unchanged (§4).

**Model**: a miniature of the merge (a register, a map of registers, text, a list; three nodes and a shadow that receives everything), 20,000 random worlds with none failing; each variant above fails. Not modelled: who may purge, fires, sets, bags, enums, moves, slots, validity, blind stores.

## What follows
- What stays of purged text and list elements is what an ordinary delete leaves: the element's place, its dot and the delete, so that elements were there, how many, and whose session wrote them. Text others typed next to it keeps its place.
- The purge's own commit is the only record that something was purged. It names D's stamp and is history like any delta. D is not listed; what D had replaced stays replaced, at the time it was.
- A purge that falls takes its edit with it. If D's body is gone everywhere by then, what reads is whatever older body someone kept, as for any cancelled replace (issues/content-rules.md, Larger questions).
- A write stamped below D that arrives after D's purge still loses, as it lost to D.
- Where history is turned on later, the first edit after cannot be undone.

## Left open by History
What a write purged on replace had replaced is dated differently by nodes holding the same commits. Minimal: `A.keeps(HOUR), B.sets("one"), B.sets("two").purged_on_replace(), wait(2 * HOUR), B.sets("three")`. A node there all along dates "one" as replaced at "two", so it left history; one that came later holds no "two", dates it at "three" and lists it for another hour. Undo has the same hole.

**To build**: a write purged on replace leaves its time and place behind, never its content, for as long as the history setting reaches back to what it replaced. No rule dates it exactly without such a trace (proved): a late write may be stamped between any two purged ones. Rejected: the cover states what the write replaced (its writer may never have seen that); a marked write dates nothing (the ordinary value would stay in history far longer than the setting says).

A purge's edit (rule 1) has no such hole, as it keeps D's `ts`. That history is of parts, not of deltas: issues/history-of-a-half-replaced-delta.md.

## What falls away
| | why |
|---|---|
| A forgotten commit's name (§12, `retention/names.rs`) | the purger holds the header; a node without it judges nothing |
| The re-snapshot duty's three purge calls and `may_bring_back`; `resnapshots.rs` stays for grants without history and fallen ephemeral snapshots | nothing reads again |
| `Facts`: purge-by and author. The purge-on-replace bit stays, as a snapshot must know a marked write | rule 8 judges by headers only |
| Gone by purge (crdt §4.7, half), judging without the header, falling, purge leftovers. Expiry keeps §4.7 | a purged delta is a replaced one |
| Lasting headers, "listed as purged", "permanent" (§8, §13) | the purge's commit is the record |
| A register's reset only at a root (crdt §3.3) | rule 2 |

## The build
Each step lands alone.
1. **Merge** (rules 1, 2): spec/crdt.md, crdt-model first, then osis-crdt and the vectors.
2. **Purge** (rules 5 to 10): spec/history.md §8 from 37 lines to about 12, §12, §13, crdt §4.7, §8 `Facts`. Code: `names.rs`, the purge half of `leftover.rs`, half of `purge.rs`, the purge calls in `resnapshots.rs`, `Facts` judging in osis-crdt, engine and sync, some 600 lines of tests.
