# A join by replaced keys brings a node to a set it had not picked
> Summary: A succession that replaces two sets is gone by where a node picks it at one of them, though at the other it goes by a rival of it. Whoever holds keys of a lower line that a whole succession took unnamed so makes its own write key current at a node that had read all in time.
> Priority: normal
> Tags: security, perm, tess-call

Found by `perm names::repro_replaced_keys_move_no_node`: 14 of 3000 random worlds. The smallest: actor F with admin key 1 and write key 2.
- Honest: 2 → a (lower). 1 → B (whole; it does not name the first). B → c (lower), c → d (lower). A node goes by all, with d current for write.
- Whoever holds a's key and c's, both replaced: {a, c} → x (lower).
- At c the node goes by d, the rival of x that it had first. But it goes by a too, as nothing else replaces the first set's write key, and x is the one succession that replaces a. So it comes to x. As x replaced c, whose whole set B still stands, x stands too: its key is current beside d's.

The rival is shown as a fork of the keys at c, yet the node reads and seals by both, against spec/actors.md §3.3, 2.

## Direction
One line in spec/actors.md §3.3: a node goes by a succession only where it picks it at **each** set, of those it has come to, that this one replaces. With that in osis-perm no world of 60,000 moved a node by replaced keys, and all else stayed as it was. roles-model needs the same line.
