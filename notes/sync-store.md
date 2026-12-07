# Sync: store
> Summary: osis-sync's `store` module: the one ciphertext store per node, own and parked entries, blobs the engine makes again, caps, bounds on what peers make it keep.

Spec: spec/sync-store.md §5-§6, spec/sync-streams.md §3, spec/sync-deposits.md §1 Deposits, spec/sync-judgement.md §4 (stand state). Code: the module docs of core/sync/src/store/mod.rs (what it owns, one transaction per operation, stamping), entries.rs (what differs by part), rows.rs (row layout), cipher.rs (the engine's door), follow.rs (what it follows, parking, carriers). Overview: notes/sync.md. The underlying store: notes/local-store.md. Why one shredding store: notes/sync-reasons.md, Nodes.

**Principle** (with the rest of the shape: mod.rs's doc): one store of ciphertext per node; every operation one transaction, every row change stamped. What a peer makes it keep is charged to that peer.

## What it owns, beyond mod.rs
- Tombstones are indexed by blob too (`tombstoned_under`): read's forgetting asks whether a delete of a commit's blob is recent under any unit.
- A repair's freshly encrypted blobs are linked only by the repair, so a source deleting one refuses it.
- **Rows other modules keep** on a peer's record (`record_put_row`, `record_put_wide_row`), one tag per owning module (`store::rows::tag`); they go with the record, a unit's also with the unit. `with_tx` gives other modules a transaction (`with_tx_in` either part).
- **A source's rows** (`store::source`): one mechanism for what a source keeps of S whatever the source: a record's durably in its rows, any source's in the memory part (gone with the source, S or a restart). Users: streams' `Known`, the stands and deletes seen (aging out after `TOMBSTONE_LIFETIME`), room marks (notes/sync-streams.md, Refusals, full and room marks).

## Two parts, one rule set (`Inner::ram`; entries.rs)
`Inner::find` says which part holds an entry, the blob's class which part takes a new one. Beyond entries.rs:
- An ephemeral entry's charge goes with its source, never to an `heir`; the caps differ (`make_room`: S's entries/bytes and the durable total, kept counted in `Env::total`; S's bytes and the memory total, summed); a durable entry may wait for its bytes, an ephemeral one is taken with them only.
- Head rows, the node log, records and every other row are the durable store's alone, so a read of the head or a peer's durable charge (`source_charge`) always opens the durable store.
- Heads are kept parsed (`head::Heads`); the row keeps beside the head the write keys of the head served before it: what code 9 (a superseded key) is told by.
- Not the durable store's own memory overlay: the engine's suspended transaction (`CipherStore`) may hold no memory rows (`Transaction::suspend` refuses them), and in memory mode that store still writes its node log, records and `changed` rows durably.
- The memory part's writes (log events, feeds, charges in `Memory`) are not undone when its transaction fails: nothing assumes a module's memory survived a store failure, which closes every connection and restarts the modules (notes/sync-driver.md, Failures).

## Entry rows (rows.rs)
An entry is one row (`E/ s b`, `EntryRow`) holding only what nothing else here gives: its wrap, stamp, flags (held elsewhere among them: spec/sync-status.md §2's record, kept while the entry is), its prefix expiry where it has one, its stamp verdict and its sources. Its class is its part's and its size its blob's (`entries::stored_len`, so every change of a blob's length here recounts the entries naming it: `bytes_arrived`, `unmade`). A blob's row (`M/ b`, `BlobRow`) names the first unit whose entry names it and, where the engine makes it, its length; only further units take an `X/ b s` row. Claim keys (`claims.rs`) are kept only for an entry whose blob carries claim blocks.

## Blobs the engine makes again (notes/slim-design.md B)
- A commit blob the engine keeps a seal of (`BlobOf::seal`) has no bytes here: `CipherStore::made` (after the engine's store commits, noted with the releases) drops them and writes the length into the blob's row, so its entries stay servable (`entries::stored_len` is a blob's length either way). Every reader of a blob's bytes goes through one door, `store::blob_bytes` (`Engine::regenerate` first, then the kept bytes); streams' `Ground::bytes` and deposits' `Judge::bytes` are that door behind their traits. Presence checks read `Store::blob_len`.
- `CipherStore::unmade` (in the engine's transaction, before its store commits, as holds are) gives the bytes back, made a last time, wherever an entry names the blob: the engine calls it before what made the blob changes (a part leaving the record, the record or pending copy going, the row going). A seal of a blob nothing names goes without bytes (`Engine::unnamed_blob`; `made` of an unnamed blob feeds `unnamed_feed`, so a fresh encryption never logged, a Want's answer, keeps no seal). The length is the engine's to remove: an entry arriving between a blob's last entry going and the engine hearing of it finds it and keeps no bytes.

## Own entries
A commit the engine forgets other than by lost access (`sync::bodies::forget`) hands each of its blobs to the door (`CipherStore::forgot`) after the engine's store commits, noted with the releases so a crash finishes it at the next open; `forgot` drops the node's own entries of the blob under every unit, untombed. Lost access keeps the engine's blob rows, so its own entries stay, parked, and open again when access returns. Peer entries are left to read's judgement.

## Parked entries (`follow::Parked`, `Awaits`)
The store's form of the one parking rule (notes/sync.md, Arriving early); what an entry awaits and what opens it: follow.rs's `Awaits` and `Parked` docs. Beyond them:
- An entry awaiting S's read secrets opens again too as S's thing comes to be held whole: a commit thrown out as outside the node closure before S's thing entered it is never pulled again, since its blob is held. An own certificate blob, naming no commit, waits for nothing.
- Awaiting a thing's secrets (`Engine::blob_awaits_secrets`, notes/whole-commits.md Sealed sections), for example: a sibling's account rotation, whose seed's section sits under the removal's D epoch, established only once the rotation's header and list count; an account rotation's part on the account, opening only from D's units; a commit held from a certificate copy under another unit, whose full blob under a link's K holds the target's `created.0` sealed under the target's secrets (the redeemer's join waits on that record).
- Found by the entry feed (which reports removals, so a gone entry unparks), by `follow::Awaited` (each way: `Engine::commit_feed`/`unheld_feed`, `pending_feed`/`unpending_feed`, `blob_feed`/`unnoted_feed`: e.g. a commit held by another unit's entry of its blob, its part sealed, whose entry here then awaits that part's thing; a released holder's keying commit its readers judge must-hold, whose entry names no commit and waits for S), and by one pass over S's entries when S becomes read (a raise from kept unread needs nothing more: spec/sync-judgement.md §6).
- Not parked: a held commit's part opened on a thing not held whole. The engine names such a commit for redelivery as the thing comes to be held whole (`Engine::take_redeliver`; convergence piece 2 replaces it, notes/convergence-design.md); parking it here would make what an entry awaits move with the closure, which no feed of the store's follows.
- Only the entries parked under a value open again when it moves; a pull anew of S opens every parked entry of S. One that gives something held goes off its peer budget. A thing's key opens nothing at its first settle unless it names a secret, so a part on a thing the node reads nothing of costs a set entry, never a reopen. Pending commits are the engine's to re-examine (notes/sync-facade.md Pending).

## Served heads
`follow::charge_unvouched` (doc comment): a stamp vouches only under S's served head, so at a start and each head move each peer's stamped carrier not verifying under it is charged to its bringer (`EntryRow::brought`, kept for every uncharged peer entry, passed on by `gone`). An honest rotation drops nothing within budget. O(entries of S) per head move.

## Carriers (`follow::Carriers`, doc comment)
The engine keeps a loose record only while a store entry names a blob carrying it, and a pending copy only while carried (notes/node-closure.md, Pending carriers). A blob unnamed also drops the loose records and lists only it carried (`forget_carrier`). A body not kept (past its peer's budget) is released at once (`streams::Ground::unkept`).

## Time
`settle_at` expires entries (no tombstone, no event), ends tombstones and aged stand rows after `TOMBSTONE_LIFETIME`, sweeps the log's deletion events, and lets the unread unit using most give way past the total cap.

## Caps and policy
- `Policy::from_caps` reads each value from `caps^.0`'s `policy` by field name; per-thing caps replace `entries` and `bytes`.
- Caps apply to units kept unread only, but `memory_bytes`, which also bounds what a reader holds of S's ephemeral commits (`memory_room`; a held one's blob counts at `Engine::memory_charge`, at least its bytes, under every unit an entry of it is under, keyed by blob: `set_memory_charge`). Role entries count toward none.
- A memory-part entry or tombstone counts everything it holds there (`entries::overhead`), so the memory caps bound what the memory part holds; durable ones count `ENTRY_OVERHEAD`, an approximation of disk. Uncounted: issues/resource-limits.md.
- The deposit budget is the policy's raised to `osis_proto::limits::deposit_budget` for the head claim keys' count.

## What peers can make it keep
- **Tombstones**: a Delete of an entry not held writes nothing, so tombstones never outnumber what was held.
- **Stamp verdicts** (notes/engine.md, Signature verdicts): an entry's row keeps `vouch` (`rows::Vouch`: the write key the stamp, over the row's wrap, verified under), checked once where the entry enters (`log`, `take_stamped`, `take_stamp`). Every later check goes through `Store::stamp_under` or `head_vouch`: the kept verdict answers when it names a head write key, else the stamp is checked and nothing kept (a write would stamp the row and move its readers). A verdict stays only with the wrap and stamp it was made on; it counts only while the head bears its key (spec/sync-store.md §6: a stamp counts while its epoch counts), so a head moving back to a key finds the verdict standing. So each stamp is checked once per node per key; a head move to another write key checks each carrier once more.
- **Peer budget**: unstamped entries a peer brought count against its budget. A peer's stamp not verifying under S's head write key is charged as unstamped (and replaces no stamp held), so a forged stamp floods nothing. So what one peer makes pend in the engine is bounded by its own budget and never evicts another's.
- **Inheriting charges** (`gone`, `heir`): at a connection's close, a record's drop or eviction, or a start, each durable entry charged to the peer (and each it brought uncharged) goes to the first peer record, in record ID order, that holds it present (`known`: osis-store `records_with_row`) and whose budget it fits; else the entry goes. A record inherits only what its stream lists, the charge fetching it from that peer would have made, so a hostile peer fills an honest one's budget no more than by giving it junk to relay. Why inherit: a duplicate keeps its first bringer's charge, so a stream that passed the entry (the survivor of crossed dials, spec/sync-opens.md §3 One record per pair, or any other peer) would never bring it again. Not inherited: by a recordless connection (`heir` reads records' presence alone; a connection's charges go when it does); ephemeral entries go with their source, relisted at the next join and living at most their drift window.
- **Deposits** per unit by the shared deposit budget (notes/sync-deposits.md).

## A reader's store of S
Its served head is the one its engine judges (`head::serve`, from `follow`'s `heads`).

Its own entries plus those it pulled:
- one that opened to a commit held here (`Opening::Held`) is kept as it came, so readers pass the writer's blob on and encrypt afresh only where spec/crypto.md §5 requires. Charged to no one when it brought something new; a duplicate of what is held is charged to its bringer unless stamped, so a reader's fresh encryptions of held commits fill only its own peer budget;
- one that did not open, or opened to a commit pending in the engine (`Engine::pends`): streams' `take_body` logs it as the commit's carrier, charged to the peer when unstamped;
- a pulled record or list blob is kept as it came (judged by read's `cert_blobs`); a pulled piece is taken and not kept (`Opening::Taken`).
