# Handoff
> Summary: For the next coordinator: what is in flight, reviews owed, what waits on Tess. The route is notes/priorities.md (First); standing rules are notes/agents/coordinator.md and notes/principles.md. Written by Tern.

## In flight
- **Keys through holding**: tern-holding-1 landed and reviewed (7ed993231b to e84d406a7c). tern-holding-2: sims fixed, told-grant tests done (5 bugs filed as issues); issues/inbox-names.md next. tern-holding-3 landed and reviewed (65c3eeaef2: KEM keys on every keyset of a holder). tern-signals-out landed, reviewer owed: a removal reaches the writers of what its holder reads as the holder's new keyset (sync `grants::a_removal_from_a_reader_reaches_the_writer_*`), so signals are fired by writers only and a stranded node reports by Stranded message alone; left open: issues/left-out-holder-waits-for-a-writer.md, issues/deposit-seed-outside.md. Later: the dogfood cut-over (tools/dogfood-member.sh still calls removed contact commands; touches the live channel, so with Tess).
- **Sync ID = tid**: model passes (scratchpad, being moved to core/test/tla); tern-syncid-1 landed and reviewed (125512d3e0, ec9e685764: sync ID = tid, no genesis; model in core/test/tla/syncid). tern-syncid-2 landed and reviewed (e0a3498191 to 61fac251ec: stores hold role entries and judge steps). tern-syncid-3 landed (0f2c361b1c: role entries giving nothing held charged to their bringer; 6d8a89b3d5: sync holders open only the thing's own roster and evidence), reviewed. The sync-only cut stays (it is the stub of a thing a unit only syncs). Left: the stamp-at-revert test, then no bare-name answers, the deposit key, the rename (issues/sync-id-is-tid.md).
- **Cleanup**: status notes, process docs, issue triage, studies, decision layering and large-note slimming landed and reviewed. Terms sweep landed. Keys notes and agent prompts (notes/agents/) landed and reviewed. Next: spec slimming after the design lands.
- **Readers keep only what is valid on their side** (issues/role-entry-storage.md): queued after tern-signals-out.

## Waiting on Tess
- spec/requirements.md wording for keys through holding and sync ID = tid: issues/requirements-wording.md.
- Two proposed CLAUDE.md Notes lines: a note states the design and git records who decided it; state, owed and open lists live in issues.
- Every other question is an issue tagged `tess-call`.

## Not to build
- A role or relation giving one thing standing to find another, and a request/accept exchange for first contact: both dropped.
- Outsiders verifying a thing's keys or steps without reading it (trust-first-seen lets a stolen admin node capture them; per-admin step credentials are a second fork rule).
- A list on a holder of what it holds roles on (grants belong to things).
- No grant list with the holder, no taken or accepted grant, no fire kept as proof; no reachability tied to admin structure; no "person" concept: accounts are not people.
