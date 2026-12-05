# Explicit actors: why
> Summary: Why only actors are granted roles (spec/crypto.md §3 Actors, the rules): sealing to a holder needs keys only someone with roles on the holder can publish, so that act is made explicit before any grant. Alone it fixed only the holder side of dependence; with derived epochs (notes/epoch-derivation.md) the target side needs no promotion either. Term clash: issues/actors-term.md.

- **Holder line**: a thing granted a role must be sealed to, which needs a published keyset of its own, written by a node that may rotate its roles. A granter with no role on the holder cannot write one, so any design needs someone with roles on the holder to act before the grant. Making an actor is that act, refused grants instead of silent waits.
- **Target line** (a thing getting a grant on it): once needed a promotion only an admin could make; derived epochs remove it (a grant boxes the derived epochs the granter holds), so actors are worth it as part of that whole fix, not alone.
- **Why actors' epochs are random**: no post-quantum KEM derives public keys, so a derived epoch has no publishable KEM key.
- **A mint admin need not be an actor**: requiring it would end near-free things minted with a doc; the gate is on grant writes only, and the record grant stands without it. A keyed mint admin (spec/crypto.md §4) publishes KEM keys at some roles without being an actor.
- **Un-making** (Tess: allowed): ends the roles held by grants for keys, as a destroyed holder's; nothing new is owed by anyone, each target rotates when next due.
- **Forks**: making an actor is a rotation, so under a fight each side's mark is its own; the gate is a writer's check plus "a non-actor holds nothing for keys", never a validity rule reading another thing's flag.
