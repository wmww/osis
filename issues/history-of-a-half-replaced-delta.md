# A delta replaced in parts comes back into history
> Summary: A delta is dated by the latest death among its dead writes, so one that left history after its first write was replaced is listed again once another is; dating by the first death breaks the date of what the delta had replaced.
> Priority: normal
> Tags: spec, engine, retention, purge

Run, at every node of the harness (engine `history::rules::replacing_the_rest_brings_nothing_back`, ignored on this): `A.keeps(HOUR), B.puts("k", "entry"), C.counts("k", 7), C.snapshots(), wait(2 * HOUR), B.takes_out("k")`. The put left history an hour after the count replaced one of its fields. Removing the entry replaces the rest, dates the put anew and lists it for another hour. spec/history.md Final says what left never comes back.

**Dating by the first death does not hold** (run: `setting::a_body_dies_at_its_latest_death` fails under it). W sets a field, B that field and another, C replaces the other. B leaves and may drop while its write to the field is live, and then W is dated by a snapshot's copy alone. Once X replaces the field, no copy is left, so W is dated at X and comes back where its body is still held. By the latest death the same happens once B leaves half replaced (read).

**Cause**: a delta leaves while a write of it is live, though that write is what dates an older one. A cover moves no date only where a delta drops after everything it replaced left.

Two rules that close it (argued, neither built nor modelled):
- **Replaced means nothing of it is live.** One rule, one date (the last death). But text deleted from a longer paste stays listed while any character of the paste stands, whatever D says.
- **Listed until D after the first death, kept until D after the last.** A deleted part is inaccessible on time, and the body stays held, unlisted, while a write of it is live: at most one such body per live write. Two bounds where there is one.

**What it should be**: history is of parts. A part a delta wrote is in history until D after that part was replaced, and never again. The delta stays listed, as its author's, while any part of it is current or in history, and shows only those parts. That is the second rule for access with the paste of the first kept in view. Not modelled: how a listing reads a delta in part at a node that holds it whole, and at one that holds it rewritten.
