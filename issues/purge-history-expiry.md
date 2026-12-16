# Bring history, purge and expiry to vision
> Summary: The design for vision's History, Purge and Expiry: a purge is an edit placed where the purged delta was plus a request that makes replaced content go; the rules as the spec would state them, what a model showed, what falls away, expiry per delta, the build order, questions for Tess.
> Priority: normal
> Tags: spec, engine, retention, api, crdt, purge

Claims are marked **proved** (argued in full here), **modelled** (bounds under The model), **read** or **guessed**. Built: purge on replace as a bit on the delta, no purge by author, and History (spec/history.md §3, §13, §14: accessible history by settings and stamps alone, no calendar date, nothing listed without history, undo refused where history does not tell what it would restore).

## Principle
**A purge is an edit, and a request that what is replaced goes now.** The edit alone decides every read, by the ordinary merge. The request only makes replaced content leave at once and never be history. Dropping replaced content changes no read, so no read turns on who compacted, who could judge the request, or what arrived first.

Today a purge removes writes from the merge at each node (spec/crdt.md §4.7), so what they had replaced reads again wherever a body of it is still held. Leftovers, `Facts`, the kept name, judging without the header, falling and the re-snapshot duty all repair that.

## The idea, and one change to it
The idea holds: purging a delta D undoes it by an ordinary edit in the same commit, and no node works out an older value. It needs one change: **the edit merges right after D, not at the purge's time.** Stamped at the purge's time it is wrong twice (modelled, variant `now`):
- An edit made after D that the purger had not received loses to the purge. B writes `v2`, A writes `v3` then `v4`; C, holding only the first two, purges B's write; `v4` arrives and loses.
- D lying under an expiring write cannot be undone without hiding that write, which is not being purged.

Placed right after D, the edit beats exactly what D beat and loses to exactly what beat D. So a purge of a delta that shows nothing changes nothing, whatever the purger held. D's time plus one is not enough: another commit can hold that stamp (modelled, variant `plus1`).

**Bringing the old value back is the part I would drop.** To bring back what D had replaced, the purge copies that value into its own edit. Three harms (modelled):
- purging the value's own delta afterwards leaves the copy, which shows;
- a node that has not yet received a purge of that delta copies the value on: in text a purged character shows again;
- the copy beats a write stamped below D that the purger had not received, such as another node's removal of the value.

An ordinary undo has the first two today. Without the copy the rules lose their one dependence on what the purger holds, and an app that wants the old value undoes D and then purges it. Question 1.

## Rules, as the spec would state them
**Merge** (spec/crdt.md)
1. A source `After(D, U)`: the writes commit U places after delta D. Its stamps have D's `ts` and order above every stamp of D's source at that `ts`, below everything else greater, among themselves by U; an `After` of an `After` nests. They are U's writes for attribution and validity. Only a purge's delta holds them.
2. A register anywhere may hold a reset and no value, as an aspect root may today.

**Purge** (spec/history.md)
5. A **purge request** has two forms. **Deltas**: it names deltas of one aspect by stamp, all ending together. **Replaced**: it names the aspect.
6. **Deltas.** The commit holds one delta on that aspect, with the named deltas' expiry, whose writes are placed after them and supersede every write of theirs that carries a value: a register by a reset, a case by a reset of its enum, a set, bag, map or list element by its removal, a character by a delete. Resets, removals, deletes and positions written by a named delta stay as they are. A fire is named with no edit.
7. A node signs such a request only for deltas in its accessible history whose bodies it holds.
8. A node holding the request and a named delta's header marks the delta purged on replace if the request may purge it by its purge-by (spec/history.md §2). With no header it holds no history of the delta and marks its copies so. Where the request may not purge, its edit stands as any edit and the delta is ordinary history.
9. **Replaced** needs admin. Every delta on the aspect stamped at or before the request is purged on replace. The whole aspect is this request in a commit that resets the aspect's root. `created.0` keeps its own item (spec/history.md §11).
10. The purger writes the covering snapshot in the same transaction: purge on replace's duty, unchanged (spec/history.md §4).

**Expiry**
11. `expires` is per delta, in the aspect list. A commit's blob holds deltas of one expiry and carries it in its clear prefix; a commit whose deltas end at different times goes as one blob per expiry.

Against the two tests: rules 1, 2 and 6 act only through the join; rules 8 to 10 drop only covered bodies, and a cover is defined by the join not changing (proved). Count: two request forms for three, one meaning of "deleted now" for two, and expiry the only way a write leaves the merge.

