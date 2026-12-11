# Opens as a verdict
> Summary: Design, built (core/sync/src/opens; notes/sync-opens.md, Opens as a verdict): an open of a sharing point is a function of the credentials the pair proved to each other and what this side holds now, re-judged as either moves; the record keeps the proofs, never a chosen credential. What it deletes (replace-in-place, spent credentials, closes that close, most re-marks), what stays protocol state (the proofs, kept alike at both ends by the filter), costs, the fixes it would have made impossible and those it would not, model results.

Spec: spec/sync-opens.md §3-§6. Code: notes/sync-opens.md (Opens as a verdict); where the build differs, As built below. Models: core/test/tla/opens/ (`OpensVerdict.tla`: orders, loss and crossings at one level; `OpensLevels.tla`: read and sync). Each claim below is marked **modelled** (TLC), **read** (from spec and code) or **guessed**.

## Principle
The rule is already a verdict: P is open at a level while each side follows P and holds a credential of P at that level that the other showed (spec/sync-opens.md §4 The rule). The build is not. An open is an object made by one Hit, carrying one credential per level, and every later fact reaches it as an event: replace the credential in place, close on the peer's close, close served out and remember the credential spent, re-mark and Hit again. What the peer proved is forgotten but for those, so each change of which credential is best needs a fresh exchange and its own rule for what crosses it.

**Keep what was proven; derive the rest.** Per record and sharing point P a side keeps the set of its credentials of P the peer proved it holds (`proven`). Its open of P, the level, whether it is whole, what an outdated member is served and whether it is served out are one function of `proven` and what the side holds now, judged again whenever an input moves, connection or none.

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
- **Head answered**: by an open only where both sides state P open; else by the peer's proven role or the public's, as today. A one-sided open answers and tells nothing.
- **Head told** (HeadMoved): owed where P's head or head claim keys are past the record's `acked_pos`, the peer is answered Head, and P is not served whole to it: no proven credential is of the head here, or the peer states P closed. Judged when any of the three moves, the take included; today it is sent at the head's move and at a take. It goes before the filter generation that lets `acked_pos` pass the move.
- **Head asked**: where its tests of P are answered and its open of P is not whole, once per change of P here (the things whose claims it tests included) and per HeadMoved.

The shared set, members and their service stay the functions they are (`derive`, `naming_of`).

## What stays protocol state
What the peer told this side and it cannot derive:
- `proven`: a credential enters when the peer's Hit by it is accepted or the peer's answer to this side's Hit verifies. Entering is idempotent, so crossed Hits of one credential commute. It leaves when this side no longer holds it or stops following P, when the peer refuses a Hit by it, and when a new entry of the peer's filter may show it.
- **One proof, two copies**: each end drops its copy alone, and a side Hits only what it tests. So the filter carries the difference: the additions of a sharing point carry the credentials of it this side shows and holds unproven (today: all it shows), and a tester whose proven credential a new entry shows drops that proof and Hits again. A claim key is tested by its claimant alone; without this, one its shower dropped and holds again (it stopped following P and follows again) is never proven again, the claimant's open standing one-sided for good. A filter false positive costs one Hit, and a close and open where the proof was the only one. A whole generation carries every shown credential, so it shows no change: the additions of the sharing points changed since the last acknowledged generation follow it (**read**: a credential shown again unproven would otherwise hide among entries the peer held, and counting a whole generation's entries as new would drop every proof at each periodic whole one).
- A claim key's entry names the head sync key its claim is bound to: its shower holds it while it holds that key's secret, its claimant while it holds the keyset the claim key comes from. A head that moves away and back (a side switched back) then drops nothing.
- `served`: the service mark the peer reported applied, one value per P, set once every outdated member of the open reported applied at that mark with no join of it under way or due. It replaces the spent list.
- The peer's statements (its open per P, its names), this side's acknowledged statements, found positions and rounds, both filters and their generations, `acked_pos`, the record position, wanted things and asks, heard heads (connection-lived).

