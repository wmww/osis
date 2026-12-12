# Engine store records and the persisted index
> Summary: What the engine keeps in its encrypted store (record prefixes, aspect units and tables, the rebuildable `node/*` index) and how an open uses them.

## Principle
The commit records and local records are the truth; every `node/*` table is an index, a function of the held commits that a rebuild must give, so a store whose index fails to read is rebuilt, never repaired. A fast open derives from the index; the role walk is derived state rebuilt at each open.

## Local records
Layouts are in `engine/records.rs` and the module each names. A map of the prefixes:
- `c/` applied commit records (a head with what this node holds of each part, the header's linked lists, then the blob: a held header is whole in its record, so no open reads list blobs); `t/` creation records; `seed`, `hlc`, `blobseq`, `trigger`.
- Retention (notes/engine-retention-history.md): `v/` gone list, `w/` leftovers, `p/` `pn/` purge requests, `z/` lasting purges, `ro/` re-snapshots owed, `f/` forgotten `ts`, `fn/` forgotten names, `cv/` a forgotten coverer's covers, `fl/` freed links, `dt/` destroyed things, `x/` `xc/` timers, `hr/` `hf/` history rows and cursors (notes/engine-retention-dating.md Rows).
- Validity and keys: `o/` commits voided by overlapping sessions, `um/` unmakings, `g/` keyset parts, `k/` opened epochs (written from what the transaction changed in the index, never by hand; never re-inferred), `ou/` epochs another's parts were opened under, `cs/` owed read floors, `b/` boxes kept sealed by forgetting, `T/` `K/` timed losses and kept copies (notes/engine-lost-access.md), `cl/` boxes the node's claim reached.
- Other: `d/` local schemas, `u/` API records, `sides` (notes/forks.md), `i/v` the index's rules tag, `pi/` a paged part's page index, `pc/` pending carriers, `sg/` `su/` `se/` sync-only excerpts and claim-given sync secrets, and the tables kept for sync (notes/sync-facade.md).

Other store kinds:
- **Aspect units**: the state; a unit exists exactly while its aspect has a state, so a key scan lists a thing's aspects. Snapshot grammar with pages inline, a paged skeleton, or a commit ID (the state as that commit's part in its record: notes/thing-cost.md, States stored as their body).
- **Aspect tables** (notes/engine-paged.md): 0 state pages, 1 paged maps and sets by key (a rebuildable superset, keyed hash under a salt from the node seed), 2 a paged sequence's placement, 3 the held writes (`osis_crdt::PagedRows`, notes/engine-retention-dating.md).
- Counters are memory overlay rows only (notes/engine-apply.md Counters); pending and parked commits; blob ciphertexts.

## Index tables
Rebuildable `node/*` tables (`engine/index.rs`). The index check's rebuild must give every row.
- `node/metas`: per commit what this node judged of it, never what its header says: a byte per part (valid, rotation role, missing, whole, miskeyed) and each thing's decided path in a split commit. Every judgement input from a body is in the row, so a fast open judges a held part as the running node did.
- `node/perm`: per role commit, perm's reading of its held `roles.0` parts, a pure function of the commit record written whenever the record is.
- Others: boxes, epoch intros, keysets, retention, snapshots per aspect, addenda, and the reference index (notes/engine-refs.md).

## Open (`apply::load`)
- **Fast open** under a matching rules tag (package version and a hash of the engine's and its osis dependencies' sources): reads record heads and decodes each header, the index rows and perm's inputs, reading no blob (the validity and purge rights tables judge each held commit once after it, agreeing with the persisted flags and grades: notes/verdicts-design.md), then runs the sweep (`flows::reopen_all`) reading each `secrets.0` state whole over the persisted epochs.
- **Rebuild** once, re-judging every delta and writing the index, when the tag differs, the index was invalidated, or a row fails to decode. Damaged bytes never reach decoding: the store's AEAD makes them an open error. The sweep runs only after the re-judge: until it re-derives a removal's grant writes the removal removes nobody, so the node's own boxes on a thing it left would give back what it dropped.
- Perm's held set reads held commits only; a forgetting gives the timeline its change once after all its commits (once per commit cost O(commits × component)).
- **Headers** stay decoded in memory for the engine's life: the view (the bulk of a header) is needed at open anyway, so a row holding it would store the header twice.
- **The role walk** is built at each open over a memory store from each commit's reading.
- Cost: an open is O(commits): every header and the role walk (issues/perm-eval-cost.md, issues/long-aspect-cost.md).
- Test: the debug index check (`Engine::check_index`: an open and a rebuild equal the running node, sweep included; notes/test-harnesses.md Debug checks).
