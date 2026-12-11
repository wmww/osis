# Opens as a verdict (TLA+)
> Summary: TLC model of notes/opens-verdict-design.md, kept until issues/opens-as-a-verdict.md is built: one sharing point, a source and a holder removed, rotated past and granted again; an open as a function of the credentials proven and what each side holds.

`OpensVerdict.tla`; `OV_*` pass, `OVC_*` are negative controls and must fail `Good`. Abstracted: the stream is two atomic steps with their report; the source's filter is read as it stands; only the holder tests; one role, no forks, no listing.

Run: `tools/heavy --short core/test/tla/run.sh opensverdict`.

| cfg | checks | result |
|---|---|---|
| `OV_rule` | `Safe` (whole only to a granted holder), `Good` (at rest a granted holder reads the head, a removed one holding an epoch knows it, statements held as they are); two grants again, one connection loss | pass |
| `OV_live` | the same and `Live` (the protocol always comes to rest); one grant again | pass |
| `OVC_notopen` | head moves told only where no open is held | fails: served out, then granted again: the outdated open is back, no head move told, Head never asked |
| `OVC_noretell` | a HeadMoved lost with its connection not owed again | fails |
| `OVC_norestate` | a statement lost with its connection not stated again | fails |
| `OVC_peercloses` | a peer's close closes this side's open and re-marks it | fails: both ends closed for good |
