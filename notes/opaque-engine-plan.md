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
The stories of actors, links, words and keys (`tests/it/actors.rs`, `links.rs`, `words.rs`, `keys/`) run over sealed units and their pages (`common/world.rs`), `waits.rs` over plain commits. `World::shut` holds every node to the ear (`common/ear.rs`): what opens from its root's key and its links' seeds alone, of every ciphertext made, judged by the test's own script, grants without history, ends of links and sides of a fork among it.

Where things are:
- `keys/seeds.rs`: what is known of actors (`Hidden`, `HeldSeeds`, `Makers`), whom the node is (`behind`), what it signs as, what is due (`seeds_due`, by level, some only after a pass), opening. `keys/open.rs`: `open_behind` runs it. What `t` hides is asked again by `Duties::open(t)`; `want` alone does nothing for a thing followed already.
- `keys/act.rs`: `make_actor`, `replace`, `close_actor`, `add_seeds`, `replace_behind` (the revoker, at once), `finish` (everyone, at an input's end).
- `apply`: a role commit by a key its author's unit does not show is refused, lacking (author, author) in `Perms::could_at`. Content by one pends as `Reason::MissingKey`, content by a replaced key as `Reason::Unauthored`.
- `flows`: `State::granter`, `State::leaves` (what is a self-revoke), vouches on `Perm::owed`.

Rules found while building, which the code states where they stand:
- An own commit that a succession hides is told to its user only once no word is to come (`flows::vouches::own_now`): a complete pass of the things behind its author, begun after the succession came.
- A succession, `seeds.0` and `actor.0` are arrivals that a complete pass must follow (`waits::held::keys_arrival`), and others than the revoker replace keys only after one (`Owed::replace`). Else two nodes replace the same keys.
- A node takes content by replaced keys, with no word yet, where it would speak for it (`vouches::speaks_for`), and says that who wrote it is in only as that commit's author (`vouches::owed`): as another of its actors it would show that the two have somebody in common.
- That another lacks a seal of a seed is no reason to replace the key (`Behind::dues`, `mine`): who was let in without history does not see those from before.
- Whoever holds the admin key makes a whole succession, whatever level is due (`State::replaces`).
- Key parts gone as spent read on as they did (`State::seals_its_grants`): a join's need read alone while they seal its grant.
- A due rotation is owed unasked where this node holds content of its own never sealed (`State::unsealed`).
- A side is chosen by making a commit, not by perm being given it again (`Core::update_perm`).

Left:
1. Mutations of what was mended (see the engine's commits since *the stories pass*): that each mend's test fails without it.
2. What opaque-rules does with a succession dated back by a revoked party on its own node root (`attack.rs`, two ignored).
3. `told` is padded to 64 KiB, so it goes as a page beside the succession, and who takes a key unit fetches that too before it goes by the new keys. Were it kept under the paging threshold, the commit alone would do.

To check:
- `Held::succession`'s maker is read as perm is given the succession: opened later it touches the commit (`seeds::open_maker`).
- `Perms::moved` stamps an actor whose succession went only if perm names it in `Changed::signed`.
- While a fork stands or a role commit is hidden, each role commit on whatever thing moves the one stamp of all sides (`Perms::sides_moved`), so every part and key read by sides is judged again. Content moves it no more. A stamp per thing would do.
- `State::behind` walks every thing with an actor each time a grant on one moves, and `counts` has no case of many (*many actors on one thing* mints them, and passes).
- `make_actor` and `act::ready` take no look at whether the pass has ended.

## Where the design is silent, or will not do
1. **Granting to an actor known by its tid** needs its key unit from somebody who holds it: sync asks for it as for a wanted thing.
