# What a role commit that seals names of other things
> Summary: Study before the build of the rule in role-loops.md. It holds, rests and costs little while every part is there. In a loop it leaks still, as built parts of spent keys go: a writer can hold the grant that closed the loop without its word of what the key was sealed to. That is the Growth promise against the revoke; ways out below, the best one more clause. One more sentence is needed whatever is chosen: a commit that waits counts for reach.

**Modelled**: `seal-basis-model.py` beside this, 19 small arrangements, each node taking and writing one step at a time, or all in step; most are cut before their last state. **Seen**: in the engine. **Read**: from spec or code.

## The rule
A role commit names, beside its basis, the role commits its author held of each thing whose keys it read to seal, but those that something it names reaches already. It is taken once they are held.
- *Whose keys it read*: the reading actors, and every thing their current keys' seals lead to (what `leads_back` walks).
- The list and its layout are there: `beside` in `Role` (spec/wire.md §4), which is now for one thing alone.

## Hostile names
- **Nothing honest rests on what others cannot get** (modelled: `junk`, `false`, `far`). An honest author names only what it took, it took that only with all it names, and it serves all of it: role commits in a permissions unit never go, and "could have applied" never turns back (spec/validity.md §1.9). A name of a commit nobody has holds up its own commit alone.
- **A name counts only for a thing the commit's own reaches.** Without that (`far`), a node that holds some other thing Z for itself takes a commit naming one of Z, writes on it, and those who do not sync Z never take what it writes.
- A key whose commit pends stays frozen, and that is enough.
- **A seal to a key not heard of** is then false, or of a key long spent: an honest one came with that key's commit. So there is nothing to wait for: the key is not current, and a rotation is due as for any other. Reading such a seal as not there, which would save the rotation, leaks in a fork: a spent key counts again where what spent it fell, and the key sealed to it is kept.

## What must be added: reach
A grant of T on M names T's role commits. Who holds M and nothing of T learns that M reaches T only by that grant, which pends for them: it waits for good (modelled, in 11 arrangements). So **the grant writes of a commit that pends for its names count for reach** (spec/sync-judgement.md §3). Only for a commit that could have applied, or anyone could have nodes sync units.

## What stays wrong: spent parts in a loop
The rule makes a writer hold the *commits*. What a key is sealed to stands in a part, `keys.0`, and that goes once its key is spent (spec/keys.md §9).

1. M reads T. D grants T read on M: M's key m0 is sealed to t0, which A opens.
2. D revokes A from T, and at once rotates M. The grant's `keys.0` is spent and goes, in the same transaction (seen).
3. B gets from D the revoke, and the grant it names, as D has it now: without that part. D's new key of M is held back, or the connection ends.
4. To B nothing says that m0 leads back. It seals T's key to M by m0, and A reads what B writes.

Seen in the engine: #1 given just that writes what the revoked one opens; given the grant while it was whole, it does not. The study before had no parts going. **Without a loop nothing is lost by it** (`below`, `beside`, `deep`).

**The guarantee that makes it hard is Growth** (spec/keys.md, Properties). Three ways:
| | closes | costs |
|---|---|---|
| leave it, as an issue | nothing | the leak in loops, for who is given M's old state and not its new. With seals added at once, a lost connection is enough, where today it takes an hour |
| **a `keys.0` part that seals a thing's key to one that reaches it (spec/sync-judgement.md §3: by grants that ended too) is kept** | all, a fork and a close too (modelled) | Growth gets an exception for loops: each rotation in one keeps its record, 1.3 KB, and about 80 bytes a reader, for good |
| the header names the keys a commit writes at, and one without that part is taken only with what supersedes them | loops of two, not of three nor in a fork (modelled) | 32 bytes a role commit for good, and a new way to wait |

I would take the second. It is a clause beyond the one rule. It takes the place of an exception to Growth that goes (below), and costs nothing where there is no loop.

