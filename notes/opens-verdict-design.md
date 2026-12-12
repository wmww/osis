# Opens as a verdict
> Summary: Why opens are shaped as they are (core/sync/src/opens; rules: spec/sync-opens.md §3-§6): an open of a sharing point is a function of the credentials the pair proved to each other and what this side holds now, judged again as either moves; the record keeps the proofs, never a chosen credential. What is derived, what stays protocol state, costs, promises, what the retired models showed and the test holding each finding, rejected designs.

Spec: spec/sync-opens.md §3-§6. Code map: notes/sync-opens.md (Opens as a verdict). What is left to build: issues/opens-as-a-verdict.md.

## Principle
P is open at a level while each side follows P and holds a credential of P at that level that the other showed (spec/sync-opens.md §4 The rule). The build is that sentence and nothing else: no open is an object an exchange made and later events edit.

**Keep what was proven; derive the rest.** Per record and sharing point P a side keeps the set of its credentials of P the peer proved it holds (`proven`). Its open of P, the level, whether it is whole, what an outdated member is served and whether it is served out are one function of `proven` and what the side holds now (`judge_open`), judged again whenever an input moves, connection or none.

## The verdict
Inputs, per record and P:
- this side's credentials of P (what it shows and tests, its head), and whether it follows P: its own state, at `changed_at(P)`;
- `proven`: its credentials of P the peer proved (below);
- who the peer may be (spec/sync-opens.md §3): whether a thing it proved holds a role on P here;
- `served`: what the peer reported applied (below).

