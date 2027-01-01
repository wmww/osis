# A commit's header shows all it wrote to a reader of any of it
> Summary: The signed header lists every thing and aspect a commit wrote, and every copy carries it whole. Two proposals: per-thing headers, and a purge request in a commit of its own.
> Priority: low
> Tags: crypto, data-model, sync, security, api, tess-call

Asked of Tess in issues/blind-store-learns-past-promise.md.

**Per-thing headers.** The header keeps the commit-wide fields and, per thing, the hash of its **entry** with a random salt, sorted and padded to a power of two. The entry (tid, aspects, purge items, salt) goes sealed with that thing's copy. To check: every rule that reads another thing's part of the same commit. Open: a hostile writer can put in two entries for one thing, so readers given different copies read different writes and no one sees it. An equal tag per entry would show it, but lets anyone with a copy who knows a tid test whether the commit wrote it.

**A purge in a commit of its own**, which per-thing headers would make needless. A purge request goes to whoever holds the thing, an actor granted without history among them (spec/keys.md §10 A purge request), with the header naming all else the commit wrote. Alone it names only what is purged, and the rule that it is a body apart (spec/sync-judgement.md §1 Bodies) goes. **For Tess**, the cost: writing a value and purging the old one become two writes, one of which others may see first. `purge_on_replace` covers the common case.
