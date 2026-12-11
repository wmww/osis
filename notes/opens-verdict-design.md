# Opens as a verdict
> Summary: Design, not built (issues/opens-as-a-verdict.md): an open of a sharing point is a function of the credentials the pair proved to each other and what this side holds now, re-judged as either moves; the record keeps the proofs, never a chosen credential. What it deletes (replace-in-place, spent credentials, closes that close, most re-marks), what stays protocol state, costs, the fixes it would have made impossible and those it would not, model results.

Spec today: spec/sync-opens.md §4-§6. Code today: notes/sync-opens.md. Model: core/test/tla/opens/ (`OpensVerdict.tla`). Each claim below is marked **modelled** (TLC), **read** (from spec and code) or **guessed**.

## Principle
The rule is already a verdict: P is open at a level while each side follows P and holds a credential of P at that level that the other showed (spec/sync-opens.md §4 The rule). The build is not. An open is an object made by one Hit, carrying the one credential it was made by, and every later fact reaches it as an event: replace the credential in place, close on the peer's close, close served out and remember the credential spent, re-mark and Hit again. What the peer proved is forgotten but for that one credential, so each change of which credential is best needs a fresh exchange and its own rule for what crosses it.

**Keep what was proven; derive the rest.** Per record and sharing point P a side keeps the set of its credentials of P the peer proved it holds (`proven`). Its open of P, the level, whether it is whole, what an outdated member is served and whether it is served out are one function of `proven` and what the side holds now, judged again whenever an input moves, connection or none.

## The verdict
Inputs, per record and P:
- this side's credentials of P (what it shows and tests, its head), and whether it follows P: its own state, at `changed_at(P)`;
- `proven`: its credentials of P the peer proved (below);
- who the peer may be (spec/sync-opens.md §3): whether a thing it proved holds a role on P here;
- `served`: what the peer reported applied (below).

