# Networking rework model (TLA+)
> Summary: TLC models of the sync streams and statements (spec/sync-streams.md, spec/sync-opens.md §3-§6), kept while issues/record-own-statements.md is open. `NetStream.tla`: node-wide log, cursors, Pull, joins, statements of each unit's open and the requester's own positions, the record position, restarts, record loss, restored or copied stores, deletion expiry, `Synced`. `NetShared.tla`: beacon filters, generations, pending set, Hit and tag, statements of each side's open, the record position, rotations and removals. Each rule of the design is a flag; turning it off finds a counterexample.

Files: `NetStream.tla`, `MCStream.tla`, `NetShared.tla`, `MCShared.tla`; cfgs `S_*` / `SN_*` (stream), `T_*` / `TN_*` (shared); `*N_*` are rule removals or findings, which must fail. Each cfg's first line says what it checks and why a failing one fails. `ASSUMPTIONS.md`: what is abstracted. The open rule, membership, holding and keeping in a blind store were modelled too (NetOpen, NetMember, NetHold, NetKeep: git history); core/sync's tests carry their controls.

## Run
`tools/heavy ../run.sh netstream1`, then `netstream2`, `netstream3`, `netstream4` (the stream instances in four parts, one hold each: together past the `heavy` wall limit; `S_restore` alone in the first, about 550 s of wall at load), or `netshared`, from this directory, or one cfg at a time by name (`S_echorestore.cfg`, `S_members.cfg` and `S_pres.cfg` by name only).

## Principle
A record says only what need not be sent again: each side states each change of its naming, keeps it until acknowledged and states what is unacknowledged first on a connection taking the record; a record older than what its peer was told is lost (a first contact). Nothing about data is inferred from absence: an entry leaves a node by a log event or a right holder's delete, a member leaves the stream by its server's statement, keeping the requester's own position while the connection lasts.

