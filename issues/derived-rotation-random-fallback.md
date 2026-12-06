# A derived role's rotation falls back to random
> Summary: A rotator of a derived role of D holding no current, established, unblocked epoch of the mint admin M rotates it random (`rotation::derive_from` derives nothing, `osis_keys::rotate_leaving_out` draws random): a role derived by its history holding a random epoch boxed to M. Secure (M's next rotation makes that box stale, so D rotates again before anyone encrypts under it), but it costs D a rotation per removal from M, which derivation exists to avoid.
> Priority: low
> Tags: engine, keys

Read from the code, not run. A derived role has every holder through M, so no departure from D at that role is due a rotation: its own departures make it boxed (a grant outside M, the record grant lowered), and M's departures move it by M's rotation. What still asks for a rotation of a derived role:
- minting D (its first epochs): M blocked here, or its current epoch not established or foreign at this node;
- `rotation_due`'s pass-end clauses, read for every role alike: a withdraw of an unsuperseded epoch not current here (a derived epoch at M's older epoch is one), a read floor below a holder's, a re-key (`members::rekey_due`); and a blocked role where M's epoch is blocked.

So it is a mixed state, not a design need. To fix: `rotation_due` asks nothing of a derived role (its epochs move with M); minting under M rotates M first where this node may (`ensure_rotated`), and otherwise is the one case left random, stated in spec/crypto.md §4 Derived epochs. Whether D is an actor is read as it is now (`Core::is_actor` in `rotation::role_boxed`); un-making D is final (a closing part, spec/permissions.md §1 Close).
