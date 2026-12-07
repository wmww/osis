# Spec read-through: meaning questions
> Summary: Three places where the spec says two things or one word means two things, found by the spec read-through (issues/spec-rewrite.md piece 9): "role entry" at a store versus a thing's role entries, the relay-only replay bound stated twice with different floors, and whether thing-unit entries are stamped. Each needs one rule; the code was not checked.
> Priority: normal
> Tags: spec, sync

## 1. Role entries: two meanings
- spec/sync-set.md §2 Role entries: a thing's role-class parts (roster, `signers.0`, `keys.0`, `actor.0`, `secrets.0`).
- spec/sync-store.md §6 Role entries: an entry that deletes are judged by (a role commit, a commit carrying a purge request, a blob such a commit links) or a record blob, signed under `"osis v1 role entry"`. A purge-request commit is one, though it has no role-class part.
- Both senses meet where a stub is served: spec/sync-set.md §2 Stubs says a stub gets X's role entries (first sense), while spec/sync-store.md §6 and spec/sync-streams.md §4 (toward a stub) serve the store's role entries (second sense, purge commits included) and tell them by signature domain.
- Decide whether a stub is served purge-request commits, then give the store notion its own name.

## 2. Relay-only replay: one bound, two floors
- spec/sync-store.md §6 Relay-only (Taken once): every node holding S takes a relay-only blob ID once per unit; past a bounded memory the earliest-expiring is forgotten and its expiry becomes the unit's floor.
- spec/sync-compaction.md §2 Relay-only commits (Replay): a node remembers delivered relay-only commit IDs up to `MAX_DELIVERED`; the forgotten one's `ts` becomes its author's floor.
- The drop conditions (size, expiry, `2 × MAX_DRIFT` ahead, repeat) are listed in both. One rule should say what is remembered (blob ID per unit, or commit ID), which floor (per unit or per author) and its bound.

## 3. Are thing-unit entries stamped?
- spec/sync.md §1 Writer and spec/sync-set.md §2 Units: thing units carry no stamps; only a kept unit's writers stamp.
- spec/sync-judgement.md §4 Own store logs every unit's entries "stamped when it writes S" and says an entry stands only stamped where the node holds a head write key of its store's head, with no exception for thing units; spec/sync-store.md §3 Head defines a head for every unit.
- One of the two should say the exception, or the other go.
