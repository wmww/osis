# A thing's readers can always see its other readers
> Summary: Proposal (not built, not modelled): a hide-readers setting an admin turns on per thing. Grants that never gave write move to a writer tier of role data: writers see every holder, everyone else sees writers, admins and their own path. Rotation forces the line: whoever rotates boxes every holder. Costs: readers stop re-sealing, bridging and granting each other there. For Tess: yes or no.
> Priority: normal
> Tags: perm, crypto, sync, spec, tess-call

## The option
An admin turns on hide-readers for a thing (an admin-only role-class aspect). After that, readers and sync holders see who may write and administer, but not each other. Turning it on hides nothing already shared (No taking back). Turning it off shows what it hid.

## Who learns what
- **Admin, writer**: everything, as today. This can't be avoided: a writer rotates, and a rotation boxes every holder, so it has to see them all. The only way out is admin-only rotation, which notes/keys.md (Who rotates) rejects.
- **Reader**: the public tier (grants that gave write or admin, with their evidence and keys, the creation record, the public's grant). It also sees its own grant, its boxes and the grants on its own path (a member of holder H sees H's grant). Reader counts show only to within a factor of two (padding). Two readers that sync together learn they share the thing (proofs and opens show it).
- **Sync holder (a store)**: the public tier and its own grant. Today it sees the whole roster, so it gains too. Head keys and stamps are public tier, so it loses nothing.

## Mechanism
1. **Tier per grant.** A grant is in the writer tier for as long as none of its writes has given write or above. Its writes, its holder's public key record and the box records naming it go in a role section keyed by the **write** roles secret. The first write giving write or above moves the grant to the public tier, carrying its earlier writes along (promoting a reader shows its history). If a writer holds a writer-tier write on a grant that is public in its own timeline (written in parallel with the promotion), it logs a public-tier copy. Until that copy arrives, readers lack that write, as they would lack any removal not yet received. No public-tier verdict reads a writer-tier write: a write that is no longer hidden is public.
2. **Boxes found by claim.** A hidden holder's box is keyed by its claim key, not by its tid. The claim's W also opens the holder's own grant writes in that commit. A removal also gives a claim to the holder it removes, so a reader learns of its own removal. It sees a writer's removal in the public tier.
3. **Claim keys only writers compute.** Today any reader derives the step secret and can compute M's claim keys from M's public key, so it can confirm a guess that M holds the thing. Under the option, the step secret comes from the write roles secret. Holders still derive their own claim keys from their private key.
4. **Names.** A rotation's names for writer-tier departures go in its history box sealed under the write roles secret. A node that can't open them counts them as met. Readers never rotate, and they write no content, so a reader-tier departure never blocks anything they encrypt.
5. **Padding.** Writer-tier boxes and claims are padded to a power of two.
6. **Stubs and certificate copies** of the thing elsewhere are excerpted to the public tier, plus the path of the unit's own holder.

## What changes elsewhere
spec/keys.md §7 (Roles secrets), §4 (Boxes), §6 (Names), spec/validity.md §5.5 (Box records), spec/sync-store.md §3 (step key, claims), spec/sync-judgement.md §2 (Public key record, Copies, Stub), spec/data-model.md §9 (the setting), notes/keys-holders.md (Carriage, What readers see). Promise 2 holds as worded ("sees a holder"), but only writers re-seal hidden holders. issues/forks.md is unaffected: its contested lowerings are on hops of write paths, so public tier.

## Cost
- A second role section in role commits that write hidden grants, plus padding: up to twice the box bytes of a rotation (about 1.1 KB per padded box).
- One more secret in the step key.
- A grant made by a reader with `may_grant`: the reader can't write the claim, so the grantee finds its box once a writer re-seals it.

## What it gives up
- **Readers serving readers.** Readers no longer re-seal each other, carry each other's key changes (notes/keys-holders.md, When keys are current) or grant each other through the thing. A removal from a hidden holder reaches only as far as that holder's own nodes or a writer carry it. A hidden reader left out while no writer syncs stays out.
- **Finding peers.** Readers find writers, stores and peers they already know. They no longer find each other by roster.
- Strict hiding (readers never sync each other): would need opens and proofs that don't show the role. Dropped, as Tess allowed.

## Strongest alternative: show grants only as evidence
Readers see no grant at all, only those a held write's path names, so a writer shows only once it writes. Worse:
- It hides little more: every writer who writes shows.
- Readers lose all writer peers to sync with, Stranded targets and re-seals of writers.
- They can no longer judge covering for writer departures (names they don't see).

An intermediary thing per recipient is no answer (a thing with its own holders each, and the readers of the intermediary see each other).
