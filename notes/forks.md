# Forks
> Summary: Why a fork between equal admins is settled by each node for itself, and how: the ground rules, where the code may ask about sides, trust and choosing, the pending state, keys and content on a side, blind stores, an end for everyone, the alternatives weighed.

The rules: spec/validity.md §1.5, §5. Why a loop is the fork: notes/studies/what-stands.md. Code: osis-perm (notes/perm.md), engine `sides.rs`.

**Principle: a side is an ordinary view.** A node runs the ordinary rules over what it holds plus its **trust set**, the takings it believes. Its state follows from both. Forks are permanent, and no rule waits for one to settle.

## Ground rules
- No authority above the admins, nothing hidden, nothing a user may want to change fixed into a thing. The mint admin is history and has no power once revoked.
- A node reading a forked thing is on a side or holds it **pending**. Its side comes from what it alone knows: its own act, or what it held first. Failing those it waits for its user. Only there do nodes stop agreeing. A user can switch back and forth, slowly if need be.
- **One side per party**: a party's writes go to its side. None is kept on both because its writer holds roles on both.
- Default sides take the simplest rule that finds the honest party where the node can tell.
- "Contained" is about the code, not the damage: a fork may do wide harm, but its handling must not spread. Fix the design rather than an odd case.
- **Not prevented**: a hostile party acting with a node's own keys; a wrong default sealing keys to a hostile party; a current admin Q that Y left in place quietly undoing Y's revoke of Q's friend (Y should have revoked Q too); a revoked node erasing and having to fetch again if that turns around; role history growing; a revoked admin raising a warning.

## The coherence rule
No rule names the other side or asks whether a fork is open, except in four places:
1. **osis-perm** takes the trust set, finds the loops and works out the two readings.
2. **The trust set's moves and the API** (engine `sides.rs`): batches, choices, notifications, pending.
3. **What is owed every side** asks the open reading (`Side::May`, `Side::Surely`): a store's roles, stamps and deletes, spent keys, whose side a key is of. While nothing is undecided there, `Perm::unsettled` is none and the node's own reading answers.
4. **The ends of an actor's keys**, as no role is in question there: who signs or replaces keys asks for the ends it does not come to (`Actors::ends`, spec/actors.md §4.1, §8), and a store's room is split by them (osis-sync `store/sides.rs`, spec/sync-store.md §5 Sides).

No fork query belongs elsewhere. A new corner case changes this list or the design. It is never a check where the case appeared.

## Trust and choosing
- **Trust is what stood after the last batch**, so nothing records a default side: a side is what the node read before the fork came, or its own act.
- **One batch is one moment** (`Engine::begin_batch`, else a writer step). Own unasked writes wait for its end, else one would be written on a reading the batch never stood on.
- **Kept on disk** (`records::SIDES`, `osis_perm::Kept`) is only what the held commits do not tell: the trusted takings that the open reading may read otherwise, the trusted successions that have rivals, which rivals are by who is out, the things read once, and the hidden role commits the user took as authored. At an open all that stands there counts as trusted. Trust moves once what was held is given (`Core::resumed`) and before anything that waited is taken in: a revoke that fell due while the node was closed is a batch of its own, else it would find no side.
- **A choice** is one transaction that judges everything again. In an open fork it withdraws no earlier answer, or two questions could take turns for ever. Nothing is fetched for it but what newly counts and is missing.
- **Answering one's own revoke** needs a role that the reading does not give: `Engine::trusting` reads as without the takings the answer takes out.
- **Told**: once per taking, or succession, come into an open fork on what the node reads. Forks that trust settled are listed, not told, and a node that opens tells of none it held.
- **The list** is limited in takings. Each author's first comes before anyone's second, so a flood hides nobody else's.
- **What a node takes reads no side**: every role commit that could have applied is held and handed on (spec/validity.md §1.9). But readers of two sides share nothing, so most of the other side's comes only through a blind store, or once that side is taken (issues/readers-of-two-sides-share-nothing.md).

What follows:
- A revoke counts as arrived when it is taken in, not when it is first seen. So a hostile admin X can pick a third node's side: X rewrites its own grant, gives that only to Y, and Y's revoke waits elsewhere until X lets the write go. Counting from first sight would give the side to whoever plants a revoke.
- A node chooses only by its own writes. Another node of the account that got the backdated revoke first takes that side until its user switches.
- Pairing passes on no trust, and nothing follows another node's choice.
- A new or long-offline node gets both at once and has no side.

