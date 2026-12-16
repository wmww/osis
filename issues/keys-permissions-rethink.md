# Keys and permissions: what a rethink starts from
> Summary: Where to start when rethinking how permissions, rosters and keys work: what vision says and leaves out, what is settled, the open questions with their evidence, what any design must face.
> Priority: critical
> Tags: tess-call, keys, perm, sync, spec, keys-rethink

Tess is rethinking keys and permissions with an agent and writing the result into vision/ (current proposal: `issues/simple-keys-design.md`; PQ algorithms: `issues/post-quantum-crypto.md`). Until it lands, no design below is to be built, and *Removed is never held* stays paused and undecided.

## What vision leaves out
Vision states roles, grants, actors acting through things, blind stores and forks. It does not say:
- what removing a holder promises: which of its earlier writes count, what it may still read, what its node keeps;
- who may see a roster: readers, blind stores, removed parties;
- how a key reaches a holder, or a holder's own holders;
- what a fork is beyond two conflicting commits.

Agents filled these in with rules in the spec. About half of a sample of past product faults were such rules being wrong, and over a third needed a removal to happen at all (notes/studies/bug-causes.md).

## Rules any design keeps
- A party can do what its roles allow and nothing else. What a role allows is not defended against.
- A removed writer's earlier write counts only if a party still holding the needed role had received it before the removal's claimed time. A removal lists what its writer had received; addenda add what others had (notes/addenda.md). An honest write nobody had seen is lost.
- Nobody can act on a removal they have not seen. Reading offline works.
- A commit's path never names a thing twice. Things may hold roles on each other.

What today's rules do in concrete cases reads easily in core/engine/tests/it/history/removals.rs: each test is a few acts by three writers and what everyone then reads.

## Open
1. **The roster is locked by a secret it controls.** A node may need a secret to learn that it lost the right to that secret. Claims, outdated opens, certificate epochs and lasting stubs exist to get round this. The candidate design: a node serves a roster by looking the asker up in it (issues/roster-design.md).
2. **How a removed node forgets.** If it forgets its removal too, a peer that has not heard can serve it the old grant again, over and over (notes/never-held.md, notes/studies/joint-promises.md).
3. **Rings of removals.** Alice removes Mallory, Mallory removes Carol, Carol removes Alice: no outcome fits the list rule, dates decide, no fork is shown. Nothing found argues against every ring being a fork, a pair being a ring of two. What the sides are is open (issues/walk-open-readings.md, 4). The model of today's fork rules also fails in a few random worlds (issues/roles-model-defeat-dropped.md).
4. **Two removals of one admin with different lists** also turn on dates, sometimes with no fork shown (notes/studies/joint-promises.md).
5. **Things that read each other** read only one way (issues/mutual-holders-read-one-way.md).
6. **What vouching covers.** Addenda speak for plain content, not for grants, removals or purges. So a removal only a witness had seen falls with its author, and the party it removed is back (issues/addenda-gaps.md for purges).
7. **A snapshot keeps a removed writer's late write** (issues/snapshot-keeps-late-removed-write.md).
8. **Who sees what**: issues/roster-shown-past-promise.md, issues/blind-store-learns-past-promise.md.

## What any design must face
- A removal that cancels writes others already took in cannot go with dropping replaced data, unless what users see depends on compaction (issues/content-rules.md, What waits for the keys rethink). The coherent choices, each as a user would meet it, and a model of them: notes/studies/removal-reach.md.
- To weigh with "a write another writer took in stands for good" (the study's First receipt): its price is that two removed parties can vouch for each other for ever. The study judged commits wherever they came from. Under the new keys design a removed party is refused by peers and stores that know (spec/sync-opens.md, spec/sync-store.md), so such a write seems to reach honest nodes only by a member that has not heard, or one that helps and could write it itself. If so the price ends once everyone has heard. Argued, not modelled.
- Equal admins, no coordinator and final removals cannot all hold with everyone able to read: that is the fork. Ranking admins does not avoid it.
- A node cannot tell "no removal exists" from "nobody has told me".
- Keys flow through holders. When a party leaves a holder, every thing that holder reads needs new keys, and whoever makes them must learn of the departure.
- Blind stores must decide whom to serve and whose writes to take without reading content.
- Whoever makes a key gives it to every holder, so writers need the whole roster.

Earlier studies that looked for a simpler design found only small changes (notes/keys.md, What forces the key machinery). They kept the promises and the way rosters are served as they were.
