# Sync: connections and opens
> Summary: Whom a node dials, what a peer proves (a key actor by signature, a thing actor by a challenge to its keys), what it is served as, the shared set (naming, finding, wanted things), records that make a reconnect cheap, and what a party whose role ended is told.

**Principle:** a peer is served a thing as the roster of that thing, as the serving node holds it, gives the actors the peer proved on this connection; who dialed proves nothing.

## Properties
- **A removed party gets nothing new**: a node holding a removal serves the removed party nothing made since but the write that ended its role. A node not holding it yet serves as before.
- **A member is never locked out for long**: a node reading an actor is served what the actor reads by every peer whose keys of that actor it holds, however far behind the peer is. One behind the peer's keys catches up at any node sharing the actor with it.
- **What a stranger learns**: a party with no role on a thing learns from a node holding it only what a node not holding it would answer. A peer learns the node thing and accounts this node proves to it, how many actors it reads, and the address of each thing it wants. Names and addresses mean something only to a party that knows the thing's tid.
- **Public values open nothing**: nothing a node may read of a thing without a role proves anything.

## 1. Connections
- A node connects to peers below this layer (spec/sync-transport.md); this section says only whom it dials and when.
- **Where to dial** (addresses are priorities, never a filter on what opens): the `dial.0` entries of the things it reads (its accounts' other nodes, contacts' nodes on their profiles, spec/sync-set.md §1), a link's or locator's peers (spec/links.md §2 First contact, spec/links.md §5), configured addresses, and every node the transport discovers (spec/sync-transport.md §4). Nothing else is learned from others' data: a reader dials a node keeping S in a blind store only at an address it knows so.
- **Whom to dial**: the nodes listed in `dial.0` of the things it reads, the nodes of the actors on the rosters it holds, directly or through other actors, where it knows an address of them, and discovered nodes; within `max_peers` (local policy), which counts connected nodes that share something, never candidates.
- **Keep or close**: a connection a node dialed stays while its shared set has a member, a proof, a statement or a wanted thing of its is unanswered, a link or locator it redeems names the peer among its peers (what it waits for may come from there), or the peer may still answer what this side sent; else the dialer closes it. The peer may still answer until a Ping the dialer sent with all of this already so comes back with no other frame before it. A listener closes none for sharing nothing (spec/sync-transport.md §5).
- **Redial**: a node not connected to a peer it would dial dials it again `REDIAL_MS` (local policy) after its last dial of that peer; one whose connection it closed sharing nothing (Keep or close) only after a change this node knows of that could make the peer share something (a new unit, key, role or address), and no sooner than `REDIAL_MS` after its last dial. A link or locator it starts redeeming dials at once the sharer nodes it names and each peer whose connection closed sharing nothing; a sharer node it is dialing or connected to then, at once when that dial or connection ends. A peer known at several addresses is dialed at the one learned at the best priority, and after a failed dial at once at the next of its others, in turn; once each has failed in a turn the rule above applies. A new address of the peer, or acting for a thing its connection did not prove (below), dials it at once. Due dials go by the priority of where the peer was learned, then the longest undialed first. At 0 a failing peer is dialed at every event and a quiet one at every change; at infinity a peer is dialed again only at a new address. What the pair shares is never retried: it is judged again at each change (§4).
- **Dial timeout**: a dial not up `DIAL_TIMEOUT_MS` (local policy) after it started, whatever steps the transport takes, closes as failed; the redial rule then applies. At 0 no dial comes up; at infinity one silent route or peer stalls that peer for good.
- **One connection per pair**: two connections of one pair, whoever dialed each: of one record, or on both of which the peer proved the same node thing (§2). When one side dialed both, the one it dialed later stays. Otherwise the one of better rank (spec/sync-transport.md §1, both ends see the same) stays; among two of one rank the one with the smaller `BLAKE3(key = r, dialer challenge || listener challenge)` stays, `r` each connection's own pair key. The other closes, at both ends, whatever order they arrived in, and its record, unless the one that stays holds it, goes (§5 One record per pair). A node whose dialed connection closed so does not dial that peer while the other lasts. Two connections on which either side proved nothing to the other keep no record and are not told apart: both stay. A node dials each key at most once at a time.
- A node never dials its own key. Signed proofs are made once, at a connection's start: a node that comes to act for a thing it did not prove there closes it and dials the peer again, whichever side dialed it: a listener at each key the `dial.0` entries it reads give for the node thing the peer proved.
- **Policy**: which nodes a node dials, proves to and syncs with is its user's choice, overridable per node (local policy). A node may skip a dial candidate; prove nothing on a connection (its Prove or Proved then carries none, as dialer before anything is proven, as listener once the dialer's proofs are judged); or close a connection once the peer's proofs are judged. By default it dials every candidate above, proves to every peer and syncs with every peer.
- Proofs and shared sets are run only after the peer's Hello; a connection up but without the peer's Hello is no peer yet.