## To check before building: answers
- **Undo refuses where what it would restore is not kept.** The purge's edit never restores, so it never refuses (rule 6). Rule 2 is what lets it leave a struct field or a map value empty; today nothing can unset one (read).
- **A node that never had the delta and one that had it read alike** (modelled, all four kinds, concurrent edits inside and beside): both read the purge's edit.
- **Text and lists: what stays.** What an ordinary delete leaves: the element's dot, its place and the delete. No character, no list content, no map key. It shows that elements were there, how many, and whose session wrote them, as deleted text does. Text others typed next to it keeps its place, where today it moves to the end. Removing the places needs every node to judge the request alike, which is what `Facts` and leftovers were for (modelled, variant `nocover`). Question 2.
- **A purged delta that had replaced something in history.** The older delta stays replaced, at the time it was. Listings show the older delta as before, the purge's commit at its own time with its edit, and D not at all. Purging the purge's commit works as for any delta.
- **A delta an expiring one covers; an expiring delta that is current.** Both are the general case of rule 6 (modelled). The edit ends when D does, so an expiring D's edit vanishes with it and the durable value below reads as vision says.
- **Removals** (not solved here). A purge that falls takes its edit with it. If D's body is gone everywhere by then, what reads is whatever older body someone kept: the same hole as any cancelled replace (issues/content-rules.md, What waits). Purge adds no new case, and rule 8 removes one: a request that fails changes no read.

## The model
A miniature of spec/crdt.md's merge in Python (stamps, later wins, resets prune, a write dies only by writes lasting as long): a register, a map of registers, text, a list of registers. Three nodes and a shadow node that receives everything, serves nobody and drops only what a purge makes it drop. A world is 14 random steps: writes (3 in 10 expiring), deliveries, snapshots, drops of covered bodies, clock ticks, a delta leaving history, purges of the three kinds; then everything is delivered. Checked at every time a write ends: every node reads as the shadow; lists as the shadow; no body holds a purged value; a purge of a delta that showed nothing changed no read; for one purge of plain values, the read is as if D had never been made.

