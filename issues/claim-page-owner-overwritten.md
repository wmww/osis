# Any entry naming a blob as its claim page takes over that page's owner row
> Summary: The claim index keeps one owner per claim page (`i/ s p`), written by every indexed entry whose verifying block names `p`, whatever its key; a later entry naming a real page of another commit replaces the owner, so that page stops counting as its commit's (a late page wakes the wrong entry, an outdated member is refused the page of the re-seal boxing it).
> Priority: normal
> Tags: sync, security, keys-rethink

A block verifies under its own embedded sync key, so anyone getting one entry into S (a writer, a depositor) can name any blob as a page. Serving is safe (`claims::page_carries` checks the page is a claim page bound to a sync key the owner holds a block under), but the overwrite denies the real owner. The owner row could be keyed by (page, owner) or written only by a block bound to the page's own sync key.
