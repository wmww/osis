# What a role commit that seals names of other things
> Summary: Study before the build of the rule in role-loops.md. It holds, rests and costs little, but in a loop it leaks still, as the parts of spent keys go. A second rule closes that with nothing more kept: in a loop, seal only at keys made knowing every revoke held on the loop. It needs two more words, and stands beside leading back, not in its place. A commit that waits counts for reach.

**Modelled**: `seal-basis-model.py` beside this, 25 small arrangements, each node taking and writing one step at a time, or all in step; most are cut before their last state. **Seen**: in the engine. **Read**: from spec or code.

## The rule
A role commit names, beside its basis, the role commits its author held of each thing whose keys it read to seal, but those that something it names reaches already. It is taken once they are held.
- *Whose keys it read*: every thing that reads its own, directly or through others, by the grants held. The seals would not do: they go as spent.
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

**What makes it hard is Growth** (spec/keys.md, Properties): keeping every such part closes it too, at 1.3 KB a rotation in a loop and 80 bytes a reader, for good.

## In a loop: what a key was made knowing
The grants that make a loop never go, and the names say what a key's author held. So:
> - The **loop** of X and M: the things through which X has read on M, and M on X, by the grants held.
> - In a loop, an actor is sealed to only at keys **made knowing** every revoke and every close held on a thing of the loop, and every grant that makes it. A key was made knowing a commit when its own commit reaches it by what it names, one after another.
> - A thing left out for this is rotated: its key is due.

With it and leading back as today, the model leaks in `given` and `regrant` alone, spent parts gone or not, in forks and beside a close.

**Each part is needed** (modelled, the smallest case of each):
- **The grants that make the loop** (`ring3-both`). T is read by M, M by N; D gives T read on N. B, who has not heard of that, revokes A from T and seals T's new key to M's old one. That key knows every revoke. V has heard of the grant and seals N's key to it: A opens T's old key, N's, M's, T's new and N's new.
- **The rotation** (`both-through`). Two revokes apart, on M and on T. Each new key leaves the other thing out, neither knows the other's revoke, and every seal there is sealed to a current key: nothing is due, and who reads one through the other waits for good.
- **Leading back stays** (`locked`). Keys are replaced for other things than revokes: a writer that was given no seal of M makes M's next key. Every key knows every revoke, so T is sealed to M at once, that makes M due, that makes T due, and so on without end. So the rule does not take the place of leading back. That is there to come to rest; this one, to keep the revoked out. The marks of closed things stay as well: they say which side of a fork a key was made on.

**Cost** (counted, nodes hearing all before they write):
| | role commits till rest, today's sealing | with it |
|---|---|---|
| a revoke in a loop of two, of three | 3, 4 | 3, 4 |
| two revokes apart in a loop of two | 2 or 3 | 4 or 6 |
| ... of three | 5 | 8 |

A thing may rotate twice for two revokes made apart. Kept for good: 32 bytes a name.

**What is a revoke here**: a grant write that leaves an actor below read, and a close. Not a grant without history: nobody lost what they could open, and leading back leaves the actor out for a round, as today (read).

**Hostile** (read): a key made by a revoked party after its revoke does not count, whatever it names, as its part is invalid. A revoke made up takes an admin of a thing of the loop, costs each thing of it a rotation as a true one, and goes with that admin. Names that do not reach hold up their own commit.

**Closing or opening the loop beside a revoke** (`old`, `open`): nothing new.

**A reader waits** as after a revoke in a loop today, for a writer of the thing left out; after two revokes apart, one round more.

**Left**:
- Two people closing a loop apart (`given`, `regrant`; role-loops.md, The leak): who has not heard of the grant sees no loop.
- `Early`: writers that rotate before they hear the rest may go on without end, as today.

## Storage
A role commit of an actor is named once by each thing that seals to it, not at each rotation: what the basis reaches is not named again. Ten revokes with 2 readers or 8 add no name after the first seal to each reader, and the seals kept stay the same (counted in the model). In a loop, one name a rotation. 32 bytes each, in the header, for good: never rotations times readers, and never more than one for each role commit of the actors, which whoever holds the thing keeps whole already. Writers rotating apart each name the same ones.

## Rest
Every history looked at came to rest where nodes hear what is offered before they rotate, or take single steps in random order, with a node changing sides of a fork too. Where writers rotate always before they hear the rest, some loops and forks go on without end, by today's rule as well. So **rotations go on waiting for the pass**; only seals stop waiting.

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
| keys.md §6 Left out | | the three points above, after leading back, whose reason is then rest alone |
| keys.md Growth | "but for a key sealed to one that others have not heard of (§7): …" and the sentence after | nothing |
| keys.md §1 Frozen | "neither does one a seal of whose own commit is sealed to it" | nothing: that commit pends too |
| keys.md §4 Due | "and an actor granted read whose making is not held … has ended without it." | nothing: "A key whose record is not held is not current" stands, with no pass waited for |
| keys.md §6 Re-seal | "when a pass of the thing ends" | "once a pass over the sources connected has ended" |
| keys.md §6, last point | the whole | nothing |
| keys.md §7, "neither it nor a key it rests on … is not known" | the whole | nothing |
| keys.md §9 | "and no key that §7 bars for one not heard of"; the point on a key that does not count being a tip | nothing |

In code go: `Roster::passed` and `coming`, `ThingKeys::barred`, `Rests::unheard`, and the wait in `keys_owed` for seals.

The test that shows the leak in the engine, for the build: three role commits shown to #1 out of `World::made` (the grant of T on M as #0 has it after its own rotation, and the revoke), a pass ended, a write by #1, and the ear of the revoked #2.