## 2. Proofs
Each side proves on each connection the actors it acts through, over both sides' challenges and the listener's transport key (spec/wire.md §11.2). A proof shows a third party nothing.
- **Signed proof** of a key actor k: k's signature, with a thing k is granted on and the path claimed on from it (spec/permissions.md §1.4; its node thing, and [A] for its account A). It carries the role commits and records that judge the path, taken as received evidence.
  - It proves k itself, for what k is granted directly, and each thing on the path up to which the path gives **sync and no more**. A path giving more proves nothing: its party shows the actor's key. For a reader removed from an actor is known to the things above by the actor's new key alone, and would pass by its signature.
  - The dialer proves first (Prove), the listener answers with its own (Proved). Its node's proof comes first, then its other own things' by ascending tid. The verifier stops at the first that does not verify; those before it stand.
- **Key proof** of a thing actor M, that the peer reads M:
  - Each side sends the **actor names** of the thing actors it reads, each M's tid hashed with the verifier's challenge, so that only a party knowing M recognizes it. It sends more as it comes to read more.
  - The verifier, recognizing M on the roster of a thing it holds, sends a **challenge**: a fresh secret sealed to each current key of M (spec/keys.md §4) in its own reading; where it keeps the thing in a blind store and holds forks of M, one such set per side.
  - The peer answers with a MAC keyed by all the secrets of one set. It opens nothing for a challenge but one made so.
  - A peer that cannot open a whole set answers that it is **out of date**, and is served nothing through M.
  - When the verifier's current keys of M change, the proof ends and the verifier challenges again.
  - A node challenges for M once per connection and change of M's keys, however many things M holds.
- **The public** needs no proof.
- A proof is judged on what the verifier holds now, and again at each change of it.
- **Policy** may have a node prove nothing to a peer (§1).

## 3. What a peer is served as
- A peer's **role** on thing T at a node is the greatest that T's roster, in the node's reading at its own clock, gives:
  - a thing actor proven by key proof, or a key actor proven by signature: its grant's role;
  - a thing proven by signature: sync, where its grant gives a role;
  - the public.
  A node keeping T in a blind store takes the greatest over its readings (spec/sync-store.md §3).
- A role of sync or above gives T's whole roster with what judges it; sync gives T's kept unit, read its thing unit besides (spec/sync-set.md §2).
- Every request naming a thing is answered by the peer's role alone. A peer with none is answered as for a thing not held, or, where its role ended, as §6 says.
- What this node does with what a peer sends never rests on the peer's role, only on what the data proves.

## 4. The shared set
A unit is **shared** on a connection while both sides name it in fitting classes; each computes this from the two sides' statements alone.
- **Naming**: a side names to a peer, with its **class** for each:
  - as **reader**, the thing unit of each thing it reads on which the peer's role is read or above, and each kept unit it holds (spec/sync-set.md §2 Kept units at readers) on whose thing the peer's role is sync or above;
  - as **store**, the kept unit of each thing it keeps in a blind store on which the peer's role is sync or above;
  - as **wanted**, whatever the peer's role, each thing in its node closure, or of a link or locator it redeems, whose roster it does not hold.
- **Fitting**: a thing unit by two readers, a kept unit by readers and stores in any mix, a wanted thing by any class.
- **Wanted**: a peer naming a unit of the wanted thing serves its roster first. The asker then holds the thing by the role the roster gives it and names it so, or, given none, wants it no more from that peer until something changes there.
- **Source**: a peer sharing a unit, by the class it named: a **store** source, a **reader** source.
- **Statements**: each side states each change of its naming, in the step that makes it and before it acts on anything more. Stating again changes nothing. A list or a page of names is answered with the units of it the answerer names too, each with its class; a unit left out is one it does not name.
- **Finding** what two nodes share, with no record of it: each side sends how many units it may name to the peer; the side with fewer lists them, the one with the lower challenge where they are equal, and the other answers. Wanted things are named by each side itself. After that each side states changes only.
  - A **round** is one such finding, numbered from 1 on each connection. A side begins one by sending its size at one past the highest round it sent or read; a size of a higher round than it sent is answered with its own. A round is **found** once its pages are answered. Statements and sizes of earlier rounds count for nothing.
