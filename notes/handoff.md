# Handoff
> Summary: For the next coordinator: what is in flight, reviews owed, what waits on Tess. The route is notes/priorities.md (First); standing rules are notes/coordination.md and notes/principles.md. Written by Tern.

## In flight
- **Keys through holding**: tern-holding-1 landed and reviewed (7ed993231b to e84d406a7c). tern-holding-2: sims fixed, told-grant tests done (5 bugs filed as issues), issues/inbox-names.md next, then issues/inbox-names.md. Later: the dogfood cut-over (tools/dogfood-member.sh still calls removed contact commands), KEM keys on every holder keyset (KemKeys.tla still describes cards), then stranded notices with external signals.
- **Sync ID = tid**: model passes (scratchpad, being moved to core/test/tla); tern-syncid-1 running (steps under the tid, then every holder holds the stub).
- **Cleanup**: status notes, process docs, issue triage, studies, decision layering and large-note slimming landed and reviewed. Next: a terms sweep (after the holding review), keys notes, spec slimming after the design lands.

## Reviews owed (from the previous coordinator)
- sheave-p19-reach (3b33d1d2a6, fae31dd86e, 79abf02df6): its grant-without-keys path is superseded by `UnknownKeys`; check nothing of it remains when reviewing tern-holding-2.

## Waiting on Tess
- spec/requirements.md wording for keys through holding and for sync ID = tid (the plans list the lines).
- Deleting external signals entirely (she favours it): stranded notices are the last user, and go once removals are shown to carry new keys.
- Two proposed CLAUDE.md Notes lines: a note states the design and git records who decided it; state, owed and open lists live in issues.
- Every other question is an issue tagged `tess-call`.

## Not to build
- The reach role or relation, and a request/accept exchange for first contact: both dropped.
- Outsiders verifying a thing's keys or steps without reading it (trust-first-seen lets a stolen admin node capture them; per-admin step credentials are a second fork rule).
- A list on a holder of what it holds roles on (grants belong to things).
- No grant list with the holder, no taken or accepted grant, no fire kept as proof; no reachability tied to admin structure; no "person" concept: accounts are not people.
