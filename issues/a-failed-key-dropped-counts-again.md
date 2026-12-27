# A key that failed counts again once what failed it is dropped
> Summary: A key that does not count is spent, so its record goes; then what failed by it counts, and its own header still supersedes. Nodes holding the same commits read different current keys at rest.
> Priority: normal
> Tags: keys, engine

Seen in a run: osis-engine `keys::boxes::a_box_sealed_to_a_key_that_fails` (ignored on this). Not modelled.

**Smallest example.** #3 wrote team N and was removed. By its own build it then makes a key j of N, which could have applied (spec/validity.md §1.9), so all hold its commit, and it fails (its `keys.0` part is invalid). #1, a hostile writer of M, which N reads, makes M's key k and seals N's box to j. k supersedes M's key old. At rest, with every commit held by all:
- #0 reads N. j does not count and no section names it, so it is spent there (spec/keys.md §9), and its record goes. A key whose record is not held counts (§1), so k counts: current keys {k, ...}, old superseded.
- #4 does not read N, so it keeps every key of N that does not count. k fails by j, supersedes nothing: {old, ...}.
- #1 and #2 do not read N either, but read M: k fails there, so it is spent, and its record goes. Its commit is then a header that says it supersedes old and nothing says it made no key that counts: neither k nor old is current.

**Cause.** Two rules of spec/keys.md §9 and §1 together: a key that does not count is spent, and the drop takes away the one thing that says so. Whether a key counts then turns on what a node dropped before, against spec/validity.md, Determined.

**What it does.** Writers go on, as each that opens no current key rotates. Two writers may write under keys the other reads as superseded, and a hostile writer can cause a rotation at each writer once per key it makes.

**Direction.** A key that does not count keeps its record (its `keys.0` part, about 1.3 kB) at every holder; its `secrets.0` part may go as spent. A header alone then always is of a key that counted. The cost is one record per key that failed, which only one who could once write can make.