- **Cost**: finding costs in proportion to the smaller side's units, a reconnect to what changed on either side, a change one statement per peer it concerns. Two nodes with near-identical large sets and no record of each other must find their difference in proportion to it (required; no mechanism is specified yet, and nodes list).
- **Not shared**: every request naming a unit not shared on the connection is answered as for one not held.

## 5. Records
Two nodes that each proved a node thing to the other keep a **record** of each other, so that a reconnect costs what changed. A record decides no role: proofs are made anew on every connection.
- **Pair key** `r`, 32 bytes known only to the two, finds the record. After the proofs the dialer sends Resume: a fresh nonce and, per record naming the node thing proven, most recent first, `BLAKE3(key = r, "resume" || listener transport key || dialer challenge || listener challenge)`. The listener answers `BLAKE3(key = r, "resumed" || ...)` of the first it holds, else none. On no match both make a record with `r = kdf("pair key", dialer nonce, listener nonce)`, written before the listener's answer goes and when the dialer reads it. Where either side proved no node thing, no record is kept and the dialer sends NoRecord; the pair key is then `kdf("pair key", dialer challenge, listener challenge)`.
- **A record keeps**: the things its last proofs gave; this side's statements the peer acknowledged and those it did not; the peer's latest statements; the position in this node's held-set log up to which the peer was told; each shared unit's cursor and what its source showed (spec/sync-streams.md §4, spec/sync-judgement.md §4-§5); its record position and the peer's. A connection taking a record starts from all of these, and first states every change since.
- **Held-set log**: each node keeps, at positions of its own, one entry per unit it may name to somebody, at the latest change of how, or to which actors, it may name it. A unit named no more leaves a mark until every record was told. A node may drop entries (local policy); a record whose position is below a dropped one finds again (§4).
- **Record position**: (incarnation, count), moving at each write the peer's copy rests on. Each statement and answer carries its sender's. At Resume each side names the latest it has of the other's. A side told a position its record never had, as after its store was restored, or not telling one the other gave, drops the record on both sides: the pair finds again. Incarnations are 16 random bytes drawn at the first such write after a store start; `RECORD_INCARNATIONS_KEPT` ended ones are kept with the count they ended at.
- **One record per pair**: a node keeps one record per node thing a peer proved. When a connection takes one, every other naming that node thing goes.
- A node keeps nothing of a peer but its record. Past `RECORD_BUDGET` the least recently used go, and their peers are read from the start at their next connection.
- **Who the peer may be**, for waiting on it (spec/sync-set.md §3) and trusting its reports, is each thing its record names that the roster still gives a role here.
- **Positions**: a stored cursor of a unit is tied to the source's log of it in the class it was shared in. It is dropped, and the unit read from the start, when either side's class of the unit changes, when the source began holding the unit again, or with the record. A unit no longer shared keeps its cursor while the connection lasts.

## 6. A role that ended
- **Telling**: a side that names a unit of T to a peer, or asks for it, and whose role on T ended there by an applied write, is answered with **Ended**: that write, with the evidence that judges it and nothing else of T. The same goes to a peer sharing T, in place of the statement that T is named no more. A peer that never had a role, or whose key proof fails, is told nothing.
- **Passing it on**: a node that finds its own role ended passes the write on to every peer it shares T with before it stops sharing T.
- **Taking it**: the node judges the write as any role commit, on what it holds. Where its role does not end by it, because it holds a newer grant, it answers with **Show**.
- **Show**: a side refused a thing it holds, on which its roster gives it a role and the peer one, shows the peer the role commits of T that give it its role, with what their bases name (spec/commits.md §2 Basis) and their evidence. The peer takes them as T's role commits and judges again. So two nodes that each lack what the other holds of T's roster still meet.
- Forgetting T then waits as spec/keys.md §12 Lost says. A node keeps its side of a fork (spec/validity.md §5.2) though it forgets the thing, and drops it with the last commit of the fork.
