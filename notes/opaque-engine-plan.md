# Opaque actors: the engine's plan
> Summary: How core/engine is brought to notes/opaque-actors.md: the readings it goes by, what each module loses, changes and gains and in what order, what it needs of the other crates, which tests go. Deleted once built.

F is an actor, A the thing behind it, T a thing F has a role on, N the node root.

## How it works
**1. Whom a node is, and what it can sign.** Two readings, as a node that has not got F's new seeds yet has lost nothing.
- **Behind** (`State::behind(from)`): from a set of actors, each with a role: every actor of a thing on which one of them has read or above, at the lesser of the two roles; and so on down. Least set, by grants alone. One walk, three uses:
  - the node, from N and the actors of links it redeems: its role on T is the best, over T's grants, of the lesser of grant and level. It gives class, loss and what is served.
  - a peer, from what it proved.
  - T's people, from T's actors: what T's keys open, so the scope of a kept unit.
- **Signs** (`State::signs(actor) -> level`): those of the node's for which it holds a seed of every current key it goes by. It gives writes, rotations and words.
- A thing counts only if held: from A nothing leads to F but A's own data, and from F nothing leads to A. So the *wanted for its seals* rule goes (`on_way`, `way`, `ways`).
- Per actor a cutoff row, so a change on A moves a thing's class only where F's level moved.

**2. Which actor writes.** The one the caller names, else the one that signs with the best role on all the commit writes, ties to the least tid. None for all: refused. A self-revoke is a write by the grant's own actor and nothing else. A session's nonce is derived from the open's secret, the author and the first thing written, so it ties together no two things that no commit did.

**3. Key units** replace permissions units: kind `Keys` under the actor's address, open to whoever names it. It holds the record and each succession whose signature holds, with all its parts, and no other commit. A node syncs that of
- each actor that a thing it holds or wants names in its record or by a grant write that could have applied;
- each actor that a thing it reads says is its own (`actor.0`);
- one it was told to grant to, or whose link it redeems.

One step, never further. A role commit with a seal to a key its actor's unit does not show yet pends for that unit. This takes the place of naming the role commits below: whoever holds a thing's new key holds the successions its writer knew, and seals to no key replaced by one.

In a kept unit they go sealed, for the things of its scope.

**4. When a commit came**: `Meta::received`, there today. New: a pending copy keeps its first arrival, and applying takes that one. It is sound before the signature is checked, as an ID is a hash of the header. It goes with the commit: one forgotten and fetched again came again.

**5. Hidden** is a third verdict of a part, beside valid and invalid: in no state, no cover, never dropped for it (`retention::drops`), listed as such. Content by a replaced key that comes later pends (`Reason::Unauthored`) until a word names it, bounded and carried as whatever pends. The pend, validity and drop tables read perm's verdict, so a succession or word arriving judges again with nothing kept by hand. Ephemeral commits get no words.

**6. Own writes**, at an input's end only, in this order until nothing is owed:
1. open seals, history and seeds;
2. words;
3. successions due, each with its seeds, those of actors behind others first;
4. rotations and seals of things that have an actor (others wait for their next write), history, states.

What an input's own acts leave due is made at once by the revoker; by others after a complete pass of A, of F's key unit and of the key units of A's actors. **Rest**: a seed is sealed to no actor whose current keys lead back, by the seeds held, to a key it replaces (today's *left out*, over seeds alone). So of two things with roles on each other each is replaced once, and the seal left out is added after. The guard of `keys::act::finish` stays.

**7. The second signature** is checked by who opens it (`apply::behind`), once, its answer kept as a stored fact: commit -> the actor it was made by, one step in. It is what *made by who is out* and *by an author still in* read. The header has to commit to its bytes, or whoever hands a commit on can strip it.

**8. Links.** L is an actor whose record is derived from the seed, granted on the target with may-grant. The text has seed, target, peers, end, single use. A join is a may-grant grant by L to the joiner's actor on the target, and a strong. Ending it revokes L and every actor with the flag whose grant goes back to L, in one commit. The seed thing stays. K, `record.link`, the joiner's leave, and following two things for a link go.

**9. Purging**: `writer` and `admin` as they are; *author* is the commit's actor. The purge author goes from headers, views and facts.

