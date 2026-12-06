# Build the outside rules for derived epochs
> Summary: A party removed from the mint admin M reads new writes of a writer outside M indefinitely (no re-box comes), and a reader outside M granting by may-grant gives no claim; the outside rules of notes/epoch-derivation.md fix both and delete re-boxes and named epochs as heads. Spec, engine and tests to change.
> Priority: critical
> Tags: security, keys, engine, sync, spec

Cause checked in models (spec as written, not code): depjoint `E_f1` fails `NoLeak`, depcarry `E_f1` fails `NoServe` ("Invariant NoServe is violated": x, holding M's knowing keyset, writes under the derived read epoch its boxes name and serves y), depcarry `E_f2` fails `Conv` (h, granted by x, never finds a claim). The spec gives: spec/crypto.md §4 Established and current ("current until an epoch of M of greater n is named"), §4 Re-box ("before it encrypts under that epoch"), spec/wire.md §8 derived step secret from M's. Findings 1 and 2 of notes/adversarial-review-1.md.

What changes (the rules: notes/epoch-derivation.md, The outside rules):
- spec/crypto.md §4 Derived epochs: May derive (no holder outside M at r or above; write: none at all), Boxed (a grant publishes; the sync-or-above block goes), Re-box goes, named epochs become publishing entries judged as a box to M at their epoch of M (Stale), the inside block for an epoch an outside holder lacks; §3 `keys.0` `steps` gains the claim epoch; Established and current loses the named-head clause.
- spec/wire.md §7-§8: `steps` entry carries the claim epoch; one step secret formula, `thing step` goes.
- spec/sync-store.md §3 Head and Step key; spec/sync-opens.md §6 (no superseding entry by a box naming M's newer epoch); spec/permissions.md §3 (`steps`/`derived` validity stays through M; may-grant `keys.0` exception stays) and Same thing, other cost (state the junk step key difference).
- Engine: delete re-box (`Re-box` callers, head moves by named epochs), take-order at derived epochs; rotate a shared derived role random when an outside holder lacks it (due, and in the step rotating M); grants publish; one step key derivation.
- notes to update with the build: notes/dependence-proposal.md (design, Limits, Carriage), notes/carriage-design.md, notes/accounts.md, notes/permissions.md; depcarry's `ReboxHead`/`ReboxFirst`/`HeadByKeys` instances (`E_carry`, `E_split`, `C_pubkey`, `E_spoof`) and the today's-spec constants of depjoint and depcarry, which then go.
- Tests: an outside writer writing after M rotates is not read by the removed party; a reader outside M granting by may-grant gives a claim at once.