A statement is the stating side's verdict and commands nothing: P is shared while both state it open. A peer's close never closes this side's open.

## What it replaced
One credential per level per open (a cached verdict), replace in place, the tester's newer gate, spent credentials, a peer's close closing this side's open with its crossing exemption and restated closes, re-marks at a close, and the Head ask on answers that moved no open. Re-marking keeps: another record of the pair going, a HeadMoved, a Hit or Head unanswered at release.

## Costs
- **Record**: `proven` holds at most one entry per credential of P this side shows or tested, whatever the peer does: a Hit is accepted only by a credential shown, an answer only to a credential tested. As `Credential` values (class, role, epoch), not beacons. An entry stays while this side holds the credential, so a source keeps a removed holder's proofs until the record goes. A row in notes/growth.md.
- **Wire**: no new message. An Offer already carries a Hit per credential the filter shows (strongest first); after first contact only credentials not proven are Hit, fewer than today's Hit-again after each close. Additions carry fewer entries than today's (the unproven ones of a changed sharing point, not all).
- **One-sided opens**: a source's open toward a peer that proved an epoch and then dropped it or stopped following P stands while the record does, outdated again at each rotation: one statement per rotation per such record connected, the peer's role followed, and no listing (a side lists an open only once the peer states it open). It answers no Head, tells no head move and shares nothing.
- **Judging**: per change of P, one verdict per record holding a proof of P (`judge_open`); the peer's role on P is read where the open would be served out.
- **Service by union**: an outdated member is served what supersedes every proven epoch at once, one `served` mark: no round per older proof.

## Protocol and promises
- Wire bytes: unchanged. Meaning: a close binds only its sender; a tester Hits every credential not proven; an addition shows a credential held unproven; HeadMoved goes where P is not served whole, not only where no open is held.
- What a peer learns (spec/sync-opens.md Properties): unchanged, "open" there read as open at both sides (**modelled** as enough: `AnswersHead`). A HeadMoved on an outdated open tells what a Head there answers already. A peer may state P open for nothing, so this reading saves messages to honest peers and withholds nothing from a hostile one: a removed holder that keeps its secret is told each head move and served what supersedes its epochs, as today.
- A removed holder: unchanged. It is served whole only by a credential of the head, which it does not hold, and a unit needing read only by a read proof of the head (**modelled**, `Safe` in both models); what supersedes each epoch it proved, as today.
- A one-sided open (this side open, the peer closed) may stand for as long as the record does. The side keeping it learns nothing by it: the peer answers every request naming P's units as for a unit it does not hold, and Head by its own open alone. What reads "open" for waiting, listing or keeping a connection must read the peer's statement too (`unanswered` in `wait_for` reads the open and its found position: to check in the build).
- A credential the peer proved and later dropped still counts here while this side holds it: the peer held it, and could have kept it. Today's opens outlive a connection the same way.
- Relied on, of spec/sync-opens.md: each side opens on its own proof judged on what it holds now (Principle, §4 The rule); a Hit and its answer are bound to their connection and a record is found only by its pair key, so a proof kept in the record is that peer's (§3, §5 Hit); statements are idempotent and owed until acknowledged (§3); a record that goes takes its proofs (§3 One record per pair, §6 Incarnations); judging runs at each change, connection or none (§6 Judging); superseding entries are wrapped under an epoch a holder of the proven epoch holds (§6).

## Against the fixes so far
Impossible under the design:
- Closes crossing an open statement, and the storm of closes re-marking (ad95b2448a, 3147b739c3, 6107cc5c2a): no close acts on the other side. **Modelled**: with the event rule put back (`OVC_peercloses`) both ends end closed for good; without it none does.
- One spent credential per point, then a list (e021c9f1ff): no spent credential.
- A tester whose credential went before the answer, the peer keeping its open for good (e021c9f1ff): the peer's open shares nothing and needs no rule. **Modelled** (B drops between Hit and answer).
- A Hit accepted on an open left as is never asking Head (e021c9f1ff): Head is asked on the verdict, not on what the answers moved.
- A store granted again staying outdated; a stale read proof keeping an older sync proof out (3c405f86be: a credential per level, the two-slot case of the set). **Modelled** (`OpensLevels`: `OLC_slot`, a read proof alone deciding the service, fails; the rule passes).
- The take's HeadMoved lost and restored (4c250044f5, 6107cc5c2a): owed by the cursor like any statement. **Modelled** (`OVC_noretell`).