## Properties
- `NoWriteLost`: no node drops a write nobody deleted.
- `CaughtUpHolds`: a source judged caught up (L open, last pull reached its end, nothing announced since) holds nothing of L this node lacks, unless deleted somewhere.
- `CaughtUpServed` (spec/sync-status.md §1, both halves): caught up also needs the peer to have pulled this node's stream to its end and Applied it, nothing left to push; then the peer holds what this node holds, unless deleted somewhere.
- `PresenceSound` (`TrackPres`; spec/sync-judgement.md §4 `known`): caught up with a source, nothing this node holds as present there is missing there.
- `PresenceComplete` (`TrackPres`, no copied store): caught up both ways, an entry both hold this node counts its peer holding. `Echo` "applied" is the built design (spec/sync-streams.md §4 Reports): a server counts each Added it sent that its requester reported applied and told no refusal of (the requester tells, before its Applied, what it does not hold), and lists no Added its requester counts it holding, the count kept with the connection, outside a listing from the start; the Applied carries the requester's log end (the anchor), which the server's next Pulls to it name until a reply checked it, a server whose history lacks it answering from the start, and the held anchor is replaced only once checked (a newer one waits, with the counts it carries, and both end with the connection: a count stands only on an anchor checked on the connection that counts it); a listing from the start spends the held anchor where none waits. `Echo` "stream" (a requester streams back what it took) is a simpler stand-in the cfgs about cursors, joins and the shared set run, their rules not turning on how presence is learned.
- `DeletionsArrive`: a deletion the source's log still holds reaches a node caught up with it.
- `ServedRole`: nothing is served for a unit the peer has lost its role on.
- `ReconnectCost`: a from-the-start reply happens only if the record is gone or the store is a restored or copied one; a restart and a long absence never force one.
- `Settles`: the connection settles (liveness).
- `RuleHolds`: when quiet, L is shared at each side (its own open and the peer's open statement it holds) exactly when each side's rule holds on what it holds now; an open at one side alone shares nothing.
- `UntilEnds`: when quiet, no open rests on a proof a rotation made stale: the requester's report of passing `until` always arrives.
- `EpochReached`: a holder with L open on both sides at a rotation, no record lost, reaches the new epoch.

## Results
TLC 2.19, 12 workers. Positive cfgs pass; each `*N_*` fails with the listed property.

| cfg | scenario | result | states |
|---|---|---|---|
| S_loss | restart, record loss, delete, expiry, drop | pass | 5,503,551 |
| S_restore | b restored from a backup taken at any instant | pass | 6,427,000 |
| S_copies | b and its restored copy both live, one pair key | pass | 4,632,777 |
| S_join | a second unit joins a running stream, paged | pass | 2,466,867 |
| S_oneway | only the far side can dial | pass, `Settles` | 14,671 |
| S_live | settles after restart and drop | pass, `Settles` | 26,443 |
| S_lostans | `ReqStmt` (the requester's naming stated too, an answer page its answerer's statement, lost with a drop) and `Rejoin`: an answer naming L lost, the requester joins L from its record at the take before the server's restatement is answered, the server refuses; the join named again merges | pass, `Settles` | 36,020 |
| SN_lostans | ... `Rejoin` off: the refused join of a member left unjoined | fails `Settles` | |
| S_echo | `Echo` "applied": record loss, delete, expiry with trimmed replies, drop; `PresenceSound`, `PresenceComplete` (by hand: 62 s at 12 workers, past the module budget at one) | pass | 1,121,961 |
| S_echorestore | `Echo` "applied" in `S_pres`'s world: b restored from a backup taken at any instant (by hand: 506-597 s at 12 workers at load 30, a hold of its own) | not rerun since the statements rework | |
| SN_echotold, SN_echocount, SN_echodurable | an applied send counted though not held and not told; the filter with no send counted; the count kept with the record across connections | fail `PresenceSound`, `PresenceComplete`, `PresenceComplete` | |
| SN_echoanchor, SN_echocheck | no anchor: a restored b counted holding what it took after the backup (a's cursor still names a position there); the held anchor replaced by the restored store's first Applied, before a reply checked it | fail `PresenceSound` | |
| S_echowait | `Echo` "applied", two takes from a (`AuA`): b restored from a backup at any instant, one drop; `PresenceSound`, `PresenceComplete` (by hand: 27 s at 12 workers) | pass | 917,998 |
| SN_echowait | `Echo` "carried": a waiting anchor's counts taken at once, the anchor kept across connections: b takes e1 (a0) and on the next connection e2 (a1 waits), b is restored from between, the next connection checks a0 and promotes a1, and a counts b holding e2 | fail `PresenceSound` | |
| S_reportwin | `Echo` "applied": b lists a's e1, e2 in two pages (`PageK` 1), both pull; every applied page reports, a listing's too (one reply in flight: the server's `REPORT_WINDOW` never binds here, the model keeping every message an Applied names) | pass | 1,901 |
| SN_reportwin | `Echo` "window": a listing reports at its last page alone and a counts that page's sends only, its window passed, while b counts both pages': b streams e1 back never, and a never counts b holding it | fail `PresenceComplete` | 1,544 |
| S_pres | presence: deletes, expiry with trimmed replies, b restored from a backup (by name; `DeletionsArrive` off: a deletion the restored copy still logs, below a cursor a read at b past its expiry, never reaches a: spec/sync-streams.md §3, §4 Reading) | pass (89 s at 12 workers) | 7,705,077 |
| T_cred | two nodes, one credential | pass | 8,273 |
| T_gain | a credential gained while connected | pass | 33,007 |
| T_remove | role removed (the removed side applies no later rotation), drop | pass | 24,819 |
| T_recloss | record lost on one side | pass | 18,020 |
| T_copies | filter generations with two live copies | pass | 298,766 |
| T_hostile | peer answers any Hit, claims every credential | pass | 783 |
| T_until | rotation event served before the outdated open closes | pass | 41,310 |
| T_follow | rotation with `follow`: only a Push marked `report` is answered | pass | 28,504 |
| T_followdrop | ... and a drop after the rotation | pass | 322,603 |
| T_followrem | ... with a removal | pass | 156,714 |
| T_live | settles, with a rotation | pass, `Settles` | 77,001 |
| T_untildrop | rotation then a drop (by name, bounded) | pass | 322,489 |
| T_rot | rotation and removal (by name, bounded, no drop) | pass | 102,595 |
| T_rotdrop | rotation, then a drop, no removal (by name, bounded) | pass | 616,213 |
| T_followremdrop | follow, rotation, removal, a drop (by name, bounded) | pass | 1,892,246 |
| S_members | role gained and lost mid-connection, rejoin from lag (by name) | not rerun since the statements rework | |

Rule removals: `SN_infer_lit`, `SN_infer_knew` NoWriteLost; `SN_history` ReconnectCost; `SN_listdels` DeletionsArrive; `SN_inc`, `SN_copies`, `SN_joindur`, `SN_cursor`, `SN_rearm`, `SN_stmtkept` (statements forgotten at a drop: a close lost with the connection is never stated again) CaughtUpHolds; `SN_gate` ServedRole; `SN_bothpull`, `SN_lostans` Settles; `SN_servehalf` (caught up from the pulling half alone), `SN_applied` (a reply served to the end counted before the peer's Applied) CaughtUpServed; `SN_trim` (no trimmed reply: a cursor below an expired deletion reads on, presence keeps the entry) PresenceSound; `TN_untilack`, `TN_tag`, `TN_genbase`, `TN_stmtkept` (statements forgotten at a drop), `TN_fresh` (a filter arrival's new entries untested: a copy whose first test ran on no filter never tests the filter arriving later) RuleHolds; `TN_until` EpochReached; `TN_report`, `TN_cursorrep` UntilEnds.

## Findings
- Not load-bearing in NetShared once a filter arrival tests its new entries (`ArrivalNew`): testing the whole pending set (`TestPending`), `acked_pos` held to the position tested (`AckTested`), testing at arrival before later messages (`TestAtArrival`), re-marking at a close (`Remark`, `RepTested`), and the record position (`RecPos`, with `WholeNaming`): each off passes every world here. With one credential per side every arrival after a change carries it as a new entry; a world with two credentials per side would show which of them the spec still needs.
- `SN_naming`, `TN_naming` (issues/record-own-statements.md, the spec as written): a side that missed an acknowledgement of its own statement (lost with a drop: `TN_naming`; lost with a restore of its record: `SN_naming`) states nothing on the next connection while the peer holds a newer statement, and the two compute different shared sets. The positive cfgs run `WholeNaming` (a side whose peer's record position is past the latest the peer gave it states its naming first), a stand-in: the spec's rule (a statement unacknowledged from the step that makes it, a statement made moving the position) is modelled in core/test/tla/opens `OpensRestore`, where `WholeNaming` is `ORC_replace`. With it, `RecPos` is not load-bearing in NetStream's restore world (`RecPos` off passes there).
- `SN_leftvoid` (control, `LeftVoid` off): a member that left the stream keeps its position and presence past a reply from the start forced by an anchor naming no position at a restored source, and rejoins from the stale position counting what the source lacks. The positive cfgs run `LeftVoid` (a reply from the start drops what a member that left keeps; spec/sync-opens.md §6 Incarnations, built in `streams::pull`).
- `SN_echoanchor`: a send counted at its Applied with no anchor stands on no position of the requester's log, so a restore of the requester is not seen: a writes e1; b takes it and reports it applied, and a counts b holding e1; b is restored from a backup taken before, keeping a's record; a's stream cursor at b is below where b took e1 (b's stream skipped it), so it names a position of the restored history and no listing from the start follows: a counts it holding e1, which it lacks. The anchor ties the count to b's history as the echo's cursor did. Rejected: the count waiting until the requester's stream sent a cursor covering its event of the entry (an empty push where the filter skipped): with both replies paged neither side follows the other, a deadlock.
- `SN_pres` (spec/sync-streams.md §4 Applying, open): the spec lets only a listing from the start marked `trimmed` replace what a requester holds as present at the source; any other listing from the start (a cursor naming no position at a restored or copied store, a join from the start) leaves stale presence. Trace (`SN_pres`, 13 states): a and b connected; a backup c of b is taken; b writes e2; a pulls it (e2 present at b); b is restored from c, keeping a's record; a's cursor names no position in c's history, so c answers from the start, not trimmed; the listing ends without e2 and a still counts e2 present there (it would count e2 held elsewhere while that store lacks it). Proposed fix (the coordinator's decision): "A listing never treats an absent entry as deleted, except that a listing from the start (trimmed, a cursor naming no position, or a join from the start), once complete, replaces what the requester holds as present there for its members." `S_pres` passes with it, `SN_trim` shows the trimmed half is needed too.
- Presence completeness at a restored store (what holds, not a fix): an entry b deleted after a backup has its add event compacted away below a cursor a later reads at b; restored from that backup, the store holds the entry again under the same incarnation, and a's cursor, honoured there, never shows it. Only deleted entries come back so (compaction moves an event only on a deletion), so presence errs toward absent: data-safe, but a right holder never deletes the resurrected entry at a store keeping S in a blind store until something lists it again. `PresenceSound` checks the safe direction only.

## Rules these models do not reach
- NetStream, the rest of a partly answered Fetch asked before what came is applied (spec/sync-streams.md §4 Bodies): an event carries its entry; Fetch, bodies and fill order are out.
