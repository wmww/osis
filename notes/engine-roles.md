# Engine: roles and keys
> Summary: How the engine keeps and writes role data and keys: where each part is, what is derived, when it opens and when it writes, actors' keys, vouches, own self-revokes.

Rules: spec/permissions.md, spec/actors.md, spec/keys.md; why: notes/permissions.md, notes/actors.md, notes/keys.md. The rules over plain facts are osis-perm's and osis-keys'; the engine gives them what is held and carries out what they ask.

**Principle**: what a node may open, whether a key counts and what it owes are read from the role commits held, never queued by arrival. Only opened secrets and what each role commit says of keys are stored.

## Where things are
- `engine/held.rs`, `engine/roles.rs`: the walk's timelines, grants, the node's own role.
- `keys/mod.rs`: what each role commit says of keys, what this node opened, which seals proved false. `keys/read.rs`: what counts, what is due, who reads, derived keys. `keys/open.rs`: opening. `keys/act.rs`: rotations, re-seals, history entries. `keys/lost.rs`: notes/engine-lost-access.md.
- `flows/grants.rs`, `flows/links.rs`, `flows/vouches.rs`: granting, lowering, links, vouches.
- `apply/mod.rs` (`examine`), `apply/validity.rs` (`taken`): which role commits are taken.
- `actors.rs`: the records of actors, their successions and what these tell; what goes of them once nothing here names the actor.
- `closure/units.rs`: which key units are synced, whom a thing names. `sync/peers.rs`: the actors this node proves, and the role a peer's give.
- `keys/seeds.rs`: the actors of things, their seeds, whom the node is and signs as, which keys are due, who wrote a commit behind its author.

## Reading
- **What hides is opened once** (`seeds::open`): a part's bytes are read again only for a seed or name this node lacks that may open now (`State::may_give`). What is asked of actors by many (`actors_of`, `names`, `seals_of`, `inner_author_in`) are rows, so a grant moves only the readers whose answer it changes.
- **Whom a node is and what it signs as are two readings**, as a node that has not got an actor's new seeds yet has lost nothing. `State::behind` goes by the grants alone: every actor of a thing on which one of the node's has read or above, at the lesser role. It gives the role on a thing, what is served and lost. `State::signs` is the level at which it holds the seeds of an actor's current keys. It gives writes, rotations and words.
- **Which actor writes** (`State::writer`): the one the caller names, else of those that may make the whole write the one with the best role, then the nearest to the node, then the least ID, the public last. Any but the node's own actor writes in commit form: a session of its own per node would tell outsiders how many nodes write as it.
- **Every function that reads keys takes a side or none**, so a blind store and a reader use the same rules (notes/forks.md, Blind stores).
- **A seal is opened whatever its commit's verdict**, for reading alone, and once: what it gave or failed to give is kept.
- A judgement about when a rotation is due never reads the clock.
- **By a key its author's key unit does not show**, a role commit is refused, and wanted again once that unit moves. Content by one pends (`Reason::MissingKey`), and content by a replaced key does too (`Reason::Unauthored`), but where this node would speak for it (`vouches::speaks_for`).
- **A role commit is taken or refused whole** (osis-perm `could.rs`): a refused one is stored nowhere, and says which grants it lacked (`Ingested::Refused`). One taken that waits pends with what it says of keys noted (`Indexes::said`), so those are frozen; every other reader of `said` passes over commits not held.

## Writing
- **Before encrypting** under a thing, the node makes the rotation that is due (`keys::act::ready`). Where it may not, the write is refused: another must act first. An ephemeral write does the same, as a durable commit ahead of it.
- **At the end of a pass** it rotates the actors it writes, adds missing history entries, until nothing more is owed. A missing seal of a thing's key it adds at once (`State::seals_owed`). One of a seed is held back while the key is due or the actor is left out (spec/actors.md §7).
- **Keys of an actor** (`keys::act::replace`): who lowers or revokes on the thing behind it replaces at once what that makes due, after the words it owes; everyone else after a complete pass, or two nodes replace the same keys. Where more than the read key is due, whoever holds the admin key makes an admin succession: after it no write succession of an older set is asked about.
- **Which ends it replaces** (`State::to_succeed`, osis-keys `successions`): those it tends (spec/actors.md §8). One of another side of a fork behind the actor is left alone, else the sides replace each other's keys without end. That also leaves open an end that should go: issues/simplify-successions.md, 2.
- **Who is out hands over** the end it made (`State::hands_over`), though it reads the thing behind no more.
- **What a succession tells is opened whole or not at all** (`seeds::open_told_of`): who made it, the seeds and the causes, which are received as if they came on the thing behind. The opened row stays once the sealed bytes go. One that this node cannot open says nothing of who made it, so its keys are not due by that: else two nodes would replace them, neither hearing of the other.
- **An actor is named again** under a key of the thing whose floor hides its name (`State::names_behind`), or who was let in without history would never act as it.
- A grant writes a new entry beside the reset of the last one, never into it: nested writes of two admins would combine.
- **An own commit that a succession hides** is told to its user only once no word is to come (`flows::vouches::own_now`): after a complete pass of the things behind its author, begun after the succession came.
- **The order at an input's end** (`keys::act::finish`): words, then, round by round: what is sealed is opened, sets are handed over, actors' keys replaced, seals of seeds added, things' keys rotated, seals and history added. Words come first, as after the succession they would need one themselves.
- **Vouches** are written at each input's end (notes/vouches.md). What fell to a revoke, was signed with a replaced key, or is hidden and unanswered is one table over the held commits; it reads the author's keys as well as the verdict (`Perms::words_for`), as a word is owed against a rival the node does not go by. What it had in time a node says as whichever of its actors may; that who wrote a commit is in, only as that commit's author, as nobody outside is to learn that two actors have somebody in common. That table and what is owed on each thing are followed, so a role, a key or a revoke arriving settles it again with no trigger kept.
- **Who left with may-grant** is closed by an admin's node (`Engine::left_open`, spec/permissions.md §2.5), after a complete pass.
- **Own self-revokes** wait in `held_wait`, at every node of the same actor. Until one is out, the node judges and shares as if it had not left, or it could not give the revoke to anyone (spec/keys.md §12).
