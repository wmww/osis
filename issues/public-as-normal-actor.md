# Make the public a normal actor
> Summary: vision/abstract-model.md: anyone may act through the public at whatever role it has, and nobody is admin of it. Spec and core cap it at read without may-grant, let no path pass through it, and refuse it as mint admin.
> Priority: normal
> Tags: perm, engine, keys, sync, api, spec

Core does not restrict sound arrangements because they are easy to misuse; apps can guard against accidental grants. After issues/deputize.md.

**Spec**
- permissions.md §1.1, §2.4: any role and flag; its grants are never self-revoked or self-lowered. §1.3: it may be a mint admin.
- actors.md §4: a commit has an author that signs. For one that writes by the public's role alone, that author has no grant on the thing, so its evidence is its key unit and the grant writes on (the public, T) (validity.md §3).
- keys.md §2: a thing minted with the public has no derived key. It starts with a sealed one, stored in the clear for the public.
- sync-opens.md, sync-store.md: how writers by the public's role stamp and delete at blind stores, and how a store gets the key unit of an author that the target's grants do not name.

**Code**: osis-perm, where a part rests on its author's grant; engine `flows/grants.rs`, `engine/roles.rs`, `engine/write.rs`, `keys/read.rs`, `sync/peers.rs`; the docs of `Osis::grant`. The refusals in core/osis/tests/it/sync.rs give way to end-to-end tests.

**Model first** (roles-model): writes by the public's role at write, admin and may-grant; lowering its grant, also by its own admin grant; forks around backdated lowerings by it.
