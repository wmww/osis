# A writer's Delete can be replayed at another blind store
> Summary: A delete's signature names the unit, the blob and the path, and not whom it was sent to: a store that took one can send it to any other store of the unit, as long as its signer writes there.
> Priority: normal
> Tags: security, sync, spec

Found by reading `DeleteItem::digest` and `Store::take_delete`; not run. A writer deletes an entry at a store only once that store holds a carrier of what the entry carried (spec/sync-judgement.md §4 Deletes). Replayed at a store without the carrier it takes the only copy there, until a node holding it logs it again. The store that replays it has sync alone, against spec/sync.md §2 Unread data.

Direction: sign a Delete as a connection proof is signed, over the sender's side, the receiver's Hello challenge and the listener's transport key (`proof_digest`), besides what it names now. It is signed as it is sent, so nothing stored changes.
