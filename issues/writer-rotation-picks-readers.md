# A writer's own epoch is still made by a rotation boxing the readers it picks
> Summary: a write is taken in only under an epoch a valid rotation commit makes (spec/keys.md §9), but a writer may rotate read and box whom it likes, so the divergence the rule closed for a box-only epoch (picked readers read a write, the rest never open it) stays through a valid rotation; whether that breaks a promise is open.
> Priority: normal
> Tags: keys, security

Cause checked: observer 5, granted write on y, rotates y's read boxing observer 4 alone (others left out with nothing recorded, `Engine::rotate_leaving_out`) and writes under the new epoch. The epoch is established at every reader (validity reads the author's role alone, spec/keys.md §4), so the write is taken in everywhere; sealed delivery opens it at 4 and at nobody else. A keys.0 body writing a made-up epoch's record is a rotation commit of it too (spec/keys.md §1), so `a_writers_own_epoch_establishes_nothing` closes only the form with no record.

What limits it: the epoch is blocked at each holder of its secret (§11, leaves a holder out with nothing recorded), so an honest holder re-seals or rotates and the history gives the rest the secret. Where every holder of it is the writer's own, honest readers never open the write.

Question: is a writer choosing which readers can open its write a broken promise (property 4 reads convergence over the same held commits), or a writer's to make, as a write never sent is? If broken, the direction is a judgement every reader can make alike (a rotation's boxes checked against the holders at its stamp), not more epoch rules.

## Wider than one write, and the direction
A rotation boxing only the writer's own nodes strands every other holder (spec/sync-status.md §4): readers read nothing new, other writers cannot wrap a write, and only holders of the new epoch can re-seal. One writer can so freeze the thing for everyone else; boxing any honest node self-heals (§14 re-seal).

Judging a rotation's boxes against the holders at its stamp does not work: honest rotations leave holders out too (no candidate keyset, a blocked epoch: §12 Seal), and which leave-outs are legitimate differs per node. Direction: a stranded holder that may rotate the role rotates at its upkeep (rotating needs only the role, §2), boxing every holder it can; stranded readers are then healed by any honest writer. What remains is a writer hiding its own writes, which is a write it never sent. Cost: a hostile writer can force one honest rotation per rotation of its own, until removed. Model before building (ForkIntake has the epoch machinery).

## The named epoch does not bind the section key
A reader opens a section by trying every read secret it holds of the thing (spec/crypto.md §4 Section), so the epoch a header names decides whether the part is taken in, not which secret it opens under. A writer can name an epoch taken in everywhere and seal under one only some readers hold (another side's, a box put later's): the same picked-readers face without a rotation of its own. If picking readers is a broken promise, the reader must open only under the named epoch (or the derived epoch its list leads to).
