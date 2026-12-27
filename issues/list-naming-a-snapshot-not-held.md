# A list naming a snapshot the node does not hold
> Summary: Only a snapshot says which writes it carries, so a node holding a removed write and the removal whose list names a snapshot of it, but not the snapshot, reads the write as cut, where one that holds the snapshot reads it as named.
> Priority: normal
> Tags: perm, spec

spec/validity.md §2.6 Copies says so ("a snapshot the node does not hold names nothing"). Ways out:
- (a) Lists name through held snapshots only, as now. Where the snapshot is forgotten everywhere the write stays cut, though a later snapshot still shows its effect.
- (b) The snapshot becomes evidence and must be kept.
- (c) The list names the carried commits too, and grows.

roles-model knows every snapshot everywhere, so it has to be changed to test (a) or (b).
