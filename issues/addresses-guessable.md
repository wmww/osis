# Unit addresses are predictable from the tid
> Summary: A unit's address is `kdf("address", tid)`, which anyone holding the tid computes, against spec/crypto.md "Nothing guessable" (no identifier on the wire predictable without a read key); Wants then tell every peer with a record which tids the node is fetching (a link's target, say), and a peer within an open covering a stub, or that named its thing, confirms a stub statement naming it by its tid.
> Priority: low
> Tags: security, sync, crypto, spec

A face of issues/keeper-learns-past-promise.md.

Cause checked by reading the spec. Unit names were tids in clear before addresses, so nothing new leaks, but the property as written is broken. Either key addresses with something a stranger lacks, or state in spec/sync-store.md §2 What a sync holder learns (and spec/crypto.md) what an address shows.
