# A node offers a side of a fork that cannot hold
> Summary: What trust settled stays standing though a side chosen after takes its ground away. So a node may offer its user a side that falls everywhere else: blind stores and newcomers refuse whoever has a role by it alone. Somebody revoked can bring it about. A fault of spec/validity.md §1.5 and §5.2, which osis-perm and the model follow alike.
> Priority: normal
> Tags: perm, sync, spec, security

**The story.** Ann let in Bob and Carl as admins of T.
1. Ann revokes Carl. Wes hears it and trusts it.
2. Carl revokes Bob, of whatever date (30 and 45 tried, Bob's revoke at 31). At Wes it falls, as Carl is out.
3. Ann and Bob revoke each other, neither having heard the other. Bob had not heard of 1 either, so his list does not name it.
4. Both reach Wes in one batch.

With nothing trusted, Bob's revoke of Ann falls and there is no fork. Were it to stand, 1 would fall, so 2 would stand and take Bob's revoke down: no side can hold it (§1.5, 3). Wes trusts 1, and is shown an open fork of 3. If he chooses Bob, 1 and Bob's revoke of Ann both stand, though the second strikes the first.

**The cause.** §1.5, 2: where trust is at rest in a loop, its takings there stand for good, and settling goes on. Here that is asked while 3 is undecided, so nothing speaks against 1. Carl's revoke then falls by it, and what is left is a plain loop of two. A choice (§5.2, "it stands, whatever strikes it") opens nothing that trust settled before, not even what the chosen taking strikes. So Bob's side stands only by something it takes down. The open reading is right, and the choice is the fault. The code: `Reading::work_out`, which settles one loop after another; in the model `Case::settle_from`.

Other shapes have the same cause: in place of 1 to 3 a leave of Bob's own, dated after his revoke of Ann and naming nothing, which a later grant write of Ann's (one with a list that leaves him admin) holds down at Wes.

**Who can bring it about.** Carl, once revoked, at will, where Ann and Bob fall out as in 3: his revoke of Bob may be made up after that and dated back. He needs the batch of 4, and has it where he is the first to give Wes both. Without him 3 is an open fork for everybody, which a store serves on both sides. By the leave, Bob alone can, or whoever holds his key for admin, and only against his own side.

**What it does.** T is pending at Wes until he chooses, as in any fork. If he chooses Ann, all is well. If he chooses Bob, a blind store serves neither Bob nor whom he let in since, newcomers read T without them, and nobody is told why. Where the two come in two batches, or Wes had not heard 1, nothing of this happens. A node on Bob's side from before leaves it once it hears Carl's revoke; there Carl is an admin in good standing.

**No key is let go of for good**: a blind store keeps every key that does not count there, and a reader each it has something under (spec/keys.md §9; `State::named`). Seen of the store, with the story played in the engine and the store opened again (the reader's half is read in the code alone): of the role commits that Wes and Bob made on Bob's side it drops no part. The text written there it does not keep, so that lies with the nodes of that side alone.

**To see it**: in core/test/roles-model, `FROM=234386 WORLDS=1 cargo test -p roles-model --test sides -- --nocapture` (the shape with the leave). That test passes over every world where the open reading leaves nothing undecided (`if m.unsure().is_empty()`), and the story above is one. With that line out, world 1154631 has Carl. Once mended, the line goes, or the test does not hold it.

**The mend**, in core/test/actor-model and not built in osis-perm: reasons first, sides last. What no side can hold falls for everybody, whatever else is still open: §1.5, 1 and 3 are asked of every undecided taking, and before trust. What is left open are the forks, the same at every node with the same commits; a node's trust and its user's choice answer these and nothing else. So the story above is no fork. In roles-model with trust asked last (`Case::sides_last`), of 20,000 worlds of `tests/sides.rs`, those it passes over among them, no side gives what the open reading rules out; with the order of today 152 acts or grants did. Also for two hostile admins together: actor-model, `a_side_that_cannot_hold_is_offered_to_nobody`.
