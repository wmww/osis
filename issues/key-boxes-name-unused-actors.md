# The boxes of an actor's keys name actors nobody saw act
> Summary: Whoever follows an actor M sees in the clear the ID of each thing actor boxed at M's unspent keys, also of one that never acted: not its role, its record or its nodes, but that this ID reads M. A grant shown where it is used does not close this.
> Priority: normal
> Tags: tess-call, security, keys, sync

Bob's account has write on the team M, and M on the document T. Carol reads T alone. Before Bob acts on T, Carol's node holds no grant of Bob's account, no record of it and nothing about its nodes. It holds M's `keys.0`, whose boxes name the actor each is for (spec/keys.md §3 Boxes), so it knows the ID of Bob's account, and so that this account is in M if it met that ID elsewhere. A store of T the same. Seen in the world of `hostile::a_member_is_shown_where_it_acts` (osis-sync). What spec/sync-judgement.md says of it: Properties, Who is shown whom, "the thing actors boxed at M's unspent keys". A key actor's ID is the hash of its keys.

A follower needs no box of another: it seals to M's keys alone, and judges them by who signed the commit making them. It does follow the log of each actor a box is sealed to (spec/sync-judgement.md §2 Reach).

**Directions**: a log's copy of `keys.0` leaves out whom the boxes are for, the part split so its signature still covers it; or the boxes of a key go wholly into `secrets.0`, which no log carries, and Reach goes by grants alone; or it stands, and "only identifiable once they acted" is not promised of thing actors. Hiding them from a thing's own readers: issues/readers-see-readers.md.
