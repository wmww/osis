# An actor's grants in the open: the permissions unit
> Summary: The simplification the keys branch makes before it lands: an actor's log becomes its permissions unit, whole and open to whoever knows its tid (vision/permissions.md), and what hid grants goes. Says what goes, what stays though it looks part of it, what to check first, and what is done when.
> Priority: normal
> Tags: perm, keys, sync, engine, spec

The model: vision/permissions.md. Today a node judging by an actor it does not hold follows its **log**, which hides whom each role commit grants until that party acts (spec/sync-judgement.md §2 Logs). Hiding it is what most of the machinery below is for. Sizes and reasons of each part: issues/keys-design-review.md.

## The target
- **Permissions unit** of a thing actor M, in place of its log unit. It holds M's creation record and every role commit of M that gives, with its `roles.0`, `actor.0` and unspent `keys.0` parts, those from before M became an actor included. All of it is in the open, box names too.
- **Never `secrets.0`**: the sealed keys stay in M's own units, for those with a role on M.
- **Who gets it**: any peer that asks for it by its address, with no proof. A node offers it unasked only to a peer it shares a thing with that reaches M.
- **Who syncs it**: a node holding or wanting a thing that reaches M. A thing T **reaches**:
  - the things on its record chain;
  - each actor with a standing grant on it;
  - each actor on the path of something T's units carry, its grant standing or ended, as old writes are judged by it;
  - what those reach in turn.
- **Judging**: a node judges by M's permissions unit exactly as one that holds M does. One rule for both, no case for a party not shown.
- **Serving**: a peer proves its key actors by signature, and the node reads the peer's role from the grants it holds.
- **Things that are no actors** keep their grants in their own units, seen by whoever has a role on them, a blind store included.

## What goes
| What | Where |
|---|---|
| A grant's `secret`, the header's marks, and leaves judged by what they open | spec/permissions.md §2.2; spec/commits.md §2 Marks, Opens; core/commit header, engine flows |
| Box names: a box names its actor and the keys it is sealed to | spec/keys.md §3; spec/wire.md §7; osis-keys names, core/crypto |
| Grants of other things carried as evidence under the units of a thing the node reads or of its roster, those of rings among them | spec/sync-judgement.md §2 Evidence; engine closure/evidence.rs |
| Undecided parts and ends | spec/commits.md §4; engine apply, `sides` |
| Actor names, the challenge and its answer, "out of date" | spec/sync-opens.md §2; spec/wire.md §11.2; osis-sync opens/prove.rs |
| Showing a path's grants before a delete, and the shower's own grants on an actor | spec/sync-opens.md §6 Show; opens/show.rs |
| Whom a log is served to, and what a follower is not shown | spec/sync-judgement.md, Properties and §2 Logs |

With them go the models of what is gone (`OpenKem`, `ActorRemovals`, `log_counts.py`, `log_served.py`, the hiding half of `nested_fork.py`), and the tests of hiding.

## What stays
Each looks part of the above and has another reason.
- **Sealed role commits inside a kept unit** (spec/sync-judgement.md §2 Inside a kept unit). A blind store of T must not learn which other things T's closure holds, nor their actors, and a reader must be able to open that closure from the store alone.
- **Show, for a thing's own grants.** Bob is granted a role on T, and Alice's node, which holds T, has not heard. T is no actor, so its grants are not open and she tells Bob nothing. Bob has to show her the grant. `RosterServed` fails without it.
- **Ended**, for the same reason: a party whose role on T ended cannot read T's grants to learn it.
- **Wanting an actor for its boxes** (spec/sync-set.md §2). The permissions unit has no sealed keys, so a node that reads X only through M still needs M's own unit to open them. The other half of that rule, for grants a log does not show, goes.
- **Basis, held beside, what makes a key count, leads back, close marks.** These are for forks and for things that read each other, not for hiding.
- **Pending.** Units arrive apart, clocks run ahead, and newer builds write what this one cannot read. Permissions units go before what is judged by them, as roles first does today.

## Check before cutting
- **Ends named in the header** (spec/commits.md §2) let a node act on a role commit held without its `roles.0` part, which a hostile peer could hand out so. If a role commit without that part counts as not received, the header need not say, and the retain bit moves to the part. First run `withheld.py` with that rule: a removed party must gain nothing and no writer be stopped.
- **Frozen keys** (spec/keys.md §1): undecided is one of the reasons a key is frozen. See whether the rest is only "its commit pends", and so needs no state of its own.
- **Serving by signature**: a party removed at read was kept out by the actor's new key, as a log did not show its grant. Now the removal is open. Model a peer that is behind, a verifier that is behind, and a fork.

## What it costs
State these in the spec as what holds.
- Whoever knows an actor's tid learns who has roles on it and since when. For an account, its nodes. For a link's thing, who joined.
- A node answering for an actor shows that it holds or follows it.
- A node syncs every grant of each actor it reaches, so a grant to an actor with very many members costs every node syncing the thing. It bears on issues/resource-limits.md, as does answering whoever asks.

## Done when
- Spec, code, tests and notes read as if built so: no log, follower, mark or grant secret in the sense above. The spec is shorter, and so is the code.
- One test each: a node that follows an actor judges as one that holds it; a stranger with the tid gets the permissions unit and nothing else of the actor; one removed from an actor is given what a stranger is; a thing that is no actor shows its grants to nobody without a role on it.
- `rotation::a_removed_device_costs_the_others_the_same_at_n_and_10n` (osis-sync) runs again.
- Closed with it: issues/rotation-renames-shared-things.md, issues/marks-read-again-per-secret.md, issues/keys-design-review.md. Read again: issues/roster-not-shown-reads-empty.md, issues/blind-store-learns-past-promise.md, issues/side-judgement-work.md, and the `roster` line of notes/promises.md.
