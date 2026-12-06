# A sync holder with may-grant cannot grant sync on a derived thing
> Summary: The grant freezing a derived sync epoch must write its step key and claim epoch, which only a reader computes, so a holder of only sync with may-grant can grant sync on a thing whose sync is boxed but not on one whose sync is derived (the engine refuses: "no current read secret held"). Who may grant depends on the role's state, against spec/permissions.md, Same thing, other cost.
> Priority: normal
> Tags: keys, crypto, spec, engine

## Scenario
P holds sync on M, with the may-grant flag; D is minted with M. P's path gives may-grant on D at sync (spec/permissions.md §2). P grants g, an actor outside M, sync on D.
- D's sync boxed (random or frozen): P boxes g at the current sync epoch, which needs only the sync secret it holds. Works (its claim block is dummies, as for any granter holding no step secret).
- D's sync derived: the grant freezes sync (spec/crypto.md §4 Derived epochs, Freezing), and a frozen sync keyset must carry `step_key` and `claim` (spec/wire.md §7: absent is bad input). The step secret takes the roles secret of a read epoch (spec/sync-store.md §3), which P lacks. P cannot write the grant; `flows::grants::freezing` returns `Misuse("no current read secret held")`.

## Promise broken
Same thing, other cost: an act is allowed under the same conditions whatever the epochs, made by whoever may make it with what it holds (notes/dependence-proposal.md, The requirement 1-2).

## Direction
The freeze asks the granter for something the act itself does not need. Options:
- Let a frozen sync keyset carry no step key where its granter holds no read epoch; the first reader's re-seal or a writer's rotation supplies one. Claims at that epoch wait meanwhile (a random epoch always has one), so this narrows the gap without closing it.
- Take the step secret of a frozen sync epoch from something every sync holder through M derives but no store holds, so the freezer always computes it. Check against why the step secret takes a read roles secret (claims written only by readers).
- Model first: depcarry rotates read and sync together and never freezes only sync.