Outputs:
- **Level**: read while `proven` holds an admissible read proof, sync while it holds any admissible credential, else closed.
- **Service** per level: whole while a proven admissible credential of that level or above is of the head here; else the superseding entries of every proven admissible epoch (their union; a claim key's also the entries carrying it). A unit is served by the level it needs (spec/sync-opens.md §5 Opening), so a sync proof of the head serves the role entries whole beside a stale read proof.
- **Served out**: an open not whole, no thing the peer proved holding a role on P, and `served` equal to the service's mark now: closed. A rotation moves the mark and the role's return ends the clause, so the open is outdated again with no exchange.
- **Statement owed**: the level, where it is not the one the peer acknowledged.
- **Hits owed**: each tested credential the peer's filter shows that is not in `proven`, whatever is open, once per change of P here or addition of the peer's.
- **Head told** (HeadMoved): owed where P's head or head claim keys are past the record's `acked_pos`, the peer is answered Head, and P is not served whole to it (this side's open not whole, or the peer's statement closed). Judged when any of the three moves, the take included.
- **Head asked**: where its tests of P are answered and its open of P is not whole, once per change of P here (the things whose claims it tests included) and per HeadMoved.

The shared set, members and their service stay the functions they are (`derive`, `naming_of`).

## What stays protocol state
What the peer told this side and it cannot derive:
- `proven`: a credential enters when the peer's Hit by it is accepted or the peer's answer to this side's Hit verifies, and leaves when this side no longer holds it or stops following P. Entering is idempotent, so crossed Hits of one credential commute.
- `served`: the service mark the peer reported applied, one value per P. It replaces the spent list.
- The peer's statements (its open per P, its names), this side's acknowledged statements, found positions and rounds, both filters and their generations, `acked_pos`, the record position, wanted things and asks, heard heads (connection-lived).

A statement is the stating side's verdict and commands nothing: P is shared while both state it open. A peer's close never closes this side's open.

## What it deletes
- The open's stored credential, beacon, bound key, outdated epoch and `above` (`Open`, `Above`, `whole_at`): a cached verdict.
- Replace-in-place (spec §5 Opening: four rules; `open_point`'s second half) and the tester's `newer` gate (§5 Testing: Hit only where no open, or an outdated one).
- Spent credentials (§6 Served out; `Spent`, `judge_spent`, row `X`, `Conn::served`).
- A peer's close closing this side's open, the crossing exemption (`Out::on_hit`), the close stated again, the tester stating its close after an answer it opens nothing by (§5 Opening, §6 Closing).
- Re-marking at a close and at a spent credential's end (§5 Re-marking keeps: another record of the pair going, a HeadMoved, a Hit or Head unanswered at release).
- `answered`'s "moved no open" test for asking Head.
About 300 lines of `opens/mod.rs` and a third of spec §5 Opening and §6, by reading.

## Costs
- **Record**: `proven` holds up to one entry per credential shown of P, as the own filter already does; as `Credential` values (class, role, epoch), not beacons. A row in notes/growth.md.
- **Wire**: no new message. An Offer already carries a Hit per credential the filter shows (strongest first); after first contact only credentials not proven are Hit, fewer than today's Hit-again after each close.
- **Judging**: per change of P, one verdict per record holding P, as `judge_open` and `judge_spent` cost today; the peer's role on P becomes an input followed per open not whole (today read once, at the served-out test).
- **Service by union**: an outdated member is named the superseding entries of its oldest proven epoch, once; today one round per older proof (issues/older-proofs-served-out-one-by-one.md).

## Protocol and promises
- Wire bytes: unchanged. Meaning: a close binds only its sender; a tester Hits every credential not proven; HeadMoved goes where P is not served whole, not only where no open is held.
- What a peer learns (spec/sync-opens.md Properties): unchanged. A HeadMoved on an outdated open tells what a Head there answers already.
- A removed holder: unchanged. It is served whole only by a credential of the head, which it does not hold (**modelled**, `Safe`); what supersedes each epoch it proved, as today.
- A one-sided open (this side open, the peer closed) may stand for as long as the record does. It shares nothing; what reads "open" for waiting or keeping a connection must read the shared set (`unanswered` in `wait_for` reads the open: to check in the build).
- A credential the peer proved and later dropped still counts here while this side holds it: the peer held it, and could have kept it. Today's opens outlive a connection the same way.

## Against the fixes so far
Impossible under the design:
- Closes crossing an open statement, and the storm of closes re-marking (ad95b2448a, 3147b739c3, 6107cc5c2a): no close acts on the other side. **Modelled**: with the event rule put back (`OVC_peercloses`) both ends end closed for good; without it none does.
- One spent credential per point, then a list (e021c9f1ff): no spent credential.
- A tester whose credential went before the answer, the peer keeping its open for good (e021c9f1ff): the peer's open shares nothing and needs no rule. **Modelled** (B drops between Hit and answer).
- A Hit accepted on an open left as is never asking Head (e021c9f1ff): Head is asked on the verdict, not on what the answers moved.
- A store granted again staying outdated; an open kept outdated by a stale read proof beside a current sync proof (issues/regranted-within-the-pass-wait-reads-nothing.md; `regrant-3`'s credential per level is the two-slot case of the set): **read**; levels are not in the model.
- The take's HeadMoved lost and restored (4c250044f5, 6107cc5c2a): owed by the cursor like any statement. **Modelled** (`OVC_noretell`).

Not touched by it, each with its own cause:
- A reader showing only head sync proofs (e021c9f1ff): what is admissible, an input.
- The pass gate, sealed invalid boxes, own invalid parts (engine lost access): engine verdicts, already of this form.
- Kept peers of links and locators (30c7016f27): already one predicate over what the node follows.
- A dialer that closed sharing nothing redials only on a change of its own (spec §1 Redial): a peer's change reaches it only by the peer's dial. Inherent to a closed connection.

Open issues:
- older-proofs-served-out-one-by-one: gone (service by union, one `served` mark).
- claimants-moved-while-away, first half: the things whose claims a node tests are an input of its Head ask, so their move must advance `changed_at(P)` as every durable input does; then a take tests P. The second half (a claimant through a third node's thing opens nothing even connected) is untraced and separate.
- stranger-pends-removed-readers-commit: not an opens matter (which records a unit carries).

## Findings
- **Modelled**: with head moves told only where no open is held (today's condition), the design fails: a holder removed, served out, then granted again sits behind an outdated open that the role's return reopened, is told nothing and never asks Head (`OVC_notopen`). Told where P is not served whole, it passes.
- **Read, not replayed**: today's code has the same shape wherever an outdated open outlives a grant again: `tell_moved_on` skips a connection with any open of P, outdated included. A node keeping P in a blind store never closes an outdated open served out (it cannot tell the peer's role), and a holder granted again before its report closes the open keeps it by `holds_role`. The holder then learns the grant only if its heard head survives (one connection) and the filter addition shows its claim. A focused test is the build's first step.
- **Guessed**: role entries of a thing unit include every superseding entry, so the union of services is a chain and "best credential" would do as well. The union needs no such order, so the design does not rest on it.
- **Modelled**: the protocol always comes to rest (`OV_live`), and at rest a granted holder reads the head, a removed one holding any epoch knows the head, and each side holds the other's statement as it is (`OV_rule`), over removals, rotations, two grants again, one connection loss, and the holder dropping its secrets at any point.
- Not modelled: read and sync levels, forks (readings), filters as messages, listing, more than one sharing point, a hostile peer. The hostile cases are those of today's Hit and answer, unchanged.

## Rejected
- **One credential per level** as the end state: still a slot with a replace rule; a third class (a claim key beside a sync proof) or a side switched back needs the next rule.
- **Proven kept past the credential** (as beacons): a secret's trace kept after the node dropped it; a credential held again is tested again at the cost of one Hit.
- **No served-out close** (an idle outdated open for good): the member would hold a dialed connection up and count for waiting.
- **Head pushed as state** in place of HeadMoved and Head: a head per sharing point to every peer answered Head, the public's included.
