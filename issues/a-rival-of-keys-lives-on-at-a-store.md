# At a blind store a revoked admin's rival keys stay good for ever
> Summary: Who was once admin behind an actor makes a rival set of its keys. No honest succession can replace that set, so the fork never ends at a store, which takes no side: it goes on serving that party ciphertext and grants, and taking entries it stamps. No reader takes them. How far a store should go is a choice for Tess.
> Priority: normal
> Tags: security, sync, spec, tess-call

Seen over sync (core/sync/tests/it/attack_more.rs). Mallory, revoked from the account behind F, makes a set from the old admin key and shows it to a store that keeps T. Whatever honest successions follow, the store takes what Mallory writes to T as F. Readers never do. Mallory fills the room the store gives T (spec/sync-store.md §5), where the oldest entries go first, and gets T's new ciphertext, with no key to it. On main an admin of one side can end such a fork for everybody (spec/validity.md §1.8); here nobody can, as a store sees keys alone.

**By nature**: vision/forks.md has a store sync every side and choose none. One that goes by the set it had first, as a reader does, refuses Mallory where the honest set came first. Where Mallory's came first it refuses every honest node, for good, as these cannot sign with keys Mallory shows nobody.

**Choices**
1. As it is: both are served, and a side shares the thing's room. The account's people may give the store a new grant, to a new actor.
2. By what came first: better mostly, much worse where the hostile party is quick.
3. The store's own user names the keys that count, as a reader's user chooses a side. A store with somebody to ask could; one without stays at 1.
4. Room by the set of keys that stamped, so that one side pushes out its own alone. Closes the worst of it and leaves the rest.

I advise 4 beside 1. Cousin: issues/store-serves-by-no-side.md.

Tests: `a_rival_of_replaced_keys_ends_at_a_store` (osis-sync, attack_more.rs), and the property `one_that_goes_on_plain` (bent.rs) at seed 1, an admin node put out of the account: `the store took BlobId(02ee1c9677e72e01..)`, stamped by a key of the rival set (checked). It passed while the hostile nodes there did not show the store their successions.