Not touched by it, each with its own cause:
- A reader showing only head sync proofs (e021c9f1ff): what is admissible, an input.
- The pass gate, sealed invalid boxes, own invalid parts (engine lost access): engine verdicts, already of this form.
- Kept peers of links and locators (30c7016f27): already one predicate over what the node follows.
- A dialer that closed sharing nothing redials only on a change of its own (spec §1 Redial): a peer's change reaches it only by the peer's dial. Inherent to a closed connection.

Open issues:
- older-proofs-served-out-one-by-one: closed by it (service by union, one `served` mark).
- claimants-moved-while-away, first half: closed by it (the things whose claims a node tests are in the credentials' digest, so their move advances `changed_at(P)`). The second half (a claimant through a third node's thing opens nothing even connected) is untraced and separate.
- stranger-pends-removed-readers-commit: not an opens matter (which records a unit carries).

## Findings
- **Modelled**: with head moves told only where no open is held (today's condition), the design fails: a holder removed, served out, then granted again sits behind an outdated open that the role's return reopened, is told nothing and never asks Head (`OVC_notopen`). Told where P is not served whole, it passes. The build met the same shape before its outdated open was served out (3c405f86be).
- **Modelled**: a proof kept whatever the peer's filter adds fails (`OVC_forget`): a holder whose only credential is a claim key (it follows P without reading it), the source stopping to follow P and following again: the source's copy is gone, the holder's stands, the holder Hits nothing and its open is one-sided for good. The peer's close did this reconciling, crudely. With the additions carrying what is unproven and a shown proof dropped, it passes (`OV_forget`, `OV_forget_holder`).
- **Modelled**: the served mark must cover the proven set (`OLC_mark`): a removed reader served out by its read proof, then proving its sync proof, is never served what supersedes the sync epoch if the mark is the heads alone. One superseding mark per epoch, as built, is not the union's mark.
- **Modelled**: the head move told where the peer states P closed is needed (`OLC_noclosed`): a reader that stopped following P and follows again holds nothing; the source is whole by the read proof it still counts, the sync head moves, and the holder's claim at the head it heard is refused for good. At one level the clause is never needed (the head's move ends the source's whole open).
- **Modelled**: levels (`OpensLevels`): a holder at read, lowered, removed, granted again at either level, raised, each keyset rotated on its own. The reader class is served whole only to a reader and the stub class only to a holder; at rest a reader holds both heads, a holder at sync holds the sync head and no read secret, a removed one nothing (`OL_rule`, `OL_live`, `OL_forget`). Any proven credential of the head serving every unit whole fails `Safe` (`OLC_blind`).
- **Modelled**: the protocol always comes to rest (`OV_live`, `OL_live`), and at rest a granted holder reads the head, a removed one holding any epoch knows the head, and each side holds the other's statement as it is (`OV_rule`), over removals, rotations, two grants again, one connection loss, and the holder dropping its secrets at any point; the same for a holder with a claim key alone (`OV_stub`).
- **Read**: a fork's sides. A credential of one side's current epoch is of the head while this node's reading has that side; a switch away and back moves the verdict both times with no exchange. A claim key's entry survives the switch only if it is held by its bound key (What stays protocol state). A node keeping P in a blind store judges every side's head and cannot tell the peer's role, so it never closes served out, as today.
- **Read**: the model's `told` is a head told per P; the design's is the `acked_pos` cursor. They differ only where a HeadMoved comes due with no head move past the cursor (the peer closing beside a whole open), and there the peer's own change makes it ask Head.
- **Guessed**: role entries of a thing unit include every superseding entry, so the union of services is a chain and "best credential" would do as well. The union needs no such order, so the design does not rest on it.
- Not modelled: forks, a blind store, filters as bits (false positives), a Hit cut from a full Offer, listing, more than one sharing point, a hostile peer. The hostile cases are those of today's Hit and answer, unchanged: a peer adds no entry to `proven` but by proving a credential this side shows.

## As built
Where the build differs from The verdict. `OVB_*` are the model's positive instances run with these choices (core/test/tla/opens/README.md).
- **Head asked** where this side's open stands outdated, or it tests a claim key or holds no head of P, open or not; not where it holds a head, tests no claim key and holds no open. The design's "not whole" never holds for a side with no head (any credential is of the head there), which needs a heard head to take a claim; and Head names P, so asking wherever no open is held would tell every peer which things this node follows, at a Head per peer per change. **Modelled**: passes where the source holds every epoch (`OVB_rule`, `OVB_live`, `OVB_stub`: the holder's epochs are always shown, so it holds an open whenever it holds a head's secret). Fails toward a source holding none of the holder's epochs (`OVC_askclaims`; the design's rule passes there, `OV_behind`): issues/head-not-asked-with-no-open.md.
- **A whole generation shows no change**: it carries every shown credential, proven ones too, so the additions of the sharing points changed since the last acknowledged generation follow it, and its own acknowledgement reaches none of those changes. **Modelled** (`OVB_forget`, `OVB_forgetlive`): safe, and live only so. With the additions owed by the connection alone, a connection lost between the whole one's acknowledgement and theirs loses them, `acked_pos` already past the change (`OVC_wholepasses`: the stub's open one-sided for good).
- **A proof shown anew** is Hit again and kept until that Hit is answered on the connection (`Conn::again`): it leaves on a refusal, where no test Hits it, and when the connection lets the record go, P then re-marked. Dropping it at once closed the open between the drop and the answer at every filter addition crossing a proof (the peer's additions computed before the Hit it then accepted), relisting it. **Modelled** (`OVB_forget`, `OVB_forget_holder`, `OVB_forgetlive`): passes; unlike the rejected flagged variant it never outlives the connection. Safe by reading: meanwhile the open stands on a credential the peer did prove, as one it dropped would (Protocol and promises), and a peer showing it anew for nothing costs itself a Hit to answer.
- **A tested claim key** is held while tested or while its claimant keyset is (`Engine::holds_claimant`; the keyset's X25519 key is kept in the proof), since the heads it is computed at are a connection's. The model's holder holds a proven claim key for good, so its instances cover it. It serves the peer nothing a sync proof of the key's bound epoch would not: the answer proved that epoch's secret. Cost: a claimant keeps one proof per head it proved a claim at while it holds the keyset, each read at a judgement of an open not whole (notes/growth.md).
- The record keeps the open beside its proofs (`Open`: level, whole credential, service, found position), written in the `PROVEN` row. The level and positions are the listing's state; the rest is the last verdict, judged again when a record is read.
- A restore that loses this side's close leaves the peer holding it closed for good: the peer's close no longer re-marks. What a restore owes: issues/record-own-statements.md.

## Rejected
- **One credential per level** (as built) as the end state: still a slot with a replace rule; a third class (a claim key beside a sync proof) or a side switched back needs the next rule.
- **Proven kept past the credential** (as beacons): a secret's trace kept after the node dropped it; a credential held again is tested again at the cost of one Hit.
- **A shown proof kept until Hit again** (flagged, not dropped): **modelled**, fails. The holder still judges its open whole, so after a connection loss it asks no Head and has no claim key to Hit by.
- **Head answered by this side's open alone**: passes the model too, and tells a peer that closed every head move for as long as the record lasts.
- **No served-out close** (an idle outdated open for good): the member would hold a dialed connection up and count for waiting.
- **Head pushed as state** in place of HeadMoved and Head: a head per sharing point to every peer answered Head, the public's included.
