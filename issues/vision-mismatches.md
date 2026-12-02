# Where vision/ and the spec disagree
> Summary: Places vision/abstract-model.md or vision/implementation.md no longer match the spec and notes/terms.md; each needs Tess to change vision/, or the spec to follow it.
> Priority: normal
> Tags: tess-call, spec

- **Actor.** abstract-model calls an actor "a thing which authorizes an action". The spec treats actor as a part a thing plays in one commit, never a kind of thing (spec/requirements.md Concepts; notes/terms.md, Actor).
- **Signer, actor chain.** implementation.md has the signer as the actor "which holds the keys". In the spec no thing holds keys: a signing key signs as a thing by a grant it holds on it, and that thing is the commit's author; the sequence of things a commit acts through is its path (notes/terms.md, Signed as, Key hop).
- **Sync unit, peer, relay.** implementation.md lists them as core-internal terms, but spec/requirements.md uses them as concepts its properties rest on (what a node unable to read learns, cost). Either they are part of the model or those requirements need restating without them.
- **Weak references.** abstract-model says a weak ref has no effect on storage; a weak ref brings its target's stub (implementation.md, Stubs; spec/sync-set.md §2).
- **Concepts the spec needs that the model lacks**: part, the public, account, a thing's creation record and mint admin, a node releasing a thing. spec/requirements.md defines them itself for now.
- **Wording.** README.md's Granular permissions line and abstract-model's "grants the holder rights" use words the spec retired for roles (issues/deprecated-terms.md: removal, role).
- **Broken link.** abstract-model's `[osis core](core/)` resolves to vision/core/.
