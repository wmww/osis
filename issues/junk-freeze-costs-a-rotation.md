# A junk freeze costs a rotation a random thing never pays
> Summary: A hostile reader of M with may-grant can freeze a derived role of D at a secret of its choosing (spec/crypto.md §4 Derived epochs, Freezing). Nodes through M tell it apart and rotate it away, so each such grant (one per fresh grantee) costs a writer through M one random rotation of read and sync, stranding a grantee boxed concurrently until a re-seal. On a random thing a reader's grant makes no epoch and costs no rotation.
> Priority: low
> Tags: keys, crypto

## Where
- The junk keyset's derivation (unkeyed) and its own epoch (`EpochInfo::junk`) are each due a rotation through M (spec/crypto.md §4 Encrypting under). Left current instead, the junk epoch would stand at every node, a reader-made epoch a random thing never has.
- Seen in `rotation::tests_derived::a_derived_thing_freezes_as_a_random_one_plain_spec_crypto_4`, which exempts grantees granted after a junk freeze.
- A store cannot check a frozen keyset (notes/epoch-derivation.md, What cannot be had), so removing the difference needs either no reader-written freeze or a frozen keyset checkable outside M.

## Decision (Binnacle)
A cost, not a behaviour difference: the rule is that representation changes cost, never behaviour (spec/permissions.md, Properties), and a hostile reader making a writer rotate once per junk grant is bounded by its grants, which are already its power. Kept low. Related bound still owed: junk `steps` entries are unbounded per epoch, so a reader can add claim-check cost: issues/resource-limits.md.
