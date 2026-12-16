# A junk grant can cost a rotation
> Summary: A hostile reader with may-grant can freeze a derived role at a secret of its choosing. Nodes tell it apart and rotate it away, so each such grant costs a writer a rotation of read and sync. On a thing with random epochs it would cost nothing.
> Priority: low
> Tags: keys, crypto, keys-rethink

See spec/keys.md §3 and the tests `rotation::tests_derived::a_junk_freezes_derivation_is_rotated_away` and its neighbour. Until a re-seal, someone granted at the same moment may be left out.

A store cannot check a frozen keyset (notes/epoch-derivation.md), so ending it takes no freezing by readers, or a keyset that can be checked from outside. Low, since it is bounded by the reader's own grants. A reader can also add any number of junk `steps` entries per epoch, which cost others checks (issues/resource-limits.md).