Outputs:
- **Level**: read while `proven` holds an admissible read proof, sync while it holds any admissible credential, else closed.
- **Service** per level: whole while a proven admissible credential of that level or above is of the head here; else the superseding entries of every proven admissible epoch (their union; a claim key's also the entries carrying it). A unit is served by the level it needs (spec/sync-opens.md §5 Opening), so a sync proof of the head serves the role entries whole beside a stale read proof, and never a unit needing read.
- The service's **mark** is what decides the union: the proven admissible credentials, with what decides each one's superseding entries. A proof added moves it like a rotation does.
- **Served out**: an open with no proven credential of the head, no thing the peer proved holding a role on P, and `served` equal to the service's mark now: closed. A rotation or a proof added moves the mark and the role's return ends the clause, so the open is outdated again with no exchange.
- **Statement owed**: the level, where it is not the one the peer acknowledged.
- **Hits owed**: each tested credential the peer's filter shows that is not in `proven`, whatever is open, once per change of P here or addition of the peer's.
- **Head answered**: by an open only where both sides state P open; else by the peer's proven role or the public's. A one-sided open answers and tells nothing.
- **Head told** (HeadMoved): owed where P's head or head claim keys are past the record's `acked_pos`, the peer is answered Head, and P is not served whole to it: no proven credential is of the head here, or the peer states P closed. Judged when any of the three moves, the take included. It goes before the filter generation that lets `acked_pos` pass the move.
- **Head asked**: where this side's open stands outdated, it tests a claim key or holds no head of P, or its record holds the peer's head move of P; once per change of P here (the things whose claims it tests included) and per HeadMoved. Not where it holds a head, tests no claim key, holds no open and was told nothing: Head names P, so asking wherever no open is held would tell every peer which things this node follows, at a Head per peer per change. A peer that told a HeadMoved named P first, and is asked one Head for it.

The shared set, members and their service are functions of the opens and the two namings (`member_of`).

## What stays protocol state
What the peer told this side and it cannot derive:
- `proven`: a credential enters when the peer's Hit by it is accepted or the peer's answer to this side's Hit verifies. Entering is idempotent, so crossed Hits of one credential commute. It leaves when this side no longer holds it or stops following P, and when the peer refuses a Hit by it.
- **One proof, two copies**: each end drops its copy alone, and a side Hits only what it tests. So the filter carries the difference: the additions of a sharing point carry the credentials of it this side shows and holds unproven, and a tester whose proven credential a new entry shows Hits it again. A claim key is tested by its claimant alone; without this, one its shower dropped and holds again (it stopped following P and follows again) is never proven again, the claimant's open standing one-sided for good. A filter false positive costs one Hit.
- **A proof shown anew is kept until its Hit is answered** on the connection (`Conn::again`): it leaves on a refusal, where no test Hits it, and when the connection lets the record go, P then re-marked. Dropping it at once would close the open between the drop and the answer at every addition crossing a proof (the peer's additions computed before the Hit it then accepted), listing its units again. Meanwhile the open stands on a credential the peer did prove, as one it dropped would (Protocol and promises), and a peer showing it anew for nothing costs itself a Hit to answer.
- **A whole generation shows no change**: it carries every shown credential, proven ones too, so the additions of the sharing points changed since the last acknowledged generation follow it, and its own acknowledgement reaches none of those changes. A credential shown again unproven would otherwise hide among entries the peer held, and counting a whole generation's entries as new would drop every proof at each periodic whole one. The additions are owed by the record: owed by the connection alone, one lost between the whole generation's acknowledgement and theirs loses them, `acked_pos` already past the change.
- A claim key's entry names the head sync key its claim is bound to: its shower holds it while it holds that key's secret. A head that moves away and back (a side switched back) then drops nothing. Its claimant holds it while it tests it or holds the keyset the claim key comes from (`Engine::holds_claimant`; the keyset's X25519 key is kept in the proof), since the heads a claim is computed at are a connection's. It serves the peer nothing a sync proof of the key's bound epoch would not: the answer proved that epoch's secret.
- `served`: the service mark the peer reported applied, one value per P, set once every outdated member of the open reported applied at that mark with no join of it under way or due.
- **The peer's head moves**: a HeadMoved of P read, kept per record and P until a Head asked after it is answered and what this side tests at that head is tested. It is the one input of Head asked the side cannot derive: the peer's head is past what this side holds, and nothing of this side's moved. Kept by the connection alone it is lost between the HeadMoved and the ask, the teller's `acked_pos` already past the move; dropped at the Head's answer it is lost with the head heard, which is the connection's, before the claim key at it is Hit. A HeadMoved read re-marks nothing: the record's head move makes P tested at each take, so `acked_pos` (this side's own changes the peer acknowledged) is not lowered for a change that was the peer's.
- The peer's statements (its open per P, its names), this side's acknowledged statements, found positions and rounds, both filters and their generations, `acked_pos`, the record position, wanted things and asks, heard heads (connection-lived).
- The record writes its open beside the proofs (`Open`: level, whole credential, service, found position). The level and positions are the listing's state; the rest is the last verdict, judged again when a record is read.

A statement is the stating side's verdict and commands nothing: P is shared while both state it open. A peer's close never closes this side's open.

**A lost answer or a restore** (spec/sync-opens.md §3 Statements, Record position): an open statement is unacknowledged from the step that makes it (`Stated::Unknown`, written before it goes) until the answer to the side's latest statement of P is read, so one whose answer was lost is stated again though the open is back as acknowledged before. Each write the peer's copy of a record rests on moves the record position and the message telling of it carries it: the peer's statements written, an open, list or name page made, a credential a Hit adds (the Shared). A record restored from before any of them is then lost at Resume, a first contact. A whole filter after additions on a base not held is tested whole. Model: core/test/tla/opens (OpensRestore); what is left: issues/record-own-statements.md.

## Costs
- **Record**: `proven` holds at most one entry per credential of P this side shows or tested, whatever the peer does: a Hit is accepted only by a credential shown, an answer only to a credential tested. As `Credential` values (class, role, epoch), not beacons. An entry stays while this side holds the credential, so a source keeps a removed holder's proofs until the record goes; a claimant keeps one proof per head it proved a claim at while it holds the keyset. Rows in notes/growth.md.
- **Wire**: an Offer carries a Hit per credential the filter shows that is not proven (strongest first). Additions carry the unproven credentials of a changed sharing point. One addition generation follows each whole one.
- **Per epoch**: both sides show and test a proof of every epoch of P they hold, so two holders of e epochs exchange 4e Hits at first contact (a read and a sync proof each way), keep 2e proofs per record, and scan them at each judgement (O(e²)). Too much where e is large: issues/opens-cost-per-epoch.md.
- **One-sided opens**: a source's open toward a peer that proved an epoch and then dropped it or stopped following P stands while the record does, outdated again at each rotation: one statement per rotation per such record connected, the peer's role followed, and no listing (a side lists an open only once the peer states it open). It answers no Head, tells no head move and shares nothing.
- **Judging**: per change of P, one verdict per record holding a proof of P; the peer's role on P is read where the open would be served out.
- **A hostile peer** adds to `proven` only by proving a credential this side shows or tests, so at most what an honest holder of the same secrets adds. Showing a proven credential anew costs it a Hit to answer and this side a Hit to send; a filter showing everything makes this side Hit every tested credential once per change (spec/sync-opens.md Properties, Filter work). Stating P open and closed in turn makes this side list its units there each time, as any peer holding a credential of P can by claiming the larger size.
- **Service by union**: an outdated member is served what supersedes every proven epoch at once, one `served` mark: no round per older proof.

## Protocol and promises
- A close binds only its sender; a tester Hits every credential not proven; an addition shows a credential held unproven; HeadMoved goes where P is not served whole, not only where no open is held.
- What a peer learns (spec/sync-opens.md Properties): "open" there reads as open at both sides. A HeadMoved on an outdated open tells what a Head there answers already. A peer may state P open for nothing, so this reading saves messages to honest peers and withholds nothing from a hostile one: a removed holder that keeps its secret is told each head move and served what supersedes its epochs.
- A removed holder is served whole only by a credential of the head, which it does not hold, and a unit needing read only by a read proof of the head.
- A one-sided open (this side open, the peer closed) may stand for as long as the record does. The side keeping it learns nothing by it: the peer answers every request naming P's units as for a unit it does not hold, and Head by its own open alone. What reads "open" for waiting, listing or keeping a connection reads the peer's statement too.
- A credential the peer proved and later dropped still counts here while this side holds it: the peer held it, and could have kept it.
- Relied on, of spec/sync-opens.md: each side opens on its own proof judged on what it holds now (Principle, §4 The rule); a Hit and its answer are bound to their connection and a record is found only by its pair key, so a proof kept in the record is that peer's (§3, §5 Hit); statements are idempotent and owed until acknowledged (§3); a record that goes takes its proofs (§3 One record per pair, §6 Incarnations); judging runs at each change, connection or none (§6 Judging); superseding entries are wrapped under an epoch a holder of the proven epoch holds (§6).
- A fork's sides: a credential of one side's current epoch is of the head while this node's reading has that side; a switch away and back moves the verdict both times with no exchange. A node keeping P in a blind store judges every side's head and cannot tell the peer's role, so it never closes served out.
- Not opens' matters, each one predicate elsewhere: what is admissible (a reader showing only head sync proofs), the engine's lost-access verdicts, kept peers of links and locators, and redial (spec/sync-opens.md §1: a dialer that closed sharing nothing redials only on a change of its own).

## What the models showed
Two TLC models settled the design and are retired (OpensVerdict: orders, loss and crossings at one level; OpensLevels: read and sync; at `5ddcce8e71` under core/test/tla/opens/). Each rule they showed necessary has a test in core/sync/tests/it/opens.rs that fails with the rule off:

| Weaker rule | What fails | Test |
|---|---|---|
| A peer's close closes this side's open | crossing an open statement, both ends closed for good | `a_close_binds_only_its_sender` |
| A head move told only where no open is held | a holder served out, then granted again, sits behind the outdated open the role's return reopened, is told nothing and never asks Head | `a_holder_served_out_then_granted_again_is_told_the_head_and_asks` |
| No head move told where the peer states P closed | a reader that stopped following P and follows again holds nothing; the source is whole by the read proof it still counts, the sync head moves, and the reader's claim at the head it heard is refused for good | `a_head_move_is_told_to_a_peer_stating_p_closed_beside_a_whole_open` |
| A HeadMoved owed by its connection | lost with it, never told | `a_head_moved_lost_with_its_connection_is_told_again` |
| A statement owed by its connection | lost with it, never stated | `an_open_whose_answer_was_lost_is_stated_again_though_back_as_acknowledged`, `changes_named_on_a_lost_connection_are_named_again` |
| A proof stands whatever the peer's filter adds | a claimant whose source stopped following P and follows again: the source's copy is gone, the claimant Hits nothing, its open one-sided for good | `a_proof_the_peer_shows_anew_is_hit_again` |
| The additions after a whole generation owed by the connection | lost with it, the same one-sided open | `additions_owed_after_a_whole_generation_outlive_its_connection` |
| No Head asked for a head move told | a reader behind a source holding none of its epochs tests no claim key and holds no open: it never asks | `a_holder_told_a_head_move_asks_head_with_no_open` |
| The head move told kept by the connection | lost between the HeadMoved and the ask | `a_head_move_told_is_owed_a_head_across_a_lost_connection` |
| ... kept until the Head is answered | the head heard is lost before its claim key is Hit | `a_head_heard_and_lost_before_its_test_is_asked_again` |
| Any proven credential of the head serves every unit whole | a reader lowered to sync is served the reader class whole | `a_lower_credential_never_serves_a_higher_open` |
| A proven read proof alone decides the service | a reader lowered to sync is never served whole | `a_stub_is_served_by_the_sync_credential_beside_an_outdated_read_proof` |
| The served mark is the heads alone | a removed reader served out by its read proof, then proving its sync proof, is never served what supersedes the sync epoch | `a_second_proof_after_served_out_is_served` |
| A proof counts whether or not its credential is still held | a tester whose credential went before the answer opens by it | `a_credential_dropped_before_its_answer_opens_nothing` |

With the rules as built both models passed: the protocol always comes to rest, and at rest a granted holder reads the head, a removed one holding any epoch knows the head, and each side holds the other's statement as it is, over removals, rotations, two grants again, one connection loss, the holder dropping its secrets at any point, a holder with a claim key alone, and a holder at read lowered, removed, granted again at either level and raised with each keyset rotated on its own.

Never modelled: forks, a blind store, filters as bits (false positives), a Hit cut from a full Offer, listing, more than one sharing point, a hostile peer. The hostile cases are those of the Hit and its answer: a peer adds no entry to `proven` but by proving a credential this side shows. Hits past what one Offer carries go in the Offers that follow, each once (`Conn::hits`): a test made again from the same position sent a refused prefix again at every answer and never reached the rest (`hits_past_one_offer_go_once_each`).

Forks, by the world driver: with its fork Interims out, the scripts that fail are the driver's own bookkeeping, and every node holds what it is owed (issues/regranted-on-a-fork.md).

## Rejected
- **One credential per level per open**, replaced in place: a slot with a replace rule; each further class (a claim key beside a sync proof) or a side switched back needs the next rule, as do spent credentials, a peer's close acting here and its crossing exemptions.
- **Proven kept past the credential** (as beacons): a secret's trace kept after the node dropped it; a credential held again is tested again at the cost of one Hit.
- **A shown proof flagged, not Hit again on the connection**: the holder still judges its open whole, so after a connection loss it asks no Head and has no claim key to Hit by.
- **Head answered by this side's open alone**: tells a peer that closed every head move for as long as the record lasts.
- **No served-out close** (an idle outdated open for good): the member would hold a dialed connection up and count for waiting.
- **A HeadMoved owed until the peer's Head arrives** (the debt at the teller): a peer answered Head that does not follow P never asks, so it would be told at every take for good (every stranger, of each public P), and the teller would keep a row per record and P whether or not the peer follows it.
- **Head pushed as state** in place of HeadMoved and Head: a head per sharing point to every peer answered Head, the public's included.
- **A whole restatement at a record position not held**, the peer dropping its statements (a lost answer drops statements that were right, so every member of the record leaves and joins again at each crossed dial) or keeping them until restated (every open stated and listed again for one lost answer).
