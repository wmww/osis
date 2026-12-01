# What a node pays for holding many sync IDs
> Summary: Every independent thing has a sync ID and a node holds one per independent thing it reaches, so work per sync ID held at a reconnect or a first sync grows with the wrong thing. An idle reconnect is flat (core/sync/tests/it/idle.rs) and a first sync fetches each blob once in a bounded number of round trips (first.rs). Left: opens' filter reload, fixed rows per input, step verifications and store rows per member at a first sync.
> Priority: normal
> Tags: sync, engine, performance

Counts at n and 10n shared sync IDs: core/sync/tests/it/idle.rs (an idle reconnect's bytes, judgements, members moved, store rows) and first.rs (a first sync of a root with n members); the ignored `idle::probe_counts` prints every counter. A first sync's round trips are counted from 2 members: with one, no blob is carried under two members' sync IDs, which costs two Fetch round trips more from 2 members on, flat after.

## Left
- **A commit with a copy per unit**: an account's chain commit is certified in every unit the account holds a role in, one certificate-copy blob per distinct cut (spec/permissions.md §4), so its blobs grow with those units. Read's per-(S, body) row of its blobs (`Live::blobs_at`, `derive_blobs_at`) walks every blob of the commit (`commit_blobs`) for each S, and moves with each one added: granting the next thing costs O(units the grantee's account is in). Seen in osis-sync `growth::granting_costs_read_what_the_grant_changed_*` (ignored here): read's store rows per round grow about 90 a round there. The walk wants S's own blobs of the commit (entries, tombstones, what S's sources show) without listing the commit's; no per-(S, commit) index exists.
- **Per round, with the sync IDs still read** (the grantee's stranded ones, kept while their fires are): `flows::retake` judges each actor listed (`Waits::untaken`) at every call; lost access, credentials and `inbox: stranded read` re-read whole permission timelines per S; `perm: roles walked` and `life: KEM key due` grow too (osis-sync `growth::probe_counts`, `OSIS_GROWTH_ARM=declined`).
- **Opens' filter reload**: a record's peer filter is dropped while no connection holds it and read whole at its next take (`records::filter_values`, O(filter rows), a filter holding every shared S's credentials). Keeping it costs up to 2^22 entries per record in memory (notes/sync-opens.md, Durability): a decision, unless the filter is kept or tested without being read whole.
- **Fixed rows per input**: `Store::next_wake` scans one row of each of four time indexes and the log's next due at every handled input. A kept next wake (updated where a time row or the log's due is written) makes it O(1); a store change of its own.
- **First sync, per member**: about 22 step verifications (`verify: sync step`; a member's sync ID has one or two steps: who verifies them again per message is not established) and about 2,900 store rows read (read and streams most); whether any is per member squared needs a third size.
- **The first reconnect after first contact** re-tests every credential and sends whole filters (spec/sync-opens.md §3): O(shared sync IDs) once per contact.
- **By design**: a member's keyset is fetched under the root's sync ID and again under its own (per-sync-ID copies, spec/sync-judgement.md §1); its size is A5's (cards). Certificate copies are logged under each member's sync ID at a grant (per (commit, thing), notes/evidence-derivation.md): recount.

## Still to count
- Making n at once (sharing a tag of n notes): a keys commit and a sealed secret per holder each, a genesis step each.
- Removing one reader from a thing holding roles on n others: each of the n rotates (spec/permissions.md §3 Required rotation): commits, bytes, steps per store, what each remaining holder fetches.
- A first sync through a node keeping the closure unread only; a first sync interrupted and resumed; start-up and the closure walk, each at n and 10n sync IDs.
