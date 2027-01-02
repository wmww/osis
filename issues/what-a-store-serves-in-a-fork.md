# What a blind store serves while a fork stands
> Summary: A blind store takes no side of a fork. So while one stands it serves some whom no side gives a role, and keeps room for what they stamp; they open none of it. For a fork of an actor's keys made by somebody put out, that is for good, unless a store's user can say which keys count.
> Priority: low
> Tags: sync, perm, security, spec

A store reads nothing and cannot tell the sides apart, so it asks of each undecided act by itself what it may be (spec/validity.md §5.3). That is one rule which anybody can follow, but it is wider than the sides together.

**A fork of a thing.** Alice and Eve revoke each other. Alice lets Dave in, and later revokes Dave. On Alice's side Dave is out, on Eve's Dave never was in. Both of Alice's acts are open, so the store serves Dave. Somebody revoked can start such a fork at will, and so bring back to the stores all whom their revoker had put out.

**A fork of an actor's keys.** Who once was admin behind an actor makes a rival of its keys from the old ones. No honest succession replaces that one.

**What they get, while the fork stands:**
- The thing's grants, and its new ciphertext. They open none of it: nobody seals a key to who has no role by their own reading (`whom_a_store_serves_though_on_no_side_opens_nothing_new`).
- Their stamps are taken where they might write. That fills the room of their side alone, and deletes nobody else's entries (spec/sync-store.md §5 Sides).

**What it costs the honest**: what was stamped before a fork of keys is deleted by nobody, as a delete takes a key of each current set, so purged and replaced entries stay. A store may say that it is full though it takes all that one writes. And a node that lost its role goes on keeping the thing as a blind store where it may have one.

**To build** (issues/design-pass.md, Blind stores on forks): a store with a user lets them choose the side, or the keys that count, which ends all of this there. One without stays as it is. Going by what came first is worse: where the hostile party was quick, the store refuses every honest node for good.

**A narrower rule**, for later: go through the sides themselves where the open acts are few. In random worlds full of made-up acts about one role in 16 is one that no side gives (roles-model `tests/sides.rs`).
