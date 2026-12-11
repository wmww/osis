# A removal's list is capped, scanned too widely and read whole
> Summary: A frontier is bounded at `MAX_LIST_BYTES` (about 1.97 million commits at 34 B each), past which purge requests lose their right and some removals cannot be written; its writer scans every held commit on everything the target reaches, once per author in scope; every reader loads it whole into a map kept for good. Direction: no bound, looked up by seeking in the linked list; the writer looks up by thing and author.
> Priority: normal
> Tags: engine, perm, performance, spec, tess-call

spec/validity.md §1.7 Frontier, Bound; issues/spec-rewrite.md item 7. Counted from code and read from spec; nothing run.

## Today
- **Writer**: `frontier_and_requests` walks every held commit by any author, on every aspect of every thing the target reaches, once per author in scope: the whole reach's history times its authors. Removing a key lists every commit that key signed on everything the thing reaches.
- **Reader**: `Header::resolve` reads the whole list into memory; osis-perm puts every ID in `Facts::named`, rebuilt at every open and kept. The walk looks up once per part put in question, content once per delta.
- **Kept**: every node holding the removal keeps it whole for good, those holding it only as evidence too; each later cut of the hop lists everything again, so k rounds of remove and re-grant cost about k times the history.

## The direction
- A frontier has no byte bound. Above `CHUNK_THRESHOLD` it is already a chunk tree recording lengths, and IDs are a fixed size: a reader checks it is sorted once, streaming, on arrival (the removal stays pending until then, as today), keeps its blobs while it holds the removal, and looks a commit up by seeking (spec/wire.md §6). No wire change.
- Deletes §1.7 Bound, `receipt::fit`, `list_bound` for frontiers, the remover's addenda for left-out content (§2.4's last clause), the purge-request leave-out. Adds a streaming check and a store-backed lookup; `Facts::named` goes.
- The writer looks up by thing and author.
- Every copy still carries the list whole: validity is a function of held commits, and a node passes on only pages it holds.

## Left
Bytes are unchanged: 34 B per listed commit for good, k times over for repeated removals; whether that counts as work in proportion to the change is the cost question below. A list in proportion to the change was studied and is not worth building now:
- counters fail: once a commit is forgotten everywhere, its removed writer signs a new one on the old counters (`removed_writer_forging_into_covered_counters`), and role commits and snapshots have none;
- a hash-chained tip per (author, thing) with listed gaps survives equivocation and backdating, but checking a commit needs chain headers forgotten exactly where bodies are dropped, and every commit pays a header field for good;
- a digest of the ID set is sound, but its proofs are the pages.

## Question for Tess
Asked once with the cost group: issues/work-grows-past-change.md (Question for Tess).
