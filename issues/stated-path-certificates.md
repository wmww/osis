# The engine derives evidence short of the spec
> Summary: The engine's evidence (`osis_engine::per_unit::evidence`, and what a commit waits for) reads less than spec/sync-judgement.md §2 and spec/validity.md say: which things a path names, how grant writes are ordered, carried lowerings, key hops, and parts it no longer holds.
> Priority: normal
> Tags: engine, perm, tests, keys-rethink

- **Things on a stated path.** Only the one a commit acts as is kept as evidence (`Indexes::by_acting`), where the spec takes every thing listed. So a node may forget a record that a held commit's path names. And a role commit naming any purge author but its own is refused (`Header::path_allowed`), which the spec does not say. Sites are marked `Interim (issues/stated-path-certificates.md)`.
- **Order of grant writes.** spec/validity.md §1.2 places a grant write after the others on a path stated for any thing the commit writes. The engine reads only the path for the write's own thing (`validity::write_place`). Only a hostile commit can show the difference. Recommended: follow the spec.
- **Carried lowerings.** What a required keyset carries should be evidence too, each lowering whole with its list, and a keyset lacking one counts as not arrived (spec/keys.md §5). Modelled, not built, and not yet said so in the spec.
- **Key hops.** No test gives the derivation a grant write on a key's grant, or a commit signed by a key other than the record's.
- **Parts no longer held.** `copy_parts` reads the parts from the header, so one that was dropped or never received still brings its path's grants. The spec derives evidence from what the node holds. Decide whether a lasting header keeps its parts' evidence. The model comparison cannot see it, as both its sides read the header.

Other such shortfalls: notes/perm-paths.md, Read short of the spec.
