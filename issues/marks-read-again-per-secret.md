# Every mark of a thing is read again for each grant shown
> Summary: At a follower, one more grant of an actor M shown has each held header of M hashed again with every secret held of M: n headers and k members shown cost n·k hashes per member shown, n·k² in all.
> Priority: low
> Tags: performance, engine

`State::read_marked` (core/engine closure/evidence.rs) reads every secret held on the thing, so each header's row is due when any secret comes or goes. Read in the code, not counted at scale; the counter is "evidence: marks read".

**Direction**: an index kept by edits, as `Acts` is: a header that comes is tried with the secrets held, a secret that comes with the headers held.
