# A position taken under a node's old class of S outlives the class change
> Summary: A node raised from a stub of S to read can rejoin S at a source from a position the source served it as a stub, so entries logged there before are never shown to it. Breaks spec/sync-opens.md §6 Incarnations (Of the class). Full-size differential seed 66.
> Priority: normal
> Tags: sync

Seen at 1bd0a91cfc (convergence piece 2, streams half), `OSIS_FULL=1 OSIS_SYNC_START=66` of `differential::histories_hold_their_closure_plain`: node 2 ends holding S read and first synced, with no source showing an entry node 0 holds (the "caught-up reader lacks a must-hold body" class, issues/differential-classes.md).

What happens (trace of node 2): S is a member at node 0 as a stub (served role entries alone), node 2's holding is raised to read, S leaves the connection and comes back as a reader member, and its join names a cursor (where it stood as a stub) instead of joining from the start. The listing node 0 served while S was still a stub member there moved S's place to its end after the raise's pull from the start.

Before 1bd0a91cfc the same script passes by timing: the stub listing waited in hand for its bodies, so S left before its place moved (no reply applied after a member left moves where it stands). With messages applying at once the race shows.

Rule it breaks: a side whose own class of S changes keeps nothing of where S stood at any source. The class a source serves by is the member's class on the connection, which moves only when opens agree it, after the holding moved. Fix direction: keep with each place of S the class it was taken under and join from the start when a member comes back under another class; a reply served under the old class moves nothing. Wanted: a focused streams test (stub member, holding raised, stub listing applied, rejoin as reader).
