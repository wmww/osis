# Opens: membership and ending as functions
> Summary: Design study (not built) for spec/sync-opens.md §3-§6: each side replicates the other's statements of what it names, with acknowledged positions; a unit is shared exactly while its own naming and the peer's latest statement both hold it, computed, never negotiated; an ended open stays open and serves below a cap the server computes, tells in order, and the requester's position never passes. Removes Digest, Members, Lost, Stopped, `until` on members, the `served` map, kept stops, the three ask sets and every close-and-find-again rule. Verdict, rules, what goes, costs, risks, build plan; model core/test/tla/net/NetMember.tla.

## Verdict
**Simpler and sound** for membership and ending: the model (NetMember) passes, and each rule's removal fails it, the seed-13 skip of issues/differential-classes.md among them. Nothing here trades away behaviour or performance Tess cares about; the one judgement call is dropping the digest's self-repair (Risks). **Not simplified**: opening itself (§5: filters, generations, Hits, Head, HeadMoved, claim keys and their bound heads) is authorization, already a replica-with-acknowledgement of the right shape, and stays; listing by the smaller side (O(smaller set) first contact) and its rounds stay.

## The problem
Today both sides keep a members set each mutates on its own events (finding, a name's answer, Lost, Stopped, a digest difference, a class move, `until` reached, a refused join) and the two must stay in lockstep. Every crossing of two such events on the wire or across a lost connection is a way to diverge, and each fix added a rule keyed on how a member closed (`Close::{Until, AtOnce, Left, Class}`, which stops are kept, `served`, "no Hit while an ended open stands", "a Hit on a lone open finds again", "a Lost answering one's own closes nothing found since"). An ended member closing at its `until` and being found again is the worst of them: the reopening races the Lost and the rejoin position (issues/differential-classes.md seed 13: node 4's rotation entries were logged just past the `until` it had judged; node 0 found S again before node 4 answered its Lost, rejoined from its stream position, and skipped them for good; the same crossing can leave S a member at one side only). Rules 4 and 6 rule out both: nothing closes at the cap, a cap computed live rises over entries logged past it, and the requester's position never passes a told cap.

## The principle
**A side's view of the shared set is a function of its own naming and the peer's latest statements; serving is capped by what the server holds now; positions are the requester's own.** Nothing about membership is negotiated, and nothing closes a member but a change of one of those inputs.

## The rules
1. **Statements.** A side's naming within an open of P is its own judgement now (it syncs S; it judges P covers S at the open's level; its class). It states, to each record whose connection is up, each change of it in the step that makes it: a unit (name with class, or gone) at its held-set log position, and its own open of P (level, or closed) at `changed_at(P)`. An answer to a name is a statement too. Listing (smaller side lists, the other answers) is a batch of statements, unchanged.
2. **Replica.** Each record keeps the peer's latest statement per P and per (P, S). A P statement "closed" clears that P's unit statements; a listing round's answers replace them. This is today's members, `asks`, `stub_asks` and `kept_asks` in one place: a store's naming founds a reader's kept unit from the replica, a stub's thing unit is shared once this side comes to name it.
3. **Acknowledgement.** A statement counts as told once the peer acknowledged its position, the peer acknowledging only what its record holds durably. On a connection taking the record each side first states every change past the acknowledged position: P statements for P whose `changed_at` passed it, unit statements from the held-set log past each open's found position. Statements are idempotent, so a resend is harmless. No Digest, no Members.
4. **Membership.** S is shared at a side exactly while, for some P, its own open of P stands and it names S there, and the replica holds the peer's open of P and its statement of S there. Joined and Left are the function's changes, computed at a change of an input.
5. **Order.** A side states a change before it acts on anything more: before its next join, and before it reads the peer's next message. So a join reaches the server only after the requester's statement, and a refusal reaches the requester only after the server's statement that ended S there: **a refused join is never acted on.** A decrease takes effect at once for serving (the server's own judgement is the authorization); the statement only tells the peer.
6. **Cap.** An open by a superseded epoch's credential stays open, **ended**: the server serves its members only up to a **cap**, the epoch's end as today's `until`, computed from what it holds now (it rises as a later superseding or ranked entry is logged; a newer credential lifts it). The server tells each change of a member's cap in the stream before any later stream message (a stream event, like `full`). The requester's position for a capped member never passes the cap it was told; at a cap that rises or lifts it joins again from its position. No Lost at `until`, no closing, no re-finding.
7. **Testing.** A side Hits P only with a credential newer than the one the peer opened P by (it knows: it sent that Hit). A newer one upgrades the open in place; its members do not move.
8. **Positions.** Where a member stopped is the requester's own position (and what its source showed), durable while a member, kept for the connection's life after. It joins from there; the server answers a join below where it last began holding S from the start, as one below its deletion horizon. A requester whose own class widens (stub to read) joins from the start; one dropping S forgets it.

## What goes
From the spec: §3 Agreement (Digest, units' digests, Members pages, the close of one-sided opens, the relisting on a units' digest difference); §4 Asks as a rule of its own; §5 the re-marks by a Lost and by a digest difference, and "a Hit on P open here finds its units again"; §6 almost whole: members re-judged into stays/ended/closed, `until` per member and per open, closing at `until`, the Hit refused after `until` was reached, ended opens finding units and going once found empty, "no Hit while an ended open stands", the closes while no connection holds the record, the class-move close, Lost and Stopped, Where it stopped's four cases. From spec/wire.md: Digest, Members, Lost, Stopped; Units carry statement positions; a cap event joins the stream's events.
From core/sync/src/opens: `Member` (`by`, `until`, `via`, `own`; `class` moves to the replica), `Record::stopped`, `asks`, `stub_asks`, `kept_asks`, `Conn::served`, `ending`, `Agree`, `peer_digest`, `Close`, `Leaving`, `Moved::{Until, Forgot, Gone}`, `stays_by`/`derive`, `Listing::seen`, the digest and Members handlers, Lost/Stopped handling, `sweep_opens`, `close_if_reached`; in streams, refused-join handling and stop bookkeeping.
Issues it should resolve by construction (check at build): issues/carriage-close-while-away-lists.md (a close while away is a statement past the acknowledged position, not a digest difference), issues/kept-unit-at-reader-dropped-at-head-move.md and issues/store-apart-never-reopened.md (an ended open no longer goes, so membership and founding hold across a head move), the seed-13 class of issues/differential-classes.md.

