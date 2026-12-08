# Spec prose questions
> Summary: Ambiguities and possible meaning problems found while rewriting dense spec sections into one rule per bullet, kept as written: each needs the code read to settle which reading the spec means.
> Priority: low
> Tags: spec

Each kept its old reading in the rewrite; settle it against the code, then fix the wording.

- **spec/history.md §8 Re-snapshot, floor**: the duty starts when the writer holds no non-leftover snapshot with floor at least its seal floor covering the named deltas, but ends once any non-leftover snapshot covers them, with no floor condition. Either the end condition should carry the floor too, or the start condition need not.
- **spec/history.md §8 Without the header**: "A snapshot naming no author states nothing" does not say whether such a snapshot blocks the drop (the right cannot stand by it) or is left out of "every held valid snapshot".
- **spec/crdt.md §4.1**: copies of one write have equal stamps, yet "copies of one creation under different stamps are one write" (§5.7 Join) uses "copies" for writes of different stamps. One word for two things.
- **spec/crdt.md §8 Absence** read "had no commit the writer held with a delta on the aspect", now "is no commit the writer held …". Check that is the meaning.
- **spec/crdt.md §4.8 winning writes**: "of a sequence element's position writes, `prev`. Only `cur` wins, unless it is the creation's own": "it" may be `prev` or `cur`.
- **spec/permissions.md §2.3 may-grant exemption**: "boxes keyed to T's mint admin at the epoch of one of its frozen keysets": "its" may be the commit's or T's.
- **spec/keys.md §12 Seal**: "a node holding the secret of a current epoch of r of M (a rotator through A's mint admin M)" now says a rotator through the mint admin is one such node; the old text could be read as limiting the rule to it.
- **Restated rule**: spec/keys.md §10 (a departure from below a holder reaches A only as that holder's new keyset) and §12 (a departure from M is M's to rotate for, reaching A's boxes only as M's new keyset) state one rule twice.
