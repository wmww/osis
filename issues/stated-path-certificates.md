# The engine derives evidence short of the spec
> Summary: One cause: the engine's evidence derivation (`osis_engine::evidence`, the path wait) reads less than the spec's evidence rules. It needs only a commit's purge author of its stated paths (spec/sync-judgement.md §2 makes every listed thing evidence), so a node may forget a record a held commit's path names and a role commit naming any purge author but its author is refused; it places grant writes by each write's own thing's path (spec/validity.md §1.2: every thing the commit writes); it lacks the carried-lowering seed (so the model differential runs with held-model's `Rule::keysets` off) and skips key hops; and it reads parts the node no longer holds.
> Priority: normal
> Tags: engine, perm, tests

## Stated paths
What stands in, each site marked `Interim (issues/stated-path-certificates.md)`:
- `Indexes::by_acting`, filled in `apply::atomic::index_acting`, emptied in `apply::unindex`; `retention::needed` keeps by it each thing a held commit acts as.
- `write::check_acts`: the writer's check that it holds write on the thing it writes as.
- osis-commit `Header::path_allowed`: a role commit's purge index is held to 0, a bad input spec/wire.md does not list.

What else the engine reads short of the spec (snapshot carries, `addenda.0` entries, by-commit purge items, the list's frontier, epoch addenda, sides): notes/perm-paths.md, Read short of the spec.

## Wait order by one thing's path
spec/validity.md §1.2 places a commit's grant writes on a grant of a path the commit states for any thing it writes after its others; the engine's path wait (`validity::write_place`) reads only the path stated for the write's own thing, so a write on a record grant down to another thing the commit writes by a non-grant part (`keys.0`, `secrets.0`) sits apart from the walk's place for it. Honest role commits change one grant (spec/commits.md §2), so only a hostile commit reaches it, and then only its own parts' waits differ. A held `RoleCommit` keeps its grant writes alone, not the things its other parts write; `Held` would keep the commit's written things, or the engine would read the header back. held-model places by every thing written (`World::stated`). Recommendation: place by every thing the commit writes.

## Carried lowerings and key hops
- **Carried-lowering seed** (notes/evidence-derivation.md Carried lowerings): the lowerings a required keyset carries are a seed of the unit's required set, each whole with its list: a certificate copy per (lowering commit, thing) where the unit's bodies do not carry it, logged by any node whose view requires it and kept while that keyset is required there; a held keyset lacking a carried lowering counts as not arrived (spec/keys.md §5 Held keyset). Modelled (held-model `World::rotate`, `Rule::keysets`, P11: notes/reference-models.md, evidence 40). Owed: spec/keys.md §5 Carried lowerings stated as this seed, the engine's derivation seeding it, and `tests/it/evidence/mod.rs` `derived()` (which compares with `Rule::keysets` off) dropped.
- **Key hops**: the evidence differential skips story worlds with a grant write on a key hop or a commit signed by a key other than its author's own (`tests/it/evidence/mod.rs` `other_keys`, roles-model moves 54, 55). Check what the derivation does with them and drop the filter.

## The derivation's input
`evidence::held` `copy_parts` reads a commit's parts from its header, not from what the node holds (`Meta::hold`): a part dropped as covered, purged or never received still feeds its path's grants into S's evidence while the header is held. spec/sync-judgement.md §2 (Evidence of a unit) derives evidence "of what the node holds … of each body under S"; decide whether a lasting header (spec/history.md §12, must-hold) keeps its parts' evidence, then feed the derivation that. The model differential cannot see it: both the incremental and the from-scratch builds read `copy_parts` (notes/evidence-derivation.md: the engine-input adapter is not built).
