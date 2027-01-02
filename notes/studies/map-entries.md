# A map whose entry is its key
> Summary: Study for issues/what-a-map-entry-is.md: the key as the entry holds together, run in a small model, if a removal names what it saw and a put says whether it is whole. The semantics, what has to be kept, the prices (one more than was known), the neighbours, the other ways.

**Run** = map-entries-model.py beside this, 40,000 random stories, each rule with a variant that fails. **Argued** = by reading or reasoning.

## What it means
Vision says that edits at once merge, recursively, that for some types the latest wins, and that an expired delta reads as if never made. **Choice** marks what it does not say.

**A key is a place, and a place holds one value.** At a place there are three things:
- **The latest put**: its stamp and the value's shape (plain, struct, map, list). The key shows while it has one. The latest put's shape is the one that shows.
- **A cut**: all at the place up to a stamp is gone.
- **What is in it**: writes of their own, places again. They merge as anywhere.

| act | what it writes |
|---|---|
| put where nothing shows | a put with the value whole. Two at once merge |
| set a plain value | a put. The latest wins |
| set a struct, map or list over one of its shape | the differences alone: an **edit inside**, no put. So edits at once merge |
| the same where the put there ends sooner | a put with the value whole |
| set over another shape | a put with the value whole, and a cut of what its writer saw in the place |
| edit inside (a field, an item, a nested key) | that write. It shows while the key does |
| remove | a cut, up to the latest write at the key that its writer saw |
| a path through maps that are not there | a put of each on the way |

- **Choice: an edit inside keeps no entry alive.** Else a field written to a removed contact brings back a contact with one field.
- **Choice: a set that writes only differences is such an edit.** So a struct set after a removal its writer had not heard of still shows nothing, as today. The rule mends this for plain values and not for structs, maps and lists. Two other ways:
  - It counts as a put. Then pieces show. Run: a struct `{a, b}`, `b` set on one device and the key removed on another, reads `{b}`.
  - It carries a copy of what it left as it was. Then nothing is lost, but every set costs the whole value, and a purge has to find the copies (argued).
- **Moves**: a key is not moved. Renaming is a put and a removal, as today.

## Does it hold
Yes. Run, none of 40,000 failing:

| property | fails without |
|---|---|
| any order, grouping and repetition gives one state, also with one put signed twice under other keys or with other content | (see An edit cannot name its put) |
| a node that drops what is replaced reads at every later time as one that keeps all | dropping only what writes *lasting as long* replace |
| what is written reads as asked at once, and nothing it replaced is held | the cut in a put |
| an undo reads as before, its undo as after, with nothing twice | the same |
| a key shows the latest plain put, unless its removal was by somebody who had seen that one or a later write there | a cut up to what was seen |
| a struct that shows is whole | a set of differences being no put |
| a purge leaves nothing of the purged commit, and changes nothing where that showed nothing | the cut at the purged commit's place in time |
| a page can be pruned with the puts and cuts on its way alone | these |

**What has to be kept, and for how long**: what a put or a removal replaced, until something that lasts as long has replaced it. That is today's rule (spec/crdt.md §4.8), and it is enough. Nothing is kept for purge, as by its design it brings nothing back. What an invalid write replaced comes back only where a body is still held, as today (argued).

**The table of the issue** comes out as it says, but for structs, maps and lists, which still show nothing if their entry was removed unseen or is purged later. They are mended where it expires, as their writer sees that coming.

## The prices
**1. A removal takes puts it had not seen**, but fewer than feared. If it cuts up to its own time, every older put goes, also one newer than all that its writer knew. If it **names the latest write it saw**, a put goes only if it is older than that. A plain one had lost to that write anyway, so of plain values nothing is lost that would have shown beside it. Of structs, maps and lists, what an unseen older put would have merged in is lost. A cut must name a time before its own, or one removal could reach all that is to come.

