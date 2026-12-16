# Growth census
> Summary: Every known cause of permanent or unbounded growth of stored or synced data: what it grows with, whether it is inherent or could be closed, its issue. A new kind of permanent data adds a line.

**The rule**: storage follows live data and the history a setting keeps, never the number of writes ever made. Writing a value again and again, or making and releasing things again and again, does not grow a node's storage without bound. A long-lived thing may grow modestly with the role changes made on it.

**Tess's session rule**: nothing grows per session that would otherwise hold steady. A steady aspect overwritten and compacted, or a session that writes nothing, leaves nothing. A write that adds permanent data anyway may carry more.

Tests: engine `sessions::`, osis-sync `growth::`, engine `scale::`. Numbers below are measured or estimated sizes to compare with, not promises.

## Grows against the rule
Each has an issue, or should be raised when touched.
- **Map and set removals** leave a tombstone each (10 to 40 B) until the collection is replaced. A path `put` over a live key is a removal: 27 B in one session, 72 B when each is a new session. issues/zero-growth.md.
- **Deleted text and list elements** leave 3 to 4 B each in the snapshot until a reset, since placing an element needs its ancestors. Each session with surviving text leaves about 36 B. issues/zero-growth.md, Sequence dead records.
- **A removal's list** names every commit of the removed party its writer still held, at 32 B each, and outlives those commits. Addenda repeat it per writer. They travel with every unit that needs them as evidence. issues/zero-growth.md, issues/removal-list-cost.md.
- **History boxes**: one per rotation, each holding every earlier secret (about 40 B) and every departure ever (about 80 B), so quadratic in rotations. issues/history-boxes-grow.md.
- **Hostile role commits**: every reader keeps and logs a removed admin's backdated ones whole, and no cap applies. issues/resource-limits.md.
- **Sealed invalid boxes** (`bs/` rows): about 70 B per invalid role part seen when a node loses a role, kept while the thing is held. A never-held node has none. issues/removed-holds-what-never-held-lacks.md.
- **Pending copies** that a source keeps showing. issues/resource-limits.md.

## Grows with role history
Inherent while the roster's history must be judged from scratch (spec/commits.md §2).
- **Grant writes** in `roles.0` are never compacted: about 370 B each, plus the list of a lowering. A node that starts holding a thing fetches and judges all of them.
- **Keyset records**: each names the commits it rests on and pins them. Honest names stay below the thing in the holder graph. A hostile writer of a thing's keys can pin commits without bound, each costing it a commit.
- **Epoch records** (`k/`): 150 to 250 B per epoch learned, while old content is readable.
- **Role commits that give nothing** (written beside a lowering, or on a fork's losing side) are held whole, since a later arrival may make them count.
- **Statements** (spec/sync-judgement.md §2 Logs): one per thing taken up through an actor, and one more each time the signer of the standing one loses its role. The dead ones stay, as every role commit does.

## Grows with something a user chose
- Kept history: every body, plus a row of about 80 B per replaced one. Signals are history from the moment they are written.
- A removal that says retain: the copy at the removed node, and one dead grant.
- A replaced setting (`retention^.0`), one body per change by an admin, while the aspect has had history since.
- Lasting headers (spec/history.md §8): about 300 B per permanent delta purged.
- Purge requests: about 90 B per commit named, for good, also once what they name has ended (issues/zero-growth.md). A wide request is read by each later write of its aspect (issues/long-aspect-cost.md).
- A purge-on-replace aspect keeps nothing extra, but each edit writes and logs its whole state.

## Grows with what is held, and leaves with it
- **A commit's header and record** (about 690 B) stay after its bodies drop, until the commit is forgotten (spec/history.md §12): content goes once a snapshot covers it; role, creation and purge commits stay. The first commit of a thing and its record (about 450 B) stay while the thing is held.
- **Per unit**: a head row, the log's head, how it is held, a moved-at row: about 300 B in all.
- **Per peer**: one record, within `RECORD_BUDGET` (256 MiB, the least recently used evicted; a forgotten record is a first contact).
- **Per held entry** in the node log: 154 B, one however often it changes. A deletion's row lasts `TOMBSTONE_LIFETIME`.
- **Rows derived from held data** (references, pages, held writes, history cursors, indexes) go with the data and can be rebuilt.
- **Notifications**: a bounded number per kind and hour, kept 30 days.
- **Expired and purged parts**: a row of about 33 B each, until a snapshot covers them and the commit is forgotten.
- **A superseded body at a blind store** stays until somebody with the purge right holds a snapshot covering it.
- **Claim blocks and boxes** go with their commits once an admin's snapshot covers them and `ROLE_KEEP` has passed, except those of epochs still current or named by a held write.
