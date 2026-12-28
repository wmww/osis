# A delta replaced in parts comes back into history
> Summary: A delta is dated by the latest death among its dead writes, so one that left history after its first write was replaced is listed again once another is. Dating by the first death breaks the date of what the delta had replaced.
> Priority: normal
> Tags: spec, engine, retention, purge

Run, at every node (engine `history::rules::replacing_the_rest_brings_nothing_back`, ignored on this): `A.keeps(HOUR), B.puts("k", "entry"), C.counts("k", 7), C.snapshots(), wait(2 * HOUR), B.takes_out("k")`. The put left history an hour after the count replaced one of its fields; removing the entry dates it anew. spec/history.md Final says what left never comes back.

**The first death does not do** (run): W sets a field, B that field and another, C replaces the other. B leaves and may drop while its write to the field is live. Once X replaces the field, no copy of B is left, so W is dated at X and comes back where its body is held. Cause: a delta leaves while a write of it is live, though that write is what dates an older one.

**What it should be**: history is of parts. A part a delta wrote is in history until D after that part was replaced, and never again. The delta stays listed, as its author's, while any part of it is current or in history, and shows only those. The body stays held, unlisted, while a write of it is live: at most one such body per live write. Neither built nor modelled; open: how a node that holds the delta rewritten lists it in part. Rejected: "replaced means nothing of it is live", as text deleted from a longer paste would stay listed while any character of the paste stands.
