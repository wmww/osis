# Nearly every write costs a new root
> Summary: An app's write shreds rows that only grew, so each commit replaces the root key: three disk writes for one, and slow where the root sits in hardware.
> Priority: low
> Tags: store, sync, performance

A landing that shreds writes its rows, the root, and the old rows gone (notes/local-store.md, Landing). In ordinary use two of three do. A node alone that writes a new key 100 times replaces its root about 100 times; so does one that takes 100 commits as they come. Catching up on 200 at once costs two or three.

- **An app's write**: nothing goes, but three of osis-sync's rows change (`put_usage`, `name` in core/sync/src/store/entries.rs). `U/` (usage) and `M/` (a blob's row) only grow, and `u/` (units by use) moves its key, which counts as a removal.
- **A peer's report or a cursor**: the entry (`E/`) and the peer's record are written anew (`Transaction::record_store`, `record_put_row`).
- **A close** removes the session mark (`SESSION`, core/osis/src/handle.rs), which tells nobody anything: one root a close.

Direction: a rewrite shreds only where the old value tells something the new does not, as the trust record does (`Kept::within`). Usage that grew loses nothing, and the next that falls shreds every version before it. `u/` is read for units kept in a blind store alone, so only those need it. Of the peer's rows, say what an old cursor or stamp tells before sparing it.

Beside it: a purge in a paged sequence shreds its pages, but rewrites its placement rows (`put_place`) unshredded. They hold no content, only which session wrote how many elements. That transaction shreds anyway, so it would cost nothing.
