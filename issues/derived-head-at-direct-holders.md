# A thing's derived head never moves at its direct holders
> Summary: Spec gap (carriage with keys): a node holding a shared thing D directly (a direct reader, a keeper) may take a write at D's new derived epoch before the rotation of D's mint admin M that moved D's head, and serve it to a party removed from M. Modelled fix: a commit at a derived epoch carries M's rotation as a copy cut to keys, logged before it. Not written: a keys cut of M's rotation shows M's holders, more than keys need.
> Priority: normal
> Tags: security, sync, spec, tess-call

Checked in core/test/tla/depcarry (`E_carry` fails `NoServe`, `E_split` fails `Conv`; with the fix every instance passes).

- The spec does carry M's rotations to D's holders, just not in order: M is on D's roster by its record grant, so M's public key record (its current `keys.0` commits, cut to keys) goes under D's unit, in the walk's cut too (spec/permissions.md §4 Public key record, Copies). The model has no public key records, so `E_split` (`Conv`) is likely the model's gap, not the spec's (guessed, not traced); `E_carry` (`NoServe`) is the spec's: nothing logs M's rotation before a commit at the derived epoch it gives.
- spec/sync-store.md §3 Head: "a rotation of T's mint admin moves T's derived head epochs at each node holding the mint admin's new epoch". A direct holder of D holds no epoch of M.
- spec/sync-set.md §2 Stubs: it follows M as a stub (record chain up to the first sharing point), served by M's thing unit in the stub class under an open covering M (spec/sync-opens.md §4 The shared set). Its opens are of D, whose role on M is none, so none covers M. Making them cover M would serve M's roster to every direct holder of anything minted with M, against spec/permissions.md (Properties, who sees the roster; issues/roster-shown-past-promise.md).
- The trace (`E_carry`): y removed from M; m writes under D's derived epoch at M's new epoch; h, a direct reader of D re-boxed at that epoch, takes the write without M's rotation; y shows its derived epoch at M's old epoch, which is still D's head at h, and h serves y the write. y cannot read it; it is service after removal all the same, and a keeper so placed also cannot compute D's derived write keys.

## What a keys cut of M's rotation shows
More than keys need (keysets, salts, epoch names). Cut to keys (spec/permissions.md §4 Copies), the copy holds M's whole `keys.0` part and, beside it, the rotation's grant-class parts on M, each with its evidence:
- `sealed` box records, keyed by `box_key` whose `holder` is each holder the rotation boxes (spec/wire.md §7): M's read and sync holders;
- `left_out`, keyed by each holder left out, with its causes' commit IDs;
- the rotation's grant writes on M (the removal of y) and their evidence (the rotator's grants on M, with records).

So a direct holder of D would see M's roster and who left it. The property allows a reader of D to learn who holds roles on D through M (spec/permissions.md Properties, who sees the roster), so arguably not a leak to direct readers; a keeper of D holding only sync is promised less (spec/sync-store.md §2 What a sync holder learns). The public key record already shows the same today, so `Carry` adds order, not exposure. To decide before writing it: either a narrower **keys-only cut** (keysets of the rotated roles alone, no `sealed`, `left_out` or grant parts), whose evidence (the rotator's grants on M) still names part of M's roster, and without which a direct holder cannot judge the rotation valid; or accept that D's holders see M's roster (issues/roster-shown-past-promise.md).

## Fix (modelled as `Carry`)
 a commit made at, or boxing at, a derived epoch at M's epoch k is logged with M's rotation commit k as a certificate copy cut to keys (its keyset, no roster), under D's units, before the commit. An ended open by a superseded derived epoch is served up to where M's rotation was first logged at the serving node (spec/sync-opens.md §6), so the copy's position, not the carrying commit's. Cost: one copy per commit at a derived epoch (a node may drop it once it holds that rotation otherwise).