## What each §6 rule becomes
| Today | Becomes |
|---|---|
| A member stays while its credential is admissible and of the head | the function (rule 4); whole means no cap |
| Ended: gets `until`, served up to it, closes with Lost at it | stays a member; capped (rule 6) |
| A store source closes on Lost or at `until` | capped like any; the store stops by its own Stops and states gone |
| After `until` reached, a Hit on an older proof opens nothing | gone: nothing closed, nothing to reopen |
| Credential inadmissible / S left / join refused: close at once with Lost | own open closed or naming gone: a statement; a refusal is never acted on |
| Peer is no one: closes once no connection holds the record | unchanged (records, §3) |
| Closed while no connection holds the record: re-mark, digest finds it | a statement past the acknowledged position |
| Class no longer the declared one: close with Lost | a statement with the new class; the requester rejoins from the start if it widened |
| Lost / Stopped and reported positions | gone; the cap event carries the one position the requester cannot know |
| Where it stopped (four cases by how it closed) | the requester's own position (rule 8) |
| Ended opens find units, go once found empty, no Hit meanwhile | an ended open is an open (rules 6, 7) |

## Costs
- State per record: the replica (one row per (P, S) the peer named, as members and asks today), per open the found position (as today), per P the peer's open statement. Removed: members' `until`/`via`/`by`/`own`, stops, `served`, the digest.
- Reconnect: statements past the acknowledged positions, O(change) both ways; an idle one sends none (the digest's one message goes too). First contact: listing, O(smaller set), unchanged.
- A removed holder's ended open stays: one capped member per unit it shared, served nothing more, until its record goes (`RECORD_BUDGET`). Today it closed.
- Acknowledgements wait for the record's write (end of step): one step later than an answer goes today.

## Risks
- **No self-repair.** The digest also caught divergence from bugs; with statements idempotent and acknowledged only when durable, divergence needs a bug, and none is repaired. The sync differential should assert that both ends compute one shared set at quiet (NetMember's `Agree`), so a bug is found, not masked.
- The rule-5 ordering (state before acting) must hold in every path that changes naming, open or class; a path that changes naming without stating in that step reproduces `MN_instant`'s one-sided join. One code path for naming changes (the held-set log entry and the open's re-judgement) is the build's main care.
- The cap event is a new wire element, and "join below where the server began holding S is from the start" a new server rule; both are small.
- Not modelled: several units and opens at once ((P, S) keys, P statements clearing them), listing rounds, a crash between a record's write and its acknowledgement (assumed acknowledged only when durable), presence. A hostile peer's statements change only what it is served within opens the server judged itself (NetOpen covers the open rule).

## Requirements
No service after removal: the cap is the server's own computation at serve time (`Safe`; `MN_cap` fails). O(change) reconnect and O(smaller set) first contact: above. No designated node: nothing waits on a particular node. Keepers learn no structure and stubs get role entries alone: statements are today's names within opens, classes served as today. Forks (issues/forks.md): membership reads each side's own judgement; a side's head and caps follow its own side, nothing in it reads the other's.

## The model
core/test/tla/net/NetMember.tla: server A and requester B, one unit, a connection that drops and comes back with the record. `M_cap` (a removal, a certificate raising the cap, a regrant lifting it, a drop) and `M_member` (each side leaving and coming back, a stub widening, statements lost and resent) pass `Safe`, `NoRefusal`, `JoinsBounded`, `Agree` and `Complete`. Controls, each failing: `MN_caphold` (the requester follows the cursor past the cap: the seed-13 skip), `MN_caprejoin`, `MN_capfirst`, `MN_cap`, `MN_tellfirst`, `MN_resend`, `MN_instant`, `MN_widen`. NetOpen (the open rule) is unchanged. NetShared's `SReconcile`, `DeclineLost` and `LostRetest` flags model the digest and Lost that go; they are reworked or dropped with the build.

## Build plan
Each piece lands on its own; main may fail opens tests between 2 and 3.
1. **Spec**: rewrite spec/sync-opens.md §3 Agreement, §4 the shared set and Asks, §6 as the rules above; spec/sync-streams.md the cap event, the requester's held position and the server's join-from-start rule; spec/wire.md Digest, Members, Lost, Stopped out, positions in Units, the cap event in.
2. **Opens**: delete the members store and everything under What goes; add the replica, statements with acknowledged positions, membership computed at each input's change (Joined/Left as its diff); ack after flush.
3. **Streams**: cap events, the held position and rejoin at a rise, refusals ignored, join from start below where the server began holding S.
4. **Tests**: tests of removed rules go (opens:: Lost, Stopped, digest, ended-open finding, `served`), named in the commit; new focused tests: a cap that rises after the cursor passed it (seed-13 shape), a change and back before a statement, a statement lost with its connection, a stub widening; the differential asserts one shared set at quiet. Re-run the issues above and delete those solved.
5. **Models**: NetMember into core/test/tla/run.sh's list (done); NetShared's digest and Lost flags reworked or dropped.
