# Opaque actors: the engine's plan
> Summary: How core/engine is brought to notes/opaque-actors.md: the readings it goes by, what is written and what is left by module, which tests go and come. Deleted once built.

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

**2. Which actor writes.** The one the caller names, else of those that may make the whole write the one with the best role, then the nearest to the node, then the least tid (`State::writer`). None: refused. A self-revoke is a write by the grant's own actor and nothing else. Any author but the node root writes in commit form: a session of its own per node would tell outsiders how many nodes write as it. What that costs snapshots is not measured.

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

## Where it stands
The crate compiles and nodes run. Of `tests/it/actors.rs` one story passes with its checks at the end, *both behind an actor write as it*; *what was had in time stays* passes too where the revoke's succession stays pending, which proves little. Everything else is still a draft that has run little: suspect it.

Where things are:
- `keys/seeds.rs`: what is known of actors (`Hidden`, `HeldSeeds`, `Makers`), whom the node is (`behind`), what it signs as, what is due (`seeds_due`, by level, some only after a pass), opening. `keys/open.rs`: `open_behind` runs it. What `t` hides is asked again by `Duties::open(t)`; `want` alone does nothing for a thing followed already.
- `keys/act.rs`: `make_actor`, `replace`, `close_actor`, `add_seeds`, `replace_behind` (the revoker, at once), `finish` (everyone, at an input's end).
- `apply`: a role commit by a key its author's unit does not show is refused, lacking (author, author) in `Perms::could_at`. Content by one pends as `Reason::MissingKey`, content by a replaced key as `Reason::Unauthored`.
- `flows`: `State::granter`, `State::leaves` (what is a self-revoke), vouches on `Perm::owed`.

Left:
1. The other four stories stop on one thing. A succession's `told` is padded to 64 KiB, so its value is over the paging threshold and goes as a page of its own, a blob beside the commit (osis-crdt refuses it whole: *a paged array needs a page sink*). `common/world.rs` carries no such blobs, so at every node but its writer the succession pends as `Reason::WaitBlobs`: nobody else goes by it, T's new key is sealed to a key they do not know, and the revoked node still passes for F. Either the harness carries the pages (as `Package::blobs` does), or `told` is made to go whole. The second keeps a key unit to its commits alone: whoever holds one then holds the keys.
   Not reached because of it: *a node revoked…*, whose check that no header of the late commit is held may ask too much, as a commit that pends has one.
2. Rules from the spec's review, not in yet: a node opens what a cause told of seals to it while that commit pends for its basis (`open::may_open` skips what pends); beside a rival not gone by, words are owed only for what came before it held that rival (`vouches::fallen`). An actor's record names its thing (`actors_named`): being put in.
3. Stories to add: a revoked admin names F on a thing of their own that an honest node reads, and gains nothing; rival successions; a word's three writers; hidden then worded; an actor lost, and closed; a second signature stripped or false; two things with roles on each other at rest; compacted text and grants the actor made after a revoke.
4. The old tests: main.rs has their modules commented out. `common/ear.rs` and `keys/*` are on the old types; `common/world.rs` is the new harness and has no ears.
5. Growth: `actor.0`, `seeds.0` and `succession.0` are only added to, and nothing drops what is spent. An issue is to be filed.

To check:
- `Held::succession`'s maker is read as perm is given the succession: opened later it touches the commit (`seeds::open_maker`).
- `Perms::moved` stamps an actor whose succession went only if perm names it in `Changed::signed`.
- `State::things_of`, `seeds::open_makers` and `Perms::sides_moved` cost all that is held, on every call.
- `make_actor` and `act::ready` take no look at whether the pass has ended.

## Where the design is silent, or will not do
1. **A dial entry is keyed by its node root**, so one on a thing others read shows the node. A node keeps one only where N itself has a role.
2. **Granting to an actor known by its tid** needs its key unit from somebody who holds it: sync asks for it as for a wanted thing.

## Tests (core/engine/tests/it)
Go, as their subject goes:
- `keys/stated.rs`, `history/paths.rs` but *a grant gives nothing from before it*, *one who may grant*, *a thing no path reads any more goes*.
- `keys/open.rs`: what a permissions unit holds, tells or judges, and grants along a thing never made an actor. `keys/withheld.rs` *parts of a permissions unit*, `keys/peers.rs` *a permissions unit tells…*, `waits.rs` *a role commit of a later build…*.
- `keys/carried.rs`: keys sealed to one that knew an end, keys marking an actor closed. `keys/told.rs`: names of what is below (*who has not heard of an actor's new key* comes back as a seal waiting for the key unit). `keys/seals.rs`: a fork two down, a seal to a key that fails.
- `keys/links.rs`: a link naming another target, a joiner that goes with K, a link redeemed in a fork of K (comes back as a fork of the target).

Stay, on the new types: `history` else, `values`, `pages`, `faults`, `compaction`, `counts`, `covered`, `refusals`; `keys.rs` with a revoke three actors deep and things that read each other as its core; `sides`, `retained`, `leaving`, `peers`, `swapped`.

New, from `opaque-proto` (bc13c222b9): its `World` changes (nodes that prove their root to their account alone, what is told by whom), *an outsider sees an actor and nobody behind it*, *a node revoked from an account acts as it no more*, its cost table; without its revokes of keys. Beside them: rival successions, a word's three writers, hidden then worded, an actor lost and closed, a second signature stripped or false, two things with roles on each other at rest, the ears given each revoked node's seeds.
