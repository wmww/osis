# Make the public a normal actor
> Summary: vision/abstract-model.md: anyone may act through the public at whatever role it has, and nobody is admin of it. Spec and core cap it at read without may-grant, let no path pass through it, and refuse it as mint admin.
> Priority: normal
> Tags: perm, engine, keys, sync, api, spec

Core does not restrict sound arrangements because they are easy to misuse; apps can guard against accidental grants. After issues/deputize.md.

**Spec**
- permissions.md §1.1, §2.4: any role and flag; nobody is admin of it, so it has no grants, cannot be closed, and its grants are never self-revoked or self-lowered. §1.3: it may be a mint admin, and the record chain stops there.
- permissions.md §1.4: a path may step through `Tid::PUBLIC`. The commit is still signed by a real key actor k as S, by the key hop (k, S). Entering the public needs no grant and caps nothing; the outgoing hop is judged like any. A grant write on (the public, T) is never a self-revoke, even where its path lists the public last.
- keys.md §2: a thing minted with the public has no derived key. It starts with a sealed one, stored in the clear for the public.
- validity.md §3: evidence for such a path needs no record of the public, but still S's record and key grant, and the grant writes on (the public, next).
- sync-opens.md, sync-store.md: how writers acting through the public stamp and delete at blind stores, and what a store needs to check the key of an author that is not on the target's grants.

**Code**: osis-perm `path.rs` (`shape`, `leave`) and `graph.rs` (stepping into the public uncapped, never giving admin on it); engine `flows/grants.rs`, `engine/roles.rs` (`node_role`), `engine/write.rs` (`check_mint_admin`, paths, minting), `keys/read.rs` (`derives_from`), `sync/peers.rs`; the docs of `ActorKind::Public` and `Osis::grant`. The refusals in core/osis/tests/it/sync.rs give way to end-to-end tests.

**Model first** (roles-model): paths through the public at write, admin and may-grant; the public -> M -> T; lowering its grant, also by its own admin grant; forks around backdated lowerings by it.
