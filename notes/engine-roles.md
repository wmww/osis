# Engine: roles and keys
> Summary: How the engine keeps and writes role data and keys: where each part is, what is derived, when it opens and when it writes, addenda, own self-removals.

Rules: spec/permissions.md, spec/keys.md; why: notes/keys.md, notes/permissions.md. The rules over plain facts are osis-perm's and osis-keys'; the engine gives them what is held and carries out what they ask.

**Principle**: what a node may open, whether a key counts and what it owes are read from the role commits held, never queued by arrival. Only opened secrets and what each role commit says of keys are stored.

## Where things are
- `engine/held.rs`, `engine/roles.rs`: the walk's timelines, rosters, the node's own role.
- `keys/mod.rs`: the facts: what each role commit says of keys, what this node opened, which boxes proved false. `keys/read.rs`: what counts, what is due, who reads, derived keys. `keys/open.rs`: opening. `keys/act.rs`: rotations, re-seals, history entries. `keys/lost.rs`: notes/engine-lost-access.md.
- `flows/grants.rs`, `flows/links.rs`: granting, lowering, finalizing, links. `flows/addenda.rs`.
- `closure/units.rs`: which logs are followed, what each shows. `sync/peers.rs`, `sync/presented.rs`: what this node proves, and the role a peer's proofs give.

## Reading
- **An actor not held is read from its log** by the same functions as a thing held. The role commits kept for that are what `retention::needed` says, along the same grants.
- **Every function that reads keys takes a side or none**, so a blind store and a reader use the same rules (notes/forks.md, Blind stores).
- **A box is opened whatever its commit's verdict**, for reading alone, and once: what it gave or failed to give is kept. A new secret opens the thing's other boxes again, and those of the things whose keys derive from it.
- A judgement about when a rotation is due never reads the clock (`State::reads_standing`).

- **A grant part is held where it is used** (`closure/evidence.rs`). `Acts` keeps, by edits, which grants the commits on each thing rest on; `State::shown_on` is the one test by which a unit carries a `roles.0` part, a node not holding its thing keeps it, and one lacking is fetched. A copy nothing rests on is let go, and its blob row remembers whose grants it wrote, so it is taken again once something does.
- **Whom a box is for is read, never stored** (`State::names`, per commit, over the secrets held and the keys known of each actor). `State::divides` finds the boxes that decide a key, in this node's reading and each side's: the log shows those actors' grants. `State::rings` gives the things on whose ring a grant lies, found without the grant itself, so that one not held is asked for; it goes sealed under the units of each.
- **Reach** (`closure/units.rs` `seen_by`; to go, issues/permissions-unit.md) is read per thing from what its units and the logs carry, never from what the node holds of an actor besides, each actor marked by who is taken to reach it: a reader, a store, a follower of the log alone (`SeenBy`). `follows_log` walks the same grants up from the actor and must agree with it. A role commit of another thing opened under a thing's units that pends here (`Acts::opened`, fed by `open_entry`) counts by the thing it is on while it pends: its header waits for that thing's log, which is followed only once reach names the thing.
- **Evidence beside the units**: a stamp's grants are `By::Stamp`, fed from sync's entries (`Engine::set_stamped`). A peer's own grants shown for a proof or a delete are held per connection (`shown_grants`, dropped by `shown_gone`). `role_given_by` shows along the shortest path giving the node its role, its own grants only on hops it proves by signature.
- **A node asks for actors it may have a role on** (`State::may_give`): its own grant on an actor is in no log, so for a thing it wants and knows no role on it names each actor of the roster, until it knows how it has or lost the thing.

## Writing
- **Before encrypting** under a thing, the node finalizes what ran out and makes the rotation that is due (`keys::act::ready`). Where it may not, the write is refused: another must act first. An ephemeral write does the same first, as a durable commit ahead of it.
- **At the end of a pass** it rotates the actors it writes, adds missing boxes and history entries, and goes on until nothing more is owed.
- A grant carries its boxes, a removal its rotation, in one commit. A role commit writes one thing, so changes to several things are several commits of one transaction.
- A grant writes a new entry beside the reset of the last one, never into it: nested writes of two admins would combine, and a raise could lose an `until`.

## Addenda
Written at each input's end (notes/addenda.md). Which commits a removal left out is one table, and whether this node should write is another, so a role or a key arriving decides again with no trigger kept.

## Own self-removals
Applying one puts it in `held_wait`, at its author and at every node of the same actor, received or written. Until it is out, the node judges what it holds and shares as if it had not left, or it could not give the removal to anyone (spec/keys.md §12 By its own self-removal).