2,500 worlds per kind for each variant:
| variant | worlds failing of 10,000 | what fails |
|---|---|---|
| the rules above, nothing brought back (20,000 worlds, half with nodes that compact whenever they can) | 0 | |
| the same, bringing back (20,000 worlds, likewise) | 29 | only the three harms of bringing back |
| `today`: writes gone by dot, no history, eager compaction | 15 | a map entry, a reset of the map, a purge of the reset: the shadow reads the entry, every node nothing. Rare here because one holder left gives the old body back to all |
| `now`: the edit stamped at the purge's time | 168 | a purge of a delta that showed nothing changes the read |
| `plus1`: the edit at D's time plus one | 202 | the same |
| `nocover`: D dropped with nothing carrying what stays of it | 294 | reads and lists differ |
| listing by what is held (today's accessible history) | 1,346 | nodes list differently |
| bringing back from whatever the purger holds | 11 | the edit turns on what the purger compacted |

The script (520 lines) is on the local branch `purge-design-model` and is not kept: its checks belong in crdt-model's and the engine's tests once built. Not modelled: who may purge, fires, sets, bags, enums, moves, slots, validity, blind stores, rule 11.

## Left open by History: what a write purged on replace had replaced
Two nodes holding the same commits list different history (engine `history::pairs`, shorter history + purge on replace), minimal:
`A.keeps(HOUR), B.sets("one"), B.sets("two").purged_on_replace(), wait(2 * HOUR), B.sets("three")`.
A node there all along dates "one" as replaced at "two", so it left history an hour ago. A node that came later holds no "two", dates "one" as replaced at "three" and lists it for another hour. Undo has the same hole (read): that node would undo "three" to "one", the other refuses.

**The cover stating what "two" replaced, and when, does not hold** (modelled: one register, up to 4 writes, every arrival order at two nodes, 370 of 4,980 cases differ; the smallest run in the engine). "one" may arrive after "two" was purged: `A.keeps(HOUR), apart(C), C.sets("one"), B.sets("two").purged_on_replace(), wait(2 * HOUR), B.sets("three"), meet()`. The cover was written by a node that had never seen "one", so it states nothing of it, and a node that held both dates it at "two".

**No rule dates it exactly without a trace of each purged write** (proved): a write that arrives late may be stamped between any two purged ones, and its date is the next one's stamp. So nodes would keep, for every write purged on replace, its stamp and the places it wrote for as long as history reaches back: for good under keep forever. Headers alone name the aspect, not the place, so an untouched map entry would count as replaced.

**A marked write dates nothing** holds (modelled: the same cases, none differs) and is the smaller rule: history takes no notice of a write purged on replace, for dates and for undo alike, so an undo of "three" gives "one" and spec/history.md §14's rule on marked deltas goes, with the stamp a node keeps for it. Its price departs from vision (history "for a duration after the committed value is replaced"): the last ordinary value of a place stays listed until D after the next ordinary write there, for good where the setting marks every write. An admin's purge of it, or a setting keeping no history, ends it. The other answer is taken (What the open points come to).

A purge's edit (rule 1) has no such hole, as it keeps the purged delta's `ts`.

## What falls away
| | falls? | why |
|---|---|---|
| A forgotten commit's name (§12, `retention/names.rs`) | yes | rule 7: the purger holds the header; a node without it judges nothing (rule 8) |
| The re-snapshot duty after a purge | its three purge calls and `may_bring_back` | nothing reads again. `resnapshots.rs` stays for grants without history and fallen ephemeral snapshots (read) |
| `Facts` | purge-by and purge author go; the purge-on-replace bit stays | rule 8 judges by headers only; a snapshot must still know a marked write (run, by `content-build`). Until then a purge by name needs them where only a snapshot carries the write, or that node reads on what others purged (run: engine `retention::tests_carried`) |
| Gone by purge (crdt §4.7, half), judging without the header, falling, purge leftovers | yes | a purged delta is a replaced one. A dropped body whose request falls is any drop whose reason fell (§1). Expiry keeps §4.7. A leftover that was the only body of other live writes cannot arise: rule 10 |
| Lasting headers, "listed as purged", "permanent" (§8, §13) | yes | the purge's commit is the record: it names D's stamp and is history like any delta. |
| A register's reset only at a root (crdt §3.3) | yes | rule 2 |
| One expiry per commit, and the refusal of a write whose aspects want different ones (§9) | yes | rule 11 |

## Expiry per delta
A commit is one blob today, but already exists as several where a unit takes a per-unit copy or a body is rewritten without a dropped delta (read: spec/sync-judgement.md §1, §3), and a node applies a commit without waiting for a part (spec/commits.md, Properties). So rule 11 adds no new state at a reader. A blind store deletes each blob at its own time and learns nothing new but that two blobs end apart.
- **Cost**: the header once more per extra expiry per unit (about 400 bytes), and one field per aspect entry in place of one per commit. A reader refuses a blob holding a delta whose expiry is not the prefix's.
- **"Applied at once"** holds as far as it does today: two deltas of one commit in two blobs can apply a moment apart at a receiver, as two things in two units already can.
- **Splitting into several commits** is worse: one could turn invalid or be undone alone, so an app would see half a write for good.
- **A write that also writes the setting** takes purge on replace from that setting but its default expiry only from one already held (found by `content-build`, read). Both should come from its own setting, so that a thing made with a setting and its first content is under it. That waits for this step: the setting's own delta would not expire with the content, which one expiry per commit refuses (read).
- **What else turns on it** (read, for the build):
  - A unit's body of a commit is named by commit and copy (engine `sync::BodyId`) and has one expiry (`BodyMeta`). It becomes one body per expiry, named so too. Then sync's judgement of a body stays as it is.
  - About 70 places read the header's expiry. Nearly all judge one part and ask for that part's instead.
  - The prefix check reads the aspect list, so with the list by link it waits until that resolves. The list's chunks end with the last delta, not with the commit.
  - A request's delta on its thing can be a `purge.0` write without an expiry in any commit, so "a request with an `expires` reaches only deltas ending no later" goes (spec/history.md §8), and `place_requests` with it.
  - An undo gives each delta its own expiry, so it is refused only where one delta's values end apart (§14 Undo expiry).
- Guessed: an ephemeral commit mixing writes with and without an expiry needs both session nonces in its header (spec/crdt.md §2.1), or commit form.

## The build
Each step lands alone. Lines are rough.
1. **Expiry per delta** (rule 11): spec/wire.md, commits.md, sync-store.md §1, history.md §9 ±20; osis-commit, write path, blob prefix check +300 −50.
2. **Merge** (rules 1, 2): spec/crdt.md +8 −2; crdt-model first, then osis-crdt and the vectors, +300.
3. **Purge** (rules 5 to 10): spec/history.md §8 from 37 lines to about 12, §12 −5, §13 −2, crdt §4.7 −4, §8 `Facts` −5. Code: `names.rs` −168, `leftover.rs` −67 less what expiry needs, about half of `purge.rs` (967), the purge calls in `resnapshots.rs`, `Facts` judging in osis-crdt, engine and sync −150, tests −600; the edit builder and the two forms +350.
   The public API gets the per-delta overrides vision names: purge on replace (the engine has `Mutation::purge_on_replace`), purge-by and expiry.

## What a user notices, beyond the questions
- A write stamped below D that arrives after D's purge still loses, as it lost to D.

## What the open points come to
- A purge never brings back what the delta had replaced: purging the current value leaves it empty. An app that wants the old value undoes first, then purges.
- Purged text and list elements leave their places, as deleted ones do.
- The purge's own commit is the only record that something was purged.
- A purge of everything replaced also marks the deltas current then: replaced later, they go at once and are never history.
- **A write purged on replace that had replaced an ordinary one** leaves its time and place behind, never its content, for as long as the history setting reaches back to what it replaced. So every node dates the ordinary value alike, and it leaves history when the setting says. "Counts for nothing" is not the answer: the ordinary value would stay far longer.
- **History is of parts**: what a delta wrote leaves history part by part, each by when it was replaced. A delta with a part still current stays listed as its author's, showing what is current and what is still in history (issues/history-of-a-half-replaced-delta.md).
- Where history is turned on later, the first edit after cannot be undone: what it replaced was never in history.
