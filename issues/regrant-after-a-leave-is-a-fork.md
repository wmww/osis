# A grant after a holder's self-removal is an open fork
> Summary: An admin granting a holder again (below admin) after that holder removed itself raises an open fork on an honest history: the grant is a lowering (spec/validity.md §1.1) and the earlier self-removal, needing admin by §1.4's least need, is its seed (§5.1). Its author trusts it as its own and drops the self-removal; every other reader has no side and holds the thing pending. Cause checked; direction guessed.
> Priority: normal
> Tags: perm, engine

Reproducer: osis-engine `it` `flows::rotation_within_role_keep_listed` (ignored on this issue): A grants M read, M leaves, A grants M read again, M leaves again. At X (admin) the timeline lists fork (A's second grant, M) with no side, so t is pending at X and its `ensure_rotated` rotates nothing (flows.rs, `still.is_empty() && rot.commits.len() == 1`). At A the walk drops M's first leave (`Status::Dropped`), at X it applies it.

Cause (checked by printing the timeline): `Walk::candidates` takes a lowering with any seed (`seeds_of`, unsigned); `seeds_alone` counts M's first leave since `need` gives a self-removal admin and the grant's value (read) does not meet it. §1.4 never puts it in question in the plain walk (the grant does not take h down against the hop as restored, which a self-removal leaves as it was), but §5.1 Seeds has no such clause.

Direction (guessed, to model first in roles-model `paths`): a seed must be one the lowering would put in question, i.e. its need met by the hop before it (the signed reading §5.4 already uses for fork lowerings), or a self-removal is never a seed of a lowering of its own hop. Either way honest histories with a leave and a grant again raise no fork; check roles-model's honest generator covers that shape.
