# The engine reads stated paths short of the spec
> Summary: What the engine takes as evidence, and how it orders a commit's grant writes, reads less of the stated paths than spec/validity.md says. Only a hostile commit should show the difference.
> Priority: low
> Tags: engine, perm, tests

- **Things on a stated path.** The engine indexes only the thing a commit acts as, where the spec takes every thing listed, so a node may forget a record that a held commit's path names. And it refuses a role commit naming any purge author but its own, which the spec does not say. The sites are marked `Interim (issues/stated-path-certificates.md)`.
- **Order of grant writes.** spec/validity.md §1.2 places a grant write after the others on a path stated for any thing the commit writes; the engine reads the path for the write's own thing. A role commit writes one thing now, so check whether any case is left.
- **Key hops.** No test gives the derivation a grant write on a key actor's grant, or a commit signed by a key actor other than the record's.
- **Parts no longer held.** A part that was dropped or never received still brings its path's grants, as they are read from the header. The spec derives evidence from what is held. Decide which.

Other such shortfalls: notes/perm-paths.md, Read short of the spec.
