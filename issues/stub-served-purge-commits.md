# A stub is served purge-request commits it cannot use
> Summary: A stub is shown a thing's role entries (spec/sync-store.md §6 Role entries), and purge-request commits are role entries so a node keeping the unit in a blind store exempts them from caps and judges deletes by them; a stub never needs them (a purge request names no role-class aspect) and usually cannot open them (they go under read). Design question: split them off at the cost of a second signature domain.
> Priority: low
> Tags: sync, spec

**Now** (spec and code agree): `Engine::role_entry` counts a blob of a role commit, of a commit carrying a purge request, or a record blob; osis-sync `streams::serve::shown` shows a stub member those alone, judged by the stamp's domain where the server keeps the unit in a blind store. So a stub of a thing with much purged content holds every purge-request commit on it, stamped, unopened, for as long as the purge request is kept (spec/history.md §12 Forgetting).

**Why it is so**: a server keeping S in a blind store can tell a role entry only by its stamp or deposit signature's domain (`"osis v1 role entry"`), and purge-request commits need that domain to pass the caps at such a server.

**Options**
- Keep it: one domain, a stub stores some unused entries; the cost grows with purges on the thing, not with the stub's own use.
- A second domain for purge-request entries (wire change: spec/crypto.md §2, spec/wire.md stamp and deposit item): a stub is shown role commits, the blobs they link and record blobs only. One more case at every stamp and deposit check.
