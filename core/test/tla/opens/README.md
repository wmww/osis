# Opens as a verdict (TLA+)
> Summary: TLC models of notes/opens-verdict-design.md, kept until issues/opens-as-a-verdict.md is built: one sharing point, a source and a holder removed, rotated past and granted again; an open as a function of the credentials proven and what each side holds. OpensVerdict: orders, loss and crossings at one level; OpensLevels: read and sync, atomic steps.

`OV_*`, `OL_*` pass; `OVC_*`, `OLC_*` are negative controls and must fail the property named.

Run: `tools/heavy core/test/tla/run.sh opensverdict`, `... openslevels` (one after the other: one directory).

## OpensVerdict
Abstracted: the stream is two atomic steps with their report; the source's filter is read as it stands, but for the generation after it follows P again; only the holder tests; one role, no forks, no listing. Head is answered by an open only where both sides state it.

Constants of the build's choices (notes/opens-verdict-design.md, As built): `Ask` (where Head is asked; the build's is `"moved"`), `ReHit = "kept"` (a proof shown anew kept until its Hit is answered on the connection), `Whole` (the generation after the source follows P again may be a whole one, its additions after it), `SrcFrom` (the source holds no epoch below it; the holder starts at epoch 1, granted at `SrcFrom`). `OVB_*` are positive instances with the build's choices.

| cfg | checks | result |
|---|---|---|
| `OV_rule` | `Safe` (whole only to a granted holder), `Good` (at rest a granted holder reads the head, a removed one holding an epoch knows it, statements held as they are); two grants again, one connection loss | pass |
| `OV_live` | the same and `Live` (the protocol always comes to rest); one grant again | pass |
| `OV_stub` | `OV_rule` for a holder following P without reading it: its only credential a claim key | pass |
| `OV_forget`, `OV_forget_holder` | the source stops following P and follows it again: its additions show what it holds unproven, the holder's proof of a shown credential goes and is Hit again; a stub, a holder of epochs | pass |
| `OVC_forget` | a proof stands whatever the peer's filter adds | fails `Good`: the stub's open one-sided for good |
| `OVC_notopen` | head moves told only where no open is held | fails `Good`: served out, then granted again: the outdated open is back, no head move told, Head never asked |
| `OVC_noretell` | a HeadMoved lost with its connection not owed again | fails `Good` |
| `OVC_norestate` | a statement lost with its connection not stated again | fails `Good` |
| `OVC_peercloses` | a peer's close closes this side's open and re-marks it | fails `Good`: both ends closed for good |
| `OVB_live`, `OVB_stub` | `OV_live`, `OV_stub` with the build's Head ask (`Ask = "moved"`: the open stands outdated, a claim key is tested, or the record holds a head move the source told, until a Head answered after it is tested at) | pass |
| `OVB_rule` | `OV_rule` so (2.7M states, by hand) | pass |
| `OVB_forget`, `OVB_forget_holder` | `OV_forget`, `OV_forget_holder` with the build's Head ask, `ReHit = "kept"` and `Whole = "holds"` (by hand) | passed with `Ask = "claims"` (6.1M and 1.8M states); not run to the end with `"moved"` (past a hold's limit at one worker) |
| `OVB_forgetlive` | `OVB_forget` at two epochs with `Live` | pass |
| `OVC_wholepasses` | the additions after a whole generation are owed by the connection alone (its acknowledgement passes the change) | fails `Good`: lost with the connection, the stub's open one-sided for good |
| `OV_behind` | `SrcFrom = 2`: the holder behind a source holding none of its epochs; Head asked wherever the open is not whole, closed included | pass |
| `OVB_behind` | ... with the build's Head ask (78,795 states) | pass |
| `OVC_askclaims` | ... no Head asked for a head move told | fails `Good`: the holder holds its own head's secret, so tests no claim key, and holds no open: told the head moved, it never asks |
| `OVC_askmoved` | ... the head move told kept by the connection alone, until the Head is asked | fails `Good`: the connection lost between the HeadMoved and the ask |
| `OVC_askanswered` | ... kept by the record until the Head is answered | fails `Good`: the head heard goes with the connection before its claim key is Hit |

## OpensLevels
A sync and a read keyset, each rotated on its own; the holder at read, lowered to sync, removed, granted again at either, raised; it may stop following P and follow again holding nothing. Atomic: a Hit with its answer, a Head ask with its answer, statements read as they stand. P's thing unit is in the reader class while the holder holds a read secret and the open is at read at both, in the stub class while it holds none.

| cfg | checks | result |
|---|---|---|
| `OL_rule` | `Safe` (the reader class whole only to a reader, the stub class only to a holder), `Good` (at rest a reader holds both heads with both levels whole, a holder at sync the sync head and no read secret, a removed one nothing); two grants (three: 644k states, by hand, pass) | pass |
| `OL_live` | the same and `Live`; one grant (two: by hand, pass) | pass |
| `OL_forget` | `OL_rule` with the holder stopping to follow P once; two epochs per keyset (three: 5.8M states, by hand, pass) | pass |
| `OLC_blind` | any proven credential of the head serves every unit whole | fails `Safe`: a reader lowered to sync is served the reader class whole |
| `OLC_slot` | a proven read proof alone decides the service | fails `Good`: a reader lowered to sync is never served whole |
| `OLC_mark` | the served mark is the heads alone | fails `Good`: served out by its read proof, a removed reader is never served what supersedes its sync proof |
| `OLC_noclosed` | no head move told where the peer states P closed | fails `Good`: whole by a read proof the holder dropped, a sync head move is never told |

## OpensRestore
The proofs half of issues/record-own-statements.md: a shower and a tester, each record backed up and restored (`Who`), connections lost; positions counting the peer's statements written and (`CountProofs`) proofs added at a Hit accepted; at a take a position past the record's is a record lost, a side behind its peer's position restates and the peer drops its statement (`Owes`), and tests and adds everything again (`OwesTests`); a whole filter answering additions on a base the tester lacked is tested whole (`WholeTests`). One addition generation is unacknowledged at a time, which bounds the queues. `core/test/tla/run.sh opensrestore`.

| cfg | checks | result |
|---|---|---|
| `OR_tester`, `OR_shower` | `Good` (at rest both hold a proof of each credential shown and held, each holds the other's statement as it is); one credential, one drop, one loss, one restore of that record; `Owes`, `WholeTests`, `CountProofs`, no `OwesTests` | pass (131,095 and 86,432 states) |
| `OR_tester2`, `OR_shower2` | the same at two credentials (by hand: `tools/heavy core/test/tla/run.sh opensrestore OR_tester2.cfg OR_shower2.cfg`) | pass (19,567,156 and 9,953,523 states; about 500 s each at one worker) |
| `ORC_owes` | `Owes` off | fails `Good`: an acknowledgement lost, the verdict back where it was acknowledged, the peer holding the open |
| `ORC_count` | `CountProofs` off | fails `Good`: the shower restored from before a Hit it accepted |
| `ORC_whole`, `ORC_wholeowes` | `WholeTests` off; and with `OwesTests` | fails `Good`: the tester restored from before a filter addition; no position moved |
