# A record's plain certificate epoch is each node's own newest sync epoch
> Summary: spec/crypto.md §4 gives a record no giver's evidence names the newest current sync epoch as its certificate epoch. That is a node's own judgement (names condition, own floor, what it has established), yet record blobs (spec/sync-judgement.md §2 Logging certificates) converge only if every node on the unit ranks each record at the same epoch. Two nodes that disagree each keep the record blob the other drops, and a wait on the unit never ends. Unmodelled.
> Priority: normal
> Tags: sync, security

**Seen**: world seed 738743883591: a node keeping t in a blind store judged t's newest sync epoch 1, its peer 2, so they ranked one record at different epochs. The cause there was a missing rotation commit part (fixed: a blind store takes again the role parts a loss forgot, `sync::redeliver` `Ground::Role`); with the same commits held, the two agree.

**Open**: whether, with the same commits held at quiet, two nodes can still differ: `newest current` reads the names condition (spec/keys.md §9 Established: some history entry's names met, only where the node holds the secret) and the node's own floor (§9 Current). If they can, the plain certificate epoch needs a rule read from held commits alone (e.g. the newest unsuperseded sync epoch, with a node that does not hold its roles secret logging no record blob), modelled before it is adopted.