**Left whatever is chosen:**
- Two people closing a loop apart (`given`, `regrant`; role-loops.md, The leak).
- A hostile server that takes the kept part out itself: each part is checked alone, and a node cannot tell it from one that went as spent (read). A node with no other source gains it no more than keeping back the revoke would.

## Storage
A role commit of an actor is named once by each thing that seals to it, not at each rotation: what the basis reaches is not named again. Ten revokes with 2 readers or 8 add no name after the first seal to each reader, and the seals kept stay the same (counted in the model). In a loop, one name a rotation. 32 bytes each, in the header, for good: never rotations times readers, and never more than one for each role commit of the actors, which whoever holds the thing keeps whole already. Writers rotating apart each name the same ones.

## Rest
Every history looked at came to rest where nodes hear what is offered before they rotate, or take single steps in random order, with a node changing sides of a fork too. Where writers rotate always before they hear the rest, some loops and forks go on without end, by today's rule as well. So **rotations go on waiting for the pass**; only seals stop waiting. But where spent parts go in loops too, forks did not all rest.

## Who waits longer
| who | for what | sees |
|---|---|---|
| a reader or writer whose only source keeps an actor's part back | the revoke or grant sealed to that actor | the roles from before. The source could have kept back the commit itself |
| one taking up a thing shared with an actor of very many people | that actor's permissions unit, whole, before the first role commit sealed to it | the thing comes later. It syncs that unit today too, to judge writes (read) |
| a blind store | the same | nothing: it hands the commit on once it has both |
| a node long offline | nothing more: both units come in one pass | |
| one told that its role ended (Ended, Show) | the units of the actors named | needs a word in the spec: the message carries what is named of T alone, or it would carry an actor's whole role history |

**Shorter**: a reader without its seal waits for a pass over the sources connected, not an hour.

## Not modelled, by reading
- **Floors**: whom a floor bars is judged by the thing's own keys and grants alone. The names change nothing.
- **Derived keys**: one has no commit and names nothing. Recording it seals to its base, and names the mint admin's role commits as any seal.
- What a store under its caps for M refuses, it cannot hand on with T's commit: such a store passes on nothing sealed to M (spec/sync-store.md, caps).

## What goes from the spec, and what comes
| where | goes | comes |
|---|---|---|
| commits.md §2 Held beside | "the role commits of its thing" alone | "It also names, of its own thing, [as now], and of each thing whose keys its author read to seal (spec/keys.md §6), the role commits held there: those that nothing it names reaches." |
| commits.md §4 Pending | "that is no role commit of its thing" | "that is a role commit of no thing its own reaches" |
| sync-judgement.md §3 Reach | | "A grant write of a commit that pends only for what it names counts." |
| sync-opens.md §6 | "what it names" | "what it names of T" |
| keys.md Growth | "but for a key sealed to one that others have not heard of (§7): …" and the sentence after | nothing, or "but for things that read each other: what seals their keys to each other stays" |
| keys.md §1 Frozen | "neither does one a seal of whose own commit is sealed to it" | nothing: that commit pends too |
| keys.md §4 Due | "and an actor granted read whose making is not held … has ended without it." | nothing: "A key whose record is not held is not current" stands, with no pass waited for |
| keys.md §6 Re-seal | "when a pass of the thing ends" | "once a pass over the sources connected has ended" |
| keys.md §6, last point | the whole | nothing |
| keys.md §7, "neither it nor a key it rests on … is not known" | the whole | nothing |
| keys.md §9 | "and no key that §7 bars for one not heard of"; the point on a key that does not count being a tip | with the second way, in What goes: "A `keys.0` part that seals X's key to a thing that reaches X stays." |

In code go: `Roster::passed` and `coming`, `ThingKeys::barred`, `Rests::unheard`, and the wait in `keys_owed` for seals.

The test that shows the leak in the engine, for the build: three role commits shown to #1 out of `World::made` (the grant of T on M as #0 has it after its own rotation, and the revoke), a pass ended, a write by #1, and the ear of the revoked #2.
