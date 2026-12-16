# An asked re-seal rewriting a holder's box can be refused
> Summary: a stranded report's asked re-seal (`Reseal::Asked`) rewrites every current box of the holder, whatever is there; a rewrite is a removal judged by Authority (spec/keys.md §14 Re-seal), so a re-sealer holding its role on A only through holder M, re-sealing M without showing M, gets its own commit refused (`Permission`). The trigger's re-seal puts only missing boxes and is not affected.
> Priority: low
> Tags: engine, keys, keys-rethink

Untested. Options: rewrite only boxes Authority allows (show M, or skip M's held boxes and put the missing ones), or refuse up front with a named error. An asked re-seal so refused stays asked and is tried again at each later pass end of the thing (bounded: one per current holder); the stranded holder still gets boxes from any other re-sealer. The refusal path is untested (no cheap shape refuses an asked re-seal while the holder stays current).

Not checked since 655fa901ce.