**2. The key is remembered**, for a late put of it.
- **As what**: its hash under the thing's dedup secret (spec/crypto.md §5) is enough, as a live key stands in its put.
- **Who learns what** (argued): whoever reads the thing, also if let in later without history, can test whether a guessed name was ever a key. For names and addresses that is as good as the name. A blind store learns nothing. A purge leaves the hash too.
- **Bytes**: a removal leaves about 30 with a hash of 16 bytes, 47 with one of 32, where it leaves 11 today (counted, beside the table entries of commits that both need). But one per key ever removed, where today it is one per entry: a key put and removed again and again grows nothing.
- **Can it go?** When the map is replaced, and when all that it removed has expired, if the removal is given the same end. Else never: a device may always come back with an older put. That is issues/zero-growth.md, no better and no worse.

**3. A late edit may show in the next value**: new, and not in the issue. Somebody edits an entry, not having heard that it was removed. Somebody else puts a new value there, not having heard of the edit. Both show: an edit to the old Bob's phone number is in the new Bob. Today it stays hidden for good. Where the second has heard of the edit, their put cuts it. So "removal is final" becomes: nothing that the writer of the removal saw shows again.
- **An edit cannot name its put** to avoid this. Run: then a newer edit in a removed entry beats an older one in the new entry where the removal is not known yet; who drops the older then has neither once it is. Keeping both is keeping several values for a key, which is what this was to end.

## The neighbours
- **Snapshots and compaction**: no new rule. A removal's own time stands beside what it names, for history's dates. What is hidden still wants a sweep.
- **Purge** (issues/purge-history-expiry.md): its rule 1, a source that stands right after the purged delta, is at a key, field or item the same as a cut naming that delta (run). One mechanism does for both. Its rule 6 needs a word more: where an older value of somebody else's shows merged with the purged one, the purge goes by piece and leaves the key.
- **`roles.0` needs nothing of its own**, unlike the issue feared (by reading the code). What grants give is read from each delta by itself and the key it is at (`validity::grant_writes`), never from the joined state. A grant is a whole put, a revoke a removal at the key. The resets of the current entry go, with the made-up entry for a revoke that has none to reset. The other role aspects are read per delta too.
- **Pages**: a place's parts depend on the heads above them alone, so no page needs another (run). Entries would be ordered by the key's hash, so a key is looked up without an index by key.
- **False copies**: one put under two keys is two values at two keys. Nothing is settled between them.

## Lists, texts, sets
**One statement**: *what has a name is a place, and holds one value; what has none is the act that made it.*
- **Places**: an aspect of a thing (vision: at most one of a key), a field, a map's key. The first two are built so, but without the put: a field written to an aspect that was removed unseen shows alone (notes/crdt.md, Known anomalies). With it they would be as keys are. Optional.
- **Acts**: a list's item, a char, a counter's contribution. Two at once are two, and that is meant. The question stands for an item in part: a lasting value written into an item that expires goes with it. The writer can put a new item in its place instead, at no cost to the model (argued).
- **A set's value names itself**, so the question stands there, and worse: adding what is there writes nothing, so it is lost if somebody had removed it. The same answer fits, as a set is a map to nothing. But price 1 weighs more: `holds.0` is a set, and an unseen older add of a reference would go with a removal of a newer one. And nothing merges, so there is less to gain. I would leave sets until maps are done.

## The other ways
- **One record per dot** (2): mends false copies alone. Both kinds of lost value stay.
- **A rule for undo** (3): mends undo alone.
- **A whole put makes a new entry and removes those it saw** (4, new, argued): a plain value set over an entry that ends, or was removed, stays. Today's promises hold: a removal takes what it saw, no key is remembered, late edits stay hidden. But each time a value is written over, a removal stays for good, against notes/growth.md. And a key still has several records, so 2 and 3 are needed too.

## What would go
By reading, without tests: some 400 lines of osis-crdt (`settle_dot` and what it calls, `Fragment::filter_by` with its like for sequences, `key_writes` and `route`, the joining of records in undo) and some 70 of the engine (`current_entry`, `reset_current`, `dead_resets`, `fresh_resets`, `put_grant`). Of the spec: the records of a dot and how writes are shared among them, keyless and keyed removals, a write in two records, `put_new`, the current entry of a grant. New: the put, the cut and its bound, the key's hash, the shape that shows. How much code that is, is not known.

**Left out of the model**: moves in lists, values inside items, counters, text, number types changed into another, sweeps, who may purge.
