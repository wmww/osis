# Forks
> Summary: Why a fork between equal admins is settled by each node for itself, and how: the ground rules, trust and choosing, the pending state, keys and content on a side, forks of an actor's keys, blind stores, where the code may ask about sides.

Why there have to be forks, and what was weighed in their place: notes/impossible.md, Equal admins with nobody above them. The rules of today: spec/validity.md §1.5, §5. Why a loop is the fork: notes/studies/what-stands.md. The rules to come, by which a commit by replaced keys that nobody spoke for is a fork as well: core/test/actor-model/README.md, The rules. Code: osis-perm (notes/perm.md), engine `sides.rs`.

**Principle: a side is an ordinary view.** A node runs the ordinary rules over what it holds and what it trusts, its **trust set**. Its state follows from both. What no side can hold falls for everybody, and what is left open is the fork, the same at every node with the same commits. A node's side answers that, and nothing else. Forks are permanent, and no rule waits for one to settle.

## Ground rules
- A node reading a forked thing is on a side or holds it **pending**. Its side comes from what it alone knows: its own act, or what it held first. Failing those it waits for its user. Only there do nodes that hold the same commits stop agreeing. A user can switch back and forth, slowly if need be.
- **An admin who is no party ends a fork for everybody** by revoking a party of it, as the list of that revoke leaves out what fell at its writer. So can a party, by leaving in a way that gives up its own revoke (spec/validity.md §1.8 Giving way; `Engine::give_way`): any node that holds the admin key of the actor whose revoke it is. Where three each revoked both others one leave does not settle it. Later somebody revoked can open another, which nothing prevents.
- **One side per party**: a party's writes go to its side. None is kept on both because its writer holds roles on both.
- Default sides take the simplest rule that finds the honest party where the node can tell.
- **Contained** is said of the code, not of the damage: a fork may do wide harm, but its handling must not spread. Fix the design rather than an odd case.
- **Not prevented**: a hostile party acting with a node's own keys; a wrong default sealing keys to a hostile party; an admin who was left in place quietly undoing a revoke; a revoked node that erases, and has to fetch again if that turns around, once it is told or still syncs something that tells it; role history growing; a revoked admin raising a warning.

## Trust and choosing
- **Trust is what stood after the last batch.** So nothing records a default side: a side is what the node read before the fork came, or its own act.
- **One batch is one moment** (`Engine::begin_batch`, else a writer step). Own unasked writes wait for its end, else one would be written on a reading the batch never stood on.
- **A revoke counts as arrived when it is taken in**, not when it is first seen. So a hostile admin can hold back what a revoke waits for, and with it pick a third node's side. To count from first sight would give the side to whoever plants a revoke.
- **Kept on disk** (`records::SIDES`, `osis_perm::Kept`) is only what the held commits do not tell. At an open all that stands there counts as trusted. A revoke that fell due while the node was closed is a batch of its own, else it would find no side.
- **A choice** is one transaction that judges everything again. In an open fork it withdraws no earlier answer, or two questions could take turns for ever.
- **Told**: once per taking, or succession, come into an open fork on what the node reads. Forks that trust settled are listed, not told. The list is limited, and each author's first comes before anyone's second, so a flood hides nobody else's.
- **Nobody shares a side.** A node chooses only by its own writes. Pairing passes on no trust, and another node behind the same actor that got the two in the other order is on the other side until its user switches. Who comes new, or was away for long, gets both at once and has no side.
- **What a node takes reads no side**: every role commit that could have applied is held and handed on (spec/validity.md §1.9). But readers of two sides share nothing, so most of the other side's comes only through a blind store, or once that side is taken. Else one who was revoked and made a fork at a node would go on hearing the grants change there.

## Pending
Pending covers the forked thing, and each thing that the node has its role on only through the actor of a pending one (spec/validity.md §5.4); today also a thing never read on which a hidden role commit matters. It is kept as in a blind store: it syncs, its keys stay, it can be neither read nor written, and the node does no upkeep on it.
- Turned down: showing what every side agrees on. It needed three rules of its own.
- The price: a revoked admin can blank a thing, and what is reached through it alone, at new and long-offline nodes, until their users choose. It never takes it. Where the forked thing is an account, that is everything the account reaches. A node with nobody to ask stays pending.

## Keys and content on a side
- **Keys follow the reading**: a key resting on a revoke this side does not apply counts for nothing here (spec/keys.md §14). Each side makes its own, sealed to its own actors, so that no write made on a side is read by the party that side revoked. Were a key to count wherever its writer does, the sides would rotate against each other without end.
- **Content follows its author**, whatever side made its key. A writer both sides know reads and writes on both. A part that a node could open only by the other side's keys waits (spec/keys.md §10 Another side's), so switching back and forth never hands one side's writes to the other.
- **What was made before the fork** is shared. Once a fork is over, the winner's keys carry the loser's, and what was written there is read.
- Nothing below the judging of roles feeds back into it. Letting a defeated lowering's keys decide which grants count has cases with no answer.

## A fork of an actor's keys
Two behind an actor who replace its keys apart leave two sets, and no revoked admin is needed for it. On a thing where the actor has a role it puts nobody's role in question by itself.
- **Those behind the actor** see who made each set. They go by those of people still in, and the next succession joins them. So honest ones settle with no user.
- **Outside** a node goes by what it had first, and by both where they came at once. It reports the fork, and its user may choose.
- **Who holds replaced keys can leave such a fork**, and no more. It stays, as nobody in holds the key of its end to replace it.
- **Beside a fork of the thing behind**, each side tends its own ends. One left so may be open to somebody revoked: issues/design-pass.md, What is wrong until it is built, 2.

## Blind stores
A node keeping a thing in a blind store has no side: it reads nothing, and acts only for others, who each have theirs. So it asks what may be, each undecided act read as helps the question, however many sides there are (spec/validity.md §5.3).
- **It does not pick one by itself.** A store with no order to go by would take the side of whoever dated lowest, the revoked admin. (Its user is to be able to: issues/what-a-store-serves-in-a-fork.md.)
- **It may not ask for what all sides allow.** Then no revoke would take effect while a fork stands, which a revoked admin starts at will.
- The price: a writer on one side cannot delete there what one on the other stamped, so a purge may wait for the fork. And a party with a role on no side may be served, and its stamps taken (issues/what-a-store-serves-in-a-fork.md). Nobody seals a key to it: that goes by a node's own reading alone.
- **Spent keys** are asked the same way. A key that counts on some side alone is kept as frozen. One that a side needs may still go where a key that surely counts carries it: that one stays, and a writer carries it on (spec/keys.md §7).

## Where the code may ask about sides
No rule names the other side or asks whether a fork is open, except:
1. **osis-perm**, which takes the trust set, finds the loops and works out the two readings.
2. **The moves of the trust set, and the API** (engine `sides.rs`): batches, choices, notifications, pending. To answer one's own revoke needs a role that the reading does not give: `Engine::trusting` reads as without the takings the answer takes out.
3. **What is owed every side** asks the open reading (`Side::May`, `Side::Surely`): a store's roles, stamps and deletes, spent keys, whose side a key is of.
4. **The ends of an actor's keys**: who signs or replaces keys asks for the ends it does not come to (`Actors::ends`, spec/actors.md §4.1, §8), and a store's room is split by them (osis-sync `store/sides.rs`, spec/sync-store.md §5 Sides).

A new corner case changes this list or the design. It is never a check where the case appeared.