## Order, by module
Deleting (begun; the crate does not compile until step 3):
- `apply/paths.rs`, `Tables::paths`, `View::{paths, purge_author, key}`; `validity::{path_judged, hops_to, chains, gives, chain, stated}`; in `write.rs` `path_with` to `clear_tells_nothing`, `acts_for`; `Trusting::path`.
- `closure/units.rs`: reach at any depth, `on_way`, `way`, `permissions_parts`; `apply::waits` `pend_gives`; `Reason::Basis::gives`; `held.rs` `reach`, `upstream`, `ever_*` past one thing, `keys_of`.
- `keys/read.rs`: `key_world`, `names_below`, `rests` past the thing itself, `closed_as`, the author walk of `reads_standing`.
- `flows/links.rs`: all of K. `keys::act::make_actor`, `set_actor`, closes of things as actors.

Then, as types land:
1. `identity`, `engine/roles.rs`: N as an actor, `behind`, `signs`, `role_here` on them. `engine/acting.rs`: confining is `behind` from the client's actors.
2. `apply` (`commit_key`, `signature`, `examine`, `pend`, `validity`): keys named by the header, hidden, received. New `apply/behind.rs`.
3. `engine/held.rs`: per actor its successions, per key the commits by it; `Timelines` without paths, ways and effective roles.
4. `closure/units.rs`, `per_unit`, `sync/{peers,presented}`: key units; a stamp or delete is by an actor's current key.
5. `keys`: seals to actors' read keys, derived keys from F's; new `keys/seeds.rs` (opening, due, replacing, sealing).
6. `flows`: grants, words (`vouches.rs`, over successions too), actors (making one, closing), links.
7. `retention/{purge,needed,snapshot}`, `keys/lost.rs`: ways are actors. `sides.rs`: forks of an actor's keys in the same list.
8. spec/sync-set.md, sync-judgement.md, links.md; the engine notes; this file goes.

## Needed of opaque-formats
```rust
// base
enum Mint { Admin(Tid), Keys(KeySet) }            // a record's; Actor goes: a grant names a Tid
struct KeySet { admin: PublicKeys, write: Option<PublicKeys>, read: Option<PublicKeys> }
struct ActorKeyId([u8; 32]);  impl PublicKeys { fn id(&self) -> ActorKeyId }
// commit
Header { author: Tid, keys: Vec<ActorKeyId>, behind: Option<[u8; 32]>, .. }  // no path, key, purge author
fn seal_behind(under: (&KeyId, &ReadKey), digest: &[u8; 32], by: Signed<'_>, inner: Option<&[u8]>, rng) -> Vec<u8>;
fn open_behind(bytes: &[u8], key: &dyn Fn(&KeyId) -> Option<ReadKey>) -> Option<Behind>;  // by, keys, sigs, inner
// schema: actor.0 set<weak>; seeds.0; succession.0 { replaces, set, seeds }; vouches.0 naming lowerings and successions
// keys
struct ActorView { current: BTreeMap<Role, BTreeSet<ActorKeyId>>, public: BTreeMap<ActorKeyId, PublicKeys> }
type Actors = BTreeMap<Tid, Arc<ActorView>>;
fn actor_view(rec: &KeySet, successions: &[(CommitId, Succession)], goes_by: &dyn Fn(&CommitId) -> bool) -> ActorView;
fn due(keys: &ThingKeys, g: &Grants, a: &Actors, opens: Option<&dyn Fn(&KeyId) -> bool>) -> Option<Why>;  // missing, granted, plan alike
fn seeds_due(f: &Tid, seeds: &Seeds, on: &BTreeMap<Tid, Role>, a: &Actors, maker_out: bool, opens: &dyn Fn(&ActorKeyId) -> bool) -> Option<Role>;
fn seeds_missing(f: &Tid, seeds: &Seeds, on: &BTreeMap<Tid, Role>, a: &Actors) -> Vec<SeedSeal>;
fn replace(f: &Tid, level: Role, on: &BTreeMap<Tid, Role>, a: &Actors, ring: &Ring, rng) -> (Succession, Seeds, Vec<Seed>);
impl Ring { fn act_as(&mut self, f: &Tid, level: Role, seed: Seed); }
```