## Pending and ending
- **Pending** covers the forked thing, a thing never read on which a hidden role commit matters (spec/actors.md §5.4), and each thing that the node has its role on only through the actor of one of these (spec/validity.md §5.4). It is kept as in a blind store: it syncs, its keys stay, it can be neither read nor written, and the node does no upkeep on it.
  - Rejected: showing what every side agrees on. It needed three rules of its own.
  - The price: a revoked admin can blank a thing and what is reached through it alone, at new and long-offline nodes, until their users choose. It never takes it. For a fork on an account that is everything the account reaches. A node with nobody to ask stays pending.
- **An end for everyone**: a list names nothing that fell at its writer (spec/validity.md §1.8), so an admin of one side who revokes a party of the other ends the fork at every node, until somebody revoked dates back a revoke of that admin (issues/fork-ends-when-a-party-is-revoked-everywhere.md). One of two parties can end it for good (notes/vouches.md, Giving way).

## Keys and content on a side
- **Keys follow the reading**: a key resting on a revoke this side does not apply counts for nothing here (spec/keys.md §14), for the forked thing and for all that its actor reads. Each side makes its own, sealed to its own actors, so no write made on a side is read by the party that side revoked. Where a key counted wherever its writer does, the sides would rotate against each other without end (osis-keys `a_fork_keeps_its_sides_keys_apart`).
- **Content follows its author**, whatever side made its key. A writer both sides know reads and writes on both. A part a node could open only by the other side's keys waits (spec/keys.md §10 Another side's), so switching back and forth never hands one side's writes to the other.
- **What was made before the fork** is shared. Once a fork is over, the winner's keys carry the loser's, and what was written there is read.
- Nothing below the judging of roles feeds back into it. Letting a defeated lowering's keys decide which grants count has cases with no answer.

## A fork of an actor's keys
Two behind an actor who replace its keys apart leave two sets, and no revoked admin is needed for it. It is no fork of a thing: nobody's role is in question, and nothing goes pending.
- **Those behind the actor** go by the sets made by who is still in, and the next succession joins those, and puts out any not known to be made so. So honest ones settle with no user.
- **Outside** a node goes by what it had first, by both where they came at once. It reports the fork, and its user may choose.
- **Who holds replaced keys can leave such a fork**, no more. It stays, as nobody in holds the key of its end to replace it. An honest party that is out signs its set over to those still in (notes/vouches.md, Giving way).
- **Beside a fork of the thing behind**, each side tends its own ends. One left so may be open to somebody revoked: issues/simplify-successions.md, 2.

## Blind stores
A node keeping a thing in a blind store has no side: it reads nothing, and acts only for others, who each have theirs. So it asks what may be, each undecided act read as helps the question, however many sides there are (spec/validity.md §5.3): a role, a stamp, and a delete that surely may or rests on the stamp's own grants.
- **It may not take a side.** Sides differ in what is valid before anything signed says so. A store with no order to go by takes the side of whoever dated lowest, the revoked admin.
- **It may not ask for what all sides allow.** Then no revoke would take effect while a fork stands, which a revoked admin starts at will.
- The price: a writer on one side cannot delete there what one on the other stamped, so a purge may wait for the fork. And a party with a role on no side may be served, and its stamps taken, where what gives it the role holds partly on one side and partly on another (issues/store-serves-by-no-side.md). Nobody seals a key to it: that goes by a node's own reading alone.
- **Spent keys** are asked the same way. A key that counts on some side alone is kept as frozen. One that a side needs may still go where a key that surely counts carries it: that one stays, and a writer carries it on (spec/keys.md §7).

## Coming back after erasing
Designed, not built. A node revoked under its default side erases like any revoked node. If that turns around it syncs again, and what nobody kept is lost. A node that wrote its own revoke keeps its data, as it is on its own side. The one rule: a revoke whose list drops another's revoke of G reaches G as a grant does, by G being told or by what G still syncs.

## Why no top authority
A revoked admin can sign two conflicting writes and controls all that is in them: dates, hashes, lists. A rule reading only signed data has three outcomes: the revoked admin picks the winner, nobody wins, or someone else's signature decides. Age cannot limit it without breaking "state follows from what is held".

An irremovable top admin fixed in the record would settle it, and was the first design. Its other jobs (naming the tid, inheritance, derived keys) need only a record and an ordinary mint admin (notes/permissions.md, Mint admins).

Weighed:
- **A. The earliest date wins**: a revoked admin can take the thing back.
- **B. A mutual revoke revokes both**: one hostile admin can wipe out all of an account's.
- **C. A top role above admin that can be handed on**: two hand-offs at once make two, and an account's nodes lose power over its things.
- **D. A majority of the other admins**: is B below three admins.
- **E. An optional witness** that orders role changes: the only real prevention, and a trusted party unless one opts in.
- **F. Admins only, and each user settles it**: the design. Users who choose differently split one thing until someone switches.

Ranking admins does not avoid forks either (notes/fork-alternatives.md).
