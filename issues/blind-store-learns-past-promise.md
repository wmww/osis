# What a node keeping data in a blind store learns: broken at the root
> Summary: Broken at the root: spec/sync.md §2 (a node keeping T in a blind store learns of T's readable closure nothing but entry counts, sizes and timing: no tid, structure or roles beyond T's role entries and its record chain's) and spec/sync-store.md §2 (What a sync holder learns). Blobs shared across kept units, holder stubs, addresses, role commit headers and the filter each show such a node more: which units carry which, every member account's roster chain, which tids a node fetches, the things a role commit also writes.
> Priority: normal
> Tags: tess-call, security, sync, spec

Each face below was checked by reading the spec, not by a run.

## Root cause (as far as known)
What a blind store sees is decided by how delivery works (one ciphertext per blob across units, stubs named and followed so readers find chains, addresses computed from tids, a signed header naming every thing written), never checked against the promise. No model checks what a blind store learns.

## Faces
### Units linked at rest
T holds read on D and reaches it by strongs, so each of D's blobs is also wrapped under T's kept unit (spec/crypto.md §4 Wrap, spec/sync-judgement.md §2 Copies), and a store holds one ciphertext across its units. A blind store of both sees D's entries as a subset of T's under identical blob IDs; with one kept unit per kept thing, a blind store holding an account's things reads off which carry which and which commits touched several: the containment lattice of what it keeps (notes/representation.md, Carriage, calls it unwanted). Options: a fresh encryption per kept unit, so no blob ID is shared (a storage cost per carrying unit at a blind store), or state the weaker property.

### Holder stubs follow upward
Every node follows as a stub each holder at sync or above on the roster of a thing it holds or follows (spec/sync-set.md §2 Stubs); stubs are followed too, so this repeats up every holder and record chain. A store keeping a team doc in a blind store follows every member account's roster, keysets and rotation timing (their device lists and churn), at O(transitive holders) per node; the cost face is notes/sync-reasons.md (Open, Holder stub bound). Direction: a node keeping T in a blind store already holds its role on T, so it follows no holder stubs; a reader follows holders only until it reaches its own things. Then state in spec/sync.md what a stub follower learns.

### Addresses are guessable
A unit's address is `kdf("address", tid)`, which anyone holding the tid computes, against spec/crypto.md "Nothing guessable". Wants then tell every peer with a record which tids the node is fetching (a link's target, say), and a Head names in clear each sharing point a node follows and holds no head of (a stub reached by a strong with no secret of it among them, spec/sync.md §1) to each peer it asks, and a peer within an open covering a stub, or that named its thing, confirms a stub statement naming it by its tid. Unit names were tids in clear before addresses, so nothing new leaks. Either key addresses with something a stranger lacks, or state what an address shows.

### Headers of role commits
A sync holder of T opens the header of every role commit it opens, naming each thing and aspect that commit writes, so a store learns which other things a role commit of T also writes. spec/sync-store.md §2 lists what it may learn (T's roster, admin history, creation record, frontiers, the evidence of T's role entries, its holders' key records), not these headers. Either the spec lists them or the design hides them (issues/per-thing-headers.md would).

### The filter shown
A node keeping S in a blind store shows its filter to every connection, so anyone holding S's public values learns it keeps S (issues/privacy.md, Defaults built the reversible way).

## Not a problem
- A blind store knowing whom it works for (by account, for billing and abuse) and that units share a writer: a writer's evidence copies are the same blobs under each unit it writes in (spec/sync-store.md §2 allows it; issues/privacy.md).
- What readers learn of rosters: issues/roster-shown-past-promise.md, another promise.

## What deciding needs
- Tess: hold the promise as written, or state what a blind store learns (and whether a privacy pass on blind stores comes before shipping). Each face is then a bug, or a case the weaker promise names.
- If held: a model of what a blind store observes, then per face the change named above.

## Question for Tess
Asked once with the privacy group: issues/roster-shown-past-promise.md (Question for Tess).
