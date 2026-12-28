# The relisting test's bound is below what arrival order moves
> Summary: `growth::a_revoke_relists_nothing_between_a_reader_and_a_store_at_n_and_10n` (osis-sync) allows 864 bytes between 3 and 30 entries, but which end passes a role commit on first moves about 7,800, so it passes or fails by the world's seed. Disabled.
> Priority: normal
> Tags: tests, sync

Bytes store to reader across the revoke, at 3 and at 30 entries, over seeds 0 to 11: each is near 3,800 or 11,700 (once 19,500), at both sizes alike, and the other way near 2,700 or 10,600. So nothing is relisted. Seed 0 now gives (3751, 10493) at 3 and (11617, 10643) at 30.

Direction: count the entries listed, not bytes, or leave out what carries role commits; then see it fail with a relisting put back.
