# A thing's derived head never moves at its direct holders
> Summary: Spec gap (carriage with keys): a node holding a shared thing D directly (a direct reader, a keeper) follows D's mint admin M as a stub, but no open it holds covers M, so it never gets M's rotations. Its head of D stays at the old derived epoch: it splits from D's other holders and serves a party removed from M the writes made knowing its removal. Modelled fix: a commit at a derived epoch carries M's rotation as a copy cut to keys.
> Priority: normal
> Tags: security, sync, spec

Checked in core/test/tla/depcarry (`E_carry` fails `NoServe`, `E_split` fails `Conv`; with the fix every instance passes).

- spec/sync-store.md §3 Head: "a rotation of T's mint admin moves T's derived head epochs at each node holding the mint admin's new epoch". A direct holder of D holds no epoch of M.
- spec/sync-set.md §2 Stubs: it follows M as a stub (record chain up to the first sharing point), served by M's thing unit in the stub class under an open covering M (spec/sync-opens.md §4 The shared set). Its opens are of D, whose role on M is none, so none covers M. Making them cover M would serve M's roster to every direct holder of anything minted with M, against spec/permissions.md (Properties, who sees the roster; issues/roster-shown-past-promise.md).
- The trace (`E_carry`): y removed from M; m writes under D's derived epoch at M's new epoch; h, a direct reader of D re-boxed at that epoch, takes the write without M's rotation; y shows its derived epoch at M's old epoch, which is still D's head at h, and h serves y the write. y cannot read it; it is service after removal all the same, and a keeper so placed also cannot compute D's derived write keys.

Fix (modelled as `Carry`): a commit made at, or boxing at, a derived epoch at M's epoch k is logged with M's rotation commit k as a certificate copy cut to keys (its keyset, no roster), under D's units, before the commit. An ended open by a superseded derived epoch is served up to where M's rotation was first logged at the serving node (spec/sync-opens.md §6), so the copy's position, not the carrying commit's. Cost: one copy per commit at a derived epoch (a node may drop it once it holds that rotation otherwise).
