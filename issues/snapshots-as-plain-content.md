# Two rules for snapshots that vouches have made needless
> Summary: The own cover, and that a list naming a snapshot names what it carries, can go: a snapshot then counts as any content does. Best done with the rebuild of osis-perm, as it changes the header.
> Priority: normal
> Tags: perm, engine, spec

Why, what is lost, and what a model must show first: notes/studies/snapshots.md, Design 1. With both off, every default test of osis-perm and osis-engine passes, so nothing tests what they are for.

- **Own cover** (spec/validity.md §1.7, §2.4, §5.3, spec/history.md §5, §12, spec/commits.md §2, spec/wire.md §4 field 12, spec/overview.md): a writer still in vouches for a snapshot it had in time.
- **Copies** (spec/validity.md §2.4): a node holding a revoked write and the revoke, but not the snapshot its list names, reads the write as cut, where one that holds the snapshot reads it as named. Without the rule both read it as cut, and its value through the snapshot.

Code: `receipt::own_cover`, `snapshot::carried_only`, `carried` and `carriers`, `retention::others_own_cover`, the `own_cover` header flag; in osis-perm `own_cover`, `named_as`, `Content::Copied` and the index of carriers.
