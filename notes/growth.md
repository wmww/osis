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
- **Hostile role commits**: every reader keeps and logs a removed admin's backdated ones whole, and no cap applies. issues/resource-limits.md.
- **Pending copies** that a source keeps showing. issues/resource-limits.md.

## Grows with role history
Inherent while the roster's history must be judged from scratch (spec/commits.md §2).
- **Grant writes** in `roles.0` are never compacted: about 370 B each, plus the list of a lowering. A node that starts holding a thing fetches and judges all of them.
- **Rotations**: each stays as a header, about a hundred bytes in all, for good, and one that does not count (the losing side's of a fork, a removed writer's) as its record too, 1.3 KB and the names of its boxes. Another's records, boxes and history go once a newer key carries what they did (spec/keys.md §9), so a thing holds its last keys' boxes, over 1 KB per reading actor. A key stays while a box elsewhere is sealed to it, or a held write under a key that never counted names it.
- **Secrets opened**: one row per key of a thing read.
- **Role commits that apply nothing** (written beside a lowering, or on a fork's losing side) are held whole, logged and served, where a part could have applied (spec/validity.md §1.9): a later arrival may make them count.

## Grows with something a user chose
- Kept history: every body, plus a row of about 80 B per replaced one. Signals are history from the moment they are written.
- **Grants**: 32 bytes of secret in each, 32 of mark in its header. A grant part held as evidence goes with what rests on it; whose grants a let-go copy wrote stays with its blob row, while a source shows it.
- A removal that says retain: the copy at the removed node.
- A replaced setting (`retention^.0`), one body per change by an admin, while the aspect has had history since.
- Lasting headers (spec/history.md §8): about 300 B per permanent delta purged.
- Purge requests: about 90 B per commit named, for good, also once what they name has ended (issues/zero-growth.md). A wide request is read by each later write of its aspect (issues/long-aspect-cost.md).
- A purge-on-replace aspect keeps nothing extra, but each edit writes and logs its whole state.

## Grows with what is held, and leaves with it
- **A commit's header and record** (about 690 B) stay after its bodies drop, until the commit is forgotten (spec/history.md §12): content goes once a snapshot covers it; role, creation and purge commits stay. The first commit of a thing and its record (about 450 B) stay while the thing is held.
- **Permissions units**: every role commit of each actor that has or had a role on a held thing, at any number of hops, kept while the thing is held and carries those grants (spec/sync-judgement.md §2 Permissions units). It grows with the actors' membership changes, not with the things. Bounded only as their writers are: issues/resource-limits.md.
- **Logs**: a thing's holders hold the log of each actor granted a role on it, used or not, while the grant stands or the thing carries what was signed through the actor.
- **Per unit**: a head row, the log's head, how it is held, a moved-at row: about 300 B in all.
- **Per peer**: one record, within `RECORD_BUDGET` (256 MiB, the least recently used evicted; a forgotten record is a first contact).
- **Per held entry** in the node log: 154 B, one however often it changes. A deletion's row lasts `TOMBSTONE_LIFETIME`.
- **Rows derived from held data** (references, pages, held writes, history cursors, indexes) go with the data and can be rebuilt.
- **Notifications**: a bounded number per kind and hour, kept 30 days.
- **Expired and purged parts**: a row of about 33 B each, until a snapshot covers them and the commit is forgotten.
- **A superseded body at a blind store** stays until somebody with the purge right holds a snapshot covering it.
