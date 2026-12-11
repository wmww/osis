# Build opens as a verdict over proven credentials
> Summary: An open keeps the one credential it was made by and is moved by events (replace in place, the peer's close, served out and spent, re-marks); the re-grant fixes in sync opens each patched one event order. Build notes/opens-verdict-design.md: the record keeps the credentials proven, and the open, its service, served out and what is owed (statements, Hits, HeadMoved, Head) are judged from them and what the node holds now.
> Priority: normal
> Tags: sync

Cause (read): what a peer proved is forgotten but for one credential per open, so each change of which credential is best needs a new exchange and a rule for what crosses it. Design, costs, what it deletes and model results: notes/opens-verdict-design.md. Model: core/test/tla/opens/ (retire it once this is built and the controls are tests).

Order:
1. Focused test first (read, not replayed): a holder removed and granted again while the source still holds its outdated open is told no head move (`Opens::tell_moved_on` returns on any open of P). Two set-ups: the source keeps P in a blind store (an outdated open there never closes served out); the grant lands before the holder's report closes the open. Expected by the spec: the holder asks Head and opens by its claim. If it fails on main, fix the condition now (HeadMoved where P is not served whole) as its own change.
2. Spec: rewrite spec/sync-opens.md §5 Opening, Testing (what is Hit, Re-marking) and §6 (Closing, Served out) to the verdict; §3 what a record keeps. Settle there what an outdated open serves a peer that proved several epochs (the union of their superseding entries, the note's choice); issues/older-proofs-served-out-one-by-one.md goes with it.
3. Code: `proven` and `served` per record and P in place of `Open::by`/`beacon`/`bound`/`outdated`/`above` and `Spent`; one judge function and one act that makes the record agree (state the level, list a new or risen open, compute members); the event handlers only record a fact and mark the key due. A memo `Effects` key per record and P (notes/verdicts-design.md), its inputs the credentials, `proven`, `served` and the peer's role on P.
4. Every durable input of a node's tests of P advances `changed_at(P)`: the things whose claims it tests among them (issues/claimants-moved-while-away.md, first half).
5. What reads "open" for waiting or keeping a connection reads the shared set (`Opens::unanswered`).
6. Tests: the model's controls as scripted tests (a close binds only its sender; a holder granted again behind an outdated open; a lost HeadMoved owed again; a credential dropped between Hit and answer), each failing with its rule undone; the tests of the rules deleted go with them. Row in notes/growth.md for `proven`.

Open, to settle in the spec step:
- Levels and readings are not in the model: check a reader lowered to sync (a stale read proof beside a sync proof of the head) and a side switched back against the service rule before building.
- Whether `regrant-3`'s credential per level lands first: it is the two-slot case, and this replaces its slots.
