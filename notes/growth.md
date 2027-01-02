# Growth census
> Summary: Every known cause of permanent or unbounded growth of stored or synced data: what it grows with, whether it is inherent or could be closed, its issue. A new kind of permanent data adds a line.

**The rule**: storage follows live data and the history a setting keeps, never the number of writes ever made. Writing a value again and again, or making and releasing things again and again, does not grow a node's storage without bound. A long-lived thing may grow modestly with the role changes made on it.

**Tess's session rule**: nothing grows per session (a node opened and closed, a connection made and ended) that would otherwise hold steady, on disk or in memory. A write that adds permanent data anyway may carry more.

Tests: osis-sync `growth::` (making and releasing, replaced values, sessions that write nothing), engine `compaction::`. Numbers below are measured or estimated sizes to compare with, not promises.

## Grows against the rule
Each has an issue, or should be raised when touched.
- **Map and set removals** leave a tombstone each (10 to 40 B) until the collection is replaced. A path `put` over a live key is a removal: 27 B in one session, 72 B when each is a new session. issues/zero-growth.md.
- **Deleted text and list elements** leave 3 to 4 B each in the snapshot until a reset, since placing an element needs its ancestors. Each session with surviving text leaves about 36 B. issues/zero-growth.md, Sequence dead records.
- **A revoke's list** names every commit of the revoked party its writer still held, at 34 B each, and outlives those commits. A vouch, for good too, holds 34 B per act or write it names that no word kept yet: at most one per node, revoke or succession, and thing. So to put somebody out from behind an actor costs one vouch on each thing written as that actor (spec/actors.md §5.5; `counts::an_account_of_many_things`). Both travel with every unit that needs them as evidence. issues/zero-growth.md, issues/revoke-list-cost.md.
- **Hostile role commits**: every reader keeps and logs a revoked admin's backdated ones whole, and no cap applies. issues/resource-limits.md.
- **Pending copies** that a source keeps showing. issues/resource-limits.md.

## Grows with role history
Inherent while the grants' history must be judged from scratch (spec/commits.md §2).
- **Grant writes** in `roles.0` are never compacted: about 3.7 KB each, a signature of 3.3 KB in it, and over 4 KB more with an inner author, plus the list of a lowering. A node that starts holding a thing fetches and judges all of them.
- **Rotations**: each stays as a header for good, about 3.6 KB with its signature and as much again with its inner author, and one that does not count (the losing side's of a fork, a revoked writer's) as its record and the names of its seals too. Another's records, seals and history go once a newer key carries what they did (spec/keys.md §9), so a thing holds its last keys' seals, over 1 KB per reading actor. A key stays while a held write under a key that never counted names it.
- **Successions** of an actor's keys: for good, about 17 KB each with three keys, a signature and an inner author, and what it tells: over 1 KB per actor behind it and level, and its causes whole.
- **Seeds** on the thing behind an actor: over 1 KB per actor granted there and level at each succession, and 32 B per replaced key for read. What could go of both: issues/actor-aspects-grow.md.
- **Secrets opened**: one row per key of a thing read.
- **Role commits that apply nothing** (written beside a lowering, or on a fork's losing side) are held whole, logged and served, where a part could have applied (spec/validity.md §1.9): a later arrival may make them count.

## Grows with something a user chose
- Accessible history: every body, plus a row of about 80 B per replaced one. Signals are history from the moment they are written.
- A revoke that says retain: the copy at the revoked node.
- A replaced setting (`retention^.0`), one body per change by an admin, while the aspect has had history since.
- Lasting headers (spec/history.md §8): about 3.6 KB per permanent delta purged, a signature of 3.3 KB in it.
- Purge requests: the header and its `purge.0`, never compacted (spec/history.md §8 Reaches every node), at every node and under every unit of the thing: about 3.7 KB with its signature, over 4 KB more with an inner author, and 90 B per commit named past the first, whatever is purged, for good, also once what they name has ended (issues/zero-growth.md).

## Grows with what is held, and leaves with it
- **A commit's header and record**, its signatures in them (4 to 8 KB, notes/thing-cost.md), stay after its bodies drop, until the commit is forgotten (spec/history.md §12): content goes once a snapshot covers it; role, creation and purge commits stay. The first commit of a thing and its record stay while the thing is held.
- **Key units**: the record and every succession of each actor that has or had a role on a held thing, one step and no further, kept while the thing is held (spec/sync-judgement.md §2 Key units). It grows with how often the actor's keys were replaced. Bounded only as those who hold its keys are: issues/resource-limits.md.
- **What a succession tells** (64 KiB, or to a power of four above, up to 4 MiB): held by all who sync the key unit while the set it gave is current on some line, so one of each actor beside those of a fork.
- **What a node opened of actors**, behind them: a row per role commit that hides seeds or names, one per seed (about 80 B), and one per commit that says who made it (about 130 B).
- **Per unit**: a head row, the log's head, how it is held, a moved-at row: about 300 B in all.
- **Per peer**: one record, within `RECORD_BUDGET` (256 MiB, the least recently used evicted; a forgotten record is a first contact), with how its last 8 incarnations ended.
- **Per held entry** in the node log: 154 B, one however often it changes. A deletion's rows, about 310 B, last `TOMBSTONE_LIFETIME`.
- **Counted bodies** (notes/engine-refs.md): a row of about 80 B per held fire of a durable signal, and per held body of a thing whose history holds its targets, beside 4 to 8 KB a small commit, and what each references. One that references nothing has it too: it says the body was read, so an open reads none.
- **Expired and purged parts**: a row of about 33 B each, until a snapshot covers them and the commit is forgotten.
- **Whom an entry at a blind store counts to** (`store::rows::Charge`): some 200 B beside each, and a sum per key that stamped; they go with the entry and its tombstone.
- **What `osis-chat` has shown** (notes/chat.md): about 100 B for each of the newest 512 messages shown of a chat, on the node root, until the chat is left.
- **A superseded body at a blind store** stays until somebody who may purge it holds a snapshot covering it.
