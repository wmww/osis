# A frozen keyset is the one key input a reader writes, and nothing acts when it is junk
> Summary: The freezing grant, which a reader writes by may-grant, carries a frozen keyset nobody but holders of M's secrets can check: its step key (spec/permissions.md, Same thing, other cost, states this as the one standing difference) and the frozen epoch itself (no rule checks that its secret is the derivation it names). No rule makes a rotation due when a holder finds either wrong, so "until a writer rotates" has no bound, and a reader gains powers only a writer has on a random thing. Against Tess's rule (no observable difference by representation).
> Priority: normal
> Tags: keys, crypto, security, spec, tess-call

## Scenario
D minted with M, read and sync derived. R, a reader of M with may-grant, grants g read on D and writes the freeze.
- Junk step key: claims at the frozen sync epoch fail for every holder (a holder derives its claim key from the keyset's step key, spec/sync-store.md §3), for every later grant and re-seal at that epoch. Readers derive the real step key and so could see it is junk, but no rule (Encrypting under: covering, stale, past key access, orphaned; withdraws) makes a sync rotation due. It lasts until some unrelated rotation.
- Junk epoch: R boxes g and M a secret of its choosing, naming the frozen epoch by that secret's nonce (a box is checked only for naming its epoch, §4 Boxes). Every node takes it as D's current read epoch. If R seals M a box that opens to nothing, nodes through M hold no secret of the current epoch: writers find it orphaned and rotate (a forced rotation, a writer's power on a random thing); readers through M read nothing g writes until then.
- On a random D only a writer writes a keyset; a reader with may-grant boxes existing epochs only.

## Promise broken
Same thing, other cost, and Tess's rule as the brief for derived and boxed roles states it. The spec states the step-key face as accepted; notes/epoch-derivation.md (What cannot be had) names the alternative (a granter that may not rotate boxes no derived epoch, its grantee waiting for a writer).

## Direction
- At least: a node holding the frozen epoch's secret, or M's secret it names, that finds the frozen secret or step key not the derivation treats the epoch as orphaned (a writer rotates at its next pass). This bounds the denial by writers, as for a junk write key (notes/dependence-proposal.md, Limits).
- For Tess: whether a reader's freeze may stay a difference at all, or the freeze goes to writers only, with a reader's first share waiting for one.
