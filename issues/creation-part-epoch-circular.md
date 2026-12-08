# A creation part can decide whether its own epoch waits
> Summary: Seed 69027307860: whether epoch n3 of a mint admin waits depends on a record that only the minting's creation part brings, and that part waits on n3, so the result depends on arrival order. A grant re-pending after its thing's record goes leaves the live secrets index unlike a reopen (`index Table("secrets", ...)`), and the seed ends `missed by the wakes`.
> Priority: normal
> Tags: engine, keys, tests

Replay: `OSIS_ORDER_SEED=69027307860 OSIS_ORDER_LEN=60 cargo test -p osis-engine --test it -- --ignored --exact order::held_set_decides_plain`, which fails with `applied by a full scan, missed by the wakes`.

Shrunk history (3 steps; the `check` cfg the replay prints): `Lower { by: 0, t: 1, holder: 2, at: 5, to_read: false }`, `New { by: 0, admin: 4, write: true }`, `SetGrant { by: 0, t: 3, holder: 2, role: Some(Role::Write) }`. Node 0 lowers 2 on t1, which rotates t1 to n3; mints thing Z under t1; and grants 2 write on Z. The minting is a content commit, and its parts, `created.0` on Z among them, name t1's n3.

Checked by probe:
- Rotation first: n3 waits, the minting waits (`Epoch`), and the grant pends on `UnknownCreated(Z)`.
- Minting first: the minting joins and Z's record is learned. When the rotation comes, n3 waits and `atomic::wait_again` moves the minting's parts to their pending copy, and `forget_created` drops Z's record. The grant then re-pends through `pend_again`, which now reads whether a part is still judgeable rather than only its validity flag. Later a retry joins the minting's `t:reg.0` part with n3 judged not waiting (`late_parts`, from `retry_pending`), so n3's wait flips while the held set does not move.
- At the end of the minting-first delivery, the live secrets index of t1 lacks n3's entries and the store opened afresh has them (`opened from the persisted index ... Table("secrets", t1)`).

Cause guessed: `Core::named_held` counts a holder's keyset as held when no keyset of that holder is known below it ("names nothing it lacks"). That makes n3's wait (`rotation::members::waiting`) depend on what is known of the holders its boxes name, and Z's record and minting move that. It is the same kind of rule as the one `wait_again` closes for write epochs: an unknown input that counts as met, and is not judged again once it becomes known. The order-independent reading is the least fixed point, where a part never supports the epoch it waits for. Next step: trace which holder's keysets the minting makes known, and why the retry sees n3 established.

The hand test written for this (3 steps, comparing rotation first with minting first) is kept out until this is fixed; the shrunk history above rebuilds it.
