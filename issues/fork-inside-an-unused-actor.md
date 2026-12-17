# A fork inside an actor that nobody used is unseen above
> Summary: Who follows an actor M does not learn that an actor N inside it forked while nothing in M's log was signed through N; it counts both sides' keys of M, and a writer above seals to both, so whom either side removed reads on.
> Priority: normal
> Tags: security, keys, perm, sync, tess-call

N holds a role on M, and M one on t. Two admins of N remove each other; M's writers, each on a side, rotate M, signing by their own grants on M. A holder of M counts its side's key alone. A writer of t that follows M for t counts both: N's grant on M is shown to nobody (nothing was signed through N, spec/sync-judgement.md §2 Logs), so it follows no log of N, holds no fork, is asked for no side, and seals t to both keys of M.

Seen in an engine world: node 0 and node 5 hold M on a side each with one current key, node 4 above with both. The same with the statements of M in its log, so leaving those out is not the cause: it follows from a grant being shown once used.

**Directions**: a rotation of M made for a change of N's keys names N as used; or a follower that finds two current keys of M, neither superseding the other, asks for what divides them before it seals to either.
