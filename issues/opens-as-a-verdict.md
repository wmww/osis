# Build opens as a verdict over proven credentials
> Summary: An open keeps one credential per level and is moved by events (replace in place, the peer's close, served out and spent, re-marks); the re-grant fixes in sync opens each patched one event order. Build notes/opens-verdict-design.md: the record keeps the credentials proven, and the open, its service, served out and what is owed (statements, Hits, HeadMoved, Head) are judged from them and what the node holds now.
> Priority: normal
> Tags: sync

Cause (read): what a peer proved is forgotten but for one credential per level, so each change of which credential is best needs a new exchange and a rule for what crosses it. Design, costs, what it deletes and model results: notes/opens-verdict-design.md. Models: core/test/tla/opens/ (retire them once this is built and the controls are tests).

Order:
1. Spec: rewrite spec/sync-opens.md §5 Opening, Filter (additions carry what is shown unproven), Testing (what is Hit, a shown proof dropped, Re-marking), HeadMoved and §6 (Closing, Served out) to the verdict; §3 what a record keeps; §4 The rule (a credential shown on the record's connections) and What a request is answered (Head by an open at both sides). Settle there what an outdated open serves a peer that proved several epochs (the union of their superseding entries, the note's choice); issues/older-proofs-served-out-one-by-one.md goes with it.
2. Code: `proven` and `served` per record and P in place of `Open::sync`/`read` (`Held`) and `Spent`; one service mark over the proven set in place of `Outdated::mark` per epoch; one judge function and one act that makes the record agree (state the level, list a new or risen open, compute members); the event handlers only record a fact and mark the key due. A memo `Effects` key per record and P (notes/verdicts-design.md), its inputs the credentials, `proven`, `served` and the peer's role on P.
3. Every durable input of a node's tests of P advances `changed_at(P)`: the things whose claims it tests among them (issues/claimants-moved-while-away.md, first half).
4. What reads "open" for waiting or keeping a connection reads the shared set (`Opens::unanswered`).
5. Tests: the models' controls as scripted tests (a close binds only its sender; a holder served out, then granted again, asks Head; a lost HeadMoved owed again; a credential dropped between Hit and answer; a claim key's shower that stopped following P and follows again is Hit again; a second proof after served out is served; a reader lowered to sync is served no reader-class unit whole and its role entries whole; a head move told to a peer stating P closed beside a whole open), each failing with its rule undone; the tests of the rules deleted go with them. Row in notes/growth.md for `proven`.

Open, to settle in the spec step (read, not modelled):
- A claim key's entry: it names the head sync key it is bound to, and "holds" differs by end (its shower: that key's secret; its claimant: the keyset the claim key comes from, though the claim keys of heard heads are connection-lived). Without this an outdated claim key serves nothing and a side switched back loses the proof.
- `served` is one mark per P, the reports are per member: it is set once every outdated member reported at the mark with no join under way or due (today's condition, spec §6 Served out).
- A one-sided open is new as a lasting state: a side lists an open only once the peer states it open, so `unanswered` and Keep or close never wait on one.
- HeadMoved is owed by `acked_pos`, which the filter's answer moves: it must go before the generation that passes its move.
- Forks and a blind store are not modelled: a credential of a side's current epoch, a switch away and back, a blind store judging every side's head.