## Needed of opaque-rules
```rust
trait HeldSet {
    fn admin(&self, thing: &Tid) -> Option<Tid>;
    fn commit(&self, id: &CommitId) -> Option<Held>;             // + keys, level, received
    fn successions(&self, actor: &Tid) -> Vec<SuccessionAt>;     // id, ts, received, replaces, new, ignored
    fn signed_by(&self, key: &ActorKeyId) -> Vec<CommitId>;
}
impl Timeline {
    fn authored(&self, c: &CommitId) -> Authored;                // Yes, or Hidden and against which successions
    fn goes_by(&self, actor: &Tid) -> BTreeSet<CommitId>;        // by receipts and the trust set
    fn judge(&self, c: &Commit, ix: u32, side: Side) -> Option<Content>;  // + Content::Hidden
    fn takes(&self, c: &Held) -> Result<(), Lacks>;              // grants, or a word against a succession
    fn grants(&self, thing: &Tid, at: At) -> BTreeMap<Tid, Grant>;        // direct: no walk
    fn owed(&self, on: &Tid, by: &Tid, level: Role, had: &dyn Fn(&CommitId, &CommitId) -> bool, still_in: &dyn Fn(&CommitId) -> bool) -> Words;
    fn forks(&self) -> Forks;                                    // successions among the takings
}
struct Changed { grants, reached, authored: BTreeSet<CommitId>, actors: BTreeSet<Tid> }
```

## Where the design is silent, or will not do
1. **An ignored succession can go round.** What counts of F's keys behind F rests on A's grants, those on the keys of A's actors, and where one of these is behind T and F has a role on T, that comes back to F. "Ignored" falls as more counts, so there is no least set. Proposed: `ignored` is read from the reading the last batch left, as trust is, never within one. It is then a node's own, as going by a key first had is.
2. **A succession whose author is lost** (To settle): the seeds go in the succession itself, each sealed as on A, all under the newest read key of A its writer held before, padded. One commit, so who has the new keys' public half has the seeds. The one revoked opens the envelope and no seal. Seeds on A are then those added later.
3. **Words must name vouches and snapshots** against a succession, though never against a lowering (spec/validity.md §1.7): all by the old key is in question.
4. **How deep a writer stands** shows in the length of the nested second signature, 3.4 KB a step, unless padded.
5. **A dial entry is keyed by its node root**, so one on a thing others read shows the node. A node keeps one only where N itself has a role.
6. **Granting to an actor known by its tid** needs its key unit from somebody who holds it: sync asks for it as for a wanted thing.

## Tests (core/engine/tests/it)
Go, as their subject goes:
- `keys/stated.rs`, `history/paths.rs` but *a grant gives nothing from before it*, *one who may grant*, *a thing no path reads any more goes*.
- `keys/open.rs`: what a permissions unit holds, tells or judges, and grants along a thing never made an actor. `keys/withheld.rs` *parts of a permissions unit*, `keys/peers.rs` *a permissions unit tells…*, `waits.rs` *a role commit of a later build…*.
- `keys/carried.rs`: keys sealed to one that knew an end, keys marking an actor closed. `keys/told.rs`: names of what is below (*who has not heard of an actor's new key* comes back as a seal waiting for the key unit). `keys/seals.rs`: a fork two down, a seal to a key that fails.
- `keys/links.rs`: a link naming another target, a joiner that goes with K, a link redeemed in a fork of K (comes back as a fork of the target).

Stay, on the new types: `history` else, `values`, `pages`, `faults`, `compaction`, `counts`, `covered`, `refusals`; `keys.rs` with a revoke three actors deep and things that read each other as its core; `sides`, `retained`, `leaving`, `peers`, `swapped`.

New, from `opaque-proto` (bc13c222b9): its `World` changes (nodes that prove their root to their account alone, what is told by whom), *an outsider sees an actor and nobody behind it*, *a node revoked from an account acts as it no more*, its cost table; without its revokes of keys. Beside them: rival successions, a word's three writers, hidden then worded, an actor lost and closed, a second signature stripped or false, two things with roles on each other at rest, the ears given each revoked node's seeds.
