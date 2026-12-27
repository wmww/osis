# Deletion: expiry, purge, destroyed things
> Summary: What each kind of deletion promises (erasing or reclaiming storage), why an expired or purged write leaves no effect, who may purge and when that is judged, what a destroyed thing leaves, what a later removal undoes, rejected rules.

## Two purposes
Every mechanism is one or the other.
- **Erasing**: purge and expiry. The data is gone at every node that receives the request, and a late copy never brings it back. A marker is allowed where that needs one: a purge request is kept; expiry needs none, as the time is in the commit's own header.
- **Reclaiming storage**: history leaving, purge on replace, and releasing a thing. Nothing builds up, so they leave no trace. In exchange the data may come back from a node that still holds it. A mechanism that reclaims must never write a lasting record of what it removed.

An app that needs data gone for good purges or expires it. The word for a thing leaving is "release"; "drop" is the engine's word for bodies.

## Gone writes
A write lives by its own delta. At its expiry or purge all the delta's writes go and nothing else does (spec/crdt.md §4.7). What they had replaced reads again wherever a body holding it is held.
- An element whose creation is gone is not created. In a sequence, what was anchored at it moves to the end. Weak support for heavily edited text was preferred to an exception (Tess).
- It is judged by clock and requests, never by what the node holds. So a node that never held the body reads the same.
- Each delta of an undo that copies back an expiring value must expire no later. Only the writer checks that.

## Who may purge
- Each delta says who may purge it: admins only (the default), its author too, or any writer. **No set leaves out admins**: otherwise a writer could fill a thing with content nobody can remove.
- **A purge request is an edit.** It counts exactly where a delta needing that role, along the path the request states, at its time, would be valid. So it stands and falls like any edit.
- Keep-at-least binds compaction, never a purge.
- A purge also removes the write from every snapshot carrying it, or the compactor's copy would outlive it.
- **The request stays whole** at every node and store for good, or one that was away reads the value on. **Lasting headers** (spec/history.md §8) are apart from that: a purged permanent delta keeps its own header for good, so that history lists it as purged at every node, new ones included.

## A purge follows the role timeline
When a later removal takes away the request's right, the purge falls, and the body comes back from any node that still holds one. Where every holder had erased it, it is gone.
- Rejected, **erased stays erased where applied**: two nodes with the same commits would read differently for good.
- Rejected, **never cut**: a removed key could then erase anything by backdating a request. "Gone means gone" and "a removed key erases nothing" cannot both hold, and osis chooses the second.
- Rejected, a settling time before deleting: no value is right (notes/arbitrary-values.md).

What users can see of this:
- A delete by someone later removed, which the remover had not received, is undone.
- That holds even where a third writer had received it, unlike for a message: addenda do not yet vouch for purges. There is no reason for the difference. The fix is modelled and not built (issues/addenda-gaps.md).
- Until it is removed, an admin key can delete for good anything it reaches.

No purge case is harder than content: every pair of histories nobody can tell apart here is one of plain content, or a fork between admins. The rules are checked by roles-model's purge worlds (`src/paths/purge.rs`), whose controls each fail. How the engine does it: notes/engine-retention.md.

## Creation records
**A node applies nothing it cannot judge.** A part whose record or path is not held waits (notes/pending.md). Its boxes are opened all the same, for reading only: a box proves itself by what it opens, and it is how a grantee reaches the unit whose only key is in the grant.

## Destroyed things
A thing ends at its record's expiry or by an admin's destruction (spec/history.md §11). A disappearing message is a thing that expires.
- **Judged by the record and the role commits alone**, as those are what everyone with a role there gets. The commit that made a thing does not reach one granted without history, and says nothing about whether the thing stands. So who holds the record may write.
- **Only admins destroy**, judged like any purge. With the choice left to whoever made it, a writer could destroy an admin's thing. The mint admin has no special right: a removed one could destroy it for everyone.
- Nobody writes a thing after its destruction, except role commits, a destruction among them. Those are held whatever their stamp, as they decide whether the thing is destroyed: dropping them would make the answer depend on arrival order. Alice destroys M; Bob, not having heard, destroys it later. When Alice's request falls with a removal, Bob's must still stand.
- **What remains**: the record and its role commits, destructions among them, for as long as the thing is held or needed. Releasing it releases them. Keeping a tid for good was rejected: it grows with what was destroyed.

### Things relying on a destroyed thing
Authority that passed through it stands as its history says. Records are identity.
- So its role history travels with whatever relies on it, and so do its record, with its expiry, and every destruction. The commit that made it does not: the first commit of a thing may name others it wrote, and a permissions unit is open to anyone. A destruction is a commit of its own for the same reason.
- Keys through it end at the next rotation of what it held roles on, as after a removal.
- Cutting the authority as well was rejected: past writes need the same history anyway.
- What only its references held is released without notice.

There is no delete call. Undoing a creation removes the reference and leaves the thing live. `Osis::destroy` or an expiry destroys.
