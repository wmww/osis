# spec/keys.md §12 Carried has no production path of its own
> Summary: §12 Carried says a rotation, grant or re-seal of A logs, under A's units, the rotation commits of the keysets its boxes and left-out records name and the causes those records name. Production logs no such list with the commit; what reaches A's readers is the public key records of A's holders and the evidence of A's role entries. Check that these cover every case Carried names, then state Carried as what they give, or build it.
> Priority: normal
> Tags: keys, engine, spec

The only code computing the Carried list was a test-only engine method, logged_with, which read the role commit's own `secrets.0` and `keys.0` parts; tests asserted on it, not on what a peer receives. It is deleted.

What production gives instead (untraced whether it is all):
- M's current key commits, as the public key record of each holder M on A's roster (spec/sync-judgement.md §2 Public key record): covers a box at M's current keyset.
- The evidence of A's role entries, which takes, for a `keys.0` part, the lowerings and left-out causes of the keysets that commit introduces (`Engine::carried_lowerings`).
- Not obviously covered: the causes of a grant's left-out records (`keys.0` `out`), and a box naming a keyset of M that is no longer current at the logging node (stale there, but maybe not at the reader).

Tests to retarget: `rotation::tests_members::lacking_carried_keyset` and `left_out_waits_for_a_withheld_cause` withhold the carried commit by hand; a test should check what A's unit carries (`Engine::certificates`).
