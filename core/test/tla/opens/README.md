# What a lost answer or a restore owes a record (TLA+)
> Summary: TLC model of spec/sync-opens.md §3 (Statements, Record position), kept while issues/record-own-statements.md is open: a shower and a tester, each record restored from a backup, connections lost with all in flight. `OR_*` pass; `ORC_*` are negative controls or rejected remedies and must fail the property named.

Run: `core/test/tla/run.sh opensrestore`. The models of opens as a verdict itself (`OpensVerdict.tla`, `OpensLevels.tla`) are retired (at `5ddcce8e71` under core/test/tla/opens/): notes/sync-opens.md (What the models showed) keeps what they showed, and each of their controls is a test in core/sync/tests/it/opens.rs.

A shower and a tester, each record backed up and restored (`Who`), connections lost with all in flight (a crossed dial's losing connection is one). A position counts the peer's statements written, a statement of the side's own made (`OwnCount`, carried in it) and a proof added at a Hit accepted (`CountProofs`); a position named at a take past the record's is a record lost. `Remedy` is what a statement whose answer was not read owes: `"doubt"` (the spec: unacknowledged from the step that makes it, stated again as it is now until answered), `"none"`, `"drop"` (a side whose peer's position is past the one it holds states again and the peer drops its statement) or `"replace"` (the peer keeps it until restated). A whole filter answering additions on a base the tester lacked is tested whole (`WholeTests`). One addition generation is unacknowledged at a time, which bounds the queues.

Properties: `Good` (at rest both hold a proof of each credential shown and held, each holds the other's statement as it is); `Stable` (a statement held as its sender's verdict, none of the sender's on its way, stands while the verdict does and no record is restored); `Cheap` (a side states only a verdict it cannot know the peer holds).

| cfg | checks | result |
|---|---|---|
| `OR_tester`, `OR_shower` | `Good`, `Stable`, `Cheap`; one credential, one drop, one loss, one restore of that record; `"doubt"`, `OwnCount`, `WholeTests`, `CountProofs` | pass (227,289 and 173,921 states) |
| `OR_tester2`, `OR_shower2` | the same at two credentials (by hand: `tools/heavy core/test/tla/run.sh opensrestore OR_tester2.cfg OR_shower2.cfg`) | pass (35,759,036 and 22,754,135 states; 286 s and 120 s at every core) |
| `ORC_unacked` | `"none"`: only a verdict that is not the acknowledged one is stated | fails `Good`: an answer lost, the verdict back where it was acknowledged, the peer holding the open |
| `ORC_owncount` | `OwnCount` off | fails `Good`: the tester restored from before a statement it made, the record resumed |
| `ORC_count` | `CountProofs` off | fails `Good`: the shower restored from before a Hit it accepted |
| `ORC_whole` | `WholeTests` off | fails `Good`: the tester restored from before a filter addition; no position moved |
| `ORC_wholeowes` | ... under `"drop"` with a side behind testing and adding everything again | fails `Good` alike |
| `ORC_drop` | `"drop"` | passes `Good`, fails `Stable`: an answer lost with its connection, the next take drops a statement that was right (a record's members unshared and joined again at each crossed dial) |
| `ORC_replace` | `"replace"` | passes `Good` and `Stable`, fails `Cheap`: a Hit's answer lost, the open acknowledged and unchanged is stated again (in the build: every open listed again) |
