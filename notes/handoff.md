# Handoff
> Summary: For the next coordinator: what is in flight, reviews owed, what waits on Tess. The route is notes/priorities.md (First); standing rules are notes/coordination.md and notes/principles.md. Written by Tern.

## In flight
- **tern-holding-1**: cards, inboxes and grant signals out; contacts by share links; `grant` refuses a holder whose current keys it does not hold. Reviewer owed once it lands. Its plan and the other design plans live in the coordinator's scratchpad until each lands; the designs are summarised in notes/priorities.md (First) and issues/sync-id-is-tid.md.
- **A TLA model of sync ID = tid** (scratchpad only until the design is built).
- **Cleanup**: stripping decision layering from area notes (tern-cleanup-layering). Reviewer owed once it lands. Further cleanup stages: a terms sweep, the rest of the area notes, spec slimming after the design lands.

## Reviews owed (from the previous coordinator)
- sheave-p18-seeds (0e92e10f27, 328624d1b6, 62b837391a): sync fetch and carriage fixes. Seed 229264942808's call is in issues/differential-classes.md.
- sheave-f4-oracle (6b75725066, 799b452352, cb072e2d0c, 4dc5caf29e): oracle corner tests, `take_claims` reopening dependents, `Engine::check_every_tx`; filed issues/stranded-store-regrant.md.
- sheave-p19-reach (3b33d1d2a6, fae31dd86e, 79abf02df6): grants that box a holder only where the granter holds its keys. Keys through holding reworks this (a granter always holds the grantee's keys); review it against that build rather than on its own. Its unlanded held-model patch (a grant fire as a locator, /home/ai/osis-profiles) is moot: grant signals are going.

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
